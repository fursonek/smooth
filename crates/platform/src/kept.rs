//! The notification-area icons Explorer keeps. Smooth asks every program to send its icon again when it starts, but some never
//! do, and the answers of others reach Explorer, whose taskbar steps in front at that very moment. Explorer's own taskbar is
//! still there, only hidden, and knows them all.
//!
//! Up to Windows 10 the icons are buttons of an ordinary toolbar, and what belongs to each lies in Explorer's memory. Windows 11
//! has no such toolbar; then there is nothing to read here.
use crate::util::text;
use std::ffi::c_void;
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Memory::{VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_VM_OPERATION, PROCESS_VM_READ};
use windows::Win32::UI::Controls::{TBBUTTON, TB_BUTTONCOUNT, TB_GETBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Kept {
    pub hwnd: isize,
    pub uid: u32,
    pub guid: u128,
    pub callback: u32,
    pub version: u32,
    pub hicon: isize,
    pub tip: String,
    pub hidden: bool,
}

/// What Explorer stores for a button: window, number, message, state, version, picture, two times and a preference, then the
/// path of the program, the tooltip, one more number and the GUID.
const SIZE: usize = 1108;
fn parse(b: &[u8; SIZE]) -> Kept {
    let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let long = |at: usize| i64::from_le_bytes(b[at..at + 8].try_into().unwrap()) as isize;
    let tip: Vec<u16> = b[568..1088].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    Kept { hwnd: long(0), uid: u(8), callback: u(12), hidden: u(16) & NIS_HIDDEN != 0, version: u(20), hicon: long(24), tip: text(&tip), guid: u128::from_le_bytes(b[1092..1108].try_into().unwrap()) }
}
const NIS_HIDDEN: u32 = 1;

/// `None` if Explorer does not answer in time.
fn ask(h: HWND, m: u32, w: usize, l: isize) -> Option<usize> {
    let mut out = 0usize;
    let ok = unsafe { SendMessageTimeoutW(h, m, WPARAM(w), LPARAM(l), SMTO_ABORTIFHUNG, 300, Some(&mut out)) };
    (ok.0 != 0).then_some(out)
}

struct Explorer(HANDLE);
impl Drop for Explorer {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
impl Explorer {
    fn read(&self, at: *const c_void, to: &mut [u8]) -> bool {
        !at.is_null() && unsafe { ReadProcessMemory(self.0, at, to.as_mut_ptr() as *mut _, to.len(), None) }.is_ok()
    }
    fn buttons(&self, bar: HWND, out: &mut Vec<Kept>) -> Option<()> {
        let n = ask(bar, TB_BUTTONCOUNT, 0, 0)?.min(500);
        if n == 0 {
            return Some(());
        }
        unsafe {
            // Explorer can only write to its own memory.
            let room = VirtualAllocEx(self.0, None, size_of::<TBBUTTON>(), MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE);
            if room.is_null() {
                return None;
            }
            for i in 0..n {
                // Out of patience, leave the room where it is: Explorer may still write to it.
                if ask(bar, TB_GETBUTTON, i, room as isize)? == 0 {
                    continue;
                }
                let mut button = [0u8; size_of::<TBBUTTON>()];
                let mut icon = [0u8; SIZE];
                if self.read(room, &mut button) {
                    let at = std::ptr::read_unaligned(button.as_ptr() as *const TBBUTTON).dwData;
                    if self.read(at as *const _, &mut icon) {
                        out.push(parse(&icon));
                    }
                }
            }
            let _ = VirtualFreeEx(self.0, room, 0, MEM_RELEASE);
        }
        Some(())
    }
}

/// The toolbars with the icons that are shown, those folded away, and those Explorer moves next to the clock.
fn toolbars(bar: HWND) -> Option<Vec<HWND>> {
    unsafe {
        let area = FindWindowExW(Some(bar), None, w!("TrayNotifyWnd"), None).ok()?;
        let toolbar = |h: HWND| FindWindowExW(Some(h), None, w!("ToolbarWindow32"), None).ok();
        let shown = toolbar(FindWindowExW(Some(area), None, w!("SysPager"), None).ok()?)?;
        let folded = FindWindowW(w!("NotifyIconOverflowWindow"), None).ok().filter(|h| crate::wins::pid(*h) == crate::wins::pid(bar));
        Some([Some(shown), toolbar(area), folded.and_then(toolbar)].into_iter().flatten().collect())
    }
}

/// The taskbar and number of icons last time, and how often we were asked since they were read.
static LAST: Mutex<(isize, usize, u32)> = Mutex::new((0, 0, 0));
/// Reading takes some milliseconds, counting next to nothing. So the icons are read while a taskbar is new, when their number
/// changes, and now and then in case one took the place of another. Asked every two seconds.
fn due(last: &mut (isize, usize, u32), bar: isize, n: usize) -> bool {
    const NEW: u32 = 10;
    const NOW_AND_THEN: u32 = 15;
    if last.0 != bar {
        *last = (bar, n, 0);
        return true;
    }
    last.2 += 1;
    let due = last.2 < NEW || last.1 != n || last.2.is_multiple_of(NOW_AND_THEN);
    last.1 = n;
    due
}
/// As `icons`, but `None` as well when there is probably nothing new.
pub fn news(bar: HWND) -> Option<Vec<Kept>> {
    let n = toolbars(bar)?.into_iter().map(|h| ask(h, TB_BUTTONCOUNT, 0, 0)).sum::<Option<usize>>()?;
    let due = due(&mut LAST.lock().unwrap(), crate::util::id(bar), n);
    if due {
        icons(bar)
    } else {
        None
    }
}
/// Read them all the next time, for a list that starts empty.
pub fn forget() {
    *LAST.lock().unwrap() = (0, 0, 0);
}

/// All icons of Explorer's taskbar `bar`, wherever it puts them. `None` when they cannot be read, which does not mean that
/// there are none.
pub fn icons(bar: HWND) -> Option<Vec<Kept>> {
    unsafe {
        let toolbars = toolbars(bar)?;
        let area = FindWindowExW(Some(bar), None, w!("TrayNotifyWnd"), None).ok()?;
        let explorer = Explorer(OpenProcess(PROCESS_VM_OPERATION | PROCESS_VM_READ, false, crate::wins::pid(bar)).ok()?);
        let mut out = vec![];
        for bar in toolbars {
            explorer.buttons(bar, &mut out)?;
        }
        // "Meet Now" is part of the taskbar itself and opens there, out of sight. And some programs are gone without a word.
        out.retain(|k| k.hwnd != crate::util::id(area) && IsWindow(Some(crate::util::hwnd(k.hwnd))).as_bool());
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_explorer_stores() {
        let mut b = [0u8; SIZE];
        let mut put = |at: usize, v: &[u8]| b[at..at + v.len()].copy_from_slice(v);
        put(0, &0x205bai64.to_le_bytes());
        put(8, &3u32.to_le_bytes());
        put(12, &0x8001u32.to_le_bytes());
        put(16, &0x1000_0001u32.to_le_bytes());
        put(20, &4u32.to_le_bytes());
        put(24, &0x0b84_0e25i64.to_le_bytes());
        put(48, &[b'C', 0, b':', 0]);
        put(568, &[b'H', 0, b'i', 0]);
        put(1092, &7u128.to_le_bytes());
        let k = Kept { hwnd: 0x205ba, uid: 3, guid: 7, callback: 0x8001, version: 4, hicon: 0x0b84_0e25, tip: "Hi".into(), hidden: true };
        assert_eq!(parse(&b), k);
    }
    #[test]
    fn a_window_without_icons_tells_nothing() {
        assert_eq!(icons(HWND::default()), None);
    }
    #[test]
    fn icons_are_read_when_there_may_be_something_new() {
        let mut last = (0, 0, 0);
        assert!((0..10).all(|_| due(&mut last, 5, 20)), "a new taskbar");
        assert!(!due(&mut last, 5, 20));
        assert!(due(&mut last, 5, 21), "one more icon");
        assert!(!due(&mut last, 5, 21));
        assert_eq!((0..30).filter(|_| due(&mut last, 5, 21)).count(), 2, "now and then");
        assert!(due(&mut last, 6, 21), "Explorer started again");
    }
    #[test]
    #[ignore = "shows what is on this computer"]
    fn on_this_computer() {
        let bar = crate::taskbar::explorer_bars()[0];
        for _ in 0..3 {
            let since = std::time::Instant::now();
            let n = icons(bar).map(|k| k.len());
            let read = since.elapsed();
            let _ = toolbars(bar).unwrap().into_iter().map(|h| ask(h, TB_BUTTONCOUNT, 0, 0)).sum::<Option<usize>>();
            println!("{n:?} in {read:?}, counted in {:?}", since.elapsed() - read);
        }
        for k in icons(bar).unwrap() {
            let pic = crate::image::from_hicon(HICON(k.hicon as _)).map(|p| (p.w, p.h));
            println!("{:?} {pic:?} hidden {} v{} {:032x}", k.tip, k.hidden, k.version, k.guid);
        }
    }
}
