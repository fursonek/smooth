//! What programs offer in the menu of their button on the taskbar: recent folders, sites, things to do.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Jump {
    pub label: String,
    /// Empty for a file that the program itself opens.
    pub exe: String,
    pub args: String,
}
/// Without a title these are the tasks of the program, which stay the same.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub title: String,
    pub jumps: Vec<Jump>,
}

/// Windows names the file of a program after the CRC-64 of its id in capitals.
pub fn file_name(id: &str) -> String {
    let mut c = u64::MAX;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        c ^= b as u64;
        for _ in 0..8 {
            c = if c & 1 == 1 { c >> 1 ^ 0x92C6_4265_D321_39A4 } else { c >> 1 };
        }
    }
    format!("{c:x}.customDestinations-ms")
}

/// The file next to it, in which Windows keeps what was opened with the program and what was pinned there.
pub fn kept_name(id: &str) -> String {
    file_name(id).replace("custom", "automatic")
}
/// What is pinned in that file, in its order: a path, or `knownfolder:{…}`. `b` is its stream `DestList`.
pub fn pinned(b: &[u8]) -> Vec<String> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize);
    let u32_at = |at: usize| Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?));
    let (Some(version), Some(count)) = (u32_at(0), u32_at(4)) else { return vec![] };
    // Since Windows 10 there is more in front of the path, and something behind it.
    let (path, more) = if version >= 3 { (128, 4) } else { (112, 0) };
    let (mut out, mut at) = (vec![], 32);
    for _ in 0..count.min(5000) {
        let mut one = || {
            let (pin, n) = (u32_at(at + 108)?, u16_at(at + path)? * 2);
            let text = b.get(at + path + 2..at + path + 2 + n)?;
            at += path + 2 + n + more;
            Some((pin, String::from_utf16_lossy(&text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect::<Vec<_>>())))
        };
        let Some(one) = one() else { break };
        out.push(one);
    }
    out.retain(|(pin, _)| *pin != u32::MAX);
    out.sort_by_key(|(pin, _)| *pin);
    out.into_iter().map(|(_, path)| path).collect()
}
/// The files that are listed below what is pinned. None of them twice, and only the last few: whoever pins something
/// comes for that, and a long list would bury it.
pub fn below(pinned: &[Jump], mut files: Vec<String>) -> Vec<String> {
    const FEW: usize = 4;
    files.retain(|f| pinned.iter().all(|p| !p.args.eq_ignore_ascii_case(f)));
    if !pinned.is_empty() {
        files.truncate(FEW);
    }
    files
}

/// Does the program list anything recent itself? Many only have tasks and leave the files to Windows.
pub fn has_recent(groups: &[Group]) -> bool {
    groups.iter().any(|g| !g.title.is_empty() && g.jumps.iter().any(|j| !j.label.is_empty()))
}
/// Files as lines of a menu, by their names. Where two have the same one, the folder tells them apart.
pub fn documents(files: Vec<String>) -> Vec<Jump> {
    let names: Vec<_> = files.iter().map(|f| f.rsplit('\\').next().unwrap_or_default().to_string()).collect();
    let twice = |n: &str| names.iter().filter(|x| x.eq_ignore_ascii_case(n)).count() > 1;
    let label = |n: &str, f: &str| if twice(n) { format!("{n} — {}", f[..f.len() - n.len()].trim_end_matches('\\')) } else { n.to_string() };
    files.iter().zip(&names).map(|(f, n)| Jump { label: label(n, f), exe: String::new(), args: f.clone() }).collect()
}

/// What fits in a menu: the program's own order, no more than `most` in all, without `known`, which the menu has already.
/// Its tasks are few, so they come before a long list of files takes all the room.
pub fn fit(groups: &[Group], most: usize, known: &[&str]) -> Vec<Group> {
    let mut left = most;
    let mut take = |g: &Group| {
        let fresh = g.jumps.iter().filter(|j| !j.label.is_empty() && !(g.title.is_empty() && known.iter().any(|k| k.to_lowercase() == j.label.to_lowercase())));
        let jumps: Vec<_> = fresh.take(left).cloned().collect();
        left -= jumps.len();
        Group { title: g.title.clone(), jumps }
    };
    let tasks: Vec<_> = groups.iter().map(|g| g.title.is_empty().then(|| take(g))).collect();
    let mut out: Vec<Group> = groups.iter().zip(tasks).map(|(g, t)| t.unwrap_or_else(|| take(g))).collect();
    out.retain(|g| !g.jumps.is_empty());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_are_named_like_windows_does() {
        assert_eq!(file_name("Microsoft.VisualStudioCode"), "1ced32d74a95c7bc.customDestinations-ms");
        assert_eq!(file_name("chrome"), "5d696d521de238c3.customDestinations-ms");
    }
    #[test]
    fn what_is_pinned_comes_in_its_order() {
        assert_eq!(kept_name("Microsoft.Windows.Explorer"), "f01b4d95cf55d32a.automaticDestinations-ms");
        let entry = |pin: u32, path: &str| {
            let mut b = vec![0; 128];
            b[108..112].copy_from_slice(&pin.to_le_bytes());
            b.extend((path.encode_utf16().count() as u16).to_le_bytes());
            b.extend(path.encode_utf16().flat_map(u16::to_le_bytes));
            b.extend([0; 4]);
            b
        };
        let mut b = vec![0; 32];
        (b[0], b[4]) = (4, 3);
        b.extend([entry(1, r"C:\Zażółć"), entry(u32::MAX, r"C:\opened"), entry(0, "knownfolder:{x}")].concat());
        assert_eq!(pinned(&b), ["knownfolder:{x}", r"C:\Zażółć"]);
        // Cut off anywhere it gives what came before.
        for n in 0..b.len() {
            assert!(pinned(&b[..n]).len() <= 2);
        }
    }
    #[test]
    fn what_is_pinned_keeps_the_rest_short() {
        let files: Vec<_> = (0..9).map(|n| format!(r"C:\{n}.txt")).collect();
        let pin = |p: &str| Jump { args: p.into(), ..Default::default() };
        assert_eq!(below(&[], files.clone()), files);
        assert_eq!(below(&[pin(r"c:\1.TXT"), pin(r"C:\other.txt")], files.clone()), [0, 2, 3, 4].map(|n| files[n].clone()));
        assert!(below(&[pin(r"C:\0.txt")], files[..1].to_vec()).is_empty());
    }
    #[test]
    fn a_menu_takes_what_fits() {
        let g = |title: &str, labels: &[&str]| Group { title: title.into(), jumps: labels.iter().map(|l| Jump { label: l.to_string(), ..Default::default() }).collect() };
        let all = [g("", &["New Window", "Agents"]), g("Recent", &["a", "", "New window", "b", "c"]), g("More", &["d"])];
        assert_eq!(fit(&all, 4, &["New window"]), [g("", &["Agents"]), g("Recent", &["a", "New window", "b"])]);
        assert_eq!(fit(&all, 0, &[]), []);
        assert_eq!(fit(&[all[1].clone(), all[0].clone()], 3, &[]), [g("Recent", &["a"]), all[0].clone()]);
        assert!(has_recent(&all) && !has_recent(&[all[0].clone(), g("Recent", &[""])]));
    }
    #[test]
    fn files_with_the_same_name_say_where_they_are() {
        let files = [r"D:\My work\画板.slnx", r"C:\One\Demo.sln", r"C:\Two\DEMO.sln"].map(String::from);
        let all = documents(files.to_vec());
        assert_eq!(all.iter().map(|j| j.label.as_str()).collect::<Vec<_>>(), ["画板.slnx", r"Demo.sln — C:\One", r"DEMO.sln — C:\Two"]);
        assert!(all.iter().zip(&files).all(|(j, f)| j.exe.is_empty() && j.args == *f));
    }
}
