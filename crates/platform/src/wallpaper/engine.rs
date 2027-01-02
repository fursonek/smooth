//! Wallpaper Engine can change scenes before replacing the still picture Windows reports.
use super::Picture;
use crate::{files, image, util, Post};
use smooth_core::color::{self, Color};
use smooth_core::wallpaper::engine::{is_override, preview_name, project, Selection};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{LazyLock, Mutex};
use std::time::SystemTime;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Registry::HKEY_CURRENT_USER;

fn local(path: &Path) -> bool {
    path.is_absolute() && matches!(path.components().next(), Some(Component::Prefix(p)) if matches!(p.kind(), Prefix::Disk(_)))
}

fn engine_directory() -> Option<PathBuf> {
    let exe = util::reg_text(HKEY_CURRENT_USER, r"Software\WallpaperEngine", "installPath")?;
    let path = Path::new(&exe);
    local(path).then_some(path.parent()?.to_path_buf())
}

/// Resolve the player we already have. Do not start it to query the desktop.
fn engine_running(dir: &Path) -> bool {
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let Ok(h) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return false };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(h, &mut entry).is_ok();
        let mut found = false;
        while more {
            let name = util::text(&entry.szExeFile);
            if (name.eq_ignore_ascii_case("wallpaper64.exe") || name.eq_ignore_ascii_case("wallpaper32.exe"))
                && util::process_path(entry.th32ProcessID).is_some_and(|p| p.eq_ignore_ascii_case(&dir.join(&name).to_string_lossy()))
            {
                found = true;
                break;
            }
            more = Process32NextW(h, &mut entry).is_ok();
        }
        let _ = CloseHandle(h);
        found
    }
}

fn stamp(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = path.metadata().ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn watch_files<T: PartialEq + Send + 'static>(dir: &Path, snapshot: impl Fn(&Path) -> T + Send + 'static, post: Post<()>) -> Option<files::Watch> {
    let folder = dir.to_owned();
    let mut last = snapshot(dir);
    files::watch(dir, move || {
        let now = snapshot(&folder);
        if now != last {
            last = now;
            post(());
        }
    })
}

fn stills(dir: &Path) -> Vec<(PathBuf, SystemTime, u64)> {
    let Ok(entries) = std::fs::read_dir(dir) else { return vec![] };
    let mut files = vec![];
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.eq_ignore_ascii_case("TranscodedWallpaper") || is_override(&name) {
            let path = entry.path();
            if let Some((time, size)) = stamp(&path) {
                files.push((path, time, size));
            }
        }
    }
    files.sort_unstable();
    files
}

/// Keep the handles on the desktop worker. No polling or player launch.
pub(super) fn watch(post: Post<()>) -> [Option<files::Watch>; 3] {
    let Some(dir) = engine_directory() else { return [None, None, None] };
    let config = watch_files(&dir, |d| stamp(&d.join("config.json")), post.clone());
    let playlist = watch_files(&dir.join("bin"), |d| stamp(&d.join("playliststate.bin")), post.clone());
    let photos = std::env::var_os("APPDATA").and_then(|roaming| {
        let themes = PathBuf::from(roaming).join(r"Microsoft\Windows\Themes");
        watch_files(&themes, stills, post)
    });
    [config, playlist, photos]
}

fn read(path: &Path) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut data = vec![];
    std::fs::File::open(path).ok()?.take(8 << 20).read_to_end(&mut data).ok()?;
    Some(data)
}

/// Use the preview for the accent only, until Windows has the new still.
pub fn preview_accent(picture: &Picture, monitor: isize) -> Option<Color> {
    static SELECTED: LazyLock<Mutex<Selection>> = LazyLock::new(Default::default);
    let Picture::File(still, _) = picture else { return None };
    let still = Path::new(still);
    if !is_override(still.file_name()?.to_str()?) {
        return None;
    }
    let dir = engine_directory()?;
    let config = dir.join("config.json");
    let saved = stamp(&config)?.0;
    let state = dir.join("bin/playliststate.bin");
    let latest = stamp(&state).map(|s| s.0).filter(|t| *t > saved);
    let bytes = latest.and_then(|_| read(&state));
    let main = util::monitors().into_iter().find(|m| m.id == monitor && m.primary)?;
    let names = util::monitor_names();
    let device = names.get(&main.name).map_or("", |n| n.path.as_str());
    let (file, changed) = project(&read(&config)?, device, &main.name, saved, bytes.as_deref().zip(latest))?;
    if !local(&file) || !SELECTED.lock().ok()?.needs_preview(&file, changed, stamp(still)?.0) || !engine_running(&dir) {
        return None;
    }
    let folder = file.parent()?;
    let preview = folder.join(preview_name(&read(&folder.join("project.json"))?)?);
    let p = image::load(preview.to_str()?, 480).ok()?;
    color::accent(&p.rgba())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    #[test]
    fn same_name_rewrites_and_replacements_wake_the_watcher() {
        let dir = std::env::temp_dir().join(format!("smooth-live-{:?}", windows::core::GUID::new().unwrap()));
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("WallpaperEngineOverride_randomTEST.jpg");
        std::fs::write(&file, "old").unwrap();
        let (tx, rx) = mpsc::channel();
        let guard = watch_files(
            &dir,
            stills,
            Arc::new(move |_| {
                let _ = tx.send(());
            }),
        )
        .unwrap();
        let mut ready = false;
        for n in 1..=50 {
            std::fs::write(&file, "next".repeat(n)).unwrap();
            if rx.recv_timeout(Duration::from_millis(50)).is_ok() {
                ready = true;
                break;
            }
        }
        assert!(ready);
        while rx.recv_timeout(Duration::from_millis(120)).is_ok() {}
        let temp = dir.join("other");
        std::fs::write(&temp, "completely different").unwrap();
        assert!(rx.recv_timeout(Duration::from_millis(180)).is_err());
        std::fs::rename(temp, &file).unwrap();
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        drop(guard);
        std::fs::remove_file(file).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }
}
