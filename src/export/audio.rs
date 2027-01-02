//! The audio track of an exported file. With speed changes it is made by `audio_encoder`; otherwise it is the
//! original packets of its spans, copied as they are. From one
//! span to the next they follow each other without gaps: the first of a span is the one closest to its
//! first frame, so sound and picture are never more than half a packet (about 11 ms) apart.

use std::path::Path;

use ffmpeg::format::context::{Input, Output};
use ffmpeg_next as ffmpeg;

use super::audio_encoder::AudioEncoder;
use crate::reframe::speed::Speeds;
use crate::tr;

/// Longer than any packet of sound (s): a hole of this length is one, not a rounding.
const LONGEST_PACKET: f64 = 0.1;

/// Where a span is, known with its first video frame (seconds).
#[derive(Clone, Copy)]
pub struct Beginning {
    /// The end of the span, absolute.
    pub end: f64,
    /// Where it starts in the output.
    pub at: f64,
    /// Absolute time of the start of the video.
    pub video_start: f64,
}

/// The sound of an exported file, written a little at a time, to interleave it with the video.
pub enum Sound {
    Copied(Box<AudioCopy>),
    Encoded(Box<AudioEncoder>),
}

impl Sound {
    /// Opens the input a second time, positioned shortly before `from` (seconds, absolute),
    /// and adds the audio stream to `output`. `None` if the video has no audio.
    pub fn open(path: &Path, from: f64, speeds: &Speeds, output: &mut Output) -> Result<Option<Self>, String> {
        Ok(if speeds.is_empty() {
            AudioCopy::open(path, from, output)?.map(|copy| Self::Copied(Box::new(copy)))
        } else {
            AudioEncoder::open(path, from, speeds, output)?.map(|encoder| Self::Encoded(Box::new(encoder)))
        })
    }

    /// Ends the span in progress at second `at` of the output and goes to the next one, which starts at
    /// `from` (seconds, absolute). Nothing is written until `set_span`.
    pub fn next_span(&mut self, output: &mut Output, at: f64, from: f64) -> Result<(), String> {
        match self {
            Self::Copied(copy) => {
                copy.finish_span(output, at)?;
                copy.seek(from)
            }
            Self::Encoded(encoder) => {
                encoder.finish_span(output, at)?;
                encoder.seek(from)
            }
        }
    }

    /// The part to write, whose first video frame is at `start` (seconds, absolute).
    pub fn set_span(&mut self, start: f64, begins: Beginning) {
        match self {
            Self::Copied(copy) => copy.set_span(start, begins.end, begins.at),
            Self::Encoded(encoder) => encoder.set_span(start, begins),
        }
    }

    /// Writes the sound up to absolute time `until` (seconds). The header of `output` must
    /// have been written.
    pub fn write_until(&mut self, output: &mut Output, until: f64) -> Result<(), String> {
        match self {
            Self::Copied(copy) => copy.write_until(output, until),
            Self::Encoded(encoder) => encoder.write_until(output, until),
        }
    }

    /// Writes what is left.
    pub fn finish(&mut self, output: &mut Output) -> Result<(), String> {
        match self {
            Self::Copied(copy) => copy.write_until(output, f64::MAX),
            Self::Encoded(encoder) => encoder.finish(output),
        }
    }
}

/// Copies the audio packets of the spans from a second opening of the input file,
/// a little at a time, to interleave them with the video.
pub struct AudioCopy {
    input: Input,
    in_index: usize,
    in_base: ffmpeg::Rational,
    out_index: usize,
    /// The span being copied, once its first frame is known.
    span: Option<Span>,
    /// Where the next packet goes in the output, right after the last one (in `in_base`).
    next: Option<i64>,
    /// Length of a packet (in `in_base`), known after the first.
    packet: i64,
    /// A packet read but not yet due.
    pending: Option<ffmpeg::Packet>,
    done: bool,
}

struct Span {
    /// Absolute times (s) of the first packet to copy, at the earliest, and of the end.
    start: f64,
    end: f64,
    /// From the times of the input to those of the output (in `in_base`), known with the first packet.
    shift: Option<i64>,
    /// Absolute time (s) of output time zero, as if the output had started with this span.
    zero: f64,
}

impl AudioCopy {
    /// Opens the input a second time, positioned shortly before `from` (seconds, absolute),
    /// and adds the audio stream to `output`. `None` if the video has no audio.
    fn open(path: &Path, from: f64, output: &mut Output) -> Result<Option<Self>, String> {
        let mut input = ffmpeg::format::input(path).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
        let Some(stream) = input.streams().best(ffmpeg::media::Type::Audio) else {
            return Ok(None);
        };
        let (in_index, in_base, parameters) = (stream.index(), stream.time_base(), stream.parameters());
        seek_before(&mut input, from)?;

        let mut stream = output
            .add_stream(ffmpeg::encoder::find(ffmpeg::codec::Id::None))
            .map_err(|e| tr!("error-export-audio-stream-create", error = e.to_string()))?;
        stream.set_parameters(parameters);
        // SAFETY: the parameters of a stream just created are valid.
        unsafe { (*stream.parameters().as_mut_ptr()).codec_tag = 0 };
        let out_index = stream.index();
        Ok(Some(Self { input, in_index, in_base, out_index, span: None, next: None, packet: 0, pending: None, done: false }))
    }

    /// Goes to the next span, which starts at `from` (seconds, absolute). Nothing is written until
    /// `set_span`.
    fn seek(&mut self, from: f64) -> Result<(), String> {
        (self.span, self.pending, self.done) = (None, None, false);
        seek_before(&mut self.input, from)
    }

    /// The part to copy (seconds, absolute): `start`, known only with its first video frame, goes at
    /// second `at` of the output.
    fn set_span(&mut self, start: f64, end: f64, at: f64) {
        let zero = start - at;
        // the packets go on from the last one, unless the sound of the span before had ended earlier
        let next = self.next.map(|next| next as f64 * f64::from(self.in_base)).filter(|next| at - next < LONGEST_PACKET);
        self.span = Some(match next {
            Some(next) => Span { start: zero + next - self.half_packet(), end, shift: None, zero },
            None => Span { start, end, shift: Some((zero / f64::from(self.in_base)).round() as i64), zero },
        });
    }

    /// Writes what is left of the span, when another one follows at second `until` of the output.
    fn finish_span(&mut self, output: &mut Output, until: f64) -> Result<(), String> {
        let half = self.half_packet();
        let Some(span) = &mut self.span else { return Ok(()) };
        // the last packet is the one that ends closest to it
        span.end = span.zero + until - half;
        self.write_until(output, f64::MAX)
    }

    /// Half the length (s) of the packets, which are all alike.
    fn half_packet(&self) -> f64 {
        self.packet as f64 * f64::from(self.in_base) / 2.0
    }

    /// Writes the packets up to absolute time `until` (seconds). The header of `output` must
    /// have been written.
    fn write_until(&mut self, output: &mut Output, until: f64) -> Result<(), String> {
        let to_seconds = |ts: i64| ts as f64 * f64::from(self.in_base);
        // chosen by the file when its header is written
        let out_base = output.stream(self.out_index).ok_or_else(|| tr!("error-export-audio-stream-missing"))?.time_base();
        let Some(mut span) = self.span.take() else { return Ok(()) };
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
            if t < span.start {
                continue;
            }
            // it stays pending even at the end, which can still move a little (`finish_span`)
            if t >= span.end || t > until {
                self.pending = Some(packet);
                break;
            }
            let shift = *span.shift.get_or_insert_with(|| pts - self.next.unwrap_or(0));
            self.packet = packet.duration();
            self.next = Some(pts - shift + self.packet);
            packet.set_pts(Some(pts - shift));
            packet.set_dts(packet.dts().map(|d| d - shift));
            packet.rescale_ts(self.in_base, out_base);
            packet.set_stream(self.out_index);
            packet.set_position(-1);
            packet.write_interleaved(output).map_err(|e| tr!("error-export-audio-write", error = e.to_string()))?;
        }
        self.span = Some(span);
        Ok(())
    }
}

/// Positions `input` shortly before `from` (seconds, absolute).
pub(super) fn seek_before(input: &mut Input, from: f64) -> Result<(), String> {
    let ts = ((from - 1.0).max(0.0) * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
    input.seek(ts, ..ts).map_err(|e| tr!("error-export-audio-seek", error = e.to_string()))
}
