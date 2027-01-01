//! Linux platform records consumed by the shared views. Window handles are
//! Meta.Window stable sequence numbers, application IDs are desktop IDs.
use serde::Deserialize;
use std::time::Instant;
macro_rules! record {
    ($name:ident { $($k:ident : $t:ty),* $(,)? }) => {
        #[derive(Clone,Debug,PartialEq,Default,serde::Deserialize)]
        #[serde(default)]
        pub struct $name {$(pub $k:$t),*}
    }
}
pub mod apps {
    use smooth_core::removal::Remove;
    #[derive(Clone, Debug, Default, serde::Deserialize)]
    #[serde(default)]
    pub struct App {
        pub id: String,
        pub name: String,
        pub target: String,
        pub place: String,
        pub folder: String,
        #[serde(skip)]
        pub remove: Remove,
    }
}
pub mod wins {
    record!(Win { hwnd: isize, title: String, aumid: String, exe: String, pid: u32, minimized: bool, monitor: isize });
}
pub mod files {
    record!(Hit { name: String, path: String, folder: bool });
}
pub mod image {
    record!(Pixels{w:u32,h:u32,bgra:Vec<u8>});
}
pub mod tray {
    #[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
    pub enum Pace {
        Going,
        Paused,
        Failed,
    }
    #[derive(Clone, Copy, Debug, PartialEq, serde::Deserialize)]
    pub struct Progress {
        pub percent: u8,
        pub pace: Pace,
    }
    record!(Icon{hwnd:isize, uid:u32, pin_key:String,tip:String,image:Option<std::sync::Arc<super::image::Pixels>>,hidden:bool});
    impl Icon {
        pub fn available(&self) -> bool {
            !self.hidden && !self.pin_key.is_empty()
        }
    }
}
pub mod privacy {
    record!(InUse{microphone:Vec<String>,camera:Vec<String>});
}
pub mod audio {
    pub const BANDS: usize = 5;
    record!(Device { id: String, name: String, headphones: bool });
    record!(Session { exe: String, volume: f32, muted: bool, playing: bool });
    record!(Sound{quiet:Option<bool>,volume:f32,muted:bool,device:String,devices:Vec<Device>,sessions:Vec<Session>});
}
pub mod media {
    use super::*;
    #[derive(Debug, Clone, Deserialize)]
    pub struct Track {
        pub app: String,
        pub title: String,
        pub artist: String,
        pub playing: bool,
        pub position: f64,
        pub duration: f64,
        #[serde(skip, default = "Instant::now")]
        pub at: Instant,
        pub can_next: bool,
        pub can_prev: bool,
        pub can_seek: bool,
        #[serde(skip)]
        pub cover: Option<super::image::Pixels>,
        pub sources: usize,
        pub source: Option<usize>,
    }
    impl Track {
        pub fn now(&self) -> f64 {
            let p = self.position + if self.playing { self.at.elapsed().as_secs_f64() } else { 0. };
            if self.duration > 0. {
                p.min(self.duration)
            } else {
                p
            }
        }
    }
    #[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
    pub enum Button {
        Previous,
        Play,
        Pause,
        Next,
    }
    #[derive(Debug, Clone, PartialEq, serde::Serialize)]
    pub enum Cmd {
        Toggle,
        Next,
        Prev,
        Seek(f64),
        Source(usize),
        Preview(u64, Button),
    }
    record!(Player { key: u64, app: String, playing: bool, can_play_pause: bool, can_prev: bool, can_next: bool });
}
pub mod notify {
    record!(Face { path: String, round: bool });
    record!(Note{id:u32,app:String,aumid:String,title:String,body:String,at:i64,face:Option<Face>,click:Option<String>,source:Option<String>,tray:Option<super::tray::Icon>,asks:bool});
    impl Note {
        pub fn whole_sender(&self) -> String {
            self.source.as_ref().map_or_else(|| self.app.clone(), |s| format!("{} · {s}", self.app))
        }
    }
}
pub mod power {
    record!(Battery{percent:u8,charging:bool,plugged:bool,saver:bool,minutes:Option<u32>});
    impl Copy for Battery {}
    #[derive(Debug, Clone, Copy, PartialEq, serde::Deserialize)]
    pub enum Mode {
        Efficiency,
        Balanced,
        Performance,
    }
    record!(Screen { monitor: isize, level: f32 });
    record!(Plan { id: u128, name: String, active: bool });
}
pub mod net {
    record!(Wifi { ssid: String, signal: u32, secure: bool, known: bool, connected: bool, profile: String });
    pub use smooth_core::bluetooth::{Bluetooth, DeviceKind};
    #[derive(Clone, Copy, Debug, Default, PartialEq, serde::Deserialize)]
    pub struct Asked {
        pub device: u128,
        pub connect: bool,
        pub failed: bool,
    }
    impl Net {
        pub fn asked(&self, d: &Bluetooth) -> Option<Asked> {
            self.asked.iter().find(|a| a.device == d.container).copied()
        }
    }
    fn devices<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Bluetooth>, D::Error> {
        use serde::Deserialize;
        record!(Item{name:String,connected:bool,battery:Option<u8>,kind:String,container:u128,audio:bool});
        Ok(Vec::<Item>::deserialize(d)?
            .into_iter()
            .map(|i| Bluetooth {
                name: i.name,
                connected: i.connected,
                battery: i.battery,
                container: i.container,
                audio: i.audio,
                kind: match i.kind.as_str() {
                    "headphones" | "headset" => DeviceKind::Headphones,
                    "speaker" => DeviceKind::Speaker,
                    "keyboard" => DeviceKind::Keyboard,
                    "mouse" => DeviceKind::Mouse,
                    "gamepad" => DeviceKind::Gamepad,
                    "phone" => DeviceKind::Phone,
                    _ => DeviceKind::Other,
                },
            })
            .collect())
    }
    #[derive(Clone, Debug, PartialEq, Default, serde::Deserialize)]
    #[serde(default)]
    pub struct Net {
        pub online: bool,
        pub name: String,
        pub wireless: bool,
        pub bars: u8,
        pub wifi: Option<bool>,
        pub bluetooth: Option<bool>,
        pub networks: Vec<Wifi>,
        pub scanning: bool,
        pub blocked: bool,
        pub failed: Option<String>,
        #[serde(deserialize_with = "devices")]
        pub devices: Vec<Bluetooth>,
        pub asked: Vec<Asked>,
        pub airplane: Option<bool>,
        pub flight: bool,
        pub hotspot: Option<bool>,
        pub vpns: Vec<super::vpn::Vpn>,
        pub dialing: Option<(String, bool)>,
        pub joining: Option<String>,
    }
}
pub mod stats {
    record!(Disk { letter: char, label: String, free: u64, total: u64, busy: f32 });
    impl Disk {
        pub fn name(&self) -> String {
            self.label.clone()
        }
    }
    pub use smooth_core::stats::{By, Process};
    pub fn may_end(p: &Process) -> bool {
        !p.all.is_empty()
    }
    record!(Gpu{id:u64,name:String,load:f32,used:u64,total:u64,celsius:Option<f32>});
    record!(Adapter { id: String, name: String });
    record!(Stats{uptime:i64,adapter:String,gpus:Vec<Gpu>,cpu:f32,mem_used:u64,mem_total:u64,disks:Vec<Disk>,down:f64,up:f64});
}
pub mod icons {
    pub const BIG: &str = "big:";
    pub const FACE: &str = "face:";
}
pub mod jobs {
    record!(Found{asked:[super::ask::Outcome;2],copilot:bool,opencode:bool,orca:Option<usize>,codex_since:Option<i64>,t3:Option<usize>,claude:bool,own:Vec<usize>});
}
pub mod util {
    record!(Monitor { id: isize, name: String, x: i32, y: i32, w: i32, h: i32, scale: f32, primary: bool });
    record!(MonitorName { path: String, label: String });
    pub fn thousand_points() -> bool {
        decimal_comma()
    }
    pub fn system(n: &str) -> String {
        match n {
            "taskmgr.exe" => "/usr/bin/gnome-system-monitor",
            "cmd.exe" | "wt.exe" => "/usr/bin/xdg-terminal-exec",
            "explorer.exe" => "/usr/bin/nautilus",
            "devmgmt.msc" => "ms-settings:devices",
            "diskmgmt.msc" => "gnome-disks",
            "eventvwr.msc" => "gnome-logs",
            "services.msc" => "ms-settings:appsfeatures",
            _ => "ms-settings:",
        }
        .into()
    }
    pub fn files() -> String {
        system("explorer.exe")
    }
    pub fn short_date(d: smooth_core::date::Date) -> String {
        format!("{:02}/{:02}/{}", d.d, d.m, d.y)
    }
    use std::{
        env,
        path::{Path, PathBuf},
        time::SystemTime,
    };
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub struct SystemLook {
        pub dark: bool,
        pub transparency: bool,
        pub animations: bool,
        pub h24: bool,
        pub language: &'static str,
        pub accent: Option<u32>,
    }
    pub fn file_stem(id: &str) -> String {
        Path::new(id.rsplit('\\').next().unwrap_or(id)).file_stem().unwrap_or_default().to_string_lossy().into()
    }
    pub fn now() -> i64 {
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default().as_secs() as i64
    }
    pub fn local(t: i64) -> i64 {
        // localtime_r uses the offset at the event, including DST.
        unsafe {
            let mut tm = std::mem::zeroed();
            if libc::localtime_r(&t, &mut tm).is_null() {
                t
            } else {
                t.saturating_add(tm.tm_gmtoff)
            }
        }
    }
    pub fn local_now() -> i64 {
        local(now())
    }
    pub fn decimal_comma() -> bool {
        smooth_core::i18n::decimal_comma()
    }
    pub fn home() -> PathBuf {
        PathBuf::from(env::var_os("HOME").expect("HOME"))
    }
    pub fn xdg(key: &str, fallback: &str) -> PathBuf {
        env::var_os(key).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| home().join(fallback))
    }
    fn smooth(key: &str, fallback: &str) -> PathBuf {
        env::var_os("SMOOTH_HOME").filter(|s| !s.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(|| xdg(key, fallback).join("smooth"))
    }
    pub fn data_dir() -> PathBuf {
        smooth("XDG_DATA_HOME", ".local/share")
    }
    pub fn config_dir() -> PathBuf {
        smooth("XDG_CONFIG_HOME", ".config")
    }
}

pub fn label(text: &'static str) -> &'static str {
    use std::{
        collections::HashMap,
        sync::{LazyLock, Mutex},
    };
    // Only the finite set of translated resource labels reaches this cache.
    static LABELS: LazyLock<Mutex<HashMap<&'static str, &'static str>>> = LazyLock::new(Default::default);
    if !text.contains("Windows") {
        return text;
    }
    let mut known = LABELS.lock().unwrap();
    known.entry(text).or_insert_with(|| Box::leak(text.replace("Windows taskbar", "Ubuntu Dock").replace("Windows", "GNOME").into_boxed_str()))
}

pub mod badges {
    pub type Numbers = std::collections::HashMap<String, String>;
}
pub mod desks {
    record!(Desk { id: String, name: String });
    record!(Desks{all:Vec<Desk>,shown:usize});
}
pub mod drives {
    record!(Drive{number:u32,disks:Vec<super::stats::Disk>});
    impl Drive {
        pub fn name(&self) -> String {
            self.disks.iter().map(|d| d.name()).collect::<Vec<_>>().join(", ")
        }
        pub fn free(&self) -> Option<u64> {
            self.disks.first().map(|d| d.free)
        }
    }
}
pub mod vpn {
    pub const PAGE: &str = "ms-settings:network-vpn";
    record!(Vpn { name: String, connected: bool });
}
pub mod hotspot {
    pub const PAGE: &str = "ms-settings:network-mobilehotspot";
}
pub mod ask {
    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Who {
        Claude,
        Codex,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize, Default)]
    pub enum Outcome {
        #[default]
        None,
        Limits,
        Missing,
        Old,
        Silent,
        Nothing,
        Spent,
    }
}
pub mod keyboard {
    record!(Layout { id: isize, name: String, short: String, language: String, region: String });
    #[derive(Default, Clone, Debug)]
    pub struct Now {
        pub id: isize,
        pub layouts: Vec<Layout>,
        pub visible: bool,
        pub sign: Option<&'static str>,
        pub refused: bool,
    }
    impl Now {
        pub fn layout(&self) -> Option<&Layout> {
            if !self.visible {
                return None;
            }
            self.layouts.iter().find(|l| l.id == self.id)
        }
    }
}
