//! Where the images of the two lenses are: one stream, two streams, two files, or the small copy.

use std::path::{Path, PathBuf};

use ffmpeg_next as ffmpeg;

use crate::media::library;
use crate::tr;

/// Where the images of a video come from. Most videos have ONE stream with the two lenses side by
/// side; others keep one image per lens, either in two streams of the same file (Insta360 X5) or in
/// two files (`_00_` + `_10_`, 5.7K of the X2/X3). In the last two cases the two images are put
/// side by side into one `Frame`, so nothing downstream has to know.
#[derive(Clone)]
pub(super) struct SourceSpec {
    pub(super) path: PathBuf,
    /// Video stream to read (`None` = the best one).
    pub(super) stream: Option<usize>,
}

/// THE place that decides which image goes where in a composed frame: the BACK lens on the LEFT,
/// the FRONT lens on the RIGHT, as in the side-by-side files. Returns `(left, right)`.
/// Stream 0 is the front lens in the files with two streams (X4, X5); in the pairs of files `_00_`
/// is the BACK one. The wrong way round still looks stitched, but every lens gets the calibration
/// of the other one and the gyroscope is half a turn off: checked with `seam_quality` and with the
/// horizon of videos where the camera is tilted.
fn left_right<T>(front: T, back: T) -> (T, T) {
    (back, front)
}

/// The sources of a video, `[left, right]` for composed layouts, `[single]` otherwise.
/// The last one (right = front lens) is the primary one: it gives duration, start and audio.
pub(super) fn find_sources(path: &Path) -> Result<Vec<SourceSpec>, String> {
    let (videos, _) = video_streams(path)?;
    if videos.len() >= 2 && videos[0].1 == videos[1].1 && videos[0].2 == videos[1].2 {
        // two streams of the same size in one file: stream 0 = front, stream 1 = back
        let spec = |i| SourceSpec { path: path.to_path_buf(), stream: Some(i) };
        let (left, right) = left_right(spec(videos[0].0), spec(videos[1].0));
        return Ok(vec![left, right]);
    }
    let main = library::main_file(path);
    if let Some(other) = library::partner(&main) {
        // `_00_` = back, `_10_` = front
        let spec = |p: PathBuf| SourceSpec { path: p, stream: None };
        let (left, right) = left_right(spec(other), spec(main));
        return Ok(vec![left, right]);
    }
    Ok(vec![SourceSpec { path: path.to_path_buf(), stream: None }])
}

/// Index, width and height of the video streams of a file, and its duration in seconds.
#[allow(clippy::type_complexity)]
fn video_streams(path: &Path) -> Result<(Vec<(usize, u32, u32)>, Option<f64>), String> {
    ffmpeg::format::input(path).map(|input| streams_of(&input)).map_err(|e| tr!("error-open-file", error = e.to_string()))
}

/// Like `video_streams`, of a file already open.
#[allow(clippy::type_complexity)]
pub(super) fn streams_of(input: &ffmpeg::format::context::Input) -> (Vec<(usize, u32, u32)>, Option<f64>) {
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
    (videos, duration)
}

/// Size in pixels of the two lenses side by side, whatever way the video keeps them.
pub(super) fn composed_size(path: &Path, videos: &[(usize, u32, u32)]) -> Option<[u32; 2]> {
    match *videos {
        [(_, w, h)] if library::partner(path).is_some() => Some([2 * w, h]),
        [(_, w, h)] => Some([w, h]),
        [(_, w, h), (_, w2, h2)] if (w, h) == (w2, h2) => Some([2 * w, h]),
        _ => None,
    }
}

/// Size in pixels of a video, with the two lenses side by side, and its duration in seconds.
pub fn size_and_duration(path: &Path) -> Result<([u32; 2], f64), String> {
    let (videos, duration) = video_streams(path)?;
    composed_size(path, &videos).zip(duration).ok_or_else(|| tr!("error-no-video-stream"))
}

/// The small copy of a video (`LRV_…`, e.g. 1280×640 for a 3840×1920 ONE X2 video), if it can take
/// its place for work that does not need the details: much quicker to decode. The copy always has
/// the two lenses side by side in one stream, placed as in a composed frame (compared with the
/// images of a ONE X2, an X3 and an X4): it must be of the same length as the video, and smaller.
pub fn proxy(path: &Path) -> Option<PathBuf> {
    let small = library::proxy_path(path)?;
    let (videos, duration) = video_streams(path).ok()?;
    let (small_videos, small_duration) = video_streams(&small).ok()?;
    let [w, h] = composed_size(path, &videos)?;
    let [(_, small_w, small_h)] = small_videos[..] else { return None };
    let side_by_side = w == 2 * h && small_w == 2 * small_h && small_w < w;
    let same_duration = (duration? - small_duration?).abs() < 0.1;
    (side_by_side && same_duration).then_some(small)
}

#[cfg(test)]
mod test {
    use std::path::Path;

    use crate::media::video::{Frame, StillReader, VideoReader, env_path, init};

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
        let mut keys = StillReader::open(&path).unwrap();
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
}
