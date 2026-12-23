//! The export range (I/O) on the timeline: its draggable ends and its drawing.

use eframe::egui;

use super::{Interaction, Scale};

/// Colour of the export range (I/O), distinct from the blue of selections.
pub const RANGE_COLOR: egui::Color32 = egui::Color32::from_rgb(240, 170, 40);

/// One end of the range, when it is in the visible part.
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

/// The ends of range `(a, b)`: dragging one sets `drag_in` or `drag_out` in `result`.
pub(super) fn handles(ui: &egui::Ui, scale: &Scale, (a, b): (f64, f64), result: &mut Interaction) -> Vec<Handle> {
    let strip = scale.strip;
    let mut handles = Vec::new();
    for (end, t) in [a, b].into_iter().enumerate() {
        let mut handle = Handle { x: scale.x_of(t), is_start: end == 0, active: false };
        let x = handle.x;
        if x < strip.left() - 1.0 || x > strip.right() + 1.0 {
            continue; // outside the visible part
        }
        // the whole height near the end, slightly more towards the inside of the range
        let middle = x + 4.0 * handle.inward();
        let area = egui::Rect::from_x_y_ranges(middle - 8.0..=middle + 8.0, strip.y_range());
        let r = ui.interact(area, ui.scope_id().with(("range end", end)), egui::Sense::drag());
        handle.active = r.hovered() || r.dragged();
        if handle.active {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
        {
            // a handle stops at the other one (no swapping while dragging)
            let t = scale.time_at(p.x);
            if handle.is_start {
                result.drag_in = Some(t.min(b));
            } else {
                result.drag_out = Some(t.max(a));
            }
        }
        handles.push(handle);
    }
    handles
}

/// Darker outside the range, and a band on top of it.
pub(super) fn draw_band(ui: &egui::Ui, scale: &Scale, (a, b): (f64, f64)) {
    let strip = scale.strip;
    let painter = ui.painter_at(strip);
    let (xa, xb) = (scale.x_of(a).max(strip.left()), scale.x_of(b).min(strip.right()));
    let shade = egui::Color32::from_black_alpha(150);
    painter.rect_filled(egui::Rect::from_x_y_ranges(strip.left()..=xa, strip.y_range()), 0.0, shade);
    painter.rect_filled(egui::Rect::from_x_y_ranges(xb..=strip.right(), strip.y_range()), 0.0, shade);
    if xa < xb {
        let band = egui::Rect::from_x_y_ranges(xa..=xb, strip.top()..=strip.top() + 4.0);
        painter.rect_filled(band, 0.0, RANGE_COLOR);
    }
}

/// The ends as brackets: "[" at the start, "]" at the end, wings towards the inside.
pub(super) fn draw_handles(ui: &egui::Ui, scale: &Scale, handles: &[Handle]) {
    let strip = scale.strip;
    let painter = ui.painter_at(strip);
    for handle in handles {
        let x = handle.x;
        let (width, wing) = if handle.active { (4.0, 12.0) } else { (3.0, 9.0) };
        let bar = egui::Rect::from_x_y_ranges((x - width / 2.0)..=(x + width / 2.0), strip.y_range());
        painter.rect_filled(bar, 1.0, RANGE_COLOR);
        for y in [strip.top(), strip.bottom() - width] {
            let tip = x + handle.inward() * wing;
            let flag = egui::Rect::from_x_y_ranges(x.min(tip)..=x.max(tip), y..=y + width);
            painter.rect_filled(flag, 1.0, RANGE_COLOR);
        }
    }
}
