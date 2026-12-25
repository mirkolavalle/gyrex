//! One open video stream with its decoder, on the CPU or on the graphics card.

use std::sync::Mutex;

use ffmpeg::codec::threading;
use ffmpeg_next as ffmpeg;

use super::convert::{ColorHint, Converter};
use super::frame::Frame;
use super::layout::SourceSpec;
use crate::media::hwdecode::{self, DecodeOn};
use crate::media::stuck;
use crate::tr;

/// Which videos are decoded by the GPU.
#[derive(Clone, Copy, PartialEq)]
pub enum Hardware {
    Never,
    /// Only HEVC, when the frames are then copied to memory: for H.264 the CPU is faster.
    ToMemory,
    /// Like `ToMemory`, but only if the graphics card has memory to spare: for the work beside
    /// playback, which must not take it from the player.
    Background,
    /// Like `Background`, for long work while the player goes on: rather on the graphics card that
    /// it does not use, if there are two.
    BesidePlayer,
    /// Everything, when the frames stay on the GPU.
    Direct,
}

/// One open video stream with its decoder.
pub(super) struct Source {
    pub(super) input: ffmpeg::format::context::Input,
    pub(super) decoder: ffmpeg::decoder::Video,
    pub(super) index: usize,
    pub(super) time_base: f64,
    /// Timestamp of the start of the video stream (if known).
    pub(super) start: Option<i64>,
    /// Duration in seconds (if known).
    pub(super) duration: Option<f64>,
    /// Seconds per frame.
    pub(super) frame_period: f64,
    /// Colour flags of the stream (used when a decoded frame does not carry them).
    pub(super) hint: ColorHint,
    /// The graphics card that decodes it; `None` = the CPU.
    pub(super) card: Option<DecodeOn>,
}

impl Source {
    /// Opens a source. With `hw` the streams are decoded by the graphics card when possible; if the
    /// hardware path does not work the source is opened again on the CPU (one line on stderr).
    pub(super) fn open(spec: &SourceSpec, kind: threading::Type, hw: Hardware) -> Result<Self, String> {
        // one at a time, up to its first frame: only then the memory it takes can be seen by the next
        static OPENING: Mutex<()> = Mutex::new(());
        let _one = matches!(hw, Hardware::Background | Hardware::BesidePlayer).then(|| OPENING.lock().unwrap_or_else(|e| e.into_inner()));
        loop {
            let mut source = Self::open_with(spec, kind, hw)?;
            let Some(card) = source.card else { return Ok(source) };
            match stuck::within_limit(card, move || source.probe().map(|()| source)) {
                Some(Ok(source)) => return Ok(source),
                Some(Err(e)) => {
                    eprintln!("hardware decoding failed ({e}): using the CPU");
                    return Self::open_with(spec, kind, Hardware::Never);
                }
                // that card is not used now: the next turn takes another one, or the CPU
                None => {}
            }
        }
    }

    /// Whether the frames can stay on the card: it is the one that draws.
    pub(super) fn can_stay(&self) -> bool {
        self.card == Some(DecodeOn::Chosen)
    }

    /// Decodes the first frame to check that the hardware decoder works, then goes back to the start.
    fn probe(&mut self) -> Result<(), String> {
        let mut conv = Converter::new(self.hint);
        let mut raw = ffmpeg::frame::Video::empty();
        let mut packet = ffmpeg::Packet::empty();
        loop {
            packet.read(&mut self.input).map_err(|e| format!("read: {e}"))?;
            if packet.stream() != self.index {
                continue;
            }
            self.decoder.send_packet(&packet).map_err(|e| format!("decoding: {e}"))?;
            if self.decoder.receive_frame(&mut raw).is_ok() {
                break;
            }
        }
        conv.convert(&raw, 0.0)?;
        self.seek(0.0)?;
        self.decoder.flush();
        Ok(())
    }

    fn open_with(spec: &SourceSpec, kind: threading::Type, hw: Hardware) -> Result<Self, String> {
        let input = ffmpeg::format::input(&spec.path).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
        let duration = (input.duration() > 0)
            .then(|| input.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE));
        let stream = match spec.stream {
            Some(i) => input.stream(i),
            None => input.streams().best(ffmpeg::media::Type::Video),
        }
        .ok_or_else(|| tr!("error-no-video-stream"))?;
        let index = stream.index();
        let time_base = f64::from(stream.time_base());
        let start = (stream.start_time() != ffmpeg::ffi::AV_NOPTS_VALUE).then(|| stream.start_time());
        let rate = stream.avg_frame_rate();
        let frame_period = if rate.numerator() > 0 && rate.denominator() > 0 {
            f64::from(rate.denominator()) / f64::from(rate.numerator())
        } else {
            1.0 / 30.0
        };
        let mut context = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .map_err(|e| tr!("error-codec-parameters", error = e.to_string()))?;
        // SAFETY: the parameters are valid for the lifetime of `stream`; plain field reads.
        let (hint, size, ten_bits) = unsafe {
            let p = &*stream.parameters().as_ptr();
            let hint = ColorHint {
                full_range: p.color_range == ffmpeg::ffi::AVColorRange::AVCOL_RANGE_JPEG
                    || p.format == ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_YUVJ420P as i32,
                bt709: p.color_space == ffmpeg::ffi::AVColorSpace::AVCOL_SPC_BT709,
            };
            let ten_bits = p.format == ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_YUV420P10LE as i32;
            (hint, (p.width as u32, p.height as u32), ten_bits)
        };
        let find = |cards, spare| DecodeOn::for_images(cards, size.0, size.1, ten_bits, spare);
        let (chosen, other) = (DecodeOn::Chosen, DecodeOn::Other);
        let card = match (hw, stream.parameters().id()) {
            (Hardware::Direct | Hardware::ToMemory, ffmpeg::codec::Id::HEVC) => find([chosen, other], false),
            (Hardware::Background, ffmpeg::codec::Id::HEVC) => find([chosen, other], true),
            (Hardware::BesidePlayer, ffmpeg::codec::Id::HEVC) => find([other, chosen], true),
            (Hardware::Direct, ffmpeg::codec::Id::H264) => Some(chosen).filter(|c| !stuck::is_stuck(*c)),
            _ => None,
        };
        let card = card.filter(|card| {
            // those waiting, the one being copied and the one being passed on
            let held = if hw == Hardware::Direct && *card == chosen { hwdecode::held_on_card() } else { hwdecode::FRAMES_AHEAD + 2 };
            let attached = hwdecode::attach(*card, &mut context, held);
            attached.inspect_err(|e| eprintln!("hardware decoding not available ({e}): using the CPU")).is_ok()
        });
        if card.is_none() {
            // count 0 = as many threads as needed
            let mut config = threading::Config::kind(kind);
            config.count = 0;
            context.set_threading(config);
        }
        let decoder = context.decoder().video().map_err(|e| tr!("error-video-decoder", error = e.to_string()))?;
        Ok(Self { input, decoder, index, time_base, start, duration, frame_period, hint, card })
    }

    /// Jumps to the keyframe at or before second `t` (the frames up to `t` still have to be skipped).
    pub(super) fn seek(&mut self, t: f64) -> Result<(), String> {
        // start of the file in microseconds (ffmpeg-next does not expose it)
        // SAFETY: `input` is an open, valid context; only one field is read.
        let file_start = unsafe { (*self.input.as_ptr()).start_time };
        let base = if file_start != ffmpeg::ffi::AV_NOPTS_VALUE { file_start } else { 0 };
        let ts = base + (t.max(0.0) * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
        self.input.seek(ts, ..ts).map_err(|e| tr!("error-video-seek", error = e.to_string()))
    }

    fn time_of(&self, pts: Option<i64>) -> f64 {
        (pts.unwrap_or(self.start.unwrap_or(0)) - self.start.unwrap_or(0)) as f64 * self.time_base
    }

    /// Decodes the keyframe at or before second `t`.
    pub(super) fn keyframe(&mut self, t: f64) -> Result<Option<Frame>, String> {
        self.seek(t)?;
        self.decoder.flush();
        #[cfg(test)]
        if self.card.is_some() {
            super::faults::block(self.index, t);
        }

        let mut packet = ffmpeg::Packet::empty();
        loop {
            match packet.read(&mut self.input) {
                Ok(()) => {}
                Err(ffmpeg::Error::Eof) => return Ok(None),
                Err(e) => return Err(tr!("error-read", error = e.to_string())),
            }
            if packet.stream() == self.index {
                break;
            }
        }
        // one packet, then end of stream: the decoder hands over the frame immediately
        self.decoder.send_packet(&packet).map_err(|e| tr!("error-decode", error = e.to_string()))?;
        self.decoder.send_eof().map_err(|e| tr!("error-decode", error = e.to_string()))?;
        let mut raw = ffmpeg::frame::Video::empty();
        let got = self.decoder.receive_frame(&mut raw).is_ok();
        // ready for the next request (flush also clears the end-of-stream state)
        self.decoder.flush();
        if !got {
            return Ok(None);
        }
        let time = self.time_of(raw.timestamp());
        // created here, not kept: ffmpeg's scaler cannot move between threads
        // (for 4:2:0 frames, as the X2's, it does nothing)
        Converter::new(self.hint).convert(&raw, time).map(Some)
    }

    /// Decodes forward from the keyframe before `target` up to the first frame at or after
    /// `target` (within `tol`). Used to bring a source up to the instant of the other one.
    pub(super) fn frame_at(&mut self, target: f64, tol: f64) -> Result<Option<Frame>, String> {
        self.seek(target)?;
        self.decoder.flush();
        let mut conv = Converter::new(self.hint);
        let mut raw = ffmpeg::frame::Video::empty();
        let mut packet = ffmpeg::Packet::empty();
        let mut result = None;
        'read: loop {
            match packet.read(&mut self.input) {
                Ok(()) => {}
                Err(ffmpeg::Error::Eof) => break,
                Err(e) => return Err(tr!("error-read", error = e.to_string())),
            }
            if packet.stream() != self.index {
                continue;
            }
            self.decoder.send_packet(&packet).map_err(|e| tr!("error-decode", error = e.to_string()))?;
            while self.decoder.receive_frame(&mut raw).is_ok() {
                let time = self.time_of(raw.timestamp());
                if time >= target - tol {
                    result = Some(conv.convert(&raw, time)?);
                    break 'read;
                }
            }
        }
        self.decoder.flush();
        Ok(result)
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::media::video::layout::find_sources;
    use crate::media::video::{env_path, init};

    fn mean_abs_diff(a: &[u8], b: &[u8]) -> f64 {
        assert_eq!(a.len(), b.len());
        a.iter().zip(b).map(|(x, y)| (i32::from(*x) - i32::from(*y)).unsigned_abs() as f64).sum::<f64>() / a.len() as f64
    }

    /// The same frame decoded on the CPU and on the graphics card must match (up to rounding).
    /// `GYREX_VIDEO=<X5 file> cargo test --release hw_matches_cpu -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn hw_matches_cpu() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        let specs = find_sources(&path).unwrap();
        for spec in &specs {
            let mut cpu = Source::open(spec, threading::Type::Slice, Hardware::Never).unwrap();
            let mut hw = Source::open(spec, threading::Type::Slice, Hardware::ToMemory).unwrap();
            assert!(cpu.card.is_none());
            println!("hardware = {:?}", hw.card);
            for t in [0.0, 5.0] {
                let a = cpu.frame_at(t, 0.01).unwrap().unwrap();
                let b = hw.frame_at(t, 0.01).unwrap().unwrap();
                assert_eq!((a.width, a.height), (b.width, b.height));
                assert!((a.time - b.time).abs() < 1e-9);
                assert_eq!((a.full_range, a.bt709), (b.full_range, b.bt709), "different flags");
                println!(
                    "t={t}: {}x{} time {:.3} full={} bt709={} | mean difference Y {:.3} U {:.3} V {:.3}",
                    a.width, a.height, a.time, a.full_range, a.bt709,
                    mean_abs_diff(&a.y, &b.y), mean_abs_diff(&a.u, &b.u), mean_abs_diff(&a.v, &b.v)
                );
            }
        }
    }
}
