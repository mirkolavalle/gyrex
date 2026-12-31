//! Right under the video: a simple bar with the position in the whole video, whatever part of it the
//! timeline shows, then the time and Play.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::player::STEP;
use super::widgets::panel_buttons;
use super::{Asked, Gyrex};
use crate::playback::{Playback, format_time};
use crate::{theme, tr};

/// Height of the area that takes the mouse, larger than the bar.
const HEIGHT: f32 = 16.0;
/// Height of the row under the bar.
const ROW: f32 = 30.0;

impl Gyrex {
    /// As wide as the video. Without one it is there but empty, like the timeline. During an export
    /// (`locked`) it does not take the mouse.
    pub(super) fn progress_bar(&mut self, ui: &mut egui::Ui, locked: bool, asked: &mut Asked) {
        if self.video.is_none() && self.library.is_none() {
            return;
        }
        egui::Panel::bottom("progress").show_separator_line(false).show(ui, |ui| {
            ui.reset_style();
            ui.spacing_mut().item_spacing.y = 0.0;
            let duration = self.video.as_ref().and_then(|v| v.duration).filter(|d| *d > 0.0);
            let sense = if duration.is_some() && !locked { egui::Sense::click_and_drag() } else { egui::Sense::hover() };
            let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), HEIGHT), sense);
            // away from the sides, or it looks like the edge of the panel
            let margin = theme::colors().progress_margin.min(rect.width() / 10.0);
            let bar = rect.shrink2(egui::vec2(margin.max(theme::colors().progress_knob_size / 2.0), 0.0));
            if let Some(duration) = duration {
                let at = response.interact_pointer_pos().or(response.hover_pos()).map(|p| time_at(bar, p.x, duration));
                self.dragged_or_clicked(&response, at, asked);
                // the bar can go where the timeline is not looking
                if (response.dragged() || response.clicked())
                    && let (Some(v), Some(t)) = (&mut self.video, at)
                {
                    v.timeline_zoom.follow(t, duration);
                }
                if let Some(t) = at.filter(|_| response.hovered() && !response.dragged()) {
                    response.clone().on_hover_text_at_pointer(format_time(t));
                }
                response.surrender_focus();
            }
            let shown = self.dragging.or(self.video.as_ref().map(|v| v.position)).unwrap_or(0.0);
            let taken = response.dragged() || (response.hovered() && sense.senses_click());
            draw(ui, bar, duration.map(|d| (shown / d).clamp(0.0, 1.0) as f32), taken);
            let time = egui::RichText::new(format!("{} / {}", format_time(shown), format_time(duration.unwrap_or(0.0)))).monospace();
            let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW), egui::Sense::hover());
            let left = egui::UiBuilder::new().max_rect(row.with_min_x(bar.left())).layout(egui::Layout::left_to_right(egui::Align::Center));
            ui.scope_builder(left, |ui| ui.label(if duration.is_some() { time } else { time.weak() }));
            let playing = self.video.as_ref().filter(|_| !locked).map(Playback::is_playing);
            let jump = match play_buttons(ui, row, playing) {
                Some(Pressed::Back) => -STEP,
                Some(Pressed::Forward) => STEP,
                Some(Pressed::Play) => {
                    asked.toggle_play = true;
                    return;
                }
                None => return,
            };
            if let (Some(v), Some(duration)) = (&mut self.video, duration) {
                let t = (v.position + jump).clamp(0.0, duration);
                asked.seek_to = Some(t);
                v.timeline_zoom.follow(t, duration);
            }
        });
    }

    /// On the bar or on the timeline: quick preview with the keyframes while dragging, precise jump on
    /// release. `at`: the time under the pointer.
    pub(super) fn dragged_or_clicked(&mut self, r: &egui::Response, at: Option<f64>, asked: &mut Asked) {
        if r.dragged()
            && let Some(t) = at
        {
            self.dragging = Some(t);
            asked.scrub_to = Some(t);
        }
        if (r.drag_stopped() || r.clicked())
            && let Some(t) = at.or(self.dragging)
        {
            asked.seek_to = Some(t);
            self.dragging = None;
        }
    }
}

enum Pressed {
    Back,
    Play,
    Forward,
}

/// Back, Play and forward, in the middle of `row`. `playing` is `None` when it cannot play: the buttons
/// are there, but disabled.
fn play_buttons(ui: &mut egui::Ui, row: egui::Rect, playing: Option<bool>) -> Option<Pressed> {
    let play = if playing == Some(true) { (icons::PAUSE, tr!("player-pause")) } else { (icons::PLAY, tr!("player-play")) };
    let buttons = [
        (-1.0, 18.0, (icons::REWIND, tr!("player-back")), Pressed::Back),
        (0.0, 20.0, play, Pressed::Play),
        (1.0, 18.0, (icons::FAST_FORWARD, tr!("player-forward")), Pressed::Forward),
    ];
    let size = egui::vec2(44.0, row.height());
    let mut pressed = None;
    for (place, text_size, (icon, hint), what) in buttons {
        let rect = egui::Rect::from_center_size(row.center() + egui::vec2(place * size.x, 0.0), size);
        let button = egui::Button::new(egui::RichText::new(icon).size(text_size)).min_size(size);
        let at = egui::UiBuilder::new().max_rect(rect);
        let r = ui.scope_builder(at, |ui| panel_buttons(ui, |ui| ui.add_enabled(playing.is_some(), button))).inner.on_hover_text(hint);
        r.surrender_focus();
        if r.clicked() {
            pressed = Some(what);
        }
    }
    pressed
}

fn time_at(bar: egui::Rect, x: f32, duration: f64) -> f64 {
    ((x - bar.left()) / bar.width()).clamp(0.0, 1.0) as f64 * duration
}

/// `played`: the part of the video already shown, from 0 to 1; `None` without a video.
fn draw(ui: &egui::Ui, bar: egui::Rect, played: Option<f32>, taken: bool) {
    let colors = theme::colors();
    let height = colors.progress_height;
    let line = egui::Rect::from_center_size(bar.center(), egui::vec2(bar.width(), height));
    ui.painter().rect_filled(line, height / 2.0, colors.progress_track);
    let Some(played) = played else { return };
    let x = egui::lerp(bar.x_range(), played);
    ui.painter().rect_filled(line.with_max_x(x), height / 2.0, colors.progress_played);
    let size = colors.progress_knob_size * if taken { 1.2 } else { 1.0 };
    ui.painter().circle_filled(egui::pos2(x, bar.center().y), size / 2.0, colors.progress_knob);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_covers_the_whole_video() {
        let bar = egui::Rect::from_min_max(egui::pos2(100.0, 0.0), egui::pos2(300.0, 16.0));
        for (x, t) in [(50.0, 0.0), (100.0, 0.0), (150.0, 15.0), (300.0, 60.0), (400.0, 60.0)] {
            assert_eq!(time_at(bar, x, 60.0), t);
        }
    }
}
