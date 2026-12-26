//! An export from start to end: it runs in a thread `export` with progress and cancel, like the
//! copier. The frames come drawn from `pipeline`, `video_encoder` compresses them and `audio`
//! copies the sound. The file is written as `NAME.part` and renamed only when complete.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::wgpu;
use ffmpeg_next as ffmpeg;

use super::audio::AudioCopy;
use super::pipeline::Pipeline;
use super::spherical;
use super::video_encoder::VideoEncoder;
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
    /// Stopped by the user: no file is left.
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
    pub frames_done: u64,
    /// Estimated number of frames in all.
    pub frames_total: u64,
    pub started: Instant,
    pub state: State,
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

    /// `frames` are written; `snapshot` replaces the last one if there is a new one.
    fn frame_done(&mut self, frames: u64, snapshot: Option<Arc<Snapshot>>) {
        self.frames_done = frames;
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
    /// Starts exporting `job`. `wake` is called whenever the progress changes.
    pub fn start(job: Job, device: wgpu::Device, queue: wgpu::Queue, wake: impl Fn() + Send + Sync + 'static) -> Result<Self, String> {
        let progress = Arc::new(Mutex::new(Progress {
            frames_done: 0,
            frames_total: 0,
            started: Instant::now(),
            state: State::Starting,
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
                let outcome = export(job, device, queue, &p, &c, &wake);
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

/// Runs the whole export and removes the `.part` file unless it succeeded. The work is done by a
/// thread of its own, which is left behind if the encoder of the graphics card does not answer.
fn export(
    job: Job,
    device: wgpu::Device,
    queue: wgpu::Queue,
    progress: &Arc<Mutex<Progress>>,
    cancel: &Arc<AtomicBool>,
    wake: &Arc<impl Fn() + Send + Sync + 'static>,
) -> Outcome {
    let output = job.output.clone();
    let mut part = output.as_os_str().to_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    let watch = Arc::new(Watch::default());
    let (send, done) = mpsc::sync_channel(1);
    let work = {
        let (part, progress, cancel, wake, watch) = (part.clone(), Arc::clone(progress), Arc::clone(cancel), Arc::clone(wake), Arc::clone(&watch));
        move || {
            // nobody listens any more if it was left behind
            let shared = Shared { progress: &progress, cancel: &cancel, watch: &watch, wake: &*wake };
            let _ = send.send(encode(&job, &device, &queue, &part, &shared));
        }
    };
    let result = match thread::Builder::new().name("encode".into()).spawn(work) {
        Ok(thread) => wait(&done, thread, &watch, cancel),
        Err(e) => Err(tr!("error-export-thread", error = e.to_string())),
    };
    let result = result.and_then(|whole| {
        if !whole {
            return Ok(None);
        }
        std::fs::rename(&part, &output).map_err(|e| tr!("error-save-path", path = output.display().to_string(), error = e.to_string()))?;
        Ok(Some(std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0)))
    });
    match result {
        Ok(Some(bytes)) => Outcome::Completed { bytes, elapsed: progress.lock().unwrap().started.elapsed() },
        Ok(None) => {
            let _ = std::fs::remove_file(&part);
            Outcome::Cancelled
        }
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Outcome::Failed(e)
        }
    }
}

/// Waits for the thread that encodes, as long as the graphics card answers.
fn wait(
    done: &mpsc::Receiver<Result<bool, String>>,
    thread: JoinHandle<()>,
    watch: &Watch,
    cancel: &AtomicBool,
) -> Result<bool, String> {
    loop {
        match done.recv_timeout(Duration::from_millis(100)) {
            Ok(result) => {
                let _ = thread.join();
                return result;
            }
            Err(RecvTimeoutError::Timeout) if watch.expired() => {
                stuck::leave(DecodeOn::Chosen, vec![thread]);
                // should the card answer after all, that thread must stop there
                let asked = cancel.swap(true, Ordering::Relaxed);
                return if asked { Ok(false) } else { Err(tr!("error-export-gpu-stuck")) };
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
    wake: &'a dyn Fn(),
}

/// Draws and encodes the span into `part`. `Ok(false)` if cancelled.
fn encode(job: &Job, device: &wgpu::Device, queue: &wgpu::Queue, part: &Path, shared: &Shared) -> Result<bool, String> {
    let Shared { progress, cancel, watch, wake } = *shared;
    let (a, b) = job.span;
    let rate = frame_rate(&job.video)?;
    progress.lock().unwrap().frames_total = ((b - a) * f64::from(rate)).ceil().max(1.0) as u64;
    wake();

    let mut output = ffmpeg::format::output_as(part, "mp4").map_err(|e| tr!("error-create-path", path = part.display().to_string(), error = e.to_string()))?;
    let mut video = VideoEncoder::open(job, rate, &mut output, watch)?;
    let mut audio = AudioCopy::open(&job.video, a, &mut output)?;
    output.write_header().map_err(|e| tr!("error-export-header", error = e.to_string()))?;

    let pipeline = Pipeline::open(job, cancel)?;
    let start_seconds = pipeline.start_seconds();
    progress.lock().unwrap().state = State::Encoding;
    let mut frames = 0u64;
    let mut snapshot_at: Option<Instant> = None;
    let whole = pipeline.run(device, queue, |time, image| {
        let absolute = time + start_seconds;
        #[cfg(test)]
        if crate::media::video::faults::hit(super::video_encoder::FAULTY_ENCODER, time) {
            return Err(super::video_encoder::encoding_error(job.engine == super::Engine::Gpu, ffmpeg::Error::Unknown));
        }
        video.send(&image, frames as i64, &mut output)?;
        if let Some(audio) = &mut audio {
            if frames == 0 {
                audio.set_span(absolute, b + start_seconds);
            }
            audio.write_until(&mut output, absolute + 1.0)?;
        }
        frames += 1;
        // a small copy for the window, the first frame and then every few seconds
        let snapshot = snapshot_at.is_none_or(|s| s.elapsed() >= SNAPSHOT_EVERY).then(|| {
            snapshot_at = Some(Instant::now());
            Arc::new(Snapshot::from_image(&image, time, frames))
        });
        progress.lock().unwrap().frame_done(frames, snapshot);
        wake();
        Ok(())
    })?;
    if !whole {
        return Ok(false);
    }
    if frames == 0 {
        return Err(tr!("error-export-no-frames"));
    }

    progress.lock().unwrap().state = State::Finishing;
    wake();
    video.finish(&mut output)?;
    if let Some(audio) = &mut audio {
        audio.write_until(&mut output, f64::MAX)?;
    }
    output.write_trailer().map_err(|e| tr!("error-export-close", error = e.to_string()))?;
    drop(output);
    // closing it takes the card too, and nothing may touch the file if this thread was left behind
    drop(video);
    if cancel.load(Ordering::Relaxed) {
        return Ok(false);
    }
    if job.format == Format::Spherical {
        // mark it as a 360 video (YouTube, VLC, viewers)
        spherical::inject(part)?;
    }
    Ok(true)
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
    use crate::export::{Aspect, Codec, Engine, Framing, Quality, SPHERICAL_SIZE};
    use crate::insta360::stabilization::Mode;

    fn block_on<F: std::future::Future>(f: F) -> F::Output {
        let mut f = std::pin::pin!(f);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
            thread::yield_now();
        }
    }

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

    /// Speed on a longer span (360, GPU encoder if available), with the stage timings:
    /// `GYREX_VIDEO=… GYREX_OUT=/dir GYREX_SECONDS=40 cargo test --release export_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn export_speed() {
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        let seconds: f64 = std::env::var("GYREX_SECONDS").map_or(40.0, |s| s.parse().unwrap());
        let from: f64 = std::env::var("GYREX_FROM").map_or(10.0, |s| s.parse().unwrap());
        std::fs::create_dir_all(&out).unwrap();
        crate::media::video::init().unwrap();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU");
        let (device, queue) = block_on(adapter.request_device(&crate::gpu::direct::without_window(&adapter))).expect("GPU");
        let job = Job {
            video,
            span: (from, from + seconds),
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
            output: out.join("speed_360.mp4"),
        };
        let exporter = Exporter::start(job, device, queue, || {}).unwrap();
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
        eprintln!("{outcome:?}, {} frames, {:.1} fps", p.frames_done, p.fps());
        // the last snapshot for the window, as a PPM image to look at
        let s = p.snapshot.expect("snapshot");
        let mut ppm = format!("P6 {} {} 255\n", s.width, s.height).into_bytes();
        ppm.extend(s.rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]));
        std::fs::write(out.join("speed_snapshot.ppm"), ppm).unwrap();
        eprintln!("snapshot at {:.1} s, {}×{}", s.time, s.width, s.height);
    }

    /// An export during which the decoder stops must give the same file; if the video cannot be read
    /// in any way, an error and no file:
    /// `GYREX_VIDEO=… GYREX_OUT=/dir cargo test --release export_with_faults -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn export_with_faults() {
        use crate::media::video::faults;
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        crate::media::video::init().unwrap();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU");
        let (device, queue) = block_on(adapter.request_device(&crate::gpu::direct::without_window(&adapter))).expect("GPU");
        let run = |name: &str, engine: Engine, broken: &[(usize, f64, u32)]| {
            faults::set(broken);
            let job = Job {
                video: video.clone(),
                span: (3.0, 6.0),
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
            };
            let exporter = Exporter::start(job.clone(), device.clone(), queue.clone(), || {}).unwrap();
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
        let (_, whole) = run("whole.mp4", Engine::Cpu, &[]);
        check(&whole, Aspect::Landscape.pixels(false));
        let (_, resumed) = run("resumed.mp4", Engine::Cpu, &[(0, 3.8, 1), (0, 5.0, 2)]);
        assert!(std::fs::read(&whole).unwrap() == std::fs::read(&resumed).unwrap(), "different files");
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
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU");
        let (device, queue) = block_on(adapter.request_device(&crate::gpu::direct::without_window(&adapter))).expect("GPU");
        let stem = video.file_stem().unwrap().to_string_lossy().into_owned();
        let start = number("GYREX_SPAN", 10.0);
        for (name, rolling_shutter) in [("without", false), ("with", true)] {
            let job = Job {
                video: video.clone(),
                span: (start, start + 10.0),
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
            };
            let exporter = Exporter::start(job, device.clone(), queue.clone(), || {}).unwrap();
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
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU");
        let (device, queue) = block_on(adapter.request_device(&crate::gpu::direct::without_window(&adapter))).expect("GPU");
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
                    span: (10.0, 13.0),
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
                };
                let exporter = Exporter::start(job.clone(), device.clone(), queue.clone(), || {}).unwrap();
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
                span: (10.0, 13.0),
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
            };
            let exporter = Exporter::start(job.clone(), device.clone(), queue.clone(), || {}).unwrap();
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
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU");
        let (device, queue) = block_on(adapter.request_device(&crate::gpu::direct::without_window(&adapter))).expect("GPU");
        for (name, keyframes) in [("every", every.collect()), ("few", few)] {
            let job = Job {
                video: PathBuf::from(variable("GYREX_VIDEO")),
                span,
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
            };
            let exporter = Exporter::start(job, device.clone(), queue.clone(), || {}).unwrap();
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
