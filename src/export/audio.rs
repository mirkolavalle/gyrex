//! The audio track of an exported file: the original packets of the span, copied as they are.

use std::path::Path;

use ffmpeg::format::context::{Input, Output};
use ffmpeg_next as ffmpeg;

use crate::tr;

/// Copies the audio packets of the span from a second opening of the input file,
/// a little at a time, to interleave them with the video.
pub struct AudioCopy {
    input: Input,
    in_index: usize,
    in_base: ffmpeg::Rational,
    out_index: usize,
    /// Absolute time (s) of output time zero, and where the span ends.
    start: f64,
    end: f64,
    /// A packet read but not yet due.
    pending: Option<ffmpeg::Packet>,
    done: bool,
}

impl AudioCopy {
    /// Opens the input a second time, positioned shortly before `from` (seconds, absolute),
    /// and adds the audio stream to `output`. `None` if the video has no audio.
    pub fn open(path: &Path, from: f64, output: &mut Output) -> Result<Option<Self>, String> {
        let mut input = ffmpeg::format::input(path).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
        let Some(stream) = input.streams().best(ffmpeg::media::Type::Audio) else {
            return Ok(None);
        };
        let (in_index, in_base, parameters) = (stream.index(), stream.time_base(), stream.parameters());
        let ts = ((from - 1.0).max(0.0) * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
        input.seek(ts, ..ts).map_err(|e| tr!("error-export-audio-seek", error = e.to_string()))?;

        let mut stream = output
            .add_stream(ffmpeg::encoder::find(ffmpeg::codec::Id::None))
            .map_err(|e| tr!("error-export-audio-stream-create", error = e.to_string()))?;
        stream.set_parameters(parameters);
        // SAFETY: the parameters of a stream just created are valid.
        unsafe { (*stream.parameters().as_mut_ptr()).codec_tag = 0 };
        let out_index = stream.index();
        Ok(Some(Self { input, in_index, in_base, out_index, start: 0.0, end: f64::MAX, pending: None, done: false }))
    }

    /// The part to copy (seconds, absolute): `start`, known only with the first video frame,
    /// becomes time zero of the output.
    pub fn set_span(&mut self, start: f64, end: f64) {
        (self.start, self.end) = (start, end);
    }

    /// Writes the packets up to absolute time `until` (seconds). The header of `output` must
    /// have been written.
    pub fn write_until(&mut self, output: &mut Output, until: f64) -> Result<(), String> {
        let to_seconds = |ts: i64| ts as f64 * f64::from(self.in_base);
        // chosen by the file when its header is written
        let out_base = output.stream(self.out_index).ok_or_else(|| tr!("error-export-audio-stream-missing"))?.time_base();
        while !self.done {
            let mut packet = match self.pending.take() {
                Some(p) => p,
                None => {
                    let mut p = ffmpeg::Packet::empty();
                    match p.read(&mut self.input) {
                        Ok(()) => {}
                        Err(ffmpeg::Error::Eof) => {
                            self.done = true;
                            break;
                        }
                        Err(e) => return Err(tr!("error-export-audio-read", error = e.to_string())),
                    }
                    if p.stream() != self.in_index {
                        continue;
                    }
                    p
                }
            };
            let Some(pts) = packet.pts() else { continue };
            let t = to_seconds(pts);
            if t < self.start {
                continue;
            }
            if t >= self.end {
                self.done = true;
                break;
            }
            if t > until {
                self.pending = Some(packet);
                break;
            }
            let shift = (self.start / f64::from(self.in_base)).round() as i64;
            packet.set_pts(Some(pts - shift));
            packet.set_dts(packet.dts().map(|d| d - shift));
            packet.rescale_ts(self.in_base, out_base);
            packet.set_stream(self.out_index);
            packet.set_position(-1);
            packet.write_interleaved(output).map_err(|e| tr!("error-export-audio-write", error = e.to_string()))?;
        }
        Ok(())
    }
}
