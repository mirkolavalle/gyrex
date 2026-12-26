//! The reframing keyframes in their lane under the strip: moving them, their menu, drawing.
//! The lane is separate from the strip, so a click there does not jump and the strip's own
//! context menu does not open on them.

use eframe::egui;

use super::draw::Label;
use super::{Interaction, Scale};
use crate::playback::format_time;
use crate::reframe::follow::Trust;
use crate::reframe::{Curve, Keyframe, Keyframes};
use crate::theme;
use crate::tr;

/// Half-size of a keyframe diamond (normal, under the pointer).
const DIAMOND: f32 = 5.5;
const DIAMOND_HOVER: f32 = 7.5;
/// A keyframe this close (seconds, about one frame) to the position is "here": a jump to a
/// keyframe lands on the first frame at or after its time, up to one frame later.
pub const HERE: f64 = 0.04;

const CURVES: [Curve; 10] = [
    Curve::Smooth,
    Curve::Linear,
    Curve::EaseIn,
    Curve::EaseOut,
    Curve::Quick,
    Curve::Cut,
    Curve::Continuous,
    Curve::Back,
    Curve::Elastic,
    Curve::ContinuousElastic,
];

/// Name of a curve (menu).
fn curve_label(curve: Curve) -> String {
    match curve {
        Curve::Smooth => tr!("timeline-curve-smooth"),
        Curve::Linear => tr!("timeline-curve-linear"),
        Curve::EaseIn => tr!("timeline-curve-ease-in"),
        Curve::EaseOut => tr!("timeline-curve-ease-out"),
        Curve::Quick => tr!("timeline-curve-quick"),
        Curve::Cut => tr!("timeline-curve-cut"),
        Curve::Continuous => tr!("timeline-curve-continuous"),
        Curve::Back => tr!("timeline-curve-back"),
        Curve::Elastic => tr!("timeline-curve-elastic"),
        Curve::ContinuousElastic => tr!("timeline-curve-continuous-elastic"),
    }
}

/// What the context menu of a diamond asked.
enum Action {
    Goto,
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
            && let Some(time) = keyframes.move_to(index, scale.time_at(p.x))
        {
            result.keyframes_changed = true;
            dragged = Some((time, x));
        }
        if r.clicked() {
            result.keyframe_seek = Some(keyframe.time);
        }
        if let Some(chosen) = menu(&r, keyframe, index + 1 == before.len()) {
            action = Some((index, chosen));
        }
        diamonds.push(Diamond { index, x, active: r.hovered() || r.dragged() });
    }
    match action {
        Some((i, Action::Goto)) => result.keyframe_seek = Some(before[i].time),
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

/// The line of a followed path: what its colours mean, and its menu.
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
            if ui.button(tr!("follow-remove")).clicked() {
                result.remove_followed = Some(time);
                ui.close();
            }
        });
    }
    if over.is_some() {
        r.on_hover_text_at_pointer(tr!("follow-colors"));
    }
}

/// Context menu of a diamond; the last keyframe has no curve towards a next one.
fn menu(diamond: &egui::Response, keyframe: &Keyframe, is_last: bool) -> Option<Action> {
    let mut action = None;
    diamond.context_menu(|ui| {
        ui.weak(tr!("timeline-keyframe-at", time = format_time(keyframe.time)));
        if ui.button(tr!("timeline-keyframe-go")).clicked() {
            action = Some(Action::Goto);
            ui.close();
        }
        if ui.button(tr!("timeline-keyframe-remove")).clicked() {
            action = Some(Action::Remove);
            ui.close();
        }
        if keyframe.followed.is_some() && ui.button(tr!("follow-remove")).clicked() {
            action = Some(Action::RemoveFollowed);
            ui.close();
        }
        ui.add_enabled_ui(!is_last, |ui| {
            ui.menu_button(tr!("timeline-keyframe-curve"), |ui| {
                for c in CURVES {
                    if ui.radio(keyframe.curve == c, curve_label(c)).clicked() {
                        action = Some(Action::SetCurve(c));
                        ui.close();
                    }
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
                    (Some(a), Some(b)) if a.stretch == b.stretch => draw_followed(&painter, points, a.score),
                    _ => draw_segment(&painter, points, pair[0].curve),
                }
            }
        }
        // still growing, up to the frame shown
        if let Some((a, b, score)) = followed {
            draw_followed(&painter, [a, b].map(|t| egui::pos2(scale.x_of(t), y)), score);
        }
        for diamond in &self.diamonds {
            let Some(k) = keyframes.get(diamond.index) else { continue };
            // white (or black) = the position is on that keyframe
            let fill = if (k.time - shown).abs() <= HERE { theme::colors().keyframe_here } else { color_of(k) };
            draw_diamond(&painter, egui::pos2(diamond.x, y), diamond.active, fill);
        }
        // above the lane, like the time under the pointer
        if let Some((time, x)) = self.dragged {
            let strip = scale.strip;
            let center = egui::pos2(x.clamp(strip.left() + 30.0, strip.right() - 30.0), strip.bottom() - 14.0);
            Label { text: format_time(time), size: 13.0, margin: egui::vec2(12.0, 6.0), rounding: 4.0, alpha: 210 }.draw(&ui.painter_at(strip), center);
        }
    }
}

/// Set by hand, or made by following a subject: then how sure it is from there to the next one.
fn color_of(k: &Keyframe) -> egui::Color32 {
    k.followed.map_or(theme::colors().keyframe, |f| theme::colors().trust(Trust::of(f.score)))
}

/// Where a subject was followed: thicker than the other segments.
fn draw_followed(painter: &egui::Painter, points: [egui::Pos2; 2], score: f32) {
    painter.line_segment(points, egui::Stroke::new(5.0, theme::colors().trust(Trust::of(score)).gamma_multiply(0.8)));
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

fn draw_diamond(painter: &egui::Painter, center: egui::Pos2, active: bool, fill: egui::Color32) {
    let h = if active { DIAMOND_HOVER } else { DIAMOND };
    let corners = [egui::vec2(-h, 0.0), egui::vec2(0.0, -h), egui::vec2(h, 0.0), egui::vec2(0.0, h)];
    painter.add(egui::Shape::convex_polygon(
        corners.map(|c| center + c).to_vec(),
        fill,
        egui::Stroke::new(1.0, egui::Color32::from_black_alpha(200)),
    ));
}
