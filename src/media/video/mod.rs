//! Reading of `.insv` videos with ffmpeg, one step per file:
//! `layout` finds where the images of the two lenses are, `source` opens one stream with its
//! decoder, `reader` (all the frames in order) and `stills` (single ones) deliver `frame`s,
//! which `convert` prepares.

mod check;
mod convert;
mod details;
#[cfg(test)]
pub mod faults;
mod fit;
mod frame;
mod layout;
mod pace;
mod reader;
mod source;
mod stills;

use ffmpeg_next as ffmpeg;

pub use details::{Details, fps_text};
pub use fit::LENS_DEGREES;
pub use frame::{CardPicture, Frame, Picture};
pub use layout::{proxy, size_and_duration};
pub use reader::{Decoding, Next, SteadyReader, VideoReader};
pub use source::Hardware;
pub use stills::StillReader;

/// Initializes ffmpeg (must be called once at startup).
pub fn init() -> Result<(), ffmpeg::Error> {
    ffmpeg::init()
}

/// A path given to a test in an environment variable.
#[cfg(test)]
fn env_path(name: &str) -> std::path::PathBuf {
    std::env::var(name).unwrap_or_else(|_| panic!("missing {name}")).into()
}
