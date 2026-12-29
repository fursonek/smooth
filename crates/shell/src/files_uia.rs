//! Files accessibility tree: immutable, window-scoped snapshots with COM patterns for rows.
//! Actions never mutate browser state inside a COM callback; they queue to the Files UI thread,
//! and the queued path is revalidated against the current visible listing before acting.
#![allow(non_upper_case_globals)]
use crate::files_view::FilesView;
use smooth_core::files::browse::SelectionMode;
use smooth_core::Rect;
use smooth_platform::util::{hwnd, id as handle};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Variant::{VARIANT, VT_I4, VT_UNKNOWN};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;

/// Actions queued from UIA callbacks to the Files UI thread.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UiaAct {
    Invoke(PathBuf),
    Select(PathBuf, SelectionMode),
    Focus(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    List,
    Row,
}

#[derive(Clone)]
struct Node {
    id: usize,
    parent: usize,
    kind: Kind,
    name: String,
    path: PathBuf,
    /// Logical client-area DIPs; screen coordinates are computed on every UIA call.
    r: Rect,
    selected: bool,
    focused: bool,
}

struct Snap {
    nodes: Vec<Node>,
    focus: usize,
}

thread_local! {
    static SNAPS: RefCell<HashMap<isize, Rc<Snap>>> = RefCell::default();
    /// Root providers returned through WM_GETOBJECT, kept so teardown can disconnect them cleanly.
    static ROOTS: RefCell<HashMap<isize, Vec<IRawElementProviderSimple>>> = RefCell::default();
}

const LIST_ID: usize = 1;

fn snap(win: isize) -> Rc<Snap> {
    SNAPS.with_borrow(|s| s.get(&win).cloned().unwrap_or_else(|| Rc::new(Snap { nodes: Vec::new(), focus: LIST_ID })))
}

fn path_id(path: &Path) -> usize {
    use std::os::windows::ffi::OsStrExt;
    let mut h = 0xcbf29ce484222325u64;
    for u in path.as_os_str().encode_wide() {
        h ^= u as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    (((h ^ (h >> 32)) as usize) & 0x3fff_fffe) + 2
}

fn build_snapshot(view: &FilesView, w: f32, h: f32) -> Snap {
    let (list, rows) = view.uia_rows(w, h);
    let mut nodes = Vec::with_capacity(rows.len() + 1);
    nodes.push(Node { id: LIST_ID, parent: 0, kind: Kind::List, name: view.folder().to_string_lossy().to_string(), path: view.folder().to_path_buf(), r: list, selected: false, focused: false });
    for row in rows {
        nodes.push(Node { id: path_id(&row.path), parent: LIST_ID, kind: Kind::Row, name: row.name, path: row.path, r: row.rect, selected: row.selected, focused: row.focused });
    }
    let focus = nodes.iter().find(|n| n.focused).map(|n| n.id).unwrap_or(LIST_ID);
    Snap { nodes, focus }
}

/// Publish the just-painted view. Called on the UI thread after every successful repaint.
pub fn publish(win: isize, view: &FilesView, w: f32, h: f32, _scale: f32) {
    let s = build_snapshot(view, w, h);
    SNAPS.with_borrow_mut(|m| {
        m.insert(win, Rc::new(s));
    });
}

pub fn forget(win: isize) {
    let had_snap = SNAPS.with_borrow_mut(|s| s.remove(&win)).is_some();
    let roots = ROOTS.with_borrow_mut(|r| r.remove(&win)).unwrap_or_default();
    if had_snap || !roots.is_empty() {
        for root in roots {
            unsafe {
                let _ = UiaDisconnectProvider(&root);
            }
        }
        unsafe {
            // Clear UIA's raised-event map for this HWND after disconnecting tracked roots.
            UiaReturnRawElementProvider(hwnd(win), WPARAM(0), LPARAM(0), None);
        }
    }
}

pub fn answer(h: HWND, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let win = handle(h);
    if l.0 as i32 != UiaRootObjectId || !SNAPS.with_borrow(|s| s.contains_key(&win)) {
        return None;
    }
    let root: IRawElementProviderSimple = Root { win }.into();
    ROOTS.with_borrow_mut(|r| r.entry(win).or_default().push(root.clone()));
    Some(unsafe { UiaReturnRawElementProvider(h, w, l, &root) })
}

fn missing() -> Error {
    Error::from_hresult(HRESULT(UIA_E_ELEMENTNOTAVAILABLE as i32))
}
fn nothing<T>() -> Result<T> {
    Err(Error::empty())
}
fn on_list(win: isize) -> Result<Rc<Snap>> {
    let s = snap(win);
    if s.nodes.is_empty() {
        Err(missing())
    } else {
        Ok(s)
    }
}
fn node(win: isize, id: usize, path: Option<&Path>) -> Result<(Rc<Snap>, Node)> {
    let s = on_list(win)?;
    let n = s.nodes.iter().find(|n| n.id == id && path.is_none_or(|p| n.path.as_path() == p)).cloned().ok_or_else(missing)?;
    Ok((s, n))
}
fn screen_rect(win: isize, r: Rect) -> UiaRect {
    let h = hwnd(win);
    let mut pt = POINT::default();
    let scale = unsafe {
        let _ = ClientToScreen(h, &mut pt);
        GetDpiForWindow(h).max(96) as f64 / 96.0
    };
    UiaRect { left: pt.x as f64 + r.x as f64 * scale, top: pt.y as f64 + r.y as f64 * scale, width: r.w as f64 * scale, height: r.h as f64 * scale }
}
fn contains(win: isize, r: Rect, x: f64, y: f64) -> bool {
    let s = screen_rect(win, r);
    x >= s.left && x <= s.left + s.width && y >= s.top && y <= s.top + s.height
}
fn runtime(kind: Kind, id: usize) -> Result<*mut SAFEARRAY> {
    let kind = match kind {
        Kind::List => 1i32,
        Kind::Row => 2i32,
    };
    let vals = [UiaAppendRuntimeId as i32, kind, ((id >> 16) & 0xffff) as i32, (id & 0xffff) as i32];
    unsafe {
        let a = SafeArrayCreateVector(VT_I4, 0, vals.len() as u32);
        for (i, v) in vals.iter().enumerate() {
            SafeArrayPutElement(a, &(i as i32), v as *const i32 as _)?;
        }
        Ok(a)
    }
}

/// Raise the corresponding UIA event after the UI-thread action has repainted the snapshot.
pub fn raise_event(win: isize, path: &Path, invoke: bool) {
    let s = snap(win);
    let Some(n) = s.nodes.iter().find(|n| n.kind == Kind::Row && n.path == path) else {
        return;
    };
    let p: IRawElementProviderSimple = Row { win, id: n.id, path: n.path.clone() }.into();
    let event = if invoke { UIA_Invoke_InvokedEventId } else { UIA_SelectionItem_ElementSelectedEventId };
    unsafe {
        let _ = UiaRaiseAutomationEvent(&p, event);
    }
}
fn ask(win: isize, a: UiaAct) {
    crate::files_window::uia_act(win, a);
    crate::win::nudge(win);
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IRawElementProviderFragmentRoot)]
struct Root {
    win: isize,
}
impl IRawElementProviderSimple_Impl for Root_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, _: UIA_PATTERN_ID) -> Result<IUnknown> {
        on_list(self.win)?;
        nothing()
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        on_list(self.win)?;
        Ok(match p {
            UIA_NamePropertyId => VARIANT::from(smooth_core::i18n::tr("Files")),
            UIA_ControlTypePropertyId => VARIANT::from(UIA_WindowControlTypeId.0),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        unsafe { UiaHostProviderFromHwnd(hwnd(self.win)) }
    }
}
impl IRawElementProviderFragment_Impl for Root_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        on_list(self.win)?;
        match d {
            NavigateDirection_FirstChild | NavigateDirection_LastChild => Ok(List { win: self.win, id: LIST_ID }.into()),
            _ => nothing(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        on_list(self.win)?;
        let mut r = RECT::default();
        unsafe { GetWindowRect(hwnd(self.win), &mut r)? };
        Ok(UiaRect { left: r.left as f64, top: r.top as f64, width: (r.right - r.left) as f64, height: (r.bottom - r.top) as f64 })
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        on_list(self.win)?;
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { win: self.win }.into())
    }
}
impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> {
        let s = on_list(self.win)?;
        if let Some(n) = s.nodes.iter().find(|n| n.kind == Kind::Row && contains(self.win, n.r, x, y)) {
            return Ok(Row { win: self.win, id: n.id, path: n.path.clone() }.into());
        }
        if s.nodes.iter().any(|n| n.kind == Kind::List && contains(self.win, n.r, x, y)) {
            return Ok(List { win: self.win, id: LIST_ID }.into());
        }
        nothing()
    }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> {
        let s = on_list(self.win)?;
        let n = s.nodes.iter().find(|n| n.id == s.focus).or_else(|| s.nodes.first()).ok_or_else(missing)?;
        Ok(fragment(self.win, n))
    }
}
fn fragment(win: isize, n: &Node) -> IRawElementProviderFragment {
    match n.kind {
        Kind::List => List { win, id: n.id }.into(),
        Kind::Row => Row { win, id: n.id, path: n.path.clone() }.into(),
    }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, ISelectionProvider)]
struct List {
    win: isize,
    id: usize,
}
impl List {
    fn get<T>(&self, f: impl FnOnce(&Snap, &Node) -> T) -> Result<T> {
        node(self.win, self.id, None).map(|(s, n)| f(&s, &n))
    }
    fn again(&self) -> List {
        List { win: self.win, id: self.id }
    }
}
impl IRawElementProviderSimple_Impl for List_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.get(|_, _| ())?;
        if p == UIA_SelectionPatternId {
            ISelectionProvider::from(self.again()).cast()
        } else {
            nothing()
        }
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let focus = snap(self.win).focus == self.id;
        self.get(|_, n| match p {
            UIA_NamePropertyId => VARIANT::from(n.name.as_str()),
            UIA_ControlTypePropertyId => VARIANT::from(UIA_ListControlTypeId.0),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(true),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(focus),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_AutomationIdPropertyId => VARIANT::from("files-list"),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}
impl IRawElementProviderFragment_Impl for List_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let s = on_list(self.win)?;
        match d {
            NavigateDirection_Parent => Ok(Root { win: self.win }.into()),
            NavigateDirection_FirstChild => s.nodes.iter().find(|n| n.parent == self.id).map(|n| fragment(self.win, n)).ok_or_else(Error::empty),
            NavigateDirection_LastChild => s.nodes.iter().rev().find(|n| n.parent == self.id).map(|n| fragment(self.win, n)).ok_or_else(Error::empty),
            _ => nothing(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.get(|_, _| ())?;
        runtime(Kind::List, self.id)
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.get(|_, n| screen_rect(self.win, n.r))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        self.get(|_, _| ())?;
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { win: self.win }.into())
    }
}
impl ISelectionProvider_Impl for List_Impl {
    fn GetSelection(&self) -> Result<*mut SAFEARRAY> {
        let s = on_list(self.win)?;
        let selected: Vec<&Node> = s.nodes.iter().filter(|n| n.kind == Kind::Row && n.selected).collect();
        let a = unsafe { SafeArrayCreateVector(VT_UNKNOWN, 0, selected.len() as u32) };
        for (i, n) in selected.iter().enumerate() {
            let p: IRawElementProviderSimple = Row { win: self.win, id: n.id, path: n.path.clone() }.into();
            unsafe {
                // SafeArrayPutElement AddRefs VT_UNKNOWN elements; the local p then drops its own reference.
                SafeArrayPutElement(a, &(i as i32), p.as_raw() as *const _)?;
            }
        }
        Ok(a)
    }
    fn CanSelectMultiple(&self) -> Result<BOOL> {
        Ok(true.into())
    }
    fn IsSelectionRequired(&self) -> Result<BOOL> {
        Ok(false.into())
    }
}

#[implement(IRawElementProviderSimple, IRawElementProviderFragment, IInvokeProvider, ISelectionItemProvider)]
struct Row {
    win: isize,
    id: usize,
    path: PathBuf,
}
impl Row {
    fn get<T>(&self, f: impl FnOnce(&Node) -> T) -> Result<T> {
        node(self.win, self.id, Some(&self.path)).map(|(_, n)| f(&n))
    }
    fn again(&self) -> Row {
        Row { win: self.win, id: self.id, path: self.path.clone() }
    }
}
impl IRawElementProviderSimple_Impl for Row_Impl {
    fn ProviderOptions(&self) -> Result<ProviderOptions> {
        Ok(ProviderOptions_ServerSideProvider | ProviderOptions_UseComThreading)
    }
    fn GetPatternProvider(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        self.get(|_| ())?;
        match p {
            UIA_InvokePatternId => IInvokeProvider::from(self.again()).cast(),
            UIA_SelectionItemPatternId => ISelectionItemProvider::from(self.again()).cast(),
            _ => nothing(),
        }
    }
    fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        let focus = snap(self.win).focus == self.id;
        self.get(|n| match p {
            UIA_NamePropertyId => VARIANT::from(n.name.as_str()),
            UIA_ControlTypePropertyId => VARIANT::from(UIA_ListItemControlTypeId.0),
            UIA_IsKeyboardFocusablePropertyId => VARIANT::from(true),
            UIA_HasKeyboardFocusPropertyId => VARIANT::from(focus),
            UIA_IsControlElementPropertyId | UIA_IsContentElementPropertyId => VARIANT::from(true),
            UIA_IsOffscreenPropertyId => VARIANT::from(false),
            UIA_AutomationIdPropertyId => VARIANT::from(format!("{:x}", n.id).as_str()),
            _ => VARIANT::default(),
        })
    }
    fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
        nothing()
    }
}
impl IRawElementProviderFragment_Impl for Row_Impl {
    fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let s = on_list(self.win)?;
        let rows: Vec<&Node> = s.nodes.iter().filter(|n| n.parent == LIST_ID).collect();
        let at = rows.iter().position(|n| n.id == self.id && n.path == self.path).ok_or_else(missing)?;
        match d {
            NavigateDirection_Parent => Ok(List { win: self.win, id: LIST_ID }.into()),
            NavigateDirection_NextSibling => rows.get(at + 1).map(|n| fragment(self.win, n)).ok_or_else(Error::empty),
            NavigateDirection_PreviousSibling if at > 0 => Ok(fragment(self.win, rows[at - 1])),
            _ => nothing(),
        }
    }
    fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> {
        self.get(|_| ())?;
        runtime(Kind::Row, self.id)
    }
    fn BoundingRectangle(&self) -> Result<UiaRect> {
        self.get(|n| screen_rect(self.win, n.r))
    }
    fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> {
        Ok(std::ptr::null_mut())
    }
    fn SetFocus(&self) -> Result<()> {
        self.get(|_| ())?;
        ask(self.win, UiaAct::Focus(self.path.clone()));
        Ok(())
    }
    fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> {
        Ok(Root { win: self.win }.into())
    }
}
impl IInvokeProvider_Impl for Row_Impl {
    fn Invoke(&self) -> Result<()> {
        self.get(|_| ())?;
        ask(self.win, UiaAct::Invoke(self.path.clone()));
        Ok(())
    }
}
impl ISelectionItemProvider_Impl for Row_Impl {
    fn Select(&self) -> Result<()> {
        self.get(|_| ())?;
        ask(self.win, UiaAct::Select(self.path.clone(), SelectionMode::Replace));
        Ok(())
    }
    fn AddToSelection(&self) -> Result<()> {
        self.get(|_| ())?;
        ask(self.win, UiaAct::Select(self.path.clone(), SelectionMode::Add));
        Ok(())
    }
    fn RemoveFromSelection(&self) -> Result<()> {
        self.get(|_| ())?;
        ask(self.win, UiaAct::Select(self.path.clone(), SelectionMode::Remove));
        Ok(())
    }
    fn IsSelected(&self) -> Result<BOOL> {
        self.get(|n| BOOL::from(n.selected))
    }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> {
        Ok(List { win: self.win, id: LIST_ID }.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_exposes_rows_with_unicode_names_selection_and_focus() {
        let view = FilesView::fixture();
        let s = build_snapshot(&view, 1000.0, 680.0);
        assert!(s.nodes.iter().any(|n| n.kind == Kind::Row && n.name == "স্ক্রিনশট.png"));
        assert!(s.nodes.iter().any(|n| n.kind == Kind::Row && n.name == "README.md" && n.selected));
        assert!(s.nodes.len() > 2);
        assert!(s.nodes.iter().all(|n| n.r.x >= 0.0 && n.r.y >= 0.0));
    }
    #[test]
    fn stale_missing_window_returns_element_not_available() {
        let missing_win = -987_654_i32 as isize;
        let err = match on_list(missing_win) {
            Err(e) => e,
            Ok(_) => panic!("missing snapshot must fail"),
        };
        assert_eq!(err.code().0 as u32, UIA_E_ELEMENTNOTAVAILABLE);
        let err = match node(missing_win, 2, None) {
            Err(e) => e,
            Ok(_) => panic!("missing node must fail"),
        };
        assert_eq!(err.code().0 as u32, UIA_E_ELEMENTNOTAVAILABLE);
    }
    #[test]
    fn row_ids_are_stable_for_paths_and_distinct_per_item() {
        let a = path_id(Path::new(r"C:\a\one.txt"));
        let b = path_id(Path::new(r"C:\a\two.txt"));
        assert_ne!(a, b);
        assert_eq!(a, path_id(Path::new(r"C:\a\one.txt")));
        assert!(a >= 2 && b >= 2);
    }
}
