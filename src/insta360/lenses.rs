//! Geometry of the two lenses.
//!
//! When the file has it, everything comes from the factory calibration in the info record
//! (`0x101`). The shape of each lens: the "unified omnidirectional" model of C. Mei (the one of
//! OpenCV's `omnidir`), with ξ, focal lengths, center and distortion, referred to the whole sensor. The rotation between the lenses: the three angles of each one
//! (`factory_back_rotation`). Without the factory calibration: equidistant model with scale and
//! rotation measured on a ONE X2 and the centers of the short calibration.

use crate::insta360::trailer::{ID_INFO, SensorCrop, Trailer};
use glam::{Mat3, Vec2, Vec3};

/// Reference frame of the equidistant measurements (X2 4K).
const REF_WIDTH: f32 = 3840.0;
/// Pixels per radian (equidistant model), measured on a ONE X2.
const F_FRONT: f32 = 590.4;
const F_BACK: f32 = 575.2;
/// Rotation of the back lens relative to the front one (degrees, around x, y, z
/// applied in this order), measured on a ONE X2 with the equidistant model.
const BACK_ROTATION_DEG: [f32; 3] = [0.46, 0.10, 1.40];
/// The factory angles describe small imperfections: a bigger rotation between the lenses would mean
/// that a camera writes them in another way, and then they are not used.
const MAX_ROTATION_DEG: f32 = 5.0;
/// Part of each lens's square of the sensor used by the video, for files that do not say
/// it (field 27 of the info record): the X2's, the central 2880 of 3040 pixels (found by
/// measurement first, then read in the files).
const DEFAULT_SENSOR_CROP: f32 = 2880.0 / 3040.0;

/// Where the geometry comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// Factory calibration of the camera.
    Factory,
    /// Values measured on a ONE X2 (the file has no factory calibration we can read).
    Default,
}

/// One lens, in texture coordinates (0..1 over the whole frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub center: [f32; 2],
    /// Focal length (Mei) or scale per radian (equidistant), divided by width and height.
    pub focal: [f32; 2],
    /// Mei's ξ; 0 = equidistant model (distance from the center proportional to the angle).
    pub xi: f32,
    /// Mei only.
    pub distortion: Distortion,
}

/// How a lens departs from the ideal projection, on the normalized plane (x right, y down, r² =
/// x² + y²). The older cameras write only k1 k2 k3 and p1 p2: the rest is 0.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Distortion {
    /// k1, k2, k3, k4.
    pub radial: [f32; 4],
    /// p1, p2 as in OpenCV, then how much each of them grows with r².
    pub tangential: [f32; 4],
    /// Thin prism: shift along x with r² and with r⁴, then along y with r² and with r⁴.
    pub prism: [f32; 4],
}

impl Distortion {
    /// Moves a point of the normalized plane.
    fn apply(&self, x: f32, y: f32) -> (f32, f32) {
        let ([k1, k2, k3, k4], [p1, p2, g1, g2], [sx1, sx2, sy1, sy2]) = (self.radial, self.tangential, self.prism);
        let r2 = x * x + y * y;
        let radial = 1.0 + r2 * (k1 + r2 * (k2 + r2 * (k3 + r2 * k4)));
        let (p1, p2) = (p1 + r2 * g1, p2 + r2 * g2);
        (
            x * radial + 2.0 * p1 * x * y + p2 * (r2 + 2.0 * x * x) + r2 * (sx1 + r2 * sx2),
            y * radial + p1 * (r2 + 2.0 * y * y) + 2.0 * p2 * x * y + r2 * (sy1 + r2 * sy2),
        )
    }
}

/// Geometry of both lenses, for the shader and the CPU (seam, thumbnails).
#[derive(Clone, Copy, Debug)]
pub struct Lenses {
    pub front: Lens,
    pub back: Lens,
    /// Rotation of the back lens, column-major.
    pub back_rotation: Mat3,
    pub source: Source,
}

impl Lenses {
    /// Ideal geometry: centers in the middle of the circles.
    pub fn nominal(width: f32, height: f32) -> Self {
        Self::equidistant([0.75 * width, 0.5 * height], [0.25 * width, 0.5 * height], width, height)
    }

    /// Factory calibration if present; otherwise equidistant with the centers of the short
    /// calibration; otherwise nominal geometry.
    pub fn from_trailer(t: Option<&Trailer>, width: f32, height: f32) -> Self {
        let info = t.and_then(|t| t.record(ID_INFO));
        let crop = t.and_then(Trailer::sensor_crop);
        if let Some(l) = info.and_then(|info| factory(info, crop, width, height)) {
            return l;
        }
        match info.and_then(|info| calibration_centers(info, width, height)) {
            Some((front, back)) => Self::equidistant(front, back, width, height),
            None => Self::nominal(width, height),
        }
    }

    /// Texture coordinates (0..1) where one lens sees the camera direction `d`:
    /// the same projection as `lens_uv` in view360.wgsl. Directions a lens cannot see
    /// (well behind it) give coordinates outside 0..1.
    pub fn uv(&self, d: Vec3, front: bool) -> Vec2 {
        let (dd, l) = if front {
            (d, &self.front)
        } else {
            // the back lens looks towards -z (x and z mirrored), with a small rotation of its own
            (self.back_rotation * Vec3::new(-d.x, d.y, -d.z), &self.back)
        };
        if l.xi <= 0.0 {
            let theta = dd.z.clamp(-1.0, 1.0).acos();
            let phi = dd.y.atan2(dd.x);
            return Vec2::new(l.center[0] + l.focal[0] * theta * phi.cos(), l.center[1] - l.focal[1] * theta * phi.sin());
        }
        // Mei, in the lens frame of OpenCV (x right, y down, z forward). Beyond the angle
        // where cos θ = −1/ξ (~125° from the axis) the projection folds back: not visible.
        if 1.0 + l.xi * dd.z <= 0.0 {
            return Vec2::splat(-1.0);
        }
        let denominator = dd.z + l.xi;
        let (xd, yd) = l.distortion.apply(dd.x / denominator, -dd.y / denominator);
        Vec2::new(l.center[0] + l.focal[0] * xd, l.center[1] + l.focal[1] * yd)
    }

    fn equidistant(front: [f32; 2], back: [f32; 2], width: f32, height: f32) -> Self {
        let k = width / REF_WIDTH; // the scales are measured on 4K
        let lens = |c: [f32; 2], f: f32| Lens {
            center: [c[0] / width, c[1] / height],
            focal: [f * k / width, f * k / height],
            xi: 0.0,
            distortion: Distortion::default(),
        };
        Self {
            front: lens(front, F_FRONT),
            back: lens(back, F_BACK),
            back_rotation: rotation_xyz(BACK_ROTATION_DEG),
            source: Source::Default,
        }
    }
}

/// Looks in the info record for the calibration "2_r_cx_cy_a_b_c_r_cx_cy_a_b_c_W_H…" and returns
/// the centers (front, back) scaled to the frame. The first lens is the back one (left
/// half), the second the front one (right half).
fn calibration_centers(info: &[u8], width: f32, height: f32) -> Option<([f32; 2], [f32; 2])> {
    for v in numbers(info) {
        // short form: 2, (r, cx, cy, 3 angles) × 2, width, height
        if v.len() >= 15 && v[0] == 2.0 && v[13] > 0.0 && v[14] > 0.0 {
            let (kx, ky) = (width / v[13], height / v[14]);
            let back = [v[2] * kx, v[3] * ky];
            let front = [v[8] * kx, v[9] * ky];
            return Some((front, back));
        }
    }
    None
}

/// Values per lens in the two forms of the factory calibration. Both start with ξ, fx, fy, cx, cy,
/// 3 angles, 3 translations and end with sensor width and height and one more value. In between:
/// k1 k2 k3 p1 p2 in the short one (ONE X2, X3, X4, X5), the values of `long_distortion` in the
/// long one (X5, and the only one of the X6).
const SHORT: usize = 19;
const LONG: usize = 27;

/// The distortion in the long form, from its 13 values. Which value is which was checked on an X5,
/// that writes both forms: of all the possible orders of the last 8 this is the one that agrees
/// best with the short form; and on far objects seen by both lenses of an X6.
fn long_distortion(v: &[f32]) -> Distortion {
    Distortion {
        radial: [v[0], v[1], v[2], v[3]],
        // v[4] is always 0
        tangential: [v[6], v[5], v[8], v[7]],
        prism: [v[9], v[11], v[10], v[12]],
    }
}

/// Factory calibration (Mei model) from the info record, mapped from the sensor to a
/// `width`×`height` video with the part of the sensor the file says (`crop`).
fn factory(info: &[u8], crop: Option<SensorCrop>, width: f32, height: f32) -> Option<Lenses> {
    let texts: Vec<Vec<f32>> = numbers(info).collect();
    // the long form first, where there are both
    for (n, v) in [LONG, SHORT].iter().flat_map(|n| texts.iter().map(move |v| (*n, v))) {
        // "2", two lenses, one more value: exactly
        if v.len() != 2 + 2 * n || v[0] != 2.0 {
            continue;
        }
        let lenses = [&v[1..1 + n], &v[1 + n..1 + 2 * n]];
        let sensor = |l: &[f32]| [l[n - 3], l[n - 2]];
        // ξ is small (the other long form starts with a radius in pixels); same sensor for both
        let valid = |l: &[f32]| l[0] > 0.0 && l[0] < 10.0 && l[1] > 0.0 && l[2] > 0.0 && sensor(l).iter().all(|s| *s > 0.0);
        if !lenses.iter().all(|l| valid(l)) || sensor(lenses[0]) != sensor(lenses[1]) {
            continue;
        }
        let [sensor_w, sensor_h] = sensor(lenses[0]);
        // each lens has a square of the sensor; the video uses its central part, scaled to
        // half the video width
        let (side, side_y, used, used_y) = match crop {
            Some(c) => (c.lens[0] as f32, c.lens[1] as f32, c.used[0] as f32, c.used[1] as f32),
            None => (sensor_w / 2.0, sensor_h, sensor_w / 2.0 * DEFAULT_SENSOR_CROP, sensor_h * DEFAULT_SENSOR_CROP),
        };
        let (scale_x, scale_y) = (width / 2.0 / used, height / used_y);
        // the first lens is the back one (left half)
        let angles = |l: &[f32]| [l[5], l[6], l[7]];
        let mut front = None;
        let mut back = None;
        for l in lenses {
            let is_front = l[3] > sensor_w / 2.0;
            let (sensor_x0, video_x0) = if is_front { (side, width / 2.0) } else { (0.0, 0.0) };
            let lens = Lens {
                center: [
                    ((l[3] - sensor_x0 - (side - used) / 2.0) * scale_x + video_x0) / width,
                    (l[4] - (side_y - used_y) / 2.0) * scale_y / height,
                ],
                focal: [l[1] * scale_x / width, l[2] * scale_y / height],
                xi: l[0],
                distortion: if n == LONG {
                    long_distortion(&l[11..24])
                } else {
                    Distortion { radial: [l[11], l[12], l[13], 0.0], tangential: [l[14], l[15], 0.0, 0.0], prism: [0.0; 4] }
                },
            };
            if is_front { front = Some(lens) } else { back = Some(lens) }
        }
        return Some(Lenses {
            front: front?,
            back: back?,
            back_rotation: factory_back_rotation(angles(lenses[1]), angles(lenses[0])),
            source: Source::Factory,
        });
    }
    None
}

/// Rotation of the back lens relative to the front one, from the three factory angles of each
/// (degrees). Each lens is turned by them around x, y and z, starting from its place in the camera:
/// the front one looks forward, the back one is turned half a turn around x. The third angle
/// includes how the sensor is mounted (ONE X2: 0° and 180°, X3 and X5: 90° both), which cancels out
/// between the two. Order and signs were found by comparing all the possible ones with the distant
/// objects that both lenses see, in videos of a ONE X2 and an X5.
fn factory_back_rotation(front: [f32; 3], back: [f32; 3]) -> Mat3 {
    let turned = |[a, b, c]: [f32; 3]| {
        let [a, b, c] = [-a, b, c].map(f32::to_radians);
        Mat3::from_rotation_x(a) * Mat3::from_rotation_y(b) * Mat3::from_rotation_z(c)
    };
    let half_turn = std::f32::consts::PI;
    let from_front = turned(back) * Mat3::from_rotation_x(half_turn) * turned(front).transpose();
    // `uv` mirrors x and z before applying it (half a turn around y)
    let rotation = from_front * Mat3::from_rotation_y(half_turn);
    let angle = ((rotation.x_axis.x + rotation.y_axis.y + rotation.z_axis.z - 1.0) / 2.0).clamp(-1.0, 1.0).acos();
    if angle.to_degrees() > MAX_ROTATION_DEG { Mat3::IDENTITY } else { rotation }
}

/// The texts made of numbers separated by '_' in the info record, as lists of numbers.
fn numbers(info: &[u8]) -> impl Iterator<Item = Vec<f32>> + '_ {
    let text = String::from_utf8_lossy(info).into_owned();
    let candidates: Vec<Vec<f32>> = text
        .split(|c: char| !(c.is_ascii_digit() || c == '_' || c == '.' || c == '-'))
        .map(|candidate| candidate.split('_').filter_map(|s| s.parse().ok()).collect())
        .collect();
    candidates.into_iter()
}

/// Matrix of rotations around x, then y, then z (fixed axes): R = Rz(c) · Ry(b) · Rx(a).
pub fn rotation_xyz(degrees: [f32; 3]) -> Mat3 {
    let [a, b, c] = degrees.map(f32::to_radians);
    Mat3::from_rotation_z(c) * Mat3::from_rotation_y(b) * Mat3::from_rotation_x(a)
}

#[cfg(test)]
mod test {
    use super::*;

    /// The calibration texts of a ONE X2 (record `0x101`).
    const X2_INFO: &[u8] = b"\x2a\x6f2_1483.310_1528.160_1523.160_0.579_-0.166_179.792_1478.630_4554.160_1541.780_-0.641_-0.328_1.322_6080_3040_3113\x00\xb2\x03\x95\x022_1482.120_1527.310_1523.020_0.699_-0.284_179.758_0.000000_0.000000_0.000000_1.00000000_-0.15308382_0.27284628_-0.11250454_6080_3040_41_1477.230_4554.950_1541.920_-0.760_-0.483_1.356_0.000177_-0.006521_-0.021821_1.00000000_-0.15358973_0.27235246_-0.11193087_6080_3040_41_134144\x00\xb2\x03\xd1\x022_1.728590_2325.480_2325.360_1526.540_1527.350_0.937_-0.293_179.697_0.000000_0.000000_0.000000_0.23027499_-0.15056542_-0.97466505_-0.00145688_0.00012807_6080_3040_41_1.728590_2315.330_2315.370_4555.790_1537.970_-1.005_-0.554_1.400_0.000257_-0.001630_-0.021360_0.24333988_-0.24176076_-0.79831713_0.00123597_-0.00031697_6080_3040_41_199680\x00";

    #[test]
    fn centers_from_text() {
        let (front, back) = calibration_centers(X2_INFO, 3840.0, 1920.0).unwrap();
        assert!((front[0] - 2876.3).abs() < 0.2 && (front[1] - 973.8).abs() < 0.2, "{front:?}");
        assert!((back[0] - 965.2).abs() < 0.2 && (back[1] - 962.0).abs() < 0.2, "{back:?}");
    }

    /// Pixels of a few directions, computed by a separate script (the one that validated the
    /// model) with the same calibration and rotation.
    #[test]
    fn factory_model_as_measured() {
        // the crop as written in the X2's files: the same as the default
        let crop = SensorCrop { lens: [3040, 3040], used: [2880, 2880] };
        let mut l = factory(X2_INFO, Some(crop), 3840.0, 1920.0).expect("factory calibration");
        // the script used the rotation measured on the images
        l.back_rotation = rotation_xyz([0.554, 0.496, 1.247]);
        let default = factory(X2_INFO, None, 3840.0, 1920.0).unwrap();
        assert_eq!((l.front, l.back), (default.front, default.back));
        assert_eq!(l.source, Source::Factory);
        let cases = [
            ([0.0, 0.0, 1.0], [2877.193, 971.980], None),
            ([1.0, 0.0, 0.0], [3791.478, 972.618], Some([50.734, 984.036])),
            ([0.0, 1.0, 0.0], [2877.030, 59.104], Some([944.592, 49.329])),
            // the back lens checked at 90° (the seam); these are in front, beyond what it can see
            ([0.6007, 0.3004, 0.7409], [3258.609, 781.392], None),
            ([-0.5011, 0.2004, 0.8419], [2573.213, 850.479], None),
        ];
        for (d, front, back) in cases {
            let d = Vec3::from(d).normalize();
            let px = |uv: Vec2| [uv.x * 3840.0, uv.y * 1920.0];
            let f = px(l.uv(d, true));
            assert!((f[0] - front[0]).abs() < 0.05 && (f[1] - front[1]).abs() < 0.05, "{d}: {f:?} / {front:?}");
            if let Some(back) = back {
                let b = px(l.uv(d, false));
                assert!((b[0] - back[0]).abs() < 0.05 && (b[1] - back[1]).abs() < 0.05, "{d}: {b:?} / {back:?}");
            }
        }
        // straight behind the back lens: not visible
        let behind = l.uv(Vec3::Z, false);
        assert!(behind.x < 0.0 && behind.y < 0.0);
    }

    /// The long form, the only one of the X6 (made-up lenses): pixels computed by a separate script,
    /// for a video of 7680×3840.
    #[test]
    fn long_form() {
        let info = b"2_2.4_7200_7210_3860_3880_0.3_0_89.6_0_0_0_1.28_-0.8_1.15_12_0_0.0008_0.0009_-0.009_0.004_-0.001_-0.002_0.0037_-0.036_15488_7744_193_2.4_7190_7195_11620_3878_0.1_0_89.6_0_0_-0.03_1.27_-0.7_-0.66_19_0_0.0005_0.002_0.004_0.0018_0.0003_-0.002_-0.012_-0.019_15488_7744_193_394240";
        let crop = SensorCrop { lens: [7744, 7744], used: [7680, 7680] };
        let l = factory(info, Some(crop), 7680.0, 3840.0).expect("factory calibration");
        assert_eq!(l.source, Source::Factory);
        let cases = [
            ([0.0, 0.0, 1.0], [5762.0, 1923.0]),
            ([1.0, 0.0, 0.0], [7580.388, 1921.135]),
            ([0.0, 1.0, 0.0], [5761.632, 105.495]),
            ([0.6, -0.5, 0.3], [6827.362, 2810.647]),
        ];
        for (d, expected) in cases {
            let uv = l.uv(Vec3::from(d).normalize(), true);
            let found = [uv.x * 7680.0, uv.y * 3840.0];
            assert!((found[0] - expected[0]).abs() < 0.05 && (found[1] - expected[1]).abs() < 0.05, "{found:?} / {expected:?}");
        }
    }

    /// The factory angles of three cameras, whose sensors are mounted in different ways.
    #[test]
    fn rotation_from_the_factory_angles() {
        let cases = [
            // ONE X2, X3, X5: front angles, back angles, expected rotation around x, y, z
            ([-1.005, -0.554, 1.400], [0.937, -0.293, 179.697], [0.06, 0.28, 1.09]),
            ([0.033, -0.117, 90.268], [-0.032, -0.132, 90.087], [0.0, -0.02, 0.36]),
            ([-0.391, -0.355, 89.578], [0.402, -0.432, 90.003], [-0.01, -0.08, -0.42]),
        ];
        for (front, back, expected) in cases {
            let r = factory_back_rotation(front, back);
            // small angles: the rotation vector is in the antisymmetric part
            let found = [r.y_axis.z - r.z_axis.y, r.z_axis.x - r.x_axis.z, r.x_axis.y - r.y_axis.x].map(|v| (v / 2.0).to_degrees());
            for (f, e) in found.iter().zip(expected) {
                assert!((f - e).abs() < 0.03, "{found:?} / {expected:?}");
            }
        }
        // angles written in some other way: not used
        assert_eq!(factory_back_rotation([0.0, 0.0, 0.0], [0.0, 0.0, 90.0]), Mat3::IDENTITY);
    }

    #[test]
    fn without_factory_equidistant() {
        let short = b"\x2a\x6f2_1483.310_1528.160_1523.160_0.579_-0.166_179.792_1478.630_4554.160_1541.780_-0.641_-0.328_1.322_6080_3040_3113\x00";
        assert!(factory(short, None, 3840.0, 1920.0).is_none());
        let n = Lenses::nominal(3840.0, 1920.0);
        assert_eq!(n.front.center[0], 0.75);
        assert_eq!(n.back.center[0], 0.25);
        assert_eq!(n.source, Source::Default);
    }

    #[test]
    fn small_rotation() {
        let r = rotation_xyz([0.0, 0.0, 90.0]);
        // 90° around z: x goes onto y
        assert!((r.x_axis.y - 1.0).abs() < 1e-6 && r.x_axis.x.abs() < 1e-6);
    }
}
