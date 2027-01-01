//! Walks through a disk to find out what takes up its space.
use smooth_core::space::{Item, Tally};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Storage::FileSystem::*;

/// How often somebody who waits hears how far it is.
const TELL: Duration = Duration::from_millis(250);
/// The bit in the kind of a reparse point that says it stands for another place: a link, a junction, another disk.
const ELSEWHERE: u32 = 0x2000_0000;

/// What is on the disk with that letter. Takes as long as it takes, up to minutes. `tell` hears how much was counted so
/// far and answers whether to go on. `None` if it was told to stop, or the disk cannot be read.
pub fn measure(letter: char, tell: impl FnMut(u64) -> bool) -> Option<Item> {
    let disk = crate::stats::disk(letter)?;
    // Written like this, paths may be longer than 260 letters.
    walk(&format!(r"\\?\{letter}:"), disk.total.saturating_sub(disk.free), tell)
}

fn walk(root: &str, used: u64, mut tell: impl FnMut(u64) -> bool) -> Option<Item> {
    let mut path: Vec<u16> = root.encode_utf16().collect();
    let mut tally = Tally::new(root);
    // How long the path of each open folder is, and the folders in it that are still to come. A list and not a function
    // that calls itself: nobody knows how deep the folders go.
    let mut open = vec![(path.len(), list(&path, &mut tally)?)];
    let mut told = Instant::now();
    while let Some((len, rest)) = open.last_mut() {
        if told.elapsed() >= TELL {
            told = Instant::now();
            if !tell(tally.seen) {
                return None;
            }
        }
        path.truncate(*len);
        let Some(name) = rest.pop() else {
            open.pop();
            tally.leave();
            continue;
        };
        path.push(b'\\' as u16);
        path.extend(&name);
        tally.enter(String::from_utf16_lossy(&name));
        // What may not be read counts as empty.
        let inside = list(&path, &mut tally).unwrap_or_default();
        open.push((path.len(), inside));
    }
    Some(tally.finish(used))
}

/// Count the files of a folder, and return the folders in it.
fn list(folder: &[u16], tally: &mut Tally) -> Option<Vec<Vec<u16>>> {
    let join = |name: &[u16]| HSTRING::from_wide(&[folder, &[b'\\' as u16], name].concat());
    let mut out = vec![];
    let mut d = WIN32_FIND_DATAW::default();
    unsafe {
        let h = FindFirstFileExW(&join(&[b'*' as u16]), FindExInfoBasic, &mut d as *mut _ as *mut _, FindExSearchNameMatch, None, FIND_FIRST_EX_LARGE_FETCH).ok()?;
        loop {
            let name = &d.cFileName[..d.cFileName.iter().position(|c| *c == 0).unwrap_or(d.cFileName.len())];
            let is = |a: FILE_FLAGS_AND_ATTRIBUTES| d.dwFileAttributes & a.0 != 0;
            // A link leads to something that is counted where it is, or around in a circle.
            let link = is(FILE_ATTRIBUTE_REPARSE_POINT) && d.dwReserved0 & ELSEWHERE != 0;
            if is(FILE_ATTRIBUTE_DIRECTORY) {
                if !link && name != [b'.' as u16] && name != [b'.' as u16; 2] {
                    out.push(name.to_vec());
                }
            } else if !link && !is(FILE_ATTRIBUTE_OFFLINE) && !is(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS) {
                // What is only in the cloud, left out above, takes no space here.
                let mut size = (d.nFileSizeHigh as u64) << 32 | d.nFileSizeLow as u64;
                if is(FILE_ATTRIBUTE_SPARSE_FILE) || is(FILE_ATTRIBUTE_COMPRESSED) {
                    size = on_disk(&join(name)).unwrap_or(size);
                }
                tally.file(size, || String::from_utf16_lossy(name));
            }
            if FindNextFileW(h, &mut d).is_err() {
                break;
            }
        }
        let _ = FindClose(h);
    }
    Some(out)
}
/// How much room a file takes that is compressed or has holes in it.
fn on_disk(path: &HSTRING) -> Option<u64> {
    let mut high = 0;
    let low = unsafe { GetCompressedFileSizeW(path, Some(&mut high)) };
    (low != INVALID_FILE_SIZE).then_some((high as u64) << 32 | low as u64)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_folder_is_added_up_without_following_links() {
        let root = std::env::temp_dir().join(format!("smooth-space-{}", std::process::id()));
        let deep = root.join("big").join("deep");
        fs::create_dir_all(&deep).unwrap();
        fs::write(root.join("big").join("a.bin"), vec![1; 3 << 20]).unwrap();
        fs::write(deep.join("b.bin"), vec![1; 2 << 20]).unwrap();
        fs::write(root.join("small.txt"), "twelve bytes").unwrap();
        // A junction needs no rights, and this one leads around in a circle.
        let linked = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(deep.join("again")).arg(&root).output().is_ok_and(|o| o.status.success());
        let path = format!(r"\\?\{}", root.display());
        let all = walk(&path, 0, |_| true);
        let gone = walk(&format!(r"{path}\nothing"), 0, |_| true);
        if linked {
            let _ = fs::remove_dir(deep.join("again"));
        }
        let _ = fs::remove_dir_all(&root);
        let all = all.unwrap();
        assert!(linked, "the junction could not be made");
        assert_eq!((all.size, all.inside.len()), ((5 << 20) + 12, 1));
        let big = &all.inside[0];
        assert_eq!((big.name.as_str(), big.size, big.folder), ("big", 5 << 20, true));
        assert_eq!(big.inside.iter().map(|i| (i.name.as_str(), i.size >> 20, i.folder)).collect::<Vec<_>>(), [("a.bin", 3, false), ("deep", 2, true)]);
        assert!(gone.is_none());
    }
    #[test]
    #[ignore = "walks through the whole system drive"]
    fn how_long_a_disk_takes() {
        fn count(i: &Item) -> usize {
            1 + i.inside.iter().map(count).sum::<usize>()
        }
        let (since, mut told) = (Instant::now(), 0);
        let all = measure('C', |_| {
            told += 1;
            true
        })
        .unwrap();
        println!("{:?}, told {told} times, {} GB, {} kept, rest {} GB", since.elapsed(), all.size >> 30, count(&all), all.rest() >> 30);
        // Told to stop, it ends soon.
        let since = Instant::now();
        assert!(measure('C', |_| false).is_none() && since.elapsed() < Duration::from_secs(3));
    }
}
