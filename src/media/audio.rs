//! Audio: AAC decoding with ffmpeg in a thread, output with cpal.
//! The number of samples played acts as the playback clock.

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

/// Playback of a file's audio starting from a given instant.
/// Dropping it stops both the output and the decoding.
pub struct Audio {
    _output: cpal::Stream,
    c: Arc<Shared>,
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
    pub fn open(path: &Path, from: f64, video_start: f64) -> Result<Option<Self>, String> {
        let mut input = ffmpeg::format::input(path)
            .map_err(|e| tr!("error-audio-open", error = e.to_string()))?;
        let Some(stream) = input.streams().best(ffmpeg::media::Type::Audio) else {
            return Ok(None);
        };
        let index = stream.index();
        let time_base = f64::from(stream.time_base());
        let decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters())
            .and_then(|c| c.decoder().audio())
            .map_err(|e| tr!("error-audio-decoder", error = e.to_string()))?;

        if from > 0.0 {
            // SAFETY: `input` is an open, valid context; only one field is read.
            let file_start = unsafe { (*input.as_ptr()).start_time };
            let base = if file_start != ffmpeg::ffi::AV_NOPTS_VALUE { file_start } else { 0 };
            let ts = base + (from * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
            input.seek(ts, ..ts).map_err(|e| tr!("error-audio-seek", error = e.to_string()))?;
        }

        // audio output: default device, f32 samples
        let device = cpal::default_host()
            .default_output_device()
            .ok_or_else(|| tr!("error-audio-no-device"))?;
        let config: cpal::StreamConfig = device
            .default_output_config()
            .map_err(|e| tr!("error-audio-config", error = e.to_string()))?
            .into();

        let c = Arc::new(Shared {
            queue: Mutex::new(VecDeque::new()),
            channels: config.channels as usize,
            sample_rate: config.sample_rate,
            start: AtomicU64::new(u64::MAX),
            played: AtomicU64::new(0),
            latency_us: AtomicU64::new(0),
            // silent until who opens it says that it plays
            paused: AtomicBool::new(true),
            volume: AtomicU32::new(1.0f32.to_bits()),
            decoding_done: AtomicBool::new(false),
            failed: AtomicBool::new(false),
            stop: AtomicBool::new(false),
        });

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
        thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                let timing = (time_base, video_start, from);
                if let Err(e) = decode(input, decoder, index, timing, &cd) {
                    eprintln!("audio: decoding stopped: {e}");
                    cd.failed.store(true, Ordering::Relaxed);
                }
                cd.decoding_done.store(true, Ordering::Relaxed);
            })
            .map_err(|e| tr!("error-audio-thread", error = e.to_string()))?;

        Ok(Some(Self { _output: output, c }))
    }

    /// Time (s) of what is being heard now; `None` until the audio has started.
    pub fn time(&self) -> Option<f64> {
        let start = self.c.start.load(Ordering::Relaxed);
        if start == u64::MAX || self.c.played.load(Ordering::Relaxed) == 0 {
            return None;
        }
        let played = self.c.played.load(Ordering::Relaxed) as f64 / f64::from(self.c.sample_rate);
        let latency = self.c.latency_us.load(Ordering::Relaxed) as f64 / 1e6;
        Some(f64::from_bits(start) + (played - latency).max(0.0))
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

/// Decoding thread: fills the queue keeping about `BUFFER_SECONDS` seconds ready.
fn decode(
    mut input: ffmpeg::format::context::Input,
    mut decoder: ffmpeg::decoder::Audio,
    index: usize,
    (time_base, video_start, from): (f64, f64, f64),
    c: &Shared,
) -> Result<(), String> {
    let out_format = Sample::F32(SampleLayout::Packed);
    let out_layout = ChannelLayout::default(c.channels as i32);
    let mut resampler: Option<Resampler> = None;
    let mut raw = ffmpeg::frame::Audio::empty();
    let buffer = (BUFFER_SECONDS * f64::from(c.sample_rate)) as usize * c.channels;

    let mut drain = |decoder: &mut ffmpeg::decoder::Audio| -> Result<bool, String> {
        while decoder.receive_frame(&mut raw).is_ok() {
            if c.stop.load(Ordering::Relaxed) {
                return Ok(false);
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
            let bytes = &converted.data(0)[..n * c.channels * 4];
            let mut samples: Vec<f32> =
                bytes.chunks_exact(4).map(|b| f32::from_ne_bytes([b[0], b[1], b[2], b[3]])).collect();

            // discard what comes before `from` (sample-accurate)
            let mut first_time = time;
            if time < from {
                let skip = (((from - time) * f64::from(c.sample_rate)) as usize).min(n);
                samples.drain(..skip * c.channels);
                first_time = time + skip as f64 / f64::from(c.sample_rate);
            }
            if samples.is_empty() {
                continue;
            }

            // wait for the sound card to consume, if the buffer is already full
            while c.queue.lock().unwrap().len() > buffer {
                if c.stop.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                thread::sleep(Duration::from_millis(10));
            }
            let mut queue = c.queue.lock().unwrap();
            if c.start.load(Ordering::Relaxed) == u64::MAX {
                c.start.store(first_time.to_bits(), Ordering::Relaxed);
            }
            queue.extend(samples);
        }
        Ok(true)
    };

    loop {
        let mut packet = ffmpeg::Packet::empty();
        // not `packets()`, which ends in the same way at the end of the file and when the disk goes away
        match packet.read(&mut input) {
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
        if !drain(&mut decoder)? {
            return Ok(());
        }
    }
    decoder.send_eof().map_err(|e| format!("decoding error: {e}"))?;
    drain(&mut decoder)?;
    Ok(())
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
        let audio = Audio::open(Path::new(&path), 60.0, 0.0).unwrap().expect("no audio");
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
}
