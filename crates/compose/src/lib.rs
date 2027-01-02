//! The drawing side of the shell. Containers live in the system compositor, which animates
//! them on its own; what is inside them is painted with Direct2D only when it changes.
pub mod art;
pub mod effect;
pub mod gfx;
pub mod glass;
pub mod painter;
pub mod parts;
pub mod play;
pub mod reading;
mod springs;
pub mod thumbs;

pub use art::{Art, Picture};
pub use gfx::{Gfx, Layer};
pub use glass::{Backdrop, Glass, GlassStyle, Shape};
pub use painter::{Align, Bitmap, Painter, TextStyle};
pub use springs::{let_go, rest};
pub use thumbs::Thumbs;
