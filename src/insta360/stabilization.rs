//! Gyroscope stabilization: camera orientation over time and the correction rotation
//! to apply to the view (format of the samples in `trailer`, axes in [`sensor_to_view`]).

use crate::insta360::trailer::{Exposure, ImuFormat, ImuSample, Trailer};
use glam::{DMat3, DQuat, DVec3};

use crate::tr;

/// How to correct the view.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Mode {
    /// Original video, no correction.
    Off,
    /// Level horizon; the view follows (smoothly) the camera heading.
    Horizon,
    /// View fixed in space (level horizon and fixed heading).
    Locked,
}

impl Mode {
    pub fn label(self) -> String {
        match self {
            Mode::Off => tr!("stabilization-off"),
            Mode::Horizon => tr!("stabilization-horizon"),
            Mode::Locked => tr!("stabilization-locked"),
        }
    }
    pub fn next(self) -> Self {
        match self {
            Mode::Off => Mode::Horizon,
            Mode::Horizon => Mode::Locked,
            Mode::Locked => Mode::Off,
        }
    }
}

/// Gain of the accelerometer correction (1/s): the gyroscope leads,
/// the accelerometer slowly straightens out the drift.
const KP: f64 = 0.2;
/// Integral gain: slow estimate of the gyroscope offset (bias).
const KI: f64 = 0.01;
/// The accelerometer is used only when it measures about 1 g (not in corners or over bumps).
const G_TOLERANCE: f64 = 0.08;
/// The gyroscope must be read ahead by this much relative to the `0x400` times
/// (ONE X2: 1280–1390 ms). Starting value for files whose times do not tell it.
pub const DEFAULT_OFFSET_MS: f64 = 1340.0;
/// The same for the compact IMU format (X3, X5): measured +202 ms on an X5 file.
pub const DEFAULT_OFFSET_COMPACT_MS: f64 = 200.0;

/// ONE X2: how far ahead of the exposure of the first video frame the gyroscope is read (ms).
/// Measured on the images of 76 videos: 95% of the 151 clear measurements are within 5 ms.
const AFTER_FIRST_FRAME_MS: f64 = 216.0;
/// The jump in the first exposures of the ONE X2 (ms; seen: 1008–1105) and where to look for it.
const START_JUMP_MS: std::ops::Range<f64> = 500.0..2000.0;
const START_ENTRIES: usize = 12;

/// Offset written in the times of the file, exact and without looking at the images. The ONE X2
/// exposes a few frames, stops for about a second and starts again: the video begins with the first
/// frame after that jump. `None` for the other formats, or if there is no such jump.
pub fn file_offset_ms(t: &Trailer) -> Option<f64> {
    if t.imu_format() != Some(ImuFormat::Full) {
        return None;
    }
    offset_from_exposures(&t.exposures())
}

fn offset_from_exposures(exposures: &[Exposure]) -> Option<f64> {
    let start = &exposures[..exposures.len().min(START_ENTRIES)];
    let first = start.windows(2).rfind(|w| START_JUMP_MS.contains(&(w[1].ms - w[0].ms)))?[1].ms;
    Some(first - exposures[0].ms + AFTER_FIRST_FRAME_MS)
}

/// Starting offset: the one of the file if its times tell it, otherwise the usual one of its format.
pub fn default_offset_ms(t: &Trailer) -> f64 {
    file_offset_ms(t).unwrap_or(match t.imu_format() {
        Some(ImuFormat::Compact) => DEFAULT_OFFSET_COMPACT_MS,
        _ => DEFAULT_OFFSET_MS,
    })
}

/// Half-width of the moving average on the heading (s), for Horizon mode.
const HEADING_SMOOTHING: f64 = 0.6;

/// Camera orientation over time, computed once when the file is opened.
pub struct Stabilizer {
    /// Milliseconds of the first sample and step between samples.
    ms0: f64,
    step_ms: f64,
    /// Camera → world orientation (world: y up), one per IMU sample.
    orientations: Vec<DQuat>,
    /// Horizontal heading of the camera, already smoothed (radians, "unwrapped").
    heading: Vec<f64>,
    /// Heading at the start of the video (not smoothed), for Locked mode.
    initial_heading: f64,
    /// IMU milliseconds corresponding to video time 0.
    ms_video0: f64,
    /// Offset in use (already included in `ms_video0`).
    offset_ms: f64,
}

/// Complementary filter (Mahony type) over `samples` from orientation `q`, with time step `dt`
/// (negative to run backwards in time). `each` receives the orientation at every sample, before
/// the sample is applied; the orientation after the last one is returned.
fn run_filter<'a>(
    samples: impl Iterator<Item = &'a ImuSample>,
    mut q: DQuat,
    dt: f64,
    mut each: impl FnMut(DQuat),
) -> DQuat {
    let mut bias = DVec3::ZERO;
    for c in samples {
        each(q);
        let mut w = sensor_to_view(c.gyro) - bias;
        let a = -sensor_to_view(c.acc); // pointing up
        let na = a.length();
        if (na - 1.0).abs() < G_TOLERANCE {
            // predicted up in the camera frame, compared with the measured one; the correction
            // turns the estimate towards the measurement whatever the direction of time
            let predicted_up = q.conjugate() * DVec3::Y;
            let e = (a / na).cross(predicted_up);
            w += e * (KP * dt.signum());
            // the bias acts on the orientation through w·dt: backwards its correction flips too
            bias -= e * (KI * dt);
        }
        q = (q * DQuat::from_scaled_axis(w * dt)).normalize();
    }
    q
}

impl Stabilizer {
    pub fn from_trailer(t: &Trailer) -> Option<Self> {
        let imu = t.imu();
        if imu.len() < 100 {
            return None;
        }
        // the first frame is exposed at the instant of the first 0x400 entry
        let offset_ms = default_offset_ms(t);
        let ms_video0 = t.exposures().first().map_or(imu[0].ms, |e| e.ms) + offset_ms;
        let mut s = Self::from_samples(&imu, ms_video0);
        s.offset_ms = offset_ms;
        Some(s)
    }

    fn from_samples(imu: &[ImuSample], ms_video0: f64) -> Self {
        let ms0 = imu[0].ms;
        let step_ms = (imu[imu.len() - 1].ms - ms0) / (imu.len() - 1) as f64;
        let dt = step_ms / 1000.0;

        // Two passes. The filter needs a while to straighten a wrong start, and the start is often
        // wrong: it comes from the mean accelerometer of half a second, which in a corner or while
        // accelerating does not point up. So the filter first runs BACKWARDS, from the end of the
        // file to its start, beginning from the last half second: when it reaches the first
        // sample it has had the whole file to settle. The forward pass starts from there.
        let n0 = ((500.0 / step_ms) as usize).clamp(1, imu.len());
        let start = |samples: &[ImuSample]| {
            // the X2 accelerometer measures gravity pointing down: up is -acc
            let up = samples.iter().fold(DVec3::ZERO, |s, c| s - sensor_to_view(c.acc));
            DQuat::from_rotation_arc(up.normalize(), DVec3::Y)
        };
        let end = start(&imu[imu.len() - n0..]);
        let q0 = run_filter(imu.iter().rev(), end, -dt, |_| {});
        let mut orientations = Vec::with_capacity(imu.len());
        run_filter(imu.iter(), q0, dt, |q| orientations.push(q));

        // horizontal heading of the front lens axis, unwrapped and smoothed
        let mut raw: Vec<f64> = Vec::with_capacity(orientations.len());
        for o in &orientations {
            let f = *o * DVec3::Z;
            let mut psi = f.x.atan2(f.z);
            if let Some(&prev) = raw.last() {
                let turns = ((prev - psi) / std::f64::consts::TAU).round();
                psi += turns * std::f64::consts::TAU;
            }
            raw.push(psi);
        }
        let r = ((HEADING_SMOOTHING * 1000.0 / step_ms) as usize).max(1);
        let heading = moving_average(&raw, r);
        let i0 = (((ms_video0 - ms0) / step_ms).max(0.0) as usize).min(raw.len() - 1);
        let initial_heading = raw[i0];

        Self { ms0, step_ms, orientations, heading, initial_heading, ms_video0, offset_ms: DEFAULT_OFFSET_MS }
    }

    /// Replaces the starting offset with the one measured on the file.
    pub fn set_offset(&mut self, offset_ms: f64) {
        self.ms_video0 += offset_ms - self.offset_ms;
        self.offset_ms = offset_ms;
    }

    /// Rotation (3×3 column-major matrix) that takes a view direction
    /// into the camera frame, at video time `t` (seconds).
    pub fn correction(&self, t: f64, mode: Mode) -> [[f32; 3]; 3] {
        if mode == Mode::Off {
            return IDENTITY;
        }
        let x = ((self.ms_video0 + t * 1000.0 - self.ms0) / self.step_ms)
            .clamp(0.0, (self.orientations.len() - 1) as f64);
        let i = (x.floor() as usize).min(self.orientations.len() - 2);
        let f = x - i as f64;
        // normalized lerp (with sign fix): fine between samples 2 ms apart
        let q = self.orientations[i].lerp(self.orientations[i + 1], f);
        let psi = match mode {
            Mode::Horizon => self.heading[i] * (1.0 - f) + self.heading[i + 1] * f,
            _ => self.initial_heading,
        };
        // "virtual" level view with heading psi, then into the camera frame
        let virtual_view = DQuat::from_rotation_y(psi);
        DMat3::from_quat(q.conjugate() * virtual_view).as_mat3().to_cols_array_2d()
    }
}

pub const IDENTITY: [[f32; 3]; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

/// Sensor axes → view axes (x right, y up, z = front lens).
/// Measured by comparing the video motion with the gyroscope.
pub fn sensor_to_view(v: [f64; 3]) -> DVec3 {
    DVec3::new(-v[0], -v[2], -v[1])
}

fn moving_average(v: &[f64], r: usize) -> Vec<f64> {
    let mut sums = Vec::with_capacity(v.len() + 1);
    sums.push(0.0);
    for x in v {
        sums.push(sums.last().unwrap() + x);
    }
    (0..v.len())
        .map(|i| {
            let (a, b) = (i.saturating_sub(r), (i + r + 1).min(v.len()));
            (sums[b] - sums[a]) / (b - a) as f64
        })
        .collect()
}

#[cfg(test)]
mod test {
    use super::*;

    /// The video starts with the first exposure after the jump; without a jump nothing is known.
    #[test]
    fn offset_from_the_times() {
        let list = |times: &[f64]| -> Vec<Exposure> { times.iter().map(|&ms| Exposure { ms, duration: 0.001 }).collect() };
        let jump = list(&[1785.0, 1818.0, 1851.0, 2922.0, 2955.0, 2989.0]);
        assert_eq!(offset_from_exposures(&jump), Some(1137.0 + AFTER_FIRST_FRAME_MS));
        assert_eq!(offset_from_exposures(&list(&[1785.0, 1818.0, 1851.0])), None);
        assert_eq!(offset_from_exposures(&[]), None);
        // a jump later on is not the start
        let mut late: Vec<f64> = (0..40).map(|i| 1785.0 + 33.0 * i as f64).collect();
        late[30..].iter_mut().for_each(|t| *t += 1000.0);
        assert_eq!(offset_from_exposures(&list(&late)), None);
    }

    fn close(a: DVec3, b: DVec3) -> bool {
        (a - b).length() < 1e-3
    }

    #[test]
    fn quaternions() {
        // 90° around y: z goes onto x (same direction as the shader yaw)
        let q = DQuat::from_scaled_axis(DVec3::new(0.0, std::f64::consts::FRAC_PI_2, 0.0));
        assert!(close(q * DVec3::Z, DVec3::X));
        let v = DVec3::new(0.3, 0.2, 1.0).normalize();
        let q = DQuat::from_rotation_arc(v, DVec3::Y);
        assert!(close(q * v, DVec3::Y));
        // antiparallel vectors: still a half turn
        let q = DQuat::from_rotation_arc(DVec3::Y, -DVec3::Y);
        assert!(close(q * DVec3::Y, -DVec3::Y));
    }

    /// The matrix sent to the shader: columns = rotated basis vectors (view → camera frame).
    #[test]
    fn shader_matrix_columns() {
        // 90° around y: x → -z, z → x
        let q = DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2);
        let m = DMat3::from_quat(q).as_mat3().to_cols_array_2d();
        let expect = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
        for c in 0..3 {
            for r in 0..3 {
                assert!((m[c][r] - expect[c][r]).abs() < 1e-6, "{m:?}");
            }
        }
        // locked mode at time 0 on a level still camera: identity
        let imu: Vec<ImuSample> = (0..200)
            .map(|i| ImuSample { ms: 2.0 * i as f64, acc: [0.0, 0.0, 1.0], gyro: [0.0; 3] })
            .collect();
        let c = Stabilizer::from_samples(&imu, 0.0).correction(0.0, Mode::Locked);
        for k in 0..3 {
            for r in 0..3 {
                assert!((c[k][r] - IDENTITY[k][r]).abs() < 1e-6, "{c:?}");
            }
        }
    }

    /// Camera still but tilted: the estimated horizon must stay level (up = +y).
    #[test]
    fn still_tilted_camera() {
        let sensor_up = DVec3::new(0.2, -0.22, 0.96).normalize().to_array();
        let imu: Vec<ImuSample> = (0..5000)
            .map(|i| ImuSample { ms: 1000.0 + 2.0 * i as f64, acc: sensor_up, gyro: [0.0; 3] })
            .collect();
        let s = Stabilizer::from_samples(&imu, 1000.0);
        for t in [0.0, 5.0, 9.9] {
            let c = s.correction(t, Mode::Horizon);
            // the view's up, brought into the camera frame, must match the measured up
            let view_up_in_camera = DVec3::new(c[1][0] as f64, c[1][1] as f64, c[1][2] as f64);
            assert!(close(view_up_in_camera, -sensor_to_view(sensor_up)), "t={t}: {view_up_in_camera:?}");
        }
    }

    /// A video that starts in a corner: for the first second the accelerometer also measures the
    /// sideways push (1.3 g, not tilted like the camera). The horizon must be right from the
    /// first frame, not only after the filter has corrected itself.
    #[test]
    fn straight_from_the_start() {
        let sensor_up = DVec3::new(0.2, -0.22, 0.96).normalize();
        let corner = (sensor_up + DVec3::new(0.8, 0.0, 0.0)).normalize() * 1.3;
        let imu: Vec<ImuSample> = (0..5000)
            .map(|i| {
                let acc = if i < 500 { corner } else { sensor_up };
                ImuSample { ms: 2.0 * i as f64, acc: acc.to_array(), gyro: [0.0; 3] }
            })
            .collect();
        let s = Stabilizer::from_samples(&imu, 0.0);
        let c = s.correction(0.0, Mode::Horizon);
        let view_up_in_camera = DVec3::new(c[1][0] as f64, c[1][1] as f64, c[1][2] as f64);
        assert!(close(view_up_in_camera, -sensor_to_view(sensor_up.to_array())), "{view_up_in_camera:?}");
    }

    /// A constant rotation around up must be followed by the orientation.
    #[test]
    fn rotation_around_up() {
        // 0.5 rad/s around sensor z (= view y) for 4 s
        let imu: Vec<ImuSample> = (0..2000)
            .map(|i| ImuSample { ms: 2.0 * i as f64, acc: [0.0, 0.0, 1.0], gyro: [0.0, 0.0, 0.5] })
            .collect();
        let s = Stabilizer::from_samples(&imu, 0.0);
        let c = s.correction(3.0, Mode::Locked);
        // +0.5 rad/s on sensor z = -0.5 rad/s around the view's up: after 3 s the camera
        // has turned by -1.5 rad, so the fixed view, seen from the camera, has turned by +1.5
        let forward = DVec3::new(c[2][0] as f64, c[2][1] as f64, c[2][2] as f64);
        let expected = DVec3::new(1.5f64.sin(), 0.0, 1.5f64.cos());
        assert!(close(forward, expected), "{forward:?} instead of {expected:?}");
    }
}

#[cfg(test)]
mod real_file_test {
    use super::*;
    use std::path::Path;

    /// Prints lean angle and turn rate over time, on a real file.
    /// `GYREX_VIDEO=... cargo test lean_in_corners -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn lean_in_corners() {
        let path = std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO");
        let t = Trailer::read(Path::new(&path)).unwrap().unwrap();
        let start = std::time::Instant::now();
        let s = Stabilizer::from_trailer(&t).unwrap();
        println!("calcolo in {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
        let duration = s.orientations.len() as f64 * s.step_ms / 1000.0;
        let mut pairs = Vec::new();
        let mut tt = 1.0;
        while tt < duration - 2.0 {
            let i = ((s.ms_video0 + tt * 1000.0 - s.ms0) / s.step_ms) as usize;
            let q = s.orientations[i];
            // lean: sideways tilt = how much the camera's right axis rises or falls
            let right = q * DVec3::X;
            let lean = right.y.asin().to_degrees();
            let forward = q * DVec3::Z;
            let pitch = forward.y.asin().to_degrees();
            // turn rate (degrees/s) from the smoothed heading
            let j = i + (0.5 * 1000.0 / s.step_ms) as usize;
            let turn = (s.heading[j] - s.heading[i]).to_degrees() / 0.5;
            pairs.push((lean, turn));
            if (tt as usize) % 5 == 0 && tt.fract() == 0.0 {
                println!("t {tt:5.1} s  piega {lean:6.1}°  beccheggio {pitch:6.1}°  virata {turn:6.1}°/s");
            }
            tt += 0.5;
        }
        let n = pairs.len() as f64;
        let (ml, mt) = pairs.iter().fold((0.0, 0.0), |a, c| (a.0 + c.0 / n, a.1 + c.1 / n));
        let cov: f64 = pairs.iter().map(|c| (c.0 - ml) * (c.1 - mt)).sum();
        let vl: f64 = pairs.iter().map(|c| (c.0 - ml).powi(2)).sum();
        let vt: f64 = pairs.iter().map(|c| (c.1 - mt).powi(2)).sum();
        println!("correlazione piega ↔ virata: {:+.2}", cov / (vl * vt).sqrt());
    }
}
