//! The desktop picture: which it is, what it looks like, and changing it.
use crate::image::{self, Pixels};
use crate::util::{take, thread};
use crate::Post;
use windows::core::*;
use windows::Win32::Foundation::{RECT, WAIT_OBJECT_0};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};
use windows::Win32::UI::Shell::*;
mod reveal;

fn desktop() -> Result<IDesktopWallpaper> {
    unsafe { CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL) }
}

/// The screen at a point of the desktop, by the name this interface has for it.
fn monitor(d: &IDesktopWallpaper, x: i32, y: i32) -> Option<HSTRING> {
    unsafe {
        let all: Vec<HSTRING> = (0..d.GetMonitorDevicePathCount().ok()?).filter_map(|i| Some(HSTRING::from(take(d.GetMonitorDevicePathAt(i).ok()?)))).collect();
        let rects: Vec<RECT> = all.iter().map(|m| d.GetMonitorRECT(m).unwrap_or_default()).collect();
        rects.iter().position(|r| holds(r, x, y)).map(|i| all[i].clone())
    }
}
fn holds(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// The picture shown at a point of the desktop, or a plain colour if there is none.
pub enum Picture {
    File(String),
    Colour(u8, u8, u8),
}
pub fn current(x: i32, y: i32) -> Picture {
    let read = || -> Result<Picture> {
        unsafe {
            let d = desktop()?;
            let mut path = monitor(&d, x, y).and_then(|m| d.GetWallpaper(&m).ok()).map(take).unwrap_or_default();
            if path.is_empty() {
                path = d.GetWallpaper(PCWSTR::null()).map(take).unwrap_or_default();
            }
            if !path.is_empty() && std::path::Path::new(&path).is_file() {
                return Ok(Picture::File(path));
            }
            // Live wallpapers leave a copy of a frame here, and so does Windows itself.
            if let Some(a) = std::env::var_os("APPDATA") {
                let p = std::path::Path::new(&a).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
                if !path.is_empty() && p.is_file() {
                    return Ok(Picture::File(p.to_string_lossy().into_owned()));
                }
            }
            let c = d.GetBackgroundColor()?.0;
            Ok(Picture::Colour(c as u8, (c >> 8) as u8, (c >> 16) as u8))
        }
    };
    read().unwrap_or(Picture::Colour(20, 22, 30))
}

/// The desktop at `w`×`h`, cropped the way Windows fills the screen.
pub fn pixels(p: &Picture, w: u32, h: u32) -> Pixels {
    let plain = |r: u8, g: u8, b: u8| Pixels { w, h, bgra: [b, g, r, 255].repeat((w * h) as usize) };
    match p {
        Picture::Colour(r, g, b) => plain(*r, *g, *b),
        Picture::File(f) => match image::load(f, w.max(h) * 2) {
            Ok(i) => crop(&i, w, h),
            Err(_) => plain(20, 22, 30),
        },
    }
}
fn crop(i: &Pixels, w: u32, h: u32) -> Pixels {
    let k = (w as f32 / i.w as f32).max(h as f32 / i.h as f32);
    let (sw, sh) = ((w as f32 / k) as u32, (h as f32 / k) as u32);
    let (x, y) = ((i.w - sw.min(i.w)) / 2, (i.h - sh.min(i.h)) / 2);
    let mut out = Vec::with_capacity((w * h * 4) as usize);
    for r in 0..h {
        let sy = (y + (r as f32 / k) as u32).min(i.h - 1);
        for c in 0..w {
            let sx = (x + (c as f32 / k) as u32).min(i.w - 1);
            let at = ((sy * i.w + sx) * 4) as usize;
            out.extend_from_slice(&i.bgra[at..at + 4]);
        }
    }
    Pixels { w, h, bgra: out }
}

/// Reports possible wallpaper changes. Slideshow changes are not broadcast reliably, but Windows writes
/// them to this registry key.
pub fn watch(post: Post<()>) {
    thread("desktop", move || unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!(r"Control Panel\Desktop"), None, KEY_NOTIFY, &mut k).is_err() {
            return;
        }
        let Ok(e) = CreateEventW(None, false, false, None) else { return };
        let arm = || RegNotifyChangeKeyValue(k, false, REG_NOTIFY_CHANGE_LAST_SET, Some(e), true).is_ok();
        if !arm() {
            return;
        }
        while WaitForSingleObject(e, INFINITE) == WAIT_OBJECT_0 {
            // One change is written in several steps, so wait for it to settle.
            loop {
                if !arm() {
                    return;
                }
                if WaitForSingleObject(e, 500) != WAIT_OBJECT_0 {
                    break;
                }
            }
            post(());
        }
    });
}

/// Commit the new desktop behind the reveal. Other wallpaper positions keep
/// Windows' own layout to avoid briefly showing the wrong crop.
pub fn change(path: &str, screen: &crate::util::Monitor, duration: std::time::Duration) -> bool {
    // A missing display must not turn a per-screen action into a change on every monitor.
    let Ok(d) = desktop() else { return false };
    let Some(m) = monitor(&d, screen.x + screen.w / 2, screen.y + screen.h / 2) else { return false };
    let reveal = if !duration.is_zero() && unsafe { d.GetPosition() }.ok() == Some(DWPOS_FILL) {
        unsafe { d.GetWallpaper(&m) }.ok().map(take).filter(|p| !p.is_empty() && !p.eq_ignore_ascii_case(path)).and_then(|previous| reveal::Reveal::prepare(&previous, path, screen).ok())
    } else {
        None
    };
    if unsafe { d.SetWallpaper(&m, &HSTRING::from(path)) }.is_err() {
        return false;
    }
    if let Some(layer) = reveal {
        let _ = layer.play(screen, duration);
    }
    true
}

/// Resolve the default only when opening the picker or its settings. Honour redirected Pictures folders.
pub fn folder(configured: &str) -> std::path::PathBuf {
    use std::path::PathBuf;
    if !configured.is_empty() {
        return PathBuf::from(configured);
    }
    static DEFAULT: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DEFAULT
        .get_or_init(|| {
            let pictures = unsafe { SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DONT_VERIFY, None).ok().map(take) };
            pictures
                .filter(|s| !s.is_empty())
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("USERPROFILE").map(|p| PathBuf::from(p).join("Pictures")))
                .unwrap_or_else(crate::util::data_dir)
                .join("Wallpapers")
        })
        .clone()
}

/// A single level of the configured folder. Don't fall back to the active file's siblings.
pub fn choices(configured: &str) -> std::io::Result<Vec<String>> {
    let entries = match std::fs::read_dir(folder(configured)) {
        Err(e) if configured.is_empty() && e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        entries => entries?,
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|f| f.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|f| f.path().into_os_string().into_string().ok())
        .filter(|p| smooth_core::wallpaper::is_image_path(p))
        .collect();
    files.sort_by_cached_key(|p| p.to_lowercase());
    Ok(files)
}

/// Copy off the UI thread. Publish only completed files and never replace another wallpaper.
pub fn import(configured: &str, source: &str) -> std::io::Result<String> {
    use std::fs::{self, File};
    use std::io::{self, ErrorKind};
    use std::path::Path;
    use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, ERROR_FILE_EXISTS};
    use windows::Win32::Storage::FileSystem::MoveFileW;

    let src = Path::new(source);
    if !smooth_core::wallpaper::is_image_path(source) || !src.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let dir = folder(configured);
    if configured.is_empty() {
        fs::create_dir_all(&dir)?;
    }
    let name = src.file_name().ok_or(ErrorKind::InvalidInput)?;
    let mut dest = dir.join(name);
    if dest.is_file() && fs::canonicalize(src)? == fs::canonicalize(&dest)? {
        return Ok(dest.to_string_lossy().into_owned());
    }

    // A large image may take a while to copy. A scan during that time ignores the staging file.
    let mut input = File::open(src)?;
    let mut seq = 0u32;
    let (tmp, mut output) = loop {
        let path = dir.join(format!(".smooth-{}-{seq}.part", std::process::id()));
        match File::create_new(&path) {
            Ok(f) => break (path, f),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => seq += 1,
            Err(e) => return Err(e),
        }
    };
    let publish = || -> io::Result<String> {
        io::copy(&mut input, &mut output)?;
        drop(output);
        let stem = src.file_stem().ok_or(ErrorKind::InvalidInput)?.to_string_lossy();
        let ext = src.extension().ok_or(ErrorKind::InvalidInput)?.to_string_lossy();
        let from = HSTRING::from(tmp.as_os_str());
        let mut suffix = 2;
        loop {
            // MoveFileW fails if the destination already exists, including concurrent imports.
            match unsafe { MoveFileW(&from, &HSTRING::from(dest.as_os_str())) } {
                Ok(()) => return Ok(dest.to_string_lossy().into_owned()),
                Err(e) if e.code() == ERROR_FILE_EXISTS.to_hresult() || e.code() == ERROR_ALREADY_EXISTS.to_hresult() => {
                    dest = dir.join(format!("{stem} ({suffix}).{ext}"));
                    suffix += 1;
                }
                Err(e) => return Err(io::Error::other(e.message())),
            }
        }
    };
    let result = publish();
    if result.is_err() {
        let _ = fs::remove_file(tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn picker_is_scoped_and_import_is_non_destructive() {
        let root = std::env::temp_dir().join(format!("smooth-walls-{}-{}", std::process::id(), crate::util::now()));
        fs::create_dir(&root).unwrap();
        let dir = root.join("Album");
        let configured = dir.to_str().unwrap();
        assert!(choices(configured).is_err());
        fs::create_dir(&dir).unwrap();
        fs::create_dir(dir.join("folder.jpg")).unwrap();
        fs::write(dir.join("folder.jpg").join("nested.png"), b"hidden").unwrap();
        fs::write(dir.join("notes.txt"), b"notes").unwrap();
        fs::write(dir.join("still.mp4.part"), b"incomplete").unwrap();
        let src = root.join("Sky.JPG");
        fs::write(&src, b"original").unwrap();
        assert!(choices(configured).unwrap().is_empty());
        let image = import(configured, src.to_str().unwrap()).unwrap();
        assert_eq!(image, dir.join("Sky.JPG").to_str().unwrap());
        assert_eq!(import(configured, &image).unwrap(), image);
        fs::write(&src, b"different").unwrap();
        let another = import(configured, src.to_str().unwrap()).unwrap();
        assert_eq!(another, dir.join("Sky (2).JPG").to_str().unwrap());
        assert_eq!(fs::read(&image).unwrap(), b"original");
        assert_eq!(fs::read(&another).unwrap(), fs::read(&src).unwrap());
        let movie = dir.join("雨.mP4");
        fs::write(&movie, b"unsupported").unwrap();
        assert!(import(configured, movie.to_str().unwrap()).is_err());
        assert!(import(configured, dir.join("notes.txt").to_str().unwrap()).is_err());
        assert_eq!(choices(configured).unwrap(), [another, image]);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_point_belongs_to_one_screen() {
        // A main screen above two others, as Windows numbers the desktop.
        let screens = [(0, 0, 2560, 1440), (-640, 1440, 1280, 2520), (1280, 1440, 3200, 2520)].map(|(left, top, right, bottom)| RECT { left, top, right, bottom });
        let at = |x, y| screens.iter().enumerate().filter(|(_, r)| holds(r, x, y)).map(|(n, _)| n).collect::<Vec<_>>();
        assert_eq!([at(1280, 720), at(320, 1980), at(2240, 1980)], [[0], [1], [2]]);
        assert_eq!((at(1279, 1440), at(1280, 1440)), (vec![1], vec![2]), "the edge between two screens");
        assert!(at(-700, 0).is_empty());
    }
}
