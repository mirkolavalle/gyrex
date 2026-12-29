//! Gyroscope stabilization: camera orientation over time and the correction rotation
//! to apply to the view (format of the samples in `trailer`, axes in [`sensor_to_view`]).

use crate::insta360::trailer::{ImuSample, Trailer};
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
/// Half-width of the moving average on the heading (s), for Horizon mode.
const HEADING_SMOOTHING: f64 = 0.6;

/// Camera orientation over time, computed once when the file is opened.
pub struct Stabilizer {
    /// When each IMU sample was taken (ms). The steps are not all the same: taking them for equal
    /// put the gyroscope up to 30 ms away from the image in a long video of an X3.
    times: Vec<f64>,
    /// Camera → world orientation (world: y up), one per IMU sample.
    orientations: Vec<DQuat>,
    /// Horizontal heading of the camera, already smoothed (radians, "unwrapped").
    heading: Vec<f64>,
    /// Heading at the start of the video (not smoothed), for Locked mode.
    initial_heading: f64,
    /// IMU milliseconds corresponding to video time 0.
    ms_video0: f64,
    /// IMU milliseconds in a millisecond of the video ([`Trailer::clock_scale`]).
    clock_scale: f64,
    /// How long the sensor takes to read a frame (ms), if known.
    readout_ms: Option<f64>,
}

/// Instants at which the camera motion during the readout of a frame is sampled.
pub const READOUT_STEPS: usize = 9;

/// How to turn the view to stabilize one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Correction {
    /// Rotation (3×3 column-major matrix) that takes a view direction into the camera frame,
    /// at the middle of the readout.
    pub rotation: [[f32; 3]; 3],
    /// Rolling shutter: how the camera frame at the middle of the readout is turned when each
    /// part of the image is read, from the first row to the last (rotation vectors, radians).
    /// `None` = the whole image treated as taken in one instant.
    pub readout: Option<[[f32; 3]; READOUT_STEPS]>,
}

impl Correction {
    /// The video as it is in the file.
    pub const NONE: Self = Self { rotation: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], readout: None };
}

/// Complementary filter (Mahony type) over `samples`, each with its time step in seconds
/// (negative to run backwards in time), from orientation `q`. `each` receives the orientation at the time of every
/// sample, that is halfway through its step; the orientation after the last one is returned.
fn run_filter<'a>(
    samples: impl Iterator<Item = (&'a ImuSample, f64)>,
    mut q: DQuat,
    mut each: impl FnMut(DQuat),
) -> DQuat {
    let mut bias = DVec3::ZERO;
    for (c, dt) in samples {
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
        let half_step = DQuat::from_scaled_axis(w * (dt / 2.0));
        q *= half_step;
        each(q);
        q = (q * half_step).normalize();
    }
    q
}

impl Stabilizer {
    /// `None` if the file has no gyroscope data, or does not tell when its first frame was taken:
    /// matched to the wrong instant, the gyroscope would shake the video instead of steadying it.
    pub fn from_trailer(t: &Trailer) -> Option<Self> {
        let imu = t.imu();
        if imu.len() < 100 {
            return None;
        }
        let ms_video0 = t.first_frame_ms()?;
        let known = imu[0].ms..=imu[imu.len() - 1].ms;
        known.contains(&ms_video0).then(|| Self {
            readout_ms: t.readout_ms(),
            clock_scale: t.clock_scale(),
            ..Self::from_samples(&imu, ms_video0)
        })
    }

    /// Whether the rolling shutter can be corrected.
    pub fn has_readout(&self) -> bool {
        self.readout_ms.is_some()
    }

    fn from_samples(imu: &[ImuSample], ms_video0: f64) -> Self {
        let last = imu.len() - 1;
        let step_ms = (imu[last].ms - imu[0].ms) / last as f64;
        // the time each sample stands for: from halfway to the one before to halfway to the next
        let dt = |i: usize| {
            let (a, b) = (i.saturating_sub(1), (i + 1).min(last));
            ((imu[b].ms - imu[a].ms) / (b - a) as f64).max(0.0) / 1000.0
        };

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
        let q0 = run_filter(imu.iter().enumerate().rev().map(|(i, c)| (c, -dt(i))), end, |_| {});
        let mut orientations = Vec::with_capacity(imu.len());
        run_filter(imu.iter().enumerate().map(|(i, c)| (c, dt(i))), q0, |q| orientations.push(q));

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
        let mut times: Vec<f64> = imu.iter().map(|c| c.ms).collect();
        // a clock that steps back for an instant: the search needs them in order
        for i in 1..times.len() {
            times[i] = times[i].max(times[i - 1]);
        }
        let i0 = times.partition_point(|ms| *ms <= ms_video0).saturating_sub(1);
        let initial_heading = raw[i0];

        Self { times, orientations, heading, initial_heading, ms_video0, clock_scale: 1.0, readout_ms: None }
    }

    /// The two samples around the IMU time `ms`: index of the first, and how far towards the
    /// second (0..1).
    fn samples_at(&self, ms: f64) -> (usize, f64) {
        let i = self.times.partition_point(|t| *t <= ms).saturating_sub(1).min(self.times.len() - 2);
        let (a, b) = (self.times[i], self.times[i + 1]);
        (i, if b > a { ((ms - a) / (b - a)).clamp(0.0, 1.0) } else { 0.0 })
    }

    /// Camera → world orientation at the IMU time `ms`.
    fn orientation(&self, ms: f64) -> DQuat {
        let (i, f) = self.samples_at(ms);
        // normalized lerp (with sign fix): fine between samples 2 ms apart
        self.orientations[i].lerp(self.orientations[i + 1], f)
    }

    /// How to stabilize the frame at video time `t` (seconds). `rolling_shutter`: also follow
    /// the motion of the camera while the sensor is read, if the file tells how long it takes.
    pub fn correction(&self, t: f64, mode: Mode, rolling_shutter: bool) -> Correction {
        if mode == Mode::Off {
            return Correction::NONE;
        }
        let ms = self.ms_video0 + t * 1000.0 * self.clock_scale;
        let (i, f) = self.samples_at(ms);
        let q = self.orientation(ms);
        let psi = match mode {
            Mode::Horizon => self.heading_at(i, f),
            _ => self.initial_heading,
        };
        // "virtual" level view with heading psi, then into the camera frame
        let virtual_view = DQuat::from_rotation_y(psi);
        let rotation = DMat3::from_quat(q.conjugate() * virtual_view).as_mat3().to_cols_array_2d();
        let readout = self.readout_ms.filter(|_| rolling_shutter).map(|duration| {
            std::array::from_fn(|k| {
                // from half the readout before the middle to half after
                let from_middle = k as f64 / (READOUT_STEPS - 1) as f64 - 0.5;
                let turned = self.orientation(ms + from_middle * duration).conjugate() * q;
                // the shorter way round: the two quaternions may have opposite signs
                let turned = if turned.w < 0.0 { -turned } else { turned };
                turned.to_scaled_axis().as_vec3().to_array()
            })
        });
        Correction { rotation, readout }
    }

    fn heading_at(&self, i: usize, f: f64) -> f64 {
        self.heading[i] * (1.0 - f) + self.heading[i + 1] * f
    }

    /// Degrees to add to the yaw of a direction of the `Horizon` view, at second `t`, to look the same way
    /// in the `Locked` one. Pitch and roll are the same in both.
    pub fn horizon_to_locked(&self, t: f64) -> f32 {
        let (i, f) = self.samples_at(self.ms_video0 + t * 1000.0 * self.clock_scale);
        (self.heading_at(i, f) - self.initial_heading).to_degrees() as f32
    }
}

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
        let c = Stabilizer::from_samples(&imu, 0.0).correction(0.0, Mode::Locked, false).rotation;
        for k in 0..3 {
            for r in 0..3 {
                assert!((c[k][r] - Correction::NONE.rotation[k][r]).abs() < 1e-6, "{c:?}");
            }
        }
    }

    /// Camera turning steadily to the right: the first row was read before the middle one, with
    /// the camera still turned to the left of there, so what is ahead was further to the right.
    #[test]
    fn rolling_shutter_rows() {
        let speed = 2.0; // rad/s around the view's y, which is -z of the sensor
        let imu: Vec<ImuSample> = (0..1000)
            .map(|i| ImuSample { ms: 2.0 * i as f64, acc: [0.0, 0.0, 1.0], gyro: [0.0, 0.0, -speed] })
            .collect();
        let still = Stabilizer::from_samples(&imu, 0.0);
        assert_eq!(still.correction(1.0, Mode::Horizon, true).readout, None);
        let s = Stabilizer { readout_ms: Some(20.0), ..still };
        assert_eq!(s.correction(1.0, Mode::Horizon, false).readout, None);
        assert_eq!(s.correction(1.0, Mode::Off, true), Correction::NONE);
        let rows = s.correction(1.0, Mode::Horizon, true).readout.unwrap();
        for (k, r) in rows.iter().enumerate() {
            let from_middle = (k as f32 / 8.0 - 0.5) * 0.020;
            assert!((r[1] + 2.0 * from_middle).abs() < 1e-5 && r[0].abs() < 1e-5 && r[2].abs() < 1e-5, "row {k}: {r:?}");
        }
        let ahead_in_first_row = DQuat::from_scaled_axis(DVec3::from(rows[0].map(f64::from))) * DVec3::Z;
        assert!(ahead_in_first_row.x > 0.0);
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
            let c = s.correction(t, Mode::Horizon, false).rotation;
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
        let c = s.correction(0.0, Mode::Horizon, false).rotation;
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
        let c = s.correction(3.0, Mode::Locked, false).rotation;
        // +0.5 rad/s on sensor z = -0.5 rad/s around the view's up: after 3 s the camera
        // has turned by -1.5 rad, so the fixed view, seen from the camera, has turned by +1.5
        let forward = DVec3::new(c[2][0] as f64, c[2][1] as f64, c[2][2] as f64);
        let expected = DVec3::new(1.5f64.sin(), 0.0, 1.5f64.cos());
        assert!(close(forward, expected), "{forward:?} instead of {expected:?}");
    }

    /// The same direction has the same place in the camera frame, whichever of the two views it is given in.
    #[test]
    fn from_a_view_to_the_other() {
        let imu: Vec<ImuSample> = (0..5000)
            .map(|i| ImuSample { ms: 2.0 * i as f64, acc: [0.1, 0.0, 1.0], gyro: [0.0, 0.0, if i < 2000 { 0.1 } else { 1.0 }] })
            .collect();
        let s = Stabilizer::from_samples(&imu, 0.0);
        let to_camera = |t, mode, yaw: f32| {
            let rotation = glam::Mat3::from_cols_array_2d(&s.correction(t, mode, false).rotation);
            rotation * (glam::Quat::from_rotation_y(yaw.to_radians()) * glam::Vec3::new(0.0, 0.3, 1.0).normalize())
        };
        for t in [0.0, 3.0, 5.0, 8.0] {
            let turned = s.horizon_to_locked(t);
            assert!((to_camera(t, Mode::Horizon, 20.0) - to_camera(t, Mode::Locked, 20.0 + turned)).length() < 1e-4, "{t}: {turned}");
        }
        assert!(s.horizon_to_locked(8.0).abs() > 90.0);
    }

    /// Samples taken at uneven times: the orientation must be the one of the moment asked for.
    #[test]
    fn uneven_steps() {
        // half a turn per second around up, for 60 s; every other second has fewer samples
        let turn = std::f64::consts::PI;
        let mut ms = 1000.0;
        let mut imu = Vec::new();
        while ms < 61_000.0 {
            // up is -acc, and sensor_to_view turns -z into y
            imu.push(ImuSample { ms, acc: [0.0, 0.0, 1.0], gyro: [0.0, 0.0, -turn] });
            ms += if ((ms / 1000.0) as u64).is_multiple_of(2) { 1.0 } else { 1.7 };
        }
        let s = Stabilizer::from_samples(&imu, 1000.0);
        let heading = |ms: f64| {
            let f = s.orientation(ms) * DVec3::Z;
            f.x.atan2(f.z)
        };
        let h0 = heading(1000.0);
        for t in [500.0, 7_300.0, 20_100.0, 31_900.0, 58_000.0] {
            let turned = (heading(1000.0 + t) - h0 - turn * t / 1000.0 + turn).rem_euclid(2.0 * turn) - turn;
            assert!(turned.abs() < 0.004, "{t} ms: {turned}");
        }
        // and a video that runs a little slower than the clock of the gyroscope
        let slow = Stabilizer { clock_scale: 1.001, ..s };
        let (a, b) = (slow.correction(10.0, Mode::Locked, false), slow.orientation(1000.0 + 10_010.0));
        let expected = DMat3::from_quat(b.conjugate() * DQuat::from_rotation_y(slow.initial_heading)).as_mat3().to_cols_array_2d();
        assert_eq!(a.rotation, expected);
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
        let duration = s.orientations.len() as f64 * (s.times[1] - s.times[0]) / 1000.0;
        let mut pairs = Vec::new();
        let mut tt = 1.0;
        while tt < duration - 2.0 {
            let i = ((s.ms_video0 + tt * 1000.0 - s.times[0]) / (s.times[1] - s.times[0])) as usize;
            let q = s.orientations[i];
            // lean: sideways tilt = how much the camera's right axis rises or falls
            let right = q * DVec3::X;
            let lean = right.y.asin().to_degrees();
            let forward = q * DVec3::Z;
            let pitch = forward.y.asin().to_degrees();
            // turn rate (degrees/s) from the smoothed heading
            let j = i + (0.5 * 1000.0 / (s.times[1] - s.times[0])) as usize;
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
