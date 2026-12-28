//! Windows command-line quoting for file arguments passed to a desktop application.

/// Quote a single argument using the Windows C runtime's backslash and quote rules.
pub fn quote_arg(value: &str) -> String {
    let mut out = String::from("\"");
    let mut slashes = 0;
    for c in value.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                out.push_str(&"\\".repeat(slashes * 2 + 1));
                out.push('"');
                slashes = 0;
            }
            _ => {
                out.push_str(&"\\".repeat(slashes));
                slashes = 0;
                out.push(c);
            }
        }
    }
    out.push_str(&"\\".repeat(slashes * 2));
    out.push('"');
    out
}

/// A shared host cannot safely stand for a single tray application.
pub fn shared_host(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    matches!(name.as_str(), "explorer.exe" | "svchost.exe" | "applicationframehost.exe" | "shellexperiencehost.exe" | "startmenuexperiencehost.exe" | "runtimebroker.exe" | "dllhost.exe")
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shared_hosts_are_not_treated_as_tray_apps() {
        assert!(shared_host(r"C:\Windows\EXPLORER.EXE"));
        assert!(shared_host(r"C:\Windows\System32\svchost.exe"));
        assert!(!shared_host(r"C:\Apps\chat.exe"));
    }
    #[test]
    fn quotes_paths_and_trailing_slashes() {
        assert_eq!(quote_arg(r"C:\My Files\a.txt"), r#""C:\My Files\a.txt""#);
        assert_eq!(quote_arg("C:\\folder\\"), "\"C:\\folder\\\\\"");
        assert_eq!(quote_arg("a\"b"), "\"a\\\"b\"");
        assert_eq!(quote_arg(""), "\"\"");
    }
}
