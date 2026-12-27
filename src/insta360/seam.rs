//! Dynamic stitching of the seam between the two lenses.
//!
//! The lenses are a few cm apart, so objects at different distances appear at slightly
//! different positions in the two images (parallax): a fixed geometry cannot align them
//! all, and a "wave" remains on the seam that changes with the scene. Here, for every
//! frame, the seam (the circle at 90° from the front lens axis) is split into sectors; in
//! each sector we measure how far the back image is shifted relative to the front one,
//! both across the seam (polar angle from +z) and along it (azimuth around z), with a
//! normalized correlation (the brightness of the two lenses differs). The shifts are
//! smoothed between neighbouring sectors and over time, and the shader warps both lenses
//! by half the shift each, only near the seam.

use std::f32::consts::{FRAC_PI_2, PI};
use std::sync::{Arc, OnceLock};

use crate::insta360::lenses::Lenses;
use glam::{Vec2, Vec3};

/// Number of sectors along the seam (must match the shader).
pub const SECTORS: usize = 64;

/// Step of the samples across the seam (degrees).
const STEP_ACROSS_DEG: f32 = 0.1;
/// Step of the samples along the seam (degrees of azimuth).
const STEP_ALONG_DEG: f32 = 0.2;
/// Largest half-shift searched across the seam, in samples (22 × 0.1° × 2 = ±4.4°).
const MAX_HALF_ACROSS: i32 = 22;
/// Largest half-shift searched along the seam, in samples (10 × 0.2° × 2 = ±4°).
const MAX_HALF_ALONG: i32 = 10;
/// Half-size of the compared window across the seam, in samples (±2.5°).
const WINDOW_ACROSS: i32 = 25;
/// Size of the compared window along the seam, in samples (30 × 0.2° = 6°, ~1 sector).
const WINDOW_ALONG: i32 = 30;
/// Samples of the strips: window + room for the largest shift on both sides.
const ACROSS: usize = (2 * (MAX_HALF_ACROSS + WINDOW_ACROSS) + 1) as usize;
const ALONG: usize = (WINDOW_ALONG + 2 * MAX_HALF_ALONG) as usize;
/// Points where one lens is read, for each sector.
pub const POINTS_PER_SECTOR: usize = ALONG * ACROSS;
/// Below this correlation the measurement is not trusted.
const MIN_CORRELATION: f32 = 0.6;
/// Below this standard deviation (grey levels) the patch has too little texture (sky, asphalt).
const MIN_STD: f32 = 3.0;
/// Spatial smoothing: Gaussian over neighbouring sectors (sigma in sectors).
const SIGMA_SECTORS: f32 = 1.5;
/// How fast the shifts follow new measurements (per measured frame).
const FOLLOW: f32 = 0.35;
/// Without valid measurements, the shifts slowly go back to zero.
const DECAY: f32 = 0.98;
/// Threads used for one measurement.
const THREADS: usize = 4;

/// Shift of the back image relative to the front one in a sector (radians).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Shift {
    /// Across the seam: polar angle from +z, back − front.
    pub across: f32,
    /// Along the seam: azimuth around z, back − front.
    pub along: f32,
}

/// Raw per-sector measurements of one frame (`None` inside: sector not reliable; outer
/// `None`: the frame was too small to measure, so it must be ignored).
pub struct Measurement(Option<[Option<Shift>; SECTORS]>);

#[cfg(test)]
impl Measurement {
    pub fn into_sectors(self) -> Option<[Option<Shift>; SECTORS]> {
        self.0
    }
}

/// Measures the seam of single frames. It does not depend on previous frames, so
/// measurements of different frames can run in parallel (then `SeamTracker::apply` them in
/// frame order).
#[derive(Clone)]
pub struct SeamProbe {
    lenses: Lenses,
    width: usize,
    height: usize,
    /// See `places`.
    places: OnceLock<Arc<Vec<Vec2>>>,
}

/// Keeps the shifts of the seam between frames.
pub struct SeamTracker {
    probe: SeamProbe,
    shifts: [Shift; SECTORS],
    /// The next measurement replaces the values instead of blending with them.
    fresh: bool,
}

impl SeamTracker {
    pub fn new(lenses: Lenses, width: usize, height: usize) -> Self {
        Self { probe: SeamProbe::new(lenses, width, height), shifts: [Shift::default(); SECTORS], fresh: true }
    }

    /// The next frames have another size (the small copy of the video, shown while dragging).
    pub fn set_size(&mut self, [width, height]: [usize; 2]) {
        if [self.probe.width, self.probe.height] != [width, height] {
            self.probe = SeamProbe::new(self.probe.lenses, width, height);
        }
    }

    /// After a jump in the video the old values are no longer meaningful.
    pub fn reset(&mut self) {
        self.fresh = true;
    }

    pub fn shifts(&self) -> [Shift; SECTORS] {
        self.shifts
    }

    /// Measures the seam on the luma plane of a frame and updates the shifts.
    pub fn update(&mut self, y: &[u8]) {
        let m = self.probe.measure(y, THREADS);
        self.apply(m);
    }

    /// Spatial smoothing and temporal following of a measurement; measurements must be
    /// applied in frame order.
    pub fn apply(&mut self, measurement: Measurement) {
        let Some(measured) = measurement.0 else {
            return;
        };

        // spatial smoothing weighted by the valid measurements (the seam is a circle)
        let mut target = [None; SECTORS];
        for (k, t) in target.iter_mut().enumerate() {
            let (mut across, mut along, mut weight) = (0.0, 0.0, 0.0);
            for o in -4i32..=4 {
                let j = (k as i32 + o).rem_euclid(SECTORS as i32) as usize;
                if let Some(s) = measured[j] {
                    let w = (-(o * o) as f32 / (2.0 * SIGMA_SECTORS * SIGMA_SECTORS)).exp();
                    across += w * s.across;
                    along += w * s.along;
                    weight += w;
                }
            }
            if weight > 0.3 {
                *t = Some(Shift { across: across / weight, along: along / weight });
            }
        }

        let follow = if self.fresh { 1.0 } else { FOLLOW };
        for (s, t) in self.shifts.iter_mut().zip(target) {
            match t {
                Some(t) => {
                    s.across += follow * (t.across - s.across);
                    s.along += follow * (t.along - s.along);
                }
                None => {
                    s.across *= DECAY;
                    s.along *= DECAY;
                }
            }
        }
        self.fresh = false;
    }
}

impl SeamProbe {
    pub fn new(lenses: Lenses, width: usize, height: usize) -> Self {
        Self { lenses, width, height, places: OnceLock::new() }
    }

    /// Where the frame is read, in pixels of its luma plane: they are the same for every frame. First
    /// the front lens, then the back one; for each, the points of a sector after those of the one
    /// before (rows along the seam, columns across). Negative = outside that lens' half.
    pub fn places(&self) -> &[Vec2] {
        self.places.get_or_init(|| {
            let step_across = STEP_ACROSS_DEG.to_radians();
            let step_along = STEP_ALONG_DEG.to_radians();
            let first_a = FRAC_PI_2 - (ACROSS / 2) as f32 * step_across;
            let mut places = Vec::with_capacity(2 * SECTORS * POINTS_PER_SECTOR);
            for front in [true, false] {
                for k in 0..SECTORS {
                    let center_psi = k as f32 * 2.0 * PI / SECTORS as f32;
                    let first_psi = center_psi - (ALONG as f32 - 1.0) / 2.0 * step_along;
                    for i in 0..ALONG {
                        let psi = first_psi + i as f32 * step_along;
                        let across = (0..ACROSS).map(|j| direction(first_a + j as f32 * step_across, psi));
                        places.extend(across.map(|d| self.place(d, front).unwrap_or(Vec2::NEG_ONE)));
                    }
                }
            }
            Arc::new(places)
        })
    }

    /// Measures the seam on the luma plane of a frame with `threads` threads (the sectors
    /// are independent; the result does not depend on the number of threads).
    pub fn measure(&self, y: &[u8], threads: usize) -> Measurement {
        if y.len() < self.width * self.height {
            return Measurement(None);
        }
        let places = self.places();
        self.measure_with(threads, |point| self.sample(y, places[point]))
    }

    /// The same from the pixels already read around the `places` (see `gpu/seam_strips.rs`), in the
    /// order that `blend` wants.
    pub fn measure_strips(&self, pixels: &[[u8; 4]], threads: usize) -> Measurement {
        let places = self.places();
        if pixels.len() != places.len() {
            return Measurement(None);
        }
        self.measure_with(threads, |point| blend(pixels[point], places[point]))
    }

    /// `value`: luma (0–255) at one of the `places`.
    fn measure_with(&self, threads: usize, value: impl Fn(usize) -> f32 + Sync) -> Measurement {
        let threads = threads.max(1);
        let mut measured = vec![None; SECTORS];
        if threads == 1 {
            for (k, m) in measured.iter_mut().enumerate() {
                *m = self.measure_sector(k, &value);
            }
        } else {
            let value = &value;
            std::thread::scope(|scope| {
                let workers: Vec<_> = (0..threads)
                    .map(|t| {
                        scope.spawn(move || {
                            (t..SECTORS).step_by(threads).map(|k| (k, self.measure_sector(k, value))).collect::<Vec<_>>()
                        })
                    })
                    .collect();
                for w in workers {
                    for (k, s) in w.join().unwrap_or_default() {
                        measured[k] = s;
                    }
                }
            });
        }
        let mut out = [None; SECTORS];
        out.copy_from_slice(&measured);
        Measurement(Some(out))
    }

    /// Shift of one sector, if the patch is reliable.
    fn measure_sector(&self, k: usize, value: &impl Fn(usize) -> f32) -> Option<Shift> {
        let places = self.places();
        // two strips (front and back): rows along the seam, columns across
        let mut front = vec![0.0f32; POINTS_PER_SECTOR];
        let mut back = vec![0.0f32; POINTS_PER_SECTOR];
        let mut valid = [true; ALONG];
        let (first_front, first_back) = (k * POINTS_PER_SECTOR, (SECTORS + k) * POINTS_PER_SECTOR);
        for point in 0..POINTS_PER_SECTOR {
            let (f, b) = (first_front + point, first_back + point);
            if places[f].x >= 0.0 && places[b].x >= 0.0 {
                front[point] = value(f);
                back[point] = value(b);
            } else {
                valid[point / ACROSS] = false;
            }
        }

        // compare front[i − n][j − m] with back[i + n][j + m] around the center
        let (ci, cj) = (ALONG as i32 / 2, ACROSS as i32 / 2);
        let rows: Vec<i32> = (ci - WINDOW_ALONG / 2..ci + WINDOW_ALONG / 2).collect();
        let correlation = |m: i32, n: i32| -> Option<f32> {
            let (mut count, mut sf, mut sb, mut sff, mut sbb, mut sfb) = (0.0f32, 0.0, 0.0, 0.0, 0.0, 0.0);
            for &i in &rows {
                let (rf, rb) = ((i - n) as usize, (i + n) as usize);
                if !valid[rf] || !valid[rb] {
                    continue;
                }
                let (rf, rb) = (&front[rf * ACROSS..(rf + 1) * ACROSS], &back[rb * ACROSS..(rb + 1) * ACROSS]);
                for j in cj - WINDOW_ACROSS..=cj + WINDOW_ACROSS {
                    let f = rf[(j - m) as usize];
                    let b = rb[(j + m) as usize];
                    count += 1.0;
                    sf += f;
                    sb += b;
                    sff += f * f;
                    sbb += b * b;
                    sfb += f * b;
                }
            }
            // at least half of the window must be inside both lenses
            if count < (WINDOW_ALONG * WINDOW_ACROSS) as f32 {
                return None;
            }
            let vf = sff / count - (sf / count).powi(2);
            let vb = sbb / count - (sb / count).powi(2);
            if vf.min(vb) < MIN_STD * MIN_STD {
                return None;
            }
            Some((sfb / count - (sf / count) * (sb / count)) / (vf * vb).sqrt())
        };

        // coarse: across only, then along at the best across
        let (mut m, _) = best_of(-MAX_HALF_ACROSS..=MAX_HALF_ACROSS, |m| correlation(m, 0))?;
        let (mut n, _) = best_of(-MAX_HALF_ALONG..=MAX_HALF_ALONG, |n| correlation(m, n))?;
        // fine: climb in 2D among the neighbours until no step improves (the two directions
        // are not independent: oblique textures can trade one shift for the other)
        let mut peak = correlation(m, n)?;
        for _ in 0..40 {
            let neighbours = [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)];
            let best = neighbours
                .iter()
                .map(|(dm, dn)| (m + dm, n + dn))
                .filter(|(mm, nn)| mm.abs() <= MAX_HALF_ACROSS && nn.abs() <= MAX_HALF_ALONG)
                .filter_map(|(mm, nn)| correlation(mm, nn).map(|c| (mm, nn, c)))
                .max_by(|a, b| a.2.total_cmp(&b.2));
            match best {
                Some((mm, nn, c)) if c > peak => (m, n, peak) = (mm, nn, c),
                _ => break,
            }
        }
        if peak < MIN_CORRELATION {
            return None;
        }
        // a maximum on the edge of the search is not a real match
        let across = refine(m, MAX_HALF_ACROSS, |m| correlation(m, n))?;
        let along = refine(n, MAX_HALF_ALONG, |n| correlation(m, n))?;
        Some(Shift { across: 2.0 * across * STEP_ACROSS_DEG.to_radians(), along: 2.0 * along * STEP_ALONG_DEG.to_radians() })
    }

    /// Where one lens sees direction `d`, in pixels of the frame; `None` outside that lens' half.
    fn place(&self, d: Vec3, front: bool) -> Option<Vec2> {
        let Vec2 { x: u, y: v } = self.lenses.uv(d, front);
        let (w, h) = (self.width as f32, self.height as f32);
        // texel centers are at (i + 0.5) / size, as in the shader's linear filter
        let (x, y) = (u * w - 0.5, v * h - 0.5);
        let (half_min, half_max) = if front { (w / 2.0, w - 1.0) } else { (0.0, w / 2.0 - 1.0) };
        (x >= half_min && x < half_max && y >= 0.0 && y < h - 1.0).then_some(Vec2::new(x, y))
    }

    /// Luma (0–255) at one of the `places`, between the four nearest pixels.
    fn sample(&self, y: &[u8], place: Vec2) -> f32 {
        let (x0, y0) = (place.x.floor() as usize, place.y.floor() as usize);
        let first = y0 * self.width + x0;
        let below = first + self.width;
        blend([y[first], y[first + 1], y[below], y[below + 1]], place)
    }
}

/// Value at `place` from the four pixels around it: the two above, then the two below.
fn blend(pixels: [u8; 4], place: Vec2) -> f32 {
    let [a, b, c, d] = pixels.map(f32::from);
    let (fx, fy) = (place.x - place.x.floor(), place.y - place.y.floor());
    let top = a * (1.0 - fx) + b * fx;
    let bottom = c * (1.0 - fx) + d * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Value of `range` with the highest score (ignoring the ones without a score).
fn best_of(range: impl Iterator<Item = i32>, score: impl Fn(i32) -> Option<f32>) -> Option<(i32, f32)> {
    range.filter_map(|x| score(x).map(|s| (x, s))).max_by(|a, b| a.1.total_cmp(&b.1))
}

/// Sub-sample position of the maximum `x` with a parabola through its neighbours;
/// `None` if the maximum is on the edge of the search (±`limit`).
fn refine(x: i32, limit: i32, score: impl Fn(i32) -> Option<f32>) -> Option<f32> {
    if x.abs() >= limit {
        return None;
    }
    let (l, c, r) = (score(x - 1)?, score(x)?, score(x + 1)?);
    let denominator = l - 2.0 * c + r;
    let offset = if denominator < 0.0 { 0.5 * (l - r) / denominator } else { 0.0 };
    Some(x as f32 + offset.clamp(-0.5, 0.5))
}

/// Unit direction from the polar angle from +z (`a`) and the azimuth around z (`psi`,
/// from +x towards +y), the same parametrization used by the shader.
fn direction(a: f32, psi: f32) -> Vec3 {
    Vec3::new(a.sin() * psi.cos(), a.sin() * psi.sin(), a.cos())
}

#[cfg(test)]
mod test {
    use super::*;
    use glam::Mat3;

    fn lenses_without_rotation(w: f32, h: f32) -> Lenses {
        let mut l = Lenses::nominal(w, h);
        l.back_rotation = Mat3::IDENTITY;
        l
    }

    /// A synthetic frame whose two lenses see the same pattern, with the back one shifted
    /// by known angles across and along the seam: the tracker must find them.
    #[test]
    fn finds_known_shift() {
        let (w, h) = (1920usize, 960usize);
        let lenses = lenses_without_rotation(w as f32, h as f32);
        let true_shift = Shift { across: 1.2f32.to_radians(), along: -0.8f32.to_radians() };
        // texture as a function of the direction (polar angle and azimuth)
        let pattern = |a: f32, psi: f32| {
            128.0 + 60.0 * (a * 40.0).sin() * (psi * 23.0).cos() + 30.0 * (a * 97.0 + psi * 61.0).sin()
        };
        let mut y = vec![0u8; w * h];
        for py in 0..h {
            for px in 0..w {
                let front = px >= w / 2;
                let p = if front { lenses.front } else { lenses.back };
                let (u, v) = ((px as f32 + 0.5) / w as f32, (py as f32 + 0.5) / h as f32);
                let (dx, dy) = ((u - p.center[0]) / p.focal[0], (p.center[1] - v) / p.focal[1]);
                let theta = (dx * dx + dy * dy).sqrt();
                let phi = dy.atan2(dx);
                // direction in the lens frame → camera frame (no back rotation here)
                let lens_dir = [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()];
                let d = if front { lens_dir } else { [-lens_dir[0], lens_dir[1], -lens_dir[2]] };
                let mut a = d[2].clamp(-1.0, 1.0).acos();
                let mut psi = d[1].atan2(d[0]);
                if !front {
                    // the back lens sees each object shifted by `true_shift`
                    a -= true_shift.across;
                    psi -= true_shift.along;
                }
                y[py * w + px] = pattern(a, psi).clamp(0.0, 255.0) as u8;
            }
        }
        let mut tracker = SeamTracker::new(lenses, w, h);
        tracker.update(&y);
        let shifts = tracker.shifts();
        let mean = |f: fn(&Shift) -> f32| shifts.iter().map(f).sum::<f32>() / SECTORS as f32;
        let (across, along) = (mean(|s| s.across), mean(|s| s.along));
        let tolerance = 0.15f32.to_radians();
        assert!(
            (across - true_shift.across).abs() < tolerance && (along - true_shift.along).abs() < tolerance,
            "found {:.3}° / {:.3}° instead of {:.3}° / {:.3}°",
            across.to_degrees(),
            along.to_degrees(),
            true_shift.across.to_degrees(),
            true_shift.along.to_degrees()
        );
    }

    #[test]
    fn lens_axes_at_circle_centers() {
        let l = lenses_without_rotation(3840.0, 1920.0);
        let Vec2 { x: u, y: v } = l.uv(Vec3::Z, true);
        assert!((u - 0.75).abs() < 1e-6 && (v - 0.5).abs() < 1e-6);
        let Vec2 { x: u, y: v } = l.uv(-Vec3::Z, false);
        assert!((u - 0.25).abs() < 1e-6 && (v - 0.5).abs() < 1e-6);
    }
}

#[cfg(test)]
mod real_file_test {
    use super::*;
    use crate::insta360::trailer::Trailer;
    use crate::media::video::{self, VideoReader};
    use std::path::PathBuf;
    use std::time::Instant;

    /// Measures the seam on a real video and prints shifts and timings.
    /// `GYREX_VIDEO=… cargo test seam_real -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn seam_real() {
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        video::init().unwrap();
        let trailer = Trailer::read(&path).unwrap();
        for from in [20.0, 60.0, 100.0] {
            let reader = VideoReader::open(&path, from, || {}).unwrap();
            let first = reader.next_blocking().unwrap();
            let lenses = Lenses::from_trailer(trailer.as_ref(), first.width as f32, first.height as f32);
            let mut tracker = SeamTracker::new(lenses, first.width, first.height);
            for n in 0..7 {
                let Some(f) = reader.next_blocking() else { break };
                let t0 = Instant::now();
                tracker.update(&f.y);
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                if n % 3 == 0 {
                    let line = |g: fn(&Shift) -> f32| {
                        tracker.shifts().iter().step_by(4).map(|s| format!("{:5.2}", g(s).to_degrees())).collect::<Vec<_>>().join(" ")
                    };
                    println!("t={:6.2}s {ms:5.1} ms\n  traverso [{}]\n  lungo    [{}]", f.time, line(|s| s.across), line(|s| s.along));
                }
            }
        }
    }

    /// How well the two lenses match on a real video: raw shifts of 16 moments, and the small
    /// rotation between the lenses that would explain them (0 = the calibration is right).
    /// `GYREX_VIDEO=… cargo test --release seam_quality -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn seam_quality() {
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        video::init().unwrap();
        let trailer = Trailer::read(&path).unwrap();
        let mut keys = video::StillReader::open(&path).unwrap();
        let duration = VideoReader::open(&path, 0.0, || {}).unwrap().duration.unwrap();
        let mut points: Vec<(f32, Shift)> = Vec::new();
        for i in 0..16 {
            let Ok(Some(f)) = keys.keyframe(duration * (f64::from(i) + 0.5) / 16.0) else { continue };
            let lenses = Lenses::from_trailer(trailer.as_ref(), f.width as f32, f.height as f32);
            let probe = SeamProbe::new(lenses, f.width, f.height);
            for (k, s) in probe.measure(&f.y, 8).0.unwrap().iter().enumerate() {
                points.extend(s.map(|s| ((k as f32 + 0.5) / SECTORS as f32 * 2.0 * PI, s)));
            }
        }
        // least squares with weights that ignore near objects, repeated
        let mut w = Vec3::ZERO;
        let residual = |w: Vec3, psi: f32, s: &Shift| (s.across + w.x * psi.sin() - w.y * psi.cos(), s.along - w.z);
        for _ in 0..60 {
            let (mut m, mut v) = (glam::Mat3::ZERO, Vec3::ZERO);
            for (psi, s) in &points {
                let (a, l) = residual(w, *psi, s);
                let weight = 1.0 / (1.0 + (a.hypot(l) / 0.003).powi(4));
                for (row, value) in [(Vec3::new(-psi.sin(), psi.cos(), 0.0), s.across), (Vec3::Z, s.along)] {
                    m += weight * glam::Mat3::from_cols(row * row.x, row * row.y, row * row.z);
                    v += weight * value * row;
                }
            }
            w = m.inverse() * v;
        }
        let near = |w: Vec3| {
            let n = points.iter().filter(|(psi, s)| {
                let (a, l) = residual(w, *psi, s);
                a.hypot(l).to_degrees() < 0.35
            });
            100 * n.count() / points.len().max(1)
        };
        println!(
            "{} points, within 0.35°: {}% (after the rotation: {}%), rotation left {:.2?}°",
            points.len(), near(Vec3::ZERO), near(w), (w * 57.29578).to_array()
        );
    }

    /// Frame-by-frame `update` and parallel `measure` + in-order `apply` must give exactly
    /// the same shifts.
    /// `GYREX_VIDEO=… cargo test --release seam_parallel_identical -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn seam_parallel_identical() {
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        video::init().unwrap();
        let trailer = Trailer::read(&path).unwrap();
        let reader = VideoReader::open(&path, 30.0, || {}).unwrap();
        let mut frames = Vec::new();
        while frames.len() < 40 {
            let Some(f) = reader.next_blocking() else { break };
            frames.push(f);
        }
        let first = &frames[0];
        let lenses = Lenses::from_trailer(trailer.as_ref(), first.width as f32, first.height as f32);
        let mut sequential = SeamTracker::new(lenses, first.width, first.height);
        let mut parallel = SeamTracker::new(lenses, first.width, first.height);
        let probe = SeamProbe::new(lenses, first.width, first.height);
        // measure all frames concurrently, some with one sector thread, some with three
        let measurements: Vec<Measurement> = std::thread::scope(|scope| {
            let handles: Vec<_> = frames
                .iter()
                .enumerate()
                .map(|(i, f)| {
                    let probe = &probe;
                    scope.spawn(move || probe.measure(&f.y, if i % 2 == 0 { 1 } else { 3 }))
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        let mut checked = 0;
        for (f, m) in frames.iter().zip(measurements) {
            sequential.update(&f.y);
            parallel.apply(m);
            assert!(sequential.shifts() == parallel.shifts(), "different shifts at t={}", f.time);
            checked += 1;
        }
        let nonzero = sequential.shifts().iter().filter(|s| s.across != 0.0 || s.along != 0.0).count();
        println!("{checked} frames identical ({nonzero} sectors with a non-zero shift at the end)");
        assert!(nonzero > 0, "the test measured nothing");
    }

    /// The seam measured on the small copy of a video (shown while dragging) and on the original.
    /// `GYREX_VIDEO=… cargo test --release seam_on_small_copy -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn seam_on_small_copy() {
        crate::media::video::init().unwrap();
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let start = std::time::Instant::now();
        let small = crate::media::video::proxy(&path).expect("no small copy");
        println!("found in {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
        let trailer = Trailer::read(&path).unwrap();
        for t in [5.0, 25.0, 45.0, 70.0] {
            let [a, b] = [&path, &small].map(|p| VideoReader::open(p, t, || {}).unwrap().next_blocking().unwrap());
            assert!((a.time - b.time).abs() < 0.001, "{} {}", a.time, b.time);
            let lenses = Lenses::from_trailer(trailer.as_ref(), a.width as f32, a.height as f32);
            let mut tracker = SeamTracker::new(lenses, a.width, a.height);
            tracker.update(&a.y);
            let full = tracker.shifts();
            tracker.reset();
            tracker.set_size([b.width, b.height]);
            tracker.update(&b.y);
            let mut d: Vec<f32> = full.iter().zip(tracker.shifts()).map(|(x, y)| (x.across - y.across).abs().to_degrees()).collect();
            d.sort_by(f32::total_cmp);
            let size = full.iter().map(|s| s.across.abs().to_degrees()).sum::<f32>() / full.len() as f32;
            println!("{t:5} s: mean shift {size:.2}°, difference: median {:.2}°, 90% {:.2}°", d[d.len() / 2], d[d.len() * 9 / 10]);
        }
    }
}
