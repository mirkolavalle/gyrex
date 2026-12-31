//! The curves of the keyframes, each one with a drawing of how the view moves: their menu, and the popup of a
//! keyframe.

use eframe::egui;
use egui_phosphor::regular as icons;

use crate::playback::format_time;
use crate::reframe::{Curve, Framing, Keyframe, Keyframes};
use crate::tr;
use crate::{i18n, theme};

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

/// Size of a drawing in the menu; in the popup it is `ENLARGED` times as big.
const DRAWING: egui::Vec2 = egui::vec2(52.0, 32.0);
const ENLARGED: f32 = 2.5;
/// Part of a drawing that goes from one framing (bottom) to the other (top): above it there is room for the
/// curves that go past.
const RISE: f32 = 19.0;
const MARGIN: f32 = 4.5;

/// Name of a curve.
fn label(curve: Curve) -> String {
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

/// How the view moves, in a few words.
fn hint(curve: Curve) -> String {
    match curve {
        Curve::Smooth => tr!("timeline-curve-smooth-hint"),
        Curve::Linear => tr!("timeline-curve-linear-hint"),
        Curve::EaseIn => tr!("timeline-curve-ease-in-hint"),
        Curve::EaseOut => tr!("timeline-curve-ease-out-hint"),
        Curve::Quick => tr!("timeline-curve-quick-hint"),
        Curve::Cut => tr!("timeline-curve-cut-hint"),
        Curve::Continuous => tr!("timeline-curve-continuous-hint"),
        Curve::Back => tr!("timeline-curve-back-hint"),
        Curve::Elastic => tr!("timeline-curve-elastic-hint"),
        Curve::ContinuousElastic => tr!("timeline-curve-continuous-elastic-hint"),
    }
}

/// What a keyframe does: its curve, and the time of the next one (`None` = it is the last).
pub(super) fn popup(ui: &mut egui::Ui, keyframe: &Keyframe, next: Option<f64>) {
    let Some(next) = next else {
        ui.strong(format_time(keyframe.time));
        ui.label(tr!("timeline-keyframe-last"));
        return;
    };
    ui.set_max_width(230.0);
    ui.strong(label(keyframe.curve));
    let (area, _) = ui.allocate_exact_size(DRAWING * ENLARGED, egui::Sense::hover());
    draw(ui.painter(), area, keyframe.curve, theme::colors().keyframe);
    ui.label(hint(keyframe.curve));
    ui.weak(tr!(
        "timeline-keyframe-stretch",
        from = format_time(keyframe.time),
        arrow = icons::ARROW_RIGHT,
        to = format_time(next),
        seconds = i18n::decimal(next - keyframe.time, 1)
    ));
}

/// The curves, one per row; returns the one chosen.
pub(super) fn menu(ui: &mut egui::Ui, current: Curve) -> Option<Curve> {
    let mut chosen = None;
    let font = egui::TextStyle::Button.resolve(ui.style());
    let names = CURVES.map(|c| ui.painter().layout_no_wrap(label(c), font.clone(), egui::Color32::PLACEHOLDER));
    let gap = ui.spacing().item_spacing.x;
    let width = DRAWING.x + 2.0 * gap + names.iter().map(|n| n.size().x).fold(0.0, f32::max) + gap;
    ui.spacing_mut().item_spacing.y = 0.0;
    for (curve, name) in CURVES.into_iter().zip(names) {
        let (row, response) = ui.allocate_exact_size(egui::vec2(width, DRAWING.y), egui::Sense::click());
        let selected = curve == current;
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, selected, name.text()));
        let visuals = ui.style().interact_selectable(&response, selected);
        let lit = selected || response.hovered() || response.has_focus();
        if lit {
            ui.painter().rect_filled(row, visuals.corner_radius, visuals.weak_bg_fill);
        }
        let color = if lit { visuals.text_color() } else { theme::colors().keyframe };
        draw(ui.painter(), egui::Rect::from_min_size(row.min, DRAWING), curve, color);
        let at = egui::pos2(row.left() + DRAWING.x + gap, row.center().y - name.size().y / 2.0);
        ui.painter().galley(at, name, visuals.text_color());
        if response.clicked() {
            chosen = Some(curve);
        }
    }
    chosen
}

/// How far the view has gone (up) over time (right), with a dot on each keyframe; as big as `area`.
fn draw(painter: &egui::Painter, area: egui::Rect, curve: Curve, color: egui::Color32) {
    let scale = area.width() / DRAWING.x;
    let (line, dots) = shape(curve);
    let place = |[t, s]: [f32; 2]| {
        area.left_bottom() + scale * egui::vec2(MARGIN + t * (DRAWING.x - 2.0 * MARGIN), -MARGIN - s * RISE)
    };
    // bigger, but not as thick as an enlarged one
    let thickness = scale.sqrt();
    painter.add(egui::Shape::line(line.into_iter().map(place).collect(), egui::Stroke::new(1.8 * thickness, color)));
    for dot in dots {
        painter.circle_filled(place(dot), 2.5 * thickness, color);
    }
}

/// The line and the keyframes as (time, how far), both from 0 to 1, taken from the path that moves the
/// view. The two continuous curves only make sense across more keyframes.
fn shape(curve: Curve) -> (Vec<[f32; 2]>, Vec<[f32; 2]>) {
    const STEPS: u32 = 48;
    let points: &[[f32; 2]] = match curve {
        Curve::Continuous => &[[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]],
        Curve::ContinuousElastic => &[[0.0, 0.0], [0.25, 1.0], [0.75, 1.0], [1.0, 0.0]],
        _ => &[[0.0, 0.0], [1.0, 1.0]],
    };
    let keyframe = |&[time, pitch]: &[f32; 2]| Keyframe {
        time: time.into(),
        framing: Framing { yaw: 0.0, pitch, roll: 0.0, fov: 90.0 },
        curve,
        followed: None,
    };
    let path = Keyframes::from_vec(points.iter().map(keyframe).collect());
    let mut line: Vec<[f32; 2]> = (0..=STEPS)
        .map(|i| i as f32 / STEPS as f32)
        .filter_map(|t| path.framing_at(t.into()).map(|f| [t, f.pitch]))
        .collect();
    if curve == Curve::Cut {
        // the jump is upright
        line = vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]];
    }
    (line, points.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawings_stay_inside() {
        for curve in CURVES {
            let (line, dots) = shape(curve);
            assert!(line.len() > 2, "{curve:?}");
            for [_, s] in line.iter().chain(&dots) {
                let y = MARGIN + s * RISE;
                assert!((1.0..=DRAWING.y - 1.0).contains(&y), "{curve:?}: {y}");
            }
        }
    }

    #[test]
    fn drawings_differ() {
        for (i, a) in CURVES.iter().enumerate() {
            for b in &CURVES[i + 1..] {
                assert_ne!(shape(*a), shape(*b), "{a:?} and {b:?}");
            }
        }
    }
}
