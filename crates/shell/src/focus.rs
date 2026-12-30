//! Separate focus and break sessions, plus the motion of the two minute drums.
use crate::{
    app::{file, App, Tick},
    state::{State, Timer, What},
    views::topic,
};
use smooth_core::store::{self, KeptTimer};
use smooth_platform::util;
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct SphereDial {
    pub angle_offset: f32,
    pub spin_vel: f32,
    pub active_glow: f32,
    pub shown_progress: Option<f32>,
    pub wheel_rem: i32,
    pub wave_phase: f32,
    pub wave_boost: f32,
    pub wave_slosh: f32,
    pub slosh_vel: f32,
    pub delta_secs: i64,
    pub delta_until: Option<Instant>,
    pub drag: Option<SphereDrag>,
}
pub struct SphereDrag {
    pub cx: f32,
    pub cy: f32,
    pub last_angle: f32,
    pub accum_rad: f32,
    pub when: Instant,
    pub speed: f32,
    pub moved: bool,
}

#[derive(Default)]
pub struct Study {
    pub timer: Option<Timer>,
    /// Which phase finished. A reminder stays until explicitly handled.
    pub done: Option<bool>,
    pub picker: bool,
    pub entry: Option<Entry>,
    repeat: Option<i64>,
    pub offsets: [f32; 3],
    pub wheel: [i32; 3],
    streak: u8,
    last_turn: Option<(Drum, i32, Instant)>,
    pub drag: Option<Drag>,
    pub sphere: SphereDial,
    last_click: Option<Instant>,
    frame: Option<Instant>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drum {
    Rest,
    Minute,
    Hour,
}
impl Drum {
    pub fn work(self) -> bool {
        self != Drum::Rest
    }
    pub fn unit(self) -> i64 {
        if self == Drum::Hour {
            60
        } else {
            1
        }
    }
}
pub struct Entry {
    pub drum: Drum,
    pub digits: String,
    pub selected: bool,
}
pub struct Drag {
    pub pitch: f32,
    pub y: f32,
    pub start: f32,
    pub last: f32,
    pub when: Instant,
    pub speed: f32,
    pub moved: bool,
}
pub fn limit(work: bool) -> i64 {
    if work {
        240
    } else {
        60
    }
}
pub fn minutes(st: &State, work: bool) -> i64 {
    if work {
        st.cfg.home.focus_minutes
    } else if st.cfg.home.break_minutes > 0 {
        st.cfg.home.break_minutes
    } else {
        5
    }
}

impl App {
    pub fn edit_drum(&mut self, drum: Drum) {
        self.commit_drum();
        self.set_field(None);
        self.show_focus(None);
        let n = minutes(&self.st, drum.work());
        let n = match drum {
            Drum::Hour => n / 60,
            Drum::Minute => n % 60,
            Drum::Rest => n,
        };
        self.st.study.offsets = [0.0; 3];
        self.st.study.last_turn = None;
        self.st.study.entry = Some(Entry { drum, digits: format!("{n:02}"), selected: true });
        self.dirty |= topic::TIMER;
    }
    pub fn commit_drum(&mut self) {
        let Some(e) = self.st.study.entry.take() else { return };
        self.dirty |= topic::TIMER;
        if e.selected {
            return;
        }
        let Ok(n) = e.digits.parse::<i64>() else { return };
        let old = minutes(&self.st, e.drum.work());
        let value = match e.drum {
            Drum::Hour => n * 60 + old % 60,
            Drum::Minute => old / 60 * 60 + n,
            Drum::Rest => n,
        };
        self.dial_value(e.drum.work(), value);
    }
    pub fn picker(&mut self, open: bool) {
        self.commit_drum();
        self.st.study.picker = open;
        self.set_field(None);
        self.dirty |= topic::TIMER | topic::VIEW;
    }
    pub fn start_study(&mut self, work: bool) {
        let duration = if work && self.st.study.done == Some(true) { self.st.study.repeat.unwrap_or_else(|| minutes(&self.st, true)) } else { minutes(&self.st, work) };
        self.begin_session(work, duration);
    }
    pub fn begin_session(&mut self, work: bool, duration: i64) {
        let total = duration * 60;
        self.st.study = Study { timer: Some(Timer { total, ends: Instant::now() + Duration::from_secs(total as u64), paused: None, focus: work }), ..Study::default() };
        if matches!(self.panel(), Some(What::Home | What::Start | What::Quick(_))) {
            self.close(true);
        }
        self.study_changed();
    }
    pub fn stop_study(&mut self) {
        self.st.study = Study::default();
        if matches!(self.panel(), Some(What::StudyDial)) {
            self.close(true);
        }
        self.study_changed();
    }
    pub fn pause_study(&mut self) {
        if let Some(t) = &mut self.st.study.timer {
            if let Some(left) = t.paused.take() {
                t.ends = Instant::now() + left;
            } else {
                t.paused = Some(t.left());
            }
            self.save_study();
            self.cancel(Tick::Second);
        }
    }
    pub fn finish_study(&mut self) {
        let Some(t) = self.st.study.timer.take() else { return };
        self.st.study = Study { done: Some(t.focus), repeat: Some(t.total / 60), ..Study::default() };
        if matches!(self.panel(), Some(What::StudyDial)) {
            self.close(true);
        }
        self.study_changed();
        crate::uia::announce(self, smooth_core::i18n::tr(if t.focus { "Focus complete" } else { "Time to study again" }));
        if !self.st.cfg.alerts.do_not_disturb {
            unsafe {
                let _ = windows::Win32::System::Diagnostics::Debug::MessageBeep(windows::Win32::UI::WindowsAndMessaging::MB_ICONASTERISK);
            }
        }
    }
    fn save_study(&mut self) {
        self.dirty |= topic::TIMER | topic::PILL | topic::VIEW;
        let s = &self.st.study;
        let record = s.timer.as_ref().map(|t| KeptTimer { total: t.total, left: t.left().as_millis() as i64, at: util::now(), paused: t.paused.is_some(), focus: t.focus });
        let _ = store::save(&file("study.json"), &(record, s.done));
    }
    fn study_changed(&mut self) {
        self.cancel(Tick::Second);
        self.cancel(Tick::Dial);
        self.save_study();
    }
    pub fn restore_study(&mut self) {
        let (record, done): (Option<KeptTimer>, Option<bool>) = store::load(&file("study.json"));
        self.st.study.done = done;
        if let Some(t) = record.filter(|t| (1..=14400).contains(&t.total)) {
            if let Some(ms) = t.now(util::now()) {
                let left = Duration::from_millis(ms.min(t.total * 1000) as u64);
                self.st.study.timer = Some(Timer { total: t.total, ends: Instant::now() + left, paused: t.paused.then_some(left), focus: t.focus });
            } else {
                self.st.study.done = Some(t.focus);
            }
        } else if self.st.timer.as_ref().is_some_and(|t| t.focus) {
            self.st.study.timer = self.st.timer.take();
            self.study_changed();
        }
    }

    fn dial_value(&mut self, work: bool, value: i64) -> i64 {
        let old = minutes(&self.st, work);
        let value = value.clamp(1, limit(work));
        if value == old {
            return value;
        }
        let h = &mut self.st.cfg.home;
        if work {
            h.focus_minutes = value;
        } else {
            h.break_minutes = value;
        }
        self.unsaved.config = true;
        self.later(Tick::Save, 650);
        self.dirty |= topic::TIMER;
        if self.st.cfg.home.dial_sound && !self.st.cfg.alerts.do_not_disturb && self.st.study.last_click.is_none_or(|at| at.elapsed().as_millis() >= 36) {
            self.st.study.last_click = Some(Instant::now());
            click();
        }
        value
    }
    pub fn turn(&mut self, drum: Drum, delta: i32) {
        self.commit_drum();
        let s = &mut self.st.study;
        let rem = &mut s.wheel[drum as usize];
        if rem.signum() != delta.signum() {
            *rem = 0;
        }
        *rem += delta;
        let steps = *rem / 120;
        *rem %= 120;
        if steps == 0 {
            return;
        }
        let now = Instant::now();
        let dir = steps.signum();
        let dt = s.last_turn.filter(|(d, sign, _)| *d == drum && *sign == dir).map_or(1000, |(_, _, t)| now.duration_since(t).as_millis());
        s.last_turn = Some((drum, dir, now));
        s.streak = if dt < 105 { s.streak.saturating_add(1) } else { 0 };
        let gain = match s.streak {
            _ if drum == Drum::Hour => 1,
            0 | 1 => 1,
            2..=3 => 2,
            _ if dt < 62 && drum == Drum::Minute => 10,
            _ => 5,
        };
        self.step_dial(drum, steps as i64 * gain);
    }
    pub fn step_dial(&mut self, drum: Drum, steps: i64) {
        let old = minutes(&self.st, drum.work());
        let target = if drum == Drum::Hour { (old / 60 + steps).clamp(0, 4) * 60 + old % 60 } else { old + steps };
        let new = self.dial_value(drum.work(), target);
        let offset = &mut self.st.study.offsets[drum as usize];
        let distance = if drum == Drum::Hour { old / 60 - new / 60 } else { old - new };
        *offset = (*offset + distance as f32).clamp(-7.0, 7.0);
        self.settle_dial();
    }
    pub fn drag_dial(&mut self, drum: Drum, y: f32) {
        let Some(d) = &mut self.st.study.drag else { return };
        if !d.moved && (d.y - y).abs() < 3.0 {
            return;
        }
        d.moved = true;
        let now = Instant::now();
        let dt = now.duration_since(d.when).as_secs_f32().max(0.005);
        let dy = (d.last - y) / d.pitch;
        d.speed = 0.42 * d.speed + 0.58 * dy / dt;
        d.last = y;
        d.when = now;
        let unit = drum.unit() as f32;
        let gain = if drum == Drum::Hour { 1.0 } else { 1.0 + ((d.speed.abs() - 13.0) / 30.0).clamp(0.0, 2.0) };
        d.start = (d.start + dy * gain * unit).clamp(1.0, limit(drum.work()) as f32);
        let v = d.start;
        let old = minutes(&self.st, drum.work());
        let new = if drum == Drum::Hour {
            if v >= 240.0 {
                240
            } else {
                (old / 60 + ((v - old as f32) / 60.0).round() as i64).clamp(0, 4) * 60 + old % 60
            }
        } else {
            v.round() as i64
        };
        let new = self.dial_value(drum.work(), new);
        self.st.study.offsets[drum as usize] = ((v - new as f32) / unit).clamp(-0.5, 0.5);
        self.dirty |= topic::TIMER;
    }
    pub fn release_dial(&mut self, drum: Drum, row: i64, small: bool) {
        let Some(d) = self.st.study.drag.take() else { return };
        if !d.moved && (small || row == 0) {
            if small {
                self.picker(true);
            }
            self.edit_drum(drum);
            return;
        }
        let step = if !d.moved {
            row
        } else if !self.motion.reduced && d.when.elapsed().as_millis() < 75 && drum != Drum::Hour {
            (d.speed * 0.13).round().clamp(-10.0, 10.0) as i64
        } else {
            0
        };
        self.step_dial(drum, step);
    }
    pub fn settle_dial(&mut self) {
        self.st.study.frame = Some(Instant::now());
        self.after(Tick::Dial, 10);
    }
    pub fn open_sphere(&mut self) {
        let sp = &mut self.st.study.sphere;
        sp.shown_progress = None;
        sp.delta_secs = 0;
        sp.delta_until = None;
        sp.active_glow = 0.0;
        sp.spin_vel = 0.0;
        self.settle_dial();
    }
    pub fn sphere_begin(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let angle = (y - cy).atan2(x - cx);
        self.st.study.sphere.spin_vel = 0.0;
        self.st.study.sphere.drag = Some(SphereDrag { cx, cy, last_angle: angle, accum_rad: 0.0, when: Instant::now(), speed: 0.0, moved: false });
        self.settle_dial();
    }
    pub fn sphere_drag(&mut self, x: f32, y: f32) {
        let (dtheta, steps, speed) = {
            let Some(d) = &mut self.st.study.sphere.drag else { return };
            let (dx, dy) = (x - d.cx, y - d.cy);
            if dx.hypot(dy) < 10.0 {
                return;
            }
            let angle = dy.atan2(dx);
            let mut delta = angular_delta(angle, d.last_angle);
            if delta.abs() > 1.2 {
                delta = 0.0;
            }
            d.last_angle = angle;
            let now = Instant::now();
            let dt = now.duration_since(d.when).as_secs_f32().max(0.005);
            d.speed = 0.42 * d.speed + 0.58 * (delta / dt);
            d.when = now;
            d.accum_rad += delta;
            if !d.moved && d.accum_rad.abs() >= 0.03 {
                d.moved = true;
            }
            let detent = std::f32::consts::TAU / 60.0;
            let steps = (d.accum_rad / detent).trunc() as i64;
            if steps != 0 {
                d.accum_rad -= steps as f32 * detent;
            }
            (delta, steps, d.speed)
        };
        if dtheta != 0.0 {
            let sp = &mut self.st.study.sphere;
            sp.angle_offset = (sp.angle_offset + dtheta) % std::f32::consts::TAU;
            sp.active_glow = 1.0;
            sp.wave_boost = (sp.wave_boost + dtheta.abs() * 1.6).min(1.0);
            sp.wave_slosh = (sp.wave_slosh + dtheta * 0.7 + speed.clamp(-6.0, 6.0) * 0.015).clamp(-0.35, 0.35);
            self.dirty |= topic::TIMER;
        }
        if steps != 0 {
            let gain = if steps.abs() >= 2 { 2 } else { 1 };
            self.sphere_step(steps * gain);
        }
    }
    pub fn sphere_end(&mut self) {
        let Some(d) = self.st.study.sphere.drag.take() else { return };
        if d.moved && !self.motion.reduced && d.when.elapsed().as_millis() < 85 {
            self.st.study.sphere.spin_vel = d.speed.clamp(-8.0, 8.0) * 0.38;
            let extra = (d.speed * 0.42).round().clamp(-5.0, 5.0) as i64;
            if extra != 0 {
                self.sphere_step(extra);
            }
        }
        self.settle_dial();
    }
    pub fn sphere_turn(&mut self, delta: i32) {
        let rem = &mut self.st.study.sphere.wheel_rem;
        if rem.signum() != delta.signum() {
            *rem = 0;
        }
        *rem += delta;
        let steps = *rem / 120;
        *rem %= 120;
        if steps == 0 {
            return;
        }
        let sp = &mut self.st.study.sphere;
        let step_rad = steps as f32 * (std::f32::consts::TAU / 60.0);
        sp.angle_offset = (sp.angle_offset + step_rad) % std::f32::consts::TAU;
        sp.spin_vel = (sp.spin_vel + step_rad * 5.0).clamp(-6.0, 6.0);
        sp.active_glow = 1.0;
        sp.wave_slosh = (sp.wave_slosh + steps.signum() as f32 * 0.14).clamp(-0.35, 0.35);
        self.sphere_step(steps as i64);
        self.settle_dial();
    }
    pub fn sphere_step(&mut self, steps: i64) {
        let base = self.st.cfg.home.focus_dial_step.clamp(15, 300);
        self.nudge_study_time(steps * base);
    }
    pub fn nudge_study_time(&mut self, secs: i64) {
        let Some(t) = &mut self.st.study.timer else { return };
        let focus = t.focus;
        let max_secs = limit(focus) * 60;
        let diff = apply_unified_study_delta(t, secs, max_secs);
        if diff == 0 {
            return;
        }
        let synced_mins = ((t.total as f32) / 60.0).round().clamp(1.0, limit(focus) as f32) as i64;
        let cfg_mins = minutes(&self.st, focus);
        if synced_mins != cfg_mins {
            if focus {
                self.st.cfg.home.focus_minutes = synced_mins;
            } else {
                self.st.cfg.home.break_minutes = synced_mins;
            }
            self.unsaved.config = true;
            self.later(Tick::Save, 650);
        }
        self.record_sphere_delta(diff);
        self.save_study();
        self.cancel(Tick::Second);
    }
    fn record_sphere_delta(&mut self, diff: i64) {
        let now = Instant::now();
        let sp = &mut self.st.study.sphere;
        if sp.delta_until.is_none_or(|t| t <= now) {
            sp.delta_secs = 0;
        }
        sp.delta_secs += diff;
        sp.delta_until = Some(now + Duration::from_millis(1400));
        sp.active_glow = 1.0;
        sp.wave_boost = (sp.wave_boost + 0.45).min(1.0);
        if self.st.cfg.home.dial_sound && !self.st.cfg.alerts.do_not_disturb && self.st.study.last_click.is_none_or(|at| at.elapsed().as_millis() >= 36) {
            self.st.study.last_click = Some(now);
            click();
        }
    }
    pub fn dial_frame(&mut self) {
        let sphere_open = matches!(self.panel(), Some(What::StudyDial)) && self.st.study.timer.is_some();
        let wave_on = sphere_open && self.st.cfg.home.focus_dial_wave && !self.motion.reduced && !self.st.saving();
        let running = self.st.study.timer.as_ref().is_some_and(|t| t.paused.is_none());
        let s = &mut self.st.study;
        let now = Instant::now();
        let dt = s.frame.replace(now).map_or(0.016, |t| now.duration_since(t).as_secs_f32()).min(0.05);
        let mut fast = false;
        for v in &mut s.offsets {
            if s.drag.is_some() {
                continue;
            }
            *v *= (-18.0 * dt).exp();
            if self.motion.reduced || v.abs() < 0.012 {
                *v = 0.0;
            } else {
                fast = true;
            }
        }
        let sp = &mut s.sphere;
        let target_progress = s.timer.as_ref().map(|t| (t.left().as_secs_f32() / t.total.max(1) as f32).clamp(0.0, 1.0));
        if let Some(target) = target_progress {
            let cur = sp.shown_progress.get_or_insert(target);
            let diff = target - *cur;
            if self.motion.reduced || diff.abs() < 0.0008 {
                *cur = target;
            } else {
                *cur += diff * (1.0 - (-22.0 * dt).exp());
                fast = true;
            }
        } else {
            sp.shown_progress = None;
        }
        if sp.drag.is_none() {
            if sp.spin_vel.abs() > 0.005 {
                sp.angle_offset = (sp.angle_offset + sp.spin_vel * dt) % std::f32::consts::TAU;
                sp.spin_vel *= (-7.5 * dt).exp();
                fast = true;
            } else {
                sp.spin_vel = 0.0;
            }
            if sp.active_glow > 0.0 {
                sp.active_glow = (sp.active_glow - dt * 2.2).max(0.0);
                if sp.active_glow > 0.01 {
                    fast = true;
                }
            }
        }
        if sp.drag.is_some() {
            fast = true;
        }
        // Underdamped harmonic spring on liquid slosh so spins ripple & settle naturally.
        if sp.wave_slosh.abs() > 0.002 || sp.slosh_vel.abs() > 0.002 {
            let accel = -38.0 * sp.wave_slosh - 5.2 * sp.slosh_vel;
            sp.slosh_vel += accel * dt;
            sp.wave_slosh = (sp.wave_slosh + sp.slosh_vel * dt).clamp(-0.4, 0.4);
            fast = true;
        } else {
            sp.wave_slosh = 0.0;
            sp.slosh_vel = 0.0;
        }
        if sp.wave_boost > 0.0 {
            sp.wave_boost *= (-2.8 * dt).exp();
            if sp.wave_boost < 0.01 {
                sp.wave_boost = 0.0;
            } else {
                fast = true;
            }
        }
        if sp.delta_until.is_some_and(|until| now >= until) {
            sp.delta_secs = 0;
            sp.delta_until = None;
        }
        if wave_on || fast {
            sp.wave_phase = (sp.wave_phase + dt * (2.2 + 3.8 * sp.wave_boost)) % (std::f32::consts::TAU * 16.0);
        }
        self.dirty |= topic::TIMER;
        if fast || (sphere_open && (wave_on || (running && !self.motion.reduced && !self.st.saving()))) {
            self.after(Tick::Dial, 16);
        }
    }
}

// A short damped mechanical click. WinMM reads the same immutable buffer for every detent.
fn click() {
    use std::sync::OnceLock;
    #[link(name = "winmm")]
    extern "system" {
        fn PlaySoundW(data: *const u8, module: usize, flags: u32) -> i32;
    }
    static WAV: OnceLock<Vec<u8>> = OnceLock::new();
    let data = WAV.get_or_init(|| {
        let mut b = b"RIFF".to_vec();
        b.extend(1636u32.to_le_bytes());
        b.extend(b"WAVEfmt ");
        for n in [16u32, 0x10001, 32000, 64000, 0x100002] {
            b.extend(n.to_le_bytes());
        }
        b.extend(b"data");
        b.extend(1600u32.to_le_bytes());
        let mut noise = 41u32;
        for i in 0..800 {
            noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
            let x = i as f32;
            let y = (0.65 * (0.41 * x).sin() + 0.25 * (0.9 * x).sin() + 0.22 * (noise as i32 as f32 / i32::MAX as f32)) * (-x / 104.0).exp();
            b.extend(((6500.0 * y) as i16).to_le_bytes());
        }
        b
    });
    unsafe {
        PlaySoundW(data.as_ptr(), 0, 0x0007);
    }
}

fn angular_delta(angle: f32, last_angle: f32) -> f32 {
    (angle - last_angle + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

fn apply_unified_study_delta(t: &mut Timer, delta_secs: i64, max_secs: i64) -> i64 {
    let max_secs = max_secs.max(10);
    let old_left = t.left().as_secs_f32().round() as i64;
    let new_left = (old_left + delta_secs).clamp(10, max_secs);
    let diff = new_left - old_left;
    if diff == 0 {
        return 0;
    }
    if t.paused.is_some() {
        t.paused = Some(Duration::from_secs(new_left as u64));
    } else {
        t.ends = Instant::now() + Duration::from_secs(new_left as u64);
    }
    t.total = (t.total + diff).clamp(new_left, max_secs);
    diff
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angular_delta_wraps_cleanly_across_pi() {
        let cw = angular_delta(-std::f32::consts::PI + 0.15, std::f32::consts::PI - 0.15);
        assert!((cw - 0.30).abs() < 1e-4, "expected +0.30 clockwise, got {cw}");
        let ccw = angular_delta(std::f32::consts::PI - 0.15, -std::f32::consts::PI + 0.15);
        assert!((ccw + 0.30).abs() < 1e-4, "expected -0.30 counter-clockwise, got {ccw}");
    }

    #[test]
    fn unified_study_delta_adjusts_remaining_and_session_total_together() {
        let mut t = Timer::new(600, true);
        t.paused = Some(Duration::from_secs(480));
        assert_eq!(apply_unified_study_delta(&mut t, 120, 14_400), 120);
        assert_eq!(t.left().as_secs(), 600);
        assert_eq!(t.total, 720);
        assert_eq!(apply_unified_study_delta(&mut t, -300, 14_400), -300);
        assert_eq!(t.left().as_secs(), 300);
        assert_eq!(t.total, 420);
        apply_unified_study_delta(&mut t, -2000, 14_400);
        assert_eq!(t.left().as_secs(), 10);
        assert!(t.total >= 10);
    }
}
