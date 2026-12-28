//! Files and text dragged onto the bar from other programs.
use crate::win::{push, Ev};
use smooth_platform::clipboard;
use smooth_platform::util::hwnd;
use std::cell::Cell;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum DropMode {
    None = 0,
    /// Over the Pill or open Home Stash: accepts drop into Stash.
    Stash = 1,
    /// Over a running app icon, overflow button, window preview, or Show Desktop: hover-to-raise only (no drop).
    Hover = 2,
}

static MODE: AtomicU8 = AtomicU8::new(DropMode::None as u8);

pub fn set_mode(mode: DropMode) {
    MODE.store(mode as u8, Relaxed);
}

fn mode() -> DropMode {
    match MODE.load(Relaxed) {
        1 => DropMode::Stash,
        2 => DropMode::Hover,
        _ => DropMode::None,
    }
}

/// Choose a non-forbidden drag cursor from the source's allowed effects (`*out` on entry).
fn hover_effect(allowed: DROPEFFECT) -> DROPEFFECT {
    for e in [DROPEFFECT_MOVE, DROPEFFECT_COPY, DROPEFFECT_LINK] {
        if (allowed.0 & e.0) != 0 {
            return e;
        }
    }
    DROPEFFECT_NONE
}

fn drag_effect(good: bool, mode: DropMode, allowed: DROPEFFECT) -> DROPEFFECT {
    match mode {
        DropMode::Stash if good && (allowed.0 & DROPEFFECT_COPY.0) != 0 => DROPEFFECT_COPY,
        DropMode::Hover => hover_effect(allowed),
        _ => DROPEFFECT_NONE,
    }
}

/// Never advertise `DROPEFFECT_MOVE` or `DROPEFFECT_LINK` from `Drop`: releasing on an app icon is a no-op.
fn commit_effect(good: bool, mode: DropMode, allowed: DROPEFFECT) -> DROPEFFECT {
    if good && mode == DropMode::Stash && (allowed.0 & DROPEFFECT_COPY.0) != 0 {
        DROPEFFECT_COPY
    } else {
        DROPEFFECT_NONE
    }
}

#[implement(IDropTarget)]
struct Target {
    win: isize,
    /// Whether there is anything we can keep in what is being dragged.
    good: Cell<bool>,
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

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let allowed = unsafe { *out };
        unsafe {
            let ok = !crate::take::OURS.load(Relaxed) && d.as_ref().is_some_and(|d| [CF_HDROP, CF_UNICODETEXT].iter().any(|f| d.QueryGetData(&format(*f)).is_ok()));
            self.good.set(ok);
            let effect = drag_effect(ok, mode(), allowed);
            *out = effect;
            if let (Some(h), Some(d)) = (&self.helper, d.as_ref()) {
                let _ = h.DragEnter(hwnd(self.win), d, &POINT { x: pt.x, y: pt.y }, effect);
            }
        }
        push(Ev::Drag(self.win, Some((pt.x, pt.y))));
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let allowed = unsafe { *out };
        unsafe {
            let effect = drag_effect(self.good.get(), mode(), allowed);
            *out = effect;
            if let Some(h) = &self.helper {
                let _ = h.DragOver(&POINT { x: pt.x, y: pt.y }, effect);
            }
        }
        push(Ev::Drag(self.win, Some((pt.x, pt.y))));
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> {
        self.good.set(false);
        set_mode(DropMode::None);
        if let Some(h) = &self.helper {
            unsafe {
                let _ = h.DragLeave();
            }
        }
        push(Ev::Drag(self.win, None));
        Ok(())
    }
    fn Drop(&self, d: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, pt: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        let allowed = unsafe { *out };
        let effect = commit_effect(self.good.get(), mode(), allowed);
        unsafe { *out = effect };
        self.good.set(false);
        set_mode(DropMode::None);
        if let Some(d) = d.as_ref().filter(|_| effect != DROPEFFECT_NONE) {
            if let Some(h) = &self.helper {
                unsafe {
                    let _ = h.Drop(d, &POINT { x: pt.x, y: pt.y }, effect);
                }
            }
            let f = files(d);
            let t = if f.is_empty() { text(d) } else { None };
            push(Ev::Drop(self.win, (pt.x, pt.y), f, t));
        } else {
            if let Some(h) = &self.helper {
                unsafe {
                    let _ = h.DragLeave();
                }
            }
            push(Ev::Drag(self.win, None));
        }
        Ok(())
    }
}

/// Let things be dropped on a window.
pub fn accept(win: isize) {
    unsafe {
        let helper = CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).ok();
        let t: IDropTarget = Target { win, good: Cell::new(false), helper }.into();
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
    fn drag_and_commit_effects_respect_mode_and_allowed_flags() {
        let explorer = DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK;
        let browser = DROPEFFECT_COPY | DROPEFFECT_LINK;

        // Hover picks a clean allowed cursor while DragEnter/DragOver runs, but Drop is always a no-op.
        assert_eq!(drag_effect(true, DropMode::Hover, explorer), DROPEFFECT_MOVE);
        assert_eq!(drag_effect(false, DropMode::Hover, browser), DROPEFFECT_COPY);
        assert_eq!(drag_effect(false, DropMode::Hover, DROPEFFECT_LINK), DROPEFFECT_LINK);
        assert_eq!(drag_effect(true, DropMode::Hover, DROPEFFECT_NONE), DROPEFFECT_NONE);
        assert_eq!(commit_effect(true, DropMode::Hover, explorer), DROPEFFECT_NONE);
        assert_eq!(commit_effect(true, DropMode::Hover, browser), DROPEFFECT_NONE);

        // Stash only accepts COPY when the payload carries a format we can store.
        assert_eq!(drag_effect(true, DropMode::Stash, explorer), DROPEFFECT_COPY);
        assert_eq!(drag_effect(true, DropMode::Stash, DROPEFFECT_MOVE), DROPEFFECT_NONE);
        assert_eq!(drag_effect(false, DropMode::Stash, explorer), DROPEFFECT_NONE);
        assert_eq!(commit_effect(true, DropMode::Stash, explorer), DROPEFFECT_COPY);
        assert_eq!(commit_effect(true, DropMode::Stash, DROPEFFECT_MOVE), DROPEFFECT_NONE);
        assert_eq!(commit_effect(false, DropMode::Stash, explorer), DROPEFFECT_NONE);

        // None always reports NONE.
        assert_eq!(drag_effect(true, DropMode::None, explorer), DROPEFFECT_NONE);
        assert_eq!(commit_effect(true, DropMode::None, explorer), DROPEFFECT_NONE);
    }
}
