//! Normalized responsive layout schema, validation, snap-to-grid, alignment guides,
//! and undo/redo history for the Smooth Controller Layout Editor.

use controller_core::ControlTarget;
use serde::{Deserialize, Serialize};

pub const LAYOUT_SCHEMA_VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    #[default]
    Landscape,
    Portrait,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ControlKind {
    FaceButton,
    ShoulderButton,
    TriggerButton,
    Dpad,
    AnalogStick,
    AnalogSlider,
    SteeringWheel,
    Pedal,
    SystemButton,
    ActionButton,
    SteeringModeBar,
    StatusPill,
    TextLabel,
}

/// Visual accent color token matching the reference glass designs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentColor {
    #[default]
    Glass,
    Green,  // A
    Red,    // B / brake LED
    Blue,   // X / active steering pill
    Yellow, // Y
}

/// Single interactive or decorative element inside a controller layout.
///
/// All coordinates and dimensions are normalized `[0.0, 1.0]` relative to the
/// safe viewport rectangle (`cx`, `cy` = center; `w`, `h` = bounding box fraction).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayoutElement {
    pub id: String,
    pub kind: ControlKind,
    pub target: ControlTarget,
    pub label: String,
    #[serde(default)]
    pub sublabel: String,
    pub accent: AccentColor,
    /// Center X in `[0.0, 1.0]`.
    pub cx: f32,
    /// Center Y in `[0.0, 1.0]`.
    pub cy: f32,
    /// Width fraction in `(0.0, 1.0]`.
    pub w: f32,
    /// Height fraction in `(0.0, 1.0]`.
    pub h: f32,
    /// Visual rotation in degrees (used for curved bumpers/triggers and wheel rests).
    #[serde(default)]
    pub rotation_deg: f32,
    #[serde(default = "default_one")]
    pub scale: f32,
    #[serde(default = "default_one")]
    pub opacity: f32,
    #[serde(default = "default_true")]
    pub visible: bool,
}

fn default_one() -> f32 {
    1.0
}

fn default_true() -> bool {
    true
}

impl LayoutElement {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        id: impl Into<String>,
        kind: ControlKind,
        target: ControlTarget,
        label: impl Into<String>,
        sublabel: impl Into<String>,
        accent: AccentColor,
        cx: f32,
        cy: f32,
        w: f32,
        h: f32,
        rotation_deg: f32,
    ) -> Self {
        Self { id: id.into(), kind, target, label: label.into(), sublabel: sublabel.into(), accent, cx, cy, w, h, rotation_deg, scale: 1.0, opacity: 1.0, visible: true }
    }

    /// Clamps element geometry and opacity into valid screen bounds.
    pub fn clamp_bounds(&mut self) {
        self.w = self.w.clamp(0.02, 0.95);
        self.h = self.h.clamp(0.02, 0.95);
        self.scale = self.scale.clamp(0.4, 2.0);
        self.opacity = self.opacity.clamp(0.15, 1.0);
        let hw = (self.w * self.scale * 0.5).min(0.48);
        let hh = (self.h * self.scale * 0.5).min(0.48);
        self.cx = self.cx.clamp(hw, 1.0 - hw);
        self.cy = self.cy.clamp(hh, 1.0 - hh);
        if !self.rotation_deg.is_finite() {
            self.rotation_deg = 0.0;
        }
        self.rotation_deg = ((self.rotation_deg + 180.0).rem_euclid(360.0)) - 180.0;
    }

    /// Computes concrete pixel rectangle for a target viewport `(vw, vh)`.
    pub fn to_pixel_rect(&self, vw: f32, vh: f32) -> (f32, f32, f32, f32) {
        let pw = self.w * self.scale * vw;
        let ph = self.h * self.scale * vh;
        let x = self.cx * vw - pw * 0.5;
        let y = self.cy * vh - ph * 0.5;
        (x, y, pw, ph)
    }
}

/// Complete normalized layout document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ControllerLayout {
    pub schema_version: u32,
    pub orientation: Orientation,
    /// Optional aspect ratio hint (e.g., `20.0 / 9.0` for modern Android landscape phones).
    pub design_aspect: f32,
    pub elements: Vec<LayoutElement>,
}

impl ControllerLayout {
    pub fn blank(orientation: Orientation) -> Self {
        Self { schema_version: LAYOUT_SCHEMA_VERSION, orientation, design_aspect: 20.0 / 9.0, elements: Vec::new() }
    }

    /// Authoritative Standard Xbox-style glass layout matching Reference Image 2.
    pub fn standard_xbox() -> Self {
        let e = vec![
            // Top-left curved glass bumpers & triggers
            LayoutElement::new("lb", ControlKind::ShoulderButton, ControlTarget::BumperLeft, "LB", "", AccentColor::Glass, 0.095, 0.115, 0.11, 0.105, -16.0),
            LayoutElement::new("lt", ControlKind::TriggerButton, ControlTarget::TriggerLeft, "LT", "", AccentColor::Glass, 0.185, 0.095, 0.105, 0.10, -8.0),
            // Top-right curved glass bumpers & triggers
            LayoutElement::new("rb", ControlKind::ShoulderButton, ControlTarget::BumperRight, "RB", "", AccentColor::Glass, 0.815, 0.095, 0.105, 0.10, 8.0),
            LayoutElement::new("rt", ControlKind::TriggerButton, ControlTarget::TriggerRight, "RT", "", AccentColor::Glass, 0.905, 0.115, 0.11, 0.105, 16.0),
            // Center status pill
            LayoutElement::new("status", ControlKind::StatusPill, ControlTarget::None, "CONNECTED", "", AccentColor::Glass, 0.50, 0.095, 0.18, 0.11, 0.0),
            // Center View / Menu pills
            LayoutElement::new("view", ControlKind::SystemButton, ControlTarget::View, "VIEW", "", AccentColor::Glass, 0.455, 0.28, 0.08, 0.11, 0.0),
            LayoutElement::new("menu", ControlKind::SystemButton, ControlTarget::Menu, "MENU", "", AccentColor::Glass, 0.545, 0.28, 0.08, 0.11, 0.0),
            // Center utility circle buttons
            LayoutElement::new("mic", ControlKind::ActionButton, ControlTarget::None, "MIC", "", AccentColor::Glass, 0.40, 0.44, 0.055, 0.125, 0.0),
            LayoutElement::new("audio", ControlKind::ActionButton, ControlTarget::None, "AUDIO", "", AccentColor::Glass, 0.467, 0.44, 0.055, 0.125, 0.0),
            LayoutElement::new("edit", ControlKind::ActionButton, ControlTarget::None, "EDIT", "", AccentColor::Glass, 0.533, 0.44, 0.055, 0.125, 0.0),
            LayoutElement::new("settings", ControlKind::ActionButton, ControlTarget::None, "SET", "", AccentColor::Glass, 0.60, 0.44, 0.055, 0.125, 0.0),
            // Left upper D-pad well
            LayoutElement::new("dpad", ControlKind::Dpad, ControlTarget::DpadUp, "D-PAD", "", AccentColor::Glass, 0.135, 0.45, 0.185, 0.39, 0.0),
            // Left lower analog stick
            LayoutElement::new("stick_l", ControlKind::AnalogStick, ControlTarget::StickLeft, "L", "", AccentColor::Glass, 0.255, 0.78, 0.16, 0.34, 0.0),
            // Right upper ABXY glossy glass diamond
            LayoutElement::new("btn_y", ControlKind::FaceButton, ControlTarget::ButtonY, "Y", "", AccentColor::Yellow, 0.855, 0.35, 0.068, 0.155, 0.0),
            LayoutElement::new("btn_x", ControlKind::FaceButton, ControlTarget::ButtonX, "X", "", AccentColor::Blue, 0.80, 0.47, 0.068, 0.155, 0.0),
            LayoutElement::new("btn_b", ControlKind::FaceButton, ControlTarget::ButtonB, "B", "", AccentColor::Red, 0.91, 0.47, 0.068, 0.155, 0.0),
            LayoutElement::new("btn_a", ControlKind::FaceButton, ControlTarget::ButtonA, "A", "", AccentColor::Green, 0.855, 0.59, 0.068, 0.155, 0.0),
            // Right lower analog stick
            LayoutElement::new("stick_r", ControlKind::AnalogStick, ControlTarget::StickRight, "R", "", AccentColor::Glass, 0.745, 0.78, 0.16, 0.34, 0.0),
        ];
        Self { schema_version: LAYOUT_SCHEMA_VERSION, orientation: Orientation::Landscape, design_aspect: 20.0 / 9.0, elements: e }
    }

    /// Authoritative Driving / Racing layout matching Reference Image 1.
    pub fn driving_racing() -> Self {
        let e = vec![
            // Curved top glass shift paddles
            LayoutElement::new("lb_shift", ControlKind::ShoulderButton, ControlTarget::BumperLeft, "LB • SHIFT DOWN (−)", "", AccentColor::Glass, 0.145, 0.10, 0.22, 0.115, -14.0),
            LayoutElement::new("rb_shift", ControlKind::ShoulderButton, ControlTarget::BumperRight, "RB • SHIFT UP (+)", "", AccentColor::Glass, 0.855, 0.10, 0.22, 0.115, 14.0),
            // Center status pill + Steering mode segmented bar
            LayoutElement::new("status", ControlKind::StatusPill, ControlTarget::None, "CONNECTED • RACING MODE", "", AccentColor::Blue, 0.50, 0.085, 0.28, 0.10, 0.0),
            LayoutElement::new("steer_mode", ControlKind::SteeringModeBar, ControlTarget::None, "STEERING MODE", "", AccentColor::Blue, 0.50, 0.23, 0.31, 0.11, 0.0),
            // Center View / Menu pills
            LayoutElement::new("view", ControlKind::SystemButton, ControlTarget::View, "VIEW", "", AccentColor::Glass, 0.455, 0.38, 0.075, 0.105, 0.0),
            LayoutElement::new("menu", ControlKind::SystemButton, ControlTarget::Menu, "MENU", "", AccentColor::Glass, 0.545, 0.38, 0.075, 0.105, 0.0),
            // Center utility circle buttons
            LayoutElement::new("mic", ControlKind::ActionButton, ControlTarget::None, "MIC", "", AccentColor::Glass, 0.405, 0.515, 0.052, 0.115, 0.0),
            LayoutElement::new("audio", ControlKind::ActionButton, ControlTarget::None, "AUDIO", "", AccentColor::Glass, 0.468, 0.515, 0.052, 0.115, 0.0),
            LayoutElement::new("edit", ControlKind::ActionButton, ControlTarget::None, "EDIT", "", AccentColor::Glass, 0.532, 0.515, 0.052, 0.115, 0.0),
            LayoutElement::new("settings", ControlKind::ActionButton, ControlTarget::None, "SET", "", AccentColor::Glass, 0.595, 0.515, 0.052, 0.115, 0.0),
            // Large interactive steering wheel on the left
            LayoutElement::new("wheel", ControlKind::SteeringWheel, ControlTarget::SteeringWheel, "WHEEL", "", AccentColor::Glass, 0.19, 0.56, 0.33, 0.72, 0.0),
            // Bottom-center-left labeled D-pad
            LayoutElement::new("dpad", ControlKind::Dpad, ControlTarget::DpadUp, "TELEMETRY", "MAP / REWIND", AccentColor::Glass, 0.445, 0.77, 0.15, 0.30, 0.0),
            // Bottom-center-right camera stick
            LayoutElement::new("stick_r", ControlKind::AnalogStick, ControlTarget::StickRight, "R", "R • CAMERA", AccentColor::Glass, 0.615, 0.77, 0.145, 0.31, 0.0),
            // Right upper ABXY glossy racing cluster
            LayoutElement::new("btn_y", ControlKind::FaceButton, ControlTarget::ButtonY, "Y", "REWIND", AccentColor::Yellow, 0.72, 0.255, 0.062, 0.14, 0.0),
            LayoutElement::new("btn_x", ControlKind::FaceButton, ControlTarget::ButtonX, "X", "CLUTCH", AccentColor::Blue, 0.67, 0.365, 0.062, 0.14, 0.0),
            LayoutElement::new("btn_b", ControlKind::FaceButton, ControlTarget::ButtonB, "B", "HANDBRAKE", AccentColor::Red, 0.77, 0.365, 0.062, 0.14, 0.0),
            LayoutElement::new("btn_a", ControlKind::FaceButton, ControlTarget::ButtonA, "A", "ACTIVATE", AccentColor::Green, 0.72, 0.475, 0.062, 0.14, 0.0),
            // Dual vertical analog pedals
            LayoutElement::new("pedal_brake", ControlKind::Pedal, ControlTarget::PedalBrake, "LT • BRAKE", "", AccentColor::Red, 0.84, 0.715, 0.088, 0.46, 0.0),
            LayoutElement::new("pedal_accel", ControlKind::Pedal, ControlTarget::PedalAccel, "RT • ACCEL", "", AccentColor::Glass, 0.938, 0.715, 0.088, 0.46, 0.0),
        ];
        Self { schema_version: LAYOUT_SCHEMA_VERSION, orientation: Orientation::Landscape, design_aspect: 20.0 / 9.0, elements: e }
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.schema_version == 0 || self.schema_version > LAYOUT_SCHEMA_VERSION {
            return Err(format!("unsupported layout schema version {}", self.schema_version));
        }
        let mut ids = std::collections::HashSet::with_capacity(self.elements.len());
        for el in &self.elements {
            if el.id.trim().is_empty() {
                return Err("layout element has empty id".into());
            }
            if !ids.insert(el.id.as_str()) {
                return Err(format!("duplicate layout element id '{}'", el.id));
            }
            if !el.cx.is_finite() || !el.cy.is_finite() || !el.w.is_finite() || !el.h.is_finite() {
                return Err(format!("element '{}' has non-finite geometry", el.id));
            }
            if !(0.0..=1.0).contains(&el.cx) || !(0.0..=1.0).contains(&el.cy) {
                return Err(format!("element '{}' center is outside [0, 1]", el.id));
            }
            if el.w <= 0.0 || el.h <= 0.0 {
                return Err(format!("element '{}' size must be positive", el.id));
            }
        }
        Ok(())
    }

    /// Snaps a normalized coordinate `(x, y)` to a grid step (e.g., `0.025`).
    pub fn snap_to_grid(x: f32, y: f32, step: f32) -> (f32, f32) {
        if !step.is_finite() || step <= 0.0 {
            return (x, y);
        }
        let sx = (x / step).round() * step;
        let sy = (y / step).round() * step;
        (sx.clamp(0.0, 1.0), sy.clamp(0.0, 1.0))
    }

    /// Computes horizontal/vertical alignment guides when dragging `moving_id`.
    pub fn alignment_guides(&self, moving_id: &str, cx: f32, cy: f32, threshold: f32) -> AlignmentGuides {
        let mut guides = AlignmentGuides::default();
        if (cx - 0.5).abs() <= threshold {
            guides.vertical_x = Some(0.5);
        }
        if (cy - 0.5).abs() <= threshold {
            guides.horizontal_y = Some(0.5);
        }
        for el in &self.elements {
            if el.id == moving_id || !el.visible {
                continue;
            }
            if guides.vertical_x.is_none() && (cx - el.cx).abs() <= threshold {
                guides.vertical_x = Some(el.cx);
            }
            if guides.horizontal_y.is_none() && (cy - el.cy).abs() <= threshold {
                guides.horizontal_y = Some(el.cy);
            }
        }
        guides
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AlignmentGuides {
    pub vertical_x: Option<f32>,
    pub horizontal_y: Option<f32>,
}

/// Undo/redo state container for the custom layout editor.
#[derive(Clone, Debug)]
pub struct LayoutEditorHistory {
    current: ControllerLayout,
    undo_stack: Vec<ControllerLayout>,
    redo_stack: Vec<ControllerLayout>,
    max_depth: usize,
}

impl LayoutEditorHistory {
    pub fn new(initial: ControllerLayout) -> Self {
        Self { current: initial, undo_stack: Vec::new(), redo_stack: Vec::new(), max_depth: 50 }
    }

    pub fn current(&self) -> &ControllerLayout {
        &self.current
    }

    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    pub fn apply(&mut self, mut next: ControllerLayout) {
        for el in &mut next.elements {
            el.clamp_bounds();
        }
        if self.undo_stack.len() == self.max_depth {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.current.clone());
        self.redo_stack.clear();
        self.current = next;
    }

    pub fn undo(&mut self) -> bool {
        if let Some(prev) = self.undo_stack.pop() {
            self.redo_stack.push(self.current.clone());
            self.current = prev;
            true
        } else {
            false
        }
    }

    pub fn redo(&mut self) -> bool {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.current.clone());
            self.current = next;
            true
        } else {
            false
        }
    }

    pub fn move_element(&mut self, id: &str, cx: f32, cy: f32, grid_step: Option<f32>) {
        let mut next = self.current.clone();
        if let Some(el) = next.elements.iter_mut().find(|e| e.id == id) {
            let (nx, ny) = match grid_step {
                Some(step) => ControllerLayout::snap_to_grid(cx, cy, step),
                None => (cx, cy),
            };
            el.cx = nx;
            el.cy = ny;
            el.clamp_bounds();
            self.apply(next);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_layouts_are_valid_and_json_roundtrip() {
        for layout in [ControllerLayout::standard_xbox(), ControllerLayout::driving_racing(), ControllerLayout::blank(Orientation::Landscape)] {
            layout.validate().unwrap();
            let json = serde_json::to_string(&layout).unwrap();
            let back: ControllerLayout = serde_json::from_str(&json).unwrap();
            assert_eq!(back, layout);
        }
    }

    #[test]
    fn snap_and_undo_redo_work() {
        let (sx, sy) = ControllerLayout::snap_to_grid(0.241, 0.514, 0.025);
        assert!((sx - 0.25).abs() < 1e-4);
        assert!((sy - 0.525).abs() < 1e-4);

        let mut h = LayoutEditorHistory::new(ControllerLayout::standard_xbox());
        let orig = h.current().elements[0].cx;
        h.move_element("lb", 0.30, 0.20, Some(0.05));
        assert!(h.can_undo());
        assert!((h.current().elements[0].cx - 0.30).abs() < 1e-4);
        assert!(h.undo());
        assert!((h.current().elements[0].cx - orig).abs() < 1e-4);
        assert!(h.can_redo());
        assert!(h.redo());
        assert!((h.current().elements[0].cx - 0.30).abs() < 1e-4);
    }

    #[test]
    fn alignment_guides_detect_center_and_siblings() {
        let l = ControllerLayout::standard_xbox();
        let g = l.alignment_guides("btn_a", 0.502, 0.471, 0.01);
        assert_eq!(g.vertical_x, Some(0.5));
        assert!((g.horizontal_y.unwrap() - 0.47).abs() < 1e-3);
    }
}
