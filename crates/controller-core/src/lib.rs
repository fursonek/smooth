//! Platform-independent gamepad state, normalization, deadzones, response curves,
//! calibration, input mapping, and steering math for Smooth Controller.
//!
//! This crate intentionally has zero OS, UI, or networking dependencies.

use serde::{Deserialize, Serialize};

/// XInput-compatible digital button bitmask.
pub mod btn {
    pub const DPAD_UP: u16 = 0x0001;
    pub const DPAD_DOWN: u16 = 0x0002;
    pub const DPAD_LEFT: u16 = 0x0004;
    pub const DPAD_RIGHT: u16 = 0x0008;
    pub const MENU: u16 = 0x0010; // Start
    pub const VIEW: u16 = 0x0020; // Back
    pub const L3: u16 = 0x0040; // Left thumb click
    pub const R3: u16 = 0x0080; // Right thumb click
    pub const LB: u16 = 0x0100; // Left bumper
    pub const RB: u16 = 0x0200; // Right bumper
    pub const GUIDE: u16 = 0x0400; // Xbox guide button
    pub const A: u16 = 0x1000;
    pub const B: u16 = 0x2000;
    pub const X: u16 = 0x4000;
    pub const Y: u16 = 0x8000;

    pub const ALL_MASK: u16 = DPAD_UP | DPAD_DOWN | DPAD_LEFT | DPAD_RIGHT | MENU | VIEW | L3 | R3 | LB | RB | GUIDE | A | B | X | Y;
}

/// Complete normalized snapshot of an Xbox-compatible gamepad.
///
/// Axes are in `[-1.0, 1.0]` with `+Y` pointing **up** (matching XInput).
/// Triggers are in `[0.0, 1.0]`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GamepadState {
    pub buttons: u16,
    pub left_x: f32,
    pub left_y: f32,
    pub right_x: f32,
    pub right_y: f32,
    pub left_trigger: f32,
    pub right_trigger: f32,
}

impl Default for GamepadState {
    fn default() -> Self {
        Self::neutral()
    }
}

/// Raw quantized Xbox 360 / XInput values ready for wire encoding or driver submission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RawGamepadState {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub left_x: i16,
    pub left_y: i16,
    pub right_x: i16,
    pub right_y: i16,
}

impl GamepadState {
    /// Returns a fully neutralized gamepad state (no buttons pressed, sticks centered, triggers zero).
    #[inline]
    pub const fn neutral() -> Self {
        Self { buttons: 0, left_x: 0.0, left_y: 0.0, right_x: 0.0, right_y: 0.0, left_trigger: 0.0, right_trigger: 0.0 }
    }

    /// Returns `true` if all buttons, axes, and triggers are at rest.
    #[inline]
    pub fn is_neutral(&self) -> bool {
        (self.buttons & btn::ALL_MASK) == 0
            && self.left_x.abs() < 1e-4
            && self.left_y.abs() < 1e-4
            && self.right_x.abs() < 1e-4
            && self.right_y.abs() < 1e-4
            && self.left_trigger < 1e-4
            && self.right_trigger < 1e-4
    }

    #[inline]
    pub fn set_button(&mut self, mask: u16, pressed: bool) {
        if pressed {
            self.buttons |= mask & btn::ALL_MASK;
        } else {
            self.buttons &= !(mask & btn::ALL_MASK);
        }
    }

    #[inline]
    pub const fn is_pressed(&self, mask: u16) -> bool {
        (self.buttons & mask) != 0
    }

    #[inline]
    pub fn set_dpad(&mut self, dir: DpadDirection) {
        self.buttons &= !(btn::DPAD_UP | btn::DPAD_DOWN | btn::DPAD_LEFT | btn::DPAD_RIGHT);
        self.buttons |= dir.to_mask();
    }

    /// Clamps every analog value to valid normalized bounds and strips unknown button bits.
    #[inline]
    pub fn sanitize(&mut self) {
        self.buttons &= btn::ALL_MASK;
        self.left_x = clamp_unit_signed(self.left_x);
        self.left_y = clamp_unit_signed(self.left_y);
        self.right_x = clamp_unit_signed(self.right_x);
        self.right_y = clamp_unit_signed(self.right_y);
        self.left_trigger = clamp_unit_unsigned(self.left_trigger);
        self.right_trigger = clamp_unit_unsigned(self.right_trigger);
    }

    /// Converts normalized state to quantized XInput-compatible integers.
    #[inline]
    pub fn to_raw(self) -> RawGamepadState {
        RawGamepadState {
            buttons: self.buttons & btn::ALL_MASK,
            left_trigger: unit_to_u8(self.left_trigger),
            right_trigger: unit_to_u8(self.right_trigger),
            left_x: signed_to_i16(self.left_x),
            left_y: signed_to_i16(self.left_y),
            right_x: signed_to_i16(self.right_x),
            right_y: signed_to_i16(self.right_y),
        }
    }

    /// Converts quantized XInput-compatible integers back to normalized floats.
    #[inline]
    pub fn from_raw(raw: RawGamepadState) -> Self {
        Self {
            buttons: raw.buttons & btn::ALL_MASK,
            left_x: i16_to_signed(raw.left_x),
            left_y: i16_to_signed(raw.left_y),
            right_x: i16_to_signed(raw.right_x),
            right_y: i16_to_signed(raw.right_y),
            left_trigger: raw.left_trigger as f32 / 255.0,
            right_trigger: raw.right_trigger as f32 / 255.0,
        }
    }
}

/// 8-way D-pad direction helper.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DpadDirection {
    pub up: bool,
    pub down: bool,
    pub left: bool,
    pub right: bool,
}

impl DpadDirection {
    pub const fn neutral() -> Self {
        Self { up: false, down: false, left: false, right: false }
    }

    /// Converts a normalized 2D touch vector inside a D-pad well to 4-way/8-way state.
    pub fn from_xy(x: f32, y: f32, deadzone: f32) -> Self {
        let mag = (x * x + y * y).sqrt();
        if !mag.is_finite() || mag < deadzone {
            return Self::neutral();
        }
        let angle = y.atan2(x).to_degrees();
        // 8 sectors of 45 degrees centered on cardinals and diagonals.
        Self { right: (-67.5..=67.5).contains(&angle), up: (22.5..=157.5).contains(&angle), left: !(-112.5..=112.5).contains(&angle), down: (-157.5..=-22.5).contains(&angle) }
    }

    #[inline]
    pub const fn to_mask(self) -> u16 {
        let mut m = 0u16;
        if self.up && !self.down {
            m |= btn::DPAD_UP;
        }
        if self.down && !self.up {
            m |= btn::DPAD_DOWN;
        }
        if self.left && !self.right {
            m |= btn::DPAD_LEFT;
        }
        if self.right && !self.left {
            m |= btn::DPAD_RIGHT;
        }
        m
    }
}

/// Logical Xbox controller target that any UI control can be mapped to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ControlTarget {
    ButtonA,
    ButtonB,
    ButtonX,
    ButtonY,
    BumperLeft,
    BumperRight,
    TriggerLeft,
    TriggerRight,
    Menu,
    View,
    Guide,
    StickLeftClick,
    StickRightClick,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    StickLeft,
    StickRight,
    SteeringWheel,
    PedalBrake,
    PedalAccel,
    None,
}

impl ControlTarget {
    /// Returns the digital XInput button bitmask if this target maps to a button.
    pub const fn button_mask(self) -> Option<u16> {
        match self {
            Self::ButtonA => Some(btn::A),
            Self::ButtonB => Some(btn::B),
            Self::ButtonX => Some(btn::X),
            Self::ButtonY => Some(btn::Y),
            Self::BumperLeft => Some(btn::LB),
            Self::BumperRight => Some(btn::RB),
            Self::Menu => Some(btn::MENU),
            Self::View => Some(btn::VIEW),
            Self::Guide => Some(btn::GUIDE),
            Self::StickLeftClick => Some(btn::L3),
            Self::StickRightClick => Some(btn::R3),
            Self::DpadUp => Some(btn::DPAD_UP),
            Self::DpadDown => Some(btn::DPAD_DOWN),
            Self::DpadLeft => Some(btn::DPAD_LEFT),
            Self::DpadRight => Some(btn::DPAD_RIGHT),
            _ => None,
        }
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::ButtonA => "A",
            Self::ButtonB => "B",
            Self::ButtonX => "X",
            Self::ButtonY => "Y",
            Self::BumperLeft => "LB",
            Self::BumperRight => "RB",
            Self::TriggerLeft => "LT",
            Self::TriggerRight => "RT",
            Self::Menu => "Menu",
            Self::View => "View",
            Self::Guide => "Xbox",
            Self::StickLeftClick => "L3",
            Self::StickRightClick => "R3",
            Self::DpadUp => "D-Pad Up",
            Self::DpadDown => "D-Pad Down",
            Self::DpadLeft => "D-Pad Left",
            Self::DpadRight => "D-Pad Right",
            Self::StickLeft => "Left Stick",
            Self::StickRight => "Right Stick",
            Self::SteeringWheel => "Steering",
            Self::PedalBrake => "Brake (LT)",
            Self::PedalAccel => "Accel (RT)",
            Self::None => "Unbound",
        }
    }
}

/// Response curve shape for analog sticks, triggers, pedals, and steering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub enum ResponseCurve {
    #[default]
    Linear,
    Quadratic,
    Cubic,
    SCurve,
    Gamma(f32),
}

impl ResponseCurve {
    /// Shapes a magnitude in `[0.0, 1.0]`.
    #[inline]
    pub fn apply(self, x: f32) -> f32 {
        let v = clamp_unit_unsigned(x);
        match self {
            Self::Linear => v,
            Self::Quadratic => v * v,
            Self::Cubic => v * v * v,
            Self::SCurve => v * v * (3.0 - 2.0 * v),
            Self::Gamma(g) => {
                let g = g.clamp(0.2, 5.0);
                v.powf(g)
            }
        }
    }
}

/// Tuning parameters for a two-axis analog stick.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StickConfig {
    /// Circular inner deadzone in `[0.0, 0.5]`.
    pub deadzone: f32,
    /// Outer saturation threshold in `[0.5, 1.0]`.
    pub outer_deadzone: f32,
    /// Output multiplier before clamping.
    pub sensitivity: f32,
    pub curve: ResponseCurve,
    pub invert_x: bool,
    pub invert_y: bool,
}

impl Default for StickConfig {
    fn default() -> Self {
        Self { deadzone: 0.08, outer_deadzone: 0.98, sensitivity: 1.0, curve: ResponseCurve::Linear, invert_x: false, invert_y: false }
    }
}

impl StickConfig {
    /// Applies circular deadzone with smooth rescaling, response curve, sensitivity, and inversion.
    pub fn process(&self, raw_x: f32, raw_y: f32) -> (f32, f32) {
        let x = if raw_x.is_finite() { raw_x } else { 0.0 };
        let y = if raw_y.is_finite() { raw_y } else { 0.0 };
        let mag = (x * x + y * y).sqrt();
        let inner = self.deadzone.clamp(0.0, 0.6);
        let outer = self.outer_deadzone.clamp(inner + 0.05, 1.0);

        if mag <= inner {
            return (0.0, 0.0);
        }

        let norm = ((mag - inner) / (outer - inner)).clamp(0.0, 1.0);
        let shaped = (self.curve.apply(norm) * self.sensitivity.max(0.0)).clamp(0.0, 1.0);
        let inv_mag = 1.0 / mag;
        let mut ox = x * inv_mag * shaped;
        let mut oy = y * inv_mag * shaped;
        if self.invert_x {
            ox = -ox;
        }
        if self.invert_y {
            oy = -oy;
        }
        (clamp_unit_signed(ox), clamp_unit_signed(oy))
    }
}

/// Tuning parameters for an analog trigger or racing pedal.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TriggerConfig {
    pub deadzone: f32,
    pub outer_deadzone: f32,
    pub sensitivity: f32,
    pub curve: ResponseCurve,
}

impl Default for TriggerConfig {
    fn default() -> Self {
        Self { deadzone: 0.02, outer_deadzone: 0.98, sensitivity: 1.0, curve: ResponseCurve::Linear }
    }
}

impl TriggerConfig {
    #[inline]
    pub fn process(&self, raw: f32) -> f32 {
        let v = clamp_unit_unsigned(raw);
        let inner = self.deadzone.clamp(0.0, 0.5);
        let outer = self.outer_deadzone.clamp(inner + 0.05, 1.0);
        if v <= inner {
            return 0.0;
        }
        let norm = ((v - inner) / (outer - inner)).clamp(0.0, 1.0);
        clamp_unit_unsigned(self.curve.apply(norm) * self.sensitivity.max(0.0))
    }
}

/// Steering mode shared across UI, input engine, and profiles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SteeringMode {
    #[default]
    Wheel,
    TiltGyro,
    TouchSlider,
    Joystick,
}

/// Tuning parameters for racing steering across wheel, tilt, slider, and joystick modes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SteeringConfig {
    pub mode: SteeringMode,
    /// Maximum virtual wheel angle in degrees (e.g., 180°–540°; 270° is responsive on touch).
    pub max_angle_deg: f32,
    /// Maximum phone tilt angle (degrees) for full lock in `TiltGyro` mode.
    pub tilt_max_deg: f32,
    pub deadzone: f32,
    pub sensitivity: f32,
    pub curve: ResponseCurve,
    /// Exponential smoothing factor in `[0.0, 0.95]` (0 = instant, higher = smoother).
    pub smoothing: f32,
    /// Auto-center speed in normalized units per second when untouched.
    pub return_speed_per_sec: f32,
    pub invert: bool,
}

impl Default for SteeringConfig {
    fn default() -> Self {
        Self {
            mode: SteeringMode::Wheel,
            max_angle_deg: 270.0,
            tilt_max_deg: 35.0,
            deadzone: 0.03,
            sensitivity: 1.0,
            curve: ResponseCurve::SCurve,
            smoothing: 0.15,
            return_speed_per_sec: 4.5,
            invert: false,
        }
    }
}

impl SteeringConfig {
    /// Maps a signed steering angle (degrees) to normalized X axis in `[-1.0, 1.0]`.
    pub fn angle_to_axis(&self, angle_deg: f32) -> f32 {
        let max_deg = self.max_angle_deg.max(15.0);
        self.process_normalized(angle_deg / max_deg)
    }

    /// Maps a phone tilt angle (degrees) relative to calibration neutral to `[-1.0, 1.0]`.
    pub fn tilt_to_axis(&self, tilt_deg: f32) -> f32 {
        let max_deg = self.tilt_max_deg.max(5.0);
        self.process_normalized(tilt_deg / max_deg)
    }

    /// Applies deadzone, curve, sensitivity, and inversion to a raw steering input in `[-1.0, 1.0]`.
    pub fn process_normalized(&self, raw: f32) -> f32 {
        let x = clamp_unit_signed(raw);
        let mag = x.abs();
        let inner = self.deadzone.clamp(0.0, 0.4);
        if mag <= inner {
            return 0.0;
        }
        let norm = ((mag - inner) / (1.0 - inner)).clamp(0.0, 1.0);
        let shaped = clamp_unit_unsigned(self.curve.apply(norm) * self.sensitivity.max(0.0));
        let signed = shaped.copysign(x);
        if self.invert {
            -signed
        } else {
            signed
        }
    }
}

/// Exponential low-pass smoother with zero allocation.
#[derive(Clone, Copy, Debug, Default)]
pub struct AxisSmoother {
    value: f32,
}

impl AxisSmoother {
    #[inline]
    pub const fn new(initial: f32) -> Self {
        Self { value: initial }
    }

    /// Advances toward `target`. `alpha` is smoothing strength in `[0.0, 0.95]` (`0.0` = instant).
    #[inline]
    pub fn update(&mut self, target: f32, alpha: f32) -> f32 {
        let a = alpha.clamp(0.0, 0.95);
        self.value = self.value * a + clamp_unit_signed(target) * (1.0 - a);
        if self.value.abs() < 1e-4 && target == 0.0 {
            self.value = 0.0;
        }
        self.value
    }

    /// Moves linearly back toward zero at `speed_per_sec` over `dt_secs`.
    #[inline]
    pub fn return_to_center(&mut self, speed_per_sec: f32, dt_secs: f32) -> f32 {
        let step = (speed_per_sec.max(0.0)) * dt_secs.clamp(0.0, 0.25);
        if self.value.abs() <= step {
            self.value = 0.0;
        } else {
            self.value -= step.copysign(self.value);
        }
        self.value
    }

    #[inline]
    pub const fn value(&self) -> f32 {
        self.value
    }

    #[inline]
    pub fn reset(&mut self) {
        self.value = 0.0;
    }
}

/// Sensor neutral-point calibration with slow gyro bias drift compensation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SensorCalibration {
    pub neutral_roll_rad: f32,
    pub neutral_pitch_rad: f32,
    pub gyro_bias_z: f32,
    pub calibrated: bool,
}

impl SensorCalibration {
    pub fn calibrate_from_gravity(&mut self, ax: f32, ay: f32, az: f32) {
        self.neutral_roll_rad = ay.atan2(az);
        self.neutral_pitch_rad = (-ax).atan2((ay * ay + az * az).sqrt());
        self.calibrated = true;
    }

    /// Updates gyro Z bias slowly when the device is nearly stationary.
    pub fn update_drift(&mut self, gyro_z_rad_s: f32, stationary: bool) {
        if stationary && gyro_z_rad_s.abs() < 0.08 {
            self.gyro_bias_z = self.gyro_bias_z * 0.98 + gyro_z_rad_s * 0.02;
        }
    }

    #[inline]
    pub fn compensate_gyro_z(&self, raw_gyro_z: f32) -> f32 {
        raw_gyro_z - self.gyro_bias_z
    }
}

#[inline]
pub fn clamp_unit_signed(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
pub fn clamp_unit_unsigned(v: f32) -> f32 {
    if v.is_finite() {
        v.clamp(0.0, 1.0)
    } else {
        0.0
    }
}

#[inline]
fn unit_to_u8(v: f32) -> u8 {
    (clamp_unit_unsigned(v) * 255.0).round() as u8
}

#[inline]
fn signed_to_i16(v: f32) -> i16 {
    let c = clamp_unit_signed(v);
    if c >= 0.0 {
        (c * 32767.0).round() as i16
    } else {
        (c * 32768.0).round() as i16
    }
}

#[inline]
fn i16_to_signed(v: i16) -> f32 {
    if v >= 0 {
        v as f32 / 32767.0
    } else {
        v as f32 / 32768.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neutral_roundtrip_is_exact() {
        let s = GamepadState::neutral();
        assert!(s.is_neutral());
        let raw = s.to_raw();
        assert_eq!(raw, RawGamepadState::default());
        assert_eq!(GamepadState::from_raw(raw), s);
    }

    #[test]
    fn sanitize_handles_nan_and_bounds() {
        let mut s = GamepadState { buttons: 0xFFFF, left_x: f32::NAN, left_y: 2.5, right_x: -3.0, right_y: f32::INFINITY, left_trigger: -0.5, right_trigger: 1.7 };
        s.sanitize();
        assert_eq!(s.buttons, btn::ALL_MASK);
        assert_eq!(s.left_x, 0.0);
        assert_eq!(s.left_y, 1.0);
        assert_eq!(s.right_x, -1.0);
        assert_eq!(s.right_y, 0.0);
        assert_eq!(s.left_trigger, 0.0);
        assert_eq!(s.right_trigger, 1.0);
    }

    #[test]
    fn stick_circular_deadzone_and_curve() {
        let cfg = StickConfig { deadzone: 0.1, outer_deadzone: 0.9, sensitivity: 1.0, curve: ResponseCurve::Linear, invert_x: false, invert_y: false };
        assert_eq!(cfg.process(0.05, 0.05), (0.0, 0.0));
        let (x, y) = cfg.process(0.5, 0.0);
        assert!((x - 0.5).abs() < 1e-4);
        assert_eq!(y, 0.0);

        let inv = StickConfig { invert_y: true, ..cfg };
        let (_, iy) = inv.process(0.0, 0.95);
        assert!((iy - (-1.0)).abs() < 1e-4);
    }

    #[test]
    fn trigger_pedal_response_curve() {
        let cfg = TriggerConfig { deadzone: 0.05, outer_deadzone: 0.95, sensitivity: 1.0, curve: ResponseCurve::Quadratic };
        assert_eq!(cfg.process(0.04), 0.0);
        let mid = cfg.process(0.5);
        assert!((mid - 0.25).abs() < 1e-4);
        assert_eq!(cfg.process(0.98), 1.0);
    }

    #[test]
    fn steering_angle_and_return_to_center() {
        let cfg = SteeringConfig { max_angle_deg: 270.0, deadzone: 0.0, curve: ResponseCurve::Linear, ..Default::default() };
        assert!((cfg.angle_to_axis(135.0) - 0.5).abs() < 1e-4);
        assert!((cfg.angle_to_axis(-270.0) - (-1.0)).abs() < 1e-4);

        let mut sm = AxisSmoother::new(0.8);
        assert!(sm.return_to_center(2.0, 0.25) < 0.31);
        assert_eq!(sm.return_to_center(2.0, 0.25), 0.0);
    }

    #[test]
    fn dpad_from_xy_cardinal_and_diagonal() {
        assert_eq!(DpadDirection::from_xy(0.0, 1.0, 0.2).to_mask(), btn::DPAD_UP);
        assert_eq!(DpadDirection::from_xy(1.0, 0.0, 0.2).to_mask(), btn::DPAD_RIGHT);
        assert_eq!(DpadDirection::from_xy(-1.0, 0.0, 0.2).to_mask(), btn::DPAD_LEFT);
        assert_eq!(DpadDirection::from_xy(0.0, -1.0, 0.2).to_mask(), btn::DPAD_DOWN);
        assert_eq!(DpadDirection::from_xy(0.7, 0.7, 0.2).to_mask(), btn::DPAD_UP | btn::DPAD_RIGHT);
        assert_eq!(DpadDirection::from_xy(0.05, 0.05, 0.2).to_mask(), 0);
    }

    #[test]
    fn raw_quantization_preserves_full_range() {
        let s = GamepadState { buttons: btn::A | btn::RB | btn::DPAD_LEFT, left_x: -1.0, left_y: 1.0, right_x: 0.5, right_y: -0.5, left_trigger: 1.0, right_trigger: 0.5 };
        let raw = s.to_raw();
        assert_eq!(raw.left_x, -32768);
        assert_eq!(raw.left_y, 32767);
        assert_eq!(raw.left_trigger, 255);
        assert_eq!(raw.right_trigger, 128);
        let back = GamepadState::from_raw(raw);
        assert_eq!(back.buttons, s.buttons);
        assert!((back.left_x - s.left_x).abs() < 1e-3);
        assert!((back.right_x - s.right_x).abs() < 1e-3);
        assert!((back.right_trigger - s.right_trigger).abs() < 0.01);
    }
}
