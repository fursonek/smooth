//! Windows mouse cursor theme management: managed storage under `%LOCALAPPDATA%\Smooth\cursors`,
//! registry read/backup/apply/restore via `HKCU\Control Panel\Cursors`, live activation via
//! `SystemParametersInfoW(SPI_SETCURSORS)`, and cursor preview decoding (`.cur` & `.ani`).
use crate::explorer::ensure_subdir;
use crate::image::Pixels;
use crate::util::{now, reg_delete, reg_set_text, reg_text};
use smooth_core::cursors::{duplicate_name, parse_cur_preview, slugify_id, CursorLibrary, CursorRole, CursorTheme};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const REG_CURSORS: &str = r"Control Panel\Cursors";

pub fn cursors_root() -> std::result::Result<PathBuf, String> {
    ensure_subdir("cursors")
}

pub fn theme_dir(id: &str) -> std::result::Result<PathBuf, String> {
    let dir = cursors_root()?.join("themes").join(id);
    fs::create_dir_all(&dir).map_err(|e| format!("Could not create theme folder: {e}"))?;
    Ok(dir)
}

pub fn theme_cursor_path(theme: &CursorTheme, role: CursorRole) -> Option<PathBuf> {
    let file = theme.role_file(role)?;
    let root = cursors_root().ok()?;
    Some(root.join("themes").join(&theme.id).join(file))
}

fn library_path() -> std::result::Result<PathBuf, String> {
    Ok(cursors_root()?.join("library.json"))
}

pub fn load_library() -> CursorLibrary {
    let Ok(path) = library_path() else { return CursorLibrary::default() };
    let Ok(text) = fs::read_to_string(path) else { return CursorLibrary::default() };
    serde_json::from_str(&text).unwrap_or_default()
}

pub fn save_library(lib: &CursorLibrary) -> std::result::Result<(), String> {
    let path = library_path()?;
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(lib).map_err(|e| format!("Serialize error: {e}"))?;
    fs::write(&tmp, json).map_err(|e| format!("Could not write cursor library: {e}"))?;
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path).map_err(|e| format!("Could not save cursor library: {e}"))?;
    Ok(())
}

/// Read the currently configured Windows cursor paths from `HKCU\Control Panel\Cursors`.
pub fn read_active_scheme() -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    if let Some(scheme_name) = reg_text(HKEY_CURRENT_USER, REG_CURSORS, "") {
        map.insert("".into(), scheme_name);
    }
    for role in CursorRole::ALL {
        let val = reg_text(HKEY_CURRENT_USER, REG_CURSORS, role.reg_value()).unwrap_or_default();
        map.insert(role.reg_value().into(), val);
    }
    map
}

/// Recursively collect all `.cur` and `.ani` files from a folder.
pub fn scan_cursor_folder(folder: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::from(folder)];
    let mut visited = 0usize;
    while let Some(dir) = stack.pop() {
        if visited > 200 || out.len() > 500 {
            break;
        }
        visited += 1;
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for de in rd.flatten() {
            let p = de.path();
            if p.is_dir() {
                stack.push(p);
            } else if is_cursor_file(&p) {
                out.push(p.to_string_lossy().into_owned());
            }
        }
    }
    out.sort();
    out
}

pub fn is_cursor_file(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("cur") || e.eq_ignore_ascii_case("ani"))
}

/// Save a theme into Smooth's managed cursor directory, copying every assigned `.cur`/`.ani` file.
pub fn save_theme(
    name: &str,
    description: &str,
    assignments: &BTreeMap<CursorRole, String>,
    existing_id: Option<&str>,
) -> std::result::Result<CursorTheme, String> {
    let clean_name = name.trim();
    if clean_name.is_empty() {
        return Err("Enter a theme name".into());
    }
    if assignments.is_empty() {
        return Err("Assign at least one cursor file".into());
    }
    let mut lib = load_library();
    let base_id = existing_id.map(str::to_string).unwrap_or_else(|| {
        let slug = slugify_id(clean_name);
        if !lib.themes.iter().any(|t| t.id == slug) {
            slug
        } else {
            let mut n = 2;
            while lib.themes.iter().any(|t| t.id == format!("{slug}-{n}")) {
                n += 1;
            }
            format!("{slug}-{n}")
        }
    });
    let dir = theme_dir(&base_id)?;
    let mut roles = BTreeMap::new();
    for (role, src_path) in assignments {
        let src = Path::new(src_path);
        if !src.exists() {
            return Err(format!("Cursor file not found: {src_path}"));
        }
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("cur").to_ascii_lowercase();
        let file_name = format!("{}.{}", role.reg_value().to_ascii_lowercase(), ext);
        let dst = dir.join(&file_name);
        if !src.eq(&dst) {
            fs::copy(src, &dst).map_err(|e| format!("Could not copy {}: {e}", role.label()))?;
        }
        roles.insert(role.id().into(), file_name);
    }
    let theme = CursorTheme {
        id: base_id.clone(),
        name: clean_name.to_string(),
        description: description.trim().to_string(),
        created_at: now(),
        roles,
    };
    if let Some(pos) = lib.themes.iter().position(|t| t.id == base_id) {
        lib.themes[pos] = theme.clone();
    } else {
        lib.themes.push(theme.clone());
    }
    save_library(&lib)?;
    Ok(theme)
}

pub fn delete_theme(id: &str) -> std::result::Result<CursorLibrary, String> {
    let mut lib = load_library();
    lib.themes.retain(|t| t.id != id);
    if lib.active_id.as_deref() == Some(id) {
        lib.active_id = None;
    }
    if let Ok(root) = cursors_root() {
        let dir = root.join("themes").join(id);
        if dir.exists() {
            let _ = fs::remove_dir_all(dir);
        }
    }
    save_library(&lib)?;
    Ok(lib)
}

pub fn duplicate_theme(id: &str) -> std::result::Result<(CursorTheme, CursorLibrary), String> {
    let mut lib = load_library();
    let Some(orig) = lib.themes.iter().find(|t| t.id == id).cloned() else {
        return Err("Theme not found".into());
    };
    let names: Vec<String> = lib.themes.iter().map(|t| t.name.clone()).collect();
    let new_name = duplicate_name(&names, &orig.name);
    let slug = slugify_id(&new_name);
    let mut new_id = slug.clone();
    let mut n = 2;
    while lib.themes.iter().any(|t| t.id == new_id) {
        new_id = format!("{slug}-{n}");
        n += 1;
    }
    let src_dir = cursors_root()?.join("themes").join(&orig.id);
    let dst_dir = theme_dir(&new_id)?;
    for file in orig.roles.values() {
        let s = src_dir.join(file);
        let d = dst_dir.join(file);
        if s.exists() {
            fs::copy(&s, &d).map_err(|e| format!("Could not duplicate cursor file: {e}"))?;
        }
    }
    let copy = CursorTheme { id: new_id, name: new_name, description: orig.description, created_at: now(), roles: orig.roles };
    lib.themes.push(copy.clone());
    save_library(&lib)?;
    Ok((copy, lib))
}

/// Apply a saved cursor theme directly to Windows and notify the OS immediately.
pub fn apply_theme(theme: &CursorTheme) -> std::result::Result<CursorLibrary, String> {
    let mut lib = load_library();
    if lib.backup.is_none() {
        lib.backup = Some(read_active_scheme());
    }
    let root = cursors_root()?;
    let tdir = root.join("themes").join(&theme.id);
    for role in CursorRole::ALL {
        let reg_name = role.reg_value();
        if let Some(file) = theme.role_file(role) {
            let full = tdir.join(file);
            if !full.exists() {
                return Err(format!("Missing managed cursor file for {}", role.label()));
            }
            reg_set_text(HKEY_CURRENT_USER, REG_CURSORS, reg_name, &full.to_string_lossy())
                .map_err(|e| format!("Could not update Windows cursor registry for {}: {}", role.label(), e.message()))?;
        } else if let Some(backup_val) = lib.backup.as_ref().and_then(|b| b.get(reg_name)) {
            let _ = reg_set_text(HKEY_CURRENT_USER, REG_CURSORS, reg_name, backup_val);
        }
    }
    let _ = reg_set_text(HKEY_CURRENT_USER, REG_CURSORS, "", &format!("Smooth — {}", theme.name));
    let _ = reg_set_text(HKEY_CURRENT_USER, REG_CURSORS, "Scheme Source", "1");
    notify_cursors_changed()?;
    lib.active_id = Some(theme.id.clone());
    save_library(&lib)?;
    Ok(lib)
}

/// Restore the original Windows cursor configuration (from backup if available, or Windows Default).
pub fn restore_defaults() -> std::result::Result<CursorLibrary, String> {
    let mut lib = load_library();
    if let Some(backup) = &lib.backup {
        for role in CursorRole::ALL {
            let k = role.reg_value();
            if let Some(v) = backup.get(k) {
                let _ = reg_set_text(HKEY_CURRENT_USER, REG_CURSORS, k, v);
            }
        }
        let scheme = backup.get("").map(String::as_str).unwrap_or("Windows Default");
        let _ = reg_set_text(HKEY_CURRENT_USER, REG_CURSORS, "", scheme);
    } else {
        for role in CursorRole::ALL {
            let _ = reg_set_text(HKEY_CURRENT_USER, REG_CURSORS, role.reg_value(), "");
        }
        let _ = reg_set_text(HKEY_CURRENT_USER, REG_CURSORS, "", "Windows Default");
        reg_delete(HKEY_CURRENT_USER, REG_CURSORS, "Scheme Source");
    }
    notify_cursors_changed()?;
    lib.active_id = None;
    save_library(&lib)?;
    Ok(lib)
}

fn notify_cursors_changed() -> std::result::Result<(), String> {
    unsafe {
        SystemParametersInfoW(SPI_SETCURSORS, 0, None, SPIF_UPDATEINIFILE | SPIF_SENDCHANGE)
            .map_err(|e| format!("Windows did not reload cursors: {}", e.message()))
    }
}

/// Decode a `.cur` or `.ani` file into premultiplied BGRA pixels for previewing in Smooth.
/// Uses the pure Rust parser first and falls back to `LoadImageW` + `DrawIconEx` if needed.
pub fn load_cursor_preview(path: &str) -> Option<Pixels> {
    let bytes = fs::read(path).ok()?;
    if let Some((w, h, bgra)) = parse_cur_preview(&bytes) {
        return Some(Pixels { w, h, bgra });
    }
    load_cursor_via_gdi(path, 48)
}

/// Decode all animation frames (plus per-frame delay in ms) for an `.ani` cursor,
/// or a single-frame vector for a static `.cur` cursor.
pub fn load_cursor_frames(path: &str) -> Vec<(Pixels, u32)> {
    if let Ok(bytes) = fs::read(path) {
        if let Some(frames) = smooth_core::cursors::parse_ani_all_frames(&bytes) {
            return frames.into_iter().map(|f| (Pixels { w: f.w, h: f.h, bgra: f.bgra }, f.delay_ms)).collect();
        }
        if let Some((w, h, bgra)) = parse_cur_preview(&bytes) {
            return vec![(Pixels { w, h, bgra }, 0)];
        }
    }
    load_cursor_via_gdi(path, 64).map_or_else(Vec::new, |p| vec![(p, 0)])
}

fn load_cursor_via_gdi(path: &str, size: i32) -> Option<Pixels> {
    unsafe {
        let hicon = LoadImageW(None, &HSTRING::from(path), IMAGE_CURSOR, size, size, LR_LOADFROMFILE | LR_DEFAULTSIZE).ok()?;
        let hicon = HICON(hicon.0);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: size,
                biHeight: -size,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0);
        let Ok(bmp) = bmp else {
            let _ = DeleteDC(dc);
            let _ = ReleaseDC(None, screen);
            let _ = DestroyCursor(HCURSOR(hicon.0));
            return None;
        };
        let old = SelectObject(dc, bmp.into());
        let len = (size * size * 4) as usize;
        std::ptr::write_bytes(bits as *mut u8, 0, len);
        let _ = DrawIconEx(dc, 0, 0, hicon, size, size, 0, None, DI_NORMAL);
        let mut bgra = vec![0u8; len];
        std::ptr::copy_nonoverlapping(bits as *const u8, bgra.as_mut_ptr(), len);
        // Premultiply alpha for Direct2D.
        for px in bgra.chunks_exact_mut(4) {
            let af = px[3] as f32 / 255.0;
            px[0] = (px[0] as f32 * af).round() as u8;
            px[1] = (px[1] as f32 * af).round() as u8;
            px[2] = (px[2] as f32 * af).round() as u8;
        }
        SelectObject(dc, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(dc);
        let _ = ReleaseDC(None, screen);
        let _ = DestroyCursor(HCURSOR(hicon.0));
        Some(Pixels { w: size as u32, h: size as u32, bgra })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_real_windows_cur_and_ani_files() {
        let cur = r"C:\Windows\Cursors\aero_arrow.cur";
        if Path::new(cur).exists() {
            let frames = load_cursor_frames(cur);
            assert!(!frames.is_empty(), "expected static .cur frame");
            assert!(frames[0].0.w > 0 && frames[0].0.h > 0);
        }
        let ani = r"C:\Windows\Cursors\aero_busy.ani";
        if Path::new(ani).exists() {
            let frames = load_cursor_frames(ani);
            assert!(frames.len() >= 2, "expected multiple frames for animated .ani, got {}", frames.len());
            assert!(frames[0].1 >= 20, "expected valid frame delay in ms, got {}", frames[0].1);
        }
    }
}
