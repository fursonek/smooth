//! A small, self-contained display driver for a TURZX / Turing Smart Screen 3.5 inch screen.
//!
//! The display is a USB serial device that understands the classic Turing bitmap protocol. Everything here is native
//! Rust: the port is driven through the Windows serial API, the picture is drawn with GDI and the widgets read the
//! same Windows performance counters Smooth already uses.
mod proto;
mod render;
mod worker;

pub use render::{render, DiskReading, FrameData, GpuReading};
pub use worker::{State, Status, Worker};
