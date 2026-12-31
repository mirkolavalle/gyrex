//! Reframing with keyframes: the framing of the flat view (yaw, pitch, roll, fov) at chosen
//! times of a video, interpolated between them, and saved per video. Data and math only.
//! `follow` finds where a subject goes, to make keyframes out of it.

mod curve;
pub mod follow;
mod keyframes;
mod moves;
mod store;

pub use curve::Curve;
pub use moves::{MOVES, Move, scene};
pub use keyframes::{Followed, Framing, Keyframe, Keyframes};
pub use store::{data_root, follow_rename, load, read_edit, save, write_edit};
#[cfg(test)]
pub use store::file_in;
