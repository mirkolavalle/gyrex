//! What the files of a video say about it, to be shown to the user.

use std::path::Path;

use ffmpeg_next as ffmpeg;

use super::layout::{composed_size, streams_of};
use crate::insta360::stabilization::Stabilizer;
use crate::insta360::trailer::{Camera, Trailer};
use crate::media::library;
use crate::tr;

/// What is missing in the files is `None`.
#[derive(Debug)]
pub struct Details {
    /// With the two lenses side by side.
    pub size: Option<[u32; 2]>,
    pub fps: Option<f64>,
    pub frames: Option<u64>,
    /// Seconds.
    pub duration: Option<f64>,
    pub codec: String,
    /// Of each colour component.
    pub bits: Option<u32>,
    /// Bits per second, of all the images together.
    pub bit_rate: Option<u64>,
    pub audio: Option<AudioDetails>,
    pub camera: Option<Camera>,
    /// The file has what the stabilization needs.
    pub stabilization: bool,
}

#[derive(Debug)]
pub struct AudioDetails {
    pub codec: String,
    /// Samples per second.
    pub rate: u32,
    pub channels: u32,
}

impl Details {
    /// Reads them from the files of the video `path` stands for. It can take a while on a slow disk:
    /// not for the thread of the window.
    pub fn read(path: &Path) -> Result<Self, String> {
        // opening a file is what takes long: once for each
        let open = |p: &Path| ffmpeg::format::input(p).map_err(|e| tr!("error-open-file", error = e.to_string()));
        let input = open(path)?;
        let (videos, duration) = streams_of(&input);
        let stream = match videos[..] {
            // one stream for each lens, as in `find_sources`
            [(front, w, h), (_, w2, h2), ..] if (w, h) == (w2, h2) => input.stream(front),
            _ => input.streams().best(ffmpeg::media::Type::Video),
        }
        .ok_or_else(|| tr!("error-no-video-stream"))?;
        let context = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .map_err(|e| tr!("error-codec-parameters", error = e.to_string()))?;
        // SAFETY: plain field read of a valid context; the description of a pixel format is a
        // constant of ffmpeg, or null.
        let bits = unsafe { ffmpeg::ffi::av_pix_fmt_desc_get((*context.as_ptr()).pix_fmt).as_ref() }.map(|f| f.comp[0].depth as u32);
        let (mut frames, mut bit_rate) = (stream.frames(), images_bit_rate(&input));
        if let Some(other) = library::partner(path) {
            let other = open(&other)?;
            bit_rate += images_bit_rate(&other);
            // one of the two files can have a frame more, which is not shown
            frames = other.streams().best(ffmpeg::media::Type::Video).map_or(frames, |s| frames.min(s.frames()));
        }
        let audio = input.streams().best(ffmpeg::media::Type::Audio).map(|s| {
            // SAFETY: the parameters of a valid stream can be read.
            let p = unsafe { &*s.parameters().as_ptr() };
            AudioDetails { codec: codec_name(s.parameters().id()), rate: p.sample_rate as u32, channels: p.ch_layout.nb_channels as u32 }
        });
        let mut details = Self {
            size: composed_size(path, &videos),
            fps: declared_fps(&stream),
            frames: u64::try_from(frames).ok().filter(|n| *n > 0),
            duration,
            codec: codec_name(stream.parameters().id()),
            bits,
            bit_rate: (bit_rate > 0).then_some(bit_rate),
            audio,
            camera: None,
            stabilization: false,
        };
        // without it the rest can still be shown
        if let Ok(Some(trailer)) = Trailer::read(path) {
            details.camera = trailer.camera().filter(|c| !c.model.is_empty());
            details.stabilization = Stabilizer::from_trailer(&trailer).is_some();
        }
        Ok(details)
    }
}

/// Bits per second of the images of a file, whatever the number of their streams.
fn images_bit_rate(input: &ffmpeg::format::context::Input) -> u64 {
    let (videos, _) = streams_of(input);
    // SAFETY: the parameters of a valid stream can be read.
    let rate = |s: ffmpeg::Stream| u64::try_from(unsafe { (*s.parameters().as_ptr()).bit_rate }).unwrap_or(0);
    videos.iter().filter_map(|(i, ..)| input.stream(*i)).map(rate).sum()
}

/// Frames per second of a stream, if the file says them.
pub(super) fn declared_fps(stream: &ffmpeg::Stream) -> Option<f64> {
    let rate = stream.avg_frame_rate();
    (rate.numerator() > 0 && rate.denominator() > 0).then(|| f64::from(rate.numerator()) / f64::from(rate.denominator()))
}

/// As the cameras write them: 29.97 is "30 fps".
pub fn fps_text(fps: f64) -> String {
    format!("{fps:.0} fps")
}

fn codec_name(id: ffmpeg::codec::Id) -> String {
    match id {
        ffmpeg::codec::Id::H264 => "H.264".into(),
        ffmpeg::codec::Id::HEVC => "H.265".into(),
        other => other.name().to_uppercase(),
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn whole_frames_per_second() {
        assert_eq!(fps_text(30000.0 / 1001.0), "30 fps");
        assert_eq!(fps_text(24000.0 / 1001.0), "24 fps");
        assert_eq!(fps_text(100.0), "100 fps");
    }

    /// Prints what is read from a real video, and how long it takes.
    /// `GYREX_VIDEO=… cargo test --release details_of_a_video -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn details_of_a_video() {
        super::super::init().unwrap();
        let path = super::super::env_path("GYREX_VIDEO");
        let start = std::time::Instant::now();
        let details = Details::read(&path).unwrap();
        println!("{details:?}\n{:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
        assert!(details.size.is_some() && details.fps.is_some() && details.duration.is_some());
    }
}
