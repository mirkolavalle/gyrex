//! The light copy of a 360 video: small, to look through the videos and choose the shots. It is made from
//! the frames already drawn for the full file.

use std::path::{Path, PathBuf};

use ffmpeg::format::Pixel;
use ffmpeg::software::scaling::{Context as Scaler, Flags};
use ffmpeg_next as ffmpeg;

use super::video_encoder::fill_frame;
use super::{Codec, Job, Quality};
use crate::gpu::render::YuvImage;
use crate::tr;

/// Size of the light copies.
const SIZE: [u32; 2] = [1920, 960];

/// The light copy of the file `output`: `NAME_360_light.mp4` beside `NAME_360.mp4`.
pub fn path_for(output: &Path) -> PathBuf {
    let stem = output.file_stem().unwrap_or_default().to_string_lossy();
    output.with_file_name(format!("{stem}_light.mp4"))
}

/// Size of the light copy of a 360 video of `size`: never larger.
pub fn size_for(size: [u32; 2]) -> [u32; 2] {
    if size[0] < SIZE[0] { size } else { SIZE }
}

/// The export of the light copy alone, instead of the full file of `job`.
pub fn alone(job: Job) -> Job {
    let (output, size) = (path_for(&job.output), size_for(job.size));
    Job { size, codec: Codec::H264, quality: Quality::Medium, output, light: false, ..job }
}

/// Shrinks the frames of the full file to those of its light copy.
pub struct Shrinker {
    scaler: Scaler,
    full: ffmpeg::frame::Video,
    small: ffmpeg::frame::Video,
}

impl Shrinker {
    pub fn new(from: [u32; 2], to: [u32; 2]) -> Result<Self, String> {
        let format = Pixel::YUV420P;
        // each pixel is the average of those it takes the place of
        let scaler = Scaler::get(format, from[0], from[1], format, to[0], to[1], Flags::AREA)
            .map_err(|e| tr!("error-export-encoder", error = e.to_string()))?;
        let frame = |[width, height]: [u32; 2]| ffmpeg::frame::Video::new(format, width, height);
        Ok(Self { scaler, full: frame(from), small: frame(to) })
    }

    pub fn shrink(&mut self, image: &YuvImage) -> Result<YuvImage, String> {
        fill_frame(&mut self.full, image);
        self.scaler.run(&self.full, &mut self.small).map_err(|e| tr!("error-export-encoder", error = e.to_string()))?;
        let small = &self.small;
        let plane = |i: usize| {
            let rows = small.data(i).chunks(small.stride(i)).take(small.plane_height(i) as usize);
            rows.flat_map(|row| &row[..small.plane_width(i) as usize]).copied().collect()
        };
        Ok(YuvImage { width: small.width(), height: small.height(), y: plane(0), u: plane(1), v: plane(2) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_sizes() {
        assert_eq!(path_for(Path::new("/a/VID_1_360.mp4")), Path::new("/a/VID_1_360_light.mp4"));
        let sizes = [[1280, 640], [1920, 960], [3840, 1920], [5760, 2880], [9824, 4912]];
        assert_eq!(sizes.map(size_for), [[1280, 640], SIZE, SIZE, SIZE, SIZE]);
    }

    /// Each half of the picture, and each plane, keeps its own values, also when the sides are not multiples.
    #[test]
    fn shrinks_every_plane() {
        for [width, height] in [[5760, 2880], [9824, 4912]] {
            let halves = |w: u32, h: u32, left: u8, right: u8| {
                (0..w * h).map(|i| if i % w < w / 2 { left } else { right }).collect::<Vec<_>>()
            };
            let image = YuvImage {
                width,
                height,
                y: halves(width, height, 40, 200),
                u: halves(width / 2, height / 2, 90, 160),
                v: halves(width / 2, height / 2, 170, 100),
            };
            let start = std::time::Instant::now();
            let small = Shrinker::new([width, height], SIZE).unwrap().shrink(&image).unwrap();
            println!("{width}: {:?}", start.elapsed());
            assert_eq!([small.width, small.height], SIZE);
            for (plane, w, left, right) in [(&small.y, 1920, 40, 200), (&small.u, 960, 90, 160), (&small.v, 960, 170, 100)] {
                for row in plane.chunks_exact(w) {
                    assert!(row[..w / 2 - 2].iter().all(|p| *p == left) && row[w / 2 + 2..].iter().all(|p| *p == right));
                }
            }
        }
    }
}
