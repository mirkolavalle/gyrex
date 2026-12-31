//! The ruler over the thumbnails: a tick every so many seconds, with the time over the long ones, and the
//! marker of the position, under the times.

use eframe::egui;

use super::Scale;
use crate::playback::format_time;
use crate::theme;

/// Seconds between two times, and short ticks from one to the next.
const STEPS: [(u32, u32); 13] =
    [(1, 5), (2, 4), (5, 5), (10, 5), (15, 3), (30, 6), (60, 6), (120, 4), (300, 5), (600, 5), (900, 3), (1800, 6), (3600, 6)];
/// Least room between two times, points.
const APART: f32 = 80.0;
/// From the top to the times: the overview bar is there when the timeline is zoomed in.
const TIMES: f32 = 13.5;
const LONG: f32 = 12.0;
const SHORT: f32 = 6.0;

/// The step for a ruler with this many points per second.
fn step(per_second: f32) -> (u32, u32) {
    STEPS.into_iter().find(|(seconds, _)| *seconds as f32 * per_second >= APART).unwrap_or(STEPS[STEPS.len() - 1])
}

pub(super) fn draw(ui: &egui::Ui, rect: egui::Rect, scale: &Scale) {
    let colors = theme::colors();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0, colors.ruler);
    let (seconds, parts) = step(rect.width() / scale.length as f32);
    let tick = seconds as f64 / parts as f64;
    let first = (scale.start / tick).floor() as i64;
    let last = ((scale.start + scale.length) / tick).floor() as i64;
    for k in first.max(0)..=last {
        let x = scale.x_of(k as f64 * tick);
        if x < rect.left() - 0.5 {
            continue;
        }
        let long = k % parts as i64 == 0;
        let y = rect.bottom() - if long { LONG } else { SHORT }..=rect.bottom();
        painter.vline(x, y, egui::Stroke::new(1.0, colors.ruler_tick));
        if long {
            let text = format_time((k / parts as i64) as f64 * seconds as f64);
            let text = painter.layout_no_wrap(text, egui::FontId::proportional(10.5), colors.ruler_text);
            let width = text.size().x;
            // the ones at the ends stay inside
            let left = (x - width / 2.0).clamp(rect.left() + 3.0, rect.right() - width - 3.0);
            painter.galley(egui::pos2(left, rect.top() + TIMES), text, colors.ruler_text);
        }
    }
}

/// The position among the ticks, down to the thumbnails, where the line goes on.
pub(super) fn draw_position(ui: &egui::Ui, rect: egui::Rect, scale: &Scale, shown: f64) {
    let (x, bottom) = (scale.x_of(shown), rect.bottom());
    if x < rect.left() - 0.5 || x > rect.right() + 0.5 {
        return; // outside the visible part
    }
    let color = theme::colors().ruler_marker;
    let points = [(-5.5, -LONG), (5.5, -LONG), (5.5, -6.0), (0.0, 0.0), (-5.5, -6.0)];
    let points = points.map(|(dx, dy)| egui::pos2(x + dx, bottom + dy)).to_vec();
    ui.painter().add(egui::Shape::convex_polygon(points, color, egui::Stroke::NONE));
    ui.painter().vline(x, bottom - 2.0..=scale.strip.top(), egui::Stroke::new(2.0, color));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The times never touch, and there are always some, from ten seconds to hours.
    #[test]
    fn times_are_apart() {
        for width in [500.0, 900.0, 1900.0, 3800.0] {
            for length in [4.0, 10.0, 24.0, 90.0, 600.0, 3600.0, 14400.0] {
                let per_second = width / length;
                let (seconds, parts) = step(per_second);
                assert!(seconds as f32 * per_second >= APART, "{width} {length}");
                assert!(seconds as f32 / parts as f32 * per_second >= 5.0, "{width} {length}: ticks too close");
                assert!(seconds == 1 || (seconds as f32) < length, "{width} {length}: no time to read");
            }
        }
    }
}
