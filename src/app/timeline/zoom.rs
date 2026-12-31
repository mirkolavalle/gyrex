//! Which part of the video the timeline shows, and the mouse gestures that change it.

use std::time::Duration;

use eframe::egui;

use super::draw::Label;
use crate::tr;

/// Shortest part of the video the strip can show (most zoomed in), seconds.
const MIN_LENGTH: f64 = 10.0;

/// The part of the video shown by the strip (per video; the default is the whole video).
#[derive(Clone, Copy, Debug, Default)]
pub struct Zoom {
    start: f64,
    /// Seconds shown; `None` = the whole video.
    length: Option<f64>,
    /// Until when (egui time) the "Ctrl + wheel" hint stays on the strip.
    hint_until: f64,
}

impl Zoom {
    /// (start, length) shown, kept inside the video.
    pub(super) fn window(&self, duration: f64) -> (f64, f64) {
        let length = self.length.unwrap_or(duration).clamp(MIN_LENGTH.min(duration), duration);
        (self.start.clamp(0.0, (duration - length).max(0.0)), length)
    }

    /// Zooms by `factor` (> 1 = closer) keeping second `anchor` at the same place on screen.
    pub fn zoom_around(&mut self, factor: f64, anchor: f64, duration: f64) {
        let (start, length) = self.window(duration);
        let fraction = if length > 0.0 { ((anchor - start) / length).clamp(0.0, 1.0) } else { 0.5 };
        let new_length = length / factor;
        self.set(anchor - fraction * new_length, new_length, duration);
    }

    /// Whether only a part of the video is shown.
    pub fn is_zoomed(&self) -> bool {
        self.length.is_some()
    }

    fn set(&mut self, start: f64, length: f64, duration: f64) {
        if length >= duration * 0.999 {
            *self = Self::default();
        } else {
            let length = length.max(MIN_LENGTH.min(duration));
            self.length = Some(length);
            self.start = start.clamp(0.0, (duration - length).max(0.0));
        }
    }

    /// Zoom (Ctrl+wheel, around the pointer) and moving along (wheel), over the strip.
    pub(super) fn wheel(&mut self, ui: &egui::Ui, strip: &egui::Response, duration: f64) {
        let Some(pos) = strip.hover_pos() else { return };
        let (start, length) = self.window(duration);
        let (zoom_delta, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
        let fraction = ((pos.x - strip.rect.left()) / strip.rect.width()) as f64;
        if zoom_delta != 1.0 {
            let anchor = start + fraction * length;
            let new_length = length / zoom_delta as f64;
            self.set(anchor - fraction * new_length, new_length, duration);
        }
        let along = (scroll.x + scroll.y) as f64;
        if along != 0.0 && self.is_zoomed() {
            self.set(start - along / strip.rect.width() as f64 * length, length, duration);
        }
        if !self.is_zoomed() && scroll != egui::Vec2::ZERO {
            // the wheel alone does nothing on the whole video: say how to zoom (shown for a moment)
            self.hint_until = ui.input(|i| i.time) + 1.5;
        }
    }

    /// The overview: click or drag centres the visible part there; double click = whole video.
    pub(super) fn overview(&mut self, overview: egui::Response, duration: f64) {
        if overview.double_clicked() {
            *self = Self::default();
        } else if (overview.dragged() || overview.clicked())
            && let Some(pos) = overview.interact_pointer_pos()
        {
            let (_, length) = self.window(duration);
            let t = ((pos.x - overview.rect.left()) / overview.rect.width()) as f64 * duration;
            self.set(t - length / 2.0, length, duration);
        }
        if overview.hovered() {
            overview.on_hover_text(tr!("timeline-overview-hint"));
        }
    }

    /// Keeps second `shown` in view ("turns the page" at the right edge): while playing, and when the bar
    /// under the video is used.
    pub fn follow(&mut self, shown: f64, duration: f64) {
        let (start, length) = self.window(duration);
        if self.is_zoomed() && (shown < start || shown > start + length * 0.98) {
            self.set(shown - length * 0.02, length, duration);
        }
    }

    /// "Ctrl + wheel to zoom", for a moment, in the middle of the strip.
    pub(super) fn draw_hint(&self, ui: &egui::Ui, strip: egui::Rect) {
        let now = ui.input(|i| i.time);
        if now < self.hint_until {
            let text = format!("{}  {}", egui_phosphor::regular::MAGNIFYING_GLASS_PLUS, tr!("timeline-zoom-hint"));
            Label { text, size: 14.0, margin: egui::vec2(20.0, 10.0), rounding: 6.0, alpha: 200 }.draw(&ui.painter_at(strip), strip.center());
            ui.ctx().request_repaint_after(Duration::from_secs_f64(self.hint_until - now));
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// The visible part stays inside the video; zooming all the way out means "whole video".
    #[test]
    fn zoom_window() {
        let mut z = Zoom::default();
        assert_eq!(z.window(600.0), (0.0, 600.0));
        z.set(590.0, 60.0, 600.0);
        assert_eq!(z.window(600.0), (540.0, 60.0));
        z.set(-5.0, 1.0, 600.0);
        assert_eq!(z.window(600.0), (0.0, MIN_LENGTH));
        z.set(0.0, 1000.0, 600.0);
        assert!(z.length.is_none());
    }
}
