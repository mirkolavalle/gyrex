//! The reframing keyframes in their lane under the strip: moving them, their menu, drawing.
//! The lane is separate from the strip, so a click there does not jump and the strip's own
//! context menu does not open on them.

use eframe::egui;

use super::draw::Label;
use super::{Interaction, Scale, curves};
use crate::app::widgets::{menu_entries, menu_inset, menu_options};
use crate::app::menu::command_key;
use crate::app::moves::remove_text;
use crate::playback::format_time;
use crate::reframe::follow::Trust;
use crate::reframe::{Curve, Keyframe, Keyframes};
use crate::theme;
use crate::tr;

/// Half-size of a keyframe diamond (normal, under the pointer).
const DIAMOND: f32 = 5.5;
const DIAMOND_HOVER: f32 = 7.5;
/// Of those half way through a ready-made move, which has many.
const DIAMOND_INNER: f32 = 3.0;
/// A keyframe this close (seconds, about one frame) to the position is "here": a jump to a
/// keyframe lands on the first frame at or after its time, up to one frame later.
pub const HERE: f64 = 0.04;

/// What the context menu of a diamond asked.
enum Action {
    Goto,
    Copy,
    Remove,
    /// The whole followed path it belongs to.
    RemoveFollowed,
    SetCurve(Curve),
}

/// What there is to draw after the mouse was read.
pub(super) struct Lane {
    diamonds: Vec<Diamond>,
    /// Time of the keyframe being dragged, and where its diamond is.
    dragged: Option<(f64, f32)>,
}

/// A keyframe in the visible part.
struct Diamond {
    index: usize,
    x: f32,
    /// Under the pointer or dragged.
    active: bool,
}

/// Reads the mouse on the diamonds: drag = move, click = jump, right click = menu. The changes
/// go into `keyframes`, and what the player must know into `result`.
pub(super) fn edit(ui: &egui::Ui, lane: egui::Rect, scale: &Scale, keyframes: &mut Keyframes, result: &mut Interaction) -> Lane {
    // under the diamonds, which win where they are
    followed_line(ui, lane, scale, keyframes, result);
    let mut diamonds = Vec::new();
    let mut dragged = None;
    let mut action = None;
    // as they are now: moving one must not change the others in this round
    let before: Vec<Keyframe> = keyframes.iter().cloned().collect();
    for (index, keyframe) in before.iter().enumerate() {
        let x = scale.x_of(keyframe.time);
        if x < lane.left() - DIAMOND || x > lane.right() + DIAMOND {
            continue; // outside the visible part
        }
        let area = egui::Rect::from_center_size(egui::pos2(x, lane.center().y), egui::vec2(18.0, lane.height()));
        let r = ui.interact(area, ui.scope_id().with(("keyframe", index)), egui::Sense::click_and_drag());
        if r.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
            && let Some(time) = keyframes.drag(index, scale.time_at(p.x))
        {
            result.keyframes_changed = true;
            dragged = Some((time, x));
        }
        if r.clicked() {
            result.seek_to = Some(keyframe.time);
        }
        if let Some(chosen) = menu(&r, keyframe, index + 1 == before.len()) {
            action = Some((index, chosen));
        }
        diamonds.push(Diamond { index, x, active: r.hovered() || r.dragged() });
        r.on_hover_ui(|ui| curves::popup(ui, keyframe, before.get(index + 1).map(|k| k.time)));
    }
    match action {
        Some((i, Action::Goto)) => result.seek_to = Some(before[i].time),
        Some((i, Action::Copy)) => result.copy = Some(before[i].time),
        Some((i, Action::Remove)) => {
            keyframes.remove(i);
            result.keyframes_changed = true;
        }
        Some((i, Action::RemoveFollowed)) => result.remove_followed = Some(before[i].time),
        Some((i, Action::SetCurve(c))) => {
            keyframes.set_curve(i, c);
            result.keyframes_changed = true;
        }
        None => {}
    }
    Lane { diamonds, dragged }
}

/// The line of a followed path or of a ready-made move: what it is, and its menu.
fn followed_line(ui: &egui::Ui, lane: egui::Rect, scale: &Scale, keyframes: &Keyframes, result: &mut Interaction) {
    let r = ui.interact(lane, ui.scope_id().with("followed line"), egui::Sense::click());
    // where the menu was opened, while it stays open
    let id = r.id.with("time");
    let over = r.hover_pos().map(|p| scale.time_at(p.x)).filter(|t| keyframes.stretch_at(*t).is_some());
    if r.secondary_clicked() {
        ui.data_mut(|d| d.insert_temp(id, over));
    }
    if let Some(time) = ui.data(|d| d.get_temp::<Option<f64>>(id)).flatten() {
        r.context_menu(|ui| {
            menu_entries(ui);
            if ui.button(remove_text(keyframes.is_move_at(time))).clicked() {
                result.remove_followed = Some(time);
                ui.close();
            }
        });
    }
    if let Some(time) = over {
        r.on_hover_text_at_pointer(if keyframes.is_move_at(time) { tr!("move-line-hint") } else { tr!("follow-colors") });
    }
}

/// Context menu of a diamond; the last keyframe has no curve towards a next one.
fn menu(diamond: &egui::Response, keyframe: &Keyframe, is_last: bool) -> Option<Action> {
    let mut action = None;
    diamond.context_menu(|ui| {
        menu_entries(ui);
        menu_inset(ui, |ui| ui.weak(tr!("timeline-keyframe-at", time = format_time(keyframe.time))));
        if ui.button(tr!("timeline-keyframe-go")).clicked() {
            action = Some(Action::Goto);
            ui.close();
        }
        if ui.add(egui::Button::new(tr!("keyframes-copy")).shortcut_text(command_key(ui.ctx(), egui::Key::C))).clicked() {
            action = Some(Action::Copy);
            ui.close();
        }
        if ui.add(egui::Button::new(tr!("timeline-keyframe-remove")).shortcut_text(tr!("key-delete"))).clicked() {
            action = Some(Action::Remove);
            ui.close();
        }
        if let Some(made) = keyframe.followed
            && ui.button(remove_text(made.score.is_none())).clicked()
        {
            action = Some(Action::RemoveFollowed);
            ui.close();
        }
        ui.add_enabled_ui(!is_last, |ui| {
            ui.menu_button(tr!("timeline-keyframe-curve"), |ui| {
                menu_options(ui);
                if let Some(c) = curves::menu(ui, keyframe.curve) {
                    action = Some(Action::SetCurve(c));
                    ui.close();
                }
            });
        });
    });
    action
}

impl Lane {
    /// The segments, the diamonds and the time of the one being dragged. `shown` = position of
    /// the video, `followed` as in `timeline::show`.
    pub fn draw(&self, ui: &egui::Ui, lane: egui::Rect, scale: &Scale, keyframes: &Keyframes, shown: f64, followed: Option<(f64, f64, f32)>) {
        let painter = ui.painter_at(lane);
        painter.rect_filled(lane, 3.0, theme::colors().lane);
        let y = lane.center().y;
        for pair in keyframes.as_slice().windows(2) {
            let (xa, xb) = (scale.x_of(pair[0].time), scale.x_of(pair[1].time));
            if xb >= lane.left() && xa <= lane.right() {
                let points = [egui::pos2(xa, y), egui::pos2(xb, y)];
                match (pair[0].followed, pair[1].followed) {
                    (Some(a), Some(b)) if a.stretch == b.stretch => draw_followed(&painter, points, color_of(&pair[0])),
                    _ => draw_segment(&painter, points, pair[0].curve),
                }
            }
        }
        // still growing, up to the frame shown
        if let Some((a, b, score)) = followed {
            draw_followed(&painter, [a, b].map(|t| egui::pos2(scale.x_of(t), y)), theme::colors().trust(Trust::of(score)));
        }
        for diamond in &self.diamonds {
            let Some(k) = keyframes.get(diamond.index) else { continue };
            // white (or black) = the position is on that keyframe
            let fill = if (k.time - shown).abs() <= HERE { theme::colors().keyframe_here } else { color_of(k) };
            let size = match diamond.active {
                true => DIAMOND_HOVER,
                false if keyframes.is_inside_move(diamond.index) => DIAMOND_INNER,
                false => DIAMOND,
            };
            draw_diamond(&painter, egui::pos2(diamond.x, y), size, fill);
        }
        // above the lane, like the time under the pointer
        if let Some((time, x)) = self.dragged {
            let strip = scale.strip;
            let center = egui::pos2(x.clamp(strip.left() + 30.0, strip.right() - 30.0), strip.bottom() - 14.0);
            Label { text: format_time(time), size: 13.0, margin: egui::vec2(12.0, 6.0), rounding: 4.0, alpha: 210 }.draw(&ui.painter_at(strip), center);
        }
    }
}

/// Made by following a subject: how sure it is from there to the next one. The others are all alike.
fn color_of(k: &Keyframe) -> egui::Color32 {
    let score = k.followed.and_then(|f| f.score);
    score.map_or(theme::colors().keyframe, |s| theme::colors().trust(Trust::of(s)))
}

/// Where a subject was followed, or a ready-made move: thicker than the other segments.
fn draw_followed(painter: &egui::Painter, points: [egui::Pos2; 2], color: egui::Color32) {
    painter.line_segment(points, egui::Stroke::new(5.0, color.gamma_multiply(0.8)));
}

/// Thin line between two keyframes: dashed = hard cut, brighter and thicker = continuous.
fn draw_segment(painter: &egui::Painter, points: [egui::Pos2; 2], curve: Curve) {
    let color = theme::colors().keyframe;
    let thin = egui::Stroke::new(1.5, color.gamma_multiply(0.55));
    match curve {
        Curve::Cut => {
            painter.extend(egui::Shape::dashed_line(&points, thin, 4.0, 3.0));
        }
        Curve::Continuous | Curve::ContinuousElastic => {
            painter.line_segment(points, egui::Stroke::new(2.5, color.gamma_multiply(0.9)));
        }
        _ => {
            painter.line_segment(points, thin);
        }
    }
}

fn draw_diamond(painter: &egui::Painter, center: egui::Pos2, h: f32, fill: egui::Color32) {
    let corners = [egui::vec2(-h, 0.0), egui::vec2(0.0, -h), egui::vec2(h, 0.0), egui::vec2(0.0, h)];
    painter.add(egui::Shape::convex_polygon(
        corners.map(|c| center + c).to_vec(),
        fill,
        egui::Stroke::new(1.0, egui::Color32::from_black_alpha(200)),
    ));
}
