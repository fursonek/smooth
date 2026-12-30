//! Round corners for windows that are maximised or snapped to an edge. Windows rounds all others by itself, but gives nobody a way
//! to ask for these. So four tiny windows lie right above each of them and show the piece of wallpaper that would be seen there. The window keeps
//! all of its room, every click goes through, nothing in the other program is touched, and they are gone when we are.
use crate::image::Pixels;
use crate::taskbar::Strip;
use crate::util::{hwnd, id, Monitor};
use crate::wallpaper::{self, Picture};
use crate::wins::{self, Square};
use smooth_core::config::Edge;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// `left, top, right, bottom` on the desktop.
pub type Area = (i32, i32, i32, i32);

/// What the pieces depend on. As long as it is the same, they need not be made again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub screen: Area,
    pub window: Area,
    pub radius: u32,
}

/// Those of one window, in the order of `places`.
pub struct Corners {
    windows: Vec<isize>,
    /// What was asked for, and whether its pictures are there.
    shape: Option<Shape>,
    ready: bool,
    shown: bool,
}

impl Corners {
    pub fn new() -> Result<Corners> {
        let mut c = Corners { windows: vec![], shape: None, ready: false, shown: false };
        for _ in 0..PIECES {
            c.windows.push(create()?);
        }
        Ok(c)
    }
    /// Lie above this window, or go away. Returns the shape when new pictures are needed for it.
    pub fn follow(&mut self, over: Option<(isize, Shape)>, steady: bool) -> Option<Shape> {
        let Some((h, shape)) = over else {
            self.show(false);
            return None;
        };
        if self.shape != Some(shape) {
            (self.shape, self.ready) = (None, false);
            self.show(false);
            // While it is dragged larger or smaller, the next shape is only a moment away.
            if steady {
                self.shape = Some(shape);
                return Some(shape);
            }
        } else if self.ready {
            self.stack(h);
            self.show(true);
        }
        None
    }
    /// The wallpaper is another one now.
    pub fn forget(&mut self) {
        self.shape = None;
    }
    /// The pictures for a shape have arrived. Says whether they are still wanted.
    pub fn paint(&mut self, shape: Shape, pieces: &[Pixels]) -> bool {
        if self.shape != Some(shape) {
            return false;
        }
        let at = places(&shape);
        self.ready = pieces.len() == PIECES && self.windows.iter().zip(pieces).zip(at).all(|((h, p), at)| draw(*h, p, at).is_ok());
        self.ready
    }
    fn show(&mut self, on: bool) {
        if std::mem::replace(&mut self.shown, on) != on {
            for h in &self.windows {
                let _ = unsafe { ShowWindow(hwnd(*h), if on { SW_SHOWNOACTIVATE } else { SW_HIDE }) };
            }
        }
    }
    /// Right above that window, so that whatever is in front of it is in front of its corners as well.
    fn stack(&self, over: isize) {
        let above = |h: HWND| unsafe { GetWindow(h, GW_HWNDPREV).ok() };
        let mut next = above(hwnd(over));
        for _ in 0..self.windows.len() {
            match next {
                Some(h) if self.windows.contains(&id(h)) => next = above(h),
                _ => {
                    // Behind one that is always on top we would become such a window ourselves.
                    let after = next.filter(|h| !topmost(*h)).unwrap_or(HWND_TOP);
                    for h in &self.windows {
                        let _ = unsafe { SetWindowPos(hwnd(*h), Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER) };
                    }
                    return;
                }
            }
        }
    }
}
impl Drop for Corners {
    fn drop(&mut self) {
        for h in &self.windows {
            let _ = unsafe { DestroyWindow(hwnd(*h)) };
        }
    }
}

fn topmost(h: HWND) -> bool {
    WINDOW_EX_STYLE(unsafe { GetWindowLongW(h, GWL_EXSTYLE) } as u32).contains(WS_EX_TOPMOST)
}
fn create() -> Result<isize> {
    unsafe extern "system" fn quiet(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match m {
            WM_CLOSE => LRESULT(0),
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => unsafe { DefWindowProcW(h, m, w, l) },
        }
    }
    unsafe {
        let hi = GetModuleHandleW(None)?;
        let name = w!("SmoothCorner");
        // Fails when it is there already, which is as good.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(quiet), hInstance: hi.into(), lpszClassName: name, ..Default::default() });
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        Ok(id(CreateWindowExW(ex, name, None, WS_POPUP, 0, 0, 1, 1, None, None, Some(hi.into()), None)?))
    }
}

/// The windows with square corners that can be seen, the one in front first.
pub fn square() -> Vec<(isize, Square)> {
    let mut full = vec![];
    let mut out = vec![];
    for h in wins::all() {
        let Some(s) = wins::square(h) else { continue };
        // Nothing is seen behind a maximised one.
        if full.contains(&s.monitor) {
            continue;
        }
        if s.maximised {
            full.push(s.monitor);
        }
        out.push((id(h), s));
    }
    out
}

const PIECES: usize = 4;
/// Where the pieces go: top left, top right, bottom left, bottom right.
fn places(s: &Shape) -> [(i32, i32); PIECES] {
    let ((l, t, r, b), q) = (s.window, s.radius as i32);
    [(l, t), (r - q, t), (l, b - q), (r - q, b - q)]
}

/// The pieces for a shape. Reads the wallpaper, so it takes a moment.
pub fn pieces(s: Shape) -> Vec<Pixels> {
    let (l, t, r, b) = s.screen;
    let (w, h) = ((r - l).max(1) as u32, (b - t).max(1) as u32);
    let picture: Picture = wallpaper::current(l + (r - l) / 2, t + (b - t) / 2);
    let wall = wallpaper::pixels(&picture, w, h);
    places(&s).iter().map(|at| piece(&s, &wall, *at)).collect()
}
fn piece(s: &Shape, wall: &Pixels, (x, y): (i32, i32)) -> Pixels {
    let q = s.radius as i32;
    let bgra = (y..y + q).flat_map(|j| (x..x + q).flat_map(move |i| pixel(s, wall, (i, j)))).collect();
    Pixels { w: s.radius, h: s.radius, bgra }
}
/// One pixel of the desktop as blue, green, red and opacity: the wallpaper outside the curve, nothing inside.
fn pixel(s: &Shape, wall: &Pixels, (i, j): (i32, i32)) -> [u8; 4] {
    const N: u32 = 8;
    let at = |v: i32, k: u32| v as f32 + (k as f32 + 0.5) / N as f32;
    let a = (0..N * N).filter(|k| distance(s, at(i, k % N), at(j, k / N)) > 0.0).count() as f32 / (N * N) as f32;
    let (x, y) = ((i - s.screen.0).clamp(0, wall.w as i32 - 1) as usize, (j - s.screen.1).clamp(0, wall.h as i32 - 1) as usize);
    let from = (y * wall.w as usize + x) * 4;
    // Windows wants the colours multiplied already.
    let c = |n: usize| (wall.bgra[from + n] as f32 * a).round() as u8;
    [c(0), c(1), c(2), (a * 255.0).round() as u8]
}
/// How far a point lies outside the rounded window; less than 0 inside.
fn distance(s: &Shape, x: f32, y: f32) -> f32 {
    let (l, t, r, b) = s.window;
    let q = s.radius as f32;
    let from = |v: f32, low: i32, high: i32| (v - (low + high) as f32 / 2.0).abs() - (high - low) as f32 / 2.0 + q;
    let (dx, dy) = (from(x, l, r), from(y, t, b));
    dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - q
}
/// Keeps maximised and snapped windows off the edges of a screen that have no bar.
pub struct Margins {
    windows: Vec<isize>,
    strips: Vec<Strip>,
    is: (Monitor, Vec<Edge>, i32),
}
impl Margins {
    pub fn new(m: &Monitor, edges: &[Edge], deep: i32) -> Result<Margins> {
        let mut a = Margins { windows: vec![], strips: vec![], is: (m.clone(), edges.to_vec(), deep) };
        for e in edges {
            // Explorer wants a window for each. It forgets the strip when that is gone, however we end.
            let h = create()?;
            a.windows.push(h);
            let s = Strip::new(h, WM_APP);
            s.set(m, *e, deep);
            a.strips.push(s);
        }
        Ok(a)
    }
    pub fn are(&self, m: &Monitor, edges: &[Edge], deep: i32) -> bool {
        self.is.0 == *m && self.is.1 == edges && self.is.2 == deep
    }
}
impl Drop for Margins {
    fn drop(&mut self) {
        // Given back before their windows go.
        self.strips.clear();
        for h in &self.windows {
            let _ = unsafe { DestroyWindow(hwnd(*h)) };
        }
    }
}

fn draw(h: isize, p: &Pixels, (x, y): (i32, i32)) -> Result<()> {
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: p.w as i32,
                // Downwards.
                biHeight: -(p.h as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let b = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        std::ptr::copy_nonoverlapping(p.bgra.as_ptr(), bits as *mut u8, p.bgra.len());
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, b.into());
        let (at, size, from) = (POINT { x, y }, SIZE { cx: p.w as i32, cy: p.h as i32 }, POINT::default());
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8, ..Default::default() };
        let done = UpdateLayeredWindow(hwnd(h), None, Some(&at), Some(&size), Some(dc), Some(&from), COLORREF(0), Some(&blend), ULW_ALPHA);
        SelectObject(dc, old);
        let _ = DeleteDC(dc);
        let _ = DeleteObject(b.into());
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_corners_are_hidden_and_the_wallpaper_shows_there() {
        let s = Shape { screen: (0, 0, 200, 150), window: (0, 0, 200, 100), radius: 12 };
        // Every pixel says where it is.
        let wall = Pixels { w: 200, h: 150, bgra: (0..150u8).flat_map(|y| (0..200u8).flat_map(move |x| [x, y, 0, 255])).collect() };
        for (x, y) in [(0, 0), (199, 0), (0, 99), (199, 99)] {
            assert_eq!(pixel(&s, &wall, (x, y)), [x as u8, y as u8, 0, 255]);
        }
        for at in [(100, 0), (0, 50), (199, 50), (100, 99), (12, 12), (187, 87)] {
            assert_eq!(pixel(&s, &wall, at), [0; 4], "{at:?} belongs to the program");
        }
        for at in places(&s) {
            let p = piece(&s, &wall, at);
            assert_eq!((p.w, p.h, p.bgra.len()), (12, 12, 12 * 12 * 4));
            assert!(p.bgra.chunks(4).all(|c| c[..3].iter().all(|x| *x <= c[3])), "colours are multiplied");
        }
    }
    #[test]
    fn they_lie_right_above_their_window() {
        unsafe {
            let make = || CreateWindowExW(WS_EX_TOOLWINDOW, w!("STATIC"), None, WS_POPUP, 0, 0, 10, 10, None, None, None, None).unwrap();
            let (low, high) = (make(), make());
            SetWindowPos(low, Some(high), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap();
            let c = Corners::new().unwrap();
            c.stack(id(low));
            let order: Vec<isize> = std::iter::successors(Some(high), |h| GetWindow(*h, GW_HWNDNEXT).ok()).take(300).map(id).collect();
            let place = |h: isize| order.iter().position(|x| *x == h).unwrap();
            for h in &c.windows {
                assert!(place(*h) > 0 && place(*h) < place(id(low)));
                assert!(!topmost(hwnd(*h)));
            }
            drop(c);
            let _ = DestroyWindow(low);
            let _ = DestroyWindow(high);
        }
    }
}
