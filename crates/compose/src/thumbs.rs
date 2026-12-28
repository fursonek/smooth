//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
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
    /// Whether the last list filled its places (cover) or fitted inside them.
    cover: bool,
}

struct Pic {
    source: isize,
    /// The place it was given, the part of it that it fills, and the source's size.
    at: Rect,
    fills: Rect,
    src: (f32, f32),
    /// Top-left of the visible source inside the full window rect.
    origin: (f32, f32),
    k: f32,
    /// Source pixels shown in the card and where that crop starts.
    view: (f32, f32),
    crop: (f32, f32),
    cover: bool,
    radius: f32,
    id: isize,
    /// Only with rounded corners: outer clipped visual, inner scaled picture, clip.
    page: Option<(IDCompositionVisual2, IDCompositionVisual2, IDCompositionRectangleClip)>,
}

/// The visible part of a window inside its full `GetWindowRect`, in source
/// coordinates. Windows reserves invisible resize borders, especially around
/// maximized windows; the shared thumbnail visual is positioned against the
/// full window rect while `DwmQueryThumbnailSourceSize` reports only the
/// visible part.
fn visible_inside(win: RECT, ext: RECT) -> Option<RECT> {
    let (ww, wh) = (win.right - win.left, win.bottom - win.top);
    if ww <= 0 || wh <= 0 {
        return None;
    }
    // Extended frame bounds must lie inside the window rect. A minimized or
    // never-shown window can report them in different coordinates; falling
    // back to the whole source is better than sampling a wild rectangle.
    if ext.left < win.left - 2 || ext.top < win.top - 2 || ext.right > win.right + 2 || ext.bottom > win.bottom + 2 {
        return None;
    }
    let r = RECT { left: (ext.left - win.left).max(0), top: (ext.top - win.top).max(0), right: (ext.right - win.left).min(ww), bottom: (ext.bottom - win.top).min(wh) };
    (r.right > r.left && r.bottom > r.top).then_some(r)
}

fn visible_source(h: HWND) -> Option<RECT> {
    unsafe {
        let mut win = RECT::default();
        let mut ext = RECT::default();
        GetWindowRect(h, &mut win).ok()?;
        DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, &mut ext as *mut _ as _, size_of::<RECT>() as u32).ok()?;
        visible_inside(win, ext)
    }
}

/// Fit `src` into `at`. Cover fills the whole slot and crops the excess;
/// contain keeps the whole source inside the slot.
fn fit(src: (f32, f32), at: Rect, cover: bool) -> (f32, Rect, (f32, f32), (f32, f32)) {
    if cover {
        let k = (at.w / src.0).max(at.h / src.1);
        let view = (at.w / k, at.h / k);
        let crop = ((src.0 - view.0) / 2.0, (src.1 - view.1) / 2.0);
        (k, at, view, crop)
    } else {
        let k = (at.w / src.0).min(at.h / src.1).min(1.0);
        let q = at.center((src.0 * k).round(), (src.1 * k).round());
        (k, rect(q.x.round(), q.y.round(), q.w, q.h), src, (0.0, 0.0))
    }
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
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![], cover: false }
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
        self.clear();
        self.tree = None;
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        self.show_with(list, radius, false);
    }
    /// Like `show`, but each picture fills its whole place, cropping what does not fit.
    pub fn show_cover(&mut self, list: &[(isize, Rect)], radius: f32) {
        self.show_with(list, radius, true);
    }
    fn show_with(&mut self, list: &[(isize, Rect)], radius: f32, cover: bool) {
        if !self.healthy() {
            self.recover();
        }
        if self.wanted == list && self.cover == cover {
            return;
        }
        self.apply(list, radius, true, cover);
        let mut rebuilt = false;
        loop {
            let ok = self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok());
            match after_commit(ok, rebuilt) {
                Recovery::Done => break,
                Recovery::Rebuild => {
                    rebuilt = true;
                    self.recover();
                    self.apply(list, radius, true, cover);
                }
                Recovery::Plain => {
                    self.recover();
                    self.apply(list, radius, false, cover);
                    break;
                }
            }
        }
        self.wanted.clear();
        self.wanted.extend_from_slice(list);
        self.cover = cover;
    }
    fn apply(&mut self, list: &[(isize, Rect)], radius: f32, rounded: bool, cover: bool) {
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that is only moved or resized follows its
            // new place; only a window that left the list is dropped.
            let same = |p: &Pic| p.source == *source && p.cover == cover;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => self.add(*source, *at, radius, rounded, cover),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
        // Keep the DirectComposition order in step with the list: the last item
        // (the selected window) must be drawn above the ones behind it.
        if let Some(t) = &self.tree {
            unsafe {
                for p in &self.shown {
                    if let Some((outer, _, _)) = &p.page {
                        let _ = t.host.RemoveVisual(outer);
                        let _ = t.host.AddVisual(outer, false, None);
                    }
                }
            }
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
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some((outer, _, _)), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&outer);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, rounded: bool, cover: bool) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            // The full window rect includes invisible resize borders; aim the thumbnail
            // at the visible frame so no transparent strip shows around the picture.
            let seen = visible_source(source).unwrap_or(whole);
            let (sw, sh) = ((seen.right - seen.left) as f32, (seen.bottom - seen.top) as f32);
            let (k, q, view, crop) = fit((sw, sh), at, cover);
            let origin = (seen.left as f32, seen.top as f32);
            let dest = RECT { left: 0, top: 0, right: seen.right - seen.left, bottom: seen.bottom - seen.top };
            if rounded {
                if let (Some(f), Some(t)) = (shared(), self.tree()) {
                    const ENABLE_3D: u32 = 0x400_0000;
                    let p = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                        rcDestination: dest,
                        rcSource: seen,
                        opacity: 255,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                    if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                        let v = IUnknown::from_raw(v);
                        if let Ok((outer, inner, clip)) = place(t, &v, q, k, crop, radius) {
                            let _ = DwmUnregisterThumbnail(plain);
                            return Some(Pic { source: src, at, fills: q, src: (sw, sh), origin, k, view, crop, cover, radius, id, page: Some((outer, inner, clip)) });
                        }
                        let _ = DwmUnregisterThumbnail(id);
                    }
                }
            }
            let p = Pic { source: src, at, fills: q, src: (sw, sh), origin, k, view, crop, cover, radius, id: plain, page: None };
            p.put();
            Some(p)
        }
    }
}

impl Pic {
    fn moved(mut self, at: Rect) -> Pic {
        let (k, q, view, crop) = fit(self.src, at, self.cover);
        self.at = at;
        self.fills = q;
        self.k = k;
        self.view = view;
        self.crop = crop;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some((_, inner, clip)) => {
                    let _ = clip.SetLeft2(q.x);
                    let _ = clip.SetTop2(q.y);
                    let _ = clip.SetRight2(q.right());
                    let _ = clip.SetBottom2(q.bottom());
                    let r = self.radius;
                    let _ = clip.SetTopLeftRadiusX2(r);
                    let _ = clip.SetTopLeftRadiusY2(r);
                    let _ = clip.SetTopRightRadiusX2(r);
                    let _ = clip.SetTopRightRadiusY2(r);
                    let _ = clip.SetBottomLeftRadiusX2(r);
                    let _ = clip.SetBottomLeftRadiusY2(r);
                    let _ = clip.SetBottomRightRadiusX2(r);
                    let _ = clip.SetBottomRightRadiusY2(r);
                    inner.SetTransform2(&Matrix3x2 { M11: self.k, M12: 0.0, M21: 0.0, M22: self.k, M31: q.x - self.crop.0 * self.k, M32: q.y - self.crop.1 * self.k })
                }
                None => {
                    let from = RECT {
                        left: (self.origin.0 + self.crop.0).round() as i32,
                        top: (self.origin.1 + self.crop.1).round() as i32,
                        right: (self.origin.0 + self.crop.0 + self.view.0).round() as i32,
                        bottom: (self.origin.1 + self.crop.1 + self.view.1).round() as i32,
                    };
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE,
                        rcSource: from,
                        rcDestination: to,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
}

fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, crop: (f32, f32), radius: f32) -> Result<(IDCompositionVisual2, IDCompositionVisual2, IDCompositionRectangleClip)> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        // The outer visual owns the device-pixel clip, so rounded corners are
        // rasterised at their real size instead of being scaled down from the
        // source window's coordinates.
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(at.x)?;
        clip.SetTop2(at.y)?;
        clip.SetRight2(at.right())?;
        clip.SetBottom2(at.bottom())?;
        clip.SetTopLeftRadiusX2(radius)?;
        clip.SetTopLeftRadiusY2(radius)?;
        clip.SetTopRightRadiusX2(radius)?;
        clip.SetTopRightRadiusY2(radius)?;
        clip.SetBottomLeftRadiusX2(radius)?;
        clip.SetBottomLeftRadiusY2(radius)?;
        clip.SetBottomRightRadiusX2(radius)?;
        clip.SetBottomRightRadiusY2(radius)?;
        let outer = t.dev.CreateVisual()?;
        outer.SetClip(&clip)?;
        let inner = t.dev.CreateVisual()?;
        inner.SetTransform2(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.x - crop.0 * k, M32: at.y - crop.1 * k })?;
        inner.AddVisual(&v, false, None)?;
        outer.AddVisual(&inner, false, None)?;
        t.host.AddVisual(&outer, false, None)?;
        Ok((outer, inner, clip))
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visible_source_is_relative_to_the_full_window_rect() {
        let win = RECT { left: -8, top: -8, right: 1928, bottom: 1030 };
        let ext = RECT { left: 0, top: 0, right: 1920, bottom: 1022 };
        let seen = visible_inside(win, ext).unwrap();
        assert_eq!((seen.left, seen.top, seen.right, seen.bottom), (8, 8, 1928, 1030));
        // Mismatched coordinate spaces are rejected instead of producing a magnified crop.
        let elsewhere = RECT { left: -32000, top: -32000, right: -30080, bottom: -30978 };
        assert!(visible_inside(win, elsewhere).is_none());
    }

    #[test]
    fn cover_fills_the_card_and_crops_the_excess() {
        let (k, fill, view, crop) = fit((1920.0, 1080.0), rect(0.0, 0.0, 384.0, 240.0), true);
        assert_eq!(fill, rect(0.0, 0.0, 384.0, 240.0));
        assert!((k - 240.0 / 1080.0).abs() < 1e-5);
        assert!((view.0 - 1728.0).abs() < 1e-3 && (view.1 - 1080.0).abs() < 1e-3);
        assert!((crop.0 - 96.0).abs() < 1e-3 && crop.1.abs() < 1e-3);
        let (k, fill, view, crop) = fit((1920.0, 1080.0), rect(0.0, 0.0, 384.0, 240.0), false);
        assert!((k - 0.2).abs() < 1e-5);
        assert_eq!(fill, rect(0.0, 12.0, 384.0, 216.0));
        assert_eq!((view, crop), ((1920.0, 1080.0), (0.0, 0.0)));
    }

    #[test]
    fn commit_failure_rebuilds_once_then_falls_back_to_plain() {
        assert_eq!(after_commit(true, false), Recovery::Done);
        assert_eq!(after_commit(true, true), Recovery::Done);
        assert_eq!(after_commit(false, false), Recovery::Rebuild);
        assert_eq!(after_commit(false, true), Recovery::Plain);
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
