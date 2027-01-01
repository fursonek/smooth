//! Event-driven Windows UI Automation reader for `Weixin.exe`'s session list.
//! Runs on a dedicated background MTA thread with no polling, no logging, and no focus changes.
use crate::util::{process_path, text, thread};
use crate::Post;
use smooth_core::weixin::{is_weixin_exe, Delta, Tracker};
use std::collections::HashSet;
use std::sync::mpsc::{channel, Sender};
use windows::core::BOOL;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Accessibility::{
    CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomationCacheRequest, IUIAutomationCondition, IUIAutomationElement, TreeScope_Children, TreeScope_Descendants, UIA_AutomationIdPropertyId,
    UIA_ControlTypePropertyId, UIA_ListItemControlTypeId, UIA_NamePropertyId,
};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindow};

pub enum Ask {
    Seed,
    Flash(String, bool),
}

pub struct Reply {
    pub id: String,
    pub changes: Option<Vec<Delta>>,
}

struct Reader {
    uia: IUIAutomation,
    session: IUIAutomationCondition,
    row: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
    hwnd: Option<HWND>,
    list: Option<IUIAutomationElement>,
}

impl Reader {
    fn new() -> Option<Self> {
        let uia: IUIAutomation = unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).or_else(|_| CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)) }.ok()?;
        let session = unsafe { uia.CreatePropertyCondition(UIA_AutomationIdPropertyId, &VARIANT::from("session_list")) }.ok()?;
        let row = unsafe { uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &VARIANT::from(UIA_ListItemControlTypeId.0)) }.ok()?;
        let cache = unsafe { uia.CreateCacheRequest() }.ok()?;
        unsafe { cache.AddProperty(UIA_NamePropertyId) }.ok()?;
        Some(Self { uia, session, row, cache, hwnd: None, list: None })
    }

    fn connect(&mut self) -> bool {
        for h in weixin_windows() {
            let Ok(root) = (unsafe { self.uia.ElementFromHandle(h) }) else { continue };
            let Ok(name) = (unsafe { root.CurrentName() }) else { continue };
            let name = name.to_string();
            if name != "微信" && name != "Weixin" {
                continue;
            }
            if let Ok(list) = unsafe { root.FindFirst(TreeScope_Descendants, &self.session) } {
                self.hwnd = Some(h);
                self.list = Some(list);
                return true;
            }
        }
        false
    }

    fn read_once(&self) -> Option<Vec<String>> {
        let hwnd = self.hwnd?;
        if !unsafe { IsWindow(Some(hwnd)) }.as_bool() {
            return None;
        }
        let list = self.list.as_ref()?;
        let items = unsafe { list.FindAllBuildCache(TreeScope_Children, &self.row, &self.cache) }.ok()?;
        let len = unsafe { items.Length() }.ok()?;
        if len <= 0 {
            return None;
        }
        let mut out = Vec::with_capacity(len as usize);
        for i in 0..len {
            if let Ok(item) = unsafe { items.GetElement(i) } {
                if let Ok(name) = unsafe { item.CachedName() } {
                    out.push(name.to_string());
                }
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn read(&mut self) -> Option<Vec<String>> {
        if self.list.is_some() {
            if let Some(rows) = self.read_once() {
                return Some(rows);
            }
            self.hwnd = None;
            self.list = None;
        }
        if self.connect() {
            if let Some(rows) = self.read_once() {
                return Some(rows);
            }
            self.hwnd = None;
            self.list = None;
        }
        None
    }
}

/// Top-level windows belonging to any running `Weixin.exe` process, including those hidden in the tray.
fn weixin_windows() -> Vec<HWND> {
    let mut pids = HashSet::new();
    unsafe {
        if let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) {
            let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            let mut more = Process32FirstW(snap, &mut e).is_ok();
            while more {
                if text(&e.szExeFile).eq_ignore_ascii_case("weixin.exe") && process_path(e.th32ProcessID).is_some_and(|p| is_weixin_exe(&p)) {
                    pids.insert(e.th32ProcessID);
                }
                more = Process32NextW(snap, &mut e).is_ok();
            }
            let _ = CloseHandle(snap);
        }
    }
    if pids.is_empty() {
        return Vec::new();
    }
    struct Collect<'a> {
        pids: &'a HashSet<u32>,
        out: Vec<HWND>,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let ctx = unsafe { &mut *(l.0 as *mut Collect<'_>) };
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if ctx.pids.contains(&pid) {
            ctx.out.push(h);
        }
        BOOL(1)
    }
    let mut ctx = Collect { pids: &pids, out: Vec::new() };
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut ctx as *mut _ as isize));
    }
    ctx.out
}

/// Starts the on-demand Weixin UIA worker. Sleeps between requests and exits when the sender is dropped.
pub fn start(post: Post<Reply>) -> Sender<Ask> {
    let (tx, rx) = channel::<Ask>();
    thread("weixin", move || {
        let mut reader: Option<Reader> = None;
        let mut tracker = Tracker::default();
        while let Ok(ask) = rx.recv() {
            if reader.is_none() {
                reader = Reader::new();
            }
            let rows = reader.as_mut().and_then(Reader::read);
            match ask {
                Ask::Seed => {
                    if let Some(rows) = rows {
                        tracker.seed(&rows);
                    }
                }
                Ask::Flash(id, fresh) => {
                    let changes = rows.and_then(|r| tracker.flash(&r));
                    // Fall back to the app name just once, not on every blink.
                    if changes.as_ref().map_or(fresh, |v| !v.is_empty()) {
                        post(Reply { id, changes });
                    }
                }
            }
        }
    });
    let _ = tx.send(Ask::Seed);
    tx
}
