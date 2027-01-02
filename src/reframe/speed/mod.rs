//! The speed changes of a video: the parts that go faster or slower than they were recorded. Marked like
//! the export ranges, with the same rules (`marks`), each with its rate. Data and math only; times are
//! always those of the recording.
//! `rate` is how fast, and what the frames of a video allow; `changes` the changes of a video; `store`
//! saves them; `ramp` how one goes from start to end; `timing` from the time of the recording to that of who
//! watches.

mod changes;
mod ramp;
mod rate;
mod store;
mod timing;

pub use changes::{Change, Speed, Speeds};
pub use rate::Rate;
pub use store::{load, save};
#[cfg(test)]
pub use timing::FADE;
pub use timing::Turns;
