//! Everything the shell decides without asking Windows. All of it is unit-tested.
pub mod agents;
pub mod bookmarks;
pub mod bubble;
pub mod calc;
pub mod codes;
pub mod command;
pub mod config;
pub mod date;
pub mod edit;
pub mod feeds;
pub mod habit;
pub mod i18n;
pub mod ics;
pub mod index;
pub mod layout;
pub mod looks;
pub mod query;
pub mod quickadd;
pub mod release;
pub mod removal;
pub mod search;
pub mod slash;
pub mod stash;
pub mod store;
pub mod tasks;
pub mod toast;
pub mod tray_menu;
pub mod usage;

pub use smooth_shapes::{color, geom, rect, Rect};

/// The one place the product name lives.
pub const APP: &str = "Smooth";
