//! Reading of `.insv` videos with ffmpeg, one step per file:
//! `layout` finds where the images of the two lenses are, `source` opens one stream with its
//! decoder, `reader` (all the frames in order) and `keyframes` (single ones) deliver `frame`s,
//! which `convert` prepares.

mod convert;
#[cfg(test)]
pub mod faults;
mod frame;
mod keyframes;
mod layout;
mod reader;
mod source;

use ffmpeg_next as ffmpeg;

pub use frame::{CardPicture, Frame, Picture};
pub use keyframes::KeyframeReader;
pub use layout::proxy;
pub use reader::{Next, SteadyReader, VideoReader};
pub use source::Hardware;

/// Initializes ffmpeg (must be called once at startup).
pub fn init() -> Result<(), ffmpeg::Error> {
    ffmpeg::init()
}

/// A path given to a test in an environment variable.
#[cfg(test)]
fn env_path(name: &str) -> std::path::PathBuf {
    std::env::var(name).unwrap_or_else(|_| panic!("missing {name}")).into()
}
