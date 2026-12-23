//! From the zoom (`fov`) to the projection of the flat view.
//!
//! The scene is painted on a sphere of radius 1 and drawn on a plane from an eye placed `eye`
//! behind its centre: 0 = normal perspective, 1 = on the sphere, stereographic.
//! At the centre one unit of the plane is always one radian, whatever the eye.
//!
//! Zooming out, the `fov` goes through three stages:
//! - up to `BEND_FROM`: plain perspective, stretched more and more at the sides;
//! - up to `PLANET_FROM`: the eye moves back and the picture bends;
//! - up to `ZOOM_MAX`: stereographic. Looking down this is the "little planet" with the sky
//!   all around, looking up a tunnel around the sky; zooming out makes them smaller. The
//!   picture always fills the frame.
//!
//! In the first two stages the fov is the real horizontal angle of the 16:9 frame. Then the
//! angle grows too slowly to zoom with it: the fov is only the position of the zoom, and what
//! the user reads is `shown_angle`.

const BEND_FROM: f64 = 110.0;
const PLANET_FROM: f64 = 250.0;
/// Widest zoom: the planet at its smallest (the horizon is a circle about half as high as a
/// 16:9 frame).
pub const ZOOM_MAX: f32 = 420.0;

/// Half width of the 16:9 frame on the plane when the planet begins: 2·tan(`PLANET_FROM` / 4).
const PLANET_FIRST_WIDTH: f64 = 3.841_964_2;

/// Cubic from `p0` (slope `m0`) to `p1` (slope `m1`), `t` in 0..1.
fn hermite(p0: f64, m0: f64, p1: f64, m1: f64, t: f64) -> f64 {
    let (t2, t3) = (t * t, t * t * t);
    p0 * (2.0 * t3 - 3.0 * t2 + 1.0) + m0 * (t3 - 2.0 * t2 + t) + p1 * (3.0 * t2 - 2.0 * t3) + m1 * (t3 - t2)
}

/// Position of `fov` between `from` (0) and `to` (1), logarithmic as the zoom controls.
fn stage(fov: f64, from: f64, to: f64) -> f64 {
    ((fov / from).ln() / (to / from).ln()).clamp(0.0, 1.0)
}

fn half_width_of(fov: f64) -> f64 {
    if fov <= BEND_FROM {
        (fov / 2.0).to_radians().tan()
    } else if fov <= PLANET_FROM {
        // from the pace of the perspective to that of the planet
        let angle = BEND_FROM.to_radians();
        let range = (PLANET_FROM / BEND_FROM).ln();
        let t = stage(fov, BEND_FROM, PLANET_FROM);
        hermite((angle / 2.0).tan().ln(), angle / angle.sin() * range, PLANET_FIRST_WIDTH.ln(), range, t).exp()
    } else {
        PLANET_FIRST_WIDTH * fov / PLANET_FROM
    }
}

fn eye_of(fov: f64) -> f64 {
    if fov <= BEND_FROM {
        0.0
    } else if fov < PLANET_FROM {
        // puts the angle fov / 2 exactly at the side of the frame
        let (s, c) = (fov / 2.0).to_radians().sin_cos();
        let w = half_width_of(fov);
        ((s - w * c) / (w - s)).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Half of the width of the 16:9 frame on the plane of the view (`tan(fov / 2)` in the plain
/// perspective).
pub fn half_width(fov_degrees: f32) -> f32 {
    half_width_of(fov_degrees as f64) as f32
}

/// Distance of the eye behind the centre of the sphere.
pub fn eye(fov_degrees: f32) -> f32 {
    eye_of(fov_degrees as f64) as f32
}

/// The angle to show for a zoom: the real one across the 16:9 frame.
pub fn shown_angle(fov: f32) -> f32 {
    if fov as f64 <= PLANET_FROM {
        fov
    } else {
        (4.0 * (half_width_of(fov as f64) / 2.0).atan().to_degrees()) as f32
    }
}

/// The zoom that shows `angle` (inverse of `shown_angle`).
pub fn fov_showing(angle: f32) -> f32 {
    if angle as f64 <= PLANET_FROM {
        return angle;
    }
    let width = 2.0 * (angle.min(359.0) as f64 / 4.0).to_radians().tan();
    ((PLANET_FROM * width / PLANET_FIRST_WIDTH) as f32).min(ZOOM_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Angle from the view axis at distance `r` on the plane (`view_ray` in view360.wgsl).
    fn angle_at(r: f64, eye: f64) -> f64 {
        let s = r / (1.0 + eye);
        let t = (eye + (1.0 + s * s * (1.0 - eye * eye)).sqrt()) / (1.0 + s * s);
        (s * t).atan2(t - eye).to_degrees()
    }

    #[test]
    fn plain_perspective_as_before() {
        for fov in [20.0f32, 60.0, 100.0, 110.0] {
            assert!((half_width(fov) - (fov.to_radians() / 2.0).tan()).abs() < 1e-6);
            assert_eq!(eye(fov), 0.0);
        }
    }

    #[test]
    fn shown_angle_is_the_one_across_the_frame() {
        for fov in [100.0, 120.0, 150.0, 180.0, 220.0, 249.0, 250.0, 300.0, 400.0, 420.0] {
            let half = angle_at(half_width_of(fov), eye_of(fov));
            let shown = shown_angle(fov as f32) as f64;
            assert!((2.0 * half - shown).abs() < 1e-3, "{fov}: {} {shown}", 2.0 * half);
        }
        assert_eq!(fov_showing(360.0), ZOOM_MAX);
        for angle in [20.0f32, 110.0, 250.0, 251.0, 275.0, 291.0] {
            assert!((shown_angle(fov_showing(angle)) - angle).abs() < 1e-2, "{angle}");
        }
    }

    /// Zooming out never jumps or goes back.
    #[test]
    fn smooth_up_to_the_planet() {
        let (mut width, mut eye, mut angle) = (half_width_of(100.0), 0.0, 100.0);
        for i in 1..=3200 {
            let fov = 100.0 + i as f64 * 0.1;
            let (w, e, a) = (half_width_of(fov), eye_of(fov), shown_angle(fov as f32));
            assert!(w > width && w - width < 0.01 * width, "width at {fov}");
            assert!(e >= eye && e - eye < 0.01, "eye at {fov}: {eye} {e}");
            assert!(a > angle && a - angle < 0.2, "angle at {fov}: {angle} {a}");
            (width, eye, angle) = (w, e, a);
        }
        assert_eq!(eye, 1.0);
    }
}
