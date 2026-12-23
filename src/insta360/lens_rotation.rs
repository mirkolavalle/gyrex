//! Measures the rotation between the two lenses, once per camera (Tappa 6b, step 3).
//!
//! The shape of each lens comes from the factory calibration, but the rotation of the back
//! lens relative to the front one is not decoded from the file. Here it is found by looking
//! at the band around the seam (84°–96° from the front axis), which both lenses see: for the
//! right rotation the same direction has the same brightness in the two images (up to a gain
//! and an offset between the lenses). The three angles are searched with Nelder–Mead on a
//! truncated quadratic difference measured on a dozen keyframes spread over a video.
//! The result is saved per camera (`camera_store`) and used by `Lenses::from_trailer`.

use std::path::Path;

use glam::Vec3;

use crate::insta360::camera_store::Measurement;
use crate::insta360::lenses::{FACTORY_BACK_ROTATION_DEG, Lenses, Source};
use crate::insta360::trailer::Trailer;
use crate::media::video::Frame;
use crate::tr;

/// The overlap band: angle from the front axis, degrees.
const BAND_FROM: f32 = 84.0;
const BAND_TO: f32 = 96.0;
/// Step of the directions in the band (degrees, both angle and azimuth).
const STEP_DEG: f32 = 0.25;
/// Keyframes used for a video (the first and last 5% of the video are skipped).
const FRAMES: usize = 24;
/// Fewest usable frames for a result.
const MIN_FRAMES: usize = 6;
/// A frame needs at least this many valid samples (of the band) and this much texture
/// (standard deviation of the luma) to be useful.
const MIN_SAMPLE_FRACTION: f32 = 0.5;
const MIN_TEXTURE: f32 = 4.0;
/// The result must stay this close to the starting rotation (degrees, per angle; the X5 needs ~5°).
const MAX_DISTANCE_DEG: f32 = 10.0;
/// Truncated quadratic loss: differences above this count as this (near objects, which both
/// lenses see from other places, must not pull the result). More consistent between videos of
/// the same camera than the Huber loss (measured on three X2 videos).
const TRUNCATE: f32 = 25.0;

/// Result of the optimization.
#[derive(Clone, Copy, Debug)]
pub struct Fit {
    pub angles_deg: [f32; 3],
    pub frames: usize,
    pub cost_before: f32,
    pub cost_after: f32,
}

/// Samples of one frame: directions where the front lens is valid, and its brightness there.
struct FrameSamples<'a> {
    frame: &'a Frame,
    directions: Vec<Vec3>,
    front: Vec<f32>,
}

/// Bilinear luma at pixel coordinates (pixel centers at +0.5); `None` outside `x0..x1`, `y0..y1`
/// (with one pixel of margin for the interpolation).
fn sample(frame: &Frame, x: f32, y: f32, x_range: (f32, f32)) -> Option<f32> {
    let (px, py) = (x - 0.5, y - 0.5);
    if !(px >= x_range.0 && px < x_range.1 && py >= 0.0 && py < (frame.height - 1) as f32) {
        return None;
    }
    let (ix, iy) = (px as usize, py as usize);
    let (fx, fy) = (px - ix as f32, py - iy as f32);
    let at = |x: usize, y: usize| f32::from(frame.y[y * frame.width + x]);
    let top = at(ix, iy) * (1.0 - fx) + at(ix + 1, iy) * fx;
    let bottom = at(ix, iy + 1) * (1.0 - fx) + at(ix + 1, iy + 1) * fx;
    Some(top * (1.0 - fy) + bottom * fy)
}

/// Pixel ranges (for `sample`) of the front lens (right half) and of the back lens (left half).
fn ranges(width: usize) -> ((f32, f32), (f32, f32)) {
    let half = (width / 2) as f32;
    ((half, width as f32 - 1.0 - 0.001), (0.0, half - 1.001))
}

/// The directions of the band, all azimuths.
fn band_directions() -> Vec<Vec3> {
    let angles = ((BAND_TO - BAND_FROM) / STEP_DEG).round() as usize + 1;
    let azimuths = (360.0 / STEP_DEG).round() as usize;
    let mut v = Vec::with_capacity(angles * azimuths);
    for i in 0..angles {
        let a = (BAND_FROM + i as f32 * STEP_DEG).to_radians();
        for j in 0..azimuths {
            let p = (j as f32 * STEP_DEG).to_radians();
            v.push(Vec3::new(a.sin() * p.cos(), a.sin() * p.sin(), a.cos()));
        }
    }
    v
}

fn prepare<'a>(frame: &'a Frame, lenses: &Lenses, directions: &[Vec3]) -> Option<FrameSamples<'a>> {
    let (front_range, _) = ranges(frame.width);
    let (w, h) = (frame.width as f32, frame.height as f32);
    let mut dirs = Vec::new();
    let mut front = Vec::new();
    for &d in directions {
        let uv = lenses.uv(d, true);
        if let Some(v) = sample(frame, uv.x * w, uv.y * h, front_range) {
            dirs.push(d);
            front.push(v);
        }
    }
    if (dirs.len() as f32) < directions.len() as f32 * MIN_SAMPLE_FRACTION {
        return None;
    }
    let mean = front.iter().sum::<f32>() / front.len() as f32;
    let variance = front.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / front.len() as f32;
    (variance.sqrt() >= MIN_TEXTURE).then_some(FrameSamples { frame, directions: dirs, front })
}

/// Mean robust difference between the lenses over the samples of one frame, with the back lens
/// rotated by `lenses`; `None` if too few samples are valid.
fn frame_cost(s: &FrameSamples, lenses: &Lenses, scratch: &mut Vec<(f32, f32)>) -> Option<f32> {
    let (_, back_range) = ranges(s.frame.width);
    let (w, h) = (s.frame.width as f32, s.frame.height as f32);
    scratch.clear();
    for (d, &f) in s.directions.iter().zip(&s.front) {
        let uv = lenses.uv(*d, false);
        if let Some(b) = sample(s.frame, uv.x * w, uv.y * h, back_range) {
            scratch.push((b, f));
        }
    }
    let n = scratch.len() as f32;
    if n < s.directions.len() as f32 * MIN_SAMPLE_FRACTION {
        return None;
    }
    // least-squares gain and offset, back → front: f ≈ g·b + o
    let (mut sb, mut sf, mut sbb, mut sbf) = (0.0f32, 0.0f32, 0.0f32, 0.0f32);
    for &(b, f) in scratch.iter() {
        sb += b;
        sf += f;
        sbb += b * b;
        sbf += b * f;
    }
    let det = n * sbb - sb * sb;
    let g = if det.abs() > 1e-3 { (n * sbf - sb * sf) / det } else { 1.0 };
    let o = (sf - g * sb) / n;
    let loss = scratch
        .iter()
        .map(|&(b, f)| {
            let r = (f - (g * b + o)).abs();
            0.5 * r.min(TRUNCATE) * r.min(TRUNCATE)
        })
        .sum::<f32>();
    Some(loss / n)
}

/// Mean over the frames of the cost with the back rotation `degrees`; frames with too few
/// samples count as a big cost, so a rotation that loses the overlap is never preferred.
fn total_cost(samples: &[FrameSamples], base: &Lenses, degrees: [f32; 3]) -> f32 {
    let lenses = base.with_back_rotation_deg(degrees);
    // a quarter of the cores: the measurement runs while the video plays (decoding, audio, seam,
    // gyro synchronization), with all the cores it made the playback stall
    let threads = (std::thread::available_parallelism().map_or(4, |n| n.get()) / 4).clamp(1, samples.len().max(1));
    let chunk = samples.len().div_ceil(threads);
    let sum: f32 = std::thread::scope(|scope| {
        let handles: Vec<_> = samples
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    let mut scratch = Vec::new();
                    part.iter().map(|s| frame_cost(s, &lenses, &mut scratch).unwrap_or(1e4)).sum::<f32>()
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap_or(1e4 * chunk as f32)).sum()
    });
    sum / samples.len() as f32
}

/// Nelder–Mead minimization of `f` starting from `start` with an initial simplex step of
/// `step`; ends when the simplex is smaller than `tolerance` (largest coordinate distance)
/// or after `max_iterations`. Returns the best point and its value.
pub fn nelder_mead(
    f: &mut dyn FnMut(&[f32; 3]) -> f32,
    start: [f32; 3],
    step: f32,
    tolerance: f32,
    max_iterations: usize,
) -> ([f32; 3], f32) {
    let mut simplex: Vec<([f32; 3], f32)> = Vec::with_capacity(4);
    simplex.push((start, f(&start)));
    for i in 0..3 {
        let mut p = start;
        p[i] += step;
        simplex.push((p, f(&p)));
    }
    let combine = |a: &[f32; 3], b: &[f32; 3], t: f32| [0, 1, 2].map(|i| a[i] + t * (b[i] - a[i]));
    for _ in 0..max_iterations {
        simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
        let size = (1..4)
            .map(|k| (0..3).map(|i| (simplex[k].0[i] - simplex[0].0[i]).abs()).fold(0.0, f32::max))
            .fold(0.0, f32::max);
        if size < tolerance {
            break;
        }
        let centroid = [0, 1, 2].map(|i| (simplex[0].0[i] + simplex[1].0[i] + simplex[2].0[i]) / 3.0);
        let worst = simplex[3];
        let reflected = combine(&centroid, &worst.0, -1.0);
        let fr = f(&reflected);
        if fr < simplex[0].1 {
            let expanded = combine(&centroid, &worst.0, -2.0);
            let fe = f(&expanded);
            simplex[3] = if fe < fr { (expanded, fe) } else { (reflected, fr) };
        } else if fr < simplex[2].1 {
            simplex[3] = (reflected, fr);
        } else {
            // contraction (outside if the reflection improved on the worst, inside otherwise)
            let contracted = if fr < worst.1 { combine(&centroid, &worst.0, -0.5) } else { combine(&centroid, &worst.0, 0.5) };
            let fc = f(&contracted);
            if fc < fr.min(worst.1) {
                simplex[3] = (contracted, fc);
            } else {
                let best = simplex[0].0;
                for vertex in &mut simplex[1..] {
                    let p = combine(&best, &vertex.0, 0.5);
                    *vertex = (p, f(&p));
                }
            }
        }
    }
    simplex.sort_by(|a, b| a.1.total_cmp(&b.1));
    simplex[0]
}

/// Finds the back rotation that best matches the lenses on `frames` (composed side-by-side
/// frames), starting from `FACTORY_BACK_ROTATION_DEG`. `base` are the factory lenses.
pub fn fit_frames(frames: &[Frame], base: &Lenses, stop: &dyn Fn() -> bool) -> Result<Fit, String> {
    let directions = band_directions();
    let start_lenses = base.with_back_rotation_deg(FACTORY_BACK_ROTATION_DEG);
    let samples: Vec<FrameSamples> = frames.iter().filter_map(|f| prepare(f, &start_lenses, &directions)).collect();
    if samples.len() < MIN_FRAMES {
        return Err(tr!("error-measure-frames", usable = samples.len(), total = frames.len(), minimum = MIN_FRAMES));
    }
    let start = FACTORY_BACK_ROTATION_DEG;
    let cost_before = total_cost(&samples, base, start);
    let mut stopped = false;
    let (angles, cost_after) = nelder_mead(
        &mut |p| {
            if stop() {
                stopped = true;
                return f32::MAX;
            }
            total_cost(&samples, base, *p)
        },
        start,
        0.5,
        1e-3,
        300,
    );
    if stopped {
        return Err(tr!("error-measure-interrupted"));
    }
    if (0..3).any(|i| (angles[i] - start[i]).abs() > MAX_DISTANCE_DEG) {
        return Err(tr!("error-measure-implausible", angles = format!("{angles:?}")));
    }
    if cost_after >= cost_before {
        return Err(tr!("error-measure-no-gain"));
    }
    Ok(Fit { angles_deg: angles, frames: samples.len(), cost_before, cost_after })
}

/// Measures the rotation between the lenses of the camera that recorded `path`, on keyframes
/// spread over the video, which `keyframe` decodes. Slow (a few seconds): call it in a separate
/// thread. Does not save. Only for files with the factory calibration.
pub fn measure_video(
    path: &Path,
    duration: Option<f64>,
    keyframe: &mut dyn FnMut(f64) -> Result<Option<Frame>, String>,
    stop: &dyn Fn() -> bool,
) -> Result<Measurement, String> {
    let trailer = Trailer::read(path)?.ok_or_else(|| tr!("error-no-trailer"))?;
    let camera = trailer.camera().filter(|c| !c.serial.is_empty()).ok_or_else(|| tr!("error-serial-unknown"))?;
    let duration = duration.ok_or_else(|| tr!("error-duration-unknown"))?;
    let mut frames: Vec<Frame> = Vec::with_capacity(FRAMES);
    for i in 0..FRAMES {
        if stop() {
            return Err(tr!("error-measure-interrupted"));
        }
        let t = duration * (0.05 + 0.9 * (i as f64 + 0.5) / FRAMES as f64);
        if let Some(f) = keyframe(t)?
            && frames.last().is_none_or(|l| (l.time - f.time).abs() > 1e-3)
        {
            frames.push(f);
        }
    }
    let first = frames.first().ok_or_else(|| tr!("error-no-frame-decoded"))?;
    let base = Lenses::from_trailer_default(Some(&trailer), first.width as f32, first.height as f32);
    if base.source != Source::Factory {
        return Err(tr!("error-no-factory-calibration"));
    }
    let fit = fit_frames(&frames, &base, stop)?;
    let video = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Ok(Measurement::new(&camera.serial, &camera.model, fit.angles_deg, fit.frames, fit.cost_before, fit.cost_after, &video))
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn nelder_mead_quadratic() {
        let target = [1.5f32, -0.7, 2.2];
        let mut calls = 0;
        let (p, v) = nelder_mead(
            &mut |p| {
                calls += 1;
                (0..3).map(|i| (p[i] - target[i]).powi(2) * (1.0 + i as f32)).sum()
            },
            [0.0; 3],
            0.5,
            1e-4,
            300,
        );
        for i in 0..3 {
            assert!((p[i] - target[i]).abs() < 1e-3, "{p:?}");
        }
        assert!(v < 1e-5 && calls < 400, "{v} {calls}");
    }

    /// Lenses of the X2 (factory calibration of the test constant in `lenses.rs`), 4K.
    fn x2_lenses() -> Lenses {
        crate::insta360::lenses::test_x2_lenses(3840.0, 1920.0)
    }

    /// A smooth scene brightness for a direction (sum of waves of about 15° and more).
    fn scene(d: Vec3, phase: f32) -> f32 {
        let v = 128.0
            + 40.0 * (d.x * 23.0 + phase).sin()
            + 35.0 * (d.y * 29.0 - phase * 0.7).cos()
            + 30.0 * (d.z * 19.0 + d.x * 11.0 + phase * 1.3).sin();
        v.clamp(0.0, 255.0)
    }

    /// Draws a composed frame of the scene seen by the lenses with the back rotation `truth`
    /// (only the band around the seam), the back lens with another gain and offset.
    fn synthetic_frame(truth: &Lenses, phase: f32) -> Frame {
        let (w, h) = (3840usize, 1920usize);
        let mut y = vec![0u8; w * h];
        let steps = ((BAND_TO - BAND_FROM + 4.0) / 0.05) as usize;
        for i in 0..=steps {
            let a = (BAND_FROM - 2.0 + i as f32 * 0.05).to_radians();
            for j in 0..7200 {
                let p = (j as f32 * 0.05).to_radians();
                let d = Vec3::new(a.sin() * p.cos(), a.sin() * p.sin(), a.cos());
                let value = scene(d, phase);
                for (front, gain, offset) in [(true, 1.0, 0.0), (false, 0.8, 12.0)] {
                    let uv = truth.uv(d, front);
                    let (cx, cy) = ((uv.x * w as f32) as i32, (uv.y * h as f32) as i32);
                    // a 3×3 block: the samples are denser than the pixels, no holes
                    for dy in -1..=1 {
                        for dx in -1..=1 {
                            let (x, yy) = (cx + dx, cy + dy);
                            let in_half = if front { x >= (w / 2) as i32 } else { x < (w / 2) as i32 };
                            if in_half && x >= 0 && x < w as i32 && yy >= 0 && yy < h as i32 {
                                y[yy as usize * w + x as usize] = (value * gain + offset) as u8;
                            }
                        }
                    }
                }
            }
        }
        Frame { width: w, height: h, y, u: vec![], v: vec![], time: phase as f64, full_range: true, bt709: false }
    }

    #[test]
    fn synthetic_rotation_found() {
        let base = x2_lenses();
        let truth_deg = [0.2, 0.9, 0.5];
        let truth = base.with_back_rotation_deg(truth_deg);
        let frames: Vec<Frame> = (0..MIN_FRAMES).map(|i| synthetic_frame(&truth, i as f32 * 0.9)).collect();
        // the cost is lower at the truth than 1° away
        let directions = band_directions();
        let samples: Vec<FrameSamples> =
            frames.iter().filter_map(|f| prepare(f, &base.with_back_rotation_deg(truth_deg), &directions)).collect();
        assert_eq!(samples.len(), MIN_FRAMES);
        let at_truth = total_cost(&samples, &base, truth_deg);
        let off = total_cost(&samples, &base, [truth_deg[0], truth_deg[1] + 1.0, truth_deg[2]]);
        assert!(at_truth * 5.0 < off, "{at_truth} {off}");
        // and the search finds it from the default rotation
        let fit = fit_frames(&frames, &base, &|| false).unwrap();
        for i in 0..3 {
            assert!((fit.angles_deg[i] - truth_deg[i]).abs() < 0.15, "{fit:?}");
        }
        assert!(fit.cost_after < fit.cost_before);
    }

    #[test]
    fn too_few_frames_refused() {
        let base = x2_lenses();
        let frame = Frame {
            width: 3840,
            height: 1920,
            y: vec![100; 3840 * 1920],
            u: vec![],
            v: vec![],
            time: 0.0,
            full_range: true,
            bt709: false,
        };
        // a flat frame has no texture to measure on
        assert!(fit_frames(&[frame], &base, &|| false).is_err());
    }

    /// On real files: `GYREX_VIDEO=a.insv:b.insv cargo test --release measure_real -- --ignored --nocapture`.
    /// Does not save anything.
    #[test]
    #[ignore]
    fn measure_real() {
        crate::media::video::init().unwrap();
        for path in std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO").split(':') {
            let start = std::time::Instant::now();
            let mut reader = crate::media::video::KeyframeReader::open(Path::new(path)).unwrap();
            let duration = reader.duration();
            match measure_video(Path::new(path), duration, &mut |t| reader.keyframe(t), &|| false) {
                Ok(m) => println!(
                    "{path}\n  {} {}: [{:.3}, {:.3}, {:.3}] on {} frames, cost {:.3} → {:.3}, {:.2} s",
                    m.model,
                    m.serial,
                    m.back_rotation_deg[0],
                    m.back_rotation_deg[1],
                    m.back_rotation_deg[2],
                    m.frames,
                    m.cost_before,
                    m.cost_after,
                    start.elapsed().as_secs_f64()
                ),
                Err(e) => println!("{path}\n  error: {e} ({:.2} s)", start.elapsed().as_secs_f64()),
            }
        }
    }
}
