//! Single keyframes at chosen times: thumbnails and timeline.

use std::path::Path;

use ffmpeg::codec::threading;
use ffmpeg_next as ffmpeg;

use super::frame::{Frame, compose};
use super::layout::find_sources;
use super::source::{Hardware, Source};
use crate::tr;

/// Decodes single keyframes at chosen times. In the app the work beside playback goes through
/// `background`, which keeps only one of these open.
pub struct KeyframeReader {
    /// `[left, right]` for composed layouts, one source otherwise.
    sources: Vec<Source>,
}

impl KeyframeReader {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with(path, Hardware::Background)
    }

    fn open_with(path: &Path, hw: Hardware) -> Result<Self, String> {
        // a single keyframe at a time: slice threading (frame threading would not help)
        let sources = find_sources(path)?
            .iter()
            .map(|s| Source::open(s, threading::Type::Slice, hw))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { sources })
    }

    /// Decodes the keyframe at or before second `t`. With two images both come from the same
    /// instant: if their keyframes differ, the one behind is decoded forward up to the other.
    pub fn keyframe(&mut self, t: f64) -> Result<Option<Frame>, String> {
        let [left, right] = &mut self.sources[..] else {
            return self.sources[0].keyframe(t);
        };
        let tolerance = right.frame_period * 0.5;
        let (Some(mut a), Some(mut b)) = (left.keyframe(t)?, right.keyframe(t)?) else {
            return Ok(None);
        };
        if (a.time - b.time).abs() > tolerance {
            if a.time < b.time {
                a = left.frame_at(b.time, tolerance)?.ok_or_else(|| tr!("error-frame-not-found"))?;
            } else {
                b = right.frame_at(a.time, tolerance)?.ok_or_else(|| tr!("error-frame-not-found"))?;
            }
        }
        Ok(compose(a, b))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::media::video::{env_path, init};

    /// Time per composed keyframe, CPU vs hardware.
    /// `GYREX_VIDEO=… cargo test --release keyframe_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn keyframe_speed() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        for hw in [false, true] {
            let mut keys = KeyframeReader::open_with(&path, if hw { Hardware::ToMemory } else { Hardware::Never }).unwrap();
            keys.keyframe(0.0).unwrap().unwrap(); // warm-up
            let times = [1.0, 3.5, 6.0, 8.5, 11.0, 13.5, 16.0, 18.5, 21.0, 2.0];
            let start = std::time::Instant::now();
            for t in times {
                keys.keyframe(t).unwrap().unwrap();
            }
            println!("hw={hw}: {:.0} ms per keyframe", start.elapsed().as_secs_f64() * 1000.0 / times.len() as f64);
        }
    }
}
