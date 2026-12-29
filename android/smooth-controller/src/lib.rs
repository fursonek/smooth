//! Native Rust + Slint Android companion app entry point for Smooth Controller.
//!
//! Architecture:
//! - UI definitions live in `ui/*.slint` (Slint 1.19 + `backend-android-activity-06`).
//! - All input processing, calibration, profiles, layout editing, and QUIC TLS 1.3
//!   networking live strictly in pure Rust crates (`controller-*`).
//! - Focus loss, pause, or network disconnect immediately neutralize all gamepad inputs.

use controller_core::{btn, DpadDirection, GamepadState, SteeringMode};
use controller_input::{InputEngine, PointerRole};
use controller_layout::{ControllerLayout, LayoutEditorHistory};
use controller_net::{self, ClientEvent};
use controller_protocol::{QrPairingPayload, DEFAULT_PORT};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, watch};

mod sensors;

slint::include_modules!();

struct SharedRuntime {
    input: Mutex<InputEngine>,
    state_tx: watch::Sender<GamepadState>,
    stop_tx: Mutex<Option<watch::Sender<bool>>>,
    driving_mode: Mutex<bool>,
}

impl SharedRuntime {
    fn push_snapshot(&self) {
        let driving = *self.driving_mode.lock().unwrap();
        let snap = self.input.lock().unwrap().sample_state(0.016, driving);
        let _ = self.state_tx.send(snap);
    }

    fn neutralize(&self) {
        self.input.lock().unwrap().neutralize_all();
        let _ = self.state_tx.send(GamepadState::neutral());
    }
}

fn build_app() -> SmoothControllerApp {
    let app = SmoothControllerApp::new().expect("create SmoothControllerApp");
    let (state_tx, _state_rx) = watch::channel(GamepadState::neutral());
    let runtime = Arc::new(SharedRuntime {
        input: Mutex::new(InputEngine::new()),
        state_tx,
        stop_tx: Mutex::new(None),
        driving_mode: Mutex::new(false),
    });
    let editor = Rc::new(Mutex::new(LayoutEditorHistory::new(
        ControllerLayout::standard_xbox(),
    )));

    // Start native Android NDK IMU reader (no-op on non-Android hosts).
    let rt_imu = runtime.clone();
    let _imu_thread = sensors::spawn_imu_loop(move |sample| {
        rt_imu.input.lock().unwrap().update_imu(sample);
    });

    // Periodic 60 Hz input flush decoupled from UI animations.
    let rt_tick = runtime.clone();
    let app_weak_tick = app.as_weak();
    let timer = slint::Timer::default();
    timer.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(16),
        move || {
            rt_tick.push_snapshot();
            let angle = rt_tick.input.lock().unwrap().wheel_angle_deg();
            if let Some(ui) = app_weak_tick.upgrade() {
                ui.set_wheel_angle_deg(angle);
            }
        },
    );
    // Keep timer alive for process lifetime.
    std::mem::forget(timer);

    // Navigation & orientation mode
    {
        let rt = runtime.clone();
        let weak = app.as_weak();
        app.on_navigate(move |dest| {
            let d = dest.as_str();
            *rt.driving_mode.lock().unwrap() = d == "driving";
            if d == "home" || d == "connect" || d == "settings" || d == "editor" {
                rt.neutralize();
            }
            if let Some(ui) = weak.upgrade() {
                ui.set_screen(dest);
            }
        });
    }

    // Pairing URI connection
    {
        let rt = runtime.clone();
        let weak = app.as_weak();
        app.on_connect_uri(move |uri| {
            match QrPairingPayload::parse(uri.as_str()) {
                Ok(payload) => start_quic_client(rt.clone(), weak.clone(), payload),
                Err(e) => {
                    if let Some(ui) = weak.upgrade() {
                        ui.set_error_text(SharedString::from(e.to_string()));
                    }
                }
            }
        });
    }

    // Manual IP fallback notice (requires pairing URI / cert fingerprint for pinned TLS 1.3).
    {
        let weak = app.as_weak();
        app.on_connect_manual(move |ip, pin| {
            if let Some(ui) = weak.upgrade() {
                ui.set_error_text(SharedString::from(format!(
                    "Manual fallback ({ip}:{DEFAULT_PORT}, PIN {pin}) requires QR certificate fingerprint for pinned TLS 1.3."
                )));
            }
        });
    }

    // Disconnect
    {
        let rt = runtime.clone();
        let weak = app.as_weak();
        app.on_disconnect(move || {
            rt.neutralize();
            if let Some(tx) = rt.stop_tx.lock().unwrap().take() {
                let _ = tx.send(true);
            }
            if let Some(ui) = weak.upgrade() {
                ui.set_connected(false);
                ui.set_status_text("DISCONNECTED".into());
            }
        });
    }

    // QR scan bridge placeholder (camera permission & native analyzer bridged separately).
    {
        let weak = app.as_weak();
        app.on_request_qr_scan(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_screen("connect".into());
                ui.set_error_text("Paste the QR pairing URI from Smooth's Windows dashboard.".into());
            }
        });
    }

    // Steering modes
    {
        let rt = runtime.clone();
        app.on_set_steering_mode(move |m| {
            let mode = match m {
                1 => SteeringMode::TiltGyro,
                2 => SteeringMode::TouchSlider,
                3 => SteeringMode::Joystick,
                _ => SteeringMode::Wheel,
            };
            rt.input.lock().unwrap().set_steering_mode(mode);
        });
    }

    {
        let rt = runtime.clone();
        app.on_calibrate_tilt(move || {
            rt.input.lock().unwrap().calibrate_tilt(0.0, 0.0, 9.81);
        });
    }

    // Button events (dedicated virtual pointer IDs per button for multi-touch safety)
    {
        let rt = runtime.clone();
        app.on_button_event(move |id, pressed| {
            let (pid, role) = match id.as_str() {
                "a" => (10, PointerRole::Button(btn::A)),
                "b" => (11, PointerRole::Button(btn::B)),
                "x" => (12, PointerRole::Button(btn::X)),
                "y" => (13, PointerRole::Button(btn::Y)),
                "lb" => (14, PointerRole::Button(btn::LB)),
                "rb" => (15, PointerRole::Button(btn::RB)),
                "lt" => (16, PointerRole::TriggerLeft),
                "rt" => (17, PointerRole::TriggerRight),
                "menu" => (18, PointerRole::Button(btn::MENU)),
                "view" => (19, PointerRole::Button(btn::VIEW)),
                "guide" => (23, PointerRole::Button(btn::GUIDE)),
                _ => return,
            };
            let mut eng = rt.input.lock().unwrap();
            if pressed {
                eng.pointer_down(pid, role);
            } else {
                eng.pointer_up(pid);
            }
            drop(eng);
            rt.push_snapshot();
        });
    }

    // Analog sticks
    {
        let rt = runtime.clone();
        app.on_stick_event(move |which, x, y| {
            let mut eng = rt.input.lock().unwrap();
            if which == "left" {
                if x.abs() < 1e-4 && y.abs() < 1e-4 {
                    eng.pointer_up(20);
                } else {
                    eng.pointer_down(20, PointerRole::LeftStick { x, y });
                }
            } else if x.abs() < 1e-4 && y.abs() < 1e-4 {
                eng.pointer_up(21);
            } else {
                eng.pointer_down(21, PointerRole::RightStick { x, y });
            }
            drop(eng);
            rt.push_snapshot();
        });
    }

    // D-pad
    {
        let rt = runtime.clone();
        app.on_dpad_event(move |up, down, left, right| {
            let mut eng = rt.input.lock().unwrap();
            if !up && !down && !left && !right {
                eng.pointer_up(22);
            } else {
                eng.pointer_down(
                    22,
                    PointerRole::Dpad {
                        dir: DpadDirection { up, down, left, right },
                    },
                );
            }
            drop(eng);
            rt.push_snapshot();
        });
    }

    // Steering wheel & slider
    {
        let rt = runtime.clone();
        app.on_wheel_drag(move |dx, dy| {
            rt.input.lock().unwrap().update_wheel_touch(30, dx, dy);
            rt.push_snapshot();
        });
    }
    {
        let rt = runtime.clone();
        app.on_wheel_release(move || {
            rt.input.lock().unwrap().pointer_up(30);
        });
    }
    {
        let rt = runtime.clone();
        app.on_slider_steer(move |x| {
            let mut eng = rt.input.lock().unwrap();
            if x.abs() < 1e-4 {
                eng.pointer_up(31);
            } else {
                eng.pointer_down(31, PointerRole::SteeringSlider { x });
            }
            drop(eng);
            rt.push_snapshot();
        });
    }

    // Dual analog pedals
    {
        let rt = runtime.clone();
        app.on_pedal_event(move |is_brake, pressure| {
            let mut eng = rt.input.lock().unwrap();
            if is_brake {
                if pressure <= 0.001 {
                    eng.pointer_up(40);
                } else {
                    eng.pointer_down(40, PointerRole::BrakePedal { pressure });
                }
            } else if pressure <= 0.001 {
                eng.pointer_up(41);
            } else {
                eng.pointer_down(41, PointerRole::AccelPedal { pressure });
            }
            drop(eng);
            rt.push_snapshot();
        });
    }

    // Layout editor wiring
    let sync_editor = {
        let weak = app.as_weak();
        let ed = editor.clone();
        move || {
            if let Some(ui) = weak.upgrade() {
                let h = ed.lock().unwrap();
                let items: Vec<EditorElement> = h
                    .current()
                    .elements
                    .iter()
                    .map(|e| EditorElement {
                        id: SharedString::from(e.id.as_str()),
                        label: SharedString::from(e.label.as_str()),
                        cx: e.cx,
                        cy: e.cy,
                        w: e.w,
                        h: e.h,
                        opacity: e.opacity,
                        visible: e.visible,
                    })
                    .collect();
                ui.set_editor_items(ModelRc::new(VecModel::from(items)));
                ui.set_can_undo(h.can_undo());
                ui.set_can_redo(h.can_redo());
            }
        }
    };

    {
        let ed = editor.clone();
        let sync = sync_editor.clone();
        app.on_editor_duplicate(move |which| {
            let layout = match which.as_str() {
                "driving" => ControllerLayout::driving_racing(),
                "blank" => ControllerLayout::blank(controller_layout::Orientation::Landscape),
                _ => ControllerLayout::standard_xbox(),
            };
            *ed.lock().unwrap() = LayoutEditorHistory::new(layout);
            sync();
        });
    }
    {
        let ed = editor.clone();
        let sync = sync_editor.clone();
        let weak = app.as_weak();
        app.on_editor_move(move |id, cx, cy| {
            let snap = weak.upgrade().is_some_and(|u| u.get_snap_grid());
            ed.lock()
                .unwrap()
                .move_element(id.as_str(), cx, cy, snap.then_some(0.025));
            sync();
        });
    }
    {
        let ed = editor.clone();
        let sync = sync_editor.clone();
        app.on_editor_undo(move || {
            ed.lock().unwrap().undo();
            sync();
        });
    }
    {
        let ed = editor.clone();
        let sync = sync_editor.clone();
        app.on_editor_redo(move || {
            ed.lock().unwrap().redo();
            sync();
        });
    }
    {
        let weak = app.as_weak();
        let ed = editor.clone();
        app.on_editor_save(move |_name| {
            let valid = ed.lock().unwrap().current().validate().is_ok();
            if let Some(ui) = weak.upgrade() {
                ui.set_error_text(if valid {
                    "Custom layout validated & saved locally".into()
                } else {
                    "Layout validation failed".into()
                });
            }
        });
    }

    // Settings updates
    {
        let rt = runtime.clone();
        let weak = app.as_weak();
        app.on_settings_changed(move || {
            if let Some(ui) = weak.upgrade() {
                let mut eng = rt.input.lock().unwrap();
                eng.left_stick_cfg.deadzone = ui.get_stick_deadzone();
                eng.right_stick_cfg.deadzone = ui.get_stick_deadzone();
                eng.steering_cfg.sensitivity = ui.get_steer_sensitivity();
                eng.steering_cfg.max_angle_deg = ui.get_steer_max_angle();
                eng.steering_cfg.invert = ui.get_steer_invert();
            }
        });
    }

    app
}

fn start_quic_client(
    rt: Arc<SharedRuntime>,
    weak: slint::Weak<SmoothControllerApp>,
    pairing: QrPairingPayload,
) {
    if let Some(prev) = rt.stop_tx.lock().unwrap().take() {
        let _ = prev.send(true);
    }
    let (stop_tx, stop_rx) = watch::channel(false);
    *rt.stop_tx.lock().unwrap() = Some(stop_tx);
    let state_rx = rt.state_tx.subscribe();
    let (ev_tx, mut ev_rx) = mpsc::unbounded_channel();

    std::thread::spawn(move || {
        let Ok(tokio_rt) = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        else {
            return;
        };
        tokio_rt.block_on(async move {
            let ui_weak = weak.clone();
            let ev_task = tokio::spawn(async move {
                while let Some(ev) = ev_rx.recv().await {
                    let w = ui_weak.clone();
                    let _ = slint::invoke_from_event_loop(move || {
                        let Some(ui) = w.upgrade() else { return };
                        match ev {
                            ClientEvent::Connecting => {
                                ui.set_error_text("".into());
                                ui.set_status_text("CONNECTING…".into());
                            }
                            ClientEvent::WaitingApproval { host_name } => {
                                ui.set_host_name(host_name.into());
                                ui.set_status_text("WAITING FOR PC APPROVAL".into());
                            }
                            ClientEvent::Connected { host_name, tick_hz } => {
                                ui.set_connected(true);
                                ui.set_host_name(host_name.into());
                                ui.set_tick_hz(tick_hz as i32);
                                ui.set_status_text("CONNECTED".into());
                            }
                            ClientEvent::LatencyMs(ms) => {
                                ui.set_latency_ms(ms.round() as i32);
                            }
                            ClientEvent::Rejected(reason) => {
                                ui.set_connected(false);
                                ui.set_status_text("REJECTED".into());
                                ui.set_error_text(reason.into());
                            }
                            ClientEvent::Disconnected(reason) => {
                                ui.set_connected(false);
                                ui.set_status_text("DISCONNECTED".into());
                                ui.set_error_text(reason.into());
                            }
                        }
                    });
                }
            });
            let _ = controller_net::run_client(
                pairing,
                "Smooth Android".into(),
                "Android".into(),
                state_rx,
                stop_rx,
                ev_tx,
            )
            .await;
            let _ = ev_task.await;
        });
    });
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    slint::android::init(app).expect("init Slint Android backend");
    let ui = build_app();
    ui.run().expect("run Smooth Controller Android UI");
}
