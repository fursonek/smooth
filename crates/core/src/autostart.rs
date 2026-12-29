//! What Windows keeps under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` to start Smooth,
//! and when that entry has come to point at a copy that is no longer there.
use std::path::{Path, PathBuf};

/// The value of the Run entry: the full path of the program, in quotes.
pub fn command(exe: &Path) -> String {
    format!("\"{}\"", exe.display())
}

/// The program a Run value names. A quoted path may be followed by arguments; without quotes
/// the whole value is taken as the path.
pub fn program(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    let path = match value.strip_prefix('"') {
        Some(rest) => rest.split_once('"')?.0,
        None => value,
    };
    let path = path.trim();
    (!path.is_empty()).then(|| PathBuf::from(path))
}

fn same(a: &str, b: &str) -> bool {
    let clean = |s: &str| s.replace('/', "\\").trim_end_matches('\\').to_string();
    clean(a).eq_ignore_ascii_case(&clean(b))
}

/// Whether a Run value starts a program that is still on the disk.
pub fn present(registered: Option<&str>, exists: impl Fn(&Path) -> bool) -> bool {
    program(registered.unwrap_or_default()).is_some_and(|p| exists(&p))
}

/// What the Run value should become so that it names a copy that exists, or `None` when it is
/// left alone. An entry that points at another copy which is still there is kept: it was chosen on
/// purpose. A missing program, or an unreadable value, is pointed at the copy now running.
pub fn repair(registered: Option<&str>, running: &Path, exists: impl Fn(&Path) -> bool) -> Option<String> {
    let value = registered?;
    if present(Some(value), &exists) {
        let named = program(value)?;
        let (named, running_text) = (named.to_string_lossy(), running.to_string_lossy());
        // The same copy written another way (without quotes, say) is put in the one form Windows
        // is sure to start, also when its path has spaces.
        return (same(&named, &running_text) && value.trim() != command(running)).then(|| command(running));
    }
    Some(command(running))
}

#[cfg(test)]
mod tests {
    use super::*;

    const RUNNING: &str = r"C:\Users\A B\AppData\Local\Programs\Smooth\smooth.exe";

    fn exists(path: &Path) -> bool {
        let p = path.to_string_lossy().replace('/', "\\").to_lowercase();
        p == RUNNING.to_lowercase() || p == r"d:\apps\smooth.exe"
    }

    #[test]
    fn the_command_is_the_quoted_path() {
        assert_eq!(command(Path::new(RUNNING)), format!("\"{RUNNING}\""));
    }

    #[test]
    fn reads_quoted_unquoted_and_with_arguments() {
        assert_eq!(program(&format!("\"{RUNNING}\"")), Some(PathBuf::from(RUNNING)));
        assert_eq!(program(&format!("\"{RUNNING}\" --background")), Some(PathBuf::from(RUNNING)));
        assert_eq!(program(RUNNING), Some(PathBuf::from(RUNNING)));
        assert_eq!(program("  \"C:\\Apps\\smooth.exe\"  "), Some(PathBuf::from(r"C:\Apps\smooth.exe")));
        assert_eq!(program("\"C:\\Apps\\smooth.exe"), None);
        assert_eq!(program(""), None);
        assert_eq!(program("   "), None);
    }

    #[test]
    fn present_only_when_the_program_is_there() {
        assert!(present(Some(&format!("\"{RUNNING}\"")), exists));
        assert!(present(Some(r"C:\Users\A B\AppData\Local\Programs\Smooth\smooth.exe"), exists));
        assert!(!present(Some(r#""C:\Gone\smooth.exe""#), exists));
        assert!(!present(None, exists));
        assert!(!present(Some(""), exists));
    }

    #[test]
    fn a_missing_program_is_pointed_at_the_running_copy() {
        let fix = repair(Some(r#""C:\Gone\smooth.exe""#), Path::new(RUNNING), exists);
        assert_eq!(fix, Some(command(Path::new(RUNNING))));
        assert_eq!(repair(Some("\"C:\\Gone\\smooth.exe"), Path::new(RUNNING), exists), Some(command(Path::new(RUNNING))));
        assert_eq!(repair(Some(""), Path::new(RUNNING), exists), Some(command(Path::new(RUNNING))));
    }

    #[test]
    fn a_working_entry_is_left_alone() {
        // Another copy that still exists was chosen on purpose.
        assert_eq!(repair(Some(r#""D:\Apps\smooth.exe""#), Path::new(RUNNING), exists), None);
        // This copy in exactly the form Windows starts it.
        assert_eq!(repair(Some(&format!("\"{RUNNING}\"")), Path::new(RUNNING), exists), None);
        // No entry means autostart is off; a start does not turn it on.
        assert_eq!(repair(None, Path::new(RUNNING), exists), None);
    }

    #[test]
    fn a_working_entry_for_this_copy_is_written_the_right_way() {
        // Same file, unquoted, spaces and all: Windows may not start it.
        assert_eq!(repair(Some(RUNNING), Path::new(RUNNING), exists), Some(command(Path::new(RUNNING))));
        // Same file with another case or with forward slashes.
        assert_eq!(repair(Some(r#""c:/users/a b/appdata/local/programs/smooth/SMOOTH.EXE""#), Path::new(RUNNING), exists), Some(command(Path::new(RUNNING))));
    }
}
