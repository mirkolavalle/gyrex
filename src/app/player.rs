//! At the bottom: tools and volume, then the timeline. The keys of the playback.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::menu::{Command, command_key, item};
use super::moves::{moves_menu, remove_text};
use super::widgets::{menu_entries, menu_inset, panel_buttons};
use super::{Asked, Gyrex, timeline};
use crate::gpu::view360::View;
use crate::marks::{Change, Range};
use crate::playback::{Playback, format_time};
use crate::reframe::{Framing, speed};
use crate::tr;

/// Jump of the arrow keys and of the buttons next to Play, seconds.
pub(super) const STEP: f64 = 5.0;

impl Gyrex {
    /// Bottom: a thin row with the tools on the left and the audio on the right, then the
    /// timeline (strip of thumbnails). With a folder
    /// open and no video yet it is there but empty, so that nothing moves when one is chosen.
    pub(super) fn bottom_panel(&mut self, ui: &mut egui::Ui, asked: &mut Asked) {
        if self.video.is_none() && self.library.is_none() {
            return;
        }
        egui::Panel::bottom("player").show(ui, |ui| {
            ui.reset_style();
            let (top, behind) = (ui.max_rect().top(), ui.painter().add(egui::Shape::Noop));
            ui.add_space(2.0);
            let row = ui.horizontal(|ui| self.tools_and_volume(ui, asked)).response.rect;
            // from side to side of the panel
            let band = egui::Rect::from_x_y_ranges(ui.clip_rect().x_range(), top - 2.0..=row.bottom() + 4.0);
            ui.painter().set(behind, egui::Shape::rect_filled(band, 0.0, crate::theme::colors().tools));
            self.timeline(ui, asked);
            ui.add_space(4.0);
        });
    }

    fn timeline(&mut self, ui: &mut egui::Ui, asked: &mut Asked) {
        let following = self.followed_last();
        let Some((v, duration)) = self.video.as_mut().and_then(|v| v.duration.map(|d| (v, d))) else {
            timeline::show_empty(ui);
            return;
        };
        let shown = self.dragging.unwrap_or(v.position);
        let (ranges, speeds) = (v.marks().ranges().to_vec(), v.speeds().clone());
        let follow = v.is_playing() && self.dragging.is_none();
        let timeline::Interaction {
            response: r,
            pointer_time: at,
            dragged_end,
            speed,
            on_handles,
            seek_to,
            keyframes_changed,
            copy,
            remove_followed,
        } = timeline::show(ui, v.filmstrip.as_ref(), &mut v.timeline_zoom, duration, shown, &ranges, follow, &mut v.keyframes, following, &speeds, v.fps);
        if keyframes_changed {
            v.keyframes_changed();
        }
        if copy.is_some() {
            asked.command = Some(Command::CopyKeyframe(copy));
        }
        if let Some(t) = remove_followed {
            asked.command = Some(Command::RemoveFollowed(t));
        }
        if seek_to.is_some() {
            asked.seek_to = seek_to;
        }
        // only when a handle is dragged (not to undo a request from the menu)
        if dragged_end.is_some() {
            asked.marks = dragged_end;
        }
        if speed.is_some() {
            asked.speeds = speed;
        }
        // right click: range commands at the clicked point
        for (r, at) in std::iter::once((r.clone(), at)).chain(on_handles) {
            if r.secondary_clicked() {
                self.context_time = at;
            }
            let here = self.context_time;
            r.context_menu(|ui| timeline_menu(ui, v, here, &self.view, following.is_some(), self.clipboard.len(), asked));
        }
        self.dragged_or_clicked(&r, at, asked);
    }

    fn tools_and_volume(&mut self, ui: &mut egui::Ui, asked: &mut Asked) {
        if let Some(v) = &self.video {
            if self.follow_button(ui) {
                asked.command = Some(Command::Follow);
            }
            if keyframe_button(ui, self.follow.is_none()) {
                asked.command = Some(Command::AddKeyframe);
            }
            marked_ranges(ui, v, self.dragging.unwrap_or(v.position), asked);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            volume_controls(ui, &mut self.volume, &mut self.muted);
            if let Some(warning) = self.video.as_ref().and_then(|v| v.audio_warning.as_ref()) {
                ui.colored_label(crate::theme::colors().warning, format!("{}  {}", icons::WARNING, tr!("player-no-audio"))).on_hover_text(warning);
            }
            ui.separator();
            timeline_zoom_buttons(ui, self.video.as_mut());
        });
    }

    /// Playback keys: space, G, M, arrows, I/O (and changing the marked ranges; with Shift, the speed
    /// changes), N/P.
    pub(super) fn playback_keys(&mut self, ctx: &egui::Context, frame: &eframe::Frame, asked: &mut Asked) {
        // space bar: play/pause (if no button has the focus)
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) && ctx.memory(|m| m.focused().is_none()) {
            asked.toggle_play = true;
        }
        // G: change stabilization mode (Off → Horizon → Locked)
        if ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::G)) {
            self.stabilize = self.stabilize.next();
        }
        // R: rolling shutter correction
        if ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::R)) {
            self.rolling_shutter = !self.rolling_shutter;
        }

        // M: mute
        if ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::M)) {
            self.muted = !self.muted;
        }

        // arrows: ±5 s (with Shift ±30 s)
        if let Some(v) = &self.video
            && ctx.memory(|m| m.focused().is_none())
        {
            let step = if ctx.input(|i| i.modifiers.shift) { 30.0 } else { STEP };
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                asked.seek_to = Some(v.position + step);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                asked.seek_to = Some(v.position - step);
            }
        }

        // I / O: start and end of a range to export; with Shift, of a speed change
        if let Some(v) = &self.video
            && ctx.memory(|m| m.focused().is_none())
        {
            for (key, mark) in [(egui::Key::I, Change::MarkStart(v.position)), (egui::Key::O, Change::MarkEnd(v.position))] {
                // Shift as it was when the key was pressed: it may already be up
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::SHIFT, key)) {
                    asked.speeds = Some(speed::Change::Place(mark));
                } else if ctx.input(|i| i.key_pressed(key)) {
                    asked.marks = Some(mark);
                }
            }
        }
        if let Some(v) = &mut self.video {
            if let Some(change) = asked.marks.take() {
                v.change_marks(change);
            }
            if let Some(change) = asked.speeds.take() {
                v.change_speeds(change);
            }
        }

        // N / P: next / previous video
        if ctx.memory(|m| m.focused().is_none()) {
            if ctx.input(|i| i.key_pressed(egui::Key::N)) {
                self.open_adjacent(1, ctx, frame);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::P)) {
                self.open_adjacent(-1, ctx, frame);
            }
        }
    }
}

/// Adds a keyframe at the frame shown, like the F key. Disabled while a subject is chosen or followed:
/// the keyframes are added by themselves then.
fn keyframe_button(ui: &mut egui::Ui, enabled: bool) -> bool {
    let text = format!("{}  {}", icons::DIAMOND, tr!("keyframe-button"));
    let r = panel_buttons(ui, |ui| ui.add_enabled(enabled, egui::Button::selectable(false, text))).on_hover_text(tr!("keyframe-button-hint"));
    r.surrender_focus();
    r.clicked()
}

/// Right click on the timeline: range, keyframe and export at the clicked second (`here`).
/// `copied`: how many keyframes can be pasted.
fn timeline_menu(ui: &mut egui::Ui, v: &mut Playback, here: Option<f64>, view: &View, following: bool, copied: usize, asked: &mut Asked) {
    menu_entries(ui);
    let range = here.and_then(|t| v.marks().meant_at(t));
    if let Some(t) = here {
        menu_inset(ui, |ui| ui.weak(tr!("timeline-menu-at-time", time = format_time(t))));
    }
    if ui.add(item(icons::BRACKETS_SQUARE, tr!("timeline-mark-in-here")).shortcut_text("I")).clicked() {
        asked.marks = here.map(Change::MarkStart);
        ui.close();
    }
    if ui.add(item(icons::BRACKETS_SQUARE, tr!("timeline-mark-out-here")).shortcut_text("O")).clicked() {
        asked.marks = here.map(Change::MarkEnd);
        ui.close();
    }
    if ui.add_enabled(range.is_some(), egui::Button::new(format!("{}  {}", icons::X, tr!("range-remove")))).clicked() {
        asked.marks = range.map(Change::Remove);
        ui.close();
    }
    ui.separator();
    let with_shift = |key| ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, key));
    let (start, end) = (with_shift(egui::Key::I), with_shift(egui::Key::O));
    if ui.add(item(icons::GAUGE, tr!("speed-start-here")).shortcut_text(start)).clicked() {
        asked.speeds = here.map(|t| speed::Change::Place(Change::MarkStart(t)));
        ui.close();
    }
    if ui.add(item(icons::GAUGE, tr!("speed-end-here")).shortcut_text(end)).clicked() {
        asked.speeds = here.map(|t| speed::Change::Place(Change::MarkEnd(t)));
        ui.close();
    }
    if let Some(i) = here.and_then(|t| v.speeds().at(t))
        && ui.add(item(icons::X, tr!("speed-remove"))).clicked()
    {
        asked.speeds = Some(speed::Change::Place(Change::Remove(i)));
        ui.close();
    }
    ui.separator();
    if ui.add_enabled(here.is_some(), item(icons::DIAMOND, tr!("timeline-add-keyframe-here")).shortcut_text("F")).clicked() {
        // the current framing of the view, at the clicked time
        if let Some(t) = here {
            v.keyframes.set(t, Framing::from_view(view));
            v.keyframes_changed();
        }
        ui.close();
    }
    let paste = item(icons::CLIPBOARD, tr!("keyframes-paste-here", count = copied)).shortcut_text(command_key(ui.ctx(), egui::Key::V));
    if ui.add_enabled(here.is_some() && copied > 0, paste).clicked() {
        asked.command = Some(Command::PasteKeyframes(here));
        ui.close();
    }
    if let Some(t) = here {
        if let Some(m) = moves_menu(ui) {
            asked.command = Some(Command::AddMove(m, Some(t)));
            ui.close();
        }
        if ui.add(item(icons::CROSSHAIR, tr!("timeline-follow-from-here")).shortcut_text("T")).clicked() {
            asked.command = Some(Command::FollowFrom(t));
            ui.close();
        }
        if following && ui.button(format!("{}  {}", icons::CROSSHAIR, tr!("timeline-follow-end-here"))).clicked() {
            asked.command = Some(Command::EndFollow(t));
            ui.close();
        }
        if v.keyframes.stretch_at(t).is_some() && ui.add(item(icons::X, remove_text(v.keyframes.is_move_at(t)))).clicked() {
            asked.command = Some(Command::RemoveFollowed(t));
            ui.close();
        }
    }
    ui.separator();
    if ui.add_enabled(range.is_some(), egui::Button::new(format!("{}  {}", icons::EXPORT, tr!("timeline-export-range")))).clicked() {
        asked.command = here.map(Command::ExportRange);
        ui.close();
    }
}

/// The marked range at second `shown` (the only one, wherever it is), with a button to remove it;
/// outside all of them, how many they are.
fn marked_ranges(ui: &mut egui::Ui, v: &Playback, shown: f64, asked: &mut Asked) {
    let ranges = v.marks().ranges();
    if ranges.is_empty() {
        return;
    }
    ui.add_space(16.0);
    let color = crate::theme::colors().range_text;
    let Some(i) = v.marks().meant_at(shown) else {
        let length = ranges.iter().map(Range::length).sum();
        ui.colored_label(color, tr!("player-ranges", count = ranges.len(), length = format_time(length)))
            .on_hover_text(tr!("player-range-hint"));
        return;
    };
    let Range { start, end } = ranges[i];
    let (from, to, length) = (format_time(start), format_time(end), format_time(end - start));
    let text = if ranges.len() == 1 {
        tr!("player-range", start = from, arrow = icons::ARROW_RIGHT, end = to, length = length)
    } else {
        let number = i + 1;
        tr!("player-range-of", number = number, count = ranges.len(), start = from, arrow = icons::ARROW_RIGHT, end = to, length = length)
    };
    ui.colored_label(color, text).on_hover_text(tr!("player-range-hint"));
    let r = ui
        .add(egui::Button::new(egui::RichText::new(icons::X).size(13.0)).frame(false))
        .on_hover_text(tr!("player-range-remove-hint"));
    if r.clicked() {
        asked.marks = Some(Change::Remove(i));
    }
    r.surrender_focus();
}

/// Volume and mute (from right to left).
fn volume_controls(ui: &mut egui::Ui, volume: &mut f32, muted: &mut bool) {
    ui.spacing_mut().slider_width = 80.0;
    let r = ui.add(egui::Slider::new(volume, 0.0..=1.0).show_value(false).trailing_fill(true));
    r.surrender_focus();
    let speaker = if *muted { icons::SPEAKER_SLASH } else { icons::SPEAKER_HIGH };
    let r = panel_buttons(ui, |ui| ui.selectable_label(*muted, egui::RichText::new(speaker).size(16.0)))
        .on_hover_text(tr!("player-mute"));
    if r.clicked() {
        *muted = !*muted;
    }
    r.surrender_focus();
}

/// An icon to click, centred on what is drawn of it: as a text it would sit lower than the rest of the row.
fn small_icon(ui: &mut egui::Ui, enabled: bool, icon: &str) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| {
        let icon = ui.painter().layout_no_wrap(icon.to_owned(), egui::FontId::proportional(15.0), egui::Color32::PLACEHOLDER);
        let size = egui::vec2(icon.size().x, ui.spacing().interact_size.y);
        let (rect, r) = ui.allocate_exact_size(size, egui::Sense::click());
        let color = ui.style().interact(&r).text_color();
        ui.painter().galley(rect.center() - icon.mesh_bounds.center().to_vec2(), icon, color);
        r
    })
    .inner
}

/// Zoom of the timeline (also Ctrl+wheel on it), from right to left. Disabled without a video.
fn timeline_zoom_buttons(ui: &mut egui::Ui, v: Option<&mut Playback>) {
    let zoomed = v.as_ref().is_some_and(|v| v.timeline_zoom.is_zoomed());
    let all = small_icon(ui, zoomed, icons::ARROWS_OUT_LINE_HORIZONTAL).on_hover_text(tr!("player-zoom-all"));
    let closer = small_icon(ui, v.is_some(), icons::MAGNIFYING_GLASS_PLUS).on_hover_text(tr!("player-zoom-in"));
    let wider = small_icon(ui, zoomed, icons::MAGNIFYING_GLASS_MINUS).on_hover_text(tr!("player-zoom-out"));
    let Some(v) = v else { return };
    let (anchor, duration) = (v.position, v.duration.unwrap_or(0.0));
    if all.clicked() {
        v.timeline_zoom = Default::default();
    }
    if closer.clicked() {
        v.timeline_zoom.zoom_around(2.0, anchor, duration);
    }
    if wider.clicked() {
        v.timeline_zoom.zoom_around(0.5, anchor, duration);
    }
}
