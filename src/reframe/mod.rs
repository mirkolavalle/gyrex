//! Reframing with keyframes: the framing of the flat view (yaw, pitch, roll, fov) at chosen
//! times of a video, interpolated between them. Data and math only; saved per video.

mod curve;
mod keyframes;
mod store;

pub use curve::Curve;
pub use keyframes::{Framing, Keyframe, Keyframes};
pub use store::{data_root, file_in, load, save};
