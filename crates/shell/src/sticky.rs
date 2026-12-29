//! Sticky notes on the desktop. They are ordinary little windows with a text field of Windows in them, so writing works the way it
//! does everywhere. All of them live on a thread of their own: Windows moves a window in a loop that does not end before the
//! button is let go, and the bar must not stand still for as long.
//!
//! Windows calls the window procedure again from inside many of its functions. So what is known about the notes is only
//! borrowed for a look or a change (`with`, `note`), never while Windows is asked for something.
use smooth_core::i18n::tr;
use smooth_core::sticky::{fit, Stickies, LEAST};
use smooth_core::store;
use smooth_platform::util::{foreground, hwnd, id, thread, win11};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex, MutexGuard};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryW};
use windows::Win32::UI::Controls::RichEdit::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The notes, for whoever wants to list them.
pub type Shared = Arc<Mutex<Stickies>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ask {
    New,
    Show(u64),
    ShowAll,
    HideAll,
}

const CLASS: PCWSTR = w!("SmoothSticky");
/// Something is wanted: what, and of which note.
const ASK: u32 = WM_APP + 1;
const END: u32 = WM_APP + 2;
/// Timer of the host: write down what was changed.
const SAVE: usize = 1;
/// Timer of a note: nobody confirmed that it should go.
const UNSURE: usize = 2;

const STRIP: f32 = 32.0;
const EDGE: f32 = 6.0;
const KEY: f32 = 28.0;

const NEW: usize = 0;
const PAPER: usize = 1;
const TOP: usize = 2;
const DELETE: usize = 3;
const AWAY: usize = 4;
const GLYPHS: [&str; 5] = ["\u{E710}", "\u{E790}", "\u{E718}", "\u{E74D}", "\u{E711}"];

/// The way to the thread of the notes.
pub struct Desk(isize);
impl Desk {
    /// Reads the notes and puts those that were on the desktop back. `quiet`: never take the keyboard.
    pub fn start(notes: Shared, path: PathBuf, quiet: bool) -> Desk {
        *lock(&notes) = store::load(&path);
        let (tx, rx) = channel();
        thread("stickies", move || {
            let host = unsafe { host() }.unwrap_or_default();
            HERE.set(Some(Here { notes, path, quiet, host, open: vec![], icons: icon_font() }));
            let _ = tx.send(host);
            if host != 0 {
                unsafe { run() };
            }
        });
        Desk(rx.recv().unwrap_or(0))
    }
    pub fn ask(&self, a: Ask) {
        let (what, which) = match a {
            Ask::New => (0, 0),
            Ask::Show(id) => (1, id),
            Ask::ShowAll => (2, 0),
            Ask::HideAll => (3, 0),
        };
        if self.0 != 0 {
            let _ = unsafe { PostMessageW(Some(hwnd(self.0)), ASK, WPARAM(what), LPARAM(which as isize)) };
        }
    }
    /// Write everything down and take the windows away. Comes back when that is done.
    pub fn end(&self) {
        if self.0 != 0 {
            unsafe { SendMessageTimeoutW(hwnd(self.0), END, WPARAM(0), LPARAM(0), SMTO_NORMAL, 3000, None) };
        }
    }
}

/// A thread that died with the lock must not take the notes with it.
pub fn lock(s: &Shared) -> MutexGuard<'_, Stickies> {
    s.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the thread knows.
struct Here {
    notes: Shared,
    path: PathBuf,
    quiet: bool,
    host: isize,
    open: Vec<Note>,
    icons: PCWSTR,
}
/// The window of a note.
#[derive(Clone, Copy)]
struct Note {
    id: u64,
    h: isize,
    edit: isize,
    tips: isize,
    /// The button under the pointer, and the one held down.
    hot: Option<usize>,
    down: Option<usize>,
    /// Delete was pressed once.
    sure: bool,
}
thread_local! {
    static HERE: RefCell<Option<Here>> = const { RefCell::new(None) };
}
fn with<R>(f: impl FnOnce(&mut Here) -> R) -> Option<R> {
    HERE.with(|h| h.try_borrow_mut().ok()?.as_mut().map(f))
}
fn note(h: isize) -> Option<Note> {
    with(|x| x.open.iter().find(|n| n.h == h).copied()).flatten()
}
fn change(h: isize, f: impl FnOnce(&mut Note)) {
    with(|x| x.open.iter_mut().find(|n| n.h == h).map(f));
}
fn notes<R>(f: impl FnOnce(&mut Stickies) -> R) -> Option<R> {
    let s = with(|x| x.notes.clone())?;
    let r = f(&mut lock(&s));
    Some(r)
}

/// Windows 11 has the newer icons. A font that is not there is replaced by another without a word.
fn icon_font() -> PCWSTR {
    unsafe {
        let dc = CreateCompatibleDC(None);
        let f = font(16, w!("Segoe Fluent Icons"));
        let old = SelectObject(dc, f.into());
        let mut name = [0u16; 32];
        let n = GetTextFaceW(dc, Some(&mut name)).max(1) as usize;
        SelectObject(dc, old);
        let _ = (DeleteObject(f.into()), DeleteDC(dc));
        if String::from_utf16_lossy(&name[..n - 1]) == "Segoe Fluent Icons" {
            w!("Segoe Fluent Icons")
        } else {
            w!("Segoe MDL2 Assets")
        }
    }
}
unsafe fn font(px: i32, name: PCWSTR) -> HFONT {
    unsafe { CreateFontW(-px, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, name) }
}

unsafe fn host() -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        // Where Windows does not round corners by itself, it draws no shadow around them either.
        let style = if win11() { Default::default() } else { CS_DROPSHADOW };
        let wc = WNDCLASSW { style, lpfnWndProc: Some(proc), hInstance: hi.into(), lpszClassName: CLASS, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        if RegisterClassW(&wc) == 0 {
            return Err(Error::from_thread());
        }
        Ok(id(CreateWindowExW(Default::default(), CLASS, w!(""), WS_POPUP, 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hi.into()), None)?))
    }
}

unsafe fn run() {
    unsafe {
        for id in notes(|s| s.0.iter().filter(|n| n.shown).map(|n| n.id).collect::<Vec<_>>()).unwrap_or_default() {
            show(id, false);
        }
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).0 > 0 {
            if m.message == WM_KEYDOWN && GetKeyState(VK_CONTROL.0 as i32) < 0 && GetKeyState(VK_MENU.0 as i32) >= 0 {
                let of = id(GetAncestor(m.hwnd, GA_ROOT));
                match VIRTUAL_KEY(m.wParam.0 as u16) {
                    VK_N if note(of).is_some() => {
                        add();
                        continue;
                    }
                    VK_W if note(of).is_some() => {
                        put_away(of);
                        continue;
                    }
                    _ => {}
                }
            }
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
}

fn work_area(m: HMONITOR) -> (i32, i32, i32, i32) {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(m, &mut i) };
    let r = i.rcWork;
    (r.left, r.top, r.right, r.bottom)
}
fn scale(h: isize) -> f32 {
    unsafe { GetDpiForWindow(hwnd(h)) }.max(96) as f32 / 96.0
}
fn px(v: f32, k: f32) -> i32 {
    (v * k).round() as i32
}

/// A new one, on the screen with the pointer.
unsafe fn add() {
    unsafe {
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let m = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let (mut dpi, mut same) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(m, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        if let Some(id) = notes(|s| s.add(work_area(m), dpi as f32 / 96.0)) {
            save_soon();
            show(id, true);
        }
    }
}

/// Bring a note to the desktop. `take`: it was asked for, so it comes to the front with the keyboard.
unsafe fn show(which: u64, take: bool) {
    unsafe {
        let quiet = with(|x| x.quiet).unwrap_or(true);
        let there = with(|x| x.open.iter().find(|n| n.id == which).map(|n| n.h)).flatten();
        let h = match there {
            Some(h) => h,
            None => match make(which) {
                Ok(h) => h,
                Err(_) => return,
            },
        };
        reach(h);
        if take && !quiet {
            let _ = ShowWindow(hwnd(h), SW_SHOW);
            foreground(hwnd(h));
            if let Some(n) = note(h) {
                let _ = SetFocus(Some(hwnd(n.edit)));
            }
        } else if there.is_none() {
            // Those from the last time lie on the desktop, under whatever is open.
            let under = !take && notes(|s| s.get(which).is_some_and(|n| !n.on_top)).unwrap_or(false);
            let _ = SetWindowPos(hwnd(h), under.then_some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
        }
    }
}

unsafe fn make(which: u64) -> Result<isize> {
    unsafe {
        let hi = GetModuleHandleW(None)?;
        // The text field lives in a library of its own, which stays once it is there.
        LoadLibraryW(w!("msftedit.dll"))?;
        let Some(n) = notes(|s| {
            let n = s.get_mut(which)?;
            n.shown = true;
            Some(n.clone())
        })
        .flatten() else {
            return Err(E_FAIL.into());
        };
        let ex = WS_EX_TOOLWINDOW | if n.on_top { WS_EX_TOPMOST } else { Default::default() };
        let name = HSTRING::from(tr("Sticky notes"));
        // Made where it belongs, so that it gets the scale of that screen.
        let w = CreateWindowExW(ex, CLASS, &name, WS_POPUP | WS_CLIPCHILDREN, n.x, n.y, n.w, n.h, None, None, Some(hi.into()), None)?;
        let h = id(w);
        let _ = DwmSetWindowAttribute(w, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_ROUND as *const _ as _, size_of_val(&DWMWCP_ROUND) as u32);
        let style = WS_CHILD | WS_VISIBLE | WS_VSCROLL | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32);
        let edit = CreateWindowExW(Default::default(), MSFTEDIT_CLASS, &name, style, 0, 0, 10, 10, Some(w), None, Some(hi.into()), None).inspect_err(|_| {
            let _ = DestroyWindow(w);
        })?;
        let tips = CreateWindowExW(WS_EX_TOPMOST, TOOLTIPS_CLASSW, None, WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX), 0, 0, 0, 0, Some(w), None, Some(hi.into()), None).unwrap_or_default();
        with(|x| x.open.push(Note { id: which, h, edit: id(edit), tips: id(tips), hot: None, down: None, sure: false }));

        SendMessageW(edit, EM_SETTEXTMODE, Some(WPARAM(TM_PLAINTEXT.0 as usize)), None);
        SendMessageW(edit, EM_EXLIMITTEXT, None, Some(LPARAM(1 << 20)));
        let text = HSTRING::from(n.text.as_str());
        let _ = SetWindowTextW(edit, &text);
        SendMessageW(edit, EM_EMPTYUNDOBUFFER, None, None);
        colour(h);
        SendMessageW(edit, EM_SETEVENTMASK, None, Some(LPARAM(ENM_CHANGE as isize)));
        for i in 0..GLYPHS.len() {
            tip(h, i, TTM_ADDTOOLW);
        }
        let k = scale(h);
        SetWindowPos(w, None, 0, 0, px(n.w as f32, k), px(n.h as f32, k), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE)?;
        arrange(h);
        Ok(h)
    }
}

/// If it is out of sight, bring it back.
unsafe fn reach(h: isize) {
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(hwnd(h), &mut r);
        let area = work_area(MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST));
        let (x, y) = fit((r.left, r.top), (r.right - r.left, r.bottom - r.top), px(STRIP, scale(h)), area);
        if (x, y) != (r.left, r.top) {
            let _ = SetWindowPos(hwnd(h), None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

/// Paper and ink.
unsafe fn colour(h: isize) {
    unsafe {
        let Some(n) = note(h) else { return };
        let Some((paper, _, ink)) = notes(|s| s.get(n.id).map(|x| x.colours())).flatten() else { return };
        let edit = hwnd(n.edit);
        SendMessageW(edit, EM_SETBKGNDCOLOR, Some(WPARAM(0)), Some(LPARAM(rgb(paper).0 as isize)));
        let mut f = CHARFORMAT2W::default();
        f.Base.cbSize = size_of::<CHARFORMAT2W>() as u32;
        f.Base.dwMask = CFM_COLOR | CFM_FACE | CFM_SIZE;
        // In twentieths of a point; the field knows the scale of its screen.
        f.Base.yHeight = 11 * 20;
        f.Base.crTextColor = rgb(ink);
        for (to, c) in f.Base.szFaceName.iter_mut().zip("Segoe UI".encode_utf16()) {
            *to = c;
        }
        // A change of colour is not a change of the text.
        SendMessageW(edit, EM_SETEVENTMASK, None, Some(LPARAM(0)));
        for to in [SCF_DEFAULT, SCF_ALL] {
            SendMessageW(edit, EM_SETCHARFORMAT, Some(WPARAM(to as usize)), Some(LPARAM(&f as *const _ as isize)));
        }
        SendMessageW(edit, EM_SETEVENTMASK, None, Some(LPARAM(ENM_CHANGE as isize)));
        let _ = InvalidateRect(Some(hwnd(h)), None, true);
    }
}
fn rgb(c: u32) -> COLORREF {
    COLORREF((c & 0xff) << 16 | c & 0xff00 | c >> 16 & 0xff)
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    [16, 8, 0].iter().fold(0, |c, s| {
        let (x, y) = ((a >> s & 0xff) as f32, (b >> s & 0xff) as f32);
        c | ((x + (y - x) * t).round() as u32) << s
    })
}

/// Where the buttons are in a note of this width.
fn keys(w: i32, k: f32) -> [RECT; 5] {
    let (s, m) = (px(KEY, k), px(3.0, k));
    std::array::from_fn(|i| {
        let left = if i == NEW { m } else { w - m - s * (GLYPHS.len() - i) as i32 };
        RECT { left, top: m, right: left + s, bottom: px(STRIP, k) - m + 1 }
    })
}
fn client(h: isize) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = unsafe { GetClientRect(hwnd(h), &mut r) };
    (r.right, r.bottom)
}
fn key_at(h: isize, x: i32, y: i32) -> Option<usize> {
    keys(client(h).0, scale(h)).iter().position(|r| (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y))
}

/// Put the text field and the tips where they belong.
unsafe fn arrange(h: isize) {
    unsafe {
        let Some(n) = note(h) else { return };
        let (k, (w, b)) = (scale(h), client(h));
        let (side, top) = (px(12.0, k), px(STRIP + 8.0, k));
        // Its scroll bar goes to the edge.
        let _ = SetWindowPos(hwnd(n.edit), None, side, top, (w - side - px(EDGE, k)).max(1), (b - top - px(8.0, k)).max(1), SWP_NOZORDER | SWP_NOACTIVATE);
        for i in 0..GLYPHS.len() {
            tip(h, i, TTM_NEWTOOLRECTW);
        }
        let _ = InvalidateRect(Some(hwnd(h)), None, true);
    }
}
/// What a button is called.
unsafe fn tip(h: isize, i: usize, message: u32) {
    unsafe {
        let Some(n) = note(h).filter(|n| n.tips != 0) else { return };
        let text = match i {
            NEW => tr("New sticky note"),
            PAPER => tr("Change colour"),
            TOP => tr("Keep on top"),
            DELETE if n.sure => tr("Click again to delete"),
            DELETE => tr("Delete"),
            AWAY => tr("Put away"),
            _ => return,
        };
        let mut text: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let t = TTTOOLINFOW {
            cbSize: size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: hwnd(h),
            uId: i,
            rect: keys(client(h).0, scale(h))[i],
            lpszText: PWSTR(text.as_mut_ptr()),
            ..Default::default()
        };
        SendMessageW(hwnd(n.tips), message, None, Some(LPARAM(&t as *const _ as isize)));
    }
}

unsafe fn paint(h: isize) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let to = BeginPaint(hwnd(h), &mut ps);
        let look = note(h).and_then(|n| Some((n, notes(|s| s.get(n.id).map(|x| (x.colours(), x.on_top))).flatten()?)));
        if let Some((n, ((paper, strip, ink), on_top))) = look {
            let (k, (w, b)) = (scale(h), client(h));
            // Put together out of sight, or it would flicker.
            let dc = CreateCompatibleDC(Some(to));
            let page = CreateCompatibleBitmap(to, w.max(1), b.max(1));
            let old = SelectObject(dc, page.into());
            let fill = |r: RECT, c: u32| {
                let brush = CreateSolidBrush(rgb(c));
                FillRect(dc, &r, brush);
                let _ = DeleteObject(brush.into());
            };
            fill(RECT { left: 0, top: 0, right: w, bottom: b }, paper);
            fill(RECT { left: 0, top: 0, right: w, bottom: px(STRIP, k) }, strip);
            let f = font(px(14.0, k), with(|x| x.icons).unwrap_or(w!("Segoe MDL2 Assets")));
            let was = SelectObject(dc, f.into());
            SetBkMode(dc, TRANSPARENT);
            for (i, mut r) in keys(w, k).into_iter().enumerate() {
                let sure = i == DELETE && n.sure;
                let on = i == TOP && on_top;
                if sure {
                    fill(r, 0xc42b1c);
                } else if n.hot == Some(i) || on {
                    fill(r, mix(strip, ink, if n.down == Some(i) { 0.22 } else { 0.13 }));
                }
                SetTextColor(dc, rgb(if sure { 0xffffff } else { mix(strip, ink, if n.hot == Some(i) || on { 1.0 } else { 0.68 }) }));
                let mut glyph: Vec<u16> = GLYPHS[i].encode_utf16().collect();
                DrawTextW(dc, &mut glyph, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX);
            }
            let line = CreateSolidBrush(rgb(mix(strip, ink, 0.12)));
            FrameRect(dc, &RECT { left: 0, top: 0, right: w, bottom: b }, line);
            let _ = BitBlt(to, 0, 0, w, b, Some(dc), 0, 0, SRCCOPY);
            SelectObject(dc, was);
            SelectObject(dc, old);
            let _ = (DeleteObject(line.into()), DeleteObject(f.into()), DeleteObject(page.into()), DeleteDC(dc));
        }
        let _ = EndPaint(hwnd(h), &ps);
    }
}

unsafe fn redraw(h: isize) {
    let _ = unsafe { InvalidateRect(Some(hwnd(h)), None, false) };
}
/// Take back a first press on Delete.
unsafe fn unsure(h: isize) {
    unsafe {
        if note(h).is_some_and(|n| n.sure) {
            let _ = KillTimer(Some(hwnd(h)), UNSURE);
            change(h, |n| n.sure = false);
            tip(h, DELETE, TTM_UPDATETIPTEXTW);
            redraw(h);
        }
    }
}
unsafe fn press(h: isize, i: usize) {
    unsafe {
        let Some(n) = note(h) else { return };
        if i != DELETE {
            unsure(h);
        }
        match i {
            NEW => add(),
            PAPER => {
                notes(|s| s.get_mut(n.id).map(|x| x.paper = (x.paper + 1) % smooth_core::sticky::PAPERS.len()));
                colour(h);
                save_soon();
            }
            TOP => {
                let on = notes(|s| {
                    s.get_mut(n.id).is_some_and(|x| {
                        x.on_top ^= true;
                        x.on_top
                    })
                });
                let _ = SetWindowPos(hwnd(h), Some(if on == Some(true) { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                redraw(h);
                save_soon();
            }
            DELETE => {
                let blank = notes(|s| s.get(n.id).is_none_or(|x| x.blank())).unwrap_or(true);
                if n.sure || blank {
                    notes(|s| s.remove(n.id));
                    close(h);
                    save();
                } else {
                    // What was written is gone for good, so it takes a second press.
                    change(h, |n| n.sure = true);
                    tip(h, DELETE, TTM_UPDATETIPTEXTW);
                    SetTimer(Some(hwnd(h)), UNSURE, 4000, None);
                    redraw(h);
                }
            }
            AWAY => put_away(h),
            _ => {}
        }
    }
}
unsafe fn put_away(h: isize) {
    unsafe {
        if let Some(n) = note(h) {
            notes(|s| s.put_away(n.id));
            close(h);
            save();
        }
    }
}
unsafe fn close(h: isize) {
    with(|x| x.open.retain(|n| n.h != h));
    let _ = unsafe { DestroyWindow(hwnd(h)) };
}

/// Keep what the text field says.
unsafe fn read(h: isize) {
    unsafe {
        let Some(n) = note(h) else { return };
        let mut buf = vec![0u16; GetWindowTextLengthW(hwnd(n.edit)).max(0) as usize + 1];
        let len = GetWindowTextW(hwnd(n.edit), &mut buf).max(0) as usize;
        let text = String::from_utf16_lossy(&buf[..len]).replace("\r\n", "\n").replace('\r', "\n");
        notes(|s| s.get_mut(n.id).map(|x| x.text = text));
        save_soon();
    }
}
/// Keep where it is.
unsafe fn settle(h: isize) {
    unsafe {
        let (Some(n), mut r) = (note(h), RECT::default()) else { return };
        if GetWindowRect(hwnd(h), &mut r).is_ok() {
            let k = scale(h);
            let size = |v: i32| (v as f32 / k).round() as i32;
            notes(|s| s.get_mut(n.id).map(|x| (x.x, x.y, x.w, x.h) = (r.left, r.top, size(r.right - r.left), size(r.bottom - r.top))));
            save_soon();
        }
    }
}
/// Not with every letter.
fn save_soon() {
    if let Some(h) = with(|x| x.host) {
        unsafe { SetTimer(Some(hwnd(h)), SAVE, 800, None) };
    }
}
fn save() {
    let Some((path, host)) = with(|x| (x.path.clone(), x.host)) else { return };
    let Some(all) = notes(|s| s.clone()) else { return };
    unsafe {
        let _ = KillTimer(Some(hwnd(host)), SAVE);
        if store::save(&path, &all).is_err() {
            // The disk may be full or busy.
            SetTimer(Some(hwnd(host)), SAVE, 30_000, None);
        }
    }
}

/// Cut, copy and paste; the text field has no menu of its own.
unsafe fn menu(h: isize, x: i32, y: i32) {
    unsafe {
        let (Some(n), Ok(m)) = (note(h), CreatePopupMenu()) else { return };
        let edit = hwnd(n.edit);
        let mut sel = CHARRANGE::default();
        SendMessageW(edit, EM_EXGETSEL, None, Some(LPARAM(&mut sel as *mut _ as isize)));
        let marked = sel.cpMax != sel.cpMin;
        let can_paste = SendMessageW(edit, EM_CANPASTE, None, None).0 != 0;
        for (id, text, on) in [(WM_CUT, tr("Cut"), marked), (WM_COPY, tr("Copy"), marked), (WM_PASTE, tr("Paste"), can_paste)] {
            let _ = AppendMenuW(m, if on { MF_STRING } else { MF_STRING | MF_GRAYED }, id as usize, &HSTRING::from(text));
        }
        let (mut x, mut y) = (x, y);
        if (x, y) == (-1, -1) {
            // From the keyboard.
            let mut p = POINT { x: px(20.0, scale(h)), y: px(STRIP + 20.0, scale(h)) };
            let _ = ClientToScreen(hwnd(h), &mut p);
            (x, y) = (p.x, p.y);
        }
        let chosen = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, x, y, None, hwnd(h), None).0 as u32;
        let _ = DestroyMenu(m);
        if chosen != 0 {
            SendMessageW(edit, chosen, None, None);
        }
    }
}

unsafe fn asked(what: usize, which: u64) {
    unsafe {
        match what {
            0 => add(),
            1 => {
                show(which, true);
                save_soon();
            }
            2 => {
                for id in notes(|s| s.0.iter().map(|n| n.id).collect::<Vec<_>>()).unwrap_or_default() {
                    show(id, true);
                }
                save_soon();
            }
            _ => {
                for n in with(|x| x.open.clone()).unwrap_or_default() {
                    notes(|s| s.put_away(n.id));
                    close(n.h);
                }
                save();
            }
        }
    }
}

unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let me = id(h);
        let (x, y) = ((l.0 & 0xffff) as i16 as i32, (l.0 >> 16 & 0xffff) as i16 as i32);
        if with(|x| x.host) == Some(me) {
            match m {
                ASK => asked(w.0, l.0 as u64),
                WM_TIMER if w.0 == SAVE => save(),
                END => {
                    save();
                    for n in with(|x| x.open.clone()).unwrap_or_default() {
                        close(n.h);
                    }
                    PostQuitMessage(0);
                }
                _ => return DefWindowProcW(h, m, w, l),
            }
            return LRESULT(0);
        }
        match m {
            WM_ERASEBKGND => return LRESULT(1),
            WM_PAINT => paint(me),
            WM_SIZE => arrange(me),
            WM_EXITSIZEMOVE => settle(me),
            WM_GETMINMAXINFO => {
                let k = scale(me);
                let i = &mut *(l.0 as *mut MINMAXINFO);
                i.ptMinTrackSize = POINT { x: px(LEAST.0 as f32, k), y: px(LEAST.1 as f32, k) };
            }
            WM_NCHITTEST => {
                let mut p = POINT { x, y };
                let _ = ScreenToClient(h, &mut p);
                let (k, (cw, ch)) = (scale(me), client(me));
                let e = px(EDGE, k);
                let side = |v: i32, len: i32| if v < e { 0 } else { 1 + (v >= len - e) as usize };
                let edges = [[HTTOPLEFT, HTTOP, HTTOPRIGHT], [HTLEFT, HTCLIENT, HTRIGHT], [HTBOTTOMLEFT, HTBOTTOM, HTBOTTOMRIGHT]];
                let at = edges[side(p.y, ch)][side(p.x, cw)];
                // The buttons reach close to the edge, but only a thread of it is for resizing there.
                let button = key_at(me, p.x, p.y).is_some();
                return LRESULT(if button {
                    HTCLIENT
                } else if at == HTCLIENT && p.y < px(STRIP, k) {
                    HTCAPTION
                } else {
                    at
                } as isize);
            }
            // It has nothing to become when its strip is clicked twice.
            WM_NCLBUTTONDBLCLK => {}
            WM_MOUSEMOVE => {
                let hot = key_at(me, x, y);
                if note(me).is_some_and(|n| n.hot != hot) {
                    change(me, |n| n.hot = hot);
                    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                    let _ = TrackMouseEvent(&mut t);
                    redraw(me);
                }
            }
            // WM_MOUSELEAVE
            0x02A3 => {
                change(me, |n| (n.hot, n.down) = (None, None));
                redraw(me);
            }
            WM_LBUTTONDOWN => {
                change(me, |n| n.down = key_at(me, x, y));
                redraw(me);
            }
            WM_LBUTTONUP => {
                let down = note(me).and_then(|n| n.down);
                change(me, |n| n.down = None);
                redraw(me);
                if let Some(i) = down.filter(|i| key_at(me, x, y) == Some(*i)) {
                    press(me, i);
                }
            }
            WM_CONTEXTMENU => menu(me, x, y),
            WM_SETFOCUS => {
                if let Some(n) = note(me) {
                    let _ = SetFocus(Some(hwnd(n.edit)));
                }
            }
            WM_COMMAND if (w.0 >> 16) as u32 == EN_CHANGE && l.0 != 0 => read(me),
            WM_TIMER if w.0 == UNSURE => unsure(me),
            WM_DPICHANGED => {
                let r = &*(l.0 as *const RECT);
                let _ = SetWindowPos(h, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE);
                arrange(me);
            }
            WM_DISPLAYCHANGE => reach(me),
            WM_CLOSE => put_away(me),
            WM_QUERYENDSESSION => return LRESULT(1),
            WM_ENDSESSION if w.0 != 0 => save(),
            _ => return DefWindowProcW(h, m, w, l),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn colours_for_windows() {
        assert_eq!(rgb(0x112233).0, 0x332211);
        assert_eq!((mix(0, 0xffffff, 0.0), mix(0, 0xffffff, 1.0), mix(0x100000, 0x300000, 0.5)), (0, 0xffffff, 0x200000));
    }
    #[test]
    fn buttons_fit_the_smallest_note() {
        for k in [1.0, 1.25, 1.5, 2.0] {
            let w = px(LEAST.0 as f32, k);
            let v = keys(w, k);
            assert!(v.iter().all(|r| r.left >= 0 && r.right <= w));
            assert!(v.windows(2).all(|p| p[0].right <= p[1].left));
            // Something is left to move it by.
            assert!(v[PAPER].left - v[NEW].right >= px(30.0, k));
        }
    }
    /// Never with the keyboard, and under everything else.
    #[test]
    fn what_is_written_is_kept() {
        let path = std::env::temp_dir().join(format!("smooth-sticky-{}.json", std::process::id()));
        store::save(&path, &Stickies(vec![Default::default()])).unwrap();
        let notes = Shared::default();
        let desk = Desk::start(notes.clone(), path.clone(), true);
        assert_ne!(desk.0, 0);
        desk.ask(Ask::New);
        let wait = |what: &dyn Fn(&Stickies) -> bool| {
            (0..100).any(|_| {
                what(&lock(&notes)) || {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    false
                }
            })
        };
        assert!(wait(&|s| s.0.len() == 2));
        lock(&notes).0[1].text = "Milk".into();
        // The blank one goes, the other is only put away.
        desk.ask(Ask::HideAll);
        assert!(wait(&|s| s.0.len() == 1 && !s.0[0].shown));
        desk.end();
        let kept: Stickies = store::load(&path);
        assert_eq!(kept.0[0].text, "Milk");
        let _ = std::fs::remove_file(path);
    }
}
