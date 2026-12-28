//! Start has its own transform between the magnifying holder and the pressed icon.
//! The compositor runs each sequence just once. No frame timer on the UI thread.
use smooth_compose::glass::{put, span};
use smooth_core::config::{Bar, Edge, MotionSpeed, StartAmount, StartMotion};
use smooth_motion::Motion;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

#[derive(Clone, Copy, Debug)]
struct Key {
    t: f32,
    // Rotation (degrees), vertical displacement (pixels), horizontal and vertical scale.
    values: [f32; 4],
}

const REST: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// Some(true) opens Start, Some(false) closes it, None previews the full gesture.
fn sequence(bar: &Bar, motion: Motion, dpi: f32, open: Option<bool>) -> (Duration, Vec<Key>) {
    let b = &bar.start_button;
    let effect = b.effect(bar.start_icon);
    if motion.reduced || effect == StartMotion::Off {
        return (Duration::ZERO, Vec::new());
    }
    let closing = open == Some(false);
    let speed = match b.speed {
        MotionSpeed::Relaxed => 1.45,
        MotionSpeed::Normal => 1.0,
        MotionSpeed::Snappy => 0.68,
    };
    let strength = match b.amount {
        StartAmount::Subtle => 0.6,
        StartAmount::Normal => 1.0,
        StartAmount::Strong => 1.35,
    };
    let amount = strength * if closing { 0.66 } else { 1.0 };
    let away = if bar.edge == Edge::Bottom { -dpi } else { dpi };
    let direction = if closing { -1.0 } else { 1.0 };
    let mut keys = Vec::with_capacity(7);
    let mut key = |t, degrees, y: f32, sx: f32, sy: f32| {
        keys.push(Key { t, values: [degrees, y * away * amount, 1.0 + sx * amount, 1.0 + sy * amount] });
    };
    let mut duration = motion.bloom().mul_f32(speed * if closing { 0.75 } else { 1.0 });
    match effect {
        StartMotion::Turn => {
            if open.is_none() {
                duration = duration.mul_f32(1.65);
                key(0.40, 90.0, 0.0, 0.0, 0.0);
                key(0.57, 90.0, 0.0, 0.0, 0.0);
            } else if !closing {
                key(0.75, 90.0 + 5.0 * strength, 0.0, 0.0, 0.0);
                key(1.0, 90.0, 0.0, 0.0, 0.0);
                return (duration, keys);
            }
        }
        StartMotion::Spin => {
            // Starting at zero after a whole turn is visually continuous.
            key(0.0, 0.0, 0.0, 0.0, 0.0);
            key(0.40, direction * 155.0, 0.0, -0.18, -0.18);
            key(0.82, direction * 354.0, 0.0, 0.035, 0.035);
            key(1.0, direction * 360.0, 0.0, 0.0, 0.0);
            return (duration, keys);
        }
        StartMotion::Hop => {
            duration = duration.mul_f32(1.18);
            key(0.09, 0.0, 0.0, 0.065, -0.12);
            key(0.40, 0.0, 8.5, -0.055, 0.06);
            key(0.68, 0.0, 0.0, 0.065, -0.11);
            key(0.84, 0.0, 1.6, -0.02, 0.015);
        }
        StartMotion::Pulse => {
            key(0.16, 0.0, 0.0, -0.16, -0.16);
            key(0.52, 0.0, 0.0, 0.16, 0.16);
            key(0.79, 0.0, 0.0, -0.04, -0.04);
        }
        StartMotion::Swing => {
            for (t, angle) in [(0.19, -17.0), (0.46, 13.0), (0.68, -7.0), (0.85, 3.0)] {
                key(t, angle * direction * amount, 0.0, 0.0, 0.0);
            }
        }
        StartMotion::Flip => {
            key(0.44, 0.0, 0.0, -0.90 / amount, 0.055);
            key(0.81, 0.0, 0.0, 0.07, -0.04);
        }
        StartMotion::Auto | StartMotion::Off => unreachable!(),
    }
    key(1.0, 0.0, 0.0, 0.0, 0.0);
    (duration, keys)
}

pub fn play(layer: &ContainerVisual, bar: &Bar, motion: Motion, dpi: f32, open: Option<bool>) -> Result<()> {
    let (duration, keys) = sequence(bar, motion, dpi, open);
    let c = layer.Compositor()?;
    let ease = c.CreateCubicBezierEasingFunction(Vector2 { X: 0.32, Y: 0.0 }, Vector2 { X: 0.24, Y: 1.0 })?;
    let linear = c.CreateLinearEasingFunction()?;
    let spin = bar.start_button.effect(bar.start_icon) == StartMotion::Spin;
    for (i, name) in [h!("RotationAngleInDegrees"), h!("Offset.Y"), h!("Scale.X"), h!("Scale.Y")].into_iter().enumerate() {
        // Replace any interrupted transform, even when changing to another effect.
        if duration.is_zero() {
            put(layer, name, REST[i])?;
            continue;
        }
        let a = c.CreateScalarKeyFrameAnimation()?;
        for k in &keys {
            if spin && i == 0 && k.t < 0.82 {
                a.InsertKeyFrameWithEasingFunction(k.t, k.values[i], &linear)?;
            } else {
                a.InsertKeyFrameWithEasingFunction(k.t, k.values[i], &ease)?;
            }
        }
        a.SetDuration(span(duration))?;
        layer.StartAnimation(name, &a)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use smooth_core::config::StartIcon;

    #[test]
    #[ignore = "requires a Windows desktop compositor"]
    fn compositor_accepts_start_previews_and_interruptions() -> Result<()> {
        use windows::Win32::System::WinRT::*;
        unsafe { RoInitialize(RO_INIT_SINGLETHREADED)? };
        let options = DispatcherQueueOptions { dwSize: size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_STA };
        let _queue = unsafe { CreateDispatcherQueueController(options)? };
        let compositor = Compositor::new()?;
        let layer = compositor.CreateContainerVisual()?;
        let mut bar = Bar::default();
        for &effect in StartMotion::ALL {
            bar.start_button.motion = effect;
            for phase in [None, Some(true), Some(false), Some(true), Some(false)] {
                play(&layer, &bar, Motion::default(), 1.5, phase)?;
            }
        }
        play(&layer, &bar, Motion { reduced: true, ..Motion::default() }, 1.5, None)
    }

    #[test]
    fn speed_and_bar_edge_affect_the_gesture() {
        let mut bar = Bar::default();
        bar.start_button.motion = StartMotion::Hop;
        bar.start_button.speed = MotionSpeed::Snappy;
        let (fast, up) = sequence(&bar, Motion::default(), 1.5, None);
        bar.edge = Edge::Top;
        bar.start_button.speed = MotionSpeed::Relaxed;
        let (slow, down) = sequence(&bar, Motion::default(), 1.5, None);
        assert!(fast < slow);
        assert!(up[1].values[1] < 0.0 && down[1].values[1] == -up[1].values[1]);
    }

    #[test]
    fn start_sequences_finish_upright_and_respect_reduced_motion() {
        let mut bar = Bar::default();
        for &icon in StartIcon::ALL {
            bar.start_icon = icon;
            for &effect in StartMotion::ALL {
                bar.start_button.motion = effect;
                for &amount in StartAmount::ALL {
                    bar.start_button.amount = amount;
                    for open in [None, Some(true), Some(false)] {
                        let (time, keys) = sequence(&bar, Motion::default(), 1.5, open);
                        if effect == StartMotion::Off {
                            assert!(time.is_zero() && keys.is_empty());
                            continue;
                        }
                        assert!(keys.windows(2).all(|w| w[0].t < w[1].t));
                        assert!(keys.iter().all(|k| k.values[2] > 0.0 && k.values[3] > 0.0));
                        let end = keys.last().unwrap();
                        assert_eq!(end.t, 1.0);
                        assert_eq!(&end.values[1..], &REST[1..]);
                        let quarter = open == Some(true) && bar.start_button.effect(icon) == StartMotion::Turn;
                        assert_eq!(end.values[0] % 360.0, if quarter { 90.0 } else { 0.0 });
                        assert!(sequence(&bar, Motion { reduced: true, ..Motion::default() }, 1.5, open).1.is_empty());
                    }
                }
            }
        }
    }
}
