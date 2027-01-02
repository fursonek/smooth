//! What takes up space and can go, and folders that Windows keeps smaller on the disk.
use std::os::windows::fs::MetadataExt;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};
use windows::core::*;
use windows::Win32::Foundation::{GetLastError, SetLastError, NO_ERROR};
use windows::Win32::Storage::FileSystem::{GetCompressedFileSizeW, FILE_ATTRIBUTE_REPARSE_POINT, INVALID_FILE_SIZE};
use windows::Win32::System::Threading::{BELOW_NORMAL_PRIORITY_CLASS, CREATE_NO_WINDOW};
use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Junk {
    /// Temporary files nobody has touched for a week.
    pub temp: u64,
    pub bin: u64,
}

/// Installers and programs in use leave their files there for some days.
const OLD: Duration = Duration::from_secs(7 * 86400);

/// The folder for temporary files, if it looks like one. Whatever else the name was set to is not ours to empty.
fn temp() -> Option<PathBuf> {
    let p = std::fs::canonicalize(std::env::temp_dir()).ok()?;
    is_temp(&p).then_some(p)
}
fn is_temp(p: &Path) -> bool {
    p.is_absolute() && p.file_name().is_some_and(|n| ["temp", "tmp"].iter().any(|t| n.eq_ignore_ascii_case(t)))
}
/// How much is in there, if all of it is older than that. What leads elsewhere, or cannot be looked into, counts as new.
fn old(p: &Path, before: SystemTime) -> Option<u64> {
    let m = std::fs::symlink_metadata(p).ok()?;
    if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return None;
    }
    if !m.is_dir() {
        // Something unpacked keeps the time it was last changed elsewhere, but it was created here.
        let last = m.modified().ok()?.max(m.created().ok()?);
        return (last < before).then_some(m.len());
    }
    if m.created().ok()? >= before {
        return None;
    }
    std::fs::read_dir(p).ok()?.try_fold(0, |sum, f| Some(sum + old(&f.ok()?.path(), before)?))
}
fn old_in(dir: &Path, before: SystemTime) -> Vec<(PathBuf, u64)> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|f| Some((f.path(), old(&f.path(), before)?))).collect()
}
pub fn junk() -> Junk {
    let before = SystemTime::now() - OLD;
    let mut bin = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    let known = unsafe { SHQueryRecycleBinW(None, &mut bin) }.is_ok();
    Junk { temp: temp().map_or(0, |t| old_in(&t, before).iter().map(|f| f.1).sum()), bin: if known { bin.i64Size.max(0) as u64 } else { 0 } }
}
/// Delete the old temporary files for good. What is in use stays.
pub fn clean() {
    if let Some(t) = temp() {
        clean_in(&t, SystemTime::now() - OLD);
    }
}
fn clean_in(dir: &Path, before: SystemTime) {
    for (p, _) in old_in(dir, before) {
        let _ = if p.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) };
    }
}

/// How large the files in a folder are, and how much of the disk they take.
pub fn measure(dir: &Path) -> (u64, u64) {
    let (mut all, mut real) = (0, 0);
    for f in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let Ok(m) = f.metadata() else { continue };
        if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && m.file_type().is_symlink() {
            continue;
        }
        if m.is_dir() {
            let (a, r) = measure(&f.path());
            (all, real) = (all + a, real + r);
        } else {
            (all, real) = (all + m.len(), real + taken(&f.path()).unwrap_or(m.len()));
        }
    }
    (all, real)
}
fn taken(p: &Path) -> Option<u64> {
    unsafe {
        let mut high = 0;
        SetLastError(NO_ERROR);
        let low = GetCompressedFileSizeW(&HSTRING::from(p.as_os_str()), Some(&mut high));
        (low != INVALID_FILE_SIZE || GetLastError() == NO_ERROR).then_some((high as u64) << 32 | low as u64)
    }
}

/// Whether a folder may be made smaller: one of a program or with files of one's own, never a whole disk or Windows.
pub fn may_shrink(dir: &str) -> bool {
    let p = dir.replace('/', "\\").trim_end_matches('\\').to_lowercase();
    let parts: Vec<&str> = p.split('\\').collect();
    let disk = parts[0].len() == 2 && parts[0].ends_with(':');
    let whole = ["windows", "program files", "program files (x86)", "programdata", "users", "$recycle.bin", "system volume information", "recovery", "boot"];
    let home = parts.get(1) == Some(&"users") && parts.len() < 4;
    disk && !parts.contains(&"..") && parts.len() > 1 && !(parts.len() == 2 && whole.contains(&parts[1])) && parts[1] != "windows" && !home
}
/// Have Windows keep the files of a folder smaller, or as they are. Programs read them as before; a file that is written
/// again takes its full size. Blocks for as long as it takes, minutes for a large game.
pub fn shrink(dir: &str, small: bool) -> std::result::Result<(), String> {
    if !may_shrink(dir) || !Path::new(dir).is_dir() {
        return Err("This folder has to stay as it is".into());
    }
    let mut c = Command::new(crate::util::system("compact.exe"));
    c.arg(if small { "/C" } else { "/U" }).arg(format!("/S:{dir}")).args(["/A", "/I", "/Q"]).arg(if small { "/EXE:XPRESS8K" } else { "/EXE" });
    c.creation_flags(CREATE_NO_WINDOW.0 | BELOW_NORMAL_PRIORITY_CLASS.0).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    match c.status() {
        Ok(_) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("smooth-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    #[test]
    fn only_a_folder_for_temporary_files_is_emptied() {
        assert!(is_temp(Path::new(r"C:\Users\a\AppData\Local\Temp")) && is_temp(Path::new(r"D:\tmp")));
        for p in [r"C:\", r"C:\Users\a", r"C:\Temp\Work", "Temp"] {
            assert!(!is_temp(Path::new(p)), "{p}");
        }
    }
    #[test]
    fn a_folder_goes_only_when_all_in_it_is_old() {
        let d = folder("old");
        for (f, n) in [("a.txt", 10), (r"in\b.txt", 20), (r"in\c.txt", 5)] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), vec![1; n]).unwrap();
        }
        let now = SystemTime::now();
        assert!(old_in(&d, now - OLD).is_empty());
        clean_in(&d, now - OLD);
        assert!(d.join("a.txt").is_file());
        let later = now + Duration::from_secs(60);
        assert_eq!(old_in(&d, later).iter().map(|f| f.1).sum::<u64>(), 35);
        // One file somebody has just written keeps its neighbours.
        std::fs::File::options().write(true).open(d.join(r"in\c.txt")).unwrap().set_modified(later + Duration::from_secs(60)).unwrap();
        clean_in(&d, later);
        assert!(!d.join("a.txt").exists() && d.join(r"in\b.txt").is_file());
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn no_disk_and_no_part_of_windows_is_made_smaller() {
        for p in [r"D:\Steam\steamapps\common\Game", r"C:\Program Files\App", r"C:\Users\a\Videos", r"D:\Games", "D:/Games/"] {
            assert!(may_shrink(p), "{p}");
        }
        for p in [r"C:\", "C:", "", r"C:\Windows", r"C:\WINDOWS\System32", r"C:\Program Files", r"C:\Users", r"C:\Users\a", r"\\server\share\x", r"C:\x\..\Windows", "Games"] {
            assert!(!may_shrink(p), "{p}");
        }
    }
    #[test]
    fn a_folder_gets_smaller_and_back_without_losing_a_byte() {
        let d = folder("small");
        let text = "the same line again and again\r\n".repeat(20_000);
        std::fs::write(d.join("a.txt"), &text).unwrap();
        let (all, before) = measure(&d);
        assert_eq!(all, text.len() as u64);
        shrink(&d.to_string_lossy(), true).unwrap();
        let (same, small) = measure(&d);
        assert_eq!(same, all);
        assert!(small < before / 2, "{small} of {before}");
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), text);
        shrink(&d.to_string_lossy(), false).unwrap();
        assert!(measure(&d).1 >= all);
        assert_eq!(std::fs::read_to_string(d.join("a.txt")).unwrap(), text);
        std::fs::remove_dir_all(d).unwrap();
    }
}
