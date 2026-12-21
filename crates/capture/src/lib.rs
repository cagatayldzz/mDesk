//! Screen capture and video coding: H.264 from the hardware encoder on the way out, a software decoder on the way in.

mod decoder;
mod encoder;
mod screen;

pub use decoder::{Decoder, Picture};
pub use encoder::Encoder;
pub use screen::{screen_access, MainDisplay};
