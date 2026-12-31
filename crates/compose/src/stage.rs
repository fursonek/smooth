//! Pictures of windows that move: into an icon, or from one size to another. The window manager supplies the pictures, live
//! and without a copy, cut into strips; each strip has a matrix of its own, and the compositor takes them from pose to pose at the refresh rate of the
//! screen. We only say once where everything goes, and clear up afterwards.
use crate::thumbs::{shared, Shared, Tree, ENABLE_3D};
use smooth_shapes::Rect;
use std::time::Duration;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows_numerics::{Matrix3x2, Matrix4x4};

/// Where `Piece::frames` go in the matrix, for level strips and for upright ones; the last number is how solid the piece is.
const LEVEL: [(i32, i32); 7] = [(0, 0), (1, 0), (3, 0), (1, 1), (3, 1), (1, 3), (3, 3)];
const UPRIGHT: [(i32, i32); 7] = [(1, 1), (0, 1), (3, 1), (0, 0), (3, 0), (0, 3), (3, 3)];
/// Each strip reaches this many pixels under the next, or the desktop would shine through between their soft edges.
const OVERLAP: i32 = 2;

/// A strip of the picture, in its own pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    /// It stands next to the others, not below them. Then `from` and `size` count columns instead of rows.
    pub upright: bool,
    pub from: i32,
    pub size: i32,
    /// `[_11, _21, _41, _22, _42, _24, _44, opacity]` for a strip with its corner at 0, on the desktop, evenly spread over the time.
    /// For an upright one across and down have changed places.
    pub frames: Vec<[f32; 8]>,
}

/// A window that stands still behind the one that moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Still {
    pub window: isize,
    /// On the desktop.
    pub at: Rect,
    pub radius: f32,
}

/// What covers the real window while its picture has another size: all that is behind it, from the back to the front.
#[derive(Clone, Debug, Default)]
pub struct Scenery {
    pub stills: Vec<Still>,
    /// The part of the desktop it covers.
    pub area: Rect,
}

struct Act {
    window: isize,
    root: IDCompositionVisual2,
    thumbs: Vec<isize>,
}

/// A window of ours over all screens, to move pictures of others on.
pub struct Stage {
    win: HWND,
    /// Its corner, on the desktop.
    origin: (f32, f32),
    tree: Option<Tree>,
    acts: Vec<Act>,
}

impl Stage {
    pub fn new(win: isize, origin: (i32, i32)) -> Stage {
        Stage { win: HWND(win as _), origin: (origin.0 as f32, origin.1 as f32), tree: None, acts: vec![] }
    }
    pub fn empty(&self) -> bool {
        self.acts.is_empty()
    }
    /// Move the picture of a window. `cut` is told how large the picture is, in pixels. `false` when there is no picture, or no way to
    /// move one.
    pub fn play(&mut self, window: isize, radius: f32, time: Duration, behind: Option<&Scenery>, cut: impl FnOnce(i32, i32) -> Vec<Piece>) -> bool {
        if self.tree.as_ref().is_some_and(|t| !t.valid()) {
            self.clear();
            self.tree = None;
        }
        if self.tree.is_none() {
            self.tree = Tree::new(self.win);
        }
        let (Some(f), Some(t)) = (shared(), &self.tree) else { return false };
        let mut thumbs = vec![];
        let made = unsafe { Set { win: self.win, f, t }.act(window, radius, time, self.origin, behind, cut, &mut thumbs) };
        let Ok(root) = made else {
            drop_all(&thumbs);
            return false;
        };
        // One that turns around has a picture already. The two change places in one go, or it would blink.
        let old = self.acts.iter().position(|a| a.window == window).map(|i| self.acts.remove(i));
        if let Some(a) = &old {
            let _ = unsafe { t.host.RemoveVisual(&a.root) };
        }
        let ok = unsafe { t.dev.Commit() }.is_ok();
        drop_all(old.as_ref().map_or(&[], |a| &a.thumbs));
        self.acts.push(Act { window, root, thumbs });
        if !ok {
            self.clear();
            self.tree = None;
        }
        ok
    }
    /// Take the picture of a window away.
    pub fn end(&mut self, window: isize) {
        let Some(i) = self.acts.iter().position(|a| a.window == window) else { return };
        let a = self.acts.remove(i);
        if let Some(t) = &self.tree {
            unsafe {
                let _ = t.host.RemoveVisual(&a.root);
                let _ = t.dev.Commit();
            }
        }
        drop_all(&a.thumbs);
    }
    pub fn clear(&mut self) {
        while let Some(a) = self.acts.last() {
            self.end(a.window);
        }
    }
}
impl Drop for Stage {
    fn drop(&mut self) {
        self.clear();
    }
}

fn drop_all(thumbs: &[isize]) {
    for id in thumbs {
        let _ = unsafe { DwmUnregisterThumbnail(*id) };
    }
}

/// What is needed to put something on the stage.
struct Set<'a> {
    win: HWND,
    f: Shared,
    t: &'a Tree,
}
impl Set<'_> {
    #[allow(clippy::too_many_arguments)]
    unsafe fn act(
        &self,
        window: isize,
        radius: f32,
        time: Duration,
        origin: (f32, f32),
        behind: Option<&Scenery>,
        cut: impl FnOnce(i32, i32) -> Vec<Piece>,
        thumbs: &mut Vec<isize>,
    ) -> Result<IDCompositionVisual2> {
        unsafe {
            let dev = &self.t.dev;
            let (w, h) = self.size(window)?;
            let root = dev.CreateVisual()?;
            root.SetTransform2(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: -origin.0, M32: -origin.1 })?;
            if let Some(b) = behind {
                root.SetClip2(&D2D_RECT_F { left: b.area.x, top: b.area.y, right: b.area.right(), bottom: b.area.bottom() })?;
                for (n, s) in b.stills.iter().enumerate() {
                    let (w, h) = match self.size(s.window) {
                        Ok(s) => s,
                        // Without what is at the very back there are holes; one of the others is not missed.
                        Err(e) if n == 0 => return Err(e),
                        Err(_) => continue,
                    };
                    let (kx, ky) = (s.at.w / w as f32, s.at.h / h as f32);
                    let page = self.part(s.window, (w, h), (0, 0, w, h), s.radius / kx.max(0.01), thumbs)?;
                    page.SetTransform2(&Matrix3x2 { M11: kx, M12: 0.0, M21: 0.0, M22: ky, M31: s.at.x, M32: s.at.y })?;
                    on_top(&root, &page)?;
                }
            }
            for p in cut(w, h) {
                let end = (p.from + p.size + OVERLAP).min(if p.upright { w } else { h });
                let (at, places) = if p.upright { ((p.from, 0, end, h), UPRIGHT) } else { ((0, p.from, w, end), LEVEL) };
                let page = self.part(window, (w, h), at, radius, thumbs)?;
                let turn = dev.CreateMatrixTransform3D()?;
                turn.SetMatrix(&Matrix4x4 { M11: 1.0, M22: 1.0, M33: 1.0, M44: 1.0, ..Default::default() })?;
                for (n, (row, column)) in places.into_iter().enumerate() {
                    match self.course(&p.frames, n, time)? {
                        Course::Same(v) => turn.SetMatrixElement2(row, column, v)?,
                        Course::Goes(a) => turn.SetMatrixElement(row, column, &a)?,
                    }
                }
                let look = dev.CreateEffectGroup()?;
                look.SetTransform3D(&turn)?;
                match self.course(&p.frames, places.len(), time)? {
                    Course::Same(v) => look.SetOpacity2(v)?,
                    Course::Goes(a) => look.SetOpacity(&a)?,
                }
                // The corners are cut before it is bent.
                let bent = dev.CreateVisual()?;
                on_top(&bent, &page)?;
                bent.SetEffect(&look)?;
                bent.SetBorderMode(DCOMPOSITION_BORDER_MODE_SOFT)?;
                on_top(&root, &bent)?;
            }
            on_top(&self.t.host, &root)?;
            Ok(root)
        }
    }
    unsafe fn size(&self, window: isize) -> Result<(i32, i32)> {
        unsafe {
            let id = DwmRegisterThumbnail(self.win, HWND(window as _))?;
            let s = DwmQueryThumbnailSourceSize(id);
            let _ = DwmUnregisterThumbnail(id);
            let s = s?;
            // One that was never open has no picture, or one the size of its title.
            if s.cx < 60 || s.cy < 40 {
                return Err(E_FAIL.into());
            }
            Ok((s.cx, s.cy))
        }
    }
    /// A part of the picture of a window (`left, top, right, bottom`), with its corner at 0. What is a corner of the window is round.
    unsafe fn part(&self, window: isize, (w, h): (i32, i32), (left, top, right, bottom): (i32, i32, i32, i32), radius: f32, thumbs: &mut Vec<isize>) -> Result<IDCompositionVisual2> {
        unsafe {
            let dev = &self.t.dev;
            let p = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                rcDestination: RECT { left: 0, top: 0, right: right - left, bottom: bottom - top },
                rcSource: RECT { left, top, right, bottom },
                opacity: 255,
                fVisible: true.into(),
                ..Default::default()
            };
            let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
            (self.f)(self.win, HWND(window as _), 2, &p, dev.as_raw(), &mut v, &mut id).ok()?;
            thumbs.push(id);
            if v.is_null() {
                return Err(E_FAIL.into());
            }
            let picture: IDCompositionVisual2 = IUnknown::from_raw(v).cast()?;
            let page = dev.CreateVisual()?;
            on_top(&page, &picture)?;
            // At the left, at the top, at the right, at the bottom.
            let [l, t, r, b] = [left == 0, top == 0, right >= w, bottom >= h];
            let round = |yes: bool| if yes { radius } else { 0.0 };
            if radius > 0.0 && (l || r) && (t || b) {
                let clip = dev.CreateRectangleClip()?;
                clip.SetLeft2(0.0)?;
                clip.SetTop2(0.0)?;
                clip.SetRight2((right - left) as f32)?;
                clip.SetBottom2((bottom - top) as f32)?;
                clip.SetTopLeftRadiusX2(round(l && t))?;
                clip.SetTopLeftRadiusY2(round(l && t))?;
                clip.SetTopRightRadiusX2(round(r && t))?;
                clip.SetTopRightRadiusY2(round(r && t))?;
                clip.SetBottomLeftRadiusX2(round(l && b))?;
                clip.SetBottomLeftRadiusY2(round(l && b))?;
                clip.SetBottomRightRadiusX2(round(r && b))?;
                clip.SetBottomRightRadiusY2(round(r && b))?;
                page.SetClip(&clip)?;
            }
            Ok(page)
        }
    }
    /// How number `n` of the frames changes over the time.
    unsafe fn course(&self, frames: &[[f32; 8]], n: usize, time: Duration) -> Result<Course> {
        let v: Vec<f32> = frames.iter().map(|f| f[n]).collect();
        let Some(legs) = legs(&v, time.as_secs_f64()) else { return Ok(Course::Same(v.last().copied().unwrap_or_default())) };
        unsafe {
            let a = self.t.dev.CreateAnimation()?;
            for (at, from, speed) in legs {
                a.AddCubic(at, from, speed, 0.0, 0.0)?;
            }
            a.End(time.as_secs_f64(), v[v.len() - 1])?;
            Ok(Course::Goes(a))
        }
    }
}
/// Below nothing, which is above all others; with `true` it would be the other way round.
unsafe fn on_top(parent: &IDCompositionVisual2, child: &IDCompositionVisual2) -> Result<()> {
    unsafe { parent.AddVisual(child, false, None) }
}
enum Course {
    Same(f32),
    Goes(IDCompositionAnimation),
}

/// Straight lines through values that are evenly spread over `time` seconds: when each starts, where, and how fast it
/// goes. `None` when nothing changes, or there is no time for it.
fn legs(v: &[f32], time: f64) -> Option<Vec<(f64, f32, f32)>> {
    if time <= 0.0 || v.len() < 2 || v.iter().all(|x| *x == v[0]) {
        return None;
    }
    let step = time / (v.len() - 1) as f64;
    Some(v.windows(2).enumerate().map(|(i, w)| (i as f64 * step, w[0], ((w[1] - w[0]) as f64 / step) as f32)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legs_meet() {
        let v = [0.0, 10.0, 4.0, 4.0];
        let all = legs(&v, 0.3).unwrap();
        assert_eq!(all.len(), 3);
        for (i, (at, from, speed)) in all.iter().enumerate() {
            assert!((at - i as f64 * 0.1).abs() < 1e-9 && *from == v[i]);
            assert!((from + speed * 0.1 - v[i + 1]).abs() < 1e-3);
        }
        assert!(legs(&[1.0, 1.0], 0.3).is_none() && legs(&v, 0.0).is_none() && legs(&[], 1.0).is_none());
    }
}
