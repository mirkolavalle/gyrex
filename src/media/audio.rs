//! Audio: AAC decoding with ffmpeg in a thread, output with cpal.
//! The number of samples played acts as the playback clock, also where the speed changes: there the sound
//! gives way to a silence exactly as long as that part lasts, and starts again from its end.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use ffmpeg::ChannelLayout;
use ffmpeg::format::Sample;
use ffmpeg::format::sample::Type as SampleLayout;
use ffmpeg::software::resampling::Context as Resampler;
use ffmpeg_next as ffmpeg;
use crate::reframe::speed::Speeds;
use crate::tr;

/// How much decoded audio to keep ready (seconds).
const BUFFER_SECONDS: f64 = 0.5;

/// State shared between the decoding thread, the audio callback and the window.
struct Shared {
    /// Interleaved samples (f32) ready to be played.
    queue: Mutex<VecDeque<f32>>,
    channels: usize,
    sample_rate: u32,
    /// Time (s) of the first sample put in the queue, as f64 bits; u64::MAX = not yet.
    start: AtomicU64,
    /// Audio frames (samples per channel) already handed to the sound card.
    played: AtomicU64,
    /// Delay between callback and actual output from the speakers, in microseconds.
    latency_us: AtomicU64,
    paused: AtomicBool,
    /// Volume (f32 as bits), already including mute.
    volume: AtomicU32,
    /// Decoding has finished (end of file or error).
    decoding_done: AtomicBool,
    /// It finished because of an error.
    failed: AtomicBool,
    /// Asks the decoding thread to stop.
    stop: AtomicBool,
}

impl Shared {
    fn new(channels: usize, sample_rate: u32) -> Self {
        Self {
            queue: Mutex::new(VecDeque::new()),
            channels,
            sample_rate,
            start: AtomicU64::new(u64::MAX),
            played: AtomicU64::new(0),
            latency_us: AtomicU64::new(0),
            // silent until who opens it says that it plays
            paused: AtomicBool::new(true),
            volume: AtomicU32::new(1.0f32.to_bits()),
            decoding_done: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        }
    }
}

/// Playback of a file's audio starting from a given instant.
/// Dropping it stops both the output and the decoding.
pub struct Audio {
    _output: cpal::Stream,
    c: Arc<Shared>,
    speeds: Speeds,
}

impl Drop for Audio {
    fn drop(&mut self) {
        self.c.stop.store(true, Ordering::Relaxed);
    }
}

impl Audio {
    /// Opens the file's audio from second `from`. `video_start` is the time (s) of the video stream
    /// that corresponds to 0, so audio and video use the same reference.
    /// Returns `Ok(None)` if the file has no audio.
    pub fn open(path: &Path, from: f64, video_start: f64, speeds: &Speeds) -> Result<Option<Self>, String> {
        let Some(mut track) = Track::open(path, video_start)? else { return Ok(None) };
        if from > 0.0 {
            track.seek(from)?;
        }

        // audio output: default device, f32 samples
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| tr!("error-audio-no-device"))?;
        let config: cpal::StreamConfig = device
            .default_output_config()
            .map_err(|e| tr!("error-audio-config", error = e.to_string()))?
            .into();

        let c = Arc::new(Shared::new(config.channels as usize, config.sample_rate));

        let cc = Arc::clone(&c);
        let output = device
            .build_output_stream(
                config,
                move |out: &mut [f32], info: &cpal::OutputCallbackInfo| play(&cc, out, info),
                |e| eprintln!("audio: {e}"),
                None,
            )
            .map_err(|e| tr!("error-audio-output-open", error = e.to_string()))?;
        output.play().map_err(|e| tr!("error-audio-output-start", error = e.to_string()))?;

        let cd = Arc::clone(&c);
        let changes = speeds.clone();
        thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                if let Err(e) = decode(track, from, &changes, &cd) {
                    eprintln!("audio: decoding stopped: {e}");
                    cd.failed.store(true, Ordering::Relaxed);
                }
                cd.decoding_done.store(true, Ordering::Relaxed);
            })
            .map_err(|e| tr!("error-audio-thread", error = e.to_string()))?;

        Ok(Some(Self { _output: output, c, speeds: speeds.clone() }))
    }

    /// Time (s) of what is being heard now; `None` until the audio has started.
    pub fn time(&self) -> Option<f64> {
        let start = self.c.start.load(Ordering::Relaxed);
        if start == u64::MAX || self.c.played.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let played = self.c.played.load(Ordering::Relaxed) as f64 / f64::from(self.c.sample_rate);
        let latency = self.c.latency_us.load(Ordering::Relaxed) as f64 / 1e6;
        Some(self.speeds.after(f64::from_bits(start), played - latency))
    }

    pub fn set_paused(&self, paused: bool) {
        self.c.paused.store(paused, Ordering::Relaxed);
    }

    pub fn set_volume(&self, volume: f32) {
        self.c.volume.store(volume.to_bits(), Ordering::Relaxed);
    }

    /// The audio is over: decoding finished and queue empty.
    pub fn is_exhausted(&self) -> bool {
        self.c.decoding_done.load(Ordering::Relaxed) && self.c.queue.lock().unwrap().is_empty()
    }

    /// Decoding stopped before the end, because of an error.
    pub fn failed(&self) -> bool {
        self.c.failed.load(Ordering::Relaxed)
    }
}

/// Sound card callback: copies from the queue, silence if paused or if audio is missing.
fn play(c: &Shared, out: &mut [f32], info: &cpal::OutputCallbackInfo) {
    let ts = info.timestamp();
    let latency = ts.playback.duration_since(ts.callback);
    c.latency_us.store(latency.as_micros() as u64, Ordering::Relaxed);

    if c.paused.load(Ordering::Relaxed) {
        out.fill(0.0);
        return;
    }
    let volume = f32::from_bits(c.volume.load(Ordering::Relaxed));
    let mut queue = c.queue.lock().unwrap();
    let n = out.len().min(queue.len()) / c.channels * c.channels;
    for (o, s) in out[..n].iter_mut().zip(queue.drain(..n)) {
        *o = s * volume;
    }
    drop(queue);
    out[n..].fill(0.0);
    c.played.fetch_add((n / c.channels) as u64, Ordering::Relaxed);
}

/// The audio of an open file.
struct Track {
    input: ffmpeg::format::context::Input,
    decoder: ffmpeg::decoder::Audio,
    index: usize,
    time_base: f64,
    /// Time (s) of the video stream that corresponds to 0.
    video_start: f64,
}

impl Track {
    fn open(path: &Path, video_start: f64) -> Result<Option<Self>, String> {
        let input = ffmpeg::format::input(path)
            .map_err(|e| tr!("error-audio-open", error = e.to_string()))?;
        let Some(stream) = input.streams().best(ffmpeg::media::Type::Audio) else {
            return Ok(None);
        };
        let index = stream.index();
        let time_base = f64::from(stream.time_base());
        let decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .and_then(|c| c.decoder().audio())
            .map_err(|e| tr!("error-audio-decoder", error = e.to_string()))?;
        Ok(Some(Self { input, decoder, index, time_base, video_start }))
    }

    /// Jumps a little before second `t`.
    fn seek(&mut self, t: f64) -> Result<(), String> {
        // SAFETY: `input` is an open, valid context; only one field is read.
        let file_start = unsafe { (*self.input.as_ptr()).start_time };
        let base = if file_start != ffmpeg::ffi::AV_NOPTS_VALUE { file_start } else { 0 };
        let ts = base + (t * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
        self.input.seek(ts, ..ts).map_err(|e| tr!("error-audio-seek", error = e.to_string()))?;
        self.decoder.flush();
        Ok(())
    }
}

/// Puts samples in the queue, keeping about `BUFFER_SECONDS` seconds ready.
struct Filler<'a> {
    c: &'a Shared,
    /// Audio frames put in the queue until now.
    sent: u64,
}

impl Filler<'_> {
    /// `time`: that of the first sample. `false` if nobody wants them any more.
    fn push(&mut self, time: f64, samples: impl ExactSizeIterator<Item = f32>) -> bool {
        let c = self.c;
        let buffer = (BUFFER_SECONDS * f64::from(c.sample_rate)) as usize * c.channels;
        // wait for the sound card to consume, if the buffer is already full
        while c.queue.lock().unwrap().len() > buffer {
            if c.stop.load(Ordering::Relaxed) {
                return false;
            }
            thread::sleep(Duration::from_millis(10));
        }
        self.sent += (samples.len() / c.channels) as u64;
        let mut queue = c.queue.lock().unwrap();
        if c.start.load(Ordering::Relaxed) == u64::MAX {
            c.start.store(time.to_bits(), Ordering::Relaxed);
        }
        queue.extend(samples);
        !c.stop.load(Ordering::Relaxed)
    }

    /// Silence from second `time` until the moment when second `to` must be heard. Counted from the first
    /// sample of all: however many the changes, the roundings do not add up.
    fn silence(&mut self, time: f64, to: f64, speeds: &Speeds) -> bool {
        let start = match self.c.start.load(Ordering::Relaxed) {
            u64::MAX => time,
            bits => f64::from_bits(bits),
        };
        let rate = f64::from(self.c.sample_rate);
        let until = (speeds.lasting(start, to) * rate).round() as u64;
        while self.sent < until {
            let n = (until - self.sent).min(u64::from(self.c.sample_rate) / 10) as usize;
            if !self.push(time, vec![0.0; n * self.c.channels].into_iter()) {
                return false;
            }
        }
        true
    }
}

/// How a piece of sound ended.
#[derive(PartialEq)]
enum Ended {
    /// Where it had to.
    There,
    EndOfFile,
    /// Nobody wants it any more.
    Stopped,
}

/// Decoding thread: fills the queue from second `from`.
fn decode(mut track: Track, from: f64, speeds: &Speeds, c: &Shared) -> Result<(), String> {
    let mut filler = Filler { c, sent: 0 };
    let mut t = from;
    loop {
        if let Some((range, _)) = speeds.change_at(t) {
            if !filler.silence(t, range.end, speeds) {
                return Ok(());
            }
            t = range.end;
            track.seek(t)?;
        } else {
            let until = speeds.next_start(t).unwrap_or(f64::INFINITY);
            if sound(&mut track, t, until, speeds, &mut filler)? != Ended::There {
                return Ok(());
            }
            t = until;
        }
    }
}

/// The sound from second `from` to second `until`, to the sample, fading next to the changes of speed.
fn sound(track: &mut Track, from: f64, until: f64, speeds: &Speeds, filler: &mut Filler) -> Result<Ended, String> {
    let c = filler.c;
    let Track { input, decoder, index, time_base, video_start } = track;
    let (index, time_base, video_start) = (*index, *time_base, *video_start);
    let out_format = Sample::F32(SampleLayout::Packed);
    let out_layout = ChannelLayout::default(c.channels as i32);
    let mut resampler: Option<Resampler> = None;
    let mut raw = ffmpeg::frame::Audio::empty();
    let out_rate = f64::from(c.sample_rate);

    // `None`: go on
    let mut drain = |decoder: &mut ffmpeg::decoder::Audio| -> Result<Option<Ended>, String> {
        while decoder.receive_frame(&mut raw).is_ok() {
            if c.stop.load(Ordering::Relaxed) {
                return Ok(Some(Ended::Stopped));
            }
            let rs = match &mut resampler {
                Some(r) => r,
                None => resampler.insert(
                    Resampler::get(
                        raw.format(),
                        raw.channel_layout(),
                        raw.rate(),
                        out_format,
                        out_layout,
                        c.sample_rate,
                    )
                    .map_err(|e| format!("resampler not available: {e}"))?,
                ),
            };
            // enough room even if the output sample rate is higher
            let capacity = raw.samples() * c.sample_rate as usize / raw.rate() as usize + 64;
            let mut converted = ffmpeg::frame::Audio::new(out_format, capacity, out_layout);
            rs.run(&raw, &mut converted).map_err(|e| format!("resampling error: {e}"))?;

            // time of the first sample of this block, on the video's time scale
            let time = raw.timestamp().unwrap_or(0) as f64 * time_base - video_start;
            let n = converted.samples();
            // only what is between the two ends
            let sample_at = |t: f64| ((t - time).max(0.0) * out_rate).round().min(n as f64) as usize;
            let (first, last) = (sample_at(from), sample_at(until));
            if first < last {
                let bytes = &converted.data(0)[first * c.channels * 4..last * c.channels * 4];
                let mut samples: Vec<f32> = bytes.chunks_exact(4).map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]])).collect();
                let time = time + first as f64 / out_rate;
                speeds.soften(time, out_rate, c.channels, &mut samples);
                if !filler.push(time, samples.into_iter()) {
                    return Ok(Some(Ended::Stopped));
                }
            }
            if time + n as f64 / out_rate >= until {
                return Ok(Some(Ended::There));
            }
        }
        Ok(None)
    };

    loop {
        let mut packet = ffmpeg::Packet::empty();
        // not `packets()`, which ends in the same way at the end of the file and when the disk goes away
        match packet.read(input) {
            Ok(()) => {}
            Err(ffmpeg::Error::Eof) => break,
            // a damaged packet: the next ones may be good
            Err(ffmpeg::Error::InvalidData) => continue,
            Err(e) => return Err(tr!("error-read", error = e.to_string())),
        }
        if packet.stream() != index {
            continue;
        }
        #[cfg(test)]
        if crate::media::video::faults::hit(FAULTY_AUDIO, packet.pts().unwrap_or(0) as f64 * time_base - video_start) {
            return Err("fault of the test".into());
        }
        decoder.send_packet(&packet).map_err(|e| format!("decoding error: {e}"))?;
        if let Some(ended) = drain(decoder)? {
            return Ok(ended);
        }
    }
    decoder.send_eof().map_err(|e| format!("decoding error: {e}"))?;
    Ok(drain(decoder)?.unwrap_or(Ended::EndOfFile))
}

/// In place of the stream, for a fault of the audio in the tests.
#[cfg(test)]
pub const FAULTY_AUDIO: usize = usize::MAX - 1;

#[cfg(test)]
mod test {
    use super::*;

    /// The audio clock must start from the chosen point and advance in real time.
    /// Plays at zero volume. `GYREX_VIDEO=... cargo test audio_clock -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn audio_clock() {
        ffmpeg::init().unwrap();
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let audio = Audio::open(Path::new(&path), 60.0, 0.0, &Speeds::default()).unwrap().expect("no audio");
        audio.set_volume(0.0);
        audio.set_paused(false);
        let mut first = None;
        for _ in 0..200 {
            if let Some(t) = audio.time() {
                first = Some((t, std::time::Instant::now()));
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let (t0, i0) = first.expect("the audio did not start");
        thread::sleep(Duration::from_secs(2));
        let t1 = audio.time().unwrap();
        let real = i0.elapsed().as_secs_f64();
        println!(
            "partito a {t0:.3} s; dopo {real:.3} s reali segna {t1:.3} s (avanzato {:.3}); latenza {:.1} ms; {} Hz, {} canali",
            t1 - t0,
            audio.c.latency_us.load(Ordering::Relaxed) as f64 / 1000.0,
            audio.c.sample_rate,
            audio.c.channels
        );
        assert!((t0 - 60.0).abs() < 0.2);
        assert!((t1 - t0 - real).abs() < 0.1);
    }

    /// Where the speed changes there is silence as long as it must be, and then the very samples of the end,
    /// but for the fades; sharp and gradual.
    /// `GYREX_VIDEO=... cargo test --release silence_where_the_speed_changes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn silence_where_the_speed_changes() {
        use crate::marks::Change::{MarkEnd, MarkStart};
        use crate::reframe::speed::{Change, Rate};
        ffmpeg::init().unwrap();
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let heard = |from: f64, speeds: &Speeds| {
            let track = Track::open(Path::new(&path), 0.0).unwrap().expect("no audio");
            let c = Shared::new(2, 48000);
            let mut all = Vec::new();
            thread::scope(|s| {
                let decoding = s.spawn(|| decode(track, from, speeds, &c).unwrap());
                while !decoding.is_finished() || !c.queue.lock().unwrap().is_empty() {
                    all.extend(c.queue.lock().unwrap().drain(..));
                    thread::sleep(Duration::from_millis(1));
                }
            });
            all.chunks_exact(2).map(|s| s[0]).collect::<Vec<_>>()
        };
        let mut speeds = Speeds::new(9.0);
        // the last two touch
        for (i, (start, end, rate)) in [(1.0, 3.013, 8.0), (4.0, 5.0, 0.25), (6.1, 7.0, 16.0), (7.0, 8.0, 2.0)].into_iter().enumerate() {
            speeds.apply(Change::Place(MarkStart(start)));
            speeds.apply(Change::Place(MarkEnd(end)));
            speeds.apply(Change::Rate(i, Rate::try_from(rate).unwrap()));
        }
        assert_eq!(speeds.iter().len(), 4);
        let plain = heard(0.0, &Speeds::default());
        let fade = (crate::reframe::speed::FADE * 48000.0) as usize + 2;
        for (from, gradual) in [(0.0, false), (2.0, false), (0.0, true), (2.0, true)] {
            (0..4).for_each(|i| {
                speeds.apply(Change::Gradual(i, gradual));
            });
            let changed = heard(from, &speeds);
            for (start, end) in [(0.0, 1.0), (3.013, 4.0), (5.0, 6.1), (8.0, 9.0)] {
                if start < from {
                    continue;
                }
                let n = ((end - start) * 48000.0) as usize - if end < 9.0 { fade } else { 2 };
                let (a, b) = ((start * 48000.0).round() as usize, (speeds.lasting(from, start) * 48000.0).round() as usize);
                // the decoder is not yet settled in the first block after a jump
                let skip = if start > 0.0 { 1100 } else { 0 };
                let worst = (skip..n).map(|i| (plain[a + i] - changed[b + i]).abs()).fold(0.0, f32::max);
                let loudest = plain[a..a + n].iter().fold(0.0f32, |m, s| m.max(s.abs()));
                println!("from {from}, gradual {gradual}: {start}-{end} s heard at {:.4} s, differs by {worst:.5} of {loudest:.3}", b as f64 / 48000.0);
                assert!(worst < 0.002 && loudest > 0.005);
                assert!(b == 0 || changed[b.saturating_sub(2000)..b - 2].iter().all(|s| *s == 0.0));
            }
        }
    }
}
