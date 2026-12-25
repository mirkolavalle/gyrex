//! Which direction is under a point of the screen in a view, and back.

use eframe::egui::{Pos2, Rect, vec2};
use glam::{Mat3, Vec3};

use super::projection::eye;
use super::view360::{View, shape_rect, tangent_per_pixel};
use crate::export::Aspect;

/// A view as drawn on the screen. The directions are those of `Framing`: before the stabilization,
/// which only turns them into those of the moving camera.
pub struct Sight {
    center: Pos2,
    /// Tangent per point (not per physical pixel).
    scale: f32,
    eye: f32,
    to_world: Mat3,
}

impl Sight {
    /// `rect` and `aspect` as in `view360::show`.
    pub fn new(view: &View, rect: Rect, aspect: Option<Aspect>, pixels_per_point: f32) -> Self {
        // roll, then pitch, then yaw
        let to_world = Mat3::from_rotation_y(view.yaw.to_radians())
            * Mat3::from_rotation_x(-view.pitch.to_radians())
            * Mat3::from_rotation_z(-view.roll.to_radians());
        Self {
            center: shape_rect(rect, aspect).center(),
            scale: tangent_per_pixel(view, rect, aspect, pixels_per_point) * pixels_per_point,
            eye: eye(view.fov),
            to_world,
        }
    }

    /// The direction under a point (`view_ray` in view360.wgsl).
    pub fn direction(&self, at: Pos2) -> Vec3 {
        let q = (at - self.center) * self.scale / (1.0 + self.eye);
        let s2 = q.length_sq();
        let inside = (1.0 + s2 * (1.0 - self.eye * self.eye)).max(0.0);
        let t = (self.eye + inside.sqrt()) / (1.0 + s2);
        self.to_world * Vec3::new(q.x * t, -q.y * t, t - self.eye).normalize()
    }

    /// The point where a direction is drawn; `None` behind the view.
    pub fn position(&self, direction: Vec3) -> Option<Pos2> {
        let d = self.to_world.transpose() * direction;
        let depth = d.z + self.eye;
        (depth > 0.01).then(|| self.center + vec2(d.x, -d.y) * ((1.0 + self.eye) / depth / self.scale))
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use eframe::egui::pos2;

    #[test]
    fn there_and_back() {
        let rect = Rect::from_min_max(pos2(40.0, 60.0), pos2(1340.0, 860.0));
        for (fov, roll, aspect) in [(45.0, 0.0, None), (100.0, 12.0, Some(Aspect::Portrait)), (160.0, -8.0, None), (330.0, 5.0, None)] {
            let mut view = View { roll, ..View::default() };
            view.set(170.0, -35.0, fov);
            let sight = Sight::new(&view, rect, aspect, 1.5);
            let middle = sight.direction(rect.center());
            assert!((middle.x.atan2(middle.z).to_degrees() - 170.0).abs() < 0.01 && (middle.y.asin().to_degrees() + 35.0).abs() < 0.01);
            for p in [rect.center(), pos2(500.0, 300.0), pos2(900.0, 800.0)] {
                let back = sight.position(sight.direction(p)).unwrap();
                assert!((back - p).length() < 0.05, "fov {fov}: {p:?} became {back:?}");
            }
            // higher on the screen is higher in the world
            assert!(roll != 0.0 || sight.direction(pos2(690.0, 400.0)).y > middle.y);
        }
    }
}
