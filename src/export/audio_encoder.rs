//! The audio track of an exported file with speed changes: silence where the speed changes, the sound of the
//! recording elsewhere, to the sample. Original packets cannot be cut that finely, so here the sound is
//! compressed again.

use std::collections::VecDeque;
use std::path::Path;

use ffmpeg::ChannelLayout;
use ffmpeg::format::Sample;
use ffmpeg::format::context::{Input, Output};
use ffmpeg::format::sample::Type as SampleLayout;
use ffmpeg::software::resampling::Context as Resampler;
use ffmpeg_next as ffmpeg;

use super::audio::{Beginning, seek_before};
use crate::reframe::speed::Speeds;
use crate::tr;

/// Bits per second for each channel: more than the cameras use, so that compressing again is not heard.
const BIT_RATE: usize = 96_000;
/// Samples in a frame, if the encoder does not say.
const FRAME: usize = 1024;

/// Decodes the sound of the spans from a second opening of the input file and encodes it again, a little at
/// a time, to interleave it with the video.
pub struct AudioEncoder {
    input: Input,
    in_index: usize,
    in_base: f64,
    decoder: ffmpeg::decoder::Audio,
    /// Made for the first samples, which say what they are like.
    resampler: Option<Resampler>,
    encoder: ffmpeg::encoder::audio::Encoder,
    out_index: usize,
    layout: ChannelLayout,
    channels: usize,
    rate: u32,
    speeds: Speeds,
    span: Option<Span>,
    /// A packet read but not yet due.
    pending: Option<ffmpeg::Packet>,
    /// The file is over, and the decoder has given all it had.
    done: bool,
    track: Track,
}

/// Where the sound of a span goes. Seconds of the recording, samples of the output.
struct Span {
    start: f64,
    end: f64,
    /// Where it starts in the output (s).
    at: f64,
    /// Seconds to take away from the times of the file.
    video_start: f64,
    /// The parts that are heard.
    heard: Vec<Heard>,
}

struct Heard {
    from: f64,
    to: f64,
    at: u64,
}

/// The output, sample after sample.
#[derive(Default)]
struct Track {
    /// Those not yet encoded, interleaved.
    waiting: VecDeque<f32>,
    /// How many there are until now, for each channel, and how many have gone to the encoder.
    length: u64,
    encoded: u64,
}

impl Track {
    /// Silence until sample `until`.
    fn silence(&mut self, until: u64, channels: usize) {
        let missing = until.saturating_sub(self.length);
        self.waiting.extend(std::iter::repeat_n(0.0, missing as usize * channels));
        self.length += missing;
    }

    /// Puts `samples` (interleaved) at sample `at`, after a silence if that is further on. What is already
    /// there stays.
    fn put(&mut self, at: u64, samples: &[f32], channels: usize) {
        self.silence(at, channels);
        let late = ((self.length - at) as usize * channels).min(samples.len());
        self.waiting.extend(&samples[late..]);
        self.length += ((samples.len() - late) / channels) as u64;
    }
}

/// Number of the sample at second `t`. Times halfway between two samples must not go now to one and now to
/// the other because of the last digits.
fn sample_at(t: f64, rate: u32) -> u64 {
    (t * f64::from(rate) + 0.5 - 1e-4).floor().max(0.0) as u64
}

impl Span {
    fn new(start: f64, begins: Beginning, speeds: &Speeds, rate: u32) -> Self {
        let Beginning { end, at, video_start } = begins;
        let (start, end) = (start - video_start, end - video_start);
        let mut heard = Vec::new();
        let mut t = start;
        while t < end {
            if let Some((range, _)) = speeds.change_at(t) {
                t = range.end;
                continue;
            }
            let to = speeds.next_start(t).unwrap_or(end).min(end);
            heard.push(Heard { from: t, to, at: sample_at(at + speeds.lasting(start, t), rate) });
            t = to;
        }
        Self { start, end, at, video_start, heard }
    }

    /// The sample of the output for second `t` of the recording.
    fn output(&self, t: f64, speeds: &Speeds, rate: u32) -> u64 {
        sample_at(self.at + speeds.lasting(self.start, t.min(self.end)), rate)
    }

    /// Puts in `track` what is heard of a block of `samples` (interleaved), which starts at second `time`.
    fn put(&self, time: f64, samples: &[f32], channels: usize, rate: u32, track: &mut Track) {
        let n = samples.len() / channels;
        for part in &self.heard {
            let index = |t: f64| sample_at(t - time, rate).min(n as u64) as usize;
            let (first, last) = (index(part.from), index(part.to));
            if first < last {
                let at = part.at + sample_at(time + first as f64 / f64::from(rate) - part.from, rate);
                track.put(at, &samples[first * channels..last * channels], channels);
            }
        }
    }
}

impl AudioEncoder {
    /// Opens the input a second time, positioned shortly before `from` (seconds, absolute),
    /// and adds the audio stream to `output`. `None` if the video has no audio.
    pub fn open(path: &Path, from: f64, speeds: &Speeds, output: &mut Output) -> Result<Option<Self>, String> {
        let mut input = ffmpeg::format::input(path).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
        let Some(stream) = input.streams().best(ffmpeg::media::Type::Audio) else {
            return Ok(None);
        };
        let (in_index, in_base) = (stream.index(), f64::from(stream.time_base()));
        let decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .and_then(|c| c.decoder().audio())
            .map_err(|e| tr!("error-audio-decoder", error = e.to_string()))?;
        seek_before(&mut input, from)?;

        let (rate, channels) = (decoder.rate(), usize::from(decoder.channels()));
        let layout = Some(decoder.channel_layout()).filter(|l| !l.is_empty()).unwrap_or_else(|| ChannelLayout::default(channels as i32));
        let codec = ffmpeg::encoder::find(ffmpeg::codec::Id::AAC).ok_or_else(|| tr!("error-export-encoder-missing", name = "aac"))?;
        let mut encoder = ffmpeg::codec::context::Context::new_with_codec(codec).encoder().audio().map_err(audio_error)?;
        let base = ffmpeg::Rational::new(1, rate as i32);
        encoder.set_rate(rate as i32);
        encoder.set_channel_layout(layout);
        encoder.set_format(Sample::F32(SampleLayout::Planar));
        encoder.set_bit_rate(BIT_RATE * channels);
        encoder.set_time_base(base);
        if output.format().flags().contains(ffmpeg::format::Flags::GLOBAL_HEADER) {
            encoder.set_flags(ffmpeg::codec::Flags::GLOBAL_HEADER);
        }
        let encoder = encoder.open_as(codec).map_err(audio_error)?;
        let mut stream = output.add_stream(codec).map_err(|e| tr!("error-export-audio-stream-create", error = e.to_string()))?;
        stream.set_parameters(&encoder);
        stream.set_time_base(base);
        let out_index = stream.index();
        Ok(Some(Self {
            input,
            in_index,
            in_base,
            decoder,
            resampler: None,
            encoder,
            out_index,
            layout,
            channels,
            rate,
            speeds: speeds.clone(),
            span: None,
            pending: None,
            done: false,
            track: Track::default(),
        }))
    }

    /// Goes to the next span, which starts at `from` (seconds, absolute).
    pub fn seek(&mut self, from: f64) -> Result<(), String> {
        (self.span, self.pending, self.done) = (None, None, false);
        self.decoder.flush();
        seek_before(&mut self.input, from)
    }

    /// The part to encode: its first video frame is at `start` (seconds, absolute).
    pub fn set_span(&mut self, start: f64, begins: Beginning) {
        self.span = Some(Span::new(start, begins, &self.speeds, self.rate));
    }

    /// Writes what is left of the span, when another one follows at second `until` of the output.
    pub fn finish_span(&mut self, output: &mut Output, until: f64) -> Result<(), String> {
        self.write_until(output, f64::MAX)?;
        self.track.silence(sample_at(until, self.rate), self.channels);
        Ok(())
    }

    /// Writes the sound up to absolute time `until` (seconds). The header of `output` must
    /// have been written.
    pub fn write_until(&mut self, output: &mut Output, until: f64) -> Result<(), String> {
        let Some(span) = self.span.take() else { return Ok(()) };
        while !self.done {
            let packet = match self.pending.take() {
                Some(p) => p,
                None => {
                    let mut p = ffmpeg::Packet::empty();
                    match p.read(&mut self.input) {
                        Ok(()) => {}
                        Err(ffmpeg::Error::Eof) => {
                            self.done = true;
                            self.decoder.send_eof().map_err(audio_error)?;
                            self.take_decoded(&span)?;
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
            let t = packet.pts().map_or(f64::MIN, |pts| pts as f64 * self.in_base);
            if t - span.video_start >= span.end || t > until {
                self.pending = Some(packet);
                break;
            }
            match self.decoder.send_packet(&packet) {
                // a damaged packet: silence in its place
                Ok(()) | Err(ffmpeg::Error::InvalidData) => {}
                Err(e) => return Err(audio_error(e)),
            }
            self.take_decoded(&span)?;
        }
        // the silence too goes along with the video, which otherwise would wait for the sound after it
        let until = (until - span.video_start).min(span.end);
        if until == span.end || self.speeds.change_at(until).is_some() {
            self.track.silence(span.output(until, &self.speeds, self.rate), self.channels);
        }
        self.span = Some(span);
        self.encode(output, false)
    }

    /// Writes all that is left, and closes the track.
    pub fn finish(&mut self, output: &mut Output) -> Result<(), String> {
        self.write_until(output, f64::MAX)?;
        self.encode(output, true)?;
        self.encoder.send_eof().map_err(audio_error)?;
        self.write_ready(output)
    }

    /// Takes from the decoder the samples that it has ready.
    fn take_decoded(&mut self, span: &Span) -> Result<(), String> {
        let wanted = Sample::F32(SampleLayout::Packed);
        let mut raw = ffmpeg::frame::Audio::empty();
        while self.decoder.receive_frame(&mut raw).is_ok() {
            if raw.channel_layout().is_empty() {
                raw.set_channel_layout(self.layout);
            }
            let resampler = match &mut self.resampler {
                Some(r) => r,
                None => self.resampler.insert(
                    Resampler::get(raw.format(), raw.channel_layout(), raw.rate(), wanted, self.layout, self.rate).map_err(audio_error)?,
                ),
            };
            let mut packed = ffmpeg::frame::Audio::new(wanted, raw.samples() + 64, self.layout);
            resampler.run(&raw, &mut packed).map_err(audio_error)?;
            let Some(pts) = raw.timestamp() else { continue };
            let bytes = &packed.data(0)[..packed.samples() * self.channels * size_of::<f32>()];
            let mut samples: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]])).collect();
            let time = pts as f64 * self.in_base - span.video_start;
            self.speeds.soften(time, f64::from(self.rate), self.channels, &mut samples);
            span.put(time, &samples, self.channels, self.rate, &mut self.track);
        }
        Ok(())
    }

    /// Encodes the whole frames that are ready; if it is the end (`all`), also the last piece.
    fn encode(&mut self, output: &mut Output, all: bool) -> Result<(), String> {
        let size = match self.encoder.frame_size() as usize {
            0 => FRAME,
            size => size,
        };
        loop {
            let ready = self.track.waiting.len() / self.channels;
            if ready == 0 || (ready < size && !all) {
                return Ok(());
            }
            let n = ready.min(size);
            let mut frame = ffmpeg::frame::Audio::new(Sample::F32(SampleLayout::Planar), n, self.layout);
            frame.set_rate(self.rate);
            frame.set_pts(Some(self.track.encoded as i64));
            for channel in 0..self.channels {
                let samples = self.track.waiting.iter().skip(channel).step_by(self.channels);
                frame.plane_mut::<f32>(channel).iter_mut().zip(samples).for_each(|(out, s)| *out = *s);
            }
            self.track.waiting.drain(..n * self.channels);
            self.track.encoded += n as u64;
            self.encoder.send_frame(&frame).map_err(audio_error)?;
            self.write_ready(output)?;
        }
    }

    /// Writes the packets the encoder has ready.
    fn write_ready(&mut self, output: &mut Output) -> Result<(), String> {
        // chosen by the file when its header is written
        let out_base = output.stream(self.out_index).ok_or_else(|| tr!("error-export-audio-stream-missing"))?.time_base();
        let mut packet = ffmpeg::Packet::empty();
        loop {
            match self.encoder.receive_packet(&mut packet) {
                Ok(()) => {
                    packet.set_stream(self.out_index);
                    packet.rescale_ts(ffmpeg::Rational::new(1, self.rate as i32), out_base);
                    packet.write_interleaved(output).map_err(|e| tr!("error-export-audio-write", error = e.to_string()))?;
                }
                Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::error::EAGAIN => return Ok(()),
                Err(ffmpeg::Error::Eof) => return Ok(()),
                Err(e) => return Err(audio_error(e)),
            }
        }
    }
}

fn audio_error(e: ffmpeg::Error) -> String {
    tr!("error-export-audio-encode", error = e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::marks::Change::{MarkEnd, MarkStart};
    use crate::reframe::speed::{Change, Rate};

    /// Every sample of the recording says its own number: those of the parts at normal speed end up where
    /// they must, all of them, and there is silence between them.
    #[test]
    fn every_sample_in_its_place() {
        const RATE: u32 = 1000;
        let mut speeds = Speeds::new(20.0);
        for (i, (start, end, rate)) in [(2.0, 6.0, 4.0), (8.0, 9.0, 0.5), (9.0, 10.0, 2.0)].into_iter().enumerate() {
            speeds.apply(Change::Place(MarkStart(start)));
            speeds.apply(Change::Place(MarkEnd(end)));
            speeds.apply(Change::Rate(i, Rate::try_from(rate).unwrap()));
            speeds.apply(Change::Gradual(i, false));
        }
        // the file starts at second 3; the span goes from 1 to 12, at second 0.5 of the output
        let span = Span::new(4.0, Beginning { end: 15.0, at: 0.5, video_start: 3.0 }, &speeds, RATE);
        let mut track = Track::default();
        for block in 0..200 {
            let samples: Vec<f32> = (0..100).flat_map(|i| [(block * 100 + i) as f32; 2]).collect();
            span.put(f64::from(block) * 0.1, &samples, 2, RATE, &mut track);
        }
        // 0.5 of silence, 1-2, one second for 2-6, 6-8, two and a half for 8-10, 10-12
        let parts = [(0, 500, None), (500, 1500, Some(1000)), (1500, 2500, None), (2500, 4500, Some(6000)), (4500, 7000, None), (7000, 9000, Some(10000))];
        assert_eq!((track.length, track.waiting.len()), (9000, 18000));
        for (from, to, first) in parts {
            for i in from..to {
                let expected = first.map_or(0.0, |first| (first + i - from) as f32);
                assert_eq!([track.waiting[2 * i], track.waiting[2 * i + 1]], [expected; 2], "sample {i}");
            }
        }
        assert_eq!([2.0, 4.0, 9.0, 12.0, 50.0].map(|t| span.output(t, &speeds, RATE)), [1500, 2000, 6500, 9000, 9000]);
    }
}
