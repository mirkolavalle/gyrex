//! Reframing with keyframes: the framing of the flat view (yaw, pitch, roll, fov) at chosen
//! times of a video, interpolated between them, and saved per video. Data and math only.
//! `follow` finds where a subject goes, to make keyframes out of it.

mod curve;
pub mod follow;
mod keyframes;
mod store;

pub use curve::Curve;
pub use keyframes::{Followed, Framing, Keyframe, Keyframes};
pub use store::{data_root, file_in, follow_rename, load, save};
