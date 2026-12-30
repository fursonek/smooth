//! What lies over every screen while nobody uses the computer: a blur, so that only the bar and the cards on the desktop stand
//! out. It lets every click through, and there is nothing of it while somebody does use the computer.
//!
//! Brought over from Desktopsoftware by rafatahmed210907 (github.com/rafatahmed210907/desktopsoftware-claude, GPL-3.0).
use crate::app::App;
use crate::views::desk::{light_behind, LIGHT};
use crate::win;
use smooth_compose::glass::{fade, ui_color};
use smooth_compose::{Bitmap, Gfx, Layer};
use smooth_core::color::Color;
use smooth_core::rect;
use smooth_platform::util::{self, hwnd, Monitor};
use std::rc::Rc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{ContainerVisual, SpriteVisual};
use windows_numerics::Vector2;

/// It comes slowly and goes quickly: whoever moves the mouse wants to see what was there.
const COMES: Duration = Duration::from_millis(900);
const GOES: Duration = Duration::from_millis(260);

struct Pane {
    win: isize,
    root: ContainerVisual,
    _target: DesktopWindowTarget,
    _wall: Option<Layer>,
}
#[derive(Default)]
pub struct Mist {
    panes: Vec<Pane>,
    /// When it has faded.
    gone: Option<Instant>,
}

impl Pane {
    fn new(gfx: &Rc<Gfx>, m: &Monitor, solid: bool, wall: Option<&Rc<Bitmap>>, time: Duration) -> Result<Pane> {
        let win = win::pane(m.x, m.y, m.w, m.h)?;
        let made = || -> Result<Pane> {
            let c = &gfx.compositor;
            let target = unsafe { c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd(win), false)? };
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            let size = Vector2 { X: m.w as f32, Y: m.h as f32 };
            let sheet = || -> Result<SpriteVisual> {
                let v = c.CreateSpriteVisual()?;
                v.SetSize(size)?;
                root.Children()?.InsertAtTop(&v)?;
                Ok(v)
            };
            if let Some(behind) = c.CreateHostBackdropBrush().ok().filter(|_| !solid) {
                sheet()?.SetBrush(&behind)?;
            }
            let mut layer = None;
            // The cards have chosen their colours by the wallpaper, so it goes with it: a little darker, or a little lighter. What is
            // behind stays to be guessed, and the wallpaper over that makes sure that the cards can be read whatever it is.
            let mut shade = Color::BLACK.alpha(if solid { 0.6 } else { 0.34 });
            if let Some(b) = wall {
                let l = gfx.layer()?;
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let v = sheet()?;
                v.SetBrush(l.brush())?;
                v.SetOpacity(if solid { 1.0 } else { 0.7 })?;
                layer = Some(l);
                let light = light_behind(b, rect(0.0, 0.0, 1.0, 1.0)) >= LIGHT;
                shade = if light { Color::WHITE.alpha(0.16) } else { Color::BLACK.alpha(0.24) };
            }
            sheet()?.SetBrush(&c.CreateColorBrushWithColor(ui_color(shade))?)?;
            fade(&root, Some(0.0), 1.0, time, Duration::ZERO)?;
            Ok(Pane { win, root, _target: target, _wall: layer })
        };
        let p = made().inspect_err(|_| win::destroy(win))?;
        win::visible(win, true);
        Ok(p)
    }
}
impl Mist {
    pub fn clear(&mut self) {
        self.panes.drain(..).for_each(|p| win::destroy(p.win));
        self.gone = None;
    }
}

impl App {
    /// Does something fill a screen, or is a game running?
    pub fn busy_screen(&self) -> bool {
        self.game || !self.covered.is_empty()
    }
    /// When what is left of it can be put away.
    pub fn mist_ends(&self) -> Option<Instant> {
        self.mist.gone
    }
    /// Lay it over every screen, or take it away. `true` if new windows of it are in front now.
    pub fn lay_mist(&mut self, on: bool) -> bool {
        let now = Instant::now();
        if !on && self.mist.gone.is_some_and(|t| now >= t) {
            self.mist.clear();
        }
        let there = !self.mist.panes.is_empty() && self.mist.gone.is_none();
        if on == there {
            return false;
        }
        let time = |t| if self.motion.reduced { Duration::ZERO } else { t };
        if !on {
            self.mist.gone = Some(now + time(GOES));
            for p in &self.mist.panes {
                let _ = fade(&p.root, None, 0.0, time(GOES), Duration::ZERO);
            }
            return false;
        }
        self.mist.clear();
        let solid = self.solid();
        for m in util::monitors() {
            if let Ok(p) = Pane::new(&self.gfx, &m, solid, self.walls.get(&m.id), time(COMES)) {
                self.mist.panes.push(p);
            }
        }
        // The bar stands out, and so does the island at the top.
        self.screens.iter().for_each(|s| s.raise());
        self.notch.raise();
        !self.mist.panes.is_empty()
    }
}
