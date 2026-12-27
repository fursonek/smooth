//! A detached pin lives above the bar, outside its rounded clip. Paint once per
//! drag and let the compositor move the artwork and play the release.
use super::*;
use crate::ui::{draw_sprite, g, Drawn, Ui};
use smooth_compose::glass::{fade, scale, span};
use smooth_compose::Align;
use smooth_core::color::{rgb, Color};
use smooth_core::i18n::tr;
use windows_numerics::{Vector2, Vector3};

pub(super) struct LoosePin {
    root: ContainerVisual,
    icon: SpriteVisual,
    label: SpriteVisual,
    width: f32,
}

fn offset(x: f32, y: f32) -> Vector3 {
    Vector3 { X: x.round(), Y: y.round(), Z: 0. }
}

impl LoosePin {
    fn new(gfx: &Rc<Gfx>, st: &State, motion: Motion, draw: &Drawn, k: f32) -> Result<Self> {
        let root = gfx.compositor.CreateContainerVisual()?;
        let icon = gfx.layer()?;
        let side = (st.cfg.bar.icon_size * 1.35).clamp(30., 42.);
        icon.paint(68., 68., k, |p| {
            let a = p.area();
            let tile = a.center(side + 8., side + 8.);
            for i in 1..=5 {
                let d = i as f32;
                p.fill(tile.inset(-d, -d).offset(0., 2.), 13. + d, Color::BLACK.alpha(0.055));
            }
            p.fill(tile, 13., st.pal.solid.alpha(0.94));
            p.stroke(tile, 13., 1., Color::WHITE.alpha(0.44));
            draw_sprite(p, &st.pal, draw, a.center(side, side));
            let mark = tile.center(16., 16.).offset(side * 0.5, -side * 0.5);
            p.fill(mark, 8., rgb(0x202531));
            p.stroke(mark, 8., 1.25, Color::WHITE);
            p.fill(mark.center(8., 2.), 1., Color::WHITE);
        })?;
        let icon = icon.visual;
        icon.SetOffset(offset(-34. * k, -34. * k))?;
        icon.SetCenterPoint(offset(34. * k, 34. * k))?;
        root.Children()?.InsertAtTop(&icon)?;
        let label = gfx.layer()?;
        let text = tr("Release to unpin");
        let width = gfx.shared.measure(text, 12., 600, None).0.ceil() + 42.;
        label.paint(width, 28., k, |p| {
            let a = p.area().inset(1., 1.);
            p.fill(a, 13., rgb(0x151a25).alpha(0.96));
            p.stroke(a, 13., 1., Color::WHITE.alpha(0.35));
            p.icon(g::UNPIN, rect(9., 4., 18., 20.), 13., rgb(0xc4e2ff));
            p.text(text, rect(29., 0., width - 30., 28.), Ui::style(12., 600, Color::WHITE, Align::Left));
        })?;
        let label = label.visual;
        root.Children()?.InsertAtTop(&label)?;
        if !motion.reduced {
            scale(&icon, Some(0.72), 1., motion.bounce(), Duration::ZERO)?;
            fade(&label, Some(0.), 1., motion.content_in(), Duration::ZERO)?;
        }
        Ok(Self { root, icon, label, width: width * k })
    }

    /// Compress the icon into a point, then let a fine ring and glints spread
    /// beyond the silhouette. Nothing outside this group receives input.
    fn dissolve(&self, gfx: &Rc<Gfx>, k: f32, time: Duration, springy: bool) -> Result<()> {
        let c = &gfx.compositor;
        let ring = gfx.layer()?;
        ring.paint(96., 96., k, |p| {
            let a = p.area();
            let blue = rgb(0x79bdff);
            for (width, alpha) in [(6., 0.10), (3., 0.24), (1.4, 0.92)] {
                p.stroke(a.center(56., 56.), 28., width, blue.alpha(alpha));
            }
            p.stroke(a.center(54., 54.), 27., 0.9, Color::WHITE.alpha(0.92));
            for i in 0..9 {
                let rad = i as f32 * std::f32::consts::TAU / 9. + 0.18;
                let r = 33. + (i * 7 % 10) as f32;
                let q = a.center(3., 3.).offset(rad.cos() * r, rad.sin() * r);
                p.fill(q.inset(-1., -1.), 3., blue.alpha(0.48));
                p.fill(q, 2., if i % 2 == 0 { Color::WHITE } else { blue });
            }
        })?;
        let ring = ring.visual;
        ring.SetCenterPoint(offset(48. * k, 48. * k))?;
        ring.SetOffset(offset(-48. * k, -48. * k))?;
        let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.24, Y: 0.04 }, Vector2 { X: 0.27, Y: 1. })?;
        let track = |v: &SpriteVisual, name: &HSTRING, keys: &[(f32, f32)]| -> Result<()> {
            let a = c.CreateScalarKeyFrameAnimation()?;
            for &(t, value) in keys {
                a.InsertKeyFrameWithEasingFunction(t, value, &ease)?;
            }
            a.SetDuration(span(time))?;
            v.StartAnimation(name, &a)
        };
        fade(&self.label, None, 0., time.mul_f32(0.23), Duration::ZERO)?;
        // Start the release at the current presentation scale, even for a flick.
        for axis in [h!("Scale.X"), h!("Scale.Y")] {
            track(&self.icon, axis, &[(0.21, if springy { 1.09 } else { 1. }), (0.64, 0.05), (1., 0.05)])?;
            track(&ring, axis, &[(0., 0.15), (0.33, 0.15), (1., 1.06)])?;
        }
        if springy {
            track(&self.icon, h!("RotationAngleInDegrees"), &[(0., 0.), (0.22, -5.), (0.65, 18.)])?;
        }
        track(&self.icon, h!("Opacity"), &[(0., 1.), (0.32, 1.), (0.57, 0.)])?;
        track(&ring, h!("Opacity"), &[(0., 0.), (0.33, 0.), (0.47, 1.), (1., 0.)])?;
        self.root.Children()?.InsertAtBottom(&ring)
    }
}

impl Overlay {
    pub fn float_pin(&mut self, st: &State, motion: Motion, draw: &Drawn, at: (i32, i32)) -> Result<()> {
        let k = self.scale;
        if self.loose_pin.is_none() {
            let pin = LoosePin::new(&self.gfx, st, motion, draw, k)?;
            self.panels.Children()?.InsertAtTop(&pin.root)?;
            self.loose_pin = Some(pin);
        }
        let pin = self.loose_pin.as_ref().unwrap();
        let x = (at.0 - self.m.x) as f32;
        let y = (at.1 - self.m.y) as f32;
        let left = (x - pin.width * 0.5).clamp(4. * k, (self.m.w as f32 - pin.width - 4. * k).max(4. * k));
        let above = if st.cfg.bar.edge == Edge::Bottom { y >= 68. * k } else { y + 68. * k > self.m.h as f32 };
        pin.label.SetOffset(offset(left - x, if above { -64. * k } else { 36. * k }))?;
        pin.root.SetOffset(offset(x, y))
    }

    pub fn finish_pin(&mut self, motion: Motion, remove: bool) {
        let time = motion.task_change(true).mul_f32(1.18);
        if remove && !time.is_zero() {
            self.pin_reflow = Some(Instant::now() + time);
        }
        let Some(pin) = self.loose_pin.take() else { return };
        if remove && !motion.reduced && !time.is_zero() && pin.dissolve(&self.gfx, self.scale, time, motion.style == smooth_motion::Style::Springy).is_ok() {
            self.fading_drags.push((pin.root, Instant::now() + time));
        } else {
            let _ = self.panels.Children().and_then(|c| c.Remove(&pin.root));
        }
    }
}
