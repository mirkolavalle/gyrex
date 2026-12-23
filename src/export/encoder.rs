//! The export itself (Stage 5, step 3): every frame of the span is drawn on the GPU with the
//! player's shader (`render.rs`), encoded with x264/x265 and written to an MP4; the audio is
//! copied as it is. Runs in a thread `esporta` with progress and cancel, like the copier.
//! The file is written as `NAME.part` and renamed only when complete.

use std::path::{Path, PathBuf};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use eframe::egui_wgpu::wgpu;
use ffmpeg::format::Pixel;
use ffmpeg_next as ffmpeg;

use crate::export::{Codec, Engine, Format, Job};
use crate::insta360::lenses::Lenses;
use crate::tr;
use crate::gpu::render::{Params, Projection, Renderer, YuvImage};
use crate::insta360::seam::{Measurement, SECTORS, SeamProbe, SeamTracker, Shift};
use crate::insta360::stabilization::{self, Stabilizer};
use crate::insta360::trailer::Trailer;
use crate::media::hwdecode::{self, Api};
use crate::media::video::{Frame, SteadyReader};

/// x264/x265 speed preset: "fast" is about twice as fast as "medium" for files ~10% larger
/// at the same quality.
pub const PRESET: &str = "fast";
/// NVENC preset, from p1 (fastest) to p7 (best).
const NVENC_PRESET: &str = "p5";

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
    pub fn start(job: Job, device: wgpu::Device, queue: wgpu::Queue, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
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
                let outcome = export(&job, &device, &queue, &p, &c, &wake);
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

/// Runs the whole export and removes the `.part` file unless it succeeded.
fn export(
    job: &Job,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    progress: &Mutex<Progress>,
    cancel: &AtomicBool,
    wake: &dyn Fn(),
) -> Outcome {
    let mut part = job.output.as_os_str().to_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    let result = encode(job, device, queue, &part, progress, cancel, wake).and_then(|done| {
        if !done {
            return Ok(None);
        }
        std::fs::rename(&part, &job.output).map_err(|e| tr!("error-save-path", path = job.output.display().to_string(), error = e.to_string()))?;
        Ok(Some(std::fs::metadata(&job.output).map(|m| m.len()).unwrap_or(0)))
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

/// A VAAPI device and the pool of GPU frames of the encoder (owned references, freed on drop).
struct HwContext {
    device: *mut ffmpeg::ffi::AVBufferRef,
    frames: *mut ffmpeg::ffi::AVBufferRef,
}

impl HwContext {
    /// Creates the device (`None` if VAAPI is not usable).
    fn device() -> Option<*mut ffmpeg::ffi::AVBufferRef> {
        hwdecode::create_vaapi_device()
    }

    /// Device plus a pool of NV12 frames of `size`.
    fn new(size: [u32; 2]) -> Result<Self, String> {
        use ffmpeg::ffi::*;
        let device = Self::device().ok_or_else(|| tr!("error-gpu-encoding-unavailable"))?;
        let mut this = Self { device, frames: std::ptr::null_mut() };
        // SAFETY: `device` is a valid device context; the frames context is configured
        // before `av_hwframe_ctx_init`, as the API requires.
        unsafe {
            let frames = av_hwframe_ctx_alloc(device);
            if frames.is_null() {
                return Err(tr!("error-gpu-memory"));
            }
            this.frames = frames;
            let ctx = (*frames).data as *mut AVHWFramesContext;
            (*ctx).format = AVPixelFormat::AV_PIX_FMT_VAAPI;
            (*ctx).sw_format = AVPixelFormat::AV_PIX_FMT_NV12;
            (*ctx).width = size[0] as i32;
            (*ctx).height = size[1] as i32;
            (*ctx).initial_pool_size = 20;
            let r = av_hwframe_ctx_init(frames);
            if r < 0 {
                return Err(tr!("error-gpu", error = ffmpeg::Error::from(r).to_string()));
            }
        }
        Ok(this)
    }
}

impl Drop for HwContext {
    fn drop(&mut self) {
        // SAFETY: both are owned references (or null), released once.
        unsafe {
            ffmpeg::ffi::av_buffer_unref(&mut self.frames);
            ffmpeg::ffi::av_buffer_unref(&mut self.device);
        }
    }
}

/// How the graphics card encodes here, `None` if it cannot (checked once).
pub fn gpu_encoding() -> Option<Api> {
    static ENCODING: OnceLock<Option<Api>> = OnceLock::new();
    *ENCODING.get_or_init(|| {
        let _ = ffmpeg::init();
        let api = hwdecode::api()?;
        let works = match api {
            Api::Vaapi => ffmpeg::encoder::find_by_name("h264_vaapi").is_some(),
            Api::Nvidia => nvenc_works(),
        };
        works.then_some(api)
    })
}

/// Tries to open a small NVENC encoder: some NVIDIA cards only decode.
fn nvenc_works() -> bool {
    let Some(codec) = ffmpeg::encoder::find_by_name("h264_nvenc") else { return false };
    let Ok(mut enc) = ffmpeg::codec::context::Context::new_with_codec(codec).encoder().video() else { return false };
    enc.set_width(256);
    enc.set_height(256);
    enc.set_format(Pixel::NV12);
    enc.set_time_base(ffmpeg::Rational::new(1, 30));
    enc.open_as(codec).is_ok()
}

/// Turns the rendered planes into a GPU frame of the VAAPI pool.
struct GpuUpload {
    hw: HwContext,
    nv12: ffmpeg::frame::Video,
}

impl GpuUpload {
    fn upload(&mut self, image: &YuvImage, pts: i64) -> Result<ffmpeg::frame::Video, String> {
        fill_nv12(&mut self.nv12, image);
        let mut gpu = ffmpeg::frame::Video::empty();
        // SAFETY: `gpu` is an empty frame, `frames` a valid initialised frames context;
        // the transfer copies `nv12` into the buffer taken from the pool.
        unsafe {
            let r = ffmpeg::ffi::av_hwframe_get_buffer(self.hw.frames, gpu.as_mut_ptr(), 0);
            if r < 0 {
                return Err(tr!("error-gpu", error = ffmpeg::Error::from(r).to_string()));
            }
            let r = ffmpeg::ffi::av_hwframe_transfer_data(gpu.as_mut_ptr(), self.nv12.as_ptr(), 0);
            if r < 0 {
                return Err(tr!("error-gpu", error = ffmpeg::Error::from(r).to_string()));
            }
        }
        gpu.set_pts(Some(pts));
        Ok(gpu)
    }
}

/// Copies the audio packets of the span from a second opening of the input file,
/// a little at a time, to interleave them with the video.
struct AudioCopy {
    input: ffmpeg::format::context::Input,
    in_index: usize,
    in_base: ffmpeg::Rational,
    out_index: usize,
    out_base: ffmpeg::Rational,
    /// Absolute time (s) of output time zero, and where the span ends.
    start: f64,
    end: f64,
    /// A packet read but not yet due.
    pending: Option<ffmpeg::Packet>,
    done: bool,
}

impl AudioCopy {
    /// Writes the packets up to absolute time `until` (seconds).
    fn write_until(&mut self, output: &mut ffmpeg::format::context::Output, until: f64) -> Result<(), String> {
        let to_seconds = |ts: i64| ts as f64 * f64::from(self.in_base);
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
            packet.rescale_ts(self.in_base, self.out_base);
            packet.set_stream(self.out_index);
            packet.set_position(-1);
            packet.write_interleaved(output).map_err(|e| tr!("error-export-audio-write", error = e.to_string()))?;
        }
        Ok(())
    }
}

/// Opens the input a second time, positioned shortly before `from` (seconds, absolute),
/// if it has an audio stream.
fn open_audio(path: &Path, from: f64) -> Result<Option<(ffmpeg::format::context::Input, usize, ffmpeg::Rational)>, String> {
    let mut input = ffmpeg::format::input(path).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
    let Some(stream) = input.streams().best(ffmpeg::media::Type::Audio) else {
        return Ok(None);
    };
    let (index, base) = (stream.index(), stream.time_base());
    let ts = ((from - 1.0).max(0.0) * f64::from(ffmpeg::ffi::AV_TIME_BASE)) as i64;
    input.seek(ts, ..ts).map_err(|e| tr!("error-export-audio-seek", error = e.to_string()))?;
    Ok(Some((input, index, base)))
}

/// Busy time of each pipeline stage (to find the bottleneck), summed over all its threads.
#[derive(Default)]
struct Timings {
    /// Waiting for the decoder.
    decode: AtomicU64,
    /// Seam measurement (all workers together).
    seam: AtomicU64,
    /// Applying the seam measurements in order and preparing the parameters.
    prepare: AtomicU64,
    /// Drawing on the GPU and reading back.
    render: AtomicU64,
    /// Encoding, writing and copying the audio.
    encode: AtomicU64,
}

impl Timings {
    /// Adds the time since `since` to `slot`.
    fn add(slot: &AtomicU64, since: Instant) {
        slot.fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }

    fn report(&self, frames: u64, wall: Duration) {
        let n = frames.max(1) as f64;
        let ms = |a: &AtomicU64| a.load(Ordering::Relaxed) as f64 / 1e6 / n;
        eprintln!(
            "export, ms of work per frame ({frames} frames, {:.1} fps): decode (wait) {:.1}, seam {:.1}, prepare {:.1}, draw {:.1}, encode+audio {:.1}",
            frames as f64 / wall.as_secs_f64().max(1e-3),
            ms(&self.decode),
            ms(&self.seam),
            ms(&self.prepare),
            ms(&self.render),
            ms(&self.encode)
        );
    }
}

/// Number of threads that measure the seam of different frames at the same time. Each
/// measures one frame on a single thread (sectors in sequence): the frames are independent,
/// so this scales better than splitting one frame. The machine also runs the decoder
/// threads, the render thread and the encoder: with the GPU encoder (light) the seam gets
/// most of the cores, with x264/x265 (which use all the cores they find) about half.
fn seam_workers(engine: Engine) -> usize {
    let cores = thread::available_parallelism().map_or(4, |n| n.get());
    match engine {
        Engine::Gpu => cores.saturating_sub(4).max(2),
        Engine::Cpu => (cores / 2).max(2),
    }
}

/// What the render thread gets: frame number, the frame and how to draw it.
type RenderJob = (u64, Frame, Params);
/// What comes out of the render thread: frame time (s) and the drawn planes.
type Drawn = (f64, YuvImage);

/// Draws and encodes the span. `Ok(false)` if cancelled.
fn encode(
    job: &Job,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    part: &Path,
    progress: &Mutex<Progress>,
    cancel: &AtomicBool,
    wake: &dyn Fn(),
) -> Result<bool, String> {
    let (a, b) = job.span;
    let [w, h] = job.size;

    let trailer = Trailer::read(&job.video).unwrap_or(None);
    let mut stabilizer = trailer.as_ref().and_then(Stabilizer::from_trailer);
    if let (Some(s), Some(offset)) = (&mut stabilizer, job.gyro_offset_ms) {
        s.set_offset(offset);
    }

    // frame rate from the input
    let rate = {
        let input = ffmpeg::format::input(&job.video).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
        let stream = input.streams().best(ffmpeg::media::Type::Video).ok_or_else(|| tr!("error-no-video-stream"))?;
        let r = stream.avg_frame_rate();
        if r.numerator() > 0 && r.denominator() > 0 { r } else { ffmpeg::Rational::new(DEFAULT_RATE.0, DEFAULT_RATE.1) }
    };
    let fps = f64::from(rate);
    progress.lock().unwrap().frames_total = ((b - a) * fps).ceil().max(1.0) as u64;
    wake();

    // output file and encoder
    let mut output = ffmpeg::format::output_as(part, "mp4").map_err(|e| tr!("error-create-path", path = part.display().to_string(), error = e.to_string()))?;
    let gpu = match job.engine {
        Engine::Gpu => Some(gpu_encoding().ok_or_else(|| tr!("error-gpu-encoding-unavailable"))?),
        Engine::Cpu => None,
    };
    let name = match (job.codec, gpu) {
        (Codec::H264, None) => "libx264",
        (Codec::H265, None) => "libx265",
        (Codec::H264, Some(Api::Vaapi)) => "h264_vaapi",
        (Codec::H265, Some(Api::Vaapi)) => "hevc_vaapi",
        (Codec::H264, Some(Api::Nvidia)) => "h264_nvenc",
        (Codec::H265, Some(Api::Nvidia)) => "hevc_nvenc",
    };
    let codec = ffmpeg::encoder::find_by_name(name).ok_or_else(|| tr!("error-export-encoder-missing", name = name))?;
    let mut enc = ffmpeg::codec::context::Context::new_with_codec(codec).encoder().video().map_err(|e| tr!("error-export-encoder", error = e.to_string()))?;
    enc.set_width(w);
    enc.set_height(h);
    enc.set_format(match gpu {
        Some(Api::Vaapi) => Pixel::VAAPI,
        // from the computer's memory: NVENC copies the frames to the card by itself
        Some(Api::Nvidia) => Pixel::NV12,
        None => Pixel::YUV420P,
    });
    let mut upload = None;
    if gpu == Some(Api::Vaapi) {
        let hw = HwContext::new(job.size).map_err(|e| encoding_error(true, e))?;
        // SAFETY: the encoder context is valid and not yet opened; it takes its own
        // reference to the frames context.
        unsafe {
            let r = ffmpeg::ffi::av_buffer_ref(hw.frames);
            if r.is_null() {
                return Err(tr!("error-gpu-memory"));
            }
            (*enc.as_mut_ptr()).hw_frames_ctx = r;
        }
        upload = Some(GpuUpload { hw, nv12: ffmpeg::frame::Video::new(Pixel::NV12, w, h) });
    }
    let enc_base = ffmpeg::Rational::new(rate.denominator(), rate.numerator());
    enc.set_time_base(enc_base);
    enc.set_frame_rate(Some(rate));
    enc.set_colorspace(ffmpeg::color::Space::BT709);
    enc.set_color_range(ffmpeg::color::Range::MPEG);
    enc.set_color_primaries(ffmpeg::color::Primaries::BT709);
    enc.set_color_transfer_characteristic(ffmpeg::color::TransferCharacteristic::BT709);
    if output.format().flags().contains(ffmpeg::format::Flags::GLOBAL_HEADER) {
        enc.set_flags(ffmpeg::codec::Flags::GLOBAL_HEADER);
    }
    if job.codec == Codec::H265 {
        // `hvc1` so that Apple players open it
        // SAFETY: `enc` owns a valid, not yet opened codec context.
        unsafe { (*enc.as_mut_ptr()).codec_tag = u32::from_le_bytes(*b"hvc1") };
    }
    let mut options = ffmpeg::Dictionary::new();
    match gpu {
        Some(Api::Vaapi) => {
            options.set("rc_mode", "CQP");
            options.set("qp", &job.quality.qp().to_string());
        }
        Some(Api::Nvidia) => {
            options.set("rc", "constqp");
            options.set("qp", &job.quality.qp().to_string());
            options.set("preset", NVENC_PRESET);
        }
        None => {
            options.set("crf", &job.quality.crf().to_string());
            options.set("preset", PRESET);
            if job.codec == Codec::H265 {
                options.set("x265-params", "log-level=error");
            }
        }
    }
    let mut encoder = enc.open_as_with(codec, options).map_err(|e| match gpu {
        Some(_) => encoding_error(true, e),
        None => tr!("error-export-encoder-open", error = e.to_string()),
    })?;

    let video_index = {
        let mut stream = output.add_stream(codec).map_err(|e| tr!("error-export-video-stream-create", error = e.to_string()))?;
        stream.set_parameters(&encoder);
        stream.set_time_base(enc_base);
        stream.index()
    };

    // audio: copied as it is; time zero is only known with the first frame, so the
    // output stream is created now and the input is positioned now
    let audio = open_audio(&job.video, a)?;
    let audio_out = match &audio {
        Some((input, index, _)) => {
            let ist = input.stream(*index).ok_or_else(|| tr!("error-export-audio-stream-missing"))?;
            let mut ost = output
                .add_stream(ffmpeg::encoder::find(ffmpeg::codec::Id::None))
                .map_err(|e| tr!("error-export-audio-stream-create", error = e.to_string()))?;
            ost.set_parameters(ist.parameters());
            // SAFETY: the parameters of a stream just created are valid.
            unsafe { (*ost.parameters().as_mut_ptr()).codec_tag = 0 };
            Some(ost.index())
        }
        None => None,
    };
    output.write_header().map_err(|e| tr!("error-export-header", error = e.to_string()))?;
    let video_base = output.stream(video_index).ok_or_else(|| tr!("error-export-video-stream-missing"))?.time_base();
    let mut audio_copy = match (audio, audio_out) {
        (Some((input, in_index, in_base)), Some(out_index)) => Some(AudioCopy {
            input,
            in_index,
            in_base,
            out_index,
            out_base: output.stream(out_index).ok_or_else(|| tr!("error-export-audio-stream-missing"))?.time_base(),
            start: 0.0,
            end: b,
            pending: None,
            done: false,
        }),
        _ => None,
    };

    // The frame pipeline, one thread per stage connected by small bounded channels:
    //   decode → [seam workers] → in-order prepare → GPU render → (this thread) encode.
    // Only `index`-ordered work is sequential (the tracker's temporal smoothing, the
    // encoder); the seam measurements of different frames run in parallel.
    let mut reader = SteadyReader::open(&job.video, a)?;
    let start_seconds = reader.start_seconds();
    let workers = seam_workers(job.engine);
    // frames between the decoder and the end of `prepare`: workers busy + a few waiting
    let in_flight = workers + 2;
    let mut first_time = None;
    let mut index = 0i64;
    let mut yuv = ffmpeg::frame::Video::new(Pixel::YUV420P, w, h);
    progress.lock().unwrap().state = State::Encoding;
    let timings = Timings::default();
    let clock = Instant::now();
    // the first error of any stage (the others just stop when their channels close)
    let failure: Mutex<Option<String>> = Mutex::new(None);
    let fail = |e: String| {
        failure.lock().unwrap().get_or_insert(e);
    };
    let (trailer, stabilizer, timings_ref) = (&trailer, &stabilizer, &timings);

    // shared by the workers (dropped with the last of them, so the decoder never blocks on
    // a queue nobody reads); the sender goes into the decode thread, which drops it when it ends
    let (work_tx, work_rx) = mpsc::sync_channel::<(u64, Frame)>(2);
    let work_rx = Arc::new(Mutex::new(work_rx));
    let ran = thread::scope(|scope| -> Result<bool, String> {
        // Receivers are created here so that they are dropped when this closure returns
        // (also on error or cancel): that unblocks every other stage before the join.
        let (permit_tx, permit_rx) = mpsc::sync_channel::<()>(in_flight);
        let (done_tx, done_rx) = mpsc::sync_channel::<(u64, Frame, Option<Measurement>)>(in_flight);
        let (render_tx, render_rx) = mpsc::sync_channel::<RenderJob>(2);
        let (image_tx, image_rx) = mpsc::sync_channel::<Drawn>(2);

        // decode: numbers the frames, stops at the end of the span or when cancelled
        scope.spawn(move || {
            let mut n = 0u64;
            loop {
                let t = Instant::now();
                let next = reader.next_blocking();
                Timings::add(&timings_ref.decode, t);
                let frame = match next {
                    Ok(Some(frame)) => frame,
                    Ok(None) => break,
                    Err(e) => {
                        fail(e);
                        break;
                    }
                };
                if frame.time >= b || cancel.load(Ordering::Relaxed) {
                    break;
                }
                if permit_tx.send(()).is_err() || work_tx.send((n, frame)).is_err() {
                    break;
                }
                n += 1;
            }
        });

        // seam workers: any worker takes the next frame
        for _ in 0..workers {
            let (done_tx, work_rx) = (done_tx.clone(), Arc::clone(&work_rx));
            scope.spawn(move || {
                let mut probe: Option<SeamProbe> = None;
                loop {
                    let Ok((n, frame)) = work_rx.lock().unwrap().recv() else { break };
                    let measurement = job.dynamic_seam.then(|| {
                        let t = Instant::now();
                        let probe = probe.get_or_insert_with(|| {
                            let lenses = Lenses::from_trailer(trailer.as_ref(), frame.width as f32, frame.height as f32);
                            SeamProbe::new(lenses, frame.width, frame.height)
                        });
                        let m = probe.measure(&frame.y, 1);
                        Timings::add(&timings_ref.seam, t);
                        m
                    });
                    if done_tx.send((n, frame, measurement)).is_err() {
                        break;
                    }
                }
            });
        }
        drop(done_tx);
        drop(work_rx);

        // prepare: back in frame order, applies the measurements and works out the parameters
        scope.spawn(move || {
            let mut pending: BTreeMap<u64, (Frame, Option<Measurement>)> = BTreeMap::new();
            let mut next = 0u64;
            let mut seam: Option<SeamTracker> = None;
            for (n, frame, measurement) in done_rx {
                pending.insert(n, (frame, measurement));
                while let Some((frame, measurement)) = pending.remove(&next) {
                    let t = Instant::now();
                    let lenses = Lenses::from_trailer(trailer.as_ref(), frame.width as f32, frame.height as f32);
                    let correction =
                        stabilizer.as_ref().map_or(stabilization::IDENTITY, |s| s.correction(frame.time, job.stabilization));
                    let seam_shifts = match measurement {
                        Some(m) => {
                            let tracker = seam.get_or_insert_with(|| SeamTracker::new(lenses, frame.width, frame.height));
                            tracker.apply(m);
                            tracker.shifts()
                        }
                        None => [Shift::default(); SECTORS],
                    };
                    let params = match job.format {
                        Format::Spherical => {
                            Params { projection: Projection::Equirectangular, yaw: 0.0, pitch: 0.0, roll: 0.0, correction, seam_shifts, color: job.color }
                        }
                        Format::Flat => {
                            // same time base as the stabilization: seconds from the start of the video
                            let f = job.framing_at(frame.time);
                            Params {
                                projection: Projection::flat(f.fov, job.size),
                                yaw: f.yaw,
                                pitch: f.pitch,
                                roll: f.roll,
                                correction,
                                seam_shifts,
                                color: job.color,
                            }
                        }
                    };
                    Timings::add(&timings_ref.prepare, t);
                    next += 1;
                    // frees the place of this frame for the decoder
                    let _ = permit_rx.recv();
                    if render_tx.send((next - 1, frame, params)).is_err() {
                        return;
                    }
                }
            }
        });

        // render: owns the renderer (device and queue can be used from any thread)
        scope.spawn(move || {
            let mut renderer: Option<Renderer> = None;
            for (_, frame, params) in render_rx {
                let t = Instant::now();
                let renderer = renderer.get_or_insert_with(|| {
                    let lenses = Lenses::from_trailer(trailer.as_ref(), frame.width as f32, frame.height as f32);
                    Renderer::new(device, queue, job.size, lenses)
                });
                let image = renderer.render(&frame, &params);
                Timings::add(&timings_ref.render, t);
                match image {
                    Ok(image) => {
                        if image_tx.send((frame.time, image)).is_err() {
                            return;
                        }
                    }
                    Err(e) => {
                        fail(e);
                        return;
                    }
                }
            }
        });

        // encode (this thread)
        let mut snapshot_at: Option<Instant> = None;
        for (time, image) in image_rx {
            if cancel.load(Ordering::Relaxed) {
                return Ok(false);
            }
            let t = Instant::now();
            let absolute = time + start_seconds;
            if first_time.is_none() {
                first_time = Some(absolute);
                if let Some(ac) = &mut audio_copy {
                    ac.start = absolute;
                    ac.end = b + start_seconds;
                }
            }
            #[cfg(test)]
            if crate::media::video::faults::hit(FAULTY_ENCODER, time) {
                return Err(encoding_error(gpu.is_some(), ffmpeg::Error::Unknown));
            }
            if let Some(up) = &mut upload {
                let gpu_frame = up.upload(&image, index).map_err(|e| encoding_error(true, e))?;
                encoder.send_frame(&gpu_frame).map_err(|e| encoding_error(gpu.is_some(), e))?;
            } else if gpu.is_some() {
                // a new one each time: the encoder may still hold the one before
                let mut nv12 = ffmpeg::frame::Video::new(Pixel::NV12, w, h);
                fill_nv12(&mut nv12, &image);
                nv12.set_pts(Some(index));
                encoder.send_frame(&nv12).map_err(|e| encoding_error(gpu.is_some(), e))?;
            } else {
                fill_frame(&mut yuv, &image);
                yuv.set_pts(Some(index));
                encoder.send_frame(&yuv).map_err(|e| encoding_error(gpu.is_some(), e))?;
            }
            drain(&mut encoder, &mut output, video_index, enc_base, video_base, gpu.is_some())?;
            index += 1;
            if let Some(ac) = &mut audio_copy {
                ac.write_until(&mut output, absolute + 1.0)?;
            }
            Timings::add(&timings_ref.encode, t);
            // a small copy for the window, the first frame and then every few seconds
            let snapshot = snapshot_at.is_none_or(|s| s.elapsed() >= SNAPSHOT_EVERY).then(|| {
                snapshot_at = Some(Instant::now());
                Arc::new(Snapshot::from_image(&image, time, index as u64))
            });
            let mut p = progress.lock().unwrap();
            p.frames_done = index as u64;
            if snapshot.is_some() {
                p.snapshot = snapshot;
            }
            drop(p);
            wake();
        }
        Ok(true)
    })?;
    if let Some(e) = failure.into_inner().unwrap() {
        return Err(e);
    }
    if !ran || cancel.load(Ordering::Relaxed) {
        return Ok(false);
    }
    timings.report(index as u64, clock.elapsed());
    if index == 0 {
        return Err(tr!("error-export-no-frames"));
    }

    progress.lock().unwrap().state = State::Finishing;
    wake();
    encoder.send_eof().map_err(|e| encoding_error(gpu.is_some(), e))?;
    drain(&mut encoder, &mut output, video_index, enc_base, video_base, gpu.is_some())?;
    if let Some(ac) = &mut audio_copy {
        ac.write_until(&mut output, f64::MAX)?;
    }
    output.write_trailer().map_err(|e| tr!("error-export-close", error = e.to_string()))?;
    drop(output);
    if job.format == Format::Spherical {
        // mark it as a 360 video (YouTube, VLC, viewers)
        crate::export::spherical::inject(part)?;
    }
    Ok(true)
}

/// Text for an error of the encoder. With the graphics card (some now and then hang and are reset
/// by the system) it says what to do: try again, or use the processor.
fn encoding_error(gpu: bool, e: impl ToString) -> String {
    let error = e.to_string();
    if gpu { tr!("error-export-gpu-encode", error = error) } else { tr!("error-export-encode", error = error) }
}

/// Writes the packets the encoder has ready.
fn drain(
    encoder: &mut ffmpeg::encoder::Video,
    output: &mut ffmpeg::format::context::Output,
    index: usize,
    from: ffmpeg::Rational,
    to: ffmpeg::Rational,
    gpu: bool,
) -> Result<(), String> {
    let mut packet = ffmpeg::Packet::empty();
    loop {
        match encoder.receive_packet(&mut packet) {
            Ok(()) => {
                packet.set_stream(index);
                packet.rescale_ts(from, to);
                packet.write_interleaved(output).map_err(|e| tr!("error-export-video-write", error = e.to_string()))?;
            }
            Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::error::EAGAIN => return Ok(()),
            Err(ffmpeg::Error::Eof) => return Ok(()),
            Err(e) => return Err(encoding_error(gpu, e)),
        }
    }
}

/// Copies the rendered planes into an NV12 frame: Y as it is, U and V interleaved.
fn fill_nv12(frame: &mut ffmpeg::frame::Video, image: &YuvImage) {
    let (w, h) = (image.width as usize, image.height as usize);
    let stride = frame.stride(0);
    let out = frame.data_mut(0);
    for (row, line) in image.y.chunks(w).enumerate() {
        out[row * stride..row * stride + w].copy_from_slice(line);
    }
    let stride = frame.stride(1);
    let out = frame.data_mut(1);
    for row in 0..h / 2 {
        let line = &mut out[row * stride..row * stride + w];
        let (u, v) = (&image.u[row * w / 2..(row + 1) * w / 2], &image.v[row * w / 2..(row + 1) * w / 2]);
        for (i, (u, v)) in u.iter().zip(v).enumerate() {
            line[2 * i] = *u;
            line[2 * i + 1] = *v;
        }
    }
}

/// Copies the rendered planes into the encoder's frame (which has its own row strides).
fn fill_frame(frame: &mut ffmpeg::frame::Video, image: &YuvImage) {
    debug_assert_eq!((image.width, image.height), (frame.width(), frame.height()));
    let w = image.width as usize;
    for (plane, data, width) in [(0, &image.y, w), (1, &image.u, w / 2), (2, &image.v, w / 2)] {
        let stride = frame.stride(plane);
        let out = frame.data_mut(plane);
        for (row, line) in data.chunks(width).enumerate() {
            out[row * stride..row * stride + width].copy_from_slice(line);
        }
    }
}

/// In place of the stream, for a fault of the encoder in the tests.
#[cfg(test)]
const FAULTY_ENCODER: usize = usize::MAX;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::{Aspect, Framing, Quality, SPHERICAL_SIZE};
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
        std::fs::create_dir_all(&out).unwrap();
        crate::media::video::init().unwrap();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let adapter = block_on(instance.request_adapter(&Default::default())).expect("GPU");
        let (device, queue) = block_on(adapter.request_device(&Default::default())).expect("GPU");
        let job = Job {
            video,
            span: (10.0, 10.0 + seconds),
            format: Format::Spherical,
            size: SPHERICAL_SIZE,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: None,
            codec: Codec::H264,
            quality: Quality::High,
            engine: if gpu_encoding().is_some() { Engine::Gpu } else { Engine::Cpu },
            stabilization: Mode::Horizon,
            dynamic_seam: true,
            color: Default::default(),
            gyro_offset_ms: None,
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
        eprintln!("istantanea a {:.1} s, {}×{}", s.time, s.width, s.height);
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
        let (device, queue) = block_on(adapter.request_device(&Default::default())).expect("GPU");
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
                dynamic_seam: true,
                color: Default::default(),
                gyro_offset_ms: None,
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
        let (device, queue) = block_on(adapter.request_device(&Default::default())).expect("GPU");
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
                    dynamic_seam: true,
                    color: Default::default(),
                    gyro_offset_ms: None,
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
                assert_eq!(has, format == Format::Spherical, "{name}: metadati 360");
            }
        }
        // flat 16:9 that follows keyframes: front → right side → front over the 3 s
        {
            use crate::reframe::{Curve, Framing as F, Keyframe, Keyframes};
            let kf = |time, yaw| Keyframe { time, framing: F { yaw, pitch: -10.0, roll: 0.0, fov: 100.0 }, curve: Curve::default() };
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
                dynamic_seam: true,
                color: Default::default(),
                gyro_offset_ms: None,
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
}
