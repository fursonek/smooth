//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
mod rim;
mod zoom;
use crate::Gfx;
use rim::Rim;
use smooth_shapes::{geom::Projection, rect, Rect};
use std::ffi::c_void;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::Matrix3x2;
pub use zoom::ZoomScene;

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
    moving: Option<Moving>,
    desktop: Option<(zoom::Registration, zoom::Registration)>,
}

#[derive(Clone, Copy)]
pub struct DockPicture {
    pub source: isize,
    pub crop: Rect,
    pub radius: f32,
    pub bands: i32,
    pub scale: f32,
}

struct Moving {
    rim: Option<Rim>,
    page: IDCompositionVisual2,
    source: isize,
    bands: Vec<Band>,
    attached: bool,
}

struct Band {
    id: isize,
    page: IDCompositionVisual2,
    size: (f32, f32),
    range: (f32, f32),
}

impl Drop for Band {
    fn drop(&mut self) {
        unsafe {
            let _ = DwmUnregisterThumbnail(self.id);
        }
    }
}

impl Moving {
    fn new(t: &Tree, win: HWND, gfx: &Gfx, picture: DockPicture, count: i32) -> Result<Self> {
        let DockPicture { source, crop, radius, scale, .. } = picture;
        unsafe {
            let page = t.dev.CreateVisual()?;
            page.SetOpacityMode(DCOMPOSITION_OPACITY_MODE_LAYER)?;
            let mut bands = Vec::with_capacity(count as usize);
            let height = crop.h as i32;
            // A device without D2D surface support can still project the window.
            let rim = Rim::new(t, gfx, crop, radius.min((height / count) as f32 * 0.5), scale).ok();
            for i in 0..count {
                // Share one source row across joins to cover sub-pixel rounding.
                let start = i * height / count;
                let end = ((i + 1) * height / count + 1).min(height);
                let source_rect = RECT { left: crop.x as i32, top: crop.y as i32 + start, right: crop.right() as i32, bottom: crop.y as i32 + end };
                let size = (crop.w, (end - start) as f32);
                let child = t.dev.CreateVisual()?;
                child.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                child.SetBorderMode(DCOMPOSITION_BORDER_MODE_HARD)?;
                let r = radius.min(size.1 * 0.5);
                child.SetClip(&rounded_edges(t, size, if i == 0 { r } else { 0.0 }, if i + 1 == count { r } else { 0.0 })?)?;
                let (content, id) = shared_picture(t, win, HWND(source as _), source_rect, true).ok_or_else(|| Error::from(E_FAIL))?;
                let band = Band { id, page: child, size, range: (start as f32 / crop.h, end as f32 / crop.h) };
                let content = content.cast::<IDCompositionVisual2>()?;
                band.page.AddVisual(&content, false, None)?;
                if let Some(ref rim) = rim {
                    let _ = rim.attach(t, &band.page, &content, start as f32);
                }
                page.AddVisual(&band.page, true, None)?;
                bands.push(band);
            }
            Ok(Self { rim, page, source, bands, attached: false })
        }
    }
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
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![], moving: None, desktop: None }
    }
    /// Whether the composition device, if created, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    // Detached pictures and in-flight strips belong to this device too.
    fn discard_tree(&mut self) {
        self.moving = None;
        self.desktop = None;
        self.tree = None;
    }
    fn tree(&mut self) -> Option<&Tree> {
        if !self.healthy() {
            self.discard_tree();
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
        self.discard_tree();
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
                self.discard_tree();
            }
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            if !t.valid() || unsafe { t.dev.Commit() }.is_err() {
                self.discard_tree();
            }
        }
    }
    fn prepare(&mut self, gfx: &Gfx, picture: DockPicture) -> bool {
        let DockPicture { crop, bands, .. } = picture;
        if crop.w <= 0.0 || crop.h <= 0.0 {
            return false;
        }
        self.stop_animation();
        let win = self.win;
        let Some(t) = self.tree() else { return false };
        let count = bands.clamp(1, (crop.h as i32).clamp(1, 32));
        let create = |n| Moving::new(t, win, gfx, picture, n);
        self.moving = create(count).or_else(|err| if count > 1 { create(1) } else { Err(err) }).ok();
        self.moving.is_some()
    }

    /// Present the still frame behind the source before it can disappear.
    /// The first animation commit replaces only the transforms of these rows.
    pub fn prime(&mut self, gfx: &Gfx, picture: DockPicture, window: Rect) -> Result<()> {
        if !self.prepare(gfx, picture) {
            return Err(E_FAIL.into());
        }
        let (Some(m), Some(t)) = (&mut self.moving, &self.tree) else { return Err(E_FAIL.into()) };
        unsafe {
            for band in &m.bands {
                let (top, bottom) = band.range;
                let matrix = Matrix3x2 { M11: window.w / band.size.0, M22: (bottom - top) * window.h / band.size.1, M31: window.x, M32: window.y + top * window.h, ..Default::default() };
                band.page.SetTransform2(&matrix)?;
            }
            t.host.AddVisual(&m.page, false, None)?;
            m.attached = true;
            t.dev.Commit()
        }
    }

    /// When the source owns its native transitions, keep the desktop behind
    /// the moving picture alive, excluding just that window. Only the work
    /// area is replaced; the real taskbar and its icons stay in front.
    pub fn isolate(&mut self, source: isize, area: (i32, i32), work: Rect) -> Result<()> {
        if self.desktop.is_some() {
            return Ok(());
        }
        let win = self.win;
        let t = self.tree().ok_or_else(|| Error::from(E_FAIL))?;
        unsafe {
            let base = t.dev.CreateVisual()?;
            base.SetClip2(&windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F { left: work.x, top: work.y, right: work.right(), bottom: work.bottom() })?;
            let desktop = zoom::attach_desktop(t, &base, win, HWND(source as _), area)?;
            // TRUE with no reference inserts behind an already primed picture.
            t.host.AddVisual(&base, true, None)?;
            self.desktop = Some(desktop);
        }
        Ok(())
    }

    pub fn wait_for_frame(&self) -> Result<()> {
        let t = self.tree.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
        unsafe { t.dev.WaitForCommitCompletion() }
    }

    /// One compositor transaction moves all strips together. A reversal reuses the
    /// existing picture, with no second snapshot of a partially restored window.
    pub fn animate(&mut self, gfx: &Gfx, picture: DockPicture, time: Duration, sample: impl Fn(f32, f32, f32) -> Projection, light: impl Fn(f32) -> (f32, f32)) -> bool {
        if time.is_zero() {
            return false;
        }
        let reuse = self.moving.as_ref().is_some_and(|m| m.source == picture.source);
        if !reuse && !self.prepare(gfx, picture) {
            return false;
        }
        let play = |this: &mut Self| -> Result<()> {
            let (Some(m), Some(t)) = (&mut this.moving, &this.tree) else { return Err(E_FAIL.into()) };
            project(t, m, time, &sample)?;
            if let Some(rim) = &m.rim {
                let track = std::array::from_fn(|i| light(i as f32 / (SAMPLES - 1) as f32));
                let _ = rim.play(t, time.as_secs_f64(), track);
            }
            unsafe {
                if !m.attached {
                    t.host.AddVisual(&m.page, false, None)?;
                    m.attached = true;
                }
                t.dev.Commit()
            }
        };
        if play(self).is_ok() {
            return true;
        }
        // On constrained compositors a single perspective plane is still usable.
        if self.moving.as_ref().is_some_and(|m| m.bands.len() > 1) && self.prepare(gfx, DockPicture { bands: 1, ..picture }) && play(self).is_ok() {
            return true;
        }
        self.stop_animation();
        false
    }

    /// The real window has resumed painting underneath the last animation frame.
    /// Dissolve the whole picture as one layer so adjacent strips stay seamless.
    pub fn dissolve(&self, time: Duration) -> bool {
        let (Some(m), Some(t)) = (&self.moving, &self.tree) else { return false };
        let fade = || -> Result<()> {
            unsafe {
                let a = t.dev.CreateAnimation()?;
                let k = time.as_secs_f32().recip();
                a.AddCubic(0.0, 1.0, 0.0, -3.0 * k * k, 2.0 * k * k * k)?;
                a.End(time.as_secs_f64(), 0.0)?;
                let layer = if self.desktop.is_some() { &t.host } else { &m.page };
                layer.cast::<IDCompositionVisual3>()?.SetOpacity(&a)?;
                t.dev.Commit()
            }
        };
        !time.is_zero() && fade().is_ok()
    }

    pub fn stop_animation(&mut self) {
        if let (Some(moving), Some(t)) = (self.moving.take(), &self.tree) {
            if !moving.attached {
                return;
            }
            unsafe {
                let _ = t.host.RemoveVisual(&moving.page);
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
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if rounded {
                if let Some(t) = self.tree() {
                    if let Some((v, id)) = shared_picture(t, win, source, whole, false) {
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

unsafe fn shared_picture(t: &Tree, win: HWND, source: HWND, source_rect: RECT, freeze: bool) -> Option<(IUnknown, isize)> {
    const ENABLE_3D: u32 = 0x400_0000;
    // Keep the last composed image through a state change. The live source can
    // momentarily have no surface while an application redraws after a restore.
    const FREEZE: u32 = 0x10_0000;
    let p = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D | if freeze { FREEZE } else { 0 },
        rcDestination: RECT { left: 0, top: 0, right: source_rect.right - source_rect.left, bottom: source_rect.bottom - source_rect.top },
        rcSource: source_rect,
        opacity: 255,
        fVisible: true.into(),
        ..Default::default()
    };
    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
    let result = unsafe { shared()?(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id) };
    let visual = (!v.is_null()).then(|| unsafe { IUnknown::from_raw(v) });
    if result.is_ok() && id != 0 {
        if let Some(visual) = visual {
            return Some((visual, id));
        }
    }
    if id != 0 {
        let _ = unsafe { DwmUnregisterThumbnail(id) };
    }
    None
}

const SAMPLES: usize = 25;

fn project(t: &Tree, m: &Moving, time: Duration, sample: &impl Fn(f32, f32, f32) -> Projection) -> Result<()> {
    for band in &m.bands {
        project_band(t, band, time, |p| sample(p, band.range.0, band.range.1))?;
    }
    let opacity = std::array::from_fn(|i| sample(i as f32 / (SAMPLES - 1) as f32, 0.0, 1.0).opacity);
    unsafe { m.page.cast::<IDCompositionVisual3>()?.SetOpacity(&animation(t, time.as_secs_f64(), opacity)?) }
}

fn project_band(t: &Tree, m: &Band, time: Duration, sample: impl Fn(f32) -> Projection) -> Result<()> {
    let samples: [Projection; SAMPLES] = std::array::from_fn(|i| sample(i as f32 / (SAMPLES - 1) as f32));
    let frames = samples.map(|f| f.matrix(m.size.0, m.size.1));
    if frames.iter().flatten().any(|n| !n.is_finite()) {
        return Err(E_INVALIDARG.into());
    }
    unsafe {
        let page = m.page.cast::<IDCompositionVisual3>()?;
        let matrix = t.dev.CreateMatrixTransform3D()?;
        let values = |i: usize| frames.map(|f| f[i]);
        let seconds = time.as_secs_f64();
        for (i, (row, col)) in [(0, 0), (1, 0), (1, 1), (1, 3), (3, 0), (3, 1), (3, 3)].into_iter().enumerate() {
            let v = values(i);
            if v.iter().all(|x| *x == v[0]) {
                matrix.SetMatrixElement2(row, col, v[0])?;
            } else {
                matrix.SetMatrixElement(row, col, &animation(t, seconds, v)?)?;
            }
        }
        // Keep the geometric fold even when a device cannot shade a DWM visual.
        let light = samples.map(|f| f.light);
        if light.iter().any(|v| *v != 0.0) {
            let _ = shade(t, &page, seconds, light);
        } else {
            let _ = page.SetEffect(None);
        }
        page.SetTransform(&matrix)
    }
}

/// Mix towards white on the lip and darken the paper behind it. Multiplying
/// the highlight by source alpha leaves the transparent corners untouched.
fn shade(t: &Tree, page: &IDCompositionVisual3, seconds: f64, light: [f32; SAMPLES]) -> Result<()> {
    unsafe {
        let effect = t.dev.cast::<IDCompositionDevice3>()?.CreateColorMatrixEffect()?;
        let gain = animation(t, seconds, light.map(|v| 1.0 - v.abs()))?;
        let highlight = animation(t, seconds, light.map(|v| v.max(0.0)))?;
        for c in 0..3 {
            effect.SetMatrixElement(c, c, &gain)?;
            effect.SetMatrixElement(3, c, &highlight)?;
        }
        effect.SetMatrixElement2(3, 3, 1.0)?;
        effect.SetClampOutput(true)?;
        page.SetEffect(&effect)
    }
}

/// Shape-preserving cubic Hermite interpolation. The two pieces meeting at a knot have
/// the same velocity, and an opacity plateau cannot ring outside [0, 1].
fn tangent(values: &[f32], i: usize) -> f32 {
    if i == 0 || i + 1 == values.len() {
        return 0.0;
    }
    let (a, b) = (values[i] - values[i - 1], values[i + 1] - values[i]);
    if a * b <= 0.0 {
        0.0
    } else {
        2.0 * a * b / (a + b)
    }
}

fn animation(t: &Tree, seconds: f64, values: [f32; SAMPLES]) -> Result<IDCompositionAnimation> {
    let step = seconds / (SAMPLES - 1) as f64;
    let k = step.recip() as f32;
    unsafe {
        let animation = t.dev.CreateAnimation()?;
        for (i, pair) in values.windows(2).enumerate() {
            let delta = pair[1] - pair[0];
            let (v, w) = (tangent(&values, i), tangent(&values, i + 1));
            animation.AddCubic(i as f64 * step, pair[0], v * k, (3.0 * delta - 2.0 * v - w) * k * k, (v + w - 2.0 * delta) * k * k * k)?;
        }
        animation.End(seconds, values[SAMPLES - 1])?;
        Ok(animation)
    }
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

fn rounded_edges(t: &Tree, size: (f32, f32), top: f32, bottom: f32) -> Result<IDCompositionRectangleClip> {
    unsafe {
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(size.0)?;
        clip.SetBottom2(size.1)?;
        clip.SetTopLeftRadiusX2(top)?;
        clip.SetTopLeftRadiusY2(top)?;
        clip.SetTopRightRadiusX2(top)?;
        clip.SetTopRightRadiusY2(top)?;
        clip.SetBottomLeftRadiusX2(bottom)?;
        clip.SetBottomLeftRadiusY2(bottom)?;
        clip.SetBottomRightRadiusX2(bottom)?;
        clip.SetBottomRightRadiusY2(bottom)?;
        Ok(clip)
    }
}

fn place(t: &Tree, v: &IUnknown, at: Rect, k: f32, size: (f32, f32), radius: f32) -> Result<IDCompositionVisual2> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = rounded_edges(t, size, radius / k, radius / k)?;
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
        self.stop_animation();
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
    fn settled_list_requires_a_healthy_device_and_matching_targets() {
        let a = [(1, rect(0.0, 0.0, 100.0, 60.0))];
        let b = [(2, rect(0.0, 0.0, 100.0, 60.0))];
        assert!(settled(true, &a, &a));
        assert!(!settled(false, &a, &a), "a lost device must rebuild even for the same list");
        assert!(!settled(true, &a, &b));
        assert!(!settled(true, &[], &a));
    }
}
