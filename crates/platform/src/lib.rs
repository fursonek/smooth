//! Everything the shell asks of Windows, one module per feature.
//!
//! Slow or blocking calls run on worker threads and report back through a `Post` closure.
//! Nothing here knows about the interface.
pub mod address;
pub mod admin;
pub mod agents;
pub mod apps;
pub mod ask;
pub mod audio;
pub mod badges;
pub mod batteryhub;
pub mod calendars;
pub mod clipboard;
pub mod copilot;
mod counters;
pub mod desks;
pub mod discord;
pub mod display;
pub mod downloads;
pub mod drives;
pub mod engine;
pub mod fetch;
pub mod files;
mod gpu;
pub mod hand;
mod headset;
pub mod hotspot;
pub mod image;
pub mod indicator;
pub mod jumps;
pub mod keyboard;
pub mod keys;
pub mod media;
pub mod memory;
pub mod net;
pub mod night;
pub mod notify;
pub mod ocr;
pub mod opencode;
pub mod pip;
pub mod place;
pub mod power;
pub mod privacy;
pub mod quiet;
pub mod scale;
pub mod security;
pub mod shells;
pub mod spotify;
pub mod sqlite;
pub mod stats;
pub mod storage;
pub mod taskbar;
pub mod torrent;
pub mod tray;
pub mod updates;
pub mod util;
pub mod vault;
pub mod vpn;
pub mod wallpaper;
pub mod web;
pub mod winrust;
pub mod wins;

use std::sync::Arc;

/// How a worker thread reports back.
pub type Post<T> = Arc<dyn Fn(T) + Send + Sync>;

pub use windows::core::{Error, Result};
