//! A stationary panel with a moving band of progressively blurred glass.
use super::*;

pub(super) struct Frost {
    pub scene: ContainerVisual,
    live: Cell<bool>,
    from_bottom: Cell<bool>,
    layers: RefCell<Option<Layers>>,
    sweep: Cell<Option<Sweep>>,
}

impl Frost {
    pub fn new(c: &Compositor, root: &ContainerVisual) -> Result<Box<Self>> {
        let scene = c.CreateContainerVisual()?;
        root.Children()?.InsertAtTop(&scene)?;
        Ok(Box::new(Self { scene, live: Cell::default(), from_bottom: Cell::default(), layers: RefCell::default(), sweep: Cell::default() }))
    }

    pub fn reset(&self, live: bool, from_bottom: bool) {
        self.from_bottom.set(from_bottom);
        self.layers.take();
        self.live.set(live);
    }
}

struct Layers {
    visual: ContainerVisual,
    image: CompositionVisualSurface,
    shape: Shape,
    scale: f32,
    generation: u64,
}

#[derive(Clone, Copy)]
struct Sweep {
    from: f32,
    to: f32,
    start: Instant,
    duration: Duration,
}

// Normalized critical damping, also used to reverse mid-flight.
fn phase(from: f32, to: f32, t: f32) -> f32 {
    let f = |x: f32| 1. - (1. + x) * (-x).exp();
    from + (to - from) * (f(t.min(1.) * 6.5) / f(6.5))
}

impl Glass {
    pub(super) fn reveal_end(&self) -> Option<Instant> {
        self.frost_panel.as_ref()?.sweep.get().map(|s| s.start + s.duration)
    }

    pub fn reveal(&self, opening: bool, k: f32, time: Duration) -> Result<()> {
        let Some(f) = &self.frost_panel else { return if opening { self.fade_in(time) } else { self.fade_out(time) } };
        let to = if opening { 1. } else { 0. };
        let from = f.sweep.get().map_or(1. - to, |s| phase(s.from, s.to, s.start.elapsed().as_secs_f32() / s.duration.as_secs_f32()));
        let duration = time.mul_f32((to - from).abs().sqrt());
        if duration < Duration::from_millis(1) {
            return if opening { self.show() } else { self.hide() };
        }
        if self.start_reveal(f, from, to, duration, k).is_err() {
            self.finish_reveal()?;
            let fade = time.mul_f32(140. / 380.);
            return if opening { self.fade_in(fade) } else { self.fade_out(fade) };
        }
        self.visible.set(opening);
        self.fade_until.set(if opening { None } else { self.reveal_end() });
        self.root.SetIsVisible(true)
    }

    fn start_reveal(&self, f: &Frost, from: f32, to: f32, duration: Duration, k: f32) -> Result<()> {
        let c = &self.gfx.compositor;
        if f.sweep.get().is_none() {
            self.props.InsertScalar(h!("phase"), from)?;
            let mut cache = f.layers.borrow_mut();
            if !cache.as_ref().is_some_and(|l| l.shape == self.target() && l.scale == k && l.generation == self.gfx.generation()) {
                *cache = Some(self.build_layers(k, f.live.get(), f.from_bottom.get())?);
            }
            let layers = cache.as_ref().unwrap();
            layers.image.SetSourceVisual(&f.scene)?;
            let children = self.root.Children()?;
            children.InsertAtTop(&layers.visual)?;
            children.Remove(&f.scene)?;
            if f.live.get() {
                self.backdrop.SetIsVisible(false)?;
            }
        }
        let a = c.CreateScalarKeyFrameAnimation()?;
        let linear = c.CreateLinearEasingFunction()?;
        for i in 0..=32 {
            let t = i as f32 / 32.;
            a.InsertKeyFrameWithEasingFunction(t, phase(from, to, t), &linear)?;
        }
        a.SetDuration(span(duration))?;
        self.props.StartAnimation(h!("phase"), &a)?;
        // The first effect compilation can take time. Start the cleanup clock only now.
        f.sweep.set(Some(Sweep { from, to, start: Instant::now(), duration }));
        Ok(())
    }

    pub(super) fn finish_reveal(&self) -> Result<()> {
        let Some(f) = &self.frost_panel else { return Ok(()) };
        f.sweep.set(None);
        let mut cache = f.layers.borrow_mut();
        let Some(layers) = cache.as_ref() else { return Ok(()) };
        let children = self.root.Children()?;
        if f.scene.Parent().is_err() {
            children.InsertAtTop(&f.scene)?;
        }
        self.backdrop.SetIsVisible(true)?;
        if layers.visual.Parent().is_ok() {
            children.Remove(&layers.visual)?;
        }
        self.props.StopAnimation(h!("phase"))?;
        // Keep the graph for closing, without sampling a settled panel.
        if layers.image.SetSourceVisual(None::<&Visual>).is_err() {
            *cache = None;
        }
        Ok(())
    }

    fn build_layers(&self, k: f32, live_backdrop: bool, up: bool) -> Result<Layers> {
        let c = &self.gfx.compositor;
        let shape = self.target();
        let r = shape.rect;
        let pad = (44. * k).ceil();
        let bounds = rect(r.x - pad, r.y - pad, r.w + 2. * pad, r.h + 2. * pad);
        let size = Vector2 { X: bounds.w, Y: bounds.h };
        let pos = Vector3 { X: bounds.x, Y: bounds.y, Z: 0. };
        let depth = r.h * 0.42;
        // Clear the entire shadow before switching back to the real visual.
        let travel = r.h + depth + pad;
        // Mirror the moving masks and the displacement, never the page.
        let direction = if up { -1. } else { 1. };
        let origin = if up { r.h } else { -depth };
        let gradient_axis = |brush: &CompositionLinearGradientBrush, length: f32| -> Result<()> {
            brush.SetStartPoint(Vector2 { X: 0., Y: if up { length } else { 0. } })?;
            brush.SetEndPoint(Vector2 { X: 0., Y: if up { 0. } else { length } })
        };
        let front = |offset: f32| -> Result<ExpressionAnimation> {
            let e = self.expr(h!("g.phase * travel + base"))?;
            e.SetScalarParameter(h!("travel"), direction * travel)?;
            e.SetScalarParameter(h!("base"), offset + origin)?;
            Ok(e)
        };
        let mask = |brush: CompositionBrush, origin: f32, clear: bool| -> Result<CompositionMaskBrush> {
            let gradient = c.CreateLinearGradientBrush()?;
            gradient.SetMappingMode(CompositionMappingMode::Absolute)?;
            gradient_axis(&gradient, depth)?;
            for (at, alpha) in if clear { [(0.12, 1.), (0.25, 0.90), (0.35, 0.45), (0.46, 0.04), (0.55, 0.)] } else { [(0.60, 1.), (0.70, 0.88), (0.81, 0.50), (0.92, 0.1), (1., 0.)] } {
                gradient.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(alpha)))?)?;
            }
            gradient.StartAnimation(h!("Offset.Y"), &front(origin)?)?;
            let m = c.CreateMaskBrush()?;
            m.SetSource(&brush)?;
            m.SetMask(&gradient)?;
            Ok(m)
        };

        // A host backdrop needs to remain in the window. Only sample the
        // foreground through the visual surface, never the desktop.
        let layers = c.CreateContainerVisual()?;
        if live_backdrop {
            let live = c.CreateSpriteVisual()?;
            live.SetSize(Vector2 { X: r.w, Y: r.h })?;
            live.SetOffset(Vector3 { X: r.x, Y: r.y, Z: 0. })?;
            live.SetBrush(&mask(self.backdrop.Brush()?, 0., false)?)?;
            let geo = c.CreateRoundedRectangleGeometry()?;
            let radius = shape.radius;
            geo.SetSize(live.Size()?)?;
            geo.SetCornerRadius(Vector2 { X: radius, Y: radius })?;
            live.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
            layers.Children()?.InsertAtTop(&live)?;
        }
        let image = c.CreateVisualSurface()?;
        image.SetSourceOffset(Vector2 { X: pos.X, Y: pos.Y })?;
        image.SetSourceSize(size)?;
        let pane = c.CreateSpriteVisual()?;
        pane.SetSize(size)?;
        pane.SetOffset(pos)?;
        let sharp = c.CreateSurfaceBrushWithSurface(&image)?;
        pane.SetBrush(&mask(sharp.cast()?, pad, true)?)?;
        layers.Children()?.InsertAtTop(&pane)?;

        // Short overlapping strips approximate the cubic blur ramp. Sample
        // the same stationary page in each, shifting only the lifted edge.
        let band = c.CreateContainerVisual()?;
        band.SetOffset(Vector3 { X: r.x, Y: 0., Z: 0. })?;
        band.StartAnimation(h!("Offset.Y"), &front(r.y)?)?;
        let clip = c.CreateContainerVisual()?;
        clip.SetClip(&self.content.Parent()?.Clip()?)?;
        clip.Children()?.InsertAtTop(&band)?;
        layers.Children()?.InsertAtTop(&clip)?;
        for (start, peak, end) in [(0.08, 0.32, 0.55), (0.32, 0.55, 0.80), (0.55, 0.80, 1.)] {
            let sample = c.CreateSurfaceBrushWithSurface(&image)?;
            sample.SetStretch(CompositionStretch::None)?;
            sample.SetHorizontalAlignmentRatio(0.)?;
            sample.SetVerticalAlignmentRatio(0.)?;
            sample.SetOffset(Vector2 { X: -pad, Y: 0. })?;
            let offset =
                self.expr(h!("base - travel * g.phase - height * 0.38 * (0.35 * ((g.phase * span - lag) * cosine * 5.1 / (5.1 - (g.phase * span - lag) * sine) - (g.phase * span - lag)) + rim)"))?;
            offset.SetScalarParameter(h!("span"), travel / r.h)?;
            offset.SetScalarParameter(h!("lag"), 0.42 * (1. - peak))?;
            let angle = 1.15_f32 * peak;
            offset.SetScalarParameter(h!("sine"), angle.sin())?;
            offset.SetScalarParameter(h!("cosine"), angle.cos())?;
            offset.SetScalarParameter(h!("rim"), 0.008 * (peak * std::f32::consts::PI).sin())?;
            let y = depth * if up { 1. - end } else { start };
            offset.SetScalarParameter(h!("height"), direction * r.h)?;
            offset.SetScalarParameter(h!("base"), -origin - y - pad)?;
            offset.SetScalarParameter(h!("travel"), direction * travel)?;
            sample.StartAnimation(h!("Offset.Y"), &offset)?;
            let sigma = 72. * k * peak * peak * peak;
            let src = CompositionEffectSourceParameter::Create(h!("page"))?;
            let blur = c.CreateEffectFactory(&Effect::blur(src.cast()?, sigma))?.CreateBrush()?;
            blur.SetSourceParameter(h!("page"), &sample)?;
            let gradient = c.CreateLinearGradientBrush()?;
            gradient_axis(&gradient, 1.)?;
            for (at, alpha) in [(0., 0.), ((peak - start) / (end - start), if end == 1. { 0.55 } else { 1. }), (1., 0.)] {
                gradient.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(Color::WHITE.alpha(alpha)))?)?;
            }
            let m = c.CreateMaskBrush()?;
            m.SetSource(&blur)?;
            m.SetMask(&gradient)?;
            let strip = c.CreateSpriteVisual()?;
            strip.SetSize(Vector2 { X: r.w, Y: depth * (end - start) })?;
            strip.SetOffset(Vector3 { X: 0., Y: y, Z: 0. })?;
            strip.SetBrush(&m)?;
            band.Children()?.InsertAtTop(&strip)?;
        }
        let sheen = c.CreateLinearGradientBrush()?;
        gradient_axis(&sheen, 1.)?;
        for (at, col) in [
            (0., Color::WHITE.alpha(0.)),
            (0.23, Color::WHITE.alpha(0.)),
            (0.50, Color::WHITE.alpha(0.10)),
            (0.68, Color::WHITE.alpha(0.)),
            (0.78, Color::BLACK.alpha(0.09)),
            (1., Color::BLACK.alpha(0.)),
        ] {
            sheen.ColorStops()?.Append(&c.CreateColorGradientStopWithOffsetAndColor(at, ui_color(col))?)?;
        }
        let light = c.CreateSpriteVisual()?;
        light.SetSize(Vector2 { X: r.w, Y: depth })?;
        light.SetBrush(&sheen)?;
        band.Children()?.InsertAtTop(&light)?;

        Ok(Layers { visual: layers, image, shape, scale: k, generation: self.gfx.generation() })
    }
}

#[test]
fn reveal_lands_and_reverses_without_jumping() {
    for (from, to) in [(0., 1.), (1., 0.), (0.42, 1.), (0.85, 0.)] {
        let mut previous = from;
        for i in 0..=100 {
            let value = phase(from, to, i as f32 / 100.);
            assert!((value - previous) * (to - from) >= 0.);
            assert_eq!(phase(value, from, 0.), value);
            previous = value;
        }
        assert_eq!(previous, to);
    }
}
