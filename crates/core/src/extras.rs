//! What the Start menu lists besides the apps people open: parts of Windows, prompts, manuals, uninstallers.

/// Parts of Windows that are apps like any other.
const APPS: [&str; 4] = ["explorer.exe", "notepad.exe", "mspaint.exe", "calc.exe"];
/// Packages that come with Windows and only talk about it.
const PACKAGES: [&str; 3] = ["microsoft.gethelp_", "microsoft.getstarted_", "microsoft.windowsfeedbackhub_"];
/// Anywhere in a name, as whole words.
const WORDS: [&str; 12] = ["faq", "faqs", "uninstall", "uninstaller", "readme", "read me", "release notes", "documentation", "changelog", "license", "user guide", "crash reporter"];
/// Only at the end: "Notes Help", but not "Help Scout".
const ENDS: [&str; 5] = ["help", "manual", "manuals", "website", "safe mode"];

/// Whether an entry belongs below the apps. `target` is the program behind it, `windows` the folder of Windows.
pub fn extra(id: &str, name: &str, target: &str, windows: &str) -> bool {
    let id = id.to_lowercase();
    // A package is an app of its own, whatever it is called.
    if id.contains('!') {
        return PACKAGES.iter().any(|p| id.starts_with(p));
    }
    if id.starts_with("steam:") {
        return false;
    }
    let target = target.to_lowercase();
    let windows = format!("{}\\", windows.to_lowercase().trim_end_matches('\\'));
    if windows.len() > 1 && target.starts_with(&windows) && !APPS.iter().any(|a| target.rsplit('\\').next() == Some(a)) {
        return true;
    }
    let words: Vec<String> = name.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect();
    let name = format!(" {} ", words.join(" "));
    WORDS.iter().any(|w| name.contains(&format!(" {w} "))) || ENDS.iter().any(|w| name.ends_with(&format!(" {w} ")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tools_and_papers_are_told_from_apps() {
        let x = |id: &str, name: &str, target: &str| extra(id, name, target, r"C:\Windows");
        for (name, target) in [
            ("Component Services", r"C:\WINDOWS\system32\comexp.msc"),
            ("x64 Native Tools Command Prompt", r"C:\Windows\System32\cmd.exe"),
            ("Uninstall Tool X", r"C:\X\unins000.exe"),
            ("Git FAQs (Frequently Asked Questions)", r"C:\Git\faq.exe"),
            ("Python 3.13 Manuals", r"C:\Python\python.exe"),
            ("VLC - Release Notes", r"C:\VLC\news.exe"),
        ] {
            assert!(x("a", name, target), "{name}");
        }
        for (name, target) in [
            ("File Explorer", r"C:\Windows\explorer.exe"),
            ("Brave", r"C:\Program Files\Brave\brave.exe"),
            ("Help Scout", r"C:\H\h.exe"),
            ("Manually", r"C:\M\m.exe"),
            ("Windows Kits App", r"C:\WindowsApps\k.exe"),
            ("Google Docs", ""),
        ] {
            assert!(!x("a", name, target), "{name}");
        }
        assert!(x("Microsoft.GetHelp_8wekyb3d8bbwe!App", "Get Help", ""));
        assert!(!x("Some.Help_1!App", "Some Help", "") && !x("steam://rungameid/1", "The Manual", ""));
        assert!(!extra("a", "Brave", r"C:\B\brave.exe", ""), "nobody knows where Windows is");
    }
}
