//! Only the strip of the maximised window next to the reserved work area.
//! Discard the pixels here. Only the reduced palette goes to the shell.
use crate::util::{hwnd, Monitor};
use smooth_core::config::Edge;
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetWindowDisplayAffinity, IsWindowVisible, WindowFromPoint, GA_ROOT};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub monitor: isize,
    window: isize,
    edge: Edge,
    bar: RECT,
}

impl Sample {
    pub fn new(m: &Monitor, edge: Edge, deep: i32, window: isize) -> Self {
        Self { monitor: m.id, window, edge, bar: crate::taskbar::strip_rect(m, edge, deep) }
    }

    // In screen pixels, a little way into the window to avoid its frame.
    fn strip(self) -> (i32, i32, i32, i32) {
        let RECT { left: l, top: t, right: r, bottom: b } = self.bar;
        let depth = if self.edge.upright() { r - l } else { b - t };
        let step = (depth / 3).clamp(10, 32);
        let skip = (depth / 12).clamp(3, 12);
        match self.edge {
            Edge::Bottom => (l, t - skip - step, r - l, step),
            Edge::Top => (l, b + skip, r - l, step),
            Edge::Left => (r + skip, t, step, b - t),
            Edge::Right => (l - skip - step, t, step, b - t),
        }
    }

    fn clear(self) -> bool {
        let win = hwnd(self.window);
        let mut affinity = 0;
        unsafe {
            if !IsWindowVisible(win).as_bool() || GetWindowDisplayAffinity(win, &mut affinity).is_ok() && affinity != 0 {
                return false;
            }
            let (x, y, w, h) = self.strip();
            // No partly covered edge, even if a different window only covers one end.
            let n = (w.max(h) / 64).max(1);
            (0..n).all(|i| {
                let point = |size| if size > 32 { size * (2 * i + 1) / (2 * n) } else { size / 2 };
                GetAncestor(WindowFromPoint(POINT { x: x + point(w), y: y + point(h) }), GA_ROOT) == win
            })
        }
    }

    pub fn capture(self) -> Option<Vec<u8>> {
        let (x, y, width, height) = self.strip();
        let upright = self.edge.upright();
        let length = if upright { height } else { width };
        if !(1..=32768).contains(&length) || !crate::wins::fills(self.window, self.monitor) || crate::wins::fullscreen(self.window) == Some(self.monitor) || !self.clear() {
            return None;
        }
        unsafe {
            let dc = GetDC(None);
            if dc.is_invalid() {
                return None;
            }
            let tmp = CreateCompatibleDC(Some(dc));
            let mut row = None;
            if !tmp.is_invalid() {
                let info = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: width,
                        biHeight: -height,
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let mut bits = std::ptr::null_mut();
                if let Ok(b) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
                    let old = SelectObject(tmp, b.into());
                    if !old.is_invalid() {
                        if !bits.is_null() && BitBlt(tmp, 0, 0, width, height, Some(dc), x, y, SRCCOPY).is_ok() && GdiFlush().as_bool() {
                            let pixels = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), (width * height) as usize);
                            row = Some(smooth_core::edge::palette(pixels, length as usize, upright));
                        }
                        SelectObject(tmp, old);
                    }
                    let _ = DeleteObject(b.into());
                }
                let _ = DeleteDC(tmp);
            }
            ReleaseDC(None, dc);
            row.filter(|_| self.clear())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sample_faces_into_the_window_from_all_four_edges() {
        let m = Monitor { id: 3, name: String::new(), x: -1600, y: 160, w: 1600, h: 900, scale: 1.25, primary: false };
        let strip = |edge| Sample::new(&m, edge, 60, 7).strip();
        assert_eq!(strip(Edge::Bottom), (-1600, 975, 1600, 20));
        assert_eq!(strip(Edge::Top), (-1600, 225, 1600, 20));
        assert_eq!(strip(Edge::Left), (-1535, 160, 20, 900));
        assert_eq!(strip(Edge::Right), (-85, 160, 20, 900));
    }
}
