//! Following a subject: from its box in one frame, where it is in the frames after it. It never
//! decides by itself that the subject is lost: whoever looks at the result does.
//! `crop` draws the picture around the subject, `tracker` finds the subject in it, `path` makes
//! keyframes out of where it was, `job` does all this in the background while the video plays.

/// Two times closer than this are the same frame (seconds).
const SAME_FRAME: f64 = 0.005;

mod crop;
mod job;
mod path;
mod tracker;

pub use job::{Following, Request};
pub use tracker::{Subject, Trust};
#[cfg(test)]
pub use {path::{keyframes, smooth_path}, tracker::Found};
