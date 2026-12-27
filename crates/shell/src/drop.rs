//! Files and text dragged onto the bar from other programs.
use crate::win::{push, Ev};
use smooth_platform::clipboard;
use smooth_platform::util::hwnd;
use std::cell::Cell;
use std::sync::atomic::Ordering::Relaxed;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

#[implement(IDropTarget)]
struct Target {
    win: isize,
    /// Whether there is anything we can keep in what is being dragged.
    good: Cell<bool>,
    /// Even an image the stash cannot keep can bring a window forward.
    external: Cell<bool>,
    /// Draws the dragged picture under the pointer, as Explorer does.
    helper: Option<IDropTargetHelper>,
}

fn format(cf: CLIPBOARD_FORMAT) -> FORMATETC {
    FORMATETC { cfFormat: cf.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}
fn files(d: &IDataObject) -> Vec<String> {
    unsafe {
        let Ok(mut m) = d.GetData(&format(CF_HDROP)) else { return vec![] };
        let v = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::dropped(HDROP(m.u.hGlobal.0)) } else { vec![] };
        ReleaseStgMedium(&mut m);
        v
    }
}
fn text(d: &IDataObject) -> Option<String> {
    unsafe {
        let mut m = d.GetData(&format(CF_UNICODETEXT)).ok()?;
        let s = if m.tymed == TYMED_HGLOBAL.0 as u32 { clipboard::text_in(m.u.hGlobal) } else { None };
        ReleaseStgMedium(&mut m);
        s
    }
}

impl Target {
    fn effect(&self) -> DROPEFFECT {
        if self.good.get() {
            DROPEFFECT_COPY
        } else {
            DROPEFFECT_NONE
        }
    }
}
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            self.external.set(!crate::take::OURS.load(Relaxed));
            let ok = self.external.get() && d.as_ref().is_some_and(|d| [CF_HDROP, CF_UNICODETEXT].iter().any(|f| d.QueryGetData(&format(*f)) == S_OK));
            self.good.set(ok);
            *out = self.effect();
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        if self.external.get() {
            push(Ev::Drag(self.win, Some((pt.x, pt.y, self.good.get()))));
        }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe {
            *out = self.effect();
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        if self.external.get() {
            push(Ev::Drag(self.win, Some((pt.x, pt.y, self.good.get()))));
        }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        if self.external.replace(false) {
            push(Ev::Drag(self.win, None));
        }
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe { *out = self.effect() };
        if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
            unsafe {
                let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, self.effect());
            }
        }
        let external = self.external.replace(false);
        if let Some(d) = d.as_ref().filter(|_| self.good.get()) {
            let f = files(d);
            let t = if f.is_empty() { text(d) } else { None };
            push(Ev::Drop(self.win, f, t));
        } else if external {
            push(Ev::Drag(self.win, None));
        }
        Ok(())
    }
}

/// Let things be dropped on a window.
pub fn accept(win: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, good: Cell::new(false), external: Cell::new(false), helper }.into();
        let _ = RegisterDragDrop(hwnd(win), &t);
    }
}
pub fn refuse(win: isize) {
    unsafe {
        let _ = RevokeDragDrop(hwnd(win));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_without_files_or_text_tracks_the_pointer_but_cannot_drop() -> Result<()> {
        unsafe {
            OleInitialize(None)?;
            {
                let data: IDataObject = SHCreateDataObject(None, None, None)?;
                let target: IDropTarget = Target { win: 1, good: Cell::new(false), external: Cell::new(false), helper: None }.into();
                let mut effect = DROPEFFECT_COPY;
                target.DragEnter(&data, MODIFIERKEYS_FLAGS(0), POINTL { x: 20, y: 30 }, &mut effect)?;
                assert_eq!(effect, DROPEFFECT_NONE);
                assert!(matches!(crate::win::next(), Some(Ev::Drag(1, Some((20, 30, false))))));
                target.DragOver(MODIFIERKEYS_FLAGS(0), POINTL { x: 21, y: 30 }, &mut effect)?;
                assert!(matches!(crate::win::next(), Some(Ev::Drag(1, Some((21, 30, false))))));
                target.DragLeave()?;
                assert!(matches!(crate::win::next(), Some(Ev::Drag(1, None))));
                assert!(crate::win::next().is_none());
            }
            OleUninitialize();
        }
        Ok(())
    }
}
