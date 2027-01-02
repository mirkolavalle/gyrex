//! The video track of an exported file: the drawn frames compressed in H.264 or H.265 by the
//! processor (x264/x265) or by the graphics card (VAAPI or NVENC), behind one type.

use std::sync::{Arc, OnceLock};

use ffmpeg::format::Pixel;
use ffmpeg::format::context::Output;
use ffmpeg_next as ffmpeg;

use crate::export::{Codec, Engine, Job, SPHERICAL_SIZE};
use crate::gpu::render::YuvImage;
use crate::media::hwdecode::{self, Api, DecodeOn};
use crate::media::stuck::{self, Watch};
use crate::tr;

/// x264/x265 speed preset: "fast" is about twice as fast as "medium" for files ~10% larger
/// at the same quality.
const PRESET: &str = "fast";
/// NVENC preset, from p1 (fastest) to p7 (best).
const NVENC_PRESET: &str = "p5";

/// The encoder and its stream in the output file.
pub struct VideoEncoder {
    encoder: ffmpeg::encoder::Video,
    feed: Feed,
    /// Stream in the output file.
    stream: usize,
    /// Time base of the frame numbers: one frame.
    base: ffmpeg::Rational,
    /// Since when it has been waiting for the graphics card.
    watch: Arc<Watch>,
    /// The last field: closed after the encoder, for that takes the card too.
    _closed: Closed,
}

/// Ends the watch when it is dropped.
struct Closed(Arc<Watch>);

impl Drop for Closed {
    fn drop(&mut self) {
        self.0.end();
    }
}

impl Drop for VideoEncoder {
    fn drop(&mut self) {
        if self.on_card() {
            self.watch.start();
        }
    }
}

/// How the encoder wants its frames.
enum Feed {
    /// In the computer's memory, always the same frame.
    Cpu(ffmpeg::frame::Video),
    /// On the card, in a frame of its pool.
    Vaapi(GpuUpload),
    /// In the computer's memory: NVENC copies the frames to the card by itself.
    Nvenc,
}

impl VideoEncoder {
    /// Opens the encoder chosen in `job` and adds its stream to `output`. `watch` says how long the
    /// graphics card takes to answer: only its calls, not the processor's nor the writing of the file.
    pub fn open(job: &Job, rate: ffmpeg::Rational, output: &mut Output, watch: &Arc<Watch>) -> Result<Self, String> {
        match job.engine {
            Engine::Gpu if stuck::is_stuck(DecodeOn::Chosen) => Err(tr!("error-export-gpu-stuck")),
            Engine::Gpu => watch.during(|| Self::open_now(job, rate, output, watch)),
            Engine::Cpu => Self::open_now(job, rate, output, watch),
        }
    }

    fn open_now(job: &Job, rate: ffmpeg::Rational, output: &mut Output, watch: &Arc<Watch>) -> Result<Self, String> {
        let gpu = match job.engine {
            Engine::Gpu => Some(gpu_encoding().ok_or_else(|| tr!("error-gpu-encoding-unavailable"))?),
            Engine::Cpu => None,
        };
        let name = codec_name(job.codec, gpu);
        let codec = ffmpeg::encoder::find_by_name(name).ok_or_else(|| tr!("error-export-encoder-missing", name = name))?;
        let mut enc =
            ffmpeg::codec::context::Context::new_with_codec(codec).encoder().video().map_err(|e| tr!("error-export-encoder", error = e.to_string()))?;
        let feed = prepare_feed(&mut enc, gpu, job.size)?;
        let base = ffmpeg::Rational::new(rate.denominator(), rate.numerator());
        enc.set_time_base(base);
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
        let encoder = enc.open_as_with(codec, options(job, gpu)).map_err(|e| match gpu {
            // not every card goes beyond 8K
            Some(_) if job.size[0] > SPHERICAL_SIZE[0] => {
                tr!("error-export-gpu-size", width = job.size[0], height = job.size[1], error = e.to_string())
            }
            Some(_) => encoding_error(true, e),
            None => tr!("error-export-encoder-open", error = e.to_string()),
        })?;

        let mut stream = output.add_stream(codec).map_err(|e| tr!("error-export-video-stream-create", error = e.to_string()))?;
        stream.set_parameters(&encoder);
        stream.set_time_base(base);
        let stream = stream.index();
        Ok(Self { encoder, feed, stream, base, watch: Arc::clone(watch), _closed: Closed(Arc::clone(watch)) })
    }

    /// Encodes frame number `index` and writes what is ready. The header of `output` must
    /// have been written.
    pub fn send(&mut self, image: &YuvImage, index: i64, output: &mut Output) -> Result<(), String> {
        let sent = match &mut self.feed {
            Feed::Cpu(yuv) => {
                fill_frame(yuv, image);
                yuv.set_pts(Some(index));
                self.encoder.send_frame(yuv)
            }
            Feed::Vaapi(upload) => self.watch.during(|| {
                #[cfg(test)]
                block(index, self.base);
                let frame = upload.upload(image, index).map_err(|e| encoding_error(true, e))?;
                Ok::<_, String>(self.encoder.send_frame(&frame))
            })?,
            Feed::Nvenc => {
                // a new one each time: the encoder may still hold the one before
                let mut nv12 = ffmpeg::frame::Video::new(Pixel::NV12, image.width, image.height);
                fill_nv12(&mut nv12, image);
                nv12.set_pts(Some(index));
                self.watch.during(|| {
                    #[cfg(test)]
                    block(index, self.base);
                    self.encoder.send_frame(&nv12)
                })
            }
        };
        sent.map_err(|e| self.error(e))?;
        self.write_ready(output)
    }

    /// Writes the frames the encoder still holds.
    pub fn finish(&mut self, output: &mut Output) -> Result<(), String> {
        self.call(|encoder| encoder.send_eof()).map_err(|e| self.error(e))?;
        self.write_ready(output)
    }

    /// Writes the packets the encoder has ready.
    fn write_ready(&mut self, output: &mut Output) -> Result<(), String> {
        // chosen by the file when its header is written
        let file_base = output.stream(self.stream).ok_or_else(|| tr!("error-export-video-stream-missing"))?.time_base();
        let mut packet = ffmpeg::Packet::empty();
        loop {
            match self.call(|encoder| encoder.receive_packet(&mut packet)) {
                Ok(()) => {
                    packet.set_stream(self.stream);
                    // the encoders do not all tell: without it the file would end where the last frame begins
                    packet.set_duration(1);
                    packet.rescale_ts(self.base, file_base);
                    packet.write_interleaved(output).map_err(|e| tr!("error-export-video-write", error = e.to_string()))?;
                }
                Err(ffmpeg::Error::Other { errno }) if errno == ffmpeg::error::EAGAIN => return Ok(()),
                Err(ffmpeg::Error::Eof) => return Ok(()),
                Err(e) => return Err(self.error(e)),
            }
        }
    }

    /// Calls the encoder, watching it if it is the graphics card.
    fn call<T>(&mut self, call: impl FnOnce(&mut ffmpeg::encoder::Video) -> T) -> T {
        if self.on_card() { self.watch.during(|| call(&mut self.encoder)) } else { call(&mut self.encoder) }
    }

    fn on_card(&self) -> bool {
        !matches!(self.feed, Feed::Cpu(_))
    }

    fn error(&self, e: ffmpeg::Error) -> String {
        encoding_error(self.on_card(), e)
    }
}

/// Name of the encoder in ffmpeg.
fn codec_name(codec: Codec, gpu: Option<Api>) -> &'static str {
    match (codec, gpu) {
        (Codec::H264, None) => "libx264",
        (Codec::H265, None) => "libx265",
        (Codec::H264, Some(Api::Vaapi)) => "h264_vaapi",
        (Codec::H265, Some(Api::Vaapi)) => "hevc_vaapi",
        (Codec::H264, Some(Api::Nvidia)) => "h264_nvenc",
        (Codec::H265, Some(Api::Nvidia)) => "hevc_nvenc",
    }
}

/// Sets size and pixel format of the encoder and prepares what will hand it the frames.
fn prepare_feed(enc: &mut ffmpeg::encoder::video::Video, gpu: Option<Api>, size: [u32; 2]) -> Result<Feed, String> {
    let [w, h] = size;
    enc.set_width(w);
    enc.set_height(h);
    Ok(match gpu {
        None => {
            enc.set_format(Pixel::YUV420P);
            Feed::Cpu(ffmpeg::frame::Video::new(Pixel::YUV420P, w, h))
        }
        Some(Api::Nvidia) => {
            enc.set_format(Pixel::NV12);
            Feed::Nvenc
        }
        Some(Api::Vaapi) => {
            enc.set_format(Pixel::VAAPI);
            let hw = HwContext::new(size).map_err(|e| encoding_error(true, e))?;
            // SAFETY: the encoder context is valid and not yet opened; it takes its own
            // reference to the frames context.
            unsafe {
                let r = ffmpeg::ffi::av_buffer_ref(hw.frames);
                if r.is_null() {
                    return Err(tr!("error-gpu-memory"));
                }
                (*enc.as_mut_ptr()).hw_frames_ctx = r;
            }
            Feed::Vaapi(GpuUpload { hw, nv12: ffmpeg::frame::Video::new(Pixel::NV12, w, h) })
        }
    })
}

/// Quality and speed, which every encoder calls its own way.
fn options(job: &Job, gpu: Option<Api>) -> ffmpeg::Dictionary<'static> {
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
    options
}

/// Text for an error of the encoder. With the graphics card (some now and then hang and are reset
/// by the system) it says what to do: try again, or use the processor.
pub fn encoding_error(gpu: bool, e: impl ToString) -> String {
    let error = e.to_string();
    if gpu { tr!("error-export-gpu-encode", error = error) } else { tr!("error-export-encode", error = error) }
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

/// Copies the rendered planes into a frame of ffmpeg (which has its own row strides).
pub(super) fn fill_frame(frame: &mut ffmpeg::frame::Video, image: &YuvImage) {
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

/// Stops for good at the second of the exported file asked for by a test.
#[cfg(test)]
fn block(index: i64, frame: ffmpeg::Rational) {
    crate::media::video::faults::block(FAULTY_ENCODER, index as f64 * f64::from(frame));
}

/// In place of the stream, for a fault of the encoder in the tests.
#[cfg(test)]
pub const FAULTY_ENCODER: usize = usize::MAX;

#[cfg(test)]
mod test {
    use super::*;
    use crate::export::{Format, Framing, Quality};
    use crate::insta360::stabilization::Mode;

    /// The last frame lasts as long as the others: if the file ended one frame early, players would
    /// not show it.
    #[test]
    fn last_frame_is_shown() {
        const FRAMES: i64 = 10;
        crate::media::video::init().unwrap();
        let [width, height] = [320, 240];
        for (codec, rate) in [(Codec::H264, (30000, 1001)), (Codec::H265, (25, 1))] {
            let name = codec_name(codec, None);
            if ffmpeg::encoder::find_by_name(name).is_none() {
                eprintln!("no {name} here: not tested");
                continue;
            }
            let path = std::env::temp_dir().join(format!("gyrex_{name}_{}.mp4", std::process::id()));
            let job = Job {
                video: Default::default(),
                spans: Vec::new(),
                format: Format::Flat,
                size: [width, height],
                framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 90.0 },
                keyframes: None,
                codec,
                quality: Quality::Medium,
                engine: Engine::Cpu,
                stabilization: Mode::Off,
                rolling_shutter: false,
                dynamic_seam: false,
                color: Default::default(),
                output: path.clone(),
                light: false,
                speeds: Default::default(),
            };
            let rate = ffmpeg::Rational::new(rate.0, rate.1);
            let mut output = ffmpeg::format::output(&path).unwrap();
            let mut video = VideoEncoder::open(&job, rate, &mut output, &Default::default()).unwrap();
            output.write_header().unwrap();
            let chroma = vec![128; (width * height / 4) as usize];
            for n in 0..FRAMES {
                let y = vec![16 + 20 * n as u8; (width * height) as usize];
                video.send(&YuvImage { width, height, y, u: chroma.clone(), v: chroma.clone() }, n, &mut output).unwrap();
            }
            video.finish(&mut output).unwrap();
            output.write_trailer().unwrap();
            drop(output);

            let mut input = ffmpeg::format::input(&path).unwrap();
            let stream = input.stream(0).unwrap();
            let lasts = stream.duration() as f64 * f64::from(stream.time_base());
            let mut decoder = ffmpeg::codec::context::Context::from_parameters(stream.parameters()).unwrap().decoder().video().unwrap();
            let mut frame = ffmpeg::frame::Video::empty();
            let mut shown = 0;
            for (_, packet) in input.packets() {
                decoder.send_packet(&packet).unwrap();
                while decoder.receive_frame(&mut frame).is_ok() {
                    shown += 1;
                }
            }
            decoder.send_eof().unwrap();
            while decoder.receive_frame(&mut frame).is_ok() {
                shown += 1;
            }
            std::fs::remove_file(&path).unwrap();
            let expected = FRAMES as f64 / f64::from(rate);
            assert!((lasts - expected).abs() < 0.001, "{name}: {lasts} s instead of {expected}");
            assert_eq!(shown, FRAMES, "{name}");
        }
    }
}
