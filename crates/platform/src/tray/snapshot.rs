//! Icons already present on Explorer's classic taskbar. Some programs never
//! answer TaskbarCreated. Pinned, temporarily promoted and overflow icons have
//! separate toolbars, even when the overflow is closed.
use super::{image, pin_key, text, Icon, Request, DELETE, SCANNED};
use crate::{util, wins};
use std::collections::HashSet;
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::{TBBUTTON, TBSTATE_HIDDEN, TB_BUTTONCOUNT, TB_GETBUTTON};
use windows::Win32::UI::Shell::NIS_HIDDEN;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Default)]
pub(super) struct Scan {
    pending: Option<Receiver<Option<Vec<Icon>>>>,
    // A delayed snapshot must not undo a change, especially a delete.
    touched: HashSet<(u128, isize, u32)>,
}

impl Scan {
    pub(super) fn start(&mut self) -> bool {
        if self.pending.is_some() {
            return true;
        }
        if !cfg!(target_pointer_width = "64") || util::win11() {
            return false;
        }
        let (tx, rx) = channel();
        self.pending = Some(rx);
        let thread = unsafe { GetCurrentThreadId() };
        util::thread("tray-snapshot", move || {
            if tx.send(read()).is_ok() {
                let _ = unsafe { PostThreadMessageW(thread, SCANNED, WPARAM(0), LPARAM(0)) };
            }
        });
        true
    }

    pub(super) fn note(&mut self, r: &Request, known: bool) {
        // A partial modify of an unknown icon still needs the original registration.
        if self.pending.is_some() && (known || r.what == DELETE) {
            self.touched.insert((r.icon_guid(), r.hwnd, r.uid));
        }
    }

    pub(super) fn finish(&mut self, icons: &mut Vec<Icon>) -> Option<bool> {
        let result = self.pending.take()?.try_recv().ok().flatten();
        let changed = result.map(|items| self.merge(icons, items));
        self.touched.clear();
        changed
    }

    fn merge(&self, icons: &mut Vec<Icon>, items: Vec<Icon>) -> bool {
        let touched = |icon: &Icon| self.touched.iter().any(|&(g, h, u)| icon.matches(g, h, u));
        let len = icons.len();
        icons.retain(|i| !i.imported || touched(i) || items.iter().any(|new| i.matches(new.guid, new.hwnd, new.uid)));
        let mut changed = len != icons.len();
        for new in items {
            // Keep hidden registrations so a later NIM_MODIFY can reveal them.
            if touched(&new) || new.of_windows() {
                continue;
            }
            if let Some(old) = icons.iter_mut().find(|i| i.matches(new.guid, new.hwnd, new.uid)) {
                if old.imported && *old != new {
                    *old = new;
                    changed = true;
                } else if old.image.is_none() && new.image.is_some() {
                    old.image = new.image;
                    changed = true;
                }
            } else {
                icons.push(new);
                changed = true;
            }
        }
        changed
    }
}

// Explorer's private toolbar item layout (ManagedShell, ExplorerTrayService).
#[repr(C)]
struct Item {
    window: isize,
    uid: u32,
    callback: u32,
    state: u32,
    version: u32,
    icon: isize,
    timer: usize,
    preference: u32,
    sound_time: u32,
    exe: [u16; 260],
    tip: [u16; 260],
    seconds: u32,
    guid: [u8; 16],
}

impl Item {
    fn into_icon(self, button_hidden: bool) -> Option<Icon> {
        if self.version > 4 || !wins::exists(self.window) {
            return None;
        }
        let hidden = button_hidden || self.state & NIS_HIDDEN.0 != 0;
        let guid = u128::from_le_bytes(self.guid);
        let key = pin_key(self.window, self.uid, guid);
        let mut tip = text(&self.tip);
        if tip.trim().is_empty() {
            tip = util::file_stem(&text(&self.exe));
        }
        // Some owners destroy the original HICON as soon as Explorer has copied it.
        let image = image::from_hicon(HICON(self.icon as _)).or_else(|| {
            let path = util::process_path(super::window_pid(self.window))?;
            crate::apps::icon(&path, 16)
        });
        Some(Icon { hwnd: self.window, uid: self.uid, guid, pin_key: key, tip, image: image.map(Into::into), hidden, callback: self.callback, version: self.version, imported: true })
    }
}

// TB_GETBUTTON is above WM_USER. The toolbar needs its output buffer in
// Explorer's address space. No code runs there on our behalf.
struct Buttons {
    process: HANDLE,
    buffer: *mut c_void,
}

impl Drop for Buttons {
    fn drop(&mut self) {
        unsafe {
            let _ = VirtualFreeEx(self.process, self.buffer, 0, MEM_RELEASE);
            let _ = CloseHandle(self.process);
        }
    }
}

impl Buttons {
    fn new(pid: u32) -> Option<Self> {
        unsafe {
            let process = OpenProcess(PROCESS_VM_READ | PROCESS_VM_OPERATION, false, pid).ok()?;
            let buffer = VirtualAllocEx(process, None, size_of::<TBBUTTON>(), MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE);
            if buffer.is_null() {
                let _ = CloseHandle(process);
                return None;
            }
            Some(Self { process, buffer })
        }
    }

    // Only for the plain integer fields of TBBUTTON and Item.
    unsafe fn read<T>(&self, at: *const c_void) -> Option<T> {
        let mut data = std::mem::MaybeUninit::<T>::uninit();
        unsafe {
            ReadProcessMemory(self.process, at, data.as_mut_ptr().cast(), size_of::<T>(), None).ok()?;
            Some(data.assume_init())
        }
    }

    fn collect(&self, toolbar: HWND, pid: u32, icons: &mut Vec<Icon>) -> Option<()> {
        if wins::pid(toolbar) != pid {
            return None;
        }
        unsafe {
            let mut count = 0;
            if SendMessageTimeoutW(toolbar, TB_BUTTONCOUNT, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 500, Some(&mut count)).0 == 0 || count > 1024 {
                return None;
            }
            for n in 0..count {
                // Keep the output buffer alive until the toolbar finishes writing it.
                // This runs on a worker, never on the tray host or the interface thread.
                if SendMessageW(toolbar, TB_GETBUTTON, Some(WPARAM(n)), Some(LPARAM(self.buffer as isize))).0 == 0 {
                    return None;
                }
                let button: TBBUTTON = self.read(self.buffer)?;
                if button.dwData == 0 {
                    continue;
                }
                let hidden = button.fsState & TBSTATE_HIDDEN as u8 != 0;
                if let Some(icon) = self.read::<Item>(button.dwData as _)?.into_icon(hidden) {
                    icons.push(icon);
                }
            }
        }
        Some(())
    }
}

fn read() -> Option<Vec<Icon>> {
    let bar = super::explorer()?;
    let pid = wins::pid(bar);
    if pid == 0 || !wins::is_shell(pid) {
        return None;
    }
    let child = |parent, class| unsafe { FindWindowExW(Some(parent), None, class, None).ok() };
    let tray = child(bar, w!("TrayNotifyWnd"))?;
    let pager = child(tray, w!("SysPager"))?;
    let main = child(pager, w!("ToolbarWindow32"))?;
    let buttons = Buttons::new(pid)?;
    let mut icons = Vec::new();
    buttons.collect(main, pid, &mut icons)?;
    if let Some(promoted) = child(tray, w!("ToolbarWindow32")) {
        buttons.collect(promoted, pid, &mut icons)?;
    }
    if let Ok(overflow) = unsafe { FindWindowW(w!("NotifyIconOverflowWindow"), None) } {
        if let Some(extra) = child(overflow, w!("ToolbarWindow32")) {
            buttons.collect(extra, pid, &mut icons)?;
        }
    }
    Some(icons)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tray::{apply, parse, tests::wire, ADD, MODIFY, SETVERSION};
    use windows::Win32::UI::Shell::{NIF_GUID, NIF_MESSAGE, NIF_STATE, NIF_TIP};

    fn item(hwnd: isize, uid: u32, guid: u128) -> Icon {
        let image = image::Pixels { w: 1, h: 1, bgra: vec![255; 4] };
        Icon { hwnd, uid, guid, image: Some(image.into()), tip: "Existing".into(), callback: 0x403, version: 4, imported: true, ..Default::default() }
    }

    #[test]
    #[cfg(target_pointer_width = "64")]
    fn classic_toolbar_layout() {
        assert_eq!(size_of::<TBBUTTON>(), 32);
        assert_eq!(std::mem::offset_of!(Item, icon), 24);
        assert_eq!(std::mem::offset_of!(Item, tip), 568);
        assert_eq!(std::mem::offset_of!(Item, guid), 1092);
    }

    #[test]
    fn main_and_overflow_are_one_list_without_duplicates_or_system_icons() {
        let scan = Scan::default();
        let mut icons = vec![];
        let named = item(10, 0, 123);
        let numbered = item(11, 3, 0);
        let hidden = Icon { hidden: true, ..item(12, 1, 0) };
        let network = item(13, 0, 0x7820_AE74);
        let items = vec![named.clone(), numbered.clone(), named.clone(), hidden, network];
        assert!(scan.merge(&mut icons, items.clone()));
        assert_eq!(icons.iter().filter(|i| i.available()).collect::<Vec<_>>(), [&named, &numbered]);
        assert!(!scan.merge(&mut icons, items));
        assert!(scan.merge(&mut icons, vec![item(20, 0, 123)]));
        assert_eq!(icons, [item(20, 0, 123)], "an owner changed its window and the other icon went away");
    }

    #[test]
    fn live_registration_keeps_its_pin_and_takes_precedence_over_explorer() {
        let mut icons = vec![Icon { pin_key: "guid:keep".into(), ..item(10, 0, 123) }];
        let mut req = parse(&wire(ADD, 0, NIF_GUID.0 | NIF_MESSAGE.0 | NIF_TIP.0, "New")).unwrap();
        req.guid = 123;
        assert_eq!(apply(&mut icons, &req, |_| None, drop), Some(true));
        req.what = SETVERSION;
        req.version = 3;
        assert_eq!(apply(&mut icons, &req, |_| None, drop), Some(true));
        assert!(!Scan::default().merge(&mut icons, vec![item(10, 0, 123)]));
        assert!(!Scan::default().merge(&mut icons, vec![]));
        assert_eq!(icons.len(), 1);
        let i = &icons[0];
        assert_eq!((i.tip.as_str(), i.pin_key.as_str(), i.callback, i.version), ("New", "guid:keep", 1234, 3));
    }

    #[test]
    fn an_imported_icon_can_come_out_of_hiding_without_another_add() {
        let mut icons = vec![];
        let hidden = Icon { hidden: true, ..item(10, 0, 123) };
        Scan::default().merge(&mut icons, vec![hidden]);
        assert!(!icons[0].available());
        let mut modify = parse(&wire(MODIFY, 0, NIF_GUID.0 | NIF_STATE.0, "")).unwrap();
        modify.guid = 123;
        modify.hwnd = 0;
        modify.mask = NIS_HIDDEN.0;
        assert_eq!(apply(&mut icons, &modify, |_| None, drop), Some(true));
        assert!(icons[0].available());
        assert_eq!((icons[0].hwnd, icons[0].callback, icons[0].version), (10, 0x403, 4));
    }

    #[test]
    fn late_or_failed_scans_preserve_live_changes() {
        let mut scan = Scan::default();
        let mut icons = vec![item(10, 0, 123)];
        let (tx, rx) = channel();
        scan.pending = Some(rx);
        let mut delete = parse(&wire(DELETE, 0, NIF_GUID.0, "")).unwrap();
        delete.guid = 123;
        delete.hwnd = 0;
        scan.note(&delete, true);
        apply(&mut icons, &delete, |_| None, drop);
        tx.send(Some(vec![item(10, 0, 123), item(11, 1, 0)])).unwrap();
        assert_eq!(scan.finish(&mut icons), Some(true));
        assert_eq!(icons, [item(11, 1, 0)]);
        let (tx, rx) = channel();
        scan.pending = Some(rx);
        tx.send(None).unwrap();
        assert_eq!(scan.finish(&mut icons), None);
        assert_eq!(icons, [item(11, 1, 0)]);
    }
}
