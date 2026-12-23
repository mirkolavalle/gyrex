//! Zoom of the 360 view with the mouse: slider on the right edge of the video, and wheel.

use eframe::egui;

use super::projection::{fov_showing, shown_angle};
use super::view360::{FOV_MAX, FOV_MIN, View};
use crate::app::overlays::STRIP_HEIGHT;
use crate::tr;

/// Longest track, points; on a low video it takes at most half of the height.
const TRACK_HEIGHT: f32 = 300.0;
/// Below this the slider is not shown (tiny window).
const TRACK_MIN: f32 = 60.0;
const WIDTH: f32 = 26.0;
const BUTTON: f32 = 24.0;
const KNOB_RADIUS: f32 = 7.0;
/// Movement with Shift, compared to the normal one (slider and wheel).
const FINE: f32 = 0.2;

/// Factor for the fov from this frame's wheel movement (1 = none); with Shift finer.
pub fn wheel_zoom(ui: &egui::Ui) -> f32 {
    // with Shift egui turns the wheel into horizontal scrolling
    let (scroll, fine) = ui.input(|i| {
        let d = i.smooth_scroll_delta;
        if i.modifiers.shift { (d.x + d.y, FINE) } else { (d.y, 1.0) }
    });
    1.003f32.powf(-scroll * fine)
}

/// Position on the track (0 = bottom, widest; 1 = top, closest). Logarithmic: the same
/// movement always enlarges by the same factor.
fn fraction_of(fov: f32) -> f32 {
    ((FOV_MAX / fov).ln() / (FOV_MAX / FOV_MIN).ln()).clamp(0.0, 1.0)
}

fn fov_at(fraction: f32) -> f32 {
    FOV_MAX * (FOV_MIN / FOV_MAX).powf(fraction.clamp(0.0, 1.0))
}

/// The slider after its interaction, still to be painted (over the video, drawn later).
pub struct ZoomSlider {
    track: egui::Rect,
    bar: egui::Response,
    closer: egui::Response,
    wider: egui::Response,
}

impl ZoomSlider {
    /// Handles the mouse and changes the zoom of `view`. `rect` is the whole video area.
    pub fn interact(ui: &egui::Ui, rect: egui::Rect, view: &mut View) -> Option<Self> {
        let height = TRACK_HEIGHT.min(rect.height() / 2.0 - 2.0 * BUTTON);
        if height < TRACK_MIN {
            return None;
        }
        // at the bottom right: the floating settings panel is at the top
        let bottom = rect.bottom() - STRIP_HEIGHT - 12.0 - BUTTON;
        let x = rect.right() - 12.0 - WIDTH / 2.0;
        let track = egui::Rect::from_min_max(
            egui::pos2(x - WIDTH / 2.0, bottom - height),
            egui::pos2(x + WIDTH / 2.0, bottom),
        );
        let button = |y| egui::Rect::from_min_size(egui::pos2(track.left(), y), egui::vec2(WIDTH, BUTTON));
        let id = ui.scope_id().with("zoom");
        let bar = ui
            .interact(track, id, egui::Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::ResizeVertical);
        let click = |rect, name| {
            ui.interact(rect, id.with(name), egui::Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand)
        };
        let closer = click(button(track.top() - BUTTON), "closer").on_hover_text(tr!("player-view-closer"));
        let wider = click(button(track.bottom()), "wider").on_hover_text(tr!("player-view-wider"));

        let mut fov = view.fov;
        if bar.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down()) {
            let (pressed, pointer, moved, fine) =
                ui.input(|i| (i.pointer.primary_pressed(), i.pointer.interact_pos(), i.pointer.delta().y, i.modifiers.shift));
            let knob = track.bottom() - fraction_of(fov) * height;
            if pressed {
                // pressing away from the knob brings it there; on the knob nothing jumps
                if let Some(p) = pointer
                    && (p.y - knob).abs() > KNOB_RADIUS + 2.0
                {
                    fov = fov_at((track.bottom() - p.y) / height);
                }
            } else if moved != 0.0 {
                let step = if fine { moved * FINE } else { moved };
                fov = fov_at(fraction_of(fov) - step / height);
            }
        }
        // one degree at a time, on whole degrees
        if closer.clicked() {
            fov = fov_showing((shown_angle(fov) - 1.05).ceil());
        }
        if wider.clicked() {
            fov = fov_showing((shown_angle(fov) + 1.05).floor());
        }
        if fov != view.fov {
            view.set(view.yaw, view.pitch, fov);
        }
        // the keyboard stays with the player
        for r in [&bar, &closer, &wider] {
            r.surrender_focus();
        }
        Some(Self { track, bar, closer, wider })
    }

    pub fn hovered(&self) -> bool {
        self.bar.hovered() || self.closer.hovered() || self.wider.hovered()
    }

    pub fn paint(&self, ui: &egui::Ui, fov: f32) {
        let active = self.hovered() || self.bar.is_pointer_button_down_on();
        let painter = ui.painter();
        let all = self.closer.rect.union(self.wider.rect);
        painter.rect_filled(all, WIDTH / 2.0, egui::Color32::from_black_alpha(if active { 170 } else { 90 }));

        let x = self.track.center().x;
        let y = self.track.bottom() - fraction_of(fov) * self.track.height();
        let grey = egui::Color32::from_gray(if active { 170 } else { 130 });
        painter.vline(x, self.track.y_range(), egui::Stroke::new(3.0, grey));
        let knob = if active { egui::Color32::WHITE } else { egui::Color32::from_gray(210) };
        painter.circle(egui::pos2(x, y), KNOB_RADIUS, knob, egui::Stroke::new(1.0, egui::Color32::from_black_alpha(160)));

        for (r, icon) in [(&self.closer, egui_phosphor::regular::PLUS), (&self.wider, egui_phosphor::regular::MINUS)] {
            let color = if r.hovered() { egui::Color32::WHITE } else { egui::Color32::from_gray(200) };
            painter.text(r.rect.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(14.0), color);
        }

        // the value next to the knob while it is being used
        if active {
            let galley = painter.layout_no_wrap(format!("{:.1}°", shown_angle(fov)), egui::FontId::proportional(14.0), egui::Color32::WHITE);
            let pos = egui::pos2(all.left() - 12.0 - galley.size().x, y - galley.size().y / 2.0);
            let back = egui::Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(6.0, 3.0));
            painter.rect_filled(back, 4.0, egui::Color32::from_black_alpha(170));
            painter.galley(pos, galley, egui::Color32::WHITE);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_covers_the_zoom_range() {
        assert!((fov_at(0.0) - FOV_MAX).abs() < 1e-3);
        assert!((fov_at(1.0) - FOV_MIN).abs() < 1e-3);
        for fov in [20.0f32, 33.3, 71.5, 100.0, 149.0] {
            assert!((fov_at(fraction_of(fov)) - fov).abs() < 1e-2, "fov {fov}");
        }
        // up = closer
        assert!(fraction_of(40.0) > fraction_of(100.0));
    }

    const SCREEN: egui::Rect = egui::Rect { min: egui::pos2(0.0, 0.0), max: egui::pos2(1600.0, 900.0) };

    /// One frame with the slider over the whole screen; returns its track.
    fn frame(ctx: &egui::Context, view: &mut View, shift: bool, mut events: Vec<egui::Event>) -> egui::Rect {
        events.insert(0, egui::Event::ModifiersChanged(egui::Modifiers { shift, ..Default::default() }));
        let input = egui::RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
        let mut track = egui::Rect::NOTHING;
        let mut output = ctx.run_ui(input, |ui| track = ZoomSlider::interact(ui, SCREEN, view).unwrap().track);
        // nobody draws them, and egui wants to know
        output.textures_delta.clear();
        track
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
    }

    #[test]
    fn dragging_the_knob() {
        let ctx = egui::Context::default();
        let mut view = View::default();
        let track = frame(&ctx, &mut view, false, vec![]);
        let knob = egui::pos2(track.center().x, track.bottom() - fraction_of(view.fov) * track.height());
        frame(&ctx, &mut view, false, vec![egui::Event::PointerMoved(knob)]);
        // pressing on the knob does not move it
        frame(&ctx, &mut view, false, vec![button(knob, true)]);
        assert_eq!(view.fov, 100.0);
        // 10 points up = closer, by the same amount as the track says
        let up = knob - egui::vec2(0.0, 10.0);
        frame(&ctx, &mut view, false, vec![egui::Event::PointerMoved(up)]);
        let normal = 100.0 - view.fov;
        assert!((view.fov - fov_at(fraction_of(100.0) + 10.0 / track.height())).abs() < 0.01, "{}", view.fov);
        // with Shift the same movement is finer
        let before = view.fov;
        frame(&ctx, &mut view, true, vec![egui::Event::PointerMoved(up - egui::vec2(0.0, 10.0))]);
        let fine = before - view.fov;
        assert!(fine > 0.0 && fine < normal / 4.0, "normal {normal}, fine {fine}");
    }

    #[test]
    fn buttons_step_one_degree() {
        let ctx = egui::Context::default();
        let mut view = View { fov: 71.4, ..Default::default() };
        let track = frame(&ctx, &mut view, false, vec![]);
        for (y, expected) in [(track.top() - 5.0, [71.0, 70.0]), (track.bottom() + 5.0, [71.0, 72.0])] {
            let at = egui::pos2(track.center().x, y);
            for fov in expected {
                frame(&ctx, &mut view, false, vec![egui::Event::PointerMoved(at)]);
                frame(&ctx, &mut view, false, vec![button(at, true)]);
                frame(&ctx, &mut view, false, vec![button(at, false)]);
                assert_eq!(view.fov, fov);
            }
        }
    }
}
