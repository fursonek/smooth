//! Drive the shipped executable, including config repair, disk serialization,
//! redraw deltas and the same hit targets used by GNOME.
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::PathBuf,
    process::{Child, ChildStdout, Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};
struct Daemon {
    root: PathBuf,
    proc: Child,
    out: BufReader<ChildStdout>,
}
impl Daemon {
    fn new(config: &str) -> Self {
        static INDEX: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::current_dir().unwrap().join(format!("target/test-data-{}-{}", std::process::id(), INDEX.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join("config.toml"), config).unwrap();
        Self::start(root)
    }
    fn start(root: PathBuf) -> Self {
        let mut proc = Command::new(env!("CARGO_BIN_EXE_smoothd"))
            .arg("--stdio")
            .env("SMOOTH_HOME", &root)
            .env("HOME", &root)
            .env("LANG", "en_US.UTF-8")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let out = BufReader::new(proc.stdout.take().unwrap());
        Self { proc, out, root }
    }
    fn send(&mut self, msg: Value) -> Value {
        writeln!(self.proc.stdin.as_mut().unwrap(), "{msg}").unwrap();
        let mut buf = String::new();
        self.out.read_line(&mut buf).unwrap();
        let v: Value = serde_json::from_str(&buf).unwrap();
        assert!(v["error"].is_null(), "{}", v["error"]);
        v
    }
    fn load(&self, file: &str) -> String {
        fs::read_to_string(self.root.join(file)).unwrap()
    }
}
impl Drop for Daemon {
    fn drop(&mut self) {
        drop(self.proc.stdin.take());
        let _ = self.proc.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}
#[test]
fn private_selections_and_otp_never_persist_unpinned() {
    let mut d = Daemon::new("");
    for t in ["x-kde-passwordManagerHint", "application/x-secret", "application/x-keepass2"] {
        d.send(json!({"op":"clip","types":[t,"text/plain"],"text":"unwanted"}));
    }
    d.send(json!({"op":"state","notes":[{"id":11,"app":"Letters","body":"Your one time code is 324987"}],"new":11}));
    d.send(json!({"op":"clip","text":"Verification code: 487965"}));
    d.send(json!({"op":"clip","text":"keep this text"}));
    let disk = fs::read(d.root.join("stash.json")).unwrap();
    assert!(disk.starts_with(b"SmoothXC1"));
    for t in ["keep this text", "unwanted", "324987", "487965"] {
        assert!(!disk.windows(t.len()).any(|s| s == t.as_bytes()))
    }
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(fs::metadata(d.root.join("clipboard.key")).unwrap().permissions().mode() & 0o777, 0o600);
}
#[test]
fn large_file_lists_round_trip_in_order() {
    let mut d = Daemon::new("");
    let files: Vec<_> = (0..789).map(|i| format!("/tmp/Portfolio/📷 scan {i}.png")).collect();
    let v = d.send(json!([{"op":"clip","files":files},{"op":"open","key":"clips"},{"op":"key","key":"enter","ctrl":true}]));
    assert_eq!(v["effects"][0], json!(["copy",{"Files":files},false]));
    d.proc.kill().unwrap();
    d.proc.wait().unwrap();
    let mut restored = Daemon::start(d.root.clone());
    let v = restored.send(json!([{"op":"open","key":"clips"},{"op":"key","key":"enter","ctrl":true}]));
    assert_eq!(v["effects"][0], json!(["copy",{"Files":files},false]));
}
#[test]
fn disabled_primary_island_falls_back_to_floating_panel() {
    let mut d = Daemon::new("[bar]\norder=['cpu','apps']\nicon_size=90\nall_screens=true");
    let v = d.send(json!([{"op":"state","main":0,"screens":[[0,1920,1080],[1,1440,900]],"animations":false,"transparency":false},{"op":"open","key":"home","monitor":1}]));
    assert_eq!(v["theme"]["glass"], "solid");
    assert!(v["theme"]["motion"]["panel"].is_null());
    assert_eq!(v["bar"]["icon_size"], 32.);
    assert_eq!(v["bar"]["order"], json!(["cpu", "apps"]));
    assert!(v["keys"].as_array().unwrap().contains(&json!("1/Panel")));
    assert_eq!(d.send(json!({"op":"tick"}))["layers"], json!([]));
}
#[test]
fn switches_and_closes_real_window_ids() {
    let mut d = Daemon::new("");
    d.send(json!({"op":"state","wins":[{"hwnd":81,"title":"Music"},{"hwnd":42,"title":"Work","minimized":true}]}));
    let v = d.send(json!([{"op":"open","key":"switcher"},{"op":"key","key":"enter"}]));
    assert_eq!(v["effects"][0], json!(["activate", 42]));
    let v = d.send(json!([{"op":"open","key":"switcher"},{"op":"edit","key":"Filter","text":"mus"},{"op":"key","key":"delete"}]));
    assert_eq!(v["effects"][0], json!(["closeWindow", 81]));
}
#[test]
fn timer_and_events_use_separate_durable_files() {
    let mut d = Daemon::new("");
    for (key, text) in [("Agenda", "Dentist tomorrow 3pm"), ("Todo", "timer 1.5h")] {
        d.send(json!([{"op":"edit","key":key,"text":text},{"op":"submit","key":key}]));
    }
    let v: Value = serde_json::from_str(&d.load("timer.json")).unwrap();
    assert_eq!(v["total"], 5400);
    assert!(d.load("events.json").contains("Dentist"));
}
#[test]
fn all_locales_can_draw_each_panel() {
    let mut d = Daemon::new("");
    d.send(json!({"op":"state","main":0,"screens":[[0,1920,1080]]}));
    for lang in smooth_core::i18n::locales().iter().map(|l| l.code) {
        fs::write(d.root.join("config.toml"), format!("[general]\nlanguage='{lang}'")).unwrap();
        d.send(json!({"op":"reload"}));
        for panel in [
            "home",
            "todo",
            "notes",
            "month",
            "start",
            "clips",
            "clips-pictures",
            "quick",
            "tray",
            "sound",
            "wifi",
            "power",
            "bluetooth",
            "settings-general",
            "settings-look",
            "calendar",
            "vpn",
            "widget-gpu",
            "settings-islands",
            "settings-apps",
            "settings-quick",
            "settings-bar",
            "settings-home",
            "settings-search",
            "settings-alerts",
            "settings-keys",
            "settings-ai",
            "settings-feeds",
            "settings-privacy",
            "settings-about",
            "weather",
            "widget-memory",
            "widget-cpu",
            "widget-network",
            "widget-disk",
            "widget-ai",
            "widget-github",
            "widget-screentime",
            "widget-wallpaper",
            "switcher",
        ] {
            let v = d.send(json!([{"op":"close"},{"op":"open","key":panel}]));
            assert!(v["panel"].is_string(), "{lang} / {panel}");
        }
    }
}

#[test]
fn edge_only_mode_does_not_reveal_for_passive_updates() {
    let mut d = Daemon::new("[bar]\norder=['disk','memory','cpu','apps','pill','status','ai']\nhide='always'");
    let out = d.send(json!({"op":"state","main":0,"screens":[[0,1920,1080]],"osd":true,"level":0.7}));
    assert_eq!(out["transient"], false);
    let left = |key: &str| out["layers"].as_array().unwrap().iter().find(|l| l["slot"] == key).unwrap()["r"][0].as_f64().unwrap();
    assert!(left("Apps") < left("Pill") && left("Pill") < left("Status"));
    let otp = d.send(json!({"op":"state","notes":[{"id":1,"app":"Mail","body":"Your verification code is 195307"}],"new":1}));
    assert_eq!(otp["transient"], false);
    let opened = d.send(json!({"op":"open","key":"settings-look"}));
    assert_eq!(opened["panel"], "Preferences(Look)");
    let closed = d.send(json!({"op":"close"}));
    assert!(closed["panel"].is_null());
    fs::write(d.root.join("config.toml"), "[bar]\nhide='covered'").unwrap();
    assert_eq!(d.send(json!({"op":"reload"}))["transient"], true);
}

#[test]
fn settings_crossfade_requires_focus_transfer() {
    let mut d = Daemon::new("");
    let init = d.send(json!({"op":"state","main":0,"screens":[[0,1920,1080]],"animations":true}));
    let enter = &init["theme"]["motion"]["enter"];
    assert!(enter.as_u64().unwrap() > 0);
    let legacy = d.send(json!({"op":"open","key":"settings"}));
    assert_eq!(legacy["theme"]["motion"]["enter"], 0);
    let closed = d.send(json!({"op":"close"}));
    assert_eq!(&closed["theme"]["motion"]["enter"], enter);
    let updated = d.send(json!([{"op":"state","panelFocusTransfer":true},{"op":"open","key":"settings-bar"}]));
    assert_eq!(&updated["theme"]["motion"]["enter"], enter);
}

#[test]
fn larger_ui_paints_at_native_resolution_and_keeps_hit_areas_aligned() {
    let mut d = Daemon::new("[general]\nsize='larger'\n[bar]\norder=['apps','pill','status']");
    let v = d.send(json!([{"op":"state","main":0,"screens":[[0,1920,1080]]},{"op":"open","key":"settings-bar"}]));
    assert_eq!(v["scale"], 1);
    assert_eq!(v["theme"]["density"], 1.25);
    let layers = v["layers"].as_array().unwrap();
    let panel = layers.iter().find(|l| l["slot"] == "Panel").unwrap();
    assert_eq!(panel["r"], json!([410., 138., 1100., 775.]));
    let status = layers.iter().find(|l| l["slot"] == "Status").unwrap();
    assert_eq!(status["r"][3], 50.);
    assert_eq!(status["content"]["spots"][0]["r"][3], 40.);
    let home = d.send(json!({"op":"open","key":"todo"}));
    let pill = home["layers"].as_array().unwrap().iter().find(|l| l["slot"] == "Pill").unwrap();
    assert_eq!(pill["r"][2], 570.);
    // Empty lists start compact and grow as events and tasks are added.
    assert_eq!(pill["r"][3], 738.);
}

#[test]
fn home_drag_requires_frontend_focus_support_but_copy_always_works() {
    let mut d = Daemon::new("");
    let row = |v: &Value| {
        let home = v["layers"].as_array().unwrap().iter().find(|l| l["view"] == "Home").unwrap();
        home["body"]["content"]["spots"].as_array().unwrap().iter().find(|s| s["label"].as_str().unwrap().contains("sample row")).unwrap().clone()
    };
    let legacy = d.send(json!([
        {"op":"state","main":0,"screens":[[0,1920,1080]]},
        {"op":"clip","text":"sample row"},{"op":"open","key":"home"}
    ]));
    let item = row(&legacy);
    assert!(item["take"].is_null());
    let copy = d.send(json!({"op":"hit","key":"0/Pill","id":item["id"],"button":1}));
    assert_eq!(copy["panel"], "Home");
    assert_eq!(copy["effects"][0], json!(["copy",{"Text":"sample row"},false]));
    let current = d.send(json!({"op":"state","dragFocusTransfer":true}));
    assert!(row(&current)["take"].is_u64());
}

#[test]
fn first_notification_is_actionable_without_a_second_one() {
    let mut d = Daemon::new("[bar]\nhide='always'");
    let out = d.send(json!({"op":"state","main":0,"screens":[[0,1920,1080]],"new":37,"notes":[{"id":37,"title":"Specific chat","app":"Discord","aumid":"discord.desktop","body":"First message"}]}));
    assert_eq!(out["transient"], false);
    let pill = out["layers"].as_array().unwrap().iter().find(|l| l["slot"] == "Pill").unwrap();
    let item = pill["content"]["spots"].as_array().unwrap().iter().find(|s| s["label"].as_str().unwrap_or("").contains("First message")).unwrap();
    let click = d.send(json!({"op":"hit","key":pill["key"],"id":item["id"],"button":1}));
    assert_eq!(click["effects"], json!([["notification", 37]]));
}

#[test]
fn zones_and_edge_positions_survive_profile_reload() {
    let mut d = Daemon::new("[bar]\norder=['apps','pill','status']\nedge='right'");
    let out = d.send(json!([{"op":"state","main":0,"screens":[[0,1920,1080]]},{"op":"zone","key":"Apps","to":"left"},{"op":"zone","key":"Status","to":"right"},{"op":"open","key":"quick"}]));
    assert!(out["keys"].as_array().unwrap().contains(&json!("0/Panel")));
    let layers = out["layers"].as_array().unwrap();
    for slot in ["Apps", "Pill", "Status"] {
        let r = &layers.iter().find(|l| l["slot"] == slot).unwrap()["r"];
        assert!(r[0].as_f64().unwrap() > 1800.);
    }
    let saved = d.send(json!({"op":"reload"}));
    assert_eq!(saved["bar"]["left"], json!(["apps"]));
    assert_eq!(saved["bar"]["right"], json!(["status"]));
    assert_eq!(saved["bar"]["order"], json!(["pill"]));
}

#[test]
fn settings_export_import_and_invalid_input() {
    let mut d = Daemon::new("[bar]\nedge='left'");
    let backup = d.root.join("portable.toml");
    d.send(json!({"op":"exportSettings","path":backup}));
    fs::write(d.root.join("config.toml"), "[bar]\nedge='top'").unwrap();
    assert_eq!(d.send(json!({"op":"reload"}))["bar"]["edge"], "top");
    assert_eq!(d.send(json!({"op":"importSettings","path":backup}))["bar"]["edge"], "left");
    fs::write(&backup, "[bar\n").unwrap();
    assert_eq!(d.send(json!({"op":"importSettings","path":backup}))["bar"]["edge"], "left");
}

#[test]
fn plaintext_clipboard_upgrades_and_authentication_failure_preserves_original() {
    let mut d = Daemon::new("");
    d.send(json!({"op":"tick"}));
    d.proc.kill().unwrap();
    d.proc.wait().unwrap();
    let path = d.root.join("stash.json");
    fs::write(&path, br#"{"items":[{"id":1,"kind":{"Text":"old row"}}],"next":2}"#).unwrap();
    let mut upgraded = Daemon::start(d.root.clone());
    let v = upgraded.send(json!([{"op":"open","key":"clips"},{"op":"key","key":"enter","ctrl":true}]));
    assert_eq!(v["effects"][0], json!(["copy",{"Text":"old row"},false]));
    let mut bytes = fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"SmoothXC1"));
    upgraded.proc.kill().unwrap();
    upgraded.proc.wait().unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    fs::write(&path, &bytes).unwrap();
    let mut recovered = Daemon::start(d.root.clone());
    recovered.send(json!({"op":"tick"}));
    let backup = fs::read_dir(&d.root).unwrap().flatten().find(|e| e.file_name().to_string_lossy().starts_with("stash-unreadable")).unwrap();
    assert_eq!(fs::read(backup.path()).unwrap(), bytes);
}

#[test]
fn settings_search_and_forced_rtl() {
    let mut d = Daemon::new("");
    let out = d.send(json!([{"op":"state","main":0,"screens":[[0,1920,1080]]},{"op":"open","key":"settings"},{"op":"edit","key":"Find","text":"battery"}]));
    assert!(out["layers"].to_string().to_lowercase().contains("battery"));
    fs::write(d.root.join("config.toml"), "[general]\nlanguage='ar'").unwrap();
    let out = d.send(json!({"op":"reload"}));
    assert_eq!(out["theme"]["rtl"], true);
}

#[test]
fn start_pins_can_be_grouped_by_dragging() {
    let mut d = Daemon::new("[bar]\npins=['first.desktop','second.desktop']\nstart_pins=['first.desktop','second.desktop']");
    let frame = d.send(json!([{"op":"state","main":0,"screens":[[0,1920,1080]],"apps":[{"id":"first.desktop","name":"First"},{"id":"second.desktop","name":"Second"}]},{"op":"open","key":"start"}]));
    let layer = frame["layers"].as_array().unwrap().iter().find(|l| l["view"] == "Start").unwrap();
    let tiles: Vec<_> = layer["body"]["content"]["spots"].as_array().unwrap().iter().filter(|s| s["tile"] == true).collect();
    assert_eq!(tiles.len(), 2);
    let grouped = d.send(json!({"op":"startDrop","key":layer["key"],"id":tiles[0]["id"],"target":tiles[1]["id"],"group":true}));
    let pins = grouped["bar"]["start_pins"].as_array().unwrap();
    assert_eq!(pins.len(), 1);
    assert!(pins[0].is_object());
}

#[test]
fn switcher_filters_to_selected_monitor_even_after_typing() {
    let mut d = Daemon::new("[switcher]\nthis_screen=true\n[bar]\nall_screens=true");
    let out=d.send(json!([{"op":"state","main":0,"screens":[[0,1920,1080],[1,1440,900]],"wins":[{"hwnd":9,"title":"Window one","monitor":0},{"hwnd":42,"title":"Window two","monitor":1}]},{"op":"open","key":"switcher","monitor":1},{"op":"edit","key":"Filter","text":"window"},{"op":"key","key":"enter"}]));
    assert_eq!(out["effects"][0], json!(["activate", 42]));
}

#[test]
fn keyboard_indicator_obeys_status_settings_and_reload() {
    let mut d = Daemon::new("[bar]\norder=['pill','status']\n[status]\nkeyboard='auto'");
    let us = json!({"id":0,"short":"en","name":"English (US)"});
    let fr = json!({"id":1,"short":"fr","name":"French"});
    let has_indicator = |frame: &Value| {
        let status = frame["layers"].as_array().unwrap().iter().find(|l| l["slot"] == "Status").unwrap();
        status["content"]["spots"].as_array().unwrap().iter().any(|s| s["label"].as_str().is_some_and(|label| label.contains("Keyboard language")))
    };
    let one = d.send(json!({"op":"state","main":0,"screens":[[0,1920,1080]],"layout":0,"layouts":[us]}));
    assert!(!has_indicator(&one));
    let two = d.send(json!({"op":"state","layouts":[us,fr],"layout":1}));
    assert!(has_indicator(&two));
    assert_eq!(two["transient"], true);
    let config = d.root.join("config.toml");
    fs::write(&config, "[status]\nkeyboard='never'").unwrap();
    let hidden = d.send(json!({"op":"reload"}));
    assert!(!has_indicator(&hidden));
    assert_eq!(hidden["transient"], false);
    assert_eq!(d.send(json!({"op":"state","layout":0}))["transient"], false);
    fs::write(config, "[status]\nkeyboard='always'\nkeyboard_pill=false").unwrap();
    assert!(has_indicator(&d.send(json!({"op":"reload"}))));
    assert_eq!(d.send(json!({"op":"state","layout":1}))["transient"], false);
}
