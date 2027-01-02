//! Export: the choices (`Format`, `Aspect`, `Codec`, `Quality`, `Engine`, `Framing`, `Job`),
//! the Export window (`window`, `settings`, `footer`, `preview`), the export itself (`job`, `pipeline`,
//! `video_encoder`, `audio`, `audio_encoder`), that of all the videos (`batch`, `batch_window`) and the spherical metadata.

use std::path::{Path, PathBuf};

use crate::gpu::view360::View;
use crate::insta360::stabilization::Mode;
use crate::marks::Range;
use crate::reframe::Keyframes;
use crate::reframe::speed::Speeds;
use crate::tr;

mod audio;
mod audio_encoder;
mod batch;
mod batch_window;
mod footer;
mod job;
mod light;
mod pipeline;
mod preview;
mod settings;
pub mod spherical;
mod video_encoder;
mod window;

pub use batch_window::BatchWindow;
pub use window::ExportWindow;
#[cfg(test)]
pub use job::{Exporter, Outcome};

/// Output kind.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format {
    /// Equirectangular 2:1 with spherical metadata: navigable 360 video.
    Spherical,
    /// Normal 16:9 video with a fixed framing.
    Flat,
}

/// Shape of the flat video.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Aspect {
    /// 16:9 horizontal: YouTube, TV, editing.
    Landscape,
    /// 9:16 vertical: Reels, Stories, TikTok, Shorts.
    Portrait,
    /// 4:5 vertical: Instagram feed posts.
    Feed,
    /// 1:1.
    Square,
}

impl Aspect {
    pub const ALL: [Aspect; 4] = [Aspect::Landscape, Aspect::Portrait, Aspect::Feed, Aspect::Square];

    pub fn label(self) -> &'static str {
        match self {
            Aspect::Landscape => "16:9",
            Aspect::Portrait => "9:16",
            Aspect::Feed => "4:5",
            Aspect::Square => "1:1",
        }
    }

    /// Label in the player's Formato menu.
    pub fn menu_label(self) -> String {
        match self {
            Aspect::Portrait => tr!("aspect-portrait-menu"),
            Aspect::Feed => tr!("aspect-feed-menu"),
            Aspect::Landscape | Aspect::Square => self.label().into(),
        }
    }

    pub fn hint(self) -> String {
        match self {
            Aspect::Landscape => tr!("aspect-landscape-hint"),
            Aspect::Portrait => tr!("aspect-portrait-hint"),
            Aspect::Feed => tr!("aspect-feed-hint"),
            Aspect::Square => tr!("aspect-square-hint"),
        }
    }

    /// Width / height.
    pub fn ratio(self) -> f32 {
        let [w, h] = self.pixels(false);
        w as f32 / h as f32
    }

    /// Size in pixels, Full HD or 4K (the short side is 1080 or 2160).
    pub fn pixels(self, uhd: bool) -> [u32; 2] {
        let k = if uhd { 2 } else { 1 };
        let [w, h] = match self {
            Aspect::Landscape => [1920, 1080],
            Aspect::Portrait => [1080, 1920],
            Aspect::Feed => [1080, 1350],
            Aspect::Square => [1080, 1080],
        };
        [w * k, h * k]
    }
}

/// How much of the 16:9 frame's width the narrower shapes keep: visible width (tangent plane)
/// = 16:9 width × (aspect / (16/9))^WIDTH_EXPONENT. 0 = same width (all the panorama, very wide
/// above and below), 0.5 = same area as the 16:9 frame (9:16 keeps 56% of the width,
/// too cut at the sides), 1 = plain crop at the sides (32%). 0.25: 9:16 keeps 75%
/// of the width, 4:5 82%, 1:1 87% (chosen by eye in the player).
pub const WIDTH_EXPONENT: f32 = 0.25;

/// Tangent per pixel of a flat output of `size` pixels. `fov` is the zoom as in the player
/// (horizontal field of a 16:9 frame); narrower shapes show a bit less at the sides and more
/// above and below (`WIDTH_EXPONENT`).
pub fn flat_tpp(fov_degrees: f32, size: [u32; 2]) -> f32 {
    flat_tpp_f(fov_degrees, size[0] as f32, size[1] as f32)
}

/// `flat_tpp` for a size that is not a whole number of pixels (the player's rectangle).
pub fn flat_tpp_f(fov_degrees: f32, width_px: f32, height_px: f32) -> f32 {
    let width = 2.0 * crate::gpu::projection::half_width(fov_degrees);
    let aspect = width_px / height_px;
    width * (aspect * 9.0 / 16.0).powf(WIDTH_EXPONENT) / width_px
}

/// Smallest size of the framing preview in the Export window (points); enlarging the
/// window enlarges the preview.
const PREVIEW_BOX: f32 = 300.0;
/// Width of the settings column of the Export window (points).
const SETTINGS_WIDTH: f32 = 520.0;

/// Size of the 360 video in 4K.
pub const SPHERICAL_SIZE: [u32; 2] = [3840, 1920];
/// The H.264 encoders of the graphics cards stop at this width; those of H.265 go on.
const WIDEST_GPU_H264: u32 = 4096;

/// Size of the 360 video made from one of `video` pixels: as large (`original`) or 4K, never larger.
pub fn spherical_size(original: bool, [_, height]: [u32; 2]) -> [u32; 2] {
    let height = if original { height } else { height.min(SPHERICAL_SIZE[1]) };
    [2 * height, height]
}

/// Whether a video this large needs H.265 to be encoded by `engine`.
pub fn needs_h265(engine: Engine, [width, _]: [u32; 2]) -> bool {
    engine == Engine::Gpu && width > WIDEST_GPU_H264
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Codec {
    H264,
    H265,
}

/// Where the video is encoded.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Engine {
    /// x264/x265 on the processor: slower, best compression (default).
    #[default]
    Cpu,
    /// VAAPI or NVENC on the graphics card: much faster, somewhat larger files.
    Gpu,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Quality {
    /// CRF 18: large files.
    High,
    /// CRF 23.
    Medium,
}

impl Quality {
    pub fn crf(self) -> u8 {
        match self {
            Quality::High => 18,
            Quality::Medium => 23,
        }
    }

    /// Constant QP for the encoders of the graphics cards (no CRF there).
    pub fn qp(self) -> u8 {
        match self {
            Quality::High => 20,
            Quality::Medium => 25,
        }
    }
}

/// Fixed framing of the flat video, in degrees (as `View`); of the 360 one only the yaw, its center.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Framing {
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub fov: f32,
}

impl Framing {
    /// Of a 360 video that opens towards `yaw`.
    pub fn center(yaw: f32) -> Self {
        Self { yaw, pitch: 0.0, roll: 0.0, fov: 100.0 }
    }
}

impl From<&View> for Framing {
    fn from(v: &View) -> Self {
        Self { yaw: v.yaw, pitch: v.pitch, roll: v.roll, fov: v.fov }
    }
}

/// What the window was opened with: the video and the player's current state.
pub struct Source<'a> {
    pub video: &'a Path,
    /// Pixels, with the two lenses side by side.
    pub size: [u32; 2],
    pub duration: f64,
    /// The ranges marked on it.
    pub ranges: Vec<Range>,
    pub view: &'a View,
    /// Shape chosen in the player (`None` = free).
    pub view_aspect: Option<Aspect>,
    pub stabilization: Mode,
    pub has_gyro: bool,
    pub rolling_shutter: bool,
    /// The file tells what is needed to correct the rolling shutter.
    pub has_readout: bool,
    /// The video's keyframes (a copy: the window decides whether the export follows them).
    pub keyframes: Keyframes,
    /// Its speed changes.
    pub speeds: Speeds,
}

/// What the window is opened to export; it can be changed there.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum What {
    /// The marked ranges or, without any, the whole video.
    Video,
    /// Only the range with this number.
    Range(usize),
}

/// Everything needed to export one file, independent of the window (runs in a thread).
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub video: PathBuf,
    /// Seconds from and to; if there are several, one after the other in the same file.
    pub spans: Vec<(f64, f64)>,
    /// The speed changes to apply; none if they do not touch the spans, so that the sound stays the original.
    pub speeds: Speeds,
    pub format: Format,
    /// Output size in pixels.
    pub size: [u32; 2],
    /// Fixed framing of the flat video (used when `keyframes` is `None`), or center of the 360 one.
    pub framing: Framing,
    /// Flat video that follows these keyframes (snapshot taken when the export starts).
    pub keyframes: Option<Keyframes>,
    pub codec: Codec,
    pub quality: Quality,
    pub engine: Engine,
    pub stabilization: Mode,
    /// With the stabilization, also correct the rolling shutter.
    pub rolling_shutter: bool,
    pub dynamic_seam: bool,
    pub color: crate::color::ColorAdjust,
    pub output: PathBuf,
    /// Also its light copy, made from the same frames (360 only).
    pub light: bool,
}

impl Job {
    /// Framing of the flat video at `time` (seconds from the start of the video): the
    /// keyframes' if the job follows them, otherwise the fixed one.
    pub fn framing_at(&self, time: f64) -> Framing {
        match self.keyframes.as_ref().and_then(|k| k.framing_at(time)) {
            Some(f) => Framing { yaw: f.yaw, pitch: f.pitch, roll: f.roll, fov: f.fov },
            None => self.framing,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui_wgpu::wgpu;
    use ffmpeg::format::Pixel;
    use ffmpeg::software::scaling::{Context as Scaler, Flags};
    use ffmpeg_next as ffmpeg;

    use crate::insta360::lenses::Lenses;
    use crate::gpu::intake::Input;
    use crate::gpu::render::{Params, Projection, Renderer, YuvImage};
    use crate::insta360::seam::{SECTORS, SeamTracker, Shift};
    use crate::insta360::stabilization::{Correction, Stabilizer};
    use crate::insta360::trailer::Trailer;
    use crate::media::video::StillReader;

    /// Draws three frames of `job` (start, middle, end; the keyframes there) as they will be
    /// exported and saves them as PNG next to the output: `NAME_prova1.png`…
    fn save_test_frames(job: &Job, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Vec<PathBuf>, String> {
        let trailer = Trailer::read(&job.video).unwrap_or(None);
        let stabilizer = trailer.as_ref().and_then(Stabilizer::from_trailer);
        let mut reader = StillReader::open(&job.video)?;
        let (a, b) = job.spans[0];
        let stem = job.output.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "export".into());
        let mut renderer: Option<Renderer> = None;
        let mut saved = Vec::new();
        for (k, t) in [a, (a + b) / 2.0, (b - 0.5).max(a)].into_iter().enumerate() {
            let Some(frame) = reader.keyframe(t)? else {
                continue;
            };
            let lenses = Lenses::from_trailer(trailer.as_ref(), frame.width as f32, frame.height as f32);
            let renderer = renderer.get_or_insert_with(|| Renderer::new(device, queue, job.size, lenses));
            let correction = stabilizer.as_ref().map_or(Correction::NONE, |s| s.correction(frame.time, job.stabilization, job.rolling_shutter));
            let seam_shifts = if job.dynamic_seam {
                let mut tracker = SeamTracker::new(lenses, frame.width, frame.height);
                tracker.update(&frame.y);
                tracker.shifts()
            } else {
                [Shift::default(); SECTORS]
            };
            let params = match job.format {
                Format::Spherical => {
                    Params { projection: Projection::Equirectangular, yaw: 0.0, pitch: 0.0, roll: 0.0, correction, seam_shifts, color: job.color }
                }
                Format::Flat => Params {
                    projection: Projection::flat(job.framing.fov, job.size),
                    yaw: job.framing.yaw,
                    pitch: job.framing.pitch,
                    roll: job.framing.roll,
                    correction,
                    seam_shifts,
                    color: job.color,
                },
            };
            let image = renderer.render(&Input::Memory(std::sync::Arc::new(frame)), &params)?;
            let path = job.output.with_file_name(format!("{stem}_prova{}.png", k + 1));
            write_png(&image, &path)?;
            saved.push(path);
        }
        if saved.is_empty() {
            return Err("no frame read from the video".into());
        }
        Ok(saved)
    }

    /// Saves a YUV image as PNG (with ffmpeg: no extra libraries).
    fn write_png(image: &YuvImage, path: &Path) -> Result<(), String> {
        let (w, h) = (image.width, image.height);
        let mut yuv = ffmpeg::frame::Video::new(Pixel::YUV420P, w, h);
        for (plane, data, width) in [(0, &image.y, w as usize), (1, &image.u, w as usize / 2), (2, &image.v, w as usize / 2)] {
            let stride = yuv.stride(plane);
            let out = yuv.data_mut(plane);
            for (row, line) in data.chunks(width).enumerate() {
                out[row * stride..row * stride + width].copy_from_slice(line);
            }
        }
        let mut scaler = Scaler::get(Pixel::YUV420P, w, h, Pixel::RGB24, w, h, Flags::BILINEAR).map_err(|e| format!("PNG: {e}"))?;
        // the planes are BT.709, TV range (what the encoder will get); RGB is full range
        unsafe {
            ffmpeg::ffi::sws_setColorspaceDetails(
                scaler.as_mut_ptr(),
                ffmpeg::ffi::sws_getCoefficients(ffmpeg::ffi::SWS_CS_ITU709),
                0,
                ffmpeg::ffi::sws_getCoefficients(ffmpeg::ffi::SWS_CS_DEFAULT),
                1,
                0,
                1 << 16,
                1 << 16,
            );
        }
        let mut rgb = ffmpeg::frame::Video::empty();
        scaler.run(&yuv, &mut rgb).map_err(|e| format!("PNG: {e}"))?;

        let codec = ffmpeg::encoder::find(ffmpeg::codec::Id::PNG).ok_or("PNG: encoder not available")?;
        let mut encoder = ffmpeg::codec::context::Context::new_with_codec(codec).encoder().video().map_err(|e| format!("PNG: {e}"))?;
        encoder.set_width(w);
        encoder.set_height(h);
        encoder.set_format(Pixel::RGB24);
        encoder.set_time_base((1, 25));
        let mut encoder = encoder.open_as(codec).map_err(|e| format!("PNG: {e}"))?;
        encoder.send_frame(&rgb).map_err(|e| format!("PNG: {e}"))?;
        encoder.send_eof().map_err(|e| format!("PNG: {e}"))?;
        let mut packet = ffmpeg::Packet::empty();
        encoder.receive_packet(&mut packet).map_err(|e| format!("PNG: {e}"))?;
        std::fs::write(path, packet.data().unwrap_or_default()).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// GPU time per frame at different zooms (upload and readback included: compare with fov 100):
    /// `GYREX_VIDEO=… cargo test --release view_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn view_speed() {
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let (device, queue) = crate::gpu::direct::without_window();
        let trailer = Trailer::read(&video).unwrap_or(None);
        let frame = StillReader::open(&video).unwrap().keyframe(5.0).unwrap().unwrap();
        let lenses = Lenses::from_trailer(trailer.as_ref(), frame.width as f32, frame.height as f32);
        let size = [1600, 900];
        let input = Input::Memory(std::sync::Arc::new(frame));
        let mut renderer = Renderer::new(&device, &queue, size, lenses);
        for (fov, pitch) in [(100.0, 0.0), (100.0, 0.0), (180.0, 0.0), (250.0, -90.0), (330.0, -90.0), (330.0, 90.0), (420.0, -90.0)] {
            let params = Params {
                projection: Projection::flat(fov, size),
                yaw: 0.0,
                pitch,
                roll: 0.0,
                correction: Correction::NONE,
                seam_shifts: [Shift::default(); SECTORS],
                color: Default::default(),
            };
            let start = std::time::Instant::now();
            for _ in 0..20 {
                renderer.render(&input, &params).unwrap();
            }
            println!("fov {fov} pitch {pitch}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0 / 20.0);
        }
    }

    /// Frames per second when decoding and drawing together, at a normal zoom and as a planet:
    /// `GYREX_VIDEO=… cargo test --release playback_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn playback_speed() {
        use crate::media::video::{Next, VideoReader};
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let trailer = Trailer::read(&video).unwrap_or(None);
        let size = [1680, 944];
        for (fov, pitch) in [(100.0, 0.0), (330.0, -90.0)] {
            let reader = VideoReader::open(&video, 5.0, || ()).unwrap();
            let mut renderer = None;
            let (mut frames, mut slowest) = (0, 0.0f64);
            let mut start = std::time::Instant::now();
            while frames < 100 {
                let frame = match reader.next() {
                    Next::Ready(f) => f,
                    Next::Pending => {
                        std::thread::sleep(std::time::Duration::from_micros(200));
                        continue;
                    }
                    Next::End => break,
                };
                let r = renderer.get_or_insert_with(|| {
                    start = std::time::Instant::now();
                    let lenses = Lenses::from_trailer(trailer.as_ref(), frame.width as f32, frame.height as f32);
                    Renderer::new(&device, &queue, size, lenses)
                });
                let params = Params {
                    projection: Projection::flat(fov, size),
                    yaw: 0.0,
                    pitch,
                    roll: 0.0,
                    correction: Correction::NONE,
                    seam_shifts: [Shift::default(); SECTORS],
                    color: Default::default(),
                };
                let one = std::time::Instant::now();
                r.render(&Input::Memory(std::sync::Arc::new(frame)), &params).unwrap();
                if frames > 5 {
                    slowest = slowest.max(one.elapsed().as_secs_f64() * 1000.0);
                }
                frames += 1;
            }
            println!("fov {fov}: {:.1} fps, slowest draw {slowest:.0} ms", frames as f64 / start.elapsed().as_secs_f64());
        }
    }

    /// Renders test frames of a real video on the GPU, without the window:
    /// `GYREX_VIDEO=/path/VID.insv GYREX_OUT=/dir cargo test render_test_frames -- --ignored`
    #[test]
    #[ignore]
    fn render_test_frames() {
        let video = PathBuf::from(std::env::var("GYREX_VIDEO").expect("GYREX_VIDEO"));
        let out = PathBuf::from(std::env::var("GYREX_OUT").expect("GYREX_OUT"));
        crate::media::video::init().unwrap();
        let (device, queue) = crate::gpu::direct::without_window();
        let stem = video.file_stem().unwrap().to_string_lossy().into_owned();
        // optional span "a,b" in seconds (default 10–30)
        let span = std::env::var("GYREX_SPAN").ok().and_then(|s| {
            let (a, b) = s.split_once(',')?;
            Some((a.trim().parse().ok()?, b.trim().parse().ok()?))
        });
        // optional colour adjustments "saturation,contrast,shadows" (-1..1)
        let color = std::env::var("GYREX_COLOR").map_or(Default::default(), |s| {
            let v: Vec<f32> = s.split(',').map(|x| x.trim().parse().unwrap()).collect();
            crate::color::ColorAdjust { saturation: v[0], contrast: v[1], shadows: v[2] }
        });
        // optional framings "yaw,pitch,fov;…" of the flat video, instead of the usual formats
        let framings: Vec<_> = std::env::var("GYREX_FRAMINGS").map_or(Vec::new(), |s| {
            s.split(';')
                .map(|f| {
                    let v: Vec<f32> = f.split(',').map(|x| x.trim().parse().unwrap()).collect();
                    (format!("y{}p{}f{}", v[0], v[1], v[2]), Framing { yaw: v[0], pitch: v[1], roll: 0.0, fov: v[2] })
                })
                .collect()
        });
        // `GYREX_PORTRAIT=1`: those framings in 9:16
        let shape = if std::env::var_os("GYREX_PORTRAIT").is_some() { Aspect::Portrait } else { Aspect::Landscape };
        let usual = [
            ("360", Format::Spherical, SPHERICAL_SIZE, Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 }),
            ("flat", Format::Flat, Aspect::Landscape.pixels(false), Framing { yaw: 0.0, pitch: -10.0, roll: 0.0, fov: 100.0 }),
            ("9x16", Format::Flat, Aspect::Portrait.pixels(false), Framing { yaw: 0.0, pitch: -10.0, roll: 0.0, fov: 100.0 }),
        ];
        let jobs: Vec<(String, Format, [u32; 2], Framing)> = if framings.is_empty() {
            usual.map(|(n, f, s, fr)| (n.to_owned(), f, s, fr)).into()
        } else {
            framings.into_iter().map(|(n, fr)| (n, Format::Flat, shape.pixels(false), fr)).collect()
        };
        for (name, format, size, framing) in jobs {
            let job = Job {
                video: video.clone(),
                spans: vec![span.unwrap_or((10.0, 30.0))],
                format,
                size,
                framing,
                keyframes: None,
                codec: Codec::H264,
                quality: Quality::High,
                engine: Engine::Cpu,
                stabilization: Mode::Horizon,
                rolling_shutter: true,
                dynamic_seam: true,
                color,
                output: out.join(format!("{stem}_{name}.mp4")),
                light: false,
                speeds: Default::default(),
            };
            let start = std::time::Instant::now();
            let saved = save_test_frames(&job, &device, &queue).unwrap();
            eprintln!("{name}: {} frames in {:?}", saved.len(), start.elapsed());
        }
    }

    #[test]
    fn job_framing_fixed_or_keyframes() {
        use crate::reframe::{Curve, Framing as F, Keyframe};
        let kf = |t, yaw| Keyframe { time: t, framing: F { yaw, pitch: 0.0, roll: 0.0, fov: 100.0 }, curve: Curve::default(), followed: None };
        let mut job = Job {
            video: PathBuf::new(),
            spans: vec![(0.0, 3.0)],
            format: Format::Flat,
            size: [1920, 1080],
            framing: Framing { yaw: 10.0, pitch: 0.0, roll: 0.0, fov: 90.0 },
            keyframes: None,
            codec: Codec::H264,
            quality: Quality::High,
            engine: Engine::Cpu,
            stabilization: Mode::Off,
            rolling_shutter: false,
            dynamic_seam: false,
            color: Default::default(),
            output: PathBuf::new(),
            light: false,
            speeds: Default::default(),
        };
        assert_eq!(job.framing_at(1.0).yaw, 10.0);
        job.keyframes = Some(Keyframes::from_vec(vec![kf(0.0, 0.0), kf(2.0, 90.0)]));
        assert_eq!(job.framing_at(0.0).yaw, 0.0);
        assert_eq!(job.framing_at(5.0).yaw, 90.0);
        let mid = job.framing_at(1.0).yaw;
        assert!(mid > 0.0 && mid < 90.0);
        assert_eq!(job.framing_at(1.0).fov, 100.0);
    }

    #[test]
    fn flat_zoom_matches_the_player() {
        // a 16:9 output has the player's fov across its width
        let tpp = flat_tpp(100.0, [1920, 1080]);
        assert!(((tpp * 960.0).atan().to_degrees() * 2.0 - 100.0).abs() < 1e-3);
        // narrower shapes keep this share of the 16:9 width (tangent plane), whatever the size
        let width = |size: [u32; 2]| size[0] as f32 * flat_tpp(100.0, size);
        for (size, share) in [([1080, 1920], 0.75), ([2160, 3840], 0.75), ([1080, 1350], 0.819), ([1080, 1080], 0.866), ([3840, 2160], 1.0)] {
            assert!((width(size) / width([1920, 1080]) - share).abs() < 2e-3, "{size:?}");
        }
    }
}
