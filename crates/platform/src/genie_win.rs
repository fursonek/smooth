//! Window pixel capture, restore-bounds recovery, visual hiding, modifier keys, and
//! Windows native minimize-animation suppression for 1:1 Genie animations.

use crate::image::Pixels;
use crate::util::{data_dir, hwnd};
use crate::wins::class;
use std::collections::HashSet;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use windows::core::{s, w, BOOL};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_TRANSITIONS_FORCEDISABLED};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::*;

/// `PW_RENDERFULLCONTENT` (Win8.1+): asks DWM to render DirectComposition/Electron/Chrome content.
const PW_RENDERFULLCONTENT: u32 = 0x0000_0002;
const MIN_ANIMATE_MARKER: &str = "min_animate.saved";

static HIDDEN: Mutex<Option<HashSet<isize>>> = Mutex::new(None);

fn print_window(w: HWND, dc: HDC, flags: u32) -> bool {
    type PrintWindowFn = unsafe extern "system" fn(HWND, HDC, u32) -> BOOL;
    static FN: OnceLock<Option<PrintWindowFn>> = OnceLock::new();
    let Some(f) = *FN.get_or_init(|| unsafe {
        let m = GetModuleHandleW(w!("user32.dll")).ok()?;
        let p = GetProcAddress(m, s!("PrintWindow"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, PrintWindowFn>(p))
    }) else {
        return false;
    };
    unsafe { f(w, dc, flags).as_bool() }
}

#[derive(Clone)]
pub struct CapturedWindow {
    pub w: u32,
    pub h: u32,
    /// Premultiplied BGRA8 pixels cropped to `DWMWA_EXTENDED_FRAME_BOUNDS`.
    pub bgra: Vec<u8>,
    /// Visible screen bounds `[left, top, right, bottom]` in physical pixels.
    pub rect: [i32; 4],
    /// Corner radius (px) of this window when captured (0 for square/maximized, 20 for MacCorners27).
    pub corner_radius: f32,
}

fn extended_bounds(w: windows::Win32::Foundation::HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe {
        if DwmGetWindowAttribute(w, DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32).is_err() {
            GetWindowRect(w, &mut r).ok()?;
        }
    }
    Some(r)
}

/// Returns the visible screen bounds `[left, top, right, bottom]` of window `h`.
/// When `h` is currently minimized (`IsIconic`), recovers the exact restore bounds via `GetWindowPlacement`.
pub fn window_rect(h: isize) -> Option<[i32; 4]> {
    let w = hwnd(h);
    unsafe {
        if !IsWindow(Some(w)).as_bool() {
            return None;
        }
        if !IsIconic(w).as_bool() {
            let r = extended_bounds(w)?;
            if r.right - r.left >= 20 && r.bottom - r.top >= 20 && r.left > -20000 && r.top > -20000 {
                return Some([r.left, r.top, r.right, r.bottom]);
            }
            return None;
        }
        let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(w, &mut wp).ok()?;
        let m = MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let has_mi = GetMonitorInfoW(m, &mut mi).as_bool();
        if wp.flags.contains(WPF_RESTORETOMAXIMIZED) && has_mi {
            let wk = mi.rcWork;
            if wk.right - wk.left >= 20 && wk.bottom - wk.top >= 20 {
                return Some([wk.left, wk.top, wk.right, wk.bottom]);
            }
        }
        let mut r = wp.rcNormalPosition;
        if has_mi {
            let ox = mi.rcWork.left - mi.rcMonitor.left;
            let oy = mi.rcWork.top - mi.rcMonitor.top;
            r.left += ox;
            r.right += ox;
            r.top += oy;
            r.bottom += oy;
        }
        if r.right - r.left >= 20 && r.bottom - r.top >= 20 {
            Some([r.left, r.top, r.right, r.bottom])
        } else {
            None
        }
    }
}

/// Is MacCorners27 running? It patches DWM, which rounds the corners of windows on screen and spoils `PrintWindow`.
fn corner_radius_active() -> bool {
    use std::time::{Duration, Instant};
    use windows::Win32::System::Diagnostics::ToolHelp::*;
    static ROUNDS: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut g = ROUNDS.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_none_or(|(t, _)| t.elapsed() > Duration::from_secs(5)) {
        let mut found = false;
        unsafe {
            if let Ok(s) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
                let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
                let mut more = Process32FirstW(s, &mut e).is_ok();
                while more {
                    let n = String::from_utf16_lossy(&e.szExeFile);
                    if n.trim_end_matches('\0').eq_ignore_ascii_case("MacCorners27.exe") {
                        found = true;
                        break;
                    }
                    more = Process32NextW(s, &mut e).is_ok();
                }
                let _ = windows::Win32::Foundation::CloseHandle(s);
            }
        }
        *g = Some((Instant::now(), found));
    }
    g.is_some_and(|(_, f)| f)
}

/// Radius, in pixels, of the corners DWM gives this window on screen: 0 for what is square (Windows 10 itself,
/// maximised windows), 20 while MacCorners27 rounds them. The Genie clips to it so no corner pixel is ever wrong.
pub fn corner_radius(h: isize) -> f32 {
    if !corner_radius_active() {
        return 0.0;
    }
    let w = hwnd(h);
    unsafe {
        if IsZoomed(w).as_bool() {
            return 0.0;
        }
        if IsIconic(w).as_bool() {
            let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
            if GetWindowPlacement(w, &mut wp).is_ok() && wp.flags.contains(WPF_RESTORETOMAXIMIZED) {
                return 0.0;
            }
        }
    }
    20.0
}
/// Is the visible frame `ext` of window `w` free of other windows? Walks the windows above it: any that is shown,
/// overlaps and is not click-through (nor ours) covers it.
fn unoccluded(w: HWND, ext: RECT) -> bool {
    unsafe {
        let me = GetCurrentProcessId();
        let mut mine = 0;
        GetWindowThreadProcessId(w, Some(&mut mine));
        // What is really under the pointer, in every layer of windows, says who is in front.
        let root = GetAncestor(w, GA_ROOT);
        let (cols, rows) = (16, 10);
        for iy in 0..rows {
            for ix in 0..cols {
                let x = ext.left + 2 + (ext.right - ext.left - 5) * ix / (cols - 1);
                let y = ext.top + 2 + (ext.bottom - ext.top - 5) * iy / (rows - 1);
                let hit = WindowFromPoint(windows::Win32::Foundation::POINT { x, y });
                if hit.is_invalid() {
                    continue;
                }
                let top = GetAncestor(hit, GA_ROOT);
                if top == root || GetAncestor(hit, GA_ROOTOWNER) == GetAncestor(w, GA_ROOTOWNER) {
                    continue;
                }
                let mut pid = 0;
                GetWindowThreadProcessId(top, Some(&mut pid));
                // Windows of the same program (its menus, its shadows) belong to the picture.
                if pid != me && pid != mine {
                    return false;
                }
            }
        }
        let mut above = GetWindow(w, GW_HWNDPREV).ok();
        let mut steps = 0;
        while let Some(o) = above {
            steps += 1;
            if steps > 4000 {
                return false;
            }
            above = GetWindow(o, GW_HWNDPREV).ok();
            if !IsWindowVisible(o).as_bool() || IsIconic(o).as_bool() {
                continue;
            }
            let ex = WINDOW_EX_STYLE(GetWindowLongW(o, GWL_EXSTYLE) as u32);
            if ex.contains(WS_EX_TRANSPARENT) {
                continue;
            }
            let mut cloaked = 0u32;
            if DwmGetWindowAttribute(o, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4).is_ok() && cloaked != 0 {
                continue;
            }
            let mut pid = 0;
            GetWindowThreadProcessId(o, Some(&mut pid));
            if pid == me || pid == mine {
                continue;
            }
            let r = extended_bounds(o).unwrap_or_default();
            let (x0, y0, x1, y1) = (r.left.max(ext.left), r.top.max(ext.top), r.right.min(ext.right), r.bottom.min(ext.bottom));
            // Something smaller than a few pixels (a shadow, a helper) hides nothing.
            if x1 - x0 > 4 && y1 - y0 > 4 {
                return false;
            }
        }
        true
    }
}

/// Whether DWM is patched in a way that spoils `PrintWindow` (MacCorners27 clips what is drawn to the screen place).
fn print_window_unreliable() -> bool {
    corner_radius_active()
}
/// Captures window `h`'s visible contents cropped tightly to `DWMWA_EXTENDED_FRAME_BOUNDS` (no invisible 7px border).
/// Fully visible windows are copied from the composed desktop (exactly what the user sees, also for Chromium /
/// Electron / DirectComposition windows, and with whatever rounding DWM applies). Covered windows use
/// `PrintWindow(PW_RENDERFULLCONTENT)`. No capture session, so no yellow border on Windows 10.
pub fn capture_window(h: isize) -> Option<CapturedWindow> {
    let w = hwnd(h);
    unsafe {
        if !IsWindow(Some(w)).as_bool() || !IsWindowVisible(w).as_bool() || IsIconic(w).as_bool() {
            return None;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(w, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4).is_ok() && cloaked != 0 {
            return None;
        }
        let mut wr = RECT::default();
        GetWindowRect(w, &mut wr).ok()?;
        let ext = extended_bounds(w).unwrap_or(wr);
        let (fw, fh) = (wr.right - wr.left, wr.bottom - wr.top);
        if !(20..=8192).contains(&fw) || !(20..=8192).contains(&fh) {
            return None;
        }
        let cx0 = (ext.left - wr.left).clamp(0, fw - 1);
        let cy0 = (ext.top - wr.top).clamp(0, fh - 1);
        let cx1 = (ext.right - wr.left).clamp(cx0 + 1, fw);
        let cy1 = (ext.bottom - wr.top).clamp(cy0 + 1, fh);
        let (cw, ch) = ((cx1 - cx0) as u32, (cy1 - cy0) as u32);
        if cw < 20 || ch < 20 {
            return None;
        }
        let rect = [wr.left + cx0, wr.top + cy0, wr.left + cx1, wr.top + cy1];
        let vis = RECT { left: rect[0], top: rect[1], right: rect[2], bottom: rect[3] };

        let screen_dc = GetDC(None);
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        let release = |mem: HDC| {
            if !mem.is_invalid() {
                let _ = DeleteDC(mem);
            }
            ReleaseDC(None, screen_dc);
        };
        if mem_dc.is_invalid() {
            release(mem_dc);
            return None;
        }

        // Which way: a copy of the screen, or the window drawn into a bitmap of its own size.
        let from_screen = unoccluded(w, vis);
        // With MacCorners27 DWM clips what it hands to GDI as if the copy began at the corner of the screen, so a copy of a part of the
        // screen is spoilt. A copy from the desktop origin is exact; the window is cut out of it afterwards.
        let vx0 = GetSystemMetrics(SM_XVIRTUALSCREEN);
        let vy0 = GetSystemMetrics(SM_YVIRTUALSCREEN);
        let (sx0, sy0) = (vx0.min(vis.left).min(0), vy0.min(vis.top).min(0));
        let (dw, dh) = if from_screen { (vis.right - sx0, vis.bottom - sy0) } else { (fw, fh) };
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: dw, biHeight: -dh, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let Ok(dib) = CreateDIBSection(Some(mem_dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) else {
            release(mem_dc);
            return None;
        };
        if bits.is_null() {
            let _ = DeleteObject(dib.into());
            release(mem_dc);
            return None;
        }
        let total = (dw as usize) * (dh as usize) * 4;
        std::ptr::write_bytes(bits as *mut u8, 0, total);
        let old = SelectObject(mem_dc, dib.into());

        let mut ok = false;
        if from_screen {
            // CAPTUREBLT: DirectComposition / layered windows (Chromium, Electron) are part of what is copied.
            ok = BitBlt(mem_dc, 0, 0, dw, dh, Some(screen_dc), sx0, sy0, ROP_CODE(SRCCOPY.0 | 0x4000_0000)).is_ok();
        }
        let bgra = if ok {
            let _ = GdiFlush();
            crop_opaque_bgra(std::slice::from_raw_parts(bits as *const u8, total), dw as u32, (vis.left - sx0) as u32, (vis.top - sy0) as u32, cw, ch)
        } else {
            if print_window_unreliable() {
                SelectObject(mem_dc, old);
                let _ = DeleteObject(dib.into());
                release(mem_dc);
                return None;
            }
            std::ptr::write_bytes(bits as *mut u8, 0, total);
            let pw = print_window(w, mem_dc, PW_RENDERFULLCONTENT) || print_window(w, mem_dc, 0);
            let _ = GdiFlush();
            let b = crop_opaque_bgra(std::slice::from_raw_parts(bits as *const u8, total), fw as u32, cx0 as u32, cy0 as u32, cw, ch);
            if !pw || is_all_zero_rgb(&b) {
                SelectObject(mem_dc, old);
                let _ = DeleteObject(dib.into());
                release(mem_dc);
                return None;
            }
            b
        };
        SelectObject(mem_dc, old);
        let _ = DeleteObject(dib.into());
        release(mem_dc);
        let radius = if from_screen { corner_radius(h) } else { 0.0 };
        Some(CapturedWindow { w: cw, h: ch, bgra, rect, corner_radius: radius })
    }
}
fn crop_opaque_bgra(src: &[u8], full_w: u32, cx0: u32, cy0: u32, cw: u32, ch: u32) -> Vec<u8> {
    let mut out = vec![0u8; (cw as usize) * (ch as usize) * 4];
    let fw = full_w as usize;
    let cw_us = cw as usize;
    for y in 0..ch as usize {
        let src_row = ((cy0 as usize + y) * fw + cx0 as usize) * 4;
        let dst_row = y * cw_us * 4;
        out[dst_row..dst_row + cw_us * 4].copy_from_slice(&src[src_row..src_row + cw_us * 4]);
    }
    // GDI / PrintWindow frequently leaves A=0 on opaque interior pixels; normalize alpha=255
    // while our Genie fragment shader provides smooth rounded-rect corner AA.
    for px in out.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    out
}

fn is_all_zero_rgb(bgra: &[u8]) -> bool {
    let n = bgra.len() / 4;
    if n == 0 {
        return true;
    }
    let step = (n / 128).max(1);
    for i in (0..n).step_by(step) {
        let o = i * 4;
        if bgra[o] != 0 || bgra[o + 1] != 0 || bgra[o + 2] != 0 {
            return false;
        }
    }
    true
}

/// Samples a grid of pixels to check whether a newly created window has painted content yet
/// (returns `true` if every sample has the exact same RGB color, e.g. unpainted white/black frame).
pub fn is_uniform_blank(bgra: &[u8]) -> bool {
    let n = bgra.len() / 4;
    if n < 4 {
        return true;
    }
    let first = [bgra[0], bgra[1], bgra[2]];
    let step = (n / 20_000).max(1);
    let mut differing = 0;
    for i in (0..n).step_by(step) {
        let o = i * 4;
        if [bgra[o], bgra[o + 1], bgra[o + 2]] != first {
            differing += 1;
            if differing > 8 {
                return false;
            }
        }
    }
    true
}

/// Checks the interior client body (`22%..90%` height, `10%..90%` width — skipping dark titlebars and ribbons)
/// to detect windows whose client area is still unpainted (e.g. File Explorer / Chromium flashing solid white
/// `#FFFFFF` or `#F0F0F0` during initial open or restore). Real apps with even minimal content (e.g. Google
/// search or Notepad with text) have >1% non-background pixels and pass cleanly.
pub fn is_mostly_blank_body(bgra: &[u8], w: u32, h: u32) -> bool {
    if w < 20 || h < 20 || bgra.len() < (w as usize) * (h as usize) * 4 {
        return true;
    }
    let x0 = (w as usize * 10) / 100;
    let x1 = ((w as usize * 90) / 100).max(x0 + 1);
    let y0 = (h as usize * 22) / 100;
    let y1 = ((h as usize * 90) / 100).max(y0 + 1);
    let cx = (x0 + x1) / 2;
    let cy = (y0 + y1) / 2;
    let ci = (cy * w as usize + cx) * 4;
    let ref_c = [bgra[ci] as i32, bgra[ci + 1] as i32, bgra[ci + 2] as i32];

    let step_x = ((x1 - x0) / 48).max(1);
    let step_y = ((y1 - y0) / 36).max(1);
    let mut total = 0usize;
    let mut matching = 0usize;
    let mut y = y0;
    while y < y1 {
        let mut x = x0;
        while x < x1 {
            let o = (y * w as usize + x) * 4;
            let db = (bgra[o] as i32 - ref_c[0]).abs();
            let dg = (bgra[o + 1] as i32 - ref_c[1]).abs();
            let dr = (bgra[o + 2] as i32 - ref_c[2]).abs();
            if db <= 3 && dg <= 3 && dr <= 3 {
                matching += 1;
            }
            total += 1;
            x += step_x;
        }
        y += step_y;
    }
    total == 0 || (matching as f64 / total as f64) >= 0.992
}

/// Synthesizes a clean macOS-style fallback window surface when restoring a window that was already
/// minimized before Smooth started (matches Cove's `DKCreateFallbackWindowSnapshot`).
pub fn fallback_snapshot(w: u32, h: u32, dark: bool, icon: Option<&Pixels>) -> Vec<u8> {
    let (w, h) = (w.clamp(64, 1600), h.clamp(48, 1200));
    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    let (bg, bar) = if dark { ([34u8, 30, 28, 255], [48u8, 43, 40, 255]) } else { ([245u8, 242, 240, 255], [232u8, 228, 225, 255]) };
    let title_h = 34u32.min(h / 4);
    for y in 0..h {
        let col = if y < title_h { bar } else { bg };
        let row = (y as usize) * (w as usize) * 4;
        for x in 0..w as usize {
            bgra[row + x * 4..row + x * 4 + 4].copy_from_slice(&col);
        }
    }
    if let Some(ic) = icon.filter(|p| p.w > 0 && p.h > 0) {
        let draw_sz = (w.min(h) / 5).clamp(32, 96);
        let ox = (w - draw_sz) / 2;
        let oy = (h - draw_sz) / 2;
        for y in 0..draw_sz {
            let sy = (y as u64 * ic.h as u64 / draw_sz as u64).min(ic.h as u64 - 1) as usize;
            for x in 0..draw_sz {
                let sx = (x as u64 * ic.w as u64 / draw_sz as u64).min(ic.w as u64 - 1) as usize;
                let si = (sy * ic.w as usize + sx) * 4;
                let sa = ic.bgra[si + 3] as u32;
                if sa == 0 {
                    continue;
                }
                let di = ((oy + y) as usize * w as usize + (ox + x) as usize) * 4;
                let inv = 255 - sa;
                for c in 0..3 {
                    bgra[di + c] = (ic.bgra[si + c] as u32 + (bgra[di + c] as u32 * inv) / 255).min(255) as u8;
                }
                bgra[di + 3] = 255;
            }
        }
    }
    bgra
}

/// Milliseconds since the user last touched the keyboard or the pointer.
pub fn idle_ms() -> u64 {
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    let mut i = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    unsafe {
        if GetLastInputInfo(&mut i).as_bool() {
            return GetTickCount().wrapping_sub(i.dwTime) as u64;
        }
    }
    0
}

/// Live keyboard modifier state `(shift, ctrl, alt, win_key)` matching Cove's 10x Shift / 2x Ctrl slow-mo.
pub fn modifier_keys() -> (bool, bool, bool, bool) {
    unsafe {
        let down = |vk: i32| (GetAsyncKeyState(vk) as u16 & 0x8000) != 0;
        (down(VK_SHIFT.0 as i32), down(VK_CONTROL.0 as i32), down(VK_MENU.0 as i32), down(VK_LWIN.0 as i32) || down(VK_RWIN.0 as i32))
    }
}

/// Disables or re-enables Windows DWM native transitions for a single window (`DWMWA_TRANSITIONS_FORCEDISABLED`).
pub fn set_dwm_transitions_disabled(h: isize, disabled: bool) {
    let val = BOOL::from(disabled);
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd(h), DWMWA_TRANSITIONS_FORCEDISABLED, &val as *const _ as _, size_of::<BOOL>() as u32);
    }
}

fn marker_path() -> PathBuf {
    data_dir().join(MIN_ANIMATE_MARKER)
}

/// Temporarily disables Windows's built-in minimize/restore zoom (`ANIMATIONINFO.iMinAnimate = 0`)
/// in live session memory (without writing `SPIF_UPDATEINIFILE`) so external titlebar `—` clicks and
/// new windows never double-animate underneath Smooth's Genie effect. Persists a marker so `guard::give_back`
/// restores it cleanly even after an unexpected termination.
pub fn suppress_system_min_animate(suppress: bool) {
    if !suppress {
        restore_system_min_animate();
        return;
    }
    unsafe {
        let mut ai = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
        if SystemParametersInfoW(SPI_GETANIMATION, ai.cbSize, Some(&mut ai as *mut _ as _), Default::default()).is_ok() && ai.iMinAnimate != 0 {
            let _ = std::fs::create_dir_all(data_dir());
            let _ = std::fs::write(marker_path(), b"1");
            ai.iMinAnimate = 0;
            let _ = SystemParametersInfoW(SPI_SETANIMATION, ai.cbSize, Some(&mut ai as *mut _ as _), SPIF_SENDCHANGE);
        }
    }
}

/// Restores `ANIMATIONINFO.iMinAnimate = 1` if Smooth suppressed it. Safe to call from `guard::give_back`.
pub fn restore_system_min_animate() {
    let marker = marker_path();
    if !marker.exists() {
        return;
    }
    unsafe {
        let mut ai = ANIMATIONINFO { cbSize: size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 1 };
        let _ = SystemParametersInfoW(SPI_SETANIMATION, ai.cbSize, Some(&mut ai as *mut _ as _), SPIF_SENDCHANGE);
    }
    let _ = std::fs::remove_file(marker);
}

/// Visually hides window `h` via an empty `SetWindowRgn` while keeping its exact size, DPI, focus,
/// and taskbar slot intact (used while Reverse Genie unfolds a newly opened window).
/// Skips window classes whose DWM hardware surface flashes white when a region is applied/removed.
pub fn hide_window_visual(h: isize) -> bool {
    let w = hwnd(h);
    unsafe {
        if !IsWindow(Some(w)).as_bool() {
            return false;
        }
        let cls = class(w);
        if matches!(cls.as_str(), "ApplicationFrameWindow" | "CabinetWClass" | "Chrome_WidgetWin_1" | "Chrome_WidgetWin_0" | "MozillaWindowClass") {
            return false;
        }
        let rgn = CreateRectRgn(0, 0, 0, 0);
        if rgn.is_invalid() {
            return false;
        }
        if SetWindowRgn(w, Some(rgn), true) == 0 {
            let _ = DeleteObject(rgn.into());
            return false;
        }
    }
    let mut g = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(HashSet::new).insert(h);
    true
}

/// Restores window `h`'s normal visual region after Reverse Genie completes.
pub fn show_window_visual(h: isize) {
    let removed = {
        let mut g = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
        g.as_mut().is_some_and(|s| s.remove(&h))
    };
    if !removed {
        return;
    }
    let w = hwnd(h);
    unsafe {
        if IsWindow(Some(w)).as_bool() {
            let _ = SetWindowRgn(w, None, true);
        }
    }
}

pub fn is_region_hidden(h: isize) -> bool {
    let g = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref().is_some_and(|s| s.contains(&h))
}

/// Emergency cleanup called on Smooth exit so no window can ever remain visually hidden.
pub fn restore_all_hidden() {
    let all: Vec<isize> = {
        let mut g = HIDDEN.lock().unwrap_or_else(|e| e.into_inner());
        g.as_mut().map(|s| s.drain().collect()).unwrap_or_default()
    };
    for h in all {
        let w = hwnd(h);
        unsafe {
            if IsWindow(Some(w)).as_bool() {
                let _ = SetWindowRgn(w, None, true);
                let _ = RedrawWindow(Some(w), None, None, RDW_INVALIDATE | RDW_FRAME | RDW_ALLCHILDREN);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::id;
    use windows::core::w;
    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, PAINTSTRUCT};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    unsafe extern "system" fn test_wnd_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if m == WM_PAINT {
                let mut ps = PAINTSTRUCT::default();
                let dc = BeginPaint(h, &mut ps);
                let mut rc = RECT::default();
                let _ = GetClientRect(h, &mut rc);
                let b1 = CreateSolidBrush(COLORREF(0x00D06020));
                let b2 = CreateSolidBrush(COLORREF(0x0030C0F0));
                FillRect(dc, &rc, b1);
                let top = RECT { left: 0, top: 0, right: rc.right, bottom: rc.bottom / 2 };
                FillRect(dc, &top, b2);
                let _ = DeleteObject(b1.into());
                let _ = DeleteObject(b2.into());
                let _ = EndPaint(h, &ps);
                return LRESULT(0);
            }
            DefWindowProcW(h, m, w, l)
        }
    }

    fn make_test_window() -> HWND {
        unsafe {
            let hi = GetModuleHandleW(None).unwrap();
            let cls = w!("SmoothGenieWinTest");
            let wc = WNDCLASSW { lpfnWndProc: Some(test_wnd_proc), hInstance: hi.into(), lpszClassName: cls, ..Default::default() };
            RegisterClassW(&wc);
            let h = CreateWindowExW(WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW, cls, w!("GenieCaptureTest"), WS_POPUP | WS_VISIBLE, 140, 120, 240, 160, None, None, Some(hi.into()), None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let mut msg = MSG::default();
            for _ in 0..8 {
                while PeekMessageW(&mut msg, Some(h), 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            h
        }
    }

    #[test]
    fn captures_real_visible_window_with_exact_bounds_and_non_empty_pixels() {
        let h = make_test_window();
        let cap = capture_window(id(h)).expect("capture_window must succeed on visible window");
        assert_eq!((cap.w, cap.h), (240, 160));
        assert_eq!(cap.rect, [140, 120, 380, 280]);
        assert_eq!(cap.bgra.len(), 240 * 160 * 4);
        assert!(!is_uniform_blank(&cap.bgra), "painted two-tone window must not look blank");
        assert_eq!(cap.bgra[3], 255);
        let solid = vec![0xFFu8; 64 * 64 * 4];
        assert!(is_uniform_blank(&solid), "solid uniform buffer should be detected as blank");
        // Dark ribbon (top 18%) + solid white body (bottom 82%), matching freshly opened File Explorer.
        let mut half_white = vec![0xFFu8; 200 * 200 * 4];
        for y in 0..36 {
            for x in 0..200 {
                let o = (y * 200 + x) * 4;
                half_white[o..o + 4].copy_from_slice(&[32, 32, 32, 255]);
            }
        }
        assert!(is_mostly_blank_body(&half_white, 200, 200), "dark ribbon + white body must be rejected as unpainted");
        assert!(!is_mostly_blank_body(&cap.bgra, cap.w, cap.h), "two-tone painted window must not be rejected");
        unsafe {
            let _ = DestroyWindow(h);
        }
    }

    #[test]
    fn restore_rect_for_iconic_window_recovers_screen_bounds() {
        let h = make_test_window();
        unsafe {
            let _ = ShowWindow(h, SW_MINIMIZE);
        }
        let rect = window_rect(id(h)).expect("window_rect must recover placement bounds while iconic");
        assert!(rect[2] - rect[0] >= 200 && rect[3] - rect[1] >= 120, "unexpected restore rect: {rect:?}");
        assert!(rect[0] > -10000 && rect[1] > -10000, "must not return iconic -32000 coords: {rect:?}");
        unsafe {
            let _ = DestroyWindow(h);
        }
    }

    #[test]
    fn region_hide_and_restore_round_trips_cleanly() {
        let h = make_test_window();
        let raw = id(h);
        assert!(!is_region_hidden(raw));
        assert!(hide_window_visual(raw));
        assert!(is_region_hidden(raw));
        show_window_visual(raw);
        assert!(!is_region_hidden(raw));
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}
