//! The device code of Battery Hub: <https://github.com/battery-hub/battery-hub>, MIT. It is in `vendor`, unchanged; what is ours is here.
//! It is a second opinion: only devices that nobody else knows are asked with it.
// What is in `vendor` is written in the way of its authors, and has more than is used here.
#![allow(dead_code, unused_imports, clippy::all)]

#[rustfmt::skip]
#[path = "../vendor/cable.rs"]
mod cable;
#[rustfmt::skip]
#[path = "../vendor/card.rs"]
mod card;
#[rustfmt::skip]
#[path = "../vendor/device.rs"]
mod device;
#[rustfmt::skip]
#[path = "../vendor/drivers/mod.rs"]
mod drivers;
#[rustfmt::skip]
#[path = "../vendor/hid.rs"]
mod hid;
#[rustfmt::skip]
#[path = "../vendor/icons.rs"]
mod icons;
#[rustfmt::skip]
#[path = "../vendor/identity.rs"]
mod identity;
#[rustfmt::skip]
#[path = "../vendor/log.rs"]
mod log;
#[rustfmt::skip]
#[path = "../vendor/reader.rs"]
mod reader;
#[rustfmt::skip]
#[path = "../vendor/unconfirmed.rs"]
mod unconfirmed;
#[rustfmt::skip]
#[path = "../vendor/win/mod.rs"]
mod win;
#[rustfmt::skip]
#[path = "../vendor/types.rs"]
mod types;
mod support;
// Only its tests want this.
#[cfg(test)]
#[rustfmt::skip]
#[path = "../vendor/diagnostics.rs"]
mod diagnostics;
mod system;

// The names it knows them by.
pub(crate) use device::{Channel, LogicalDevice, Profile, Receiver};
pub(crate) use hid::Hid;
pub(crate) use types::{Model, Parts, Reading, Res};

mod look;
pub use look::{Device, More};
