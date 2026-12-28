//! The parts of the timeline that are only drawn: overview, thumbnails, pointer and position.

use eframe::egui;

use super::filmstrip::{Filmstrip, THUMB, key};
use super::Scale;
use crate::marks::Range;
use crate::playback::format_time;
use crate::theme;

/// Overview, strip and lane without a video: a line along the strip, where the images will be.
pub(super) fn empty(ui: &egui::Ui, [overview, strip, lane]: [egui::Rect; 3]) {
    let colors = theme::colors();
    ui.painter().rect_filled(overview, 3.0, colors.track);
    ui.painter().rect_filled(strip, 4.0, colors.strip);
    ui.painter().rect_filled(lane, 3.0, colors.lane);
    let line = egui::Stroke::new(2.0, colors.placeholder);
    ui.painter().hline(strip.shrink(12.0).x_range(), strip.center().y, line);
}

/// The overview bar: the whole video, with the visible part, the ranges and the position.
pub(super) fn overview(ui: &egui::Ui, rect: egui::Rect, scale: &Scale, shown: f64, ranges: &[Range]) {
    let painter = ui.painter_at(rect);
    let x_of = |t: f64| rect.left() + (t / scale.duration) as f32 * rect.width();
    painter.rect_filled(rect, 3.0, theme::colors().track);
    for r in ranges {
        let band = egui::Rect::from_x_y_ranges(x_of(r.start)..=x_of(r.end).max(x_of(r.start) + 1.0), rect.y_range());
        painter.rect_filled(band, 0.0, theme::colors().range.gamma_multiply(0.6));
    }
    let visible = egui::Rect::from_x_y_ranges(x_of(scale.start)..=x_of(scale.start + scale.length), rect.y_range());
    painter.rect(
        visible,
        3.0,
        egui::Color32::from_white_alpha(40),
        egui::Stroke::new(1.0, egui::Color32::from_white_alpha(140)),
        egui::StrokeKind::Inside,
    );
    painter.vline(x_of(shown), rect.y_range(), egui::Stroke::new(2.0, egui::Color32::WHITE));
}

/// One tile per thumbnail width; the missing ones are asked to the thread, from the centre.
pub(super) fn thumbnails(ui: &egui::Ui, scale: &Scale, filmstrip: Option<&Filmstrip>) {
    let painter = ui.painter_at(scale.strip);
    painter.rect_filled(scale.strip, 4.0, theme::colors().strip);
    let tiles_rect = scale.strip.shrink2(egui::vec2(0.0, 3.0));
    let tile_width = tiles_rect.height() * THUMB[0] as f32 / THUMB[1] as f32;
    let tiles = (tiles_rect.width() / tile_width).ceil() as usize;
    let centre = scale.start + scale.length / 2.0;
    let mut missing: Vec<(f64, i64)> = Vec::new();
    for k in 0..tiles {
        let left = tiles_rect.left() + k as f32 * tile_width;
        let tile = egui::Rect::from_min_size(egui::pos2(left, tiles_rect.top()), egui::vec2(tile_width, tiles_rect.height()));
        let middle = scale.time_at(left + tile_width / 2.0);
        if let Some(f) = filmstrip
            && !f.has(key(middle))
        {
            missing.push(((middle - centre).abs(), key(middle)));
        }
        match filmstrip.and_then(|f| f.nearest(middle)) {
            Some(texture) => {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(texture.id(), tile.shrink(0.5), uv, egui::Color32::WHITE);
            }
            None => {
                painter.rect_filled(tile.shrink(0.5), 0.0, theme::colors().placeholder);
            }
        }
    }
    if let Some(f) = filmstrip {
        missing.sort_by(|a, b| a.0.total_cmp(&b.0));
        f.request(missing.into_iter().map(|(_, k)| k).collect());
    }
}

/// Where the pointer is: a faint line and the time.
pub(super) fn pointer(ui: &egui::Ui, scale: &Scale, response: &egui::Response) {
    if let Some(pos) = response.hover_pos() {
        let faint = egui::Stroke::new(1.0, egui::Color32::from_white_alpha(90));
        ui.painter_at(scale.strip).vline(pos.x, scale.strip.y_range(), faint);
        response.clone().on_hover_text_at_pointer(format_time(scale.time_at(pos.x)));
    }
}

/// Position marker: white line with a small triangle on top.
pub(super) fn position(ui: &egui::Ui, scale: &Scale, shown: f64) {
    let painter = ui.painter_at(scale.strip);
    let (x, top) = (scale.x_of(shown), scale.strip.top());
    painter.vline(x, scale.strip.y_range(), egui::Stroke::new(2.0, egui::Color32::WHITE));
    painter.add(egui::Shape::convex_polygon(
        vec![egui::pos2(x - 6.0, top), egui::pos2(x + 6.0, top), egui::pos2(x, top + 7.0)],
        egui::Color32::WHITE,
        egui::Stroke::NONE,
    ));
}

/// White text on a dark, translucent box.
pub(super) struct Label {
    pub text: String,
    pub size: f32,
    /// Added to the size of the text, both sides together.
    pub margin: egui::Vec2,
    pub rounding: f32,
    /// How dark the box is.
    pub alpha: u8,
}

impl Label {
    pub fn draw(self, painter: &egui::Painter, center: egui::Pos2) {
        let galley = painter.layout_no_wrap(self.text, egui::FontId::proportional(self.size), egui::Color32::WHITE);
        let area = egui::Rect::from_center_size(center, galley.size() + self.margin);
        painter.rect_filled(area, self.rounding, egui::Color32::from_black_alpha(self.alpha));
        painter.galley(area.center() - galley.size() / 2.0, galley, egui::Color32::WHITE);
    }
}
