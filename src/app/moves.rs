//! The menu of the ready-made camera moves, and writing their keyframes.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::widgets::menu_entries;
use super::{Gyrex, timeline};
use crate::reframe::{Framing, MOVES, Move, scene};
use crate::{i18n, tr};

fn label(m: Move) -> String {
    match m {
        Move::Spiral => tr!("move-spiral"),
        Move::Bounce => tr!("move-bounce"),
        Move::FromTube => tr!("move-from-tube"),
        Move::TakeOff => tr!("move-take-off"),
        Move::RollingTakeOff => tr!("move-rolling-take-off"),
        Move::PlanetTurn => tr!("move-planet-turn"),
        Move::PlanetToTube => tr!("move-planet-to-tube"),
        Move::Leap => tr!("move-leap"),
        Move::FullTurn => tr!("move-full-turn"),
        Move::Roll => tr!("move-roll"),
    }
}

fn hint(m: Move) -> String {
    match m {
        Move::Spiral => tr!("move-spiral-hint"),
        Move::Bounce => tr!("move-bounce-hint"),
        Move::FromTube => tr!("move-from-tube-hint"),
        Move::TakeOff => tr!("move-take-off-hint"),
        Move::RollingTakeOff => tr!("move-rolling-take-off-hint"),
        Move::PlanetTurn => tr!("move-planet-turn-hint"),
        Move::PlanetToTube => tr!("move-planet-to-tube-hint"),
        Move::Leap => tr!("move-leap-hint"),
        Move::FullTurn => tr!("move-full-turn-hint"),
        Move::Roll => tr!("move-roll-hint"),
    }
}

/// The submenu with the moves, each with how long it takes; returns the one chosen.
pub(super) fn moves_menu(ui: &mut egui::Ui) -> Option<Move> {
    let mut chosen = None;
    ui.menu_button(format!("{}  {}", icons::VIDEO_CAMERA, tr!("menu-framing-moves")), |ui| {
        menu_entries(ui);
        for (i, group) in MOVES.iter().enumerate() {
            if i > 0 {
                ui.separator();
            }
            for &m in *group {
                let seconds = tr!("move-seconds", seconds = seconds(m));
                let r = ui.add(egui::Button::new(label(m)).shortcut_text(seconds));
                // beside the entry: under it, it would hide the next ones
                let mut tooltip = egui::Tooltip::for_enabled(&r);
                tooltip.popup = tooltip.popup.align(egui::RectAlign::RIGHT);
                tooltip.show(|ui| ui.label(hint(m)));
                if r.clicked() {
                    chosen = Some(m);
                    ui.close();
                }
            }
        }
    });
    chosen
}

/// The menu entry that takes away a move, or a followed path.
pub(super) fn remove_text(is_move: bool) -> String {
    if is_move { tr!("move-remove") } else { tr!("follow-remove") }
}

fn seconds(m: Move) -> String {
    let s = m.seconds();
    if s.fract() == 0.0 { format!("{s:.0}") } else { i18n::decimal(s, 1) }
}

impl Gyrex {
    /// Writes the keyframes of a move from second `t` (`None` = the one shown) and goes there. Asks before
    /// replacing others.
    pub(super) fn add_move(&mut self, m: Move, t: Option<f64>, seek_to: &mut Option<f64>) {
        let Some(v) = &self.video else { return };
        let t = t.unwrap_or(v.position);
        let here = (t - v.position).abs() <= timeline::HERE;
        let start = v.keyframes.nearest_within(t, timeline::HERE).and_then(|i| v.keyframes.get(i)).map_or(t, |k| k.time);
        // what is seen there: elsewhere the view goes where the keyframes say
        let view = Framing::from_view(&self.view);
        let shown = if here { view } else { v.keyframes.framing_at(start).unwrap_or(view) };
        if v.duration.is_some_and(|d| start + m.seconds() > d) {
            self.say(tr!("move-no-room", seconds = seconds(m)));
            return;
        }
        let stretch = v.keyframes.new_stretch();
        let points = m.keyframes(start, shown, scene(&v.keyframes, start, shown), stretch);
        if !here {
            *seek_to = Some(start);
        }
        self.write_move(stretch, points);
    }
}
