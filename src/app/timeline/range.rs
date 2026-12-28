//! The export ranges (I/O) on the timeline: their draggable ends and their drawing.

use eframe::egui;

use super::{Interaction, Scale};
use crate::marks::{Change, Range};

/// One end of a range, when it is in the visible part.
pub(super) struct Handle {
    x: f32,
    is_start: bool,
    /// Under the pointer or dragged.
    active: bool,
}

impl Handle {
    /// Towards the inside of the range: 1 = right, −1 = left.
    fn inward(&self) -> f32 {
        if self.is_start { 1.0 } else { -1.0 }
    }
}

/// The ends of the ranges: dragging one sets `dragged_end` in `result`, a click jumps to it. They cover
/// the whole of a short range, so the menu of the strip must open on them too (`on_handles`).
pub(super) fn handles(ui: &egui::Ui, scale: &Scale, ranges: &[Range], result: &mut Interaction) -> Vec<Handle> {
    let strip = scale.strip;
    let mut handles = Vec::new();
    let ends = ranges.iter().enumerate().flat_map(|(i, r)| [(i, true, r.start), (i, false, r.end)]);
    for (i, is_start, t) in ends {
        let mut handle = Handle { x: scale.x_of(t), is_start, active: false };
        let x = handle.x;
        if x < strip.left() - 1.0 || x > strip.right() + 1.0 {
            continue; // outside the visible part
        }
        // the whole height near the end, slightly more towards the inside of the range
        let middle = x + 4.0 * handle.inward();
        let area = egui::Rect::from_x_y_ranges(middle - 8.0..=middle + 8.0, strip.y_range());
        let r = ui.interact(area, ui.scope_id().with(("range end", i, is_start)), egui::Sense::click_and_drag());
        handle.active = r.hovered() || r.dragged();
        if handle.active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            // where it must stop is up to `Marks`
            let t = scale.time_at(p.x);
            result.dragged_end = Some(if is_start { Change::DragStart(i, t) } else { Change::DragEnd(i, t) });
        }
        if r.clicked() {
            result.seek_to = Some(t);
        }
        // a second of this range, not of one that touches it
        let range = ranges[i];
        let inside = r.interact_pointer_pos().map(|p| scale.time_at(p.x).min(range.end - range.length() / 100.0).max(range.start));
        result.on_handles.push((r, inside));
        handles.push(handle);
    }
    handles
}

/// Darker outside the ranges, and a band on top of each.
pub(super) fn draw_bands(ui: &egui::Ui, scale: &Scale, ranges: &[Range]) {
    if ranges.is_empty() {
        return;
    }
    let strip = scale.strip;
    let painter = ui.painter_at(strip);
    let x_of = |t: f64| scale.x_of(t).clamp(strip.left(), strip.right());
    let shade = |from: f32, to: f32| {
        if from < to {
            painter.rect_filled(egui::Rect::from_x_y_ranges(from..=to, strip.y_range()), 0.0, egui::Color32::from_black_alpha(150));
        }
    };
    let mut outside = strip.left();
    for r in ranges {
        let (xa, xb) = (x_of(r.start), x_of(r.end));
        shade(outside, xa);
        if xa < xb {
            let band = egui::Rect::from_x_y_ranges(xa..=xb, strip.top()..=strip.top() + 4.0);
            painter.rect_filled(band, 0.0, crate::theme::colors().range);
        }
        outside = xb;
    }
    shade(outside, strip.right());
}

/// The ends as brackets: "[" at the start, "]" at the end, wings towards the inside.
pub(super) fn draw_handles(ui: &egui::Ui, scale: &Scale, handles: &[Handle]) {
    let strip = scale.strip;
    let painter = ui.painter_at(strip);
    for handle in handles {
        let x = handle.x;
        let (width, wing) = if handle.active { (4.0, 12.0) } else { (3.0, 9.0) };
        let bar = egui::Rect::from_x_y_ranges((x - width / 2.0)..=(x + width / 2.0), strip.y_range());
        painter.rect_filled(bar, 1.0, crate::theme::colors().range);
        for y in [strip.top(), strip.bottom() - width] {
            let tip = x + handle.inward() * wing;
            let flag = egui::Rect::from_x_y_ranges(x.min(tip)..=x.max(tip), y..=y + width);
            painter.rect_filled(flag, 1.0, crate::theme::colors().range);
        }
    }
}
