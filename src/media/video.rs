//! Decoding of `.insv` videos (MP4 H.264) with ffmpeg, in a separate thread.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TryRecvError};
use std::thread;

use ffmpeg::codec::threading;
use ffmpeg::format::Pixel;
use ffmpeg::software::scaling::{Context as Scaler, Flags};
use ffmpeg_next as ffmpeg;

use crate::media::hwdecode::{self, CardImage};
use crate::media::library;
use crate::tr;

/// Which videos are decoded by the GPU.
#[derive(Clone, Copy, PartialEq)]
enum Hardware {
    Never,
    /// Only HEVC, when the frames are then copied to memory: for H.264 the CPU is faster.
    ToMemory,
    /// Like `ToMemory`, but only if the graphics card has memory to spare: for the work beside
    /// playback, which must not take it from the player.
    Background,
    /// Everything, when the frames stay on the GPU.
    Direct,
}

/// How many decoded frames can wait in the queue (each ~11 MB in 4K).
const QUEUE_LEN: usize = 4;
/// The same for the frames that stay on the GPU: each holds images of the decoder.
const DIRECT_QUEUE_LEN: usize = 2;

/// An 8-bit YUV 4:2:0 frame: three planes with contiguous rows (no padding).
/// The conversion to RGB is done by the shader.
pub struct Frame {
    pub width: usize,
    pub height: usize,
    pub y: Vec<u8>,
    /// Chroma planes, half as wide and high (rounded up).
    pub u: Vec<u8>,
    pub v: Vec<u8>,
    /// Presentation time in seconds from the start of the video.
    pub time: f64,
    /// `true` if values go from 0 to 255 ("full" range, e.g. the X2's yuvj420p),
    /// `false` if from 16 to 235 ("TV" range).
    pub full_range: bool,
    /// `true` for the BT.709 colour matrix, `false` for BT.601 (the X2's one).
    pub bt709: bool,
}

impl Frame {
    pub fn chroma_width(&self) -> usize {
        self.width.div_ceil(2)
    }
    pub fn chroma_height(&self) -> usize {
        self.height.div_ceil(2)
    }
}

/// A frame that stays in the GPU's memory, where it was decoded.
pub struct CardPicture {
    /// One image with the two lenses side by side, or `[left, right]`.
    pub images: Vec<CardImage>,
    pub time: f64,
    pub full_range: bool,
    pub bt709: bool,
}

/// A frame for the screen.
#[derive(Clone)]
pub enum Picture {
    /// On the GPU: the usual way, for every camera.
    Card(Arc<CardPicture>),
    /// In memory: where the GPU cannot decode the video or share its images.
    Memory(Arc<Frame>),
}

impl Picture {
    pub fn size(&self) -> [usize; 2] {
        match self {
            Self::Card(p) => [p.images.iter().map(CardImage::width).sum(), p.images[0].height()],
            Self::Memory(f) => [f.width, f.height],
        }
    }

    pub fn time(&self) -> f64 {
        match self {
            Self::Card(p) => p.time,
            Self::Memory(f) => f.time,
        }
    }

    /// The luma plane, to measure on the CPU (from the GPU it is a slow copy).
    pub fn luma(&self) -> Result<Cow<'_, [u8]>, String> {
        let p = match self {
            Self::Memory(f) => return Ok(Cow::Borrowed(&f.y)),
            Self::Card(p) => p,
        };
        let copies = p.images.iter().map(CardImage::download).collect::<Result<Vec<_>, _>>()?;
        let [width, height] = self.size();
        let mut y = Vec::with_capacity(width * height);
        for row in 0..height {
            for c in &copies {
                let start = row * c.stride(0);
                y.extend_from_slice(&c.data(0)[start..start + c.width() as usize]);
            }
        }
        Ok(Cow::Owned(y))
    }
}

/// What a `VideoReader` delivers: `Frame`s in memory (export, measurements) or `Picture`s.
pub trait Deliver: Sized + Send + 'static {
    fn time(&self) -> f64;
    /// From a decoded frame; `direct` = leave it on the GPU, if the type allows it.
    fn from_decoded(raw: ffmpeg::frame::Video, time: f64, conv: &mut Converter, direct: bool) -> Result<Self, String>;
    /// Two images side by side; `None` if they do not match.
    fn compose(left: Self, right: Self) -> Option<Self>;
}

impl Deliver for Frame {
    fn time(&self) -> f64 {
        self.time
    }
    fn from_decoded(raw: ffmpeg::frame::Video, time: f64, conv: &mut Converter, _: bool) -> Result<Self, String> {
        conv.convert(&raw, time)
    }
    fn compose(left: Self, right: Self) -> Option<Self> {
        compose(left, right)
    }
}

impl Deliver for Picture {
    fn time(&self) -> f64 {
        self.time()
    }
    fn from_decoded(raw: ffmpeg::frame::Video, time: f64, conv: &mut Converter, direct: bool) -> Result<Self, String> {
        if !direct {
            return conv.convert(&raw, time).map(|f| Self::Memory(Arc::new(f)));
        }
        let (full_range, bt709) = conv.hint.of(&raw);
        Ok(Self::Card(Arc::new(CardPicture { images: vec![CardImage::new(raw)?], time, full_range, bt709 })))
    }
    fn compose(left: Self, right: Self) -> Option<Self> {
        match (left, right) {
            (Self::Card(l), Self::Card(r)) => {
                // just decoded: nobody else has them yet
                let (l, r) = (Arc::into_inner(l)?, Arc::into_inner(r)?);
                let images: Vec<_> = l.images.into_iter().chain(r.images).collect();
                let same = images.iter().all(|i| i.height() == images[0].height());
                same.then(|| Self::Card(Arc::new(CardPicture { images, ..r })))
            }
            (Self::Memory(l), Self::Memory(r)) => {
                compose(Arc::into_inner(l)?, Arc::into_inner(r)?).map(|f| Self::Memory(Arc::new(f)))
            }
            _ => None,
        }
    }
}

/// Initializes ffmpeg (must be called once at startup).
pub fn init() -> Result<(), ffmpeg::Error> {
    ffmpeg::init()
}

/// Outcome of a frame request to the reader.
pub enum Next<T = Frame> {
    Ready(T),
    /// The decoder has not finished the next frame yet.
    Pending,
    /// The video is over (or decoding stopped).
    End,
}

/// Where the images of a video come from. Most videos have ONE stream with the two lenses side by
/// side; others keep one image per lens, either in two streams of the same file (Insta360 X5) or in
/// two files (`_00_` + `_10_`, 5.7K of the X2/X3). In the last two cases the two images are put
/// side by side into one `Frame`, so nothing downstream has to know.
#[derive(Clone)]
struct SourceSpec {
    path: PathBuf,
    /// Video stream to read (`None` = the best one).
    stream: Option<usize>,
}

/// THE place that decides which image goes where in a composed frame: the BACK lens on the LEFT,
/// the FRONT lens on the RIGHT, as in the side-by-side files. Returns `(left, right)`.
/// The assignment (stream 0 = front for the X5, `_00_` = front for pairs of files) was checked by
/// eye on stitched frames of an X5 and an X3.
fn left_right<T>(front: T, back: T) -> (T, T) {
    (back, front)
}

/// The sources of a video, `[left, right]` for composed layouts, `[single]` otherwise.
/// The last one (right = front lens) is the primary one: it gives duration, start and audio.
fn find_sources(path: &Path) -> Result<Vec<SourceSpec>, String> {
    let (videos, _) = video_streams(path)?;
    if videos.len() >= 2 && videos[0].1 == videos[1].1 && videos[0].2 == videos[1].2 {
        // two streams of the same size in one file: stream 0 = front, stream 1 = back
        let spec = |i| SourceSpec { path: path.to_path_buf(), stream: Some(i) };
        let (left, right) = left_right(spec(videos[0].0), spec(videos[1].0));
        return Ok(vec![left, right]);
    }
    let main = library::main_file(path);
    if let Some(other) = library::partner(&main) {
        // `_00_` = front, `_10_` = back
        let spec = |p: PathBuf| SourceSpec { path: p, stream: None };
        let (left, right) = left_right(spec(main), spec(other));
        return Ok(vec![left, right]);
    }
    Ok(vec![SourceSpec { path: path.to_path_buf(), stream: None }])
}

/// Index, width and height of the video streams of a file, and its duration in seconds.
#[allow(clippy::type_complexity)]
fn video_streams(path: &Path) -> Result<(Vec<(usize, u32, u32)>, Option<f64>), String> {
    let input = ffmpeg::format::input(path).map_err(|e| tr!("error-open-file", error = e.to_string()))?;
    let duration = (input.duration() > 0).then(|| input.duration() as f64 / f64::from(ffmpeg::ffi::AV_TIME_BASE));
    let videos = input
        .streams()
        .filter(|s| s.parameters().medium() == ffmpeg::media::Type::Video)
        .filter(|s| !s.disposition().contains(ffmpeg::format::stream::Disposition::ATTACHED_PIC))
        .map(|s| {
            // SAFETY: the parameters pointer of a valid stream is valid for reading.
            let p = unsafe { &*s.parameters().as_ptr() };
            (s.index(), p.width as u32, p.height as u32)
        })
        .collect();
    Ok((videos, duration))
}

/// The small copy of a video (`LRV_…`, e.g. 1280×640 for a 3840×1920 ONE X2 video), if it can take
/// its place for work that does not need the details: much quicker to decode. Only for videos with
/// the two lenses side by side in one stream, when the copy has the same layout and duration.
pub fn proxy(path: &Path) -> Option<PathBuf> {
    let small = library::proxy_path(path)?;
    if library::partner(path).is_some() {
        return None;
    }
    let (videos, duration) = video_streams(path).ok()?;
    let (small_videos, small_duration) = video_streams(&small).ok()?;
    let ([(_, w, h)], [(_, small_w, small_h)]) = (&videos[..], &small_videos[..]) else { return None };
    let side_by_side = *w == 2 * h && *small_w == 2 * small_h && small_w < w;
    let same_duration = (duration? - small_duration?).abs() < 0.1;
    (side_by_side && same_duration).then_some(small)
}

/// One open video stream with its decoder.
struct Source {
    input: ffmpeg::format::context::Input,
    decoder: ffmpeg::decoder::Video,
    index: usize,
    time_base: f64,
    /// Timestamp of the start of the video stream (if known).
    start: Option<i64>,
    /// Duration in seconds (if known).
    duration: Option<f64>,
    /// Seconds per frame.
    frame_period: f64,
    /// Colour flags of the stream (used when a decoded frame does not carry them).
    hint: ColorHint,
    /// Decoding on the graphics card.
    hardware: bool,
}

impl Source {
    /// Opens a source. With `hw` the streams are decoded by the graphics card when possible; if the
    /// hardware path does not work the source is opened again on the CPU (one line on stderr).
    fn open(spec: &SourceSpec, kind: threading::Type, hw: Hardware) -> Result<Self, String> {
        // one at a time, up to its first frame: only then the memory it takes can be seen by the next
        static OPENING: Mutex<()> = Mutex::new(());
        let _one = (hw == Hardware::Background).then(|| OPENING.lock().unwrap_or_else(|e| e.into_inner()));
        let mut source = Self::open_with(spec, kind, hw)?;
        if source.hardware
            && let Err(e) = source.probe()
        {
            eprintln!("hardware decoding failed ({e}): using the CPU");
            return Self::open_with(spec, kind, Hardware::Never);
        }
        Ok(source)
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
        let (hint, size) = unsafe {
            let p = &*stream.parameters().as_ptr();
            let hint = ColorHint {
                full_range: p.color_range == ffmpeg::ffi::AVColorRange::AVCOL_RANGE_JPEG
                    || p.format == ffmpeg::ffi::AVPixelFormat::AV_PIX_FMT_YUVJ420P as i32,
                bt709: p.color_space == ffmpeg::ffi::AVColorSpace::AVCOL_SPC_BT709,
            };
            (hint, (p.width as u32, p.height as u32))
        };
        let mut hardware = false;
        let held = match (hw, stream.parameters().id()) {
            (Hardware::Direct, ffmpeg::codec::Id::HEVC | ffmpeg::codec::Id::H264) => Some(hwdecode::FRAMES_HELD),
            // those waiting, the one being copied and the one being passed on
            (Hardware::ToMemory, ffmpeg::codec::Id::HEVC) => Some(hwdecode::FRAMES_AHEAD + 2),
            (Hardware::Background, ffmpeg::codec::Id::HEVC) if hwdecode::has_room(size.0, size.1) => Some(hwdecode::FRAMES_AHEAD + 2),
            _ => None,
        };
        if let Some(held) = held {
            match hwdecode::attach(&mut context, held) {
                Ok(()) => hardware = true,
                Err(e) => eprintln!("hardware decoding not available ({e}): using the CPU"),
            }
        }
        if !hardware {
            // count 0 = as many threads as needed
            let mut config = threading::Config::kind(kind);
            config.count = 0;
            context.set_threading(config);
        }
        let decoder = context.decoder().video().map_err(|e| tr!("error-video-decoder", error = e.to_string()))?;
        Ok(Self { input, decoder, index, time_base, start, duration, frame_period, hint, hardware })
    }

    /// Jumps to the keyframe at or before second `t` (the frames up to `t` still have to be skipped).
    fn seek(&mut self, t: f64) -> Result<(), String> {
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
    fn keyframe(&mut self, t: f64) -> Result<Option<Frame>, String> {
        self.seek(t)?;
        self.decoder.flush();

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
    fn frame_at(&mut self, target: f64, tol: f64) -> Result<Option<Frame>, String> {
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

/// Puts two frames side by side (`left` then `right`); the time and colour flags are the right one's.
/// `None` if the heights differ.
fn compose(left: Frame, right: Frame) -> Option<Frame> {
    if left.height != right.height || !left.width.is_multiple_of(2) {
        return None;
    }
    let join = |l: &[u8], lw: usize, r: &[u8], rw: usize, rows: usize| {
        let mut out = Vec::with_capacity((lw + rw) * rows);
        for y in 0..rows {
            out.extend_from_slice(&l[y * lw..(y + 1) * lw]);
            out.extend_from_slice(&r[y * rw..(y + 1) * rw]);
        }
        out
    };
    let (lw, rw, h) = (left.width, right.width, left.height);
    let (lcw, rcw, ch) = (left.chroma_width(), right.chroma_width(), left.chroma_height());
    Some(Frame {
        width: lw + rw,
        height: h,
        y: join(&left.y, lw, &right.y, rw, h),
        u: join(&left.u, lcw, &right.u, rcw, ch),
        v: join(&left.v, lcw, &right.v, rcw, ch),
        time: right.time,
        full_range: right.full_range,
        bt709: right.bt709,
    })
}

/// Pairs the frames of the two sources by time and sends the composed frames. Ends when
/// either source ends or the receiver is gone.
fn compose_loop<T: Deliver>(
    left: Receiver<T>,
    right: Receiver<T>,
    tolerance: f64,
    sender: SyncSender<T>,
    wake: impl Fn(),
) {
    let (mut l, mut r) = (left.recv().ok(), right.recv().ok());
    while let (Some(a), Some(b)) = (l.take(), r.take()) {
        let d = a.time() - b.time();
        if d.abs() <= tolerance {
            let Some(f) = T::compose(a, b) else { return };
            if sender.send(f).is_err() {
                return;
            }
            wake();
            (l, r) = (left.recv().ok(), right.recv().ok());
        } else if d < 0.0 {
            // left is behind: drop its frame
            (l, r) = (left.recv().ok(), Some(b));
        } else {
            (l, r) = (Some(a), right.recv().ok());
        }
    }
}

/// Decodes a video in a separate thread and delivers its frames in order.
/// When the `VideoReader` is dropped, the thread stops by itself.
pub struct VideoReader<T = Frame> {
    receiver: Receiver<T>,
    /// Set when decoding stopped because of an error.
    failed: Arc<AtomicBool>,
    threads: Vec<thread::JoinHandle<()>>,
    /// Duration in seconds (if known).
    pub duration: Option<f64>,
    /// Absolute time (s) of the video stream that corresponds to `time` 0 of the frames.
    pub start_seconds: f64,
}

impl VideoReader {
    /// Opens the file and starts decoding from second `from` (0 = from the start), with the
    /// frames in memory. `wake` is called for every ready frame.
    pub fn open(path: &Path, from: f64, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        Self::start(&find_sources(path)?, from, Hardware::ToMemory, wake)
    }

    /// Like `open`, for who needs only the front lens: if each lens has its own image, only the
    /// front one is decoded and delivered. Side-by-side videos come as usual, with both.
    pub fn open_front(path: &Path, from: f64) -> Result<Self, String> {
        let specs = find_sources(path)?;
        // the last source is the front lens (`left_right`)
        Self::start(&specs[specs.len() - 1..], from, Hardware::Background, || {})
    }
}

/// Reads a video for the export, where no frame may be missing: when decoding stops because of an
/// error (some GPUs now and then hang and are reset by the system) it starts again from the next
/// frame. If it stops again in the same place, it goes on with the CPU.
pub struct SteadyReader {
    path: PathBuf,
    reader: VideoReader,
    /// Where the reading starts, then the time of the last frame delivered.
    from: f64,
    last: Option<f64>,
    /// Whether a frame has arrived since the reader was opened.
    advanced: bool,
    on_cpu: bool,
}

impl SteadyReader {
    pub fn open(path: &Path, from: f64) -> Result<Self, String> {
        let reader = VideoReader::open(path, from, || {})?;
        Ok(Self { path: path.to_path_buf(), reader, from, last: None, advanced: false, on_cpu: false })
    }

    /// See `VideoReader::start_seconds`.
    pub fn start_seconds(&self) -> f64 {
        self.reader.start_seconds
    }

    /// The next frame, `None` at the end of the video. Error if it cannot be read in any way.
    pub fn next_blocking(&mut self) -> Result<Option<Frame>, String> {
        loop {
            if let Some(f) = self.reader.next_blocking() {
                // after starting again: only what is still missing
                if self.last.is_some_and(|l| f.time <= l + 1e-6) {
                    continue;
                }
                self.last = Some(f.time);
                self.advanced = true;
                return Ok(Some(f));
            }
            if !self.reader.failed() {
                return Ok(None);
            }
            // just after the last frame: `from` lets through also those half a frame before it
            let from = self.last.map_or(self.from, |l| l + FROM_TOLERANCE);
            if !self.advanced {
                if self.on_cpu {
                    return Err(tr!("error-export-read", time = crate::playback::format_time(from)));
                }
                self.on_cpu = true;
            }
            eprintln!("decoding starts again at {from:.2} s{}", if self.on_cpu { " on the CPU" } else { "" });
            self.advanced = false;
            let hardware = if self.on_cpu { Hardware::Never } else { Hardware::ToMemory };
            self.reader = VideoReader::start(&find_sources(&self.path)?, from, hardware, || {})?;
        }
    }
}

impl VideoReader<Picture> {
    /// Like `VideoReader::open`, for the screen: with `direct` the frames stay on the GPU, if
    /// it can decode this video.
    pub fn open_for_screen(path: &Path, from: f64, direct: bool, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let direct = direct && hwdecode::shares_images();
        Self::start(&find_sources(path)?, from, if direct { Hardware::Direct } else { Hardware::ToMemory }, wake)
    }
}

impl<T: Deliver> VideoReader<T> {
    fn start(specs: &[SourceSpec], from: f64, hw: Hardware, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let mut sources = specs
            .iter()
            .map(|s| Source::open(s, threading::Type::Frame, hw))
            .collect::<Result<Vec<_>, _>>()?;
        let direct = hw == Hardware::Direct && sources.iter().all(|s| s.hardware);
        if let [l, r] = &sources[..]
            && (l.decoder.height() != r.decoder.height() || l.decoder.width() % 2 != 0)
        {
            return Err(tr!("error-image-sizes"));
        }
        if from > 0.0 {
            // jump to the previous keyframe; the frames before `from` are discarded by the thread
            for s in &mut sources {
                s.seek(from)?;
            }
        }
        // the primary source (the last one) gives duration, start and the reference clock
        let primary = sources.last().expect("at least one source");
        let duration = primary.duration;
        let start_seconds = primary.start.map_or(0.0, |i| i as f64 * primary.time_base);
        let tolerance = primary.frame_period * 0.5;

        let (sender, receiver) = mpsc::sync_channel(if direct { DIRECT_QUEUE_LEN } else { QUEUE_LEN });
        let mut threads = Vec::new();
        let mut spawn = |name: &str, f: Box<dyn FnOnce() + Send>| {
            let thread = thread::Builder::new().name(name.into()).spawn(f);
            threads.push(thread.map_err(|e| tr!("error-decode-thread", error = e.to_string()))?);
            Ok::<_, String>(())
        };
        let failed = Arc::new(AtomicBool::new(false));
        let error = Arc::clone(&failed);
        let run = move |s: Source, sender: SyncSender<T>, wake: Box<dyn Fn() + Send>| {
            let timing = Timing { base: s.time_base, start: s.start, from, hint: s.hint, direct };
            if let Err(e) = decode(s.input, s.decoder, s.index, timing, sender, wake) {
                eprintln!("decoding stopped: {e}");
                error.store(true, Ordering::Relaxed);
            }
        };
        if sources.len() == 1 {
            let s = sources.pop().unwrap();
            spawn("decode", Box::new(move || run(s, sender, Box::new(wake))))?;
        } else {
            // one decoding thread per image, then a thread that pairs and composes
            let mut channels = Vec::new();
            for (name, s) in ["decode-left", "decode-right"].into_iter().zip(sources) {
                let (tx, rx) = mpsc::sync_channel(2);
                let run = run.clone();
                spawn(name, Box::new(move || run(s, tx, Box::new(|| {}))))?;
                channels.push(rx);
            }
            let right = channels.pop().unwrap();
            let left = channels.pop().unwrap();
            spawn("compose", Box::new(move || compose_loop(left, right, tolerance, sender, wake)))?;
        }
        Ok(Self { receiver, failed, threads, duration, start_seconds })
    }

    /// Stops decoding and waits until the decoder is closed and its memory free (a few frames'
    /// time). From then on `next` gives `End`.
    pub fn close(&mut self) {
        // without a receiver the threads stop at the next frame
        self.receiver = mpsc::sync_channel(0).1;
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }

    /// After `Next::End`: whether decoding stopped because of an error, not at the end.
    pub fn failed(&mut self) -> bool {
        // the frames end an instant before the error is written
        self.close();
        self.failed.load(Ordering::Relaxed)
    }

    /// Takes the next frame without waiting.
    pub fn next(&self) -> Next<T> {
        match self.receiver.try_recv() {
            Ok(f) => Next::Ready(f),
            Err(TryRecvError::Empty) => Next::Pending,
            Err(TryRecvError::Disconnected) => Next::End,
        }
    }

    /// Waits for the next frame (used only for the first one, when opening).
    pub fn next_blocking(&self) -> Option<T> {
        self.receiver.recv().ok()
    }
}

/// Decodes single keyframes at chosen times. In the app the work beside playback goes through
/// `background`, which keeps only one of these open.
pub struct KeyframeReader {
    /// `[left, right]` for composed layouts, one source otherwise.
    sources: Vec<Source>,
}

impl KeyframeReader {
    pub fn open(path: &Path) -> Result<Self, String> {
        Self::open_with(path, Hardware::Background)
    }

    fn open_with(path: &Path, hw: Hardware) -> Result<Self, String> {
        // a single keyframe at a time: slice threading (frame threading would not help)
        let sources = find_sources(path)?
            .iter()
            .map(|s| Source::open(s, threading::Type::Slice, hw))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { sources })
    }

    /// Duration of the video in seconds, if the file says it.
    #[cfg(test)]
    pub fn duration(&self) -> Option<f64> {
        self.sources.last().and_then(|s| s.duration)
    }

    /// Decodes the keyframe at or before second `t`. With two images both come from the same
    /// instant: if their keyframes differ, the one behind is decoded forward up to the other.
    pub fn keyframe(&mut self, t: f64) -> Result<Option<Frame>, String> {
        let [left, right] = &mut self.sources[..] else {
            return self.sources[0].keyframe(t);
        };
        let tolerance = right.frame_period * 0.5;
        let (Some(mut a), Some(mut b)) = (left.keyframe(t)?, right.keyframe(t)?) else {
            return Ok(None);
        };
        if (a.time - b.time).abs() > tolerance {
            if a.time < b.time {
                a = left.frame_at(b.time, tolerance)?.ok_or_else(|| tr!("error-frame-not-found"))?;
            } else {
                b = right.frame_at(a.time, tolerance)?.ok_or_else(|| tr!("error-frame-not-found"))?;
            }
        }
        Ok(compose(a, b))
    }
}

/// Half a frame, so that the first one asked for is not discarded because of rounding.
const FROM_TOLERANCE: f64 = 0.5 / 30.0;

/// How to convert frame timestamps to seconds.
struct Timing {
    /// Seconds per timestamp unit.
    base: f64,
    /// Timestamp of the start of the stream (if missing: that of the first frame).
    start: Option<i64>,
    /// Frames before this instant (seconds) are discarded.
    from: f64,
    hint: ColorHint,
    /// Leave the frames on the GPU.
    direct: bool,
}

/// Loop of the decoding thread. Ends at end of file or when the receiver is gone.
/// The frames are prepared by a second thread: taking a hardware frame waits until it is decoded, and meanwhile the decoder must already be working on the next ones.
fn decode<T: Deliver>(
    mut input: ffmpeg::format::context::Input,
    mut decoder: ffmpeg::decoder::Video,
    index: usize,
    mut timing: Timing,
    sender: SyncSender<T>,
    wake: impl Fn() + Send,
) -> Result<(), String> {
    let (hint, direct) = (timing.hint, timing.direct);
    let mut raw = ffmpeg::frame::Video::empty();
    let threshold = timing.from - FROM_TOLERANCE;
    #[cfg(test)]
    let mut broken = false;

    thread::scope(|scope| {
        let (decoded, to_copy) = mpsc::sync_channel::<(ffmpeg::frame::Video, f64)>(hwdecode::FRAMES_AHEAD);
        let copier = scope.spawn(move || -> Result<(), String> {
            let mut conv = Converter::new(hint);
            for (raw, time) in to_copy {
                if sender.send(T::from_decoded(raw, time, &mut conv, direct)?).is_err() {
                    break;
                }
                wake();
            }
            Ok(())
        });

        // Passes on all frames ready in the decoder; false if nobody wants them any more.
        let mut drain = |decoder: &mut ffmpeg::decoder::Video| -> bool {
            while decoder.receive_frame(&mut raw).is_ok() {
                let pts = raw.timestamp().unwrap_or(0);
                let t0 = *timing.start.get_or_insert(pts);
                let time = (pts - t0) as f64 * timing.base;
                if time < threshold {
                    continue;
                }
                #[cfg(test)]
                if faults::hit(index, time) {
                    broken = true;
                    return false;
                }
                let frame = std::mem::replace(&mut raw, ffmpeg::frame::Video::empty());
                if decoded.send((frame, time)).is_err() {
                    return false;
                }
            }
            true
        };
        let mut read_all = || -> Result<(), String> {
            for (stream, packet) in input.packets() {
                if stream.index() != index {
                    continue;
                }
                decoder.send_packet(&packet).map_err(|e| format!("decoding error: {e}"))?;
                if !drain(&mut decoder) {
                    return Ok(());
                }
            }
            // end of file: flush the frames left in the decoder
            decoder.send_eof().map_err(|e| format!("decoding error: {e}"))?;
            drain(&mut decoder);
            Ok(())
        };
        let read = read_all();
        // closes the channel, so the copier ends after the last frame
        drop(decoded);
        #[cfg(test)]
        let read = if broken { Err("fault of the test".into()) } else { read };
        let copied = copier.join().unwrap_or_else(|_| Err("copy thread panicked".into()));
        read.and(copied)
    })
}

/// Colour flags of a stream, for frames that do not carry them (downloads from the graphics card).
#[derive(Clone, Copy, Default)]
struct ColorHint {
    full_range: bool,
    bt709: bool,
}

impl ColorHint {
    /// Full range and BT.709 flags of a decoded frame; unspecified ones (hardware frames often
    /// lack them) come from the stream.
    fn of(&self, f: &ffmpeg::frame::Video) -> (bool, bool) {
        let full_range = match f.color_range() {
            ffmpeg::color::Range::JPEG => true,
            ffmpeg::color::Range::MPEG => false,
            _ => matches!(f.format(), Pixel::YUVJ420P) || self.full_range,
        };
        let bt709 = match f.color_space() {
            ffmpeg::color::Space::BT709 => true,
            ffmpeg::color::Space::Unspecified | ffmpeg::color::Space::Reserved => self.bt709,
            _ => false,
        };
        (full_range, bt709)
    }
}

/// Brings frames to 8-bit YUV 4:2:0 (if they are not already) and copies them into a `Frame`.
/// Hardware (VAAPI, NVDEC) frames are first downloaded to memory (NV12).
#[derive(Default)]
pub struct Converter {
    scaler: Option<Scaler>,
    yuv: Option<ffmpeg::frame::Video>,
    /// System-memory copy of hardware frames.
    download: Option<ffmpeg::frame::Video>,
    hint: ColorHint,
}

impl Converter {
    fn new(hint: ColorHint) -> Self {
        Self { hint, ..Self::default() }
    }

    fn convert(&mut self, f: &ffmpeg::frame::Video, time: f64) -> Result<Frame, String> {
        let hardware = hwdecode::on_card(f.format());
        let (full_range, bt709) = self.hint.of(f);

        let f = if hardware {
            let dst = self.download.get_or_insert_with(ffmpeg::frame::Video::empty);
            hwdecode::download(f, dst)?;
            &*dst
        } else {
            f
        };

        if f.format() == Pixel::NV12 {
            return Ok(nv12_to_frame(f, time, full_range, bt709));
        }
        let source = if matches!(f.format(), Pixel::YUV420P | Pixel::YUVJ420P) {
            f
        } else {
            // other formats (e.g. 10 bit): software conversion to YUV 4:2:0
            let (w, h) = (f.width(), f.height());
            if self.scaler.is_none() {
                self.scaler = Some(
                    Scaler::get(f.format(), w, h, Pixel::YUV420P, w, h, Flags::BILINEAR)
                        .map_err(|e| tr!("error-color-unavailable", error = e.to_string()))?,
                );
            }
            let yuv = self.yuv.get_or_insert_with(ffmpeg::frame::Video::empty);
            self.scaler
                .as_mut()
                .unwrap()
                .run(f, yuv)
                .map_err(|e| tr!("error-color", error = e.to_string()))?;
            &*yuv
        };

        let (width, height) = (source.width() as usize, source.height() as usize);
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        Ok(Frame {
            width,
            height,
            y: copy_plane(source, 0, width, height),
            u: copy_plane(source, 1, cw, ch),
            v: copy_plane(source, 2, cw, ch),
            time,
            full_range,
            bt709,
        })
    }
}

/// NV12 (Y plane + interleaved UV) to the planar `Frame`.
fn nv12_to_frame(f: &ffmpeg::frame::Video, time: f64, full_range: bool, bt709: bool) -> Frame {
    let (width, height) = (f.width() as usize, f.height() as usize);
    let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
    let (stride, data) = (f.stride(1), f.data(1));
    let mut u = vec![0u8; cw * ch];
    let mut v = vec![0u8; cw * ch];
    for (row, (ur, vr)) in u.chunks_exact_mut(cw).zip(v.chunks_exact_mut(cw)).enumerate() {
        let src = &data[row * stride..row * stride + cw * 2];
        for ((pair, uo), vo) in src.chunks_exact(2).zip(ur.iter_mut()).zip(vr.iter_mut()) {
            *uo = pair[0];
            *vo = pair[1];
        }
    }
    Frame { width, height, y: copy_plane(f, 0, width, height), u, v, time, full_range, bt709 }
}

/// Copies a plane, removing any padding at the end of each row (stride).
fn copy_plane(f: &ffmpeg::frame::Video, plane: usize, width: usize, height: usize) -> Vec<u8> {
    let stride = f.stride(plane);
    let data = f.data(plane);
    let mut out = Vec::with_capacity(width * height);
    for y in 0..height {
        out.extend_from_slice(&data[y * stride..y * stride + width]);
    }
    out
}

/// Errors made on purpose, to test what happens when a decoder stops.
#[cfg(test)]
pub mod faults {
    use std::sync::Mutex;

    /// Stream, time from which it fails, how many times.
    static FAULTS: Mutex<Vec<(usize, f64, u32)>> = Mutex::new(Vec::new());

    pub fn set(faults: &[(usize, f64, u32)]) {
        *FAULTS.lock().unwrap() = faults.to_vec();
    }

    pub fn hit(stream: usize, time: f64) -> bool {
        let mut faults = FAULTS.lock().unwrap();
        let found = faults.iter_mut().find(|(s, at, left)| *s == stream && time >= *at && *left > 0);
        found.map(|f| f.2 -= 1).is_some()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// With a decoder that stops, the frames must be the same as without: none missing, none twice.
    /// `GYREX_VIDEO=… cargo test --release steady_reader -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn steady_reader() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        let read = |faults: &[(usize, f64, u32)]| -> Result<Vec<(f64, u64)>, String> {
            faults::set(faults);
            let mut reader = SteadyReader::open(&path, 3.0)?;
            let mut frames = Vec::new();
            while let Some(f) = reader.next_blocking()? {
                if f.time >= 6.0 {
                    break;
                }
                let sum = f.y.iter().step_by(97).fold(0u64, |s, v| s.wrapping_mul(31).wrapping_add(u64::from(*v)));
                frames.push((f.time, sum));
            }
            Ok(frames)
        };
        let expected = read(&[]).unwrap();
        println!("{} frames", expected.len());
        assert!(expected.len() >= 74);
        // now and then, in one stream; also right at the start
        assert!(read(&[(0, 4.0, 1), (0, 5.1, 1)]).unwrap() == expected, "scattered interruptions");
        assert!(read(&[(0, 3.0, 1)]).unwrap() == expected, "interruption at the start");
        // twice in the same place: goes on with the CPU
        assert!(read(&[(0, 4.5, 2)]).unwrap() == expected, "on the CPU");
        // always: an error, not a short video
        let error = read(&[(0, 4.5, 100)]).unwrap_err();
        println!("{error}");
        faults::set(&[]);
    }

    /// Measures decoding speed on a real file (given by GYREX_VIDEO).
    /// `GYREX_VIDEO=/path/file.insv cargo test --release decoding_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn decoding_speed() {
        init().unwrap();
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let reader = VideoReader::open(Path::new(&path), 0.0, || {}).unwrap();
        let start = std::time::Instant::now();
        let mut n = 0;
        let mut last = 0.0;
        while n < 300 {
            let Some(f) = reader.next_blocking() else { break };
            last = f.time;
            n += 1;
        }
        let s = start.elapsed().as_secs_f64();
        println!("{n} frames (up to {last:.2} s of video) in {s:.2} s = {:.1} fps", n as f64 / s);
    }

    /// Seeking must reach the right frame in little time.
    #[test]
    #[ignore]
    fn seek() {
        init().unwrap();
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        for from in [60.0, 120.5] {
            let start = std::time::Instant::now();
            let reader = VideoReader::open(Path::new(&path), from, || {}).unwrap();
            let f = reader.next_blocking().unwrap();
            println!("jump to {from} s: first frame at {:.3} s, in {:.0} ms", f.time, start.elapsed().as_secs_f64() * 1000.0);
            assert!((f.time - from).abs() < 1.0 / 30.0);
        }
    }

    /// Jumps like the player: the old reader closed, then the new one. Prints how long closing takes.
    /// `GYREX_VIDEO=… cargo test --release close_before_jump -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn close_before_jump() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        let mut reader = VideoReader::open(&path, 0.0, || {}).unwrap();
        for from in [3.5, 12.0, 7.7, 20.0, 1.0, 15.0] {
            let first = reader.next_blocking().unwrap();
            thread::sleep(std::time::Duration::from_millis(300));
            let start = std::time::Instant::now();
            reader.close();
            let closed = start.elapsed().as_secs_f64() * 1000.0;
            assert!(matches!(reader.next(), Next::End) && !reader.failed());
            reader = VideoReader::open(&path, from, || {}).unwrap();
            println!("from {:.2} s: closed in {closed:.0} ms", first.time);
        }
    }

    fn env_path(name: &str) -> PathBuf {
        PathBuf::from(std::env::var(name).unwrap_or_else(|_| panic!("missing {name}")))
    }

    /// Saves a frame, reduced 4× and converted to RGB, as a PNG (`GYREX_OUT` = folder).
    fn save_png(f: &Frame, name: &str) {
        let Ok(dir) = std::env::var("GYREX_OUT") else { return };
        let (w, h) = (f.width / 4, f.height / 4);
        let mut img = image::RgbImage::new(w as u32, h as u32);
        for y in 0..h {
            for x in 0..w {
                let (sx, sy) = (x * 4, y * 4);
                let l = f.y[sy * f.width + sx] as f32;
                let ci = (sy / 2) * f.chroma_width() + sx / 2;
                let (u, v) = (f.u[ci] as f32 - 128.0, f.v[ci] as f32 - 128.0);
                let c = |x: f32| x.clamp(0.0, 255.0) as u8;
                img.put_pixel(x as u32, y as u32, image::Rgb([c(l + 1.402 * v), c(l - 0.344 * u - 0.714 * v), c(l + 1.772 * u)]));
            }
        }
        img.save(Path::new(&dir).join(name)).unwrap();
    }

    /// Checks one layout: size, frame times, seeking, keyframe reader.
    /// `GYREX_VIDEO=… GYREX_SIZE=5760x2880 cargo test --release layout -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn layout() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        let size = std::env::var("GYREX_SIZE").expect("missing GYREX_SIZE");
        let (w, h) = size.split_once('x').unwrap();
        let (w, h): (usize, usize) = (w.parse().unwrap(), h.parse().unwrap());
        let reader = VideoReader::open(&path, 0.0, || {}).unwrap();
        let mut prev: Option<f64> = None;
        let mut period = 0.0;
        for i in 0..30 {
            let f = reader.next_blocking().unwrap();
            assert_eq!((f.width, f.height), (w, h));
            if i == 5 {
                save_png(&f, &format!("{}_video.png", std::env::var("GYREX_TAG").unwrap_or_default()));
            }
            if let Some(p) = prev {
                period = f.time - p;
                assert!(period > 0.02 && period < 0.05, "time between frames: {period}");
            }
            prev = Some(f.time);
        }
        println!("{w}x{h}, period {period:.4} s, duration {:?}", reader.duration);
        for from in [10.0, 12.34] {
            let reader = VideoReader::open(&path, from, || {}).unwrap();
            let f = reader.next_blocking().unwrap();
            println!("jump to {from}: first frame at {:.3}", f.time);
            assert!((f.time - from).abs() <= period, "jump out of place");
            assert_eq!((f.width, f.height), (w, h));
        }
        let mut keys = KeyframeReader::open(&path).unwrap();
        for t in [0.0, 10.0, 17.3] {
            let f = keys.keyframe(t).unwrap().unwrap();
            println!("keyframe for {t}: at {:.3}", f.time);
            assert_eq!((f.width, f.height), (w, h));
            assert!(f.time <= t + period && t - f.time < 2.0);
            if t == 10.0 {
                save_png(&f, &format!("{}_key.png", std::env::var("GYREX_TAG").unwrap_or_default()));
            }
        }
    }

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
            assert!(!cpu.hardware);
            println!("hardware = {}", hw.hardware);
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

    /// Time per composed keyframe, CPU vs hardware.
    /// `GYREX_VIDEO=… cargo test --release keyframe_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn keyframe_speed() {
        init().unwrap();
        let path = env_path("GYREX_VIDEO");
        for hw in [false, true] {
            let mut keys = KeyframeReader::open_with(&path, if hw { Hardware::ToMemory } else { Hardware::Never }).unwrap();
            keys.keyframe(0.0).unwrap().unwrap(); // warm-up
            let times = [1.0, 3.5, 6.0, 8.5, 11.0, 13.5, 16.0, 18.5, 21.0, 2.0];
            let start = std::time::Instant::now();
            for t in times {
                keys.keyframe(t).unwrap().unwrap();
            }
            println!("hw={hw}: {:.0} ms per keyframe", start.elapsed().as_secs_f64() * 1000.0 / times.len() as f64);
        }
    }

    /// Pairing by time must drop frames of the source that is ahead.
    #[test]
    fn compose_pairs_and_sizes() {
        let mk = |w: usize, t: f64, val: u8| Frame {
            width: w,
            height: 2,
            y: vec![val; w * 2],
            u: vec![val; w.div_ceil(2)],
            v: vec![val; w.div_ceil(2)],
            time: t,
            full_range: true,
            bt709: false,
        };
        let f = compose(mk(4, 1.0, 1), mk(4, 1.0, 2)).unwrap();
        assert_eq!((f.width, f.height), (8, 2));
        assert_eq!(&f.y[..8], &[1, 1, 1, 1, 2, 2, 2, 2]);
        assert_eq!(&f.u[..4], &[1, 1, 2, 2]);
        let (ls, lr) = mpsc::sync_channel(8);
        let (rs, rr) = mpsc::sync_channel(8);
        let (os, or) = mpsc::sync_channel(8);
        for t in [0.0, 1.0, 2.0] {
            ls.send(mk(4, t, 1)).unwrap();
        }
        for t in [1.0, 2.0] {
            rs.send(mk(4, t, 2)).unwrap();
        }
        drop((ls, rs));
        compose_loop(lr, rr, 0.5, os, || {});
        let times: Vec<f64> = or.iter().map(|f| f.time).collect();
        assert_eq!(times, vec![1.0, 2.0]);
    }
}
