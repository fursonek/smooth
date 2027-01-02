//! Compact click-through windows isolating individual live-glass surfaces on Windows 10 (2004+).
use crate::state::What;
use crate::surface::{px, Cx, Surface};
use crate::views;
use crate::win;
use smooth_compose::{Gfx, GlassStyle};
use smooth_core::config::Edge;
use smooth_core::layout::{host_bounds, host_extra, HostMove};
use smooth_core::Rect;
use smooth_platform::util::Monitor;
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// Room around the bar for its shadow, for magnified apps and for the light where the pointer calls it.
pub const REACH: f32 = 40.0;

pub fn host_margin(scale: f32) -> i32 {
    ((REACH + 6.0) * scale).ceil() as i32
}

pub fn rect_to_bounds(r: Rect, screen: (i32, i32)) -> (i32, i32, i32, i32) {
    host_bounds((0, 0, 0, 0), r, r, 0, 0, 0, true, screen)
}

/// One compact click-through live-backdrop HWND holding a single `Glass` surface in monitor coords.
pub struct VisualHost {
    pub hwnd: isize,
    target: Option<DesktopWindowTarget>,
    pub desk: ContainerVisual,
    /// Monitor-relative physical pixels: `(x, y, w, h)`.
    pub bounds: (i32, i32, i32, i32),
    pub visible: bool,
    pub travel_until: Option<Instant>,
}

impl VisualHost {
    pub fn new(gfx: &Rc<Gfx>, m: &Monitor, bounds: (i32, i32, i32, i32), visible: bool) -> Result<VisualHost> {
        let (x, y, w, h) = (bounds.0, bounds.1, bounds.2.max(1), bounds.3.max(1));
        let hw = win::visual(m.x + x, m.y + y, w, h, true)?;
        let init = || -> Result<(DesktopWindowTarget, ContainerVisual)> {
            let c = &gfx.compositor;
            let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(smooth_platform::util::hwnd(hw), false)? };
            let root = c.CreateContainerVisual()?;
            root.SetRelativeSizeAdjustment(Vector2 { X: 1.0, Y: 1.0 })?;
            target.SetRoot(&root)?;
            let desk = c.CreateContainerVisual()?;
            desk.SetOffset(Vector3 { X: -x as f32, Y: -y as f32, Z: 0.0 })?;
            root.Children()?.InsertAtTop(&desk)?;
            Ok((target, desk))
        };
        let (target, desk) = init().inspect_err(|_| win::destroy(hw))?;
        if visible {
            win::visible(hw, true);
        }
        Ok(VisualHost { hwnd: hw, target: Some(target), desk, bounds: (x, y, w, h), visible, travel_until: None })
    }
    pub fn place(&mut self, m: &Monitor, bounds: (i32, i32, i32, i32)) {
        let bounds = (bounds.0, bounds.1, bounds.2.max(1), bounds.3.max(1));
        if bounds != self.bounds {
            let _ = self.desk.SetOffset(Vector3 { X: -bounds.0 as f32, Y: -bounds.1 as f32, Z: 0.0 });
            win::place(self.hwnd, m.x + bounds.0, m.y + bounds.1, bounds.2, bounds.3);
            self.bounds = bounds;
        }
    }
    pub fn put_back(&self, m: &Monitor) {
        let (x, y, w, h) = (m.x + self.bounds.0, m.y + self.bounds.1, self.bounds.2, self.bounds.3);
        if win::bounds(self.hwnd).is_some_and(|now| now != (x, y, w, h)) {
            win::place(self.hwnd, x, y, w, h);
        }
    }
    pub fn set_visible(&mut self, on: bool) {
        if self.visible != on {
            win::visible(self.hwnd, on);
            self.visible = on;
        }
    }
    pub fn remove(&self, v: &ContainerVisual) {
        let _ = self.desk.Children().and_then(|c| c.Remove(v));
    }
    /// Expand immediately to cover `s` and its movement envelope; shrink only once settled.
    pub fn sync(&mut self, m: &Monitor, edge: Edge, scale: f32, s: &Surface, now: Instant, motion: HostMove) -> Option<Instant> {
        let current = s.glass.shape(now).rect;
        let target = s.glass.target().rect;
        let travelling = self.travel_until.is_some_and(|t| now < t);
        let motion = match motion {
            HostMove::Rest if travelling => HostMove::Travel,
            other => other,
        };
        let settled = s.glass.settled(now) && motion == HostMove::Rest;
        let screen = (m.w, m.h);
        let margin = host_margin(scale);
        let (extra_x, extra_y) = host_extra(edge, scale, screen, current, target, views::bar::PILL_H, motion);
        let next = host_bounds(self.bounds, current, target, margin, extra_x, extra_y, settled, screen);
        self.place(m, next);
        if settled {
            self.travel_until = None;
            return None;
        }
        if matches!(motion, HostMove::AlongBar | HostMove::Free) {
            return None;
        }
        let tight = host_bounds(self.bounds, current, target, margin, 0, 0, true, screen);
        if tight == self.bounds {
            return None;
        }
        let mut wake: Option<Instant> = self.travel_until.filter(|&t| now < t);
        if !s.glass.settled(now) {
            let left = now + s.glass.left(now).max(Duration::from_millis(32));
            wake = Some(wake.map_or(left, |w| w.max(left)));
        }
        wake
    }
}

impl Drop for VisualHost {
    fn drop(&mut self) {
        // Release the composition target before destroying its HWND.
        self.target = None;
        win::destroy(self.hwnd);
    }
}

/// Ownership of a fading surface's window host while it lives in `Overlay::leaving`.
pub enum LeavingHost {
    None,
    Owned(VisualHost),
    /// Fading inside the overlay's reusable tooltip window.
    SharedTip,
}

impl LeavingHost {
    pub fn is_owned(&self) -> bool {
        matches!(self, LeavingHost::Owned(_))
    }
    pub fn is_shared_tip(&self) -> bool {
        matches!(self, LeavingHost::SharedTip)
    }
    pub fn hwnd(&self) -> Option<isize> {
        match self {
            LeavingHost::Owned(h) if h.visible => Some(h.hwnd),
            _ => None,
        }
    }
    pub fn put_back(&self, m: &Monitor) {
        if let LeavingHost::Owned(h) = self {
            h.put_back(m);
        }
    }
    pub fn set_visible(&mut self, on: bool) {
        if let LeavingHost::Owned(h) = self {
            h.set_visible(on);
        }
    }
}

/// One floating panel slot, optionally backed by its own compact Windows 10 host window.
#[derive(Default)]
pub struct Hosted {
    pub surface: Option<Surface>,
    pub host: Option<VisualHost>,
}

impl Hosted {
    pub fn is_some(&self) -> bool {
        self.surface.is_some()
    }
    pub fn is_none(&self) -> bool {
        self.surface.is_none()
    }
    pub fn as_ref(&self) -> Option<&Surface> {
        self.surface.as_ref()
    }
    pub fn as_mut(&mut self) -> Option<&mut Surface> {
        self.surface.as_mut()
    }
    pub fn hwnd(&self) -> Option<isize> {
        self.host.as_ref().filter(|h| h.visible).map(|h| h.hwnd)
    }
    pub fn put_back(&self, m: &Monitor) {
        if let Some(h) = self.host.as_ref() {
            h.put_back(m);
        }
    }
    pub fn set_visible(&mut self, on: bool) {
        if let Some(h) = self.host.as_mut() {
            h.set_visible(on);
        }
    }
    pub fn sync(&mut self, m: &Monitor, edge: Edge, scale: f32, now: Instant, motion: HostMove) -> Option<Instant> {
        let (s, h) = (self.surface.as_ref()?, self.host.as_mut()?);
        h.sync(m, edge, scale, s, now, motion)
    }
    /// Attach a brand-new surface to this slot, reusing `self.host` when present (for tooltips).
    #[allow(clippy::too_many_arguments)]
    pub fn spawn(
        &mut self,
        gfx: &Rc<Gfx>,
        m: &Monitor,
        panels: &ContainerVisual,
        cx: &Cx,
        style: &GlassStyle,
        what: &What,
        r: Rect,
        anchor: (f32, f32),
        isolated: bool,
        out: bool,
        bottom: bool,
        motion: HostMove,
    ) -> Result<bool> {
        let size = (m.w as f32, m.h as f32);
        if isolated {
            let mut restack = false;
            let s = Surface::new(cx, style, size, what, r, anchor, true)?;
            if self.host.is_none() {
                let rp = px(r, cx.scale);
                let (ex, ey) = host_extra(cx.st.cfg.bar.edge, cx.scale, (m.w, m.h), rp, rp, views::bar::PILL_H, motion);
                let bounds = host_bounds((0, 0, 0, 0), rp, rp, host_margin(cx.scale), ex, ey, false, (m.w, m.h));
                self.host = Some(VisualHost::new(gfx, m, bounds, !out)?);
                restack = true;
            }
            let h = self.host.as_mut().unwrap();
            h.desk.Children()?.InsertAtTop(&s.glass.root)?;
            if motion != HostMove::Rest {
                h.sync(m, cx.st.cfg.bar.edge, cx.scale, &s, Instant::now(), motion);
            }
            let was = h.visible;
            h.set_visible(!out);
            restack |= !was && h.visible;
            self.surface = Some(s);
            Ok(restack)
        } else {
            let s = Surface::new(cx, style, size, what, r, anchor, false)?;
            let all = panels.Children()?;
            if bottom {
                all.InsertAtBottom(&s.glass.root)?;
            } else {
                all.InsertAtTop(&s.glass.root)?;
            }
            self.surface = Some(s);
            Ok(false)
        }
    }
    /// Take the active surface for exit animation. `reuse_host` keeps `self.host` alive for tooltips.
    pub fn take_leaving(&mut self, reuse_host: bool) -> (Surface, LeavingHost) {
        let s = self.surface.take().unwrap();
        let host = if reuse_host && self.host.is_some() { LeavingHost::SharedTip } else { self.host.take().map_or(LeavingHost::None, LeavingHost::Owned) };
        (s, host)
    }
}
