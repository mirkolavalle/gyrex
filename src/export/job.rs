//! An export from start to end: it runs in a thread `export` with progress and cancel, like the
//! copier. It makes one file after another, one for each `Job`; what is finished stays, however it ends.
//! The frames come drawn from `pipeline`, `video_encoder` compresses them and `audio` writes the sound.
//! The file is written as `NAME.part` and renamed only when complete; so is its light copy, made with it.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::wgpu;
use ffmpeg_next as ffmpeg;

use super::audio::{Beginning, Sound};
use super::pipeline::{CardWatch, Part, Pipeline, Slower};
use super::video_encoder::VideoEncoder;
use super::{light, spherical};
use crate::export::{Format, Job};
use crate::gpu::render::YuvImage;
use crate::media::hwdecode::DecodeOn;
use crate::media::stuck::{self, Watch};
use crate::tr;

/// Frame rate when the video does not say (the X2's 29.97).
const DEFAULT_RATE: (i32, i32) = (30000, 1001);

/// How the export went.
#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Completed {
        bytes: u64,
        elapsed: Duration,
    },
    /// Stopped by the user: of the file in progress nothing is left.
    Cancelled,
    /// Stopped by an error (text for the user).
    Failed(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    /// Opening files, preparing the GPU and the encoder.
    Starting,
    Encoding,
    /// Flushing the encoder and closing the file.
    Finishing,
}

/// Every how often (real time) a small copy of the frame just exported is made, for the
/// preview of the Export window.
const SNAPSHOT_EVERY: Duration = Duration::from_secs(2);
/// Width of that copy (pixels).
const SNAPSHOT_WIDTH: u32 = 480;

/// Small RGBA copy of an exported frame (exactly what goes into the file).
#[derive(Debug)]
pub struct Snapshot {
    /// Increases with each new snapshot (the window uploads it only when it changes).
    pub serial: u64,
    /// Time of the frame, seconds from the start of the video.
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Snapshot {
    /// Shrinks `image` (YUV 4:2:0, BT.709, TV range) to about `SNAPSHOT_WIDTH` pixels wide,
    /// averaging the luma over each block.
    fn from_image(image: &YuvImage, time: f64, serial: u64) -> Self {
        let (w, h) = (image.width as usize, image.height as usize);
        let step = (image.width.div_ceil(SNAPSHOT_WIDTH) as usize).max(1);
        let (sw, sh) = (w / step, h / step);
        let mut rgba = Vec::with_capacity(sw * sh * 4);
        for row in 0..sh {
            for col in 0..sw {
                let (x0, y0) = (col * step, row * step);
                let mut sum = 0u32;
                for y in y0..y0 + step {
                    sum += image.y[y * w + x0..y * w + x0 + step].iter().map(|&v| v as u32).sum::<u32>();
                }
                let luma = sum as f32 / (step * step) as f32;
                let c = (y0 + step / 2) / 2 * (w / 2) + (x0 + step / 2) / 2;
                let (u, v) = (image.u[c] as f32 - 128.0, image.v[c] as f32 - 128.0);
                let l = (luma - 16.0) * (255.0 / 219.0);
                let k = 255.0 / 224.0;
                let r = l + 1.5748 * k * v;
                let g = l - 0.1873 * k * u - 0.4681 * k * v;
                let b = l + 1.8556 * k * u;
                rgba.extend([r, g, b].map(|x| x.round().clamp(0.0, 255.0) as u8));
                rgba.push(255);
            }
        }
        Self { serial, time, width: sw as u32, height: sh as u32, rgba }
    }
}

/// State of the export, read by the window at every repaint.
#[derive(Clone, Debug)]
pub struct Progress {
    /// Frames of all the files together.
    pub frames_done: u64,
    /// Estimated number of frames in all.
    pub frames_total: u64,
    /// Those of the files before the one in progress.
    frames_before: u64,
    pub files: usize,
    /// Which span is in progress, from 1, and how many they are in all the files.
    pub span: usize,
    pub spans: usize,
    /// The finished ones.
    pub done: Vec<PathBuf>,
    pub started: Instant,
    pub state: State,
    /// Why it is slow, if it is.
    pub slower: Option<Slower>,
    /// Present when the export is over.
    pub outcome: Option<Outcome>,
    /// Time taken, fixed when the export is over.
    finished: Option<Duration>,
    /// The last snapshot of the output (`SNAPSHOT_EVERY`).
    pub snapshot: Option<Arc<Snapshot>>,
}

impl Progress {
    pub fn elapsed(&self) -> Duration {
        self.finished.unwrap_or_else(|| self.started.elapsed())
    }

    /// Frames per second so far.
    pub fn fps(&self) -> f64 {
        let s = self.elapsed().as_secs_f64();
        if s > 0.5 { self.frames_done as f64 / s } else { 0.0 }
    }

    /// `frames` of this file are written; `snapshot` replaces the last one if there is a new one.
    fn frame_done(&mut self, frames: u64, snapshot: Option<Arc<Snapshot>>) {
        self.frames_done = self.frames_before + frames;
        if snapshot.is_some() {
            self.snapshot = snapshot;
        }
    }

    /// Estimated seconds left (`None` while the speed is not known yet).
    pub fn seconds_left(&self) -> Option<f64> {
        let fps = self.fps();
        (fps > 0.0).then(|| self.frames_total.saturating_sub(self.frames_done) as f64 / fps)
    }
}

/// An export in progress. Dropping it cancels the export and waits for the thread.
pub struct Exporter {
    progress: Arc<Mutex<Progress>>,
    cancel: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Exporter {
    /// Starts exporting `jobs`, one after the other. `wake` is called whenever the progress changes.
    pub fn start(jobs: Vec<Job>, device: wgpu::Device, queue: wgpu::Queue, wake: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let progress = Arc::new(Mutex::new(Progress {
            frames_done: 0,
            frames_total: 0,
            frames_before: 0,
            files: jobs.len(),
            span: 0,
            spans: jobs.iter().map(|j| j.spans.len()).sum(),
            done: Vec::new(),
            started: Instant::now(),
            state: State::Starting,
            slower: None,
            outcome: None,
            finished: None,
            snapshot: None,
        }));
        let cancel = Arc::new(AtomicBool::new(false));
        let (p, c) = (Arc::clone(&progress), Arc::clone(&cancel));
        let thread = thread::Builder::new()
            .name("export".into())
            .spawn(move || {
                let wake = Arc::new(wake);
                let outcome = export_all(jobs, &device, &queue, &p, &c, &wake);
                {
                    let mut p = p.lock().unwrap();
                    p.finished = Some(p.started.elapsed());
                    p.outcome = Some(outcome);
                }
                wake();
            })
            .map_err(|e| tr!("error-export-thread", error = e.to_string()))?;
        Ok(Self { progress, cancel, thread: Some(thread) })
    }

    pub fn progress(&self) -> Progress {
        self.progress.lock().unwrap().clone()
    }

    /// Asks to stop; the thread stops after the frame in progress.
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Drop for Exporter {
    fn drop(&mut self) {
        self.cancel();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Exports the files in turn, up to the first that does not succeed.
fn export_all(
    jobs: Vec<Job>,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    progress: &Arc<Mutex<Progress>>,
    cancel: &Arc<AtomicBool>,
    wake: &Arc<impl Fn() + Send + Sync + 'static>,
) -> Outcome {
    let frames: Vec<u64> = jobs.iter().map(expected_frames).collect();
    progress.lock().unwrap().frames_total = frames.iter().sum();
    let mut bytes = 0;
    for (i, job) in jobs.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Outcome::Cancelled;
        }
        {
            let mut p = progress.lock().unwrap();
            p.frames_before = frames[..i].iter().sum();
            (p.frames_done, p.state) = (p.frames_before, State::Starting);
        }
        wake();
        let output = job.output.clone();
        match export(job, device.clone(), queue.clone(), progress, cancel, wake) {
            Ok(Some(size)) => {
                bytes += size;
                progress.lock().unwrap().done.push(output);
            }
            Ok(None) => return Outcome::Cancelled,
            Err(e) => return Outcome::Failed(e),
        }
    }
    Outcome::Completed { bytes, elapsed: progress.lock().unwrap().started.elapsed() }
}

/// Exports one file, with its light copy if asked, and removes the `.part` files unless it succeeded: their
/// size, or `None` if cancelled. The work is done by a thread of its own, which is left behind if the graphics
/// card does not answer.
fn export(
    job: Job,
    device: wgpu::Device,
    queue: wgpu::Queue,
    progress: &Arc<Mutex<Progress>>,
    cancel: &Arc<AtomicBool>,
    wake: &Arc<impl Fn() + Send + Sync + 'static>,
) -> Result<Option<u64>, String> {
    let light = job.light.then(|| light::path_for(&job.output));
    let files: Vec<_> = [job.output.clone()].into_iter().chain(light).map(|output| (part_of(&output), output)).collect();
    let watch = Arc::new(Watch::default());
    let drawing = Arc::new(CardWatch::default());
    let (send, done) = mpsc::sync_channel(1);
    let work = {
        let (progress, cancel, wake) = (Arc::clone(progress), Arc::clone(cancel), Arc::clone(wake));
        let (watch, drawing) = (Arc::clone(&watch), Arc::clone(&drawing));
        move || {
            // nobody listens any more if it was left behind
            let shared = Shared { progress: &progress, cancel: &cancel, watch: &watch, drawing: &drawing, wake: &*wake };
            let _ = send.send(encode(&job, &device, &queue, &shared));
        }
    };
    let result = match thread::Builder::new().name("encode".into()).spawn(work) {
        Ok(thread) => wait(&done, thread, &watch, &drawing, cancel),
        Err(e) => Err(tr!("error-export-thread", error = e.to_string())),
    };
    let result = result.and_then(|whole| {
        if !whole {
            return Ok(None);
        }
        let mut bytes = 0;
        for (part, output) in &files {
            std::fs::rename(part, output)
                .map_err(|e| tr!("error-save-path", path = output.display().to_string(), error = e.to_string()))?;
            bytes += std::fs::metadata(output).map(|m| m.len()).unwrap_or(0);
        }
        Ok(Some(bytes))
    });
    if !matches!(result, Ok(Some(_))) {
        for (part, _) in &files {
            let _ = std::fs::remove_file(part);
        }
    }
    result
}

/// The name of a file until it is complete.
fn part_of(output: &Path) -> PathBuf {
    let mut part = output.as_os_str().to_os_string();
    part.push(".part");
    PathBuf::from(part)
}

/// Waits for the thread that encodes, as long as the graphics card answers.
fn wait(
    done: &mpsc::Receiver<Result<bool, String>>,
    thread: JoinHandle<()>,
    watch: &Watch,
    drawing: &CardWatch,
    cancel: &AtomicBool,
) -> Result<bool, String> {
    loop {
        match done.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => {
                let _ = thread.join();
                return result;
            }
            Err(RecvTimeoutError::Timeout) if drawing.expired() || watch.expired() => {
                // every export draws on the card, only some also encode there
                let drawing = drawing.expired();
                if drawing {
                    stuck::drawing_stopped();
                }
                stuck::leave(DecodeOn::Chosen, vec![thread]);
                // should the card answer after all, that thread must stop there
                let asked = cancel.swap(true, Ordering::Relaxed);
                return match (asked, drawing) {
                    (true, _) => Ok(false),
                    (false, true) => Err(tr!("error-gpu-drawing-stuck")),
                    (false, false) => Err(tr!("error-export-gpu-stuck")),
                };
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(tr!("error-export-thread", error = "panic")),
        }
    }
}

/// What the thread that encodes shares with the others.
struct Shared<'a> {
    progress: &'a Mutex<Progress>,
    cancel: &'a AtomicBool,
    /// Since when the graphics card has been encoding without an answer.
    watch: &'a Arc<Watch>,
    /// The same for its drawing.
    drawing: &'a CardWatch,
    wake: &'a dyn Fn(),
}

/// A file being written: the video, and the audio beside it.
struct Track {
    part: PathBuf,
    // closed before the encoder, for that can take the card
    output: ffmpeg::format::context::Output,
    video: VideoEncoder,
    audio: Option<Sound>,
}

impl Track {
    fn open(job: &Job, from: f64, rate: ffmpeg::Rational, watch: &Arc<Watch>) -> Result<Self, String> {
        let part = part_of(&job.output);
        let mut output =
            ffmpeg::format::output_as(&part, "mp4").map_err(|e| tr!("error-create-path", path = part.display().to_string(), error = e.to_string()))?;
        let video = VideoEncoder::open(job, rate, &mut output, watch)?;
        let audio = Sound::open(&job.video, from, &job.speeds, &mut output)?;
        if job.format == Format::Spherical {
            output.set_metadata(ffmpeg::Dictionary::from_iter([("comment", spherical::comment(job.stabilization))]));
        }
        output.write_header().map_err(|e| tr!("error-export-header", error = e.to_string()))?;
        Ok(Self { part, output, video, audio })
    }

    /// Goes on with the span that begins at `from`; the one before ends at `at` in the file.
    fn next_span(&mut self, from: f64, at: f64) -> Result<(), String> {
        if let Some(audio) = &mut self.audio {
            audio.next_span(&mut self.output, at, from)?;
        }
        Ok(())
    }

    /// Writes `image`, of the moment `time`, as the frames with these numbers. `begins`: it is the first of
    /// a span.
    fn send(&mut self, image: &YuvImage, numbers: Range<u64>, time: f64, begins: Option<Beginning>) -> Result<(), String> {
        for n in numbers {
            self.video.send(image, n as i64, &mut self.output)?;
        }
        if let Some(audio) = &mut self.audio {
            if let Some(begins) = begins {
                audio.set_span(time, begins);
            }
            audio.write_until(&mut self.output, time + 1.0)?;
        }
        Ok(())
    }

    /// Closes the file and gives back its path.
    fn finish(mut self) -> Result<PathBuf, String> {
        self.video.finish(&mut self.output)?;
        if let Some(audio) = &mut self.audio {
            audio.finish(&mut self.output)?;
        }
        self.output.write_trailer().map_err(|e| tr!("error-export-close", error = e.to_string()))?;
        Ok(self.part)
    }
}

/// Draws and encodes the spans into the `.part` files, one after the other. `Ok(false)` if cancelled.
fn encode(job: &Job, device: &wgpu::Device, queue: &wgpu::Queue, shared: &Shared) -> Result<bool, String> {
    let Shared { progress, cancel, watch, drawing, wake } = *shared;
    let first = job.spans.first().ok_or_else(|| tr!("error-export-no-frames"))?;
    let rate = frame_rate(&job.video)?;
    let frames_before = progress.lock().unwrap().frames_before;

    let mut full = Track::open(job, first.0, rate, watch)?;
    let mut light = if job.light {
        let small = light::alone(job.clone());
        Some((light::Shrinker::new(job.size, small.size)?, Track::open(&small, first.0, rate, watch)?))
    } else {
        None
    };

    let slower = |slower| progress.lock().unwrap().slower = slower;
    let mut frames = 0u64;
    let mut last = f64::MIN;
    let mut snapshot_at: Option<Instant> = None;
    for (i, &(a, b)) in job.spans.iter().enumerate() {
        // where the span starts in the output, or the one before ends
        let at = frames as f64 / f64::from(rate);
        if i > 0 {
            full.next_span(a, at)?;
            if let Some((_, light)) = &mut light {
                light.next_span(a, at)?;
            }
        }
        {
            let mut p = progress.lock().unwrap();
            (p.span, p.slower) = (p.span + 1, None);
        }
        let part = Part { start: a, end: b, period: 1.0 / f64::from(rate) };
        let pipeline = Pipeline::open(job, part, device, queue, cancel, drawing, &slower)?;
        let start_seconds = pipeline.start_seconds();
        progress.lock().unwrap().state = State::Encoding;
        let mut started = false;
        let whole = pipeline.run(|time, image, times| {
            // a span can begin with the frame just before it: if it touches the one before, already there
            if time <= last {
                return Ok(());
            }
            last = time;
            let absolute = time + start_seconds;
            #[cfg(test)]
            if crate::media::video::faults::hit(super::video_encoder::FAULTY_ENCODER, time) {
                return Err(super::video_encoder::encoding_error(job.engine == super::Engine::Gpu, ffmpeg::Error::Unknown));
            }
            let begins = (!started).then_some(Beginning { end: b + start_seconds, at, video_start: start_seconds });
            let numbers = frames..frames + times;
            full.send(&image, numbers.clone(), absolute, begins)?;
            if let Some((shrinker, light)) = &mut light {
                light.send(&shrinker.shrink(&image)?, numbers, absolute, begins)?;
            }
            started = true;
            frames += times;
            // a small copy for the window, the first frame and then every few seconds
            let snapshot = snapshot_at.is_none_or(|s| s.elapsed() >= SNAPSHOT_EVERY).then(|| {
                snapshot_at = Some(Instant::now());
                Arc::new(Snapshot::from_image(&image, time, frames_before + frames))
            });
            progress.lock().unwrap().frame_done(frames, snapshot);
            wake();
            Ok(())
        })?;
        if !whole {
            return Ok(false);
        }
    }
    if frames == 0 {
        return Err(tr!("error-export-no-frames"));
    }

    progress.lock().unwrap().state = State::Finishing;
    wake();
    // closing them takes the card too, and nothing may touch the files if this thread was left behind
    let mut parts = vec![full.finish()?];
    if let Some((_, light)) = light {
        parts.push(light.finish()?);
    }
    if cancel.load(Ordering::Relaxed) {
        return Ok(false);
    }
    if job.format == Format::Spherical {
        // mark it as a 360 video (YouTube, VLC, viewers)
        for part in &parts {
            spherical::inject(part)?;
        }
    }
    Ok(true)
}

/// About how many frames the file will have.
fn expected_frames(job: &Job) -> u64 {
    let rate = frame_rate(&job.video).unwrap_or(ffmpeg::Rational::new(DEFAULT_RATE.0, DEFAULT_RATE.1));
    job.spans.iter().map(|(a, b)| (job.speeds.lasting(*a, *b) * f64::from(rate)).ceil().max(1.0) as u64).sum()
}

/// Frame rate of the video.
fn frame_rate(video: &Path) -> Result<ffmpeg::Rational, String> {
    let input = ffmpeg::format::input(video).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
    let stream = input.streams().best(ffmpeg::media::Type::Video).ok_or_else(|| tr!("error-no-video-stream"))?;
    let rate = stream.avg_frame_rate();
    let known = rate.numerator() > 0 && rate.denominator() > 0;
    Ok(if known { rate } else { ffmpeg::Rational::new(DEFAULT_RATE.0, DEFAULT_RATE.1) })
}

#[cfg(test)]
mod tests {
    use super::super::video_encoder::{FAULTY_ENCODER, encoding_error, gpu_encoding};
    use super::*;
    use crate::export::{Aspect, Codec, Engine, Framing, Quality, SPHERICAL_SIZE, needs_h265, spherical_size};
    use crate::gpu::intake::FAULTY_INTAKE;
    use crate::insta360::stabilization::Mode;

    /// Checks an exported file: video of `size`, audio, ~3 s, ~90 frames.
    fn check(path: &Path, size: [u32; 2]) {
        let mut input = ffmpeg::format::input(path).unwrap();
        let video = input.streams().best(ffmpeg::media::Type::Video).expect("video stream");
        assert!(input.streams().best(ffmpeg::media::Type::Audio).is_some(), "no audio stream");
        let (vi, params) = (video.index(), video.parameters());
        let expected = (3.0 * f64::from(video.avg_frame_rate())).round() as i32;
        let mut decoder = ffmpeg::codec::context::Context::from_parameters(params).unwrap().decoder().video().unwrap();
        assert_eq!([decoder.width(), decoder.height()], size);
        let duration = input.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE);
        assert!((duration - 3.0).abs() < 0.3, "duration {duration}");
        let mut frames = 0;
        let mut decoded = ffmpeg::frame::Video::empty();
        for (stream, packet) in input.packets() {
            if stream.index() == vi {
                decoder.send_packet(&packet).unwrap();
                while decoder.receive_frame(&mut decoded).is_ok() {
                    frames += 1;
                }
            }
        }
        decoder.send_eof().unwrap();
        while decoder.receive_frame(&mut decoded).is_ok() {
            frames += 1;
        }
        assert!((frames as i32 - expected).abs() <= 3, "{frames} frames instead of {expected}");
    }

    /// Every frame of a file (if `with_frames`), small and gray, and the samples of its first channel,
    /// each at its time.
    fn contents(path: &Path, with_frames: bool) -> (Vec<Vec<u8>>, Vec<f32>) {
        use ffmpeg::software::{resampling, scaling};
        let mut input = ffmpeg::format::input(path).unwrap();
        let of = |kind| {
            let stream = input.streams().best(kind).unwrap();
            let context = ffmpeg::codec::context::Context::from_parameters(stream.parameters()).unwrap();
            (stream.index(), f64::from(stream.time_base()), context.decoder())
        };
        let (vi, _, video) = of(ffmpeg::media::Type::Video);
        let (ai, audio_base, audio) = of(ffmpeg::media::Type::Audio);
        let (mut video, mut audio) = (video.video().unwrap(), audio.audio().unwrap());
        let (mut frames, mut samples) = (Vec::new(), Vec::new());
        let (mut scaler, mut resampler) = (None, None);
        let mut take_frames = |video: &mut ffmpeg::decoder::Video| {
            let mut frame = ffmpeg::frame::Video::empty();
            while video.receive_frame(&mut frame).is_ok() {
                let scaler = scaler.get_or_insert_with(|| {
                    let gray = ffmpeg::format::Pixel::GRAY8;
                    scaling::Context::get(frame.format(), frame.width(), frame.height(), gray, 160, 90, scaling::Flags::AREA).unwrap()
                });
                let mut small = ffmpeg::frame::Video::empty();
                scaler.run(&frame, &mut small).unwrap();
                frames.push(small.data(0).chunks(small.stride(0)).flat_map(|row| &row[..160]).copied().collect());
            }
        };
        let mut take_samples = |audio: &mut ffmpeg::decoder::Audio| {
            let mut sound = ffmpeg::frame::Audio::empty();
            while audio.receive_frame(&mut sound).is_ok() {
                let planar = ffmpeg::format::Sample::F32(ffmpeg::format::sample::Type::Planar);
                let (layout, rate) = (sound.channel_layout(), sound.rate());
                let resampler = resampler
                    .get_or_insert_with(|| resampling::Context::get(sound.format(), layout, rate, planar, layout, rate).unwrap());
                let mut converted = ffmpeg::frame::Audio::empty();
                resampler.run(&sound, &mut converted).unwrap();
                let at = (sound.timestamp().unwrap() as f64 * audio_base * f64::from(rate)).round() as i64;
                for (i, s) in (at..).zip(converted.plane::<f32>(0)) {
                    if i >= 0 {
                        samples.resize(samples.len().max(i as usize + 1), 0.0);
                        samples[i as usize] = *s;
                    }
                }
            }
        };
        for (stream, packet) in input.packets() {
            if stream.index() == vi && with_frames {
                video.send_packet(&packet).unwrap();
                take_frames(&mut video);
            } else if stream.index() == ai {
                audio.send_packet(&packet).unwrap();
                take_samples(&mut audio);
            }
        }
        video.send_eof().unwrap();
        take_frames(&mut video);
        audio.send_eof().unwrap();
        take_samples(&mut audio);
        (frames, samples)
    }

    /// With speed changes every frame is the one that the player would show then, and the sound that of the
    /// recording, in its place, with silence where the speed changes. It is compared with the export without
    /// them. Spans and changes: `GYREX_SPANS` = "1-4,5-9" and `GYREX_SPEEDS` = "2-3x0.25,6-8x4"; `GYREX_SHARP=1`: not gradual.
    /// `GYREX_VIDEO=… GYREX_OUT=/dir cargo test --release export_with_speeds -- --ignored --nocapture`
    /// (`GYREX_360=1`: 360 instead of flat; `GYREX_CPU=1`: on the processor).
    #[test]
    #[ignore]
    fn export_with_speeds() {
        use crate::marks::Change::{MarkEnd, MarkStart};
        use crate::reframe::speed::{Change, Rate, Speeds};
        let variable = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("missing {name}"));
        let video = PathBuf::from(variable("GYREX_VIDEO"));
        let out = PathBuf::from(variable("GYREX_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        crate::media::video::init().unwrap();
        let (a_file, set) = (crate::media::video::size_and_duration(&video).unwrap(), |name| std::env::var_os(name).is_some());
        let pair = |s: &str| s.split_once('-').map(|(a, b)| (a.parse::<f64>().unwrap(), b.parse::<f64>().unwrap())).unwrap();
        let spans: Vec<_> = variable("GYREX_SPANS").split(',').map(pair).collect();
        let mut speeds = Speeds::new(a_file.1);
        for (i, change) in variable("GYREX_SPEEDS").split(',').enumerate() {
            let (place, rate) = change.split_once('x').unwrap();
            let (start, end) = pair(place);
            speeds.apply(Change::Place(MarkStart(start)));
            speeds.apply(Change::Place(MarkEnd(end)));
            speeds.apply(Change::Rate(i, Rate::try_from(rate.parse::<f64>().unwrap()).unwrap()));
            speeds.apply(Change::Gradual(i, !set("GYREX_SHARP")));
        }
        let (device, queue) = crate::gpu::direct::without_window();
        let gpu = gpu_encoding().is_some() && !set("GYREX_CPU");
        let export = |name: &str, speeds: Speeds| {
            let job = Job {
                video: video.clone(),
                spans: spans.clone(),
                speeds,
                format: if set("GYREX_360") { Format::Spherical } else { Format::Flat },
                size: if set("GYREX_360") { SPHERICAL_SIZE } else { [1920, 1080] },
                framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
                keyframes: None,
                codec: Codec::H264,
                quality: Quality::High,
                engine: if gpu { Engine::Gpu } else { Engine::Cpu },
                stabilization: Mode::Horizon,
                rolling_shutter: true,
                dynamic_seam: false,
                color: Default::default(),
                output: out.join(name),
                light: false,
            };
            let (output, expected) = (job.output.clone(), expected_frames(&job));
            let exporter = Exporter::start(vec![job], device.clone(), queue.clone(), || {}).unwrap();
            let progress = loop {
                let p = exporter.progress();
                if p.outcome.is_some() {
                    break p;
                }
                thread::sleep(Duration::from_millis(50));
            };
            println!("{name}: {} frames of {expected}, {:.1} fps, {:?}", progress.frames_done, progress.fps(), progress.outcome);
            assert!(matches!(progress.outcome, Some(Outcome::Completed { .. })));
            assert!(progress.frames_done.abs_diff(expected) <= spans.len() as u64);
            output
        };
        let (plain, changed) = (export("plain.mp4", Speeds::default()), export("speeds.mp4", speeds.clone()));
        let fps = f64::from(frame_rate(&video).unwrap());
        let ((plain, _), (frames, sound), (_, recorded)) = (contents(&plain, true), contents(&changed, true), contents(&video, false));

        // the frames, each against those around the one that it should be
        let difference = |a: &[u8], b: &[u8]| a.iter().zip(b).map(|(a, b)| f64::from(a.abs_diff(*b))).sum::<f64>() / a.len() as f64;
        let (mut first, mut n, mut wrong, mut worst) = (0usize, 0usize, 0, 0.0f64);
        for (a, b) in &spans {
            // where the first frame is: at 16× what is missing from there to `a` is several frames
            let start = (a * fps).round() / fps;
            let length = (speeds.lasting(start, *b) * fps).round() as usize;
            for k in 0..length.min(frames.len() - n) {
                let due = first + ((speeds.after(start, k as f64 / fps) - start) * fps + 1e-3).floor() as usize;
                let near = due.saturating_sub(4)..(due + 5).min(plain.len());
                let best = near.map(|i| (difference(&frames[n + k], &plain[i]), i)).min_by(|x, y| x.0.total_cmp(&y.0)).unwrap();
                let here = difference(&frames[n + k], &plain[due.min(plain.len() - 1)]);
                worst = worst.max(here);
                // one before or after: the span may start with the frame just before it
                if best.1.abs_diff(due) > 1 && here > best.0 + 0.3 {
                    wrong += 1;
                }
            }
            n += length;
            first += ((b - a) * fps).round() as usize;
        }
        println!("frames: {} instead of {n}, {wrong} out of place, the worst differs by {worst:.2} of 255", frames.len());
        assert!(frames.len().abs_diff(n) <= 2 * spans.len() && wrong <= frames.len() / 100);

        // the sound
        let rate = 48000.0;
        let mut at = 0.0;
        for (a, b) in &spans {
            let mut t = *a;
            while t < *b {
                let change = speeds.change_at(t);
                let to = change.map_or_else(|| speeds.next_start(t).unwrap_or(*b), |(r, _)| r.end).min(*b);
                let (from, until) = (at + speeds.lasting(*a, t), at + speeds.lasting(*a, to));
                // not the edges, which the compression blurs
                let (i, end) = ((from * rate) as usize + 2400, ((until * rate) as usize).saturating_sub(2400).min(sound.len()));
                if i >= end {
                    t = to;
                    continue;
                }
                if change.is_some() {
                    let loudest = sound[i..end].iter().fold(0.0f32, |m, s| m.max(s.abs()));
                    println!("sound {from:.2}-{until:.2} s: silence, at most {loudest:.5}");
                    assert!(loudest < 1e-3);
                } else {
                    // where it fits best: the first frame is at most one away from the start of the span
                    let original = (t * rate) as i64 + 2400;
                    let error = |shift: i64| {
                        let pairs = (i..end).map(|k| (sound[k], recorded.get((original + shift) as usize + k - i).copied().unwrap_or(0.0)));
                        let (e, s) = pairs.fold((0.0, 0.0), |(e, s), (x, y)| (e + f64::from(x - y).powi(2), s + f64::from(y).powi(2)));
                        10.0 * (s / e.max(1e-12)).log10()
                    };
                    let frame = (rate / fps) as i64 + 2;
                    let (db, shift) = (-frame..=frame).map(|shift| (error(shift), shift)).max_by(|x, y| x.0.total_cmp(&y.0)).unwrap();
                    println!("sound {from:.2}-{until:.2} s: {:.2}-{:.2} s of the recording, {:.2} ms away, noise {db:.1} dB below", t, to, shift as f64 / 48.0);
                    // a recording almost silent is not kept wave by wave
                    let loudness = (sound[i..end].iter().map(|s| f64::from(*s).powi(2)).sum::<f64>() / (end - i) as f64).sqrt();
                    assert!(db > 10.0 || loudness < 1e-3, "loudness {loudness:.5}");
                }
                t = to;
            }
            at += (speeds.lasting(*a, *b) * fps).round() / fps;
        }
        println!("lengths: video {:.3} s, sound {:.3} s", frames.len() as f64 / fps, sound.len() as f64 / rate);
        assert!((frames.len() as f64 / fps - sound.len() as f64 / rate).abs() < 0.1);
    }

    /// The light copy made with a file does not change it, and has the same frames. In two spans, for the sound.
    /// `GYREX_VIDEO=… cargo test --release light_copy_in_one_go -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn light_copy_in_one_go() {
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let out = std::env::temp_dir().join(format!("gyrex-light-{}", std::process::id()));
        std::fs::create_dir_all(&out).unwrap();
        let gpu = gpu_encoding().is_some() && std::env::var("GYREX_CPU").is_err();
        let export = |name: &str, light: bool| {
            let job = Job {
                video: PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO")),
                spans: vec![(0.0, 1.0), (2.0, 4.0)],
                format: Format::Spherical,
                size: SPHERICAL_SIZE,
                framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
                keyframes: None,
                codec: Codec::H265,
                quality: Quality::High,
                engine: if gpu { Engine::Gpu } else { Engine::Cpu },
                stabilization: Mode::Horizon,
                rolling_shutter: true,
                dynamic_seam: true,
                color: Default::default(),
                output: out.join(name),
                light,
                speeds: Default::default(),
            };
            let output = job.output.clone();
            let exporter = Exporter::start(vec![job], device.clone(), queue.clone(), || {}).unwrap();
            let outcome = loop {
                if let Some(o) = exporter.progress().outcome {
                    break o;
                }
                thread::sleep(Duration::from_millis(50));
            };
            println!("{outcome:?}");
            assert!(matches!(outcome, Outcome::Completed { .. }));
            output
        };
        let (without, with) = (export("without_360.mp4", false), export("with_360.mp4", true));
        assert_eq!(std::fs::read_dir(&out).unwrap().count(), 3);
        check(&with, SPHERICAL_SIZE);
        check(&light::path_for(&with), light::size_for(SPHERICAL_SIZE));
        assert!(std::fs::read(without).unwrap() == std::fs::read(with).unwrap(), "the full file has changed");
        std::fs::remove_dir_all(&out).unwrap();
    }

    /// Speed on a longer span (360, GPU encoder if available), with the stage timings:
    /// `GYREX_VIDEO=… GYREX_OUT=/dir GYREX_SECONDS=40 cargo test --release export_speed -- --ignored --nocapture`
    /// (`GYREX_ORIGINAL=1`: as large as the video; `GYREX_H265=1`; `GYREX_CPU=1`: on the processor).
    #[test]
    #[ignore]
    fn export_speed() {
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        let seconds: f64 = std::env::var("GYREX_SECONDS").map_or(40.0, |s| s.parse().unwrap());
        let from: f64 = std::env::var("GYREX_FROM").map_or(10.0, |s| s.parse().unwrap());
        std::fs::create_dir_all(&out).unwrap();
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let set = |name| std::env::var(name).is_ok();
        let size = spherical_size(set("GYREX_ORIGINAL"), crate::media::video::size_and_duration(&video).unwrap().0);
        let engine = if gpu_encoding().is_some() && !set("GYREX_CPU") { Engine::Gpu } else { Engine::Cpu };
        let job = Job {
            video,
            spans: vec![(from, from + seconds)],
            format: Format::Spherical,
            size,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: None,
            codec: if set("GYREX_H265") || needs_h265(engine, size) { Codec::H265 } else { Codec::H264 },
            quality: Quality::High,
            engine,
            stabilization: Mode::Horizon,
            rolling_shutter: true,
            dynamic_seam: true,
            color: Default::default(),
            output: out.join("speed_360.mp4"),
            light: false,
            speeds: Default::default(),
        };
        let exporter = Exporter::start(vec![job], device, queue, || {}).unwrap();
        let mut last = Instant::now();
        let outcome = loop {
            let p = exporter.progress();
            if let Some(o) = p.outcome {
                break o;
            }
            if last.elapsed() > Duration::from_secs(5) {
                eprintln!("{:>5.1} s: {} frames, {:.1} fps", p.elapsed().as_secs_f64(), p.frames_done, p.fps());
                last = Instant::now();
            }
            thread::sleep(Duration::from_millis(50));
        };
        let p = exporter.progress();
        eprintln!("{outcome:?}, {} frames, {:.1} fps, slower: {:?}", p.frames_done, p.fps(), p.slower);
        // the last snapshot for the window, as a PPM image to look at
        let s = p.snapshot.expect("snapshot");
        let mut ppm = format!("P6 {} {} 255\n", s.width, s.height).into_bytes();
        ppm.extend(s.rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(out.join("speed_snapshot.ppm"), ppm).unwrap();
        eprintln!("snapshot at {:.1} s, {}×{}", s.time, s.width, s.height);
    }

    /// Several files in one export are those of as many exports; cancelling it, or an error, leaves the
    /// finished ones and nothing of the one in progress:
    /// `GYREX_VIDEO=… GYREX_OUT=/dir cargo test --release several_files -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn several_files() {
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let job = |name: &str, span: (f64, f64)| Job {
            video: video.clone(),
            spans: vec![span],
            format: Format::Spherical,
            size: SPHERICAL_SIZE,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: None,
            codec: Codec::H264,
            quality: Quality::High,
            engine: if gpu_encoding().is_some() { Engine::Gpu } else { Engine::Cpu },
            stabilization: Mode::Horizon,
            rolling_shutter: true,
            dynamic_seam: true,
            color: Default::default(),
            output: out.join(name),
            light: false,
            speeds: Default::default(),
        };
        // `cancel_in`: while that span is in progress
        let run = |jobs: Vec<Job>, cancel_in: usize| {
            for j in &jobs {
                let _ = std::fs::remove_file(&j.output);
            }
            let exporter = Exporter::start(jobs, device.clone(), queue.clone(), || {}).unwrap();
            let mut last = 0;
            loop {
                let p = exporter.progress();
                assert!(p.frames_done >= last && p.span <= p.spans, "{p:?}");
                last = p.frames_done;
                if p.span == cancel_in && p.state == State::Encoding {
                    exporter.cancel();
                }
                if p.outcome.is_some() {
                    break p;
                }
                thread::sleep(Duration::from_millis(5));
            }
        };
        let spans = [(3.0, 5.0), (8.0, 8.5), (10.0, 12.0)];
        let together: Vec<Job> = spans.iter().enumerate().map(|(i, s)| job(&format!("together{i}.mp4"), *s)).collect();
        let p = run(together.clone(), 0);
        let Some(Outcome::Completed { bytes, .. }) = p.outcome else { panic!("{:?}", p.outcome) };
        assert_eq!(p.done, together.iter().map(|j| j.output.clone()).collect::<Vec<_>>());
        assert!(p.frames_done.abs_diff(p.frames_total) <= 3, "{} of {}", p.frames_done, p.frames_total);
        let mut sum = 0;
        for (i, s) in spans.iter().enumerate() {
            let alone = job(&format!("alone{i}.mp4"), *s);
            run(vec![alone.clone()], 0);
            let file = std::fs::read(&alone.output).unwrap();
            assert!(file == std::fs::read(&together[i].output).unwrap(), "file {i} differs");
            sum += file.len() as u64;
        }
        assert_eq!(bytes, sum);

        let left = |jobs: &[Job]| jobs.iter().map(|j| j.output.exists()).collect::<Vec<_>>();
        let part = |j: &Job| j.output.with_extension("mp4.part").exists();
        let p = run(together.clone(), 2);
        assert_eq!((p.outcome, p.done.len(), left(&together)), (Some(Outcome::Cancelled), 1, vec![true, false, false]));
        assert!(!together.iter().any(part));
        let mut broken = together.clone();
        broken[1].output = out.join("no such folder/x.mp4");
        let p = run(broken.clone(), 0);
        assert!(matches!(p.outcome, Some(Outcome::Failed(_))), "{:?}", p.outcome);
        assert_eq!((p.done.len(), left(&broken)), (1, vec![true, false, false]));
    }

    /// Times (s) and contents of the packets of a stream, in order of time.
    fn packets(path: &Path, kind: ffmpeg::media::Type) -> Vec<(f64, Vec<u8>)> {
        let mut input = ffmpeg::format::input(path).unwrap();
        let stream = input.streams().best(kind).unwrap();
        let (index, base) = (stream.index(), f64::from(stream.time_base()));
        let mut packets: Vec<_> = input
            .packets()
            .filter(|(s, _)| s.index() == index)
            .map(|(_, p)| (p.pts().unwrap() as f64 * base, p.data().unwrap().to_vec()))
            .collect();
        packets.sort_by(|a, b| a.0.total_cmp(&b.0));
        packets
    }

    /// Several spans in one file: all their frames, and the sound that goes with them, without holes.
    /// `GYREX_SPANS` = "3-5,8-8.5,…" to listen to the joints one likes:
    /// `GYREX_VIDEO=… GYREX_OUT=/dir cargo test --release spans_in_one_file -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn spans_in_one_file() {
        use ffmpeg::media::Type;
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        let spans: Vec<(f64, f64)> = std::env::var("GYREX_SPANS")
            .unwrap_or("3-5,8-8.5,10.01-10.05,12.3-14.1,20-21,21-21.77".into())
            .split(',')
            .map(|s| s.split_once('-').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).unwrap())
            .collect();
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let gpu = gpu_encoding().is_some() && std::env::var("GYREX_CPU").is_err();
        let job = Job {
            video: video.clone(),
            spans: spans.clone(),
            format: Format::Spherical,
            size: SPHERICAL_SIZE,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: None,
            codec: Codec::H264,
            quality: Quality::High,
            engine: if gpu { Engine::Gpu } else { Engine::Cpu },
            stabilization: Mode::Horizon,
            rolling_shutter: true,
            dynamic_seam: true,
            color: Default::default(),
            output: out.join("one_file.mp4"),
            light: false,
            speeds: Default::default(),
        };
        let run = |cancel_in: usize| {
            let _ = std::fs::remove_file(&job.output);
            let exporter = Exporter::start(vec![job.clone()], device.clone(), queue.clone(), || {}).unwrap();
            loop {
                let p = exporter.progress();
                if cancel_in > 0 && p.span == cancel_in {
                    exporter.cancel();
                }
                if p.outcome.is_some() {
                    break p;
                }
                thread::sleep(Duration::from_millis(5));
            }
        };
        let p = run(0);
        assert!(matches!(p.outcome, Some(Outcome::Completed { .. })), "{:?}", p.outcome);
        assert_eq!((p.span, p.done.len()), (spans.len(), 1));

        let rate = f64::from(frame_rate(&video).unwrap());
        let (frames, sound) = (packets(&video, Type::Video), packets(&video, Type::Audio));
        let (new_frames, new_sound) = (packets(&job.output, Type::Video), packets(&job.output, Type::Audio));
        // the frames of each span: where they start in the original and in the new file
        let zero = frames[0].0;
        let mut parts = Vec::new();
        let mut count = 0;
        for (a, b) in &spans {
            // the reader lets through also half a frame before, but no frame comes twice
            let before = |t: &f64| parts.last().is_some_and(|p: &(f64, f64, f64)| *t <= p.2);
            let of_span: Vec<f64> = frames.iter().map(|f| f.0).filter(|t| *t - zero >= *a - 0.5 / 30.0 && *t - zero < *b && !before(t)).collect();
            parts.push((of_span[0], count as f64 / rate, *of_span.last().unwrap()));
            count += of_span.len();
        }
        assert_eq!(new_frames.len(), count);
        for (i, f) in new_frames.iter().enumerate() {
            assert!((f.0 - new_frames[0].0 - i as f64 / rate).abs() < 0.001, "frame {i} at {}", f.0);
        }
        let step = sound[1].0 - sound[0].0;
        assert!(new_sound.windows(2).all(|w| (w[1].0 - w[0].0 - step).abs() < 1e-4), "the sound has holes");
        let end = new_sound.last().unwrap().0 + step;
        assert!((end - count as f64 / rate).abs() < 2.0 * step, "sound until {end:.3}");
        // every packet is that of the picture shown with it
        let mut worst = vec![0.0f64; parts.len()];
        for (t, data) in &new_sound {
            let from: Vec<f64> = sound.iter().filter(|s| s.1 == *data).map(|s| s.0).collect();
            let part = parts.iter().rposition(|p| p.1 <= t + step / 2.0 + 1e-4).unwrap();
            // near a joint it can still belong to the span before
            let off = |i: usize| from.iter().map(|s| (s - parts[i].0) - (t - parts[i].1)).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap();
            let (off, part) = (part.saturating_sub(1)..=part).map(|i| (off(i), i)).min_by(|a, b| a.0.abs().total_cmp(&b.0.abs())).unwrap();
            if off.abs() > worst[part].abs() {
                worst[part] = off;
            }
        }
        println!("{count} frames, sound off by (ms) {:.1?}", worst.iter().map(|w| w * 1000.0).collect::<Vec<_>>());
        assert!(worst.iter().all(|w| w.abs() <= step / 2.0 + 0.001), "{worst:?}");

        let p = run(2);
        assert_eq!((p.outcome, p.done.len(), job.output.exists()), (Some(Outcome::Cancelled), 0, false));
        assert!(!job.output.with_extension("mp4.part").exists());
        run(0);
    }

    /// An export during which the decoder stops must give the same file; if the video cannot be read
    /// in any way, an error and no file:
    /// `GYREX_VIDEO=… GYREX_OUT=/dir cargo test --release export_with_faults -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn export_with_faults() {
        use crate::marks::Change::{MarkEnd, MarkStart};
        use crate::media::video::faults;
        use crate::reframe::speed::{Change, Rate, Speeds};
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let run_with = |speeds: Speeds, name: &str, engine: Engine, broken: &[(usize, f64, u32)]| {
            faults::set(broken);
            let job = Job {
                video: video.clone(),
                spans: vec![(3.0, 6.0)],
                format: Format::Flat,
                size: Aspect::Landscape.pixels(false),
                framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
                keyframes: None,
                codec: Codec::H264,
                quality: Quality::High,
                engine,
                stabilization: Mode::Horizon,
                rolling_shutter: true,
                dynamic_seam: true,
                color: Default::default(),
                output: out.join(name),
                light: false,
                speeds,
            };
            let exporter = Exporter::start(vec![job.clone()], device.clone(), queue.clone(), || {}).unwrap();
            let outcome = loop {
                if let Some(o) = exporter.progress().outcome {
                    break o;
                }
                thread::sleep(Duration::from_millis(20));
            };
            faults::set(&[]);
            eprintln!("{name}: {outcome:?}, {} frames", exporter.progress().frames_done);
            (outcome, job.output)
        };
        let run = |name: &str, engine: Engine, broken: &[(usize, f64, u32)]| run_with(Speeds::default(), name, engine, broken);
        let (_, whole) = run("whole.mp4", Engine::Cpu, &[]);
        check(&whole, Aspect::Landscape.pixels(false));
        let (_, resumed) = run("resumed.mp4", Engine::Cpu, &[(0, 3.8, 1), (0, 5.0, 2)]);
        assert!(std::fs::read(&whole).unwrap() == std::fs::read(&resumed).unwrap(), "different files");
        // the card cannot take a frame any more: from there on they pass through memory
        let (_, elsewhere) = run("elsewhere.mp4", Engine::Cpu, &[(FAULTY_INTAKE, 3.0, 1)]);
        assert!(std::fs::read(&whole).unwrap() == std::fs::read(&elsewhere).unwrap(), "different files");
        let (_, elsewhere) = run("elsewhere.mp4", Engine::Cpu, &[(FAULTY_INTAKE, 4.5, 1), (0, 5.0, 1)]);
        assert!(std::fs::read(&whole).unwrap() == std::fs::read(&elsewhere).unwrap(), "different files");
        // with speed changes too no frame is missing or there twice: faster from 3.5 to 4.7, slower from 5 to 5.5
        let mut speeds = Speeds::new(10.0);
        for (i, (start, end, rate)) in [(3.5, 4.7, 4.0), (5.0, 5.5, 0.5)].into_iter().enumerate() {
            speeds.apply(Change::Place(MarkStart(start)));
            speeds.apply(Change::Place(MarkEnd(end)));
            speeds.apply(Change::Rate(i, Rate::try_from(rate).unwrap()));
        }
        let (_, changed) = run_with(speeds.clone(), "changed.mp4", Engine::Cpu, &[]);
        for broken in [[(FAULTY_INTAKE, 4.0, 1), (0, 5.2, 1)], [(0, 4.1, 2), (FAULTY_INTAKE, 5.2, 1)]] {
            let (_, resumed) = run_with(speeds.clone(), "changed again.mp4", Engine::Cpu, &broken);
            assert!(std::fs::read(&changed).unwrap() == std::fs::read(&resumed).unwrap(), "different files");
        }
        let (outcome, broken) = run("broken.mp4", Engine::Cpu, &[(0, 4.5, 100)]);
        assert!(matches!(outcome, Outcome::Failed(_)), "{outcome:?}");
        assert!(!broken.exists() && !broken.with_file_name("broken.mp4.part").exists());
        // the graphics card stops encoding: the message says what to do
        if gpu_encoding().is_some() {
            let (outcome, stopped) = run("stopped.mp4", Engine::Gpu, &[(FAULTY_ENCODER, 4.5, 1)]);
            let expected = encoding_error(true, ffmpeg::Error::Unknown);
            assert!(matches!(&outcome, Outcome::Failed(e) if *e == expected), "{outcome:?}");
            assert!(!stopped.exists() && !stopped.with_file_name("stopped.mp4.part").exists());
            let (_, again) = run("again.mp4", Engine::Gpu, &[]);
            check(&again, Aspect::Landscape.pixels(false));
            // it stops answering, without any error
            faults::set_blocks(&[(FAULTY_ENCODER, 1.0)]);
            let start = Instant::now();
            for name in ["stuck.mp4", "still stuck.mp4"] {
                let (outcome, output) = run(name, Engine::Gpu, &[]);
                assert!(matches!(&outcome, Outcome::Failed(e) if *e == tr!("error-export-gpu-stuck")), "{outcome:?}");
                assert!(!output.exists() && !output.with_file_name(format!("{name}.part")).exists());
            }
            println!("both ended in {:.1} s", start.elapsed().as_secs_f64());
            assert!(stuck::any() && start.elapsed() < stuck::LIMIT + Duration::from_secs(5));
            // the processor still can
            let (_, slow) = run("slow.mp4", Engine::Cpu, &[]);
            assert!(std::fs::read(&whole).unwrap() == std::fs::read(&slow).unwrap(), "different files");
        }
    }

    /// The graphics card stops answering while it draws, or while it takes in a frame: the export ends with
    /// a message, without a file, even if the user has just cancelled it.
    /// `GYREX_VIDEO=… GYREX_OUT=/dir cargo test --release export_with_stuck_drawing -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn export_with_stuck_drawing() {
        use super::super::pipeline::FAULTY_DRAWING;
        use crate::media::video::faults;
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let mut cases = vec![(Engine::Cpu, FAULTY_DRAWING, false), (Engine::Cpu, FAULTY_DRAWING, true)];
        // the first block closes the way through the card
        if std::env::var("GYREX_MEMORY").is_err() {
            cases.insert(0, (Engine::Cpu, FAULTY_INTAKE, false));
        }
        if gpu_encoding().is_some() {
            cases.insert(0, (Engine::Gpu, FAULTY_DRAWING, false));
        }
        // one at a time: a card that is stuck is not used again for decoding
        let chosen = std::env::var("GYREX_CASE").map_or(0, |c| c.parse().unwrap());
        let (engine, place, cancelled) = cases[chosen];
        println!("case {chosen} of {}: {engine:?}, {}, cancelled {cancelled}", cases.len(), if place == FAULTY_DRAWING { "drawing" } else { "taking in" });
        let output = out.join("stuck.mp4");
        faults::set_blocks(&[(place, 4.0)]);
        let job = Job {
            video,
            spans: vec![(3.0, 6.0)],
            format: Format::Spherical,
            size: SPHERICAL_SIZE,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: None,
            codec: Codec::H264,
            quality: Quality::High,
            engine,
            stabilization: Mode::Horizon,
            rolling_shutter: true,
            dynamic_seam: true,
            color: Default::default(),
            output: output.clone(),
            light: false,
            speeds: Default::default(),
        };
        let exporter = Exporter::start(vec![job], device, queue, || {}).unwrap();
        let (mut last, mut still) = (0, Instant::now());
        let outcome = loop {
            let p = exporter.progress();
            if p.frames_done != last {
                (last, still) = (p.frames_done, Instant::now());
            }
            if cancelled && last > 0 && still.elapsed() > Duration::from_millis(500) {
                exporter.cancel();
            }
            if let Some(o) = p.outcome {
                break o;
            }
            thread::sleep(Duration::from_millis(20));
        };
        println!("{outcome:?} after {last} frames and {:.1} s without any", still.elapsed().as_secs_f64());
        if cancelled {
            assert_eq!(outcome, Outcome::Cancelled);
        } else {
            assert_eq!(outcome, Outcome::Failed(tr!("error-gpu-drawing-stuck")));
        }
        assert!(last > 0 && still.elapsed() < stuck::LIMIT + Duration::from_secs(2));
        assert!(stuck::is_drawing_stuck() && stuck::any());
        assert!(!output.exists() && !output.with_file_name("stuck.mp4.part").exists());
        let closing = Instant::now();
        drop(exporter);
        assert!(closing.elapsed() < Duration::from_secs(1));
    }

    /// The same span without and with the rolling shutter correction, flat, to compare them:
    /// `GYREX_VIDEO=… GYREX_OUT=/dir GYREX_SPAN=12.5 cargo test --release rolling_shutter_pair -- --ignored --nocapture`
    /// (10 s from there; `GYREX_FOV`, `GYREX_PITCH`: framing).
    #[test]
    #[ignore]
    fn rolling_shutter_pair() {
        let number = |name: &str, default: f64| std::env::var(name).map_or(default, |s| s.parse().unwrap());
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let stem = video.file_stem().unwrap().to_string_lossy().into_owned();
        let start = number("GYREX_SPAN", 10.0);
        for (name, rolling_shutter) in [("without", false), ("with", true)] {
            let job = Job {
                video: video.clone(),
                spans: vec![(start, start + 10.0)],
                format: Format::Flat,
                size: Aspect::Landscape.pixels(false),
                framing: Framing { yaw: 0.0, pitch: number("GYREX_PITCH", 0.0) as f32, roll: 0.0, fov: number("GYREX_FOV", 90.0) as f32 },
                keyframes: None,
                codec: Codec::H264,
                quality: Quality::High,
                engine: if gpu_encoding().is_some() { Engine::Gpu } else { Engine::Cpu },
                stabilization: Mode::Horizon,
                rolling_shutter,
                dynamic_seam: true,
                color: Default::default(),
                output: out.join(format!("{stem}_{name}.mp4")),
                light: false,
                speeds: Default::default(),
            };
            let exporter = Exporter::start(vec![job], device.clone(), queue.clone(), || {}).unwrap();
            let outcome = loop {
                if let Some(o) = exporter.progress().outcome {
                    break o;
                }
                thread::sleep(Duration::from_millis(20));
            };
            let p = exporter.progress();
            eprintln!("{name}: {outcome:?}, {} frames, {:.1} fps", p.frames_done, p.fps());
            assert!(matches!(outcome, Outcome::Completed { .. }), "{outcome:?}");
        }
    }

    /// Exports 3 seconds as 360 H.264 and as flat 9:16 H.265:
    /// `GYREX_VIDEO=/path/VID.insv GYREX_OUT=/dir cargo test export_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn export_real() {
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        std::fs::create_dir_all(&out).unwrap();
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let stem = video.file_stem().unwrap().to_string_lossy().into_owned();
        let mut engines = vec![("", Engine::Cpu)];
        if gpu_encoding().is_some() {
            engines.push(("_gpu", Engine::Gpu));
        }
        for (suffix, engine) in engines {
            for (name, format, size, codec) in [
                ("360", Format::Spherical, SPHERICAL_SIZE, Codec::H264),
                ("9x16", Format::Flat, Aspect::Portrait.pixels(false), Codec::H265),
            ] {
                let name = format!("{name}{suffix}");
                let job = Job {
                    video: video.clone(),
                    spans: vec![(10.0, 13.0)],
                    format,
                    size,
                    framing: Framing { yaw: 0.0, pitch: -10.0, roll: 0.0, fov: 100.0 },
                    keyframes: None,
                    codec,
                    quality: Quality::High,
                    engine,
                    stabilization: Mode::Horizon,
                    rolling_shutter: true,
                    dynamic_seam: true,
                    color: Default::default(),
                    output: out.join(format!("{stem}_{name}.mp4")),
                    light: false,
                    speeds: Default::default(),
                };
                let exporter = Exporter::start(vec![job.clone()], device.clone(), queue.clone(), || {}).unwrap();
                let outcome = loop {
                    if let Some(o) = exporter.progress().outcome {
                        break o;
                    }
                    thread::sleep(Duration::from_millis(20));
                };
                let p = exporter.progress();
                eprintln!("{name}: {outcome:?}, {} frames, {:.1} fps", p.frames_done, p.fps());
                assert!(matches!(outcome, Outcome::Completed { .. }), "{outcome:?}");
                assert!(!job.output.with_file_name(format!("{stem}_{name}.mp4.part")).exists());
                check(&job.output, size);
                // 360 metadata only in the 360 video
                let data = std::fs::read(&job.output).unwrap();
                let has = data.windows(20).any(|w| w == b"GSpherical:Spherical");
                assert_eq!(has, format == Format::Spherical, "{name}: 360 metadata");
            }
        }
        // flat 16:9 that follows keyframes: front → right side → front over the 3 s
        {
            use crate::reframe::{Curve, Framing as F, Keyframe, Keyframes};
            let kf = |time, yaw| Keyframe { time, framing: F { yaw, pitch: -10.0, roll: 0.0, fov: 100.0 }, curve: Curve::default(), followed: None };
            let size = Aspect::Landscape.pixels(false);
            let job = Job {
                video: video.clone(),
                spans: vec![(10.0, 13.0)],
                format: Format::Flat,
                size,
                framing: Framing { yaw: 0.0, pitch: -10.0, roll: 0.0, fov: 100.0 },
                keyframes: Some(Keyframes::from_vec(vec![kf(10.0, 0.0), kf(11.5, 90.0), kf(13.0, 0.0)])),
                codec: Codec::H264,
                quality: Quality::High,
                engine: Engine::Cpu,
                stabilization: Mode::Horizon,
                rolling_shutter: true,
                dynamic_seam: true,
                color: Default::default(),
                output: out.join(format!("{stem}_reframe.mp4")),
                light: false,
                speeds: Default::default(),
            };
            let exporter = Exporter::start(vec![job.clone()], device.clone(), queue.clone(), || {}).unwrap();
            let outcome = loop {
                if let Some(o) = exporter.progress().outcome {
                    break o;
                }
                thread::sleep(Duration::from_millis(20));
            };
            eprintln!("reframe: {outcome:?}");
            assert!(matches!(outcome, Outcome::Completed { .. }), "{outcome:?}");
            check(&job.output, size);
        }
    }

    /// Two flat videos that follow a subject along the path in a file (time,yaw,pitch,w,h,score,…):
    /// with a framing for every frame, and with the keyframes made out of it.
    /// `GYREX_VIDEO=… GYREX_PATH=….csv GYREX_FOV=45 GYREX_OUT=/dir/name cargo test --release export_followed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn export_followed() {
        use crate::reframe::follow::{self, Found, Subject};
        use crate::reframe::{Curve, Framing as F, Keyframe, Keyframes};
        let variable = |name: &str| std::env::var(name).unwrap_or_else(|_| panic!("missing {name}"));
        let found: Vec<Found> = std::fs::read_to_string(variable("GYREX_PATH"))
            .unwrap()
            .lines()
            .skip(1)
            .map(|l| {
                let v: Vec<f64> = l.split(',').map(|v| v.parse().unwrap()).collect();
                let subject = Subject { yaw: v[1] as f32, pitch: v[2] as f32, width: v[3] as f32, height: v[4] as f32 };
                Found { time: v[0], subject, score: v[5] as f32, covered_since: None }
            })
            .collect();
        let framing = F { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: variable("GYREX_FOV").parse().unwrap() };
        let path = follow::smooth_path(&found, framing);
        let few = follow::keyframes(&path);
        let every = path.into_iter().map(|(time, framing)| Keyframe { time, framing, curve: Curve::Linear, followed: None });
        let span = (found[0].time, found[found.len() - 1].time);
        eprintln!("{} keyframes in {:.0} s", few.len(), span.1 - span.0);
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        for (name, keyframes) in [("every", every.collect()), ("few", few)] {
            let job = Job {
                video: PathBuf::from(variable("GYREX_VIDEO")),
                spans: vec![span],
                format: Format::Flat,
                size: Aspect::Landscape.pixels(false),
                framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: framing.fov },
                keyframes: Some(Keyframes::from_vec(keyframes)),
                codec: Codec::H264,
                quality: Quality::High,
                engine: if gpu_encoding().is_some() { Engine::Gpu } else { Engine::Cpu },
                stabilization: Mode::Horizon,
                rolling_shutter: true,
                dynamic_seam: true,
                color: Default::default(),
                output: PathBuf::from(format!("{}-{name}.mp4", variable("GYREX_OUT"))),
                light: false,
                speeds: Default::default(),
            };
            let exporter = Exporter::start(vec![job], device.clone(), queue.clone(), || {}).unwrap();
            let outcome = loop {
                if let Some(o) = exporter.progress().outcome {
                    break o;
                }
                thread::sleep(Duration::from_millis(20));
            };
            eprintln!("{name}: {outcome:?}, {:.1} fps", exporter.progress().fps());
            assert!(matches!(outcome, Outcome::Completed { .. }), "{outcome:?}");
        }
    }
}
