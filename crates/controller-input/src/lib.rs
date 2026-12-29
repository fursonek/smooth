//! UI-independent multi-touch & sensor input engine for Smooth Controller.
//!
//! Translates independent touch pointers, steering wheel gestures, vertical pedal
//! pressures, and accelerometer/gyroscope samples into sanitized `GamepadState`
//! snapshots without allocating on the steady-state hot path.

use controller_core::{
    btn, clamp_unit_signed, clamp_unit_unsigned, AxisSmoother, ControlTarget, DpadDirection, GamepadState, SensorCalibration, SteeringConfig, SteeringMode, StickConfig, TriggerConfig,
};

/// Active role held by a single hardware touch pointer ID.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PointerRole {
    Button(u16),
    TriggerLeft,
    TriggerRight,
    LeftStick { x: f32, y: f32 },
    RightStick { x: f32, y: f32 },
    Dpad { dir: DpadDirection },
    SteeringWheel { angle_deg: f32, prev_angle_rad: f32 },
    SteeringSlider { x: f32 },
    SteeringJoystick { x: f32 },
    BrakePedal { pressure: f32 },
    AccelPedal { pressure: f32 },
}

#[derive(Clone, Copy, Debug)]
struct ActivePointer {
    id: i32,
    role: PointerRole,
}

/// IMU sample from Android NDK sensors (or simulated test input).
#[derive(Clone, Copy, Debug, Default)]
pub struct ImuSample {
    /// Accelerometer m/s².
    pub accel_x: f32,
    pub accel_y: f32,
    pub accel_z: f32,
    /// Gyroscope rad/s.
    pub gyro_x: f32,
    pub gyro_y: f32,
    pub gyro_z: f32,
    pub dt_secs: f32,
}

/// Stateful real-time input processor supporting simultaneous multi-touch pointers.
///
/// Capacity is fixed to 16 simultaneous fingers (beyond standard phone hardware limits)
/// so active gameplay never triggers heap allocations.
pub struct InputEngine {
    pointers: [Option<ActivePointer>; 16],
    pub left_stick_cfg: StickConfig,
    pub right_stick_cfg: StickConfig,
    pub left_trigger_cfg: TriggerConfig,
    pub right_trigger_cfg: TriggerConfig,
    pub steering_cfg: SteeringConfig,
    pub calibration: SensorCalibration,
    steering_smoother: AxisSmoother,
    fused_roll_rad: f32,
    wheel_angle_deg: f32,
    focused: bool,
}

impl Default for InputEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl InputEngine {
    pub fn new() -> Self {
        Self {
            pointers: [None; 16],
            left_stick_cfg: StickConfig::default(),
            right_stick_cfg: StickConfig::default(),
            left_trigger_cfg: TriggerConfig::default(),
            right_trigger_cfg: TriggerConfig::default(),
            steering_cfg: SteeringConfig::default(),
            calibration: SensorCalibration::default(),
            steering_smoother: AxisSmoother::new(0.0),
            fused_roll_rad: 0.0,
            wheel_angle_deg: 0.0,
            focused: true,
        }
    }

    /// Loads tuning parameters from the active controller profile.
    pub fn apply_profile(&mut self, profile: &controller_profiles::ControllerProfile) {
        self.left_stick_cfg = profile.left_stick;
        self.right_stick_cfg = profile.right_stick;
        self.left_trigger_cfg = profile.left_trigger;
        self.right_trigger_cfg = profile.right_trigger;
        self.steering_cfg = profile.steering;
        self.calibration = profile.calibration;
    }

    pub fn set_steering_mode(&mut self, mode: SteeringMode) {
        if self.steering_cfg.mode != mode {
            self.steering_cfg.mode = mode;
            self.wheel_angle_deg = 0.0;
            self.steering_smoother.reset();
        }
    }

    /// Focus loss or app pause immediately clears all active touches and neutralizes axes.
    pub fn set_focused(&mut self, focused: bool) {
        self.focused = focused;
        if !focused {
            self.neutralize_all();
        }
    }

    pub fn neutralize_all(&mut self) {
        self.pointers = [None; 16];
        self.wheel_angle_deg = 0.0;
        self.steering_smoother.reset();
    }

    pub fn pointer_down(&mut self, id: i32, role: PointerRole) {
        if !self.focused {
            return;
        }
        if let Some(slot) = self.find_mut(id) {
            slot.role = role;
            return;
        }
        if let Some(empty) = self.pointers.iter_mut().find(|p| p.is_none()) {
            *empty = Some(ActivePointer { id, role });
        }
    }

    pub fn pointer_update(&mut self, id: i32, role: PointerRole) {
        if !self.focused {
            return;
        }
        if let Some(slot) = self.find_mut(id) {
            slot.role = role;
        }
    }

    /// Tracks rotary steering wheel drag from the wheel's center in normalized coords.
    pub fn update_wheel_touch(&mut self, id: i32, dx: f32, dy: f32) {
        if !self.focused {
            return;
        }
        let rad = dy.atan2(dx);
        let max = self.steering_cfg.max_angle_deg.max(15.0);
        if let Some(slot) = self.find_mut(id) {
            if let PointerRole::SteeringWheel { ref mut angle_deg, ref mut prev_angle_rad } = slot.role {
                let mut delta = rad - *prev_angle_rad;
                while delta > std::f32::consts::PI {
                    delta -= std::f32::consts::TAU;
                }
                while delta < -std::f32::consts::PI {
                    delta += std::f32::consts::TAU;
                }
                *angle_deg = (*angle_deg + delta.to_degrees()).clamp(-max, max);
                *prev_angle_rad = rad;
                self.wheel_angle_deg = *angle_deg;
                return;
            }
        }
        self.pointer_down(id, PointerRole::SteeringWheel { angle_deg: self.wheel_angle_deg, prev_angle_rad: rad });
    }

    pub fn pointer_up(&mut self, id: i32) {
        for slot in &mut self.pointers {
            if slot.is_some_and(|p| p.id == id) {
                *slot = None;
            }
        }
    }

    /// Computes vertical pedal pressure `[0.0, 1.0]` from touch Y inside a pedal (`0` top, `1` bottom).
    #[inline]
    pub fn pedal_pressure_from_y(norm_y: f32) -> f32 {
        // Bottom = 0% light touch; pushing upward increases pressure smoothly to 100% at top.
        clamp_unit_unsigned(1.0 - norm_y)
    }

    /// Calibrates tilt steering neutral point from current accelerometer gravity vector.
    pub fn calibrate_tilt(&mut self, accel_x: f32, accel_y: f32, accel_z: f32) {
        self.calibration.calibrate_from_gravity(accel_x, accel_y, accel_z);
        self.fused_roll_rad = self.calibration.neutral_roll_rad;
        self.steering_smoother.reset();
    }

    /// Feeds an IMU sample using a complementary filter combining gyroscope integration
    /// with accelerometer tilt to suppress both drift and vibration noise.
    pub fn update_imu(&mut self, sample: ImuSample) {
        if !self.focused || self.steering_cfg.mode != SteeringMode::TiltGyro {
            return;
        }
        let dt = sample.dt_secs.clamp(0.0, 0.1);
        let accel_mag = (sample.accel_x * sample.accel_x + sample.accel_y * sample.accel_y + sample.accel_z * sample.accel_z).sqrt();
        let stationary = (accel_mag - 9.81).abs() < 0.6 && sample.gyro_z.abs() < 0.08;
        self.calibration.update_drift(sample.gyro_z, stationary);

        let accel_roll = sample.accel_y.atan2(sample.accel_z);
        let gyro_rate = self.calibration.compensate_gyro_z(sample.gyro_z);
        // Complementary filter: 96% gyro integration + 4% accelerometer anchor.
        self.fused_roll_rad = 0.96 * (self.fused_roll_rad + gyro_rate * dt) + 0.04 * accel_roll;
    }

    /// Produces the current sanitized `GamepadState` snapshot, advancing smoothing & auto-center.
    pub fn sample_state(&mut self, dt_secs: f32, driving_mode: bool) -> GamepadState {
        if !self.focused {
            return GamepadState::neutral();
        }
        let mut out = GamepadState::neutral();
        let mut lx = 0.0f32;
        let mut ly = 0.0f32;
        let mut rx = 0.0f32;
        let mut ry = 0.0f32;
        let mut lt = 0.0f32;
        let mut rt = 0.0f32;
        let mut wheel_held = false;
        let mut slider_x = None;
        let mut joy_steer_x = None;

        for p in self.pointers.iter().flatten() {
            match p.role {
                PointerRole::Button(mask) => out.set_button(mask, true),
                PointerRole::TriggerLeft => lt = lt.max(1.0),
                PointerRole::TriggerRight => rt = rt.max(1.0),
                PointerRole::LeftStick { x, y } => {
                    lx = x;
                    ly = y;
                }
                PointerRole::RightStick { x, y } => {
                    rx = x;
                    ry = y;
                }
                PointerRole::Dpad { dir } => {
                    out.buttons |= dir.to_mask();
                }
                PointerRole::SteeringWheel { angle_deg, .. } => {
                    wheel_held = true;
                    self.wheel_angle_deg = angle_deg;
                }
                PointerRole::SteeringSlider { x } => slider_x = Some(x),
                PointerRole::SteeringJoystick { x } => joy_steer_x = Some(x),
                PointerRole::BrakePedal { pressure } => lt = lt.max(pressure),
                PointerRole::AccelPedal { pressure } => rt = rt.max(pressure),
            }
        }

        if driving_mode {
            let steer_x = match self.steering_cfg.mode {
                SteeringMode::Wheel => {
                    if wheel_held {
                        let target = self.steering_cfg.angle_to_axis(self.wheel_angle_deg);
                        self.steering_smoother.update(target, self.steering_cfg.smoothing)
                    } else {
                        let returned = self.steering_smoother.return_to_center(self.steering_cfg.return_speed_per_sec, dt_secs);
                        self.wheel_angle_deg = returned * self.steering_cfg.max_angle_deg;
                        returned
                    }
                }
                SteeringMode::TiltGyro => {
                    let rel_deg = (self.fused_roll_rad - self.calibration.neutral_roll_rad).to_degrees();
                    let target = self.steering_cfg.tilt_to_axis(rel_deg);
                    self.steering_smoother.update(target, self.steering_cfg.smoothing)
                }
                SteeringMode::TouchSlider => match slider_x {
                    Some(x) => self.steering_smoother.update(self.steering_cfg.process_normalized(x), self.steering_cfg.smoothing),
                    None => self.steering_smoother.return_to_center(self.steering_cfg.return_speed_per_sec, dt_secs),
                },
                SteeringMode::Joystick => match joy_steer_x {
                    Some(x) => self.steering_smoother.update(self.steering_cfg.process_normalized(x), self.steering_cfg.smoothing),
                    None => self.steering_smoother.return_to_center(self.steering_cfg.return_speed_per_sec, dt_secs),
                },
            };
            out.left_x = clamp_unit_signed(steer_x);
            out.left_y = 0.0;
        } else {
            let (plx, ply) = self.left_stick_cfg.process(lx, ly);
            out.left_x = plx;
            out.left_y = ply;
        }

        let (prx, pry) = self.right_stick_cfg.process(rx, ry);
        out.right_x = prx;
        out.right_y = pry;
        out.left_trigger = self.left_trigger_cfg.process(lt);
        out.right_trigger = self.right_trigger_cfg.process(rt);
        out.sanitize();
        out
    }

    pub const fn wheel_angle_deg(&self) -> f32 {
        self.wheel_angle_deg
    }

    pub fn active_pointer_count(&self) -> usize {
        self.pointers.iter().filter(|p| p.is_some()).count()
    }

    /// Maps a `ControlTarget` button click to a pointer role helper.
    pub fn role_for_target(target: ControlTarget) -> Option<PointerRole> {
        if let Some(mask) = target.button_mask() {
            return Some(PointerRole::Button(mask));
        }
        match target {
            ControlTarget::TriggerLeft => Some(PointerRole::TriggerLeft),
            ControlTarget::TriggerRight => Some(PointerRole::TriggerRight),
            ControlTarget::PedalBrake => Some(PointerRole::BrakePedal { pressure: 0.0 }),
            ControlTarget::PedalAccel => Some(PointerRole::AccelPedal { pressure: 0.0 }),
            ControlTarget::DpadUp => Some(PointerRole::Button(btn::DPAD_UP)),
            _ => None,
        }
    }

    fn find_mut(&mut self, id: i32) -> Option<&mut ActivePointer> {
        self.pointers.iter_mut().filter_map(|p| p.as_mut()).find(|p| p.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simultaneous_pedals_and_steering_wheel() {
        let mut eng = InputEngine::new();
        eng.steering_cfg.smoothing = 0.0;
        eng.steering_cfg.deadzone = 0.0;
        eng.steering_cfg.curve = controller_core::ResponseCurve::Linear;
        eng.steering_cfg.max_angle_deg = 180.0;
        eng.left_trigger_cfg.deadzone = 0.0;
        eng.left_trigger_cfg.outer_deadzone = 1.0;
        eng.right_trigger_cfg.deadzone = 0.0;
        eng.right_trigger_cfg.outer_deadzone = 1.0;

        // Finger 1 holds brake at 60%, finger 2 holds accel at 80%, finger 3 holds A, finger 4 turns wheel.
        eng.pointer_down(1, PointerRole::BrakePedal { pressure: 0.6 });
        eng.pointer_down(2, PointerRole::AccelPedal { pressure: 0.8 });
        eng.pointer_down(3, PointerRole::Button(btn::A));
        eng.pointer_down(4, PointerRole::SteeringWheel { angle_deg: 90.0, prev_angle_rad: 0.0 });

        let st = eng.sample_state(0.016, true);
        assert!(st.is_pressed(btn::A));
        assert!((st.left_trigger - 0.6).abs() < 1e-3);
        assert!((st.right_trigger - 0.8).abs() < 1e-3);
        assert!((st.left_x - 0.5).abs() < 1e-3);

        // Release brake -> immediately zero while accel stays 0.8
        eng.pointer_up(1);
        let st2 = eng.sample_state(0.016, true);
        assert_eq!(st2.left_trigger, 0.0);
        assert!((st2.right_trigger - 0.8).abs() < 1e-3);

        // Focus loss -> everything neutralized immediately
        eng.set_focused(false);
        assert!(eng.sample_state(0.016, true).is_neutral());
    }

    #[test]
    fn tilt_calibration_and_imu_fusion() {
        let mut eng = InputEngine::new();
        eng.set_steering_mode(SteeringMode::TiltGyro);
        eng.steering_cfg.smoothing = 0.0;
        eng.steering_cfg.deadzone = 0.0;
        eng.steering_cfg.curve = controller_core::ResponseCurve::Linear;
        eng.steering_cfg.tilt_max_deg = 30.0;

        // Flat level calibration
        eng.calibrate_tilt(0.0, 0.0, 9.81);
        assert!(eng.calibration.calibrated);
        let neutral = eng.sample_state(0.016, true);
        assert_eq!(neutral.left_x, 0.0);

        // Tilt phone ~30 deg
        let roll = 30.0f32.to_radians();
        for _ in 0..30 {
            eng.update_imu(ImuSample { accel_x: 0.0, accel_y: 9.81 * roll.sin(), accel_z: 9.81 * roll.cos(), gyro_x: 0.0, gyro_y: 0.0, gyro_z: 0.0, dt_secs: 0.016 });
        }
        let tilted = eng.sample_state(0.016, true);
        assert!(tilted.left_x > 0.5);
    }

    #[test]
    fn wheel_returns_to_center_on_release() {
        let mut eng = InputEngine::new();
        eng.steering_cfg.smoothing = 0.0;
        eng.steering_cfg.deadzone = 0.0;
        eng.steering_cfg.curve = controller_core::ResponseCurve::Linear;
        eng.steering_cfg.return_speed_per_sec = 5.0;
        eng.pointer_down(1, PointerRole::SteeringWheel { angle_deg: 270.0, prev_angle_rad: 0.0 });
        let s1 = eng.sample_state(0.016, true);
        assert!((s1.left_x - 1.0).abs() < 1e-3);
        eng.pointer_up(1);
        let s2 = eng.sample_state(0.25, true);
        assert_eq!(s2.left_x, 0.0);
    }
}
