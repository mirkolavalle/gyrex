//! The speed changes in their lane, under that of the keyframes: a block for each, between two
//! brackets like those of the export ranges, with its speed written on it. Its ends are dragged, or the whole of it by the middle; a click on it opens its menu. The lane is a
//! bar like that of the tools above the timeline, which says what it is for while it is empty: without, it
//! would look like space left by mistake.

use eframe::egui;

use super::{Interaction, Scale};
use crate::app::widgets::{checkbox, menu_entries, menu_inset, menu_options};
use crate::i18n::decimal;
use crate::marks::{self, Range};
use crate::media::video::fps_text;
use crate::playback::format_time;
use crate::reframe::speed::{Change, Rate, Speed, Speeds};
use crate::theme;
use crate::tr;

/// How far from an end the mouse takes it, inside the block (less in a short one) and outside.
const INSIDE: f32 = 7.0;
const OUTSIDE: f32 = 4.0;
/// The brackets: thickness of the side, length and thickness of the wings.
const BRACKET: f32 = 3.0;
const WING: f32 = 8.0;
const THIN: f32 = 2.0;

/// A change in the visible part.
pub(super) struct Block {
    area: egui::Rect,
    rate: Rate,
    /// Under the pointer or dragged.
    active: bool,
}

/// Which end is taken by a mouse at `x`, on a block from `left` to `right`: `true` = the start.
fn end_at(x: f32, left: f32, right: f32) -> Option<bool> {
    let inside = INSIDE.min((right - left) / 3.0);
    if x <= left + inside {
        Some(true)
    } else {
        (x >= right - inside).then_some(false)
    }
}

/// Where the mouse takes block `i`: a little outside too, up to half way to the one next to it.
fn reach(sides: &[(f32, f32)], i: usize) -> std::ops::RangeInclusive<f32> {
    let (left, right) = sides[i];
    let before = i.checked_sub(1).map_or(OUTSIDE, |i| OUTSIDE.min((left - sides[i].1) / 2.0));
    let after = sides.get(i + 1).map_or(OUTSIDE, |next| OUTSIDE.min((next.0 - right) / 2.0));
    left - before..=right + after
}

/// Reads the mouse. What was asked goes into `result`; `fps` are the frames per second of the video.
pub(super) fn edit(ui: &egui::Ui, lane: egui::Rect, scale: &Scale, speeds: &Speeds, fps: Option<f64>, result: &mut Interaction) -> Vec<Block> {
    // where there is nothing: the menu of the timeline. Under the blocks, which win where they are
    let empty = ui.interact(lane, ui.scope_id().with("speed lane"), egui::Sense::click());
    let time = empty.interact_pointer_pos().map(|p| scale.time_at(p.x));
    result.on_handles.push((empty.clone(), time));
    if !speeds.is_empty() {
        empty.on_hover_text_at_pointer(tr!("speed-lane-hint"));
    }

    let sides: Vec<(f32, f32)> = speeds.iter().map(|(r, _)| (scale.x_of(r.start), scale.x_of(r.end))).collect();
    let mut blocks = Vec::new();
    for (i, (range, speed)) in speeds.iter().enumerate() {
        let (left, right) = sides[i];
        let reach = egui::Rect::from_x_y_ranges(reach(&sides, i), lane.y_range()).intersect(lane);
        if reach.width() <= 0.0 {
            continue; // outside the visible part
        }
        let r = ui.interact(reach, ui.scope_id().with(("speed", i)), egui::Sense::click_and_drag());
        // where it was taken when the mouse was pressed, as long as it is dragged: which end, and how many
        // seconds after its start
        let id = r.id.with("taken");
        if r.drag_started()
            && let Some(p) = ui.input(|i| i.pointer.press_origin())
        {
            ui.data_mut(|d| d.insert_temp(id, (end_at(p.x, left, right), scale.time_at(p.x) - range.start)));
        }
        if r.dragged()
            && let (Some((end, after)), Some(p)) = (ui.data(|d| d.get_temp::<(Option<bool>, f64)>(id)), r.interact_pointer_pos())
        {
            // where it must stop is up to `Marks`
            let t = scale.time_at(p.x);
            result.speed = Some(Change::Place(match end {
                Some(true) => marks::Change::DragStart(i, t),
                Some(false) => marks::Change::DragEnd(i, t),
                None => marks::Change::Move(i, t - after),
            }));
            ui.ctx().set_cursor_icon(if end.is_some() { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::Grabbing });
        } else if let Some(p) = r.hover_pos() {
            let on_end = end_at(p.x, left, right).is_some();
            ui.ctx().set_cursor_icon(if on_end { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::PointingHand });
        }
        if let Some(change) = menu(&r, i, range, speed, fps) {
            result.speed = Some(change);
        }
        blocks.push(Block { area: egui::Rect::from_x_y_ranges(left..=right, lane.y_range()), rate: speed.rate, active: r.hovered() || r.dragged() });
        r.on_hover_text(hint(range, speed.rate, speeds.lasting(range.start, range.end)));
    }
    blocks
}

/// "4× from 0:10 to 0:20: 10.0 s become 2.5 s".
fn hint(range: Range, rate: Rate, shown: f64) -> String {
    let seconds = |s: f64| decimal(s, 1);
    tr!(
        "speed-hint",
        speed = rate.label(),
        start = format_time(range.start),
        end = format_time(range.end),
        recorded = seconds(range.length()),
        shown = seconds(shown)
    )
}

/// The speeds, how to get there, and removing: with either button of the mouse.
fn menu(block: &egui::Response, i: usize, range: Range, current: Speed, fps: Option<f64>) -> Option<Change> {
    let mut asked = None;
    let open = (block.clicked() || block.secondary_clicked()).then_some(egui::SetOpenCommand::Bool(true));
    egui::Popup::menu(block).open_memory(open).at_pointer_fixed().show(|ui| {
        menu_entries(ui);
        let (from, to) = (format_time(range.start), format_time(range.end));
        menu_inset(ui, |ui| ui.weak(tr!("speed-menu", start = from, end = to)));
        ui.scope(|ui| {
            menu_options(ui);
            for rate in Rate::ALL {
                let button = egui::Button::selectable(rate == current.rate, rate.label());
                let why = || fps.map_or_else(|| tr!("speed-unknown-frames"), |fps| tr!("speed-few-frames", fps = fps_text(fps)));
                if ui.add_enabled(rate.fits(fps), button).on_disabled_hover_text(why()).clicked() {
                    asked = Some(Change::Rate(i, rate));
                    ui.close();
                }
            }
        });
        ui.separator();
        let mut gradual = current.gradual;
        let choice = menu_inset(ui, |ui| checkbox(ui, &mut gradual, tr!("speed-gradual")));
        if choice.on_hover_text(tr!("speed-gradual-hint")).changed() {
            asked = Some(Change::Gradual(i, gradual));
        }
        ui.separator();
        if ui.button(tr!("speed-remove")).clicked() {
            asked = Some(Change::Place(marks::Change::Remove(i)));
            ui.close();
        }
    });
    asked
}

/// The lane and its blocks. Two that touch stay apart by a hair. `hint`: it is empty, and says what it is for.
pub(super) fn draw(ui: &egui::Ui, lane: egui::Rect, blocks: &[Block], hint: bool) {
    let colors = theme::colors();
    // from side to side of the panel, down to its bottom
    let panel = ui.clip_rect();
    ui.painter().rect_filled(egui::Rect::from_x_y_ranges(panel.x_range(), lane.top() - 2.0..=panel.bottom()), 0.0, colors.tools);
    let painter = ui.painter_at(lane);
    if hint {
        let font = egui::FontId::proportional(11.5);
        painter.text(lane.center(), egui::Align2::CENTER_CENTER, tr!("speed-lane-hint"), font, ui.visuals().weak_text_color());
    }
    for block in blocks {
        let mut area = block.area.shrink2(egui::vec2(0.5, 1.0));
        if area.width() < BRACKET {
            area = egui::Rect::from_center_size(area.center(), egui::vec2(BRACKET, area.height()));
        }
        painter.rect_filled(area, 2.0, colors.speed_fill(block.active));
        brackets(&painter, area, colors.speed);
        // in the middle of what is visible, if there is room
        let visible = area.intersect(lane);
        let text = painter.layout_no_wrap(block.rate.label(), egui::FontId::proportional(11.5), colors.speed_text);
        if text.size().x + 4.0 <= visible.width() {
            painter.galley(visible.center() - text.mesh_bounds.center().to_vec2(), text, colors.speed_text);
        }
    }
}

/// "[" and "]" at the sides of `area`; in a short one they get shorter.
fn brackets(painter: &egui::Painter, area: egui::Rect, color: egui::Color32) {
    let wing = WING.min(area.width() / 2.0);
    let side = BRACKET.min(wing);
    for (outer, inward) in [(area.left(), 1.0), (area.right(), -1.0)] {
        let bar = |width: f32, y: egui::Rangef| {
            let inner = outer + inward * width;
            painter.rect_filled(egui::Rect::from_x_y_ranges(outer.min(inner)..=outer.max(inner), y), 1.0, color);
        };
        bar(side, area.y_range());
        bar(wing, egui::Rangef::new(area.top(), area.top() + THIN));
        bar(wing, egui::Rangef::new(area.bottom() - THIN, area.bottom()));
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// Each has its own side of where they touch.
    #[test]
    fn next_to_each_other() {
        let sides = [(100.0, 200.0), (200.0, 300.0), (304.0, 320.0), (400.0, 420.0)];
        assert_eq!([0, 1, 2, 3].map(|i| reach(&sides, i)), [96.0..=200.0, 200.0..=302.0, 302.0..=324.0, 396.0..=424.0]);
    }

    #[test]
    fn ends_of_a_block() {
        let ends = |left, right, xs: [f32; 5]| xs.map(|x| end_at(x, left, right));
        assert_eq!(ends(100.0, 200.0, [97.0, 106.0, 150.0, 194.0, 203.0]), [Some(true), Some(true), None, Some(false), Some(false)]);
        // a short one still has its two ends, and a middle to click
        assert_eq!(ends(100.0, 106.0, [97.0, 101.0, 103.0, 105.0, 109.0]), [Some(true), Some(true), None, Some(false), Some(false)]);
    }
}
