//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod address;
pub mod agents;
pub mod applist;
pub mod banner;
pub mod batteryhub;
pub mod blink;
pub mod bluetooth;
pub mod bubble;
pub mod calc;
pub mod calendars;
pub mod codes;
pub mod config;
pub mod copilot;
pub mod counters;
pub mod date;
pub mod discord;
pub mod downloads;
pub mod edit;
pub mod engine;
pub mod feeds;
pub mod fetch;
pub mod finger;
pub mod flow;
pub mod games;
pub mod gpu;
pub mod habits;
pub mod hush;
pub mod i18n;
pub mod icons;
pub mod ics;
pub mod jumps;
pub mod keyboard;
pub mod layout;
pub mod looks;
pub mod lyrics;
pub mod night;
pub mod qr;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod scale;
pub mod search;
pub mod secrets;
pub mod spotify;
pub mod start;
pub mod stash;
pub mod stats;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod torrent;
pub mod tray_menu;
pub mod tray_refresh;
pub mod updates;
pub mod usage;
pub mod video;
pub mod wheel;
pub mod winrust;

pub use smooth_shapes::{color, geom, rect, Rect};

/// What the program is called among files, in the registry and in `--version`. Settings and updates are found by it, so it stays.
pub const APP: &str = "Smooth";
/// What people read: this version is a part of Uni Launcher.
pub const TITLE: &str = "Uni Launcher";
/// Where it must not be taken for the launcher itself, which has versions of its own and is removed on its own.
pub const TASKBAR: &str = "Uni Launcher taskbar";
