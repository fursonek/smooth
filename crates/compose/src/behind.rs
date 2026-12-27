//! What lies behind a window, sharp and alive, as a visual of our own. The backdrop brush of the system
//! is blurred beyond recognition and refuses to be transformed, so glass could not bend it.
//!
//! It is put together from the live pictures the previews of the taskbar are made of, one of each window. Windows has
//! a picture of all of them in one as well, but with that the compositor never sleeps again. If anything here is
//! missing, there is no `Behind`, and glass makes do with the backdrop brush.
use crate::gfx::Gfx;
use crate::thumbs::{live, shared};
use std::cell::RefCell;
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Device;
use windows::Win32::Graphics::DirectComposition::IDCompositionDevice;
use windows::Win32::Graphics::Dwm::DwmUnregisterThumbnail;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

#[interface("22118adf-23f1-4801-bcfa-66cbf48cc51b")]
unsafe trait IInteropCompositorFactory: IUnknown {
    // The three of IInspectable.
    unsafe fn iids(&self) -> HRESULT;
    unsafe fn class(&self) -> HRESULT;
    unsafe fn trust(&self) -> HRESULT;
    unsafe fn create(&self, device: *mut c_void, callback: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT;
}

/// A compositor that takes in visuals of DirectComposition. In everything else it is like the usual one.
pub(crate) fn compositor(device: &ID2D1Device) -> Result<Compositor> {
    let mut out = std::ptr::null_mut();
    unsafe {
        factory::<Compositor, IInteropCompositorFactory>()?.create(device.as_raw(), std::ptr::null_mut(), &Compositor::IID, &mut out).ok()?;
        Type::from_abi(out)
    }
}

/// Glass softens what is behind it, so half of the pixels each way are enough. That is a quarter of the work.
pub(crate) const FINE: f32 = 0.5;

/// A window and its place on the desktop: `x, y, w, h`.
pub type Pane = (isize, (i32, i32, i32, i32));

pub struct Behind {
    /// Has the same origin as our window and is `FINE` times as large.
    pub(crate) view: ContainerVisual,
    page: ContainerVisual,
    device: IDCompositionDevice,
    win: HWND,
    at: (i32, i32),
    shown: RefCell<Vec<Live>>,
}

struct Live {
    pane: Pane,
    id: isize,
    visual: Visual,
}
impl Drop for Live {
    fn drop(&mut self) {
        let _ = unsafe { DwmUnregisterThumbnail(self.id) };
    }
}

impl Behind {
    /// `win` covers `w`×`h` pixels of the desktop from `x`, `y`.
    pub fn new(gfx: &Gfx, win: isize, (x, y, w, h): (i32, i32, i32, i32)) -> Result<Behind> {
        shared().ok_or(Error::from(E_NOTIMPL))?;
        let page = gfx.compositor.CreateContainerVisual()?;
        page.SetSize(Vector2 { X: w as f32, Y: h as f32 })?;
        page.SetScale(Vector3 { X: FINE, Y: FINE, Z: 1.0 })?;
        let view = gfx.compositor.CreateContainerVisual()?;
        view.SetSize(Vector2 { X: w as f32 * FINE, Y: h as f32 * FINE })?;
        view.Children()?.InsertAtTop(&page)?;
        Ok(Behind { view, page, device: gfx.compositor.cast()?, win: HWND(win as _), at: (x, y), shown: RefCell::new(vec![]) })
    }
    /// These windows are behind ours, the first one in front. What they show is always up to date by itself.
    pub fn show(&self, list: &[Pane]) -> Result<()> {
        let mut shown = self.shown.borrow_mut();
        if shown.iter().map(|l| &l.pane).eq(list) {
            return Ok(());
        }
        let was: Vec<isize> = shown.iter().map(|l| l.id).collect();
        let mut old = std::mem::take(&mut *shown);
        for p in list {
            // One that has only moved is moved.
            let same = |l: &Live| l.pane.0 == p.0 && (l.pane.1 .2, l.pane.1 .3) == (p.1 .2, p.1 .3);
            match old.iter().position(same) {
                Some(i) => {
                    let mut l = old.remove(i);
                    if l.pane != *p {
                        l.pane = *p;
                        self.place(&l)?;
                    }
                    shown.push(l);
                }
                // A window may be gone by now.
                None => shown.extend(self.live(*p)),
            }
        }
        if !shown.iter().map(|l| l.id).eq(was) {
            let kids = self.page.Children()?;
            kids.RemoveAll()?;
            for l in shown.iter() {
                kids.InsertAtBottom(&l.visual)?;
            }
        }
        Ok(())
    }
    fn place(&self, l: &Live) -> Result<()> {
        let (x, y, ..) = l.pane.1;
        l.visual.SetOffset(Vector3 { X: (x - self.at.0) as f32, Y: (y - self.at.1) as f32, Z: 0.0 })
    }
    fn live(&self, pane: Pane) -> Option<Live> {
        let (src, (_, _, w, h)) = pane;
        let (v, id) = live(self.win, HWND(src as _), (w, h), &self.device)?;
        let visual: Visual = v.cast().ok()?;
        let l = Live { pane, id, visual };
        l.visual.SetSize(Vector2 { X: w as f32, Y: h as f32 }).ok()?;
        self.place(&l).ok()?;
        Some(l)
    }
}
