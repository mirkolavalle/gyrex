//! From decoded images to `Frame`s: 8-bit YUV 4:2:0 in memory, with their colour flags.

use ffmpeg::format::Pixel;
use ffmpeg::software::scaling::{Context as Scaler, Flags};
use ffmpeg_next as ffmpeg;

use super::frame::Frame;
use crate::media::hwdecode;
use crate::tr;

/// Colour flags of a stream, for frames that do not carry them (downloads from the graphics card).
#[derive(Clone, Copy, Default)]
pub(super) struct ColorHint {
    pub(super) full_range: bool,
    pub(super) bt709: bool,
}

impl ColorHint {
    /// Full range and BT.709 flags of a decoded frame; unspecified ones (hardware frames often
    /// lack them) come from the stream.
    pub(super) fn of(&self, f: &ffmpeg::frame::Video) -> (bool, bool) {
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
    pub(super) hint: ColorHint,
}

impl Converter {
    pub(super) fn new(hint: ColorHint) -> Self {
        Self { hint, ..Self::default() }
    }

    pub(super) fn convert(&mut self, f: &ffmpeg::frame::Video, time: f64) -> Result<Frame, String> {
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
