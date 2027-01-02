//! Wallpaper Engine, the program from Steam: the wallpapers it has, and telling it what to do. It hears a few words its makers
//! have documented, given to a second start of it.
use crate::util::{self, reg_text};
use smooth_core::engine::{belongs, chosen, project};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wallpaper {
    pub folder: String,
    pub title: String,
    /// Its picture; empty when it has none.
    pub preview: String,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Engine {
    pub exe: String,
    pub runs: bool,
    pub all: Vec<Wallpaper>,
    /// What each screen shows, as an index into those.
    pub now: Vec<(usize, usize)>,
}
impl Engine {
    pub fn on(&self, screen: usize) -> Option<usize> {
        self.now.iter().find(|n| n.0 == screen).map(|n| n.1)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    /// The folder of a wallpaper, for a screen.
    Show(String, usize),
    /// Let the picture of Windows be seen on a screen.
    Leave(usize),
    Pause,
    Play,
    Mute,
    Unmute,
}

fn exe() -> Option<PathBuf> {
    let p = PathBuf::from(reg_text(HKEY_CURRENT_USER, r"Software\WallpaperEngine", "installPath")?);
    p.is_file().then_some(p)
}
fn runs() -> bool {
    util::runs("wallpaper64.exe") || util::runs("wallpaper32.exe")
}
fn library(exe: &Path) -> Vec<Wallpaper> {
    let home = exe.parent().unwrap_or(exe);
    let mut dirs: Vec<PathBuf> = crate::apps::steam_libs().into_iter().map(|l| l.join(r"steamapps\workshop\content\431960")).collect();
    dirs.extend(["myprojects", "defaultprojects"].map(|d| home.join("projects").join(d)));
    let mut out = vec![];
    for d in dirs {
        let mut v: Vec<Wallpaper> = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|f| one(&f.path())).collect();
        v.sort_by_key(|w| w.title.to_lowercase());
        out.extend(v);
    }
    out
}
fn one(folder: &Path) -> Option<Wallpaper> {
    let p = project(&util::read(folder.join("project.json"))?)?;
    let preview = Some(folder.join(&p.preview)).filter(|f| !p.preview.is_empty() && f.is_file());
    let text = |p: &Path| p.to_string_lossy().replace('/', "\\");
    Some(Wallpaper { folder: text(folder), title: p.title, preview: preview.map(|p| text(&p)).unwrap_or_default() })
}
/// `None`: it is not installed.
pub fn read() -> Option<Engine> {
    let exe = exe()?;
    let all = library(&exe);
    let config = exe.parent().and_then(|d| util::read(d.join("config.json"))).unwrap_or_default();
    let used = chosen(&config, &std::env::var("USERNAME").unwrap_or_default());
    let now = used.into_iter().filter_map(|(n, f)| Some((n, all.iter().position(|w| belongs(&f, &w.folder))?))).collect();
    Some(Engine { exe: exe.to_string_lossy().into_owned(), runs: runs(), all, now })
}

fn words(c: &Cmd) -> Vec<String> {
    let v = match c {
        Cmd::Show(folder, n) => vec!["openWallpaper".into(), "-file".into(), format!("{folder}\\project.json"), "-monitor".into(), n.to_string()],
        Cmd::Leave(n) => vec!["closeWallpaper".into(), "-monitor".into(), n.to_string()],
        Cmd::Pause => vec!["pause".into()],
        Cmd::Play => vec!["play".into()],
        Cmd::Mute => vec!["mute".into()],
        Cmd::Unmute => vec!["unmute".into()],
    };
    ["-control".to_string()].into_iter().chain(v).collect()
}
/// It hears only while it runs, so it is started first for a wallpaper. Blocks until it has been told.
pub fn tell(c: &Cmd) -> Result<(), String> {
    let exe = exe().ok_or("Wallpaper Engine was not found")?;
    if !runs() {
        if !matches!(c, Cmd::Show(..)) {
            return Ok(());
        }
        // Through Windows, so that it does not get rights we may have.
        if !util::run(&exe.to_string_lossy(), "", false) {
            return Err("Wallpaper Engine did not start".into());
        }
        for _ in 0..20 {
            std::thread::sleep(Duration::from_millis(500));
            if runs() {
                break;
            }
        }
        // Its window on the desktop comes a little after its program.
        std::thread::sleep(Duration::from_secs(3));
    }
    let mut p = Command::new(&exe).args(words(c)).creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0).spawn().map_err(|e| e.to_string())?;
    for _ in 0..50 {
        if !matches!(p.try_wait(), Ok(None)) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_wallpaper_is_named_by_its_project() {
        assert_eq!(words(&Cmd::Show(r"D:\w 1\25".into(), 1)), ["-control", "openWallpaper", "-file", r"D:\w 1\25\project.json", "-monitor", "1"]);
        assert_eq!(words(&Cmd::Leave(0)), ["-control", "closeWallpaper", "-monitor", "0"]);
    }
    #[test]
    #[ignore]
    fn the_wallpapers_of_this_computer() {
        let e = read().unwrap();
        println!("{} {} {:?}", e.exe, e.runs, e.now);
        e.all.iter().for_each(|w| println!("{w:?}"));
    }
}
