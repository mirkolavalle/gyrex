//! Automatic gyroscope ↔ video synchronization from the images, for the files whose times do not
//! tell the offset (`stabilization::file_offset_ms`).
//!
//! In a few short stretches of the video we measure how much the front lens image moves
//! from one frame to the next (gradient method, Lucas-Kanade) and look for the
//! offset for which the gyroscope rotation best explains that motion.

use std::path::Path;

use crate::insta360::stabilization::{self, sensor_to_view};
use glam::DVec3;
use crate::insta360::trailer::Trailer;
use crate::media::video::{Frame, VideoReader};
use crate::tr;

/// Measurement image: 90° flat view of the front lens, in grayscale.
const W: usize = 160;
const H: usize = 120;
/// Pixels per radian at the center of the view (90° over 160 pixels).
const FOCAL: f64 = 80.0;
/// Field of view of each lens (as in the shader).
const LENS_FOV_DEG: f64 = 195.0;

/// One stretch every how many seconds, and how long.
const EVERY_S: f64 = 30.0;
const STRETCH_S: f64 = 2.5;
/// Range in which to search for the offset, around the starting value of the file's IMU format
/// (ms; for the ONE X2: 1100–1600).
const OFFSET_BELOW: f64 = 240.0;
const OFFSET_ABOVE: f64 = 260.0;
/// Below this correlation the stretch is discarded (little motion or confusing image).
const MIN_CORRELATION: f64 = 0.5;

/// Offset measured at one point of the video.
#[derive(Clone, Copy, Debug)]
pub struct SyncPoint {
    /// Video time (s) at the center of the stretch (used only in tests for now).
    #[allow(dead_code)]
    pub time: f64,
    /// Milliseconds to add to the `0x400` times to read the gyroscope.
    pub offset_ms: f64,
    pub correlation: f64,
}

/// Measures the offset at several points of the video. Slow (decodes a few seconds of video):
/// must be called in a separate thread. `stop` interrupts the work.
/// The images are read from `images`: `path` itself or its small copy (`video::proxy`), which gives
/// the same offsets (within 1 ms) in a quarter of the time.
pub fn measure_offsets(
    path: &Path,
    images: &Path,
    duration: f64,
    stop: &dyn Fn() -> bool,
) -> Result<Vec<SyncPoint>, String> {
    let trailer = Trailer::read(path)?.ok_or_else(|| tr!("error-no-trailer"))?;
    let gyro = Gyro::from_trailer(&trailer).ok_or_else(|| tr!("error-no-gyro-data"))?;
    let exp0 = trailer.exposures().first().ok_or_else(|| tr!("error-no-exposure"))?.ms;

    let mut points = Vec::new();
    let mut start = 2.0;
    while start + STRETCH_S < duration {
        if stop() {
            break;
        }
        if let Some(p) = measure_stretch(images, start, &gyro, exp0)? {
            points.push(p);
        }
        start += EVERY_S;
    }
    Ok(points)
}

fn measure_stretch(path: &Path, start: f64, gyro: &Gyro, exp0: f64) -> Result<Option<SyncPoint>, String> {
    // the other lens is not needed: not decoding it saves time and memory
    let mut reader = VideoReader::open_front(path, start)?;
    let n = (STRETCH_S * 30.0) as usize;
    let mut map: Option<SampleMap> = None;
    let mut images: Vec<(f64, Vec<f32>)> = Vec::with_capacity(n);
    while images.len() < n {
        let Some(f) = reader.next_blocking() else { break };
        let m = map.get_or_insert_with(|| SampleMap::new(f.width, f.height));
        images.push((f.time, m.apply(&f)));
    }
    reader.close();
    if images.len() < 10 {
        return Ok(None);
    }

    // measured shift between consecutive frames
    let pairs: Vec<(f64, f64, [f64; 2])> = images
        .windows(2)
        .map(|c| (c[0].0, c[1].0, shift(&c[0].1, &c[1].1)))
        .collect();

    // shift predicted by the gyroscope for a given offset
    let predicted = |s: f64, ta: f64, tb: f64| -> [f64; 2] {
        let a = gyro.angle(exp0 + ta * 1000.0 + s);
        let b = gyro.angle(exp0 + tb * 1000.0 + s);
        // yaw to the right → scene to the left; pitch up → scene down (y pointing down)
        [-FOCAL * (b.y - a.y), -FOCAL * (b.x - a.x)]
    };
    let correlation = |s: f64| -> f64 {
        let (mut sxy, mut sxx, mut syy) = (0.0, 0.0, 0.0);
        for &(ta, tb, m) in &pairs {
            let p = predicted(s, ta, tb);
            for k in 0..2 {
                sxy += p[k] * m[k];
                sxx += p[k] * p[k];
                syy += m[k] * m[k];
            }
        }
        if sxx > 0.0 && syy > 0.0 { sxy / (sxx * syy).sqrt() } else { 0.0 }
    };

    // coarse search every 2 ms, then fine around the maximum
    let (low, high) = (gyro.default_offset_ms - OFFSET_BELOW, gyro.default_offset_ms + OFFSET_ABOVE);
    let mut best = (low, f64::MIN);
    let mut s = low;
    while s <= high {
        let c = correlation(s);
        if c > best.1 {
            best = (s, c);
        }
        s += 2.0;
    }
    let mut fine = best;
    let mut s = best.0 - 2.0;
    while s <= best.0 + 2.0 {
        let c = correlation(s);
        if c > fine.1 {
            fine = (s, c);
        }
        s += 0.25;
    }

    let time = (images[0].0 + images[images.len() - 1].0) / 2.0;
    let p = SyncPoint { time, offset_ms: fine.0, correlation: fine.1 };
    Ok((p.correlation >= MIN_CORRELATION).then_some(p))
}

/// Integrated gyroscope angles (view axes), to read rotations between two instants.
struct Gyro {
    ms0: f64,
    step_ms: f64,
    /// Cumulative sum of rate × dt per axis (radians).
    cumulative: Vec<DVec3>,
    /// Starting offset of the file's IMU format: the search is around it.
    default_offset_ms: f64,
}

impl Gyro {
    fn from_trailer(t: &Trailer) -> Option<Self> {
        let imu = t.imu();
        if imu.len() < 100 {
            return None;
        }
        let ms0 = imu[0].ms;
        let step_ms = (imu[imu.len() - 1].ms - ms0) / (imu.len() - 1) as f64;
        let dt = step_ms / 1000.0;
        let mut sum = DVec3::ZERO;
        let cumulative = imu
            .iter()
            .map(|c| {
                sum += sensor_to_view(c.gyro) * dt;
                sum
            })
            .collect();
        Some(Self { ms0, step_ms, cumulative, default_offset_ms: stabilization::default_offset_ms(t) })
    }

    /// Cumulative angle at instant `ms` (interpolated).
    fn angle(&self, ms: f64) -> DVec3 {
        let x = ((ms - self.ms0) / self.step_ms).clamp(0.0, (self.cumulative.len() - 1) as f64);
        let i = (x as usize).min(self.cumulative.len() - 2);
        let f = x - i as f64;
        let (a, b) = (self.cumulative[i], self.cumulative[i + 1]);
        a + (b - a) * f
    }
}

/// For each pixel of the measurement image, the corresponding point in the frame's Y plane
/// (front lens = right half, or the whole frame if the other lens is not there; same geometry as
/// the shader).
struct SampleMap {
    width: usize,
    points: Vec<(f32, f32)>,
}

impl SampleMap {
    fn new(width: usize, height: usize) -> Self {
        let lens_fov = LENS_FOV_DEG.to_radians();
        // one square image = the front lens alone; otherwise it is the right half
        let front_only = width == height;
        let mut points = Vec::with_capacity(W * H);
        for j in 0..H {
            for i in 0..W {
                let x = (i as f64 + 0.5 - W as f64 / 2.0) / FOCAL;
                let y = (H as f64 / 2.0 - (j as f64 + 0.5)) / FOCAL;
                let n = (x * x + y * y + 1.0).sqrt();
                let (dx, dy, dz) = (x / n, y / n, 1.0 / n);
                let theta = dz.clamp(-1.0, 1.0).acos();
                let phi = dy.atan2(dx);
                let r = theta / lens_fov;
                let lx = 0.5 + r * phi.cos();
                let ly = 0.5 - r * phi.sin();
                let u = if front_only { lx } else { 0.5 + lx * 0.5 };
                points.push(((u * width as f64 - 0.5) as f32, (ly * height as f64 - 0.5) as f32));
            }
        }
        Self { width, points }
    }

    fn apply(&self, f: &Frame) -> Vec<f32> {
        let (w, h) = (self.width, f.height);
        self.points
            .iter()
            .map(|&(x, y)| {
                let (x, y) = (x.clamp(0.0, (w - 2) as f32), y.clamp(0.0, (h - 2) as f32));
                let (i, j) = (x as usize, y as usize);
                let (fx, fy) = (x - i as f32, y - j as f32);
                let p = |ii: usize, jj: usize| f.y[jj * w + ii] as f32;
                let top = p(i, j) * (1.0 - fx) + p(i + 1, j) * fx;
                let bottom = p(i, j + 1) * (1.0 - fx) + p(i + 1, j + 1) * fx;
                top * (1.0 - fy) + bottom * fy
            })
            .collect()
    }
}

/// Shift [dx, dy] of the content from image `a` to `b` (pixels, y pointing down).
/// Lucas-Kanade over the whole image, on two resolution levels.
fn shift(a: &[f32], b: &[f32]) -> [f64; 2] {
    let (a2, b2) = (halve(a, W, H), halve(b, W, H));
    let d = lucas_kanade(&a2, &b2, W / 2, H / 2, [0.0, 0.0], 6);
    lucas_kanade(a, b, W, H, [d[0] * 2.0, d[1] * 2.0], 4)
}

fn halve(im: &[f32], w: usize, h: usize) -> Vec<f32> {
    let (w2, h2) = (w / 2, h / 2);
    let mut out = Vec::with_capacity(w2 * h2);
    for j in 0..h2 {
        for i in 0..w2 {
            let p = |ii, jj| im[(2 * j + jj) * w + 2 * i + ii];
            out.push((p(0, 0) + p(1, 0) + p(0, 1) + p(1, 1)) / 4.0);
        }
    }
    out
}

fn sample(im: &[f32], w: usize, h: usize, x: f64, y: f64) -> Option<f32> {
    if x < 0.0 || y < 0.0 || x >= (w - 1) as f64 || y >= (h - 1) as f64 {
        return None;
    }
    let (i, j) = (x as usize, y as usize);
    let (fx, fy) = ((x - i as f64) as f32, (y - j as f64) as f32);
    let p = |ii: usize, jj: usize| im[jj * w + ii];
    Some((p(i, j) * (1.0 - fx) + p(i + 1, j) * fx) * (1.0 - fy) + (p(i, j + 1) * (1.0 - fx) + p(i + 1, j + 1) * fx) * fy)
}

/// Finds d such that b(x + d) ≈ a(x), starting from `d0`.
fn lucas_kanade(a: &[f32], b: &[f32], w: usize, h: usize, d0: [f64; 2], iterations: usize) -> [f64; 2] {
    let margin = w / 10;
    let mut d = d0;
    for _ in 0..iterations {
        let (mut hxx, mut hxy, mut hyy, mut ex, mut ey) = (0.0f64, 0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for j in margin..h - margin {
            for i in margin..w - margin {
                let gx = (a[j * w + i + 1] - a[j * w + i - 1]) as f64 / 2.0;
                let gy = (a[(j + 1) * w + i] - a[(j - 1) * w + i]) as f64 / 2.0;
                let Some(bv) = sample(b, w, h, i as f64 + d[0], j as f64 + d[1]) else { continue };
                let e = (bv - a[j * w + i]) as f64;
                hxx += gx * gx;
                hxy += gx * gy;
                hyy += gy * gy;
                ex += gx * e;
                ey += gy * e;
            }
        }
        let det = hxx * hyy - hxy * hxy;
        if det.abs() < 1e-9 {
            break;
        }
        // H δ = -Σ ∇a e
        let dx = -(hyy * ex - hxy * ey) / det;
        let dy = -(hxx * ey - hxy * ex) / det;
        d = [d[0] + dx, d[1] + dy];
        if dx.abs() < 0.01 && dy.abs() < 0.01 {
            break;
        }
    }
    d
}

#[cfg(test)]
mod test {
    use super::*;

    /// An image shifted by a known amount must give that shift.
    #[test]
    fn known_shift() {
        let im = |dx: f64, dy: f64| -> Vec<f32> {
            (0..H)
                .flat_map(|j| {
                    (0..W).map(move |i| {
                        let (x, y) = (i as f64 - dx, j as f64 - dy);
                        (128.0 + 60.0 * (x * 0.21).sin() * (y * 0.17).cos() + 30.0 * (x * 0.05 + y * 0.08).sin()) as f32
                    })
                })
                .collect()
        };
        let d = shift(&im(0.0, 0.0), &im(2.3, -1.4));
        assert!((d[0] - 2.3).abs() < 0.1 && (d[1] + 1.4).abs() < 0.1, "{d:?}");
    }

    /// On real files: `GYREX_VIDEO=... cargo test measure_offsets_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn measure_offsets_real() {
        crate::media::video::init().unwrap();
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let duration = VideoReader::open(Path::new(&path), 0.0, || {}).unwrap().duration.unwrap();
        let start = std::time::Instant::now();
        let points = measure_offsets(Path::new(&path), Path::new(&path), duration, &|| false).unwrap();
        for p in &points {
            println!("t {:6.1} s  offset {:7.2} ms  correlation {:.3}", p.time, p.offset_ms, p.correlation);
        }
        let trailer = Trailer::read(Path::new(&path)).unwrap().unwrap();
        println!("from the times of the file: {:?}", stabilization::file_offset_ms(&trailer));
        println!("{} points in {:.1} s", points.len(), start.elapsed().as_secs_f64());
    }
}
