//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_motion::{Animated, Spring};
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

impl Tree {
    fn new(win: HWND) -> Option<Tree> {
        unsafe {
            (|| -> Result<Tree> {
                let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                let _target = dev.CreateTargetForHwnd(win, true)?;
                let host = dev.CreateVisual()?;
                _target.SetRoot(&host)?;
                Ok(Tree { dev, host, _target })
            })()
            .ok()
        }
    }
    fn valid(&self) -> bool {
        unsafe {
            match self.dev.cast::<IDCompositionDevice>() {
                Ok(d) => d.CheckDeviceState().is_ok_and(|ok| ok.as_bool()),
                Err(_) => true,
            }
        }
    }
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The last list applied on the current tree, including windows DWM refused to register.
    wanted: Vec<(isize, Rect)>,
    /// A window on its way out of its icon.
    flying: Option<(isize, IDCompositionVisual2)>,
}

struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    k: f32,
    id: isize,
    /// Only with rounded corners.
    page: Option<IDCompositionVisual2>,
}

#[derive(Debug, PartialEq)]
enum Recovery {
    /// Committed cleanly, or nothing needed DirectComposition.
    Done,
    /// Device failed on first try: drop it, build a fresh one, and try rounded thumbnails again.
    Rebuild,
    /// Still failing after a rebuild: drop it and fall back to plain DWM thumbnails.
    Plain,
}

fn after_commit(ok: bool, rebuilt: bool) -> Recovery {
    if ok {
        Recovery::Done
    } else if !rebuilt {
        Recovery::Rebuild
    } else {
        Recovery::Plain
    }
}

fn settled(tree_valid: bool, wanted: &[(isize, Rect)], list: &[(isize, Rect)]) -> bool {
    tree_valid && wanted == list
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![], flying: None }
    }
    /// Whether the composition device, if created, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    fn tree(&mut self) -> Option<&Tree> {
        if !self.healthy() {
            self.tree = None;
        }
        if self.tree.is_none() {
            self.tree = Tree::new(self.win);
        }
        self.tree.as_ref()
    }
    /// Whether this exact list has already been applied on a healthy device.
    pub fn shows(&self, list: &[(isize, Rect)]) -> bool {
        settled(self.healthy(), &self.wanted, list)
    }
    /// Drop the composition device so the next preview builds a fresh one after a display or DWM reset.
    pub fn recover(&mut self) {
        self.land();
        self.clear();
        self.tree = None;
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        if !self.healthy() {
            self.recover();
        }
        if self.wanted == list {
            return;
        }
        self.apply(list, radius, true);
        let mut rebuilt = false;
        loop {
            let ok = self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok());
            match after_commit(ok, rebuilt) {
                Recovery::Done => break,
                Recovery::Rebuild => {
                    rebuilt = true;
                    self.recover();
                    self.apply(list, radius, true);
                }
                Recovery::Plain => {
                    self.recover();
                    self.apply(list, radius, false);
                    break;
                }
            }
        }
        self.wanted.clear();
        self.wanted.extend_from_slice(list);
    }
    fn apply(&mut self, list: &[(isize, Rect)], radius: f32, rounded: bool) {
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => self.add(*source, *at, radius, rounded),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
    }
    /// Whether any of these windows is on show.
    pub fn any(&self, list: &[(isize, Rect)]) -> bool {
        self.shown.iter().any(|p| list.iter().any(|l| l.0 == p.source))
    }
    pub fn clear(&mut self) {
        self.wanted.clear();
        if self.shown.is_empty() {
            if !self.healthy() {
                self.tree = None;
            }
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            if !t.valid() || unsafe { t.dev.Commit() }.is_err() {
                self.tree = None;
            }
        }
    }
    /// Let the picture of a window grow from `icon` to its place, `whole`, of which only `seen` is
    /// visible. Stays there until `land`. How long until it is there.
    pub fn fly(&mut self, source: isize, icon: Rect, whole: Rect, seen: Rect, radius: f32, on: Spring) -> Option<Duration> {
        self.land();
        let (win, source) = (self.win, HWND(source as _));
        let t = self.tree()?;
        let size = unsafe {
            let id = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(id);
            let _ = DwmUnregisterThumbnail(id);
            size.ok().filter(|s| s.cx > 0 && s.cy > 0)?
        };
        // The size may be with the invisible edges or without them. A program that does not know about
        // the scale of the screen has a smaller picture.
        let near = |w: f32| (w - size.cx as f32).abs() < 32.0;
        let k = if near(seen.w) || near(whole.w) { 1.0 } else { seen.w / size.cx as f32 };
        let part = seen.offset(-whole.x, -whole.y).scale(1.0 / k);
        let (v, id) = live(t, win, source, part)?;
        let small = k * (icon.w / seen.w.max(1.0)).min(icon.h / seen.h.max(1.0));
        let start = (icon.cx() - part.w / 2.0 * small, icon.cy() - part.h / 2.0 * small);
        let run = || unsafe {
            let page = place(t, &v, seen, k, (part.w, part.h), radius)?;
            let m = t.dev.CreateMatrixTransform()?;
            for (row, col, a, b) in [(0, 0, small, k), (1, 1, small, k), (2, 0, start.0, seen.x), (2, 1, start.1, seen.y)] {
                m.SetMatrixElement(row, col, &along(&t.dev, on, a, b)?)?;
            }
            page.SetTransform(&m)?;
            t.dev.Commit()?;
            Ok::<_, Error>(page)
        };
        match run() {
            Ok(page) => self.flying = Some((id, page)),
            Err(_) => {
                unsafe {
                    let _ = DwmUnregisterThumbnail(id);
                }
                self.recover();
                return None;
            }
        }
        let (now, mut way) = (Instant::now(), Animated::new(0.0));
        way.go(now, 1.0, Some(on));
        Some(way.left(now, 0.0012))
    }
    pub fn land(&mut self) {
        let Some((id, page)) = self.flying.take() else { return };
        unsafe {
            let _ = DwmUnregisterThumbnail(id);
            if let Some(t) = &self.tree {
                let _ = t.host.RemoveVisual(&page);
                let _ = t.dev.Commit();
            }
        }
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(v), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&v);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, rounded: bool) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let (w, h) = (size.cx as f32, size.cy as f32);
            let k = (at.w / w).min(at.h / h).min(1.0);
            let q = at.center((w * k).round(), (h * k).round());
            let q = rect(q.x.round(), q.y.round(), q.w, q.h);
            if rounded {
                if let Some(t) = self.tree() {
                    if let Some((v, id)) = live(t, win, source, rect(0.0, 0.0, w, h)) {
                        if let Ok(page) = place(t, &v, q, k, (w, h), radius) {
                            let _ = DwmUnregisterThumbnail(plain);
                            return Some(Pic { source: src, at, fills: q, k, id, page: Some(page) });
                        }
                        let _ = DwmUnregisterThumbnail(id);
                    }
                }
            }
            let p = Pic { source: src, at, fills: q, k, id: plain, page: None };
            p.put();
            Some(p)
        }
    }
}

/// The picture of a part of a window as something that can be moved, and what to give back when it is done.
fn live(t: &Tree, win: HWND, source: HWND, part: Rect) -> Option<(IUnknown, isize)> {
    const ENABLE_3D: u32 = 0x400_0000;
    let (w, h) = (part.w as i32, part.h as i32);
    let p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
        rcDestination: RECT { left: 0, top: 0, right: w, bottom: h },
        rcSource: RECT { left: part.x as i32, top: part.y as i32, right: part.x as i32 + w, bottom: part.y as i32 + h },
        opacity: 255,
        fVisible: true.into(),
        ..Default::default()
    };
    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
    unsafe { (shared()?(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null()).then(|| (IUnknown::from_raw(v), id)) }
}

const STEP: f32 = 1.0 / 60.0;
/// The curve that has the place and the speed of a spring at `t` and one step later, as its four factors.
fn bend(on: Spring, a: f32, b: f32, t: f32) -> [f32; 4] {
    let ((x, v), (y, u)) = (on.sample(a, 0.0, b, t), on.sample(a, 0.0, b, t + STEP));
    let d = (y - x) / STEP;
    [x, v, (3.0 * d - 2.0 * v - u) / STEP, (v + u - 2.0 * d) / (STEP * STEP)]
}
/// The way of a spring from `a` to `b`, for the compositor to run on its own.
fn along(dev: &IDCompositionDesktopDevice, on: Spring, a: f32, b: f32) -> Result<IDCompositionAnimation> {
    let way = unsafe { dev.CreateAnimation()? };
    let steps = (on.settle(0.0005) / STEP).ceil() as u32;
    for i in 0..steps {
        let t = i as f32 * STEP;
        let [x, v, p, q] = bend(on, a, b, t);
        unsafe { way.AddCubic(t as f64, x, v, p, q)? };
    }
    unsafe { way.End((steps as f32 * STEP) as f64, b)? };
    Ok(way)
}

impl Pic {
    fn moved(mut self, at: Rect) -> Pic {
        self.fills = self.fills.offset(at.x - self.at.x, at.y - self.at.y);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some(v) => v.SetTransform2(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: q.x, M32: q.y }),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, size: (f32, f32), radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(size.0)?;
        clip.SetBottom2(size.1)?;
        let q = radius / k;
        clip.SetTopLeftRadiusX2(q)?;
        clip.SetTopLeftRadiusY2(q)?;
        clip.SetTopRightRadiusX2(q)?;
        clip.SetTopRightRadiusY2(q)?;
        clip.SetBottomLeftRadiusX2(q)?;
        clip.SetBottomLeftRadiusY2(q)?;
        clip.SetBottomRightRadiusX2(q)?;
        clip.SetBottomRightRadiusY2(q)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x, M32: at.y })?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok(page)
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.land();
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commit_failure_rebuilds_once_then_falls_back_to_plain() {
        assert_eq!(after_commit(true, false), Recovery::Done);
        assert_eq!(after_commit(true, true), Recovery::Done);
        assert_eq!(after_commit(false, false), Recovery::Rebuild);
        assert_eq!(after_commit(false, true), Recovery::Plain);
    }

    #[test]
    fn a_window_flies_the_way_of_the_spring() {
        for zeta in [0.6, 0.86, 1.0] {
            let on = Spring::new(26.0, zeta);
            for i in 0..40 {
                let [x, v, p, q] = bend(on, 1800.0, 700.0, i as f32 * STEP);
                for part in [0.0, 0.3, 0.7, 1.0] {
                    let s = part * STEP;
                    let there = on.sample(1800.0, 0.0, 700.0, i as f32 * STEP + s).0;
                    assert!((x + s * (v + s * (p + s * q)) - there).abs() < 0.5, "zeta {zeta}, step {i}, {part}");
                }
            }
        }
    }

    #[test]
    fn settled_list_requires_a_healthy_device_and_matching_targets() {
        let a = [(1, rect(0.0, 0.0, 100.0, 60.0))];
        let b = [(2, rect(0.0, 0.0, 100.0, 60.0))];
        assert!(settled(true, &a, &a));
        assert!(!settled(false, &a, &a), "a lost device must rebuild even for the same list");
        assert!(!settled(true, &a, &b));
        assert!(!settled(true, &[], &a));
    }
}
