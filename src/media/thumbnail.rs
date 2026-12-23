//! Thumbnails: a small flat view looking forward, computed in CPU from a dual fisheye frame.
//! For the library, from the frame stored in the `.insv` trailer (record `0x200`, one H.264
//! keyframe, 4K dual fisheye) or, for other cameras, from the first keyframe of the video;
//! for the timeline, from frames of the video.

use std::path::Path;

use eframe::egui;
use ffmpeg_next as ffmpeg;

use crate::insta360::lenses::Lenses;
use glam::{Vec2, Vec3};
use crate::insta360::trailer::{ID_INFO, ID_THUMBNAIL, Trailer};
use crate::media::background::{Priority, Turn};
use crate::media::video::{Frame, KeyframeReader};

/// Size of the thumbnail (16:9).
pub const WIDTH: usize = 160;
pub const HEIGHT: usize = 90;
/// Horizontal field of view of the thumbnail (degrees), as the player's default view.
const FOV_DEG: f32 = 100.0;
/// Samples per pixel side (2 × 2 = 4 samples averaged, against aliasing).
const SUPERSAMPLE: usize = 2;

/// Reads the records it needs from the trailer of `path`, decodes its frame and renders the thumbnail.
/// The frame of the trailer is used only when it is what the ONE X2 stores: H.264 with the two
/// lenses side by side (2:1). Other cameras store something else (X3: one lens only; X5: a raw,
/// already stitched image): then the first keyframe of the video is used, which the video reader
/// composes for any layout (two streams, two files).
/// `turn` is taken if a reader is needed, and left there for the next thumbnail.
pub fn make(path: &Path, turn: &mut Option<Turn>) -> Result<egui::ColorImage, String> {
    let trailer = Trailer::read_only(path, &[ID_INFO, ID_THUMBNAIL])?;
    let side_by_side = trailer
        .as_ref()
        .and_then(|t| t.record(ID_THUMBNAIL))
        .filter(|data| data.starts_with(&[0, 0, 0, 1]) || data.starts_with(&[0, 0, 1]))
        .and_then(|data| decode(data).ok())
        .filter(|f| f.width() == 2 * f.height());
    let Some(frame) = side_by_side else {
        Turn::renew(turn, Priority::Library);
        let frame = KeyframeReader::open(path)?.keyframe(0.0)?.ok_or("no frame in the video")?;
        let lenses = Lenses::from_trailer(trailer.as_ref(), frame.width as f32, frame.height as f32);
        return Ok(from_frame(&frame, &lenses, [WIDTH, HEIGHT]));
    };
    let lenses = Lenses::from_trailer(trailer.as_ref(), frame.width() as f32, frame.height() as f32);
    let planes = Planes {
        width: frame.width() as usize,
        height: frame.height() as usize,
        data: [frame.data(0), frame.data(1), frame.data(2)],
        stride: [frame.stride(0), frame.stride(1), frame.stride(2)],
        full_range: frame.format() == ffmpeg::format::Pixel::YUVJ420P,
    };
    Ok(render(&planes, &lenses, [WIDTH, HEIGHT]))
}

/// Thumbnail of `size` pixels from a decoded video frame.
pub fn from_frame(frame: &Frame, lenses: &Lenses, size: [usize; 2]) -> egui::ColorImage {
    let planes = Planes {
        width: frame.width,
        height: frame.height,
        data: [&frame.y, &frame.u, &frame.v],
        stride: [frame.width, frame.chroma_width(), frame.chroma_width()],
        full_range: frame.full_range,
    };
    render(&planes, lenses, size)
}

/// The three Y, U, V planes of a 4:2:0 frame, wherever they come from.
struct Planes<'a> {
    width: usize,
    height: usize,
    data: [&'a [u8]; 3],
    stride: [usize; 3],
    full_range: bool,
}

/// Decodes the single H.264 frame of the record (Annex-B stream).
fn decode(data: &[u8]) -> Result<ffmpeg::frame::Video, String> {
    let codec = ffmpeg::codec::decoder::find(ffmpeg::codec::Id::H264).ok_or("H.264 decoder not available")?;
    let mut decoder = ffmpeg::codec::context::Context::new_with_codec(codec)
        .decoder()
        .video()
        .map_err(|e| format!("video decoder not available: {e}"))?;
    decoder
        .send_packet(&ffmpeg::Packet::copy(data))
        .map_err(|e| format!("preview cannot be decoded: {e}"))?;
    decoder.send_eof().map_err(|e| e.to_string())?;
    let mut frame = ffmpeg::frame::Video::empty();
    decoder
        .receive_frame(&mut frame)
        .map_err(|e| format!("preview cannot be decoded: {e}"))?;
    match frame.format() {
        ffmpeg::format::Pixel::YUVJ420P | ffmpeg::format::Pixel::YUV420P => Ok(frame),
        other => Err(format!("unexpected preview format: {other:?}")),
    }
}

/// Flat view looking forward (front lens), with the calibrated lens geometry.
fn render(frame: &Planes, lenses: &Lenses, [width, height]: [usize; 2]) -> egui::ColorImage {
    let (w, h) = (frame.width, frame.height);
    let full_range = frame.full_range;
    // bilinear read of one plane at texture coordinates (u, v), as the shader does
    let plane = |index: usize, u: f32, v: f32| -> f32 {
        let (pw, ph) = if index == 0 { (w, h) } else { (w.div_ceil(2), h.div_ceil(2)) };
        let (data, stride) = (frame.data[index], frame.stride[index]);
        let x = (u * pw as f32 - 0.5).clamp(0.0, pw as f32 - 1.001);
        let y = (v * ph as f32 - 0.5).clamp(0.0, ph as f32 - 1.001);
        let (x0, y0) = (x as usize, y as usize);
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |xx: usize, yy: usize| f32::from(data[yy * stride + xx]);
        let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx;
        let bottom = at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx;
        top * (1.0 - fy) + bottom * fy
    };

    let tangent = (FOV_DEG.to_radians() / 2.0).tan() / (width as f32 / 2.0);
    let n = SUPERSAMPLE as f32;
    let mut pixels = Vec::with_capacity(width * height);
    for py in 0..height {
        for px in 0..width {
            let mut rgb = [0.0f32; 3];
            for sy in 0..SUPERSAMPLE {
                for sx in 0..SUPERSAMPLE {
                    // view direction: x right, y up, z forward
                    let x = (px as f32 + (sx as f32 + 0.5) / n - width as f32 / 2.0) * tangent;
                    let y = (height as f32 / 2.0 - py as f32 - (sy as f32 + 0.5) / n) * tangent;
                    let length = (x * x + y * y + 1.0).sqrt();
                    let Vec2 { x: u, y: v } = lenses.uv(Vec3::new(x / length, y / length, 1.0 / length), true);
                    let sample = yuv_to_rgb(plane(0, u, v), plane(1, u, v), plane(2, u, v), full_range);
                    for c in 0..3 {
                        rgb[c] += sample[c];
                    }
                }
            }
            let [r, g, b] = rgb.map(|c| (c / (n * n)).round().clamp(0.0, 255.0) as u8);
            pixels.push(egui::Color32::from_rgb(r, g, b));
        }
    }
    egui::ColorImage::new([width, height], pixels)
}

/// BT.601 (the X2's matrix), values 0–255.
fn yuv_to_rgb(y: f32, u: f32, v: f32, full_range: bool) -> [f32; 3] {
    let (mut y, mut cb, mut cr) = (y, u - 128.0, v - 128.0);
    if !full_range {
        y = (y - 16.0) * (255.0 / 219.0);
        cb *= 255.0 / 224.0;
        cr *= 255.0 / 224.0;
    }
    [y + 1.402 * cr, y - 0.344136 * cb - 0.714136 * cr, y + 1.772 * cb]
}

#[cfg(test)]
mod test {
    use super::*;

    /// Writes the thumbnail of a real video as a PPM image, to look at it.
    /// `GYREX_VIDEO=… cargo test thumbnail_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn thumbnail_real() {
        ffmpeg::init().unwrap();
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let start = std::time::Instant::now();
        let image = make(Path::new(&path), &mut None).unwrap();
        println!("thumbnail in {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
        assert_eq!(image.resolution(), [WIDTH, HEIGHT]);
        let mut ppm = format!("P6 {WIDTH} {HEIGHT} 255\n").into_bytes();
        for p in image.pixels() {
            ppm.extend_from_slice(&[p.r(), p.g(), p.b()]);
        }
        let out = std::env::temp_dir().join("gyrex_miniatura.ppm");
        std::fs::write(&out, ppm).unwrap();
        println!("written to {}", out.display());
    }
}
