//! The picture around a subject: a square view centred on it, level and with the two lenses
//! joined, so the seam, the ±180° edge and the distortion of the lenses do not disturb the tracker.

use std::thread;

use glam::{Mat3, Vec2, Vec3};

use crate::insta360::lenses::Lenses;
use crate::insta360::stabilization::{Correction, Mode, READOUT_STEPS, Stabilizer};
use crate::media::video::{Frame, LENS_DEGREES};

/// Red, green and blue, 0–255.
pub(super) type Rgb = [f32; 3];

/// Between these angles from the front axis the front lens fades into the back one.
const SEAM_START: f32 = 86.0;
const SEAM_WIDTH: f32 = 8.0;
/// Where the lenses see each point is computed at the corners of squares of this many pixels; it
/// changes so smoothly that the points in between can be taken from them.
const SQUARE: usize = 4;

/// At most this many samples across a pixel of the picture: a frame with more detail is not used better.
const SAMPLES: f32 = 4.0;

/// What it takes to look in any direction of a frame, as the player does.
pub struct Scene {
    pub lenses: Lenses,
    pub stabilizer: Option<Stabilizer>,
    pub mode: Mode,
    pub rolling_shutter: bool,
}

impl Scene {
    fn correction(&self, time: f64) -> Correction {
        self.stabilizer.as_ref().map_or(Correction::NONE, |s| s.correction(time, self.mode, self.rolling_shutter))
    }

    /// A square of `side` pixels and `degrees` degrees around the direction (yaw, pitch), made by
    /// this many `threads`.
    pub(super) fn crop(&self, frame: &Frame, (yaw, pitch): (f32, f32), degrees: f32, side: usize, threads: usize) -> Vec<Rgb> {
        let correction = self.correction(frame.time);
        let to_camera = Mat3::from_cols_array_2d(&correction.rotation);
        let to_world = turn(yaw, pitch);
        let step = degrees / side as f32;
        let half = side as f32 / 2.0;
        // several samples per pixel where the picture is shrunk; roughly the frame's pixels per degree
        let in_frame = frame.width as f32 / (2.0 * LENS_DEGREES);
        let samples = (in_frame * step).ceil().clamp(1.0, SAMPLES) as usize;
        let across = side.div_ceil(SQUARE) + 1;
        let corners: Vec<Corner> = (0..across * across)
            .map(|i| {
                let (x, y) = ((i % across * SQUARE) as f32, (i / across * SQUARE) as f32);
                let d = to_camera * (to_world * offset((x - half) * step, (half - y) * step));
                Corner {
                    angle: d.z.clamp(-1.0, 1.0).acos().to_degrees(),
                    front: self.uv(d, true, correction.readout.as_ref()),
                    back: self.uv(d, false, correction.readout.as_ref()),
                }
            })
            .collect();
        let mut out = vec![[0.0; 3]; side * side];
        let fill = |pixels: &mut [Rgb], top: usize| {
            for (i, pixel) in pixels.iter_mut().enumerate() {
                let (x, y) = (i % side, top + i / side);
                let first = y / SQUARE * across + x / SQUARE;
                let square = [first, first + 1, first + across, first + across + 1].map(|c| corners[c]);
                let inside = |v: usize| ((v % SQUARE) as f32 + 0.5) / SQUARE as f32;
                *pixel = sample(frame, &square, inside(x), inside(y), samples);
            }
        };
        let rows = side.div_ceil(threads);
        thread::scope(|scope| {
            let mut parts = out.chunks_mut(rows * side).enumerate();
            let first = parts.next();
            for (n, part) in parts {
                let fill = &fill;
                scope.spawn(move || fill(part, n * rows));
            }
            if let Some((_, part)) = first {
                fill(part, 0);
            }
        });
        out
    }

    /// Where a lens sees a direction, at the instant in which that row was read (`lens_uv_moving`
    /// in view360.wgsl).
    fn uv(&self, d: Vec3, front: bool, readout: Option<&[[f32; 3]; READOUT_STEPS]>) -> Vec2 {
        let mut at = self.lenses.uv(d, front);
        if let Some(steps) = readout {
            for _ in 0..2 {
                let row = at.y.clamp(0.0, 1.0) * (READOUT_STEPS - 1) as f32;
                let i = (row as usize).min(READOUT_STEPS - 2);
                let turned = Vec3::from(steps[i]).lerp(Vec3::from(steps[i + 1]), row - i as f32);
                let c = turned.cross(d);
                at = self.lenses.uv(d + c + 0.5 * turned.cross(c), front);
            }
        }
        at
    }
}

/// Pixels per degree of a frame that a square of `side` pixels and `degrees` degrees can use.
pub(super) fn detail(degrees: f32, side: usize) -> f32 {
    SAMPLES * side as f32 / degrees
}

/// Where the two lenses see a point, and how far it is from the front axis (degrees).
#[derive(Clone, Copy)]
struct Corner {
    angle: f32,
    front: Vec2,
    back: Vec2,
}

impl Corner {
    /// A point inside a square (0..1 to the right and down), from its four corners.
    fn between([a, b, c, d]: &[Self; 4], x: f32, y: f32) -> Self {
        let mix = |a: f32, b: f32| a + x * (b - a);
        let (top, bottom) = (mix(a.angle, b.angle), mix(c.angle, d.angle));
        Self {
            angle: top + y * (bottom - top),
            front: a.front.lerp(b.front, x).lerp(c.front.lerp(d.front, x), y),
            back: a.back.lerp(b.back, x).lerp(c.back.lerp(d.back, x), y),
        }
    }
}

/// The colour of the frame in the pixel around a point of a square, from `samples` × `samples` points
/// (half as many for the colour planes, which are half as large).
fn sample(frame: &Frame, square: &[Corner; 4], x: f32, y: f32, samples: usize) -> Rgb {
    let middle = Corner::between(square, x, y);
    let s = ((middle.angle - SEAM_START) / SEAM_WIDTH).clamp(0.0, 1.0);
    let front = 1.0 - s * s * (3.0 - 2.0 * s);
    let (right, down) = (Corner::between(square, x + 1.0, y), Corner::between(square, x, y + 1.0));
    let mut yuv = [0.0f32; 3];
    for (weight, at, right, down) in
        [(front, middle.front, right.front, down.front), (1.0 - front, middle.back, right.back, down.back)]
    {
        if weight <= 0.0 {
            continue;
        }
        // one pixel to the right and one down
        let (right, down) = ((right - at) / SQUARE as f32, (down - at) / SQUARE as f32);
        let mean = |data: &[u8], width: usize, height: usize, n: usize| {
            let from_middle = |k: usize| (k as f32 + 0.5) / n as f32 - 0.5;
            let points = (0..n * n).map(|k| at + right * from_middle(k % n) + down * from_middle(k / n));
            points.map(|p| plane(data, width, height, p)).sum::<f32>() / (n * n) as f32
        };
        let (cw, ch, half) = (frame.chroma_width(), frame.chroma_height(), samples.div_ceil(2));
        yuv[0] += weight * mean(&frame.y, frame.width, frame.height, samples);
        yuv[1] += weight * mean(&frame.u, cw, ch, half);
        yuv[2] += weight * mean(&frame.v, cw, ch, half);
    }
    to_rgb(yuv, frame.full_range, frame.bt709)
}

/// Bilinear read of a plane at texture coordinates (0..1).
fn plane(data: &[u8], width: usize, height: usize, at: Vec2) -> f32 {
    let x = (at.x * width as f32 - 0.5).clamp(0.0, width as f32 - 1.001);
    let y = (at.y * height as f32 - 0.5).clamp(0.0, height as f32 - 1.001);
    let (x0, y0) = (x as usize, y as usize);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let i = y0 * width + x0;
    let row = |i: usize| f32::from(data[i]) * (1.0 - fx) + f32::from(data[i + 1]) * fx;
    row(i) * (1.0 - fy) + row(i + width) * fy
}

fn to_rgb([mut y, u, v]: [f32; 3], full_range: bool, bt709: bool) -> Rgb {
    let (mut cb, mut cr) = (u - 128.0, v - 128.0);
    if !full_range {
        y = (y - 16.0) * 255.0 / 219.0;
        cb *= 255.0 / 224.0;
        cr *= 255.0 / 224.0;
    }
    let rgb = if bt709 {
        [y + 1.5748 * cr, y - 0.187324 * cb - 0.468124 * cr, y + 1.8556 * cb]
    } else {
        [y + 1.402 * cr, y - 0.344136 * cb - 0.714136 * cr, y + 1.772 * cb]
    };
    rgb.map(|c| c.clamp(0.0, 255.0))
}

/// From a view looking at (yaw, pitch), in degrees, to the world: yaw > 0 right, pitch > 0 up.
pub(super) fn turn(yaw: f32, pitch: f32) -> Mat3 {
    Mat3::from_rotation_y(yaw.to_radians()) * Mat3::from_rotation_x(-pitch.to_radians())
}

/// Yaw and pitch of a direction, in degrees.
pub(super) fn angles(d: Vec3) -> (f32, f32) {
    (d.x.atan2(d.z).to_degrees(), d.y.clamp(-1.0, 1.0).asin().to_degrees())
}

/// The direction `right` and `up` degrees away from the centre of a view, with the same scale
/// everywhere (equidistant): it also suits large subjects.
pub(super) fn offset(right: f32, up: f32) -> Vec3 {
    let r = right.hypot(up);
    if r < 1e-6 {
        return Vec3::Z;
    }
    let (s, c) = r.to_radians().sin_cos();
    Vec3::new(right / r * s, up / r * s, c)
}
