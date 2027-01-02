//! The programs of WinRust next to this one. Its task manager needs nothing from us: WinRust tells Windows to start it
//! wherever `taskmgr.exe` is asked for.
use crate::{util, web};
use smooth_core::winrust::options::{self, Change, File, Look, Options};
use smooth_core::{store, winrust};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{CloseHandle, LPARAM, WPARAM};
use windows::Win32::Storage::FileSystem::FILE_SHARE_READ;
use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, RegisterWindowMessageW, HWND_BROADCAST, SW_HIDE};

/// Which of its parts are installed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Parts {
    pub settings: bool,
    pub search: bool,
}
pub fn parts() -> Parts {
    Parts { settings: settings().is_some(), search: part(r"rs-search\rs.exe").is_some() }
}

/// Only an administrator can write there, so nobody else puts a program in its place.
fn part(of: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("ProgramFiles")?).join(of)).filter(|p| p.is_file())
}
/// The program that stands in for the settings of Windows.
pub fn settings() -> Option<String> {
    part(r"rust-settings\rust-settings.exe").map(|p| p.to_string_lossy().into_owned())
}

const TASKS: &str = "rtaskmgr-win32.exe";
/// Its programs with a window of their own.
const PROGRAMS: [(&str, &str); 5] = [
    ("Task Manager", r"rtaskmgr\rtaskmgr-win32.exe"),
    ("File manager", r"winrust-files\rs-files.exe"),
    ("Disk analysis", r"winrust-disk\wiztree.exe"),
    ("Photo viewer", r"photoview\photoview.exe"),
    ("Shortcuts", r"rust-shortcuts\rust-shortcuts.exe"),
];

/// The folders its settings are in: for all users, and for this one.
struct Folders {
    all: PathBuf,
    own: PathBuf,
}
impl Folders {
    fn usual() -> Option<Folders> {
        let dir = |v| std::env::var_os(v).map(PathBuf::from).filter(|p| p.is_absolute());
        Some(Folders { all: dir("ProgramData")?, own: dir("APPDATA")? })
    }
    fn file(&self, f: File) -> PathBuf {
        let (all, name) = f.place();
        if all { &self.all } else { &self.own }.join(name)
    }
    /// One that is not there is empty. One that cannot be read must not be taken for that, or it would be lost.
    fn read(&self, f: File) -> std::io::Result<String> {
        match std::fs::read_to_string(self.file(f)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
            r => r,
        }
    }
    fn write(&self, f: File, text: &str) -> std::io::Result<()> {
        let at = self.file(f);
        // One for all users keeps its rights that way, and is a word or two.
        if f.place().0 {
            at.parent().map_or(Ok(()), std::fs::create_dir_all)?;
            std::fs::write(at, text)
        } else {
            store::write_atomic(&at, text.as_bytes())
        }
    }
    fn options(&self) -> Options {
        let read = |f| self.read(f).ok();
        Options {
            style: read(File::Style).zip(read(File::Looks)).and_then(|(s, l)| options::style(&s, &l)),
            air: read(File::Air).and_then(|t| options::air(&t)),
            corners: read(File::Corners).and_then(|t| options::corners(&t)),
            icons: read(File::Icons).and_then(|t| options::icons(&t)),
            task: read(File::Task).map(|t| options::task(&t)).unwrap_or_default(),
            left_out: read(File::LeftOut).map(|t| options::without(&t)),
            ..Default::default()
        }
    }
    fn dress(&self, l: Option<&Look>, before: &Path) -> Result<bool, String> {
        let said = |e: std::io::Error| e.to_string();
        let kept = std::fs::read_to_string(before).ok().and_then(|t| options::before(&t));
        let Some(l) = l else {
            let Some(kept) = kept else { return Ok(false) };
            for f in Look::FILES {
                match kept.get(f.place().1) {
                    Some(Some(t)) => self.write(f, t).map_err(said)?,
                    Some(None) => match std::fs::remove_file(self.file(f)) {
                        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.to_string()),
                        _ => {}
                    },
                    None => {}
                }
            }
            std::fs::remove_file(before).map_err(said)?;
            return Ok(true);
        };
        let now = Look::FILES.iter().map(|f| Ok((*f, self.read(*f)?))).collect::<std::io::Result<Vec<_>>>().map_err(said)?;
        if kept.is_none() {
            let all = now.iter().map(|(f, t)| (f.place().1.to_string(), self.file(*f).exists().then(|| t.clone()))).collect();
            store::write_atomic(before, options::before_text(&all).as_bytes()).map_err(said)?;
        }
        let mut changed = false;
        for (f, t) in now {
            let then = l.write(f, &t);
            if then != t {
                self.write(f, &then).map_err(said)?;
                changed = true;
            }
        }
        Ok(changed)
    }
    fn change(&self, c: &Change) -> Result<(), String> {
        let said = |e: std::io::Error| e.to_string();
        let now = self.read(c.file()).map_err(said)?;
        let then = c.write(&now).ok_or("This version of WinRust keeps it in another way")?;
        if then != now {
            self.write(c.file(), &then).map_err(said)?;
        }
        if let Some((f, t)) = c.also() {
            // Without that file there is nothing to take back.
            if !matches!(self.read(f).map_err(said)?.as_str(), "") {
                self.write(f, t).map_err(said)?;
            }
        }
        Ok(())
    }
}
/// What can be changed here, and its programs.
pub fn options() -> Options {
    let programs = PROGRAMS.iter().filter_map(|(n, p)| Some((*n, part(p)?.to_string_lossy().into_owned()))).collect();
    Options { programs, task_runs: util::runs(TASKS), ..Folders::usual().map(|f| f.options()).unwrap_or_default() }
}
/// Change one of its settings, and tell its windows.
pub fn change(c: &Change) -> Result<(), String> {
    // Two clicks in a row must not both start from the same text.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if c.file() == File::Task && util::runs(TASKS) {
        return Err("Close WinRust's Task Manager first, in the notification area too".into());
    }
    Folders::usual().ok_or("Its folder was not found")?.change(c)?;
    if !matches!(c.file(), File::Task | File::LeftOut) {
        tell();
    }
    Ok(())
}

/// Give its programs our look, or with `None` the one they had before. What was there is kept in a file of ours meanwhile.
pub fn dress(l: Option<&Look>) -> Result<(), String> {
    if l.is_some() && PROGRAMS.iter().all(|(_, p)| part(p).is_none()) && settings().is_none() {
        return Ok(());
    }
    let folders = Folders::usual().ok_or("Its folder was not found")?;
    let changed = folders.dress(l, &util::data_dir().join("winrust-before.json"))?;
    if changed {
        tell();
    }
    Ok(())
}
fn tell() {
    unsafe {
        let _ = PostMessageW(Some(HWND_BROADCAST), RegisterWindowMessageW(w!("WinRustStyleChanged")), WPARAM(0), LPARAM(0));
    }
}

/// Its newest installer from its own page, checked, as a file in a folder of its own.
pub fn fetch(dir: &Path) -> Result<PathBuf, String> {
    let said = |e: windows::core::Error| e.message();
    let i = winrust::installer(&web::get(winrust::NEWEST).map_err(said)?).ok_or("WinRust has no installer that could be checked")?;
    let b = web::fetch(&i.url, winrust::LARGEST as usize, |_| {}).map_err(said)?;
    if b.len() as u64 != i.size || util::sha256(&b) != i.sum {
        return Err("What arrived is not what was published".into());
    }
    let file = dir.join("WinRust.exe");
    std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&file, &b)).map_err(|e| e.to_string())?;
    Ok(file)
}
/// Let it install what Smooth works with, and wait for that. Windows asks whether it may.
pub fn install(file: &Path) -> Result<(), String> {
    // Nobody can change it as long as this is open.
    let held = std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ.0).open(file).map_err(|e| e.to_string())?;
    let (file, words) = (HSTRING::from(file), HSTRING::from(winrust::INSTALL));
    let mut s = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: windows::core::PCWSTR(file.as_ptr()),
        lpParameters: windows::core::PCWSTR(words.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    let mut code = 1;
    unsafe {
        ShellExecuteExW(&mut s).map_err(|e| e.message())?;
        WaitForSingleObject(s.hProcess, INFINITE);
        let _ = GetExitCodeProcess(s.hProcess, &mut code);
        let _ = CloseHandle(s.hProcess);
    }
    drop(held);
    if code == 0 {
        Ok(())
    } else {
        Err(r"Its installer could not finish. What went wrong is in C:\ProgramData\plugin-launcher\install.log".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::winrust::options::Style;
    #[test]
    fn changes_its_files_and_nothing_else() {
        let dir = std::env::temp_dir().join(format!("smooth-winrust-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let f = Folders { all: dir.join("all"), own: dir.join("own") };
        // Nothing there yet: what WinRust does without them.
        let o = f.options();
        assert_eq!((o.style, o.air, o.left_out), (Some(Style::Fixed(0)), Some(Default::default()), Some(vec![])));
        assert_eq!(o.task, Default::default());
        assert!(f.change(&Change::TaskTheme(1)).is_err() && !f.file(File::Task).exists());
        for c in [Change::Style(Style::Fixed(5)), Change::Colours(3), Change::Corners(2), Change::LeaveOut("D:\\Old".into())] {
            f.change(&c).unwrap();
        }
        let o = f.options();
        assert_eq!((o.style, o.air.unwrap().colours, o.corners, o.left_out.unwrap()), (Some(Style::Fixed(5)), 3, Some(2), vec!["D:\\Old".to_string()]));
        assert!(!f.file(File::Looks).exists());
        f.change(&Change::Style(Style::Windows)).unwrap();
        assert_eq!(f.options().style, Some(Style::Windows));
        f.change(&Change::Style(Style::Fixed(1))).unwrap();
        assert_eq!(f.options().style, Some(Style::Fixed(1)));
        // One that cannot be read stays as it is.
        let odd = [0xff, 0xfe, 0x41, 0x00];
        std::fs::write(f.file(File::LeftOut), odd).unwrap();
        assert!(f.options().left_out.is_none() && f.change(&Change::LeaveOut("x".into())).is_err());
        assert_eq!(std::fs::read(f.file(File::LeftOut)).unwrap(), odd);
        let _ = std::fs::remove_dir_all(dir);
    }
    #[test]
    fn puts_back_how_it_looked() {
        let dir = std::env::temp_dir().join(format!("smooth-dress-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (f, before) = (Folders { all: dir.join("all"), own: dir.join("own") }, dir.join("before.json"));
        f.write(File::Style, "ruby").unwrap();
        f.write(File::Colours, "bg=112233\n").unwrap();
        let look = |dark| Look { palette: smooth_core::color::Palette::new(dark, smooth_core::color::rgb(0x7aa2f7), 0.7), font: "Inter".into() };
        assert_eq!(f.dress(None, &before), Ok(false));
        assert_eq!(f.dress(Some(&look(true)), &before), Ok(true));
        assert_eq!(f.dress(Some(&look(true)), &before), Ok(false), "nothing new");
        assert_eq!(f.dress(Some(&look(false)), &before), Ok(true));
        assert_eq!((f.read(File::Style).unwrap().as_str(), f.read(File::Font).unwrap().as_str()), ("win11-light", "Inter"));
        assert_eq!(f.dress(None, &before), Ok(true));
        assert_eq!((f.read(File::Style).unwrap().as_str(), f.read(File::Colours).unwrap().as_str()), ("ruby", "bg=112233\n"));
        assert!(!f.file(File::Font).exists() && !f.file(File::Corners).exists() && !before.exists());
        let _ = std::fs::remove_dir_all(dir);
    }
    /// Reads those of this computer and changes nothing: `cargo test -p smooth-platform real_winrust -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn reads_the_real_winrust() {
        println!("{:#?}", options());
    }
}
