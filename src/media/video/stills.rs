//! Single frames of the file (its own keyframes, not those of the reframing) at chosen times:
//! thumbnails and timeline.

use std::path::{Path, PathBuf};

use ffmpeg::codec::threading;
use ffmpeg_next as ffmpeg;

use super::fit;
use super::frame::{Frame, compose};
use super::layout::find_sources;
use super::source::{Hardware, Source};
use crate::media::stuck;
use crate::tr;

/// Decodes single keyframes at chosen times. In the app the work beside playback goes through
/// `background`, which keeps only one of these open.
pub struct StillReader {
    path: PathBuf,
    hw: Hardware,
    /// `[left, right]` for composed layouts, one source otherwise.
    sources: Vec<Source>,
}

impl StillReader {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with(path, Hardware::Background)
    }

    fn open_with(path: &Path, hw: Hardware) -> Result<Self, String> {
        Ok(Self { path: path.to_path_buf(), hw, sources: open_sources(path, hw)? })
    }

    /// Decodes the keyframe at or before second `t`.
    pub fn keyframe(&mut self, t: f64) -> Result<Option<Frame>, String> {
        self.read(t, false)
    }

    /// The same, only to draw a thumbnail: a graphics card gives it very small, and quickly.
    pub fn thumbnail(&mut self, t: f64) -> Result<Option<Frame>, String> {
        self.read(t, true)
    }

    fn read(&mut self, t: f64, thumbnail: bool) -> Result<Option<Frame>, String> {
        loop {
            if self.sources.is_empty() {
                self.sources = open_sources(&self.path, self.hw)?;
            }
            fit::fit_beside_playback(&mut self.sources, thumbnail);
            let Some(card) = self.sources.iter().find_map(|s| s.card) else { return keyframe(&mut self.sources, t) };
            let mut sources = std::mem::take(&mut self.sources);
            if let Some((sources, frame)) = stuck::within_limit(card, move || {
                let frame = keyframe(&mut sources, t);
                (sources, frame)
            }) {
                self.sources = sources;
                return frame;
            }
            // that card is not used now: opened again elsewhere
        }
    }
}

fn open_sources(path: &Path, hw: Hardware) -> Result<Vec<Source>, String> {
    // a single keyframe at a time: slice threading (frame threading would not help)
    find_sources(path)?.iter().map(|s| Source::open(s, threading::Type::Slice, hw)).collect()
}

/// The keyframe at or before second `t`. With two images both come from the same instant: if
/// their keyframes differ, the one behind is decoded forward up to the other.
fn keyframe(sources: &mut [Source], t: f64) -> Result<Option<Frame>, String> {
    let [left, right] = sources else {
        return sources[0].keyframe(t);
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

#[cfg(test)]
mod test {
    use super::*;
    use crate::media::video::{env_path, init};

    /// `GYREX_VIDEO=… cargo test --release goes_on_without_the_card -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn goes_on_without_the_card() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        let expected = StillReader::open_with(&path, Hardware::Never).unwrap().keyframe(5.0).unwrap().unwrap();
        let mut keys = StillReader::open(&path).unwrap();
        assert!(keys.sources[0].card.is_some());
        // the first card, then the other
        for _ in 0..2 {
            crate::media::video::faults::set_blocks(&[(0, 5.0)]);
            let start = std::time::Instant::now();
            let f = keys.keyframe(5.0).unwrap().unwrap();
            println!("{:.1} s, then decoded by {:?}", start.elapsed().as_secs_f64(), keys.sources[0].card);
            assert!(f.time == expected.time && f.y == expected.y);
        }
    }

    /// Time per composed keyframe, CPU vs hardware.
    /// `GYREX_VIDEO=… cargo test --release keyframe_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn keyframe_speed() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        for (hw, small) in [(false, false), (true, false), (true, true)] {
            let mut keys = StillReader::open_with(&path, if hw { Hardware::ToMemory } else { Hardware::Never }).unwrap();
            keys.read(0.0, small).unwrap().unwrap(); // warm-up
            let times = [1.0, 3.5, 6.0, 8.5, 11.0, 13.5, 16.0, 18.5, 21.0, 2.0];
            let start = std::time::Instant::now();
            for t in times {
                keys.read(t, small).unwrap().unwrap();
            }
            println!("hw={hw} small={small}: {:.0} ms per keyframe", start.elapsed().as_secs_f64() * 1000.0 / times.len() as f64);
        }
    }
}
