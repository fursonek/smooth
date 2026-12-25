//! Which app buttons the bar shows, and matching windows to apps.

/// The app that is also the desktop.
pub const EXPLORER: &str = "Microsoft.Windows.Explorer";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Task {
    pub id: String,
    pub windows: Vec<isize>,
    pub pinned: bool,
}

/// `order` is the user's arrangement and survives between calls; new apps go to its end.
/// `windows` are `(window, app id)`, front to back.
pub fn arrange(order: &mut Vec<String>, pins: &[String], windows: &[(isize, String)], hidden: &[String]) -> Vec<Task> {
    let mut seen = std::collections::HashSet::new();
    order.retain(|id| (pins.contains(id) || windows.iter().any(|w| w.1 == *id)) && seen.insert(id.clone()));
    for p in pins {
        if !order.contains(p) {
            // After the pin before it, so that pins keep their order when nothing was moved.
            let i = pins.iter().position(|x| x == p).unwrap_or(0);
            let at = pins[..i].iter().rev().find_map(|q| order.iter().position(|o| o == q)).map_or(0, |x| x + 1);
            order.insert(at, p.clone());
        }
    }
    // Older windows are at the back.
    for (_, id) in windows.iter().rev() {
        if !order.contains(id) {
            order.push(id.clone());
        }
    }
    order.iter().filter(|id| !hidden.contains(id)).map(|id| Task { id: id.clone(), windows: windows.iter().filter(|w| w.1 == *id).map(|w| w.0).collect(), pinned: pins.contains(id) }).collect()
}

/// Finds the installed app a window belongs to. `apps` are `(id, program behind the shortcut)`.
pub fn match_app(aumid: &str, exe: &str, apps: &[(&str, &str)]) -> Option<usize> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if !aumid.is_empty() {
        if let Some(i) = apps.iter().position(|a| same(a.0, aumid)) {
            return Some(i);
        }
    }
    if exe.is_empty() {
        return None;
    }
    // Folder windows do not say whose they are.
    if exe.to_lowercase().ends_with("\\explorer.exe") {
        if let Some(i) = apps.iter().position(|a| same(a.0, EXPLORER)) {
            return Some(i);
        }
    }
    if let Some(i) = apps.iter().position(|a| same(a.1, exe)) {
        return Some(i);
    }
    // Launchers that update themselves: `…\Name\Update.exe` or `…\Name\Name.exe` starts `…\Name\app-1.2\Name.exe`.
    let split = |p: &str| p.rfind('\\').map(|i| (p[..=i].to_lowercase(), p[i + 1..].to_lowercase()));
    let (dir, name) = split(exe)?;
    apps.iter().position(|a| split(a.1).is_some_and(|(d, n)| (n == "update.exe" || n == name) && dir.starts_with(&d)))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StartPin {
    Packaged(String),
    Link(String),
}

/// Parses the JSON output of `Export-StartLayout`.
pub fn parse_start_pins(json: &str) -> Vec<StartPin> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json.trim_start_matches('\u{feff}')) else { return vec![] };
    let Some(list) = v.get("pinnedList").and_then(|x| x.as_array()) else { return vec![] };
    list.iter()
        .filter_map(|item| {
            if let Some(id) = item.get("packagedAppId").and_then(|x| x.as_str()).filter(|s| !s.is_empty()) {
                return Some(StartPin::Packaged(id.to_string()));
            }
            item.get("desktopAppLink").and_then(|x| x.as_str()).filter(|s| !s.is_empty()).map(|s| StartPin::Link(s.to_string()))
        })
        .collect()
}

/// Expands `%VAR%` placeholders using `get`.
pub fn expand_env(s: &str, get: impl Fn(&str) -> Option<String>) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(a) = rest.find('%') {
        out.push_str(&rest[..a]);
        let after = &rest[a + 1..];
        if let Some(b) = after.find('%') {
            let name = &after[..b];
            if !name.is_empty() {
                if let Some(val) = get(name) {
                    out.push_str(&val);
                    rest = &after[b + 1..];
                    continue;
                }
            }
            out.push('%');
            out.push_str(name);
            out.push('%');
            rest = &after[b + 1..];
        } else {
            out.push_str(&rest[a..]);
            return out;
        }
    }
    out.push_str(rest);
    out
}

/// Extracts the `URL=` target from a Windows `.url` shortcut file.
pub fn url_target(ini: &str) -> Option<String> {
    url_field(ini, "URL")
}

/// Extracts the `IconFile=` path from a Windows `.url` shortcut file.
pub fn url_icon_file(ini: &str) -> Option<String> {
    url_field(ini, "IconFile")
}

fn url_field(ini: &str, field: &str) -> Option<String> {
    let mut in_section = false;
    for line in ini.lines() {
        let t = line.trim();
        if t.starts_with('[') && t.ends_with(']') {
            in_section = t.eq_ignore_ascii_case("[InternetShortcut]");
            continue;
        }
        if in_section {
            if let Some((k, v)) = t.split_once('=') {
                if k.trim().eq_ignore_ascii_case(field) {
                    let v = v.trim();
                    if !v.is_empty() {
                        return Some(v.to_string());
                    }
                }
            }
        }
    }
    None
}

/// Matches a Start menu shortcut against installed apps `(id, name, target)`.
/// `args` is true when the shortcut passes arguments to its target.
pub fn match_start_pin(aumid: &str, name: &str, target: &str, args: bool, apps: &[(&str, &str, &str)]) -> Option<usize> {
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    if !aumid.is_empty() {
        if let Some(i) = apps.iter().position(|a| same(a.0, aumid)) {
            return Some(i);
        }
    }
    if !name.is_empty() {
        if let Some(i) = apps.iter().position(|a| same(a.1, name) && (target.is_empty() || a.2.is_empty() || same(a.2, target))) {
            return Some(i);
        }
    }
    if !target.is_empty() && !args {
        if let Some(i) = apps.iter().position(|a| same(a.2, target)) {
            return Some(i);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }
    fn ids(t: &[Task]) -> String {
        t.iter().map(|t| t.id.as_str()).collect()
    }
    #[test]
    fn pins_first_then_open_ones() {
        let mut o = vec![];
        let w = [(1, "x".to_string()), (2, "b".into()), (3, "y".into()), (4, "x".into())];
        let t = arrange(&mut o, &s(&["a", "b"]), &w, &[]);
        assert_eq!(ids(&t), "abxy");
        assert_eq!((t[2].windows.as_slice(), t[2].pinned, t[0].windows.len()), (&[1, 4][..], false, 0));
        // Moved by the user: the arrangement holds, a closed app leaves, a new pin finds its place.
        o = s(&["x", "a", "b", "y"]);
        let t = arrange(&mut o, &s(&["a", "c", "b"]), &w[..2], &[]);
        assert_eq!(ids(&t), "xacb");
        assert_eq!(ids(&arrange(&mut o, &s(&["a"]), &w, &s(&["x"]))), "aby");
    }
    #[test]
    fn whose_window() {
        let apps = [
            ("Brave", r"C:\Brave\brave.exe"),
            ("Discord.Discord", r"C:\L\Discord\Update.exe"),
            ("Edge", r"C:\Edge\msedge.exe"),
            ("Kit", r"C:\Windows\explorer.exe"),
            ("Microsoft.Windows.Explorer", ""),
        ];
        assert_eq!(match_app("", r"C:\Windows\Explorer.EXE", &apps), Some(4));
        assert_eq!(match_app("brave", r"C:\other.exe", &apps), Some(0));
        assert_eq!(match_app("", r"c:\edge\MSEDGE.exe", &apps), Some(2));
        assert_eq!(match_app("", r"C:\L\Discord\app-1.0\Discord.exe", &apps), Some(1));
        let apps = [("Discord.Discord", r"C:\L\Discord\Discord.exe")];
        assert_eq!(match_app("", r"C:\L\discord\app-1.0\Discord.exe", &apps), Some(0));
        assert_eq!(match_app("", r"C:\L\Discord\app-1.0\Tool.exe", &apps), None);
        assert_eq!(match_app("Unknown", r"C:\L\tool.exe", &apps), None);
        assert_eq!(match_app("", "", &[("a", "")]), None);
    }
    #[test]
    fn start_layout_and_shortcuts() {
        let json = "\u{feff}{\"pinnedList\":[{\"packagedAppId\":\"Pkg!App\"},{\"desktopAppLink\":\"%APPDATA%\\\\A.lnk\"},{\"folder\":\"ignored\"}]}";
        assert_eq!(parse_start_pins(json), vec![StartPin::Packaged("Pkg!App".into()), StartPin::Link(r"%APPDATA%\A.lnk".into())]);
        assert!(parse_start_pins("not json").is_empty());
        assert_eq!(expand_env(r"%APPDATA%\Microsoft\%NOPE%\x.lnk", |k| (k == "APPDATA").then(|| r"C:\U".into())), r"C:\U\Microsoft\%NOPE%\x.lnk");
        assert_eq!(url_target("[InternetShortcut]\r\nURL=steam://rungameid/123\r\n").as_deref(), Some("steam://rungameid/123"));
        assert_eq!(url_target("[Other]\nURL=https://x"), None);
        let apps = [
            ("Code.Id", "Visual Studio Code", r"C:\Code\Code.exe"),
            ("Discord", "Discord", r"C:\D\Update.exe"),
            ("Cmd", "Command Prompt", r"C:\Windows\System32\cmd.exe"),
        ];
        assert_eq!(match_start_pin("code.id", "Code", "", false, &apps), Some(0));
        assert_eq!(match_start_pin("", "Discord", r"C:\D\Update.exe", true, &apps), Some(1));
        assert_eq!(match_start_pin("", "Dev Prompt", r"C:\Windows\System32\cmd.exe", true, &apps), None);
        assert_eq!(match_start_pin("", "VS Code", r"C:\Code\Code.exe", false, &apps), Some(0));
    }
}
