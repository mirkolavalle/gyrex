//! One open video stream with its decoder, on the CPU or on the graphics card.

use std::sync::Mutex;

use ffmpeg::codec::threading;
use ffmpeg_next as ffmpeg;

use super::check::FirstImage;
use super::convert::{ColorHint, Converter};
use super::details::declared_fps;
use super::frame::Frame;
use super::layout::SourceSpec;
use crate::media::hwdecode::{self, DecodeOn, Images};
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
    /// Frames per second, if the file says them.
    pub(super) fps: Option<f64>,
    /// Seconds per frame.
    pub(super) frame_period: f64,
    /// Colour flags of the stream (used when a decoded frame does not carry them).
    pub(super) hint: ColorHint,
    /// The graphics card that decodes it; `None` = the CPU.
    pub(super) card: Option<DecodeOn>,
    /// The chosen card does not decode it because it has too little free memory.
    pub(super) short_of_memory: bool,
    pub(super) images: Images,
    /// Height of the frames, if smaller than the images (see `fit`).
    pub(super) height: Option<u32>,
}

/// Second `t` of the video as the place where to jump to in the file.
fn place_of(input: &ffmpeg::format::context::Input, t: f64) -> i64 {
    // start of the file in microseconds (ffmpeg-next does not expose it)
    // SAFETY: `input` is an open, valid context; only one field is read.
    let file_start = unsafe { (*input.as_ptr()).start_time };
    let base = if file_start != ffmpeg::ffi::AV_NOPTS_VALUE { file_start } else { 0 };
    base + (t.max(0.0) * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64
}

/// Jumps to the first keyframe from second `t` on; `false` if there is none.
pub(super) fn seek_forward(input: &mut ffmpeg::format::context::Input, t: f64) -> bool {
    let ts = place_of(input, t);
    input.seek(ts, ts..).is_ok()
}

impl Source {
    /// Opens a source. With `hw` the streams are decoded by the graphics card when possible; if it
    /// does not work, or damages the images, by the other card if there is one, else by the CPU (one
    /// line on stderr).
    pub(super) fn open(spec: &SourceSpec, kind: threading::Type, hw: Hardware) -> Result<Self, String> {
        // one at a time, up to its first frame: only then the memory it takes can be seen by the next
        static OPENING: Mutex<()> = Mutex::new(());
        let _one = matches!(hw, Hardware::Background | Hardware::BesidePlayer).then(|| OPENING.lock().unwrap_or_else(|e| e.into_inner()));
        // the cards that gave an error, perhaps only for this time
        let mut failed = Vec::new();
        let mut short_of_memory = false;
        loop {
            let mut source = Self::open_with(spec, kind, hw, &failed)?;
            source.short_of_memory = short_of_memory;
            let images = source.images;
            let Some(card) = source.card else { return Ok(source) };
            match stuck::within_limit(card, move || source.probe().map(|first| (source, first))) {
                Some(Ok((source, None))) => return Ok(source),
                Some(Ok((source, Some(first)))) => {
                    let right = first.is_right();
                    card.set_right(source.images, right);
                    if right {
                        return Ok(source);
                    }
                    // from now on it is not used for them
                    let Images { width, height, .. } = source.images;
                    eprintln!("a graphics card damages the {width}x{height} images of this video: decoding elsewhere");
                }
                Some(Err(e)) => {
                    eprintln!("hardware decoding failed ({e}): decoding elsewhere");
                    short_of_memory |= card == DecodeOn::Chosen && card.is_short_of_memory(images);
                    failed.push(card);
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

    /// Whether another card, or the CPU, decodes what the chosen card should. H.264 does not count:
    /// the CPU is quick with it.
    pub(super) fn is_replacement(&self) -> bool {
        self.images.codec == ffmpeg::codec::Id::HEVC && !self.can_stay() && DecodeOn::Chosen.name().is_some()
    }

    /// Decodes the first frame to check that the hardware decoder works, then goes back to the start.
    /// Gives it back if nobody has checked yet that images of this kind come out right.
    fn probe(&mut self) -> Result<Option<FirstImage>, String> {
        let known = self.card.is_none_or(|card| card.is_right(self.images).is_some());
        let mut packets = Vec::new();
        let raw = self.first_image((!known).then_some(&mut packets))?;
        Converter::new(self.hint).convert(&raw, 0.0)?;
        // without enough memory on the card, for example, the decoder goes on with the CPU by itself
        if self.card.is_some() && !hwdecode::on_card(raw.format()) {
            return Err("the card leaves it to the CPU".into());
        }
        let first = if known {
            None
        } else {
            let mut image = ffmpeg::frame::Video::empty();
            hwdecode::download(&raw, &mut image)?;
            let parameters = self.input.stream(self.index).map(|s| s.parameters());
            parameters.map(|parameters| FirstImage { packets, parameters, image })
        };
        self.back_to_start()?;
        Ok(first)
    }

    /// Decodes the first frame, from the start of the file; its packets are added to `used`.
    pub(super) fn first_image(&mut self, mut used: Option<&mut Vec<ffmpeg::Packet>>) -> Result<ffmpeg::frame::Video, String> {
        let mut raw = ffmpeg::frame::Video::empty();
        loop {
            let mut packet = ffmpeg::Packet::empty();
            packet.read(&mut self.input).map_err(|e| format!("read: {e}"))?;
            if packet.stream() != self.index {
                continue;
            }
            self.decoder.send_packet(&packet).map_err(|e| format!("decoding: {e}"))?;
            if let Some(used) = &mut used {
                used.push(packet.clone());
            }
            if self.decoder.receive_frame(&mut raw).is_ok() {
                return Ok(raw);
            }
        }
    }

    pub(super) fn back_to_start(&mut self) -> Result<(), String> {
        self.seek(0.0)?;
        self.decoder.flush();
        Ok(())
    }

    /// `failed`: cards not to be used.
    fn open_with(spec: &SourceSpec, kind: threading::Type, hw: Hardware, failed: &[DecodeOn]) -> Result<Self, String> {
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
        let fps = declared_fps(&stream);
        let frame_period = if fps.is_some() { f64::from(rate.denominator()) / f64::from(rate.numerator()) } else { 1.0 / 30.0 };
        let mut context = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .map_err(|e| tr!("error-codec-parameters", error = e.to_string()))?;
        // SAFETY: the parameters are valid for the lifetime of `stream`; plain field reads.
        let (hint, images) = unsafe {
            let p = &*stream.parameters().as_ptr();
            let hint = ColorHint {
                full_range: p.color_range == ffmpeg::ffi::AVColorRange::AVCOL_RANGE_JPEG
                    || p.format == ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_YUVJ420P as i32,
                bt709: p.color_space == ffmpeg::ffi::AVColorSpace::AVCOL_SPC_BT709,
            };
            let ten_bits = p.format == ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_YUV420P10LE as i32;
            (hint, Images { codec: stream.parameters().id(), width: p.width as u32, height: p.height as u32, ten_bits })
        };
        let (chosen, other) = (DecodeOn::Chosen, DecodeOn::Other);
        let (mut cards, spare) = match (hw, images.codec) {
            (Hardware::Direct | Hardware::ToMemory, ffmpeg::codec::Id::HEVC) => (vec![chosen, other], false),
            (Hardware::Background, ffmpeg::codec::Id::HEVC) => (vec![chosen, other], true),
            (Hardware::BesidePlayer, ffmpeg::codec::Id::HEVC) => (vec![other, chosen], true),
            (Hardware::Direct, ffmpeg::codec::Id::H264) => (vec![chosen], false),
            _ => (Vec::new(), false),
        };
        cards.retain(|c| !failed.contains(c));
        let card = DecodeOn::for_images(&cards, images, spare);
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
        Ok(Self { input, decoder, index, time_base, start, duration, fps, frame_period, hint, card, short_of_memory: false, images, height: None })
    }

    /// Jumps to the keyframe at or before second `t` (the frames up to `t` still have to be skipped).
    pub(super) fn seek(&mut self, t: f64) -> Result<(), String> {
        let ts = place_of(&self.input, t);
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

        // a new one for each reading: reading into the one before would leave its bytes in memory
        let packet = loop {
            let mut packet = ffmpeg::Packet::empty();
            match packet.read(&mut self.input) {
                Ok(()) => {}
                Err(ffmpeg::Error::Eof) => return Ok(None),
                Err(e) => return Err(tr!("error-read", error = e.to_string())),
            }
            if packet.stream() == self.index {
                break packet;
            }
        };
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
        Converter::new(self.hint).with_height(self.height).convert(&raw, time).map(Some)
    }

    /// Decodes forward from the keyframe before `target` up to the first frame at or after
    /// `target` (within `tol`). Used to bring a source up to the instant of the other one.
    pub(super) fn frame_at(&mut self, target: f64, tol: f64) -> Result<Option<Frame>, String> {
        self.seek(target)?;
        self.decoder.flush();
        let mut conv = Converter::new(self.hint).with_height(self.height);
        let mut raw = ffmpeg::frame::Video::empty();
        let mut result = None;
        'read: loop {
            let mut packet = ffmpeg::Packet::empty();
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

    /// Which card decodes a video, once its images have been checked, and what the check costs.
    /// `GYREX_VIDEO=… GYREX_CARD=<PCI address> cargo test --release checked_card -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn checked_card() {
        init().unwrap();
        hwdecode::prefer(&std::env::var("GYREX_CARD").unwrap_or_default());
        let specs = find_sources(&env_path("GYREX_VIDEO")).unwrap();
        // the first opening also starts the cards
        for turn in ["checked", "known"] {
            for spec in &specs {
                let start = std::time::Instant::now();
                let s = Source::open(spec, threading::Type::Frame, Hardware::Direct).unwrap();
                let ms = start.elapsed().as_millis();
                println!("{turn}: {}x{} decoded by {:?}, opened in {ms} ms", s.decoder.width(), s.decoder.height(), s.card);
            }
        }
        println!("chosen {:?}: right {:?}", hwdecode::card(), DecodeOn::Chosen.is_right(Source::open(&specs[0], threading::Type::Frame, Hardware::Direct).unwrap().images));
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
