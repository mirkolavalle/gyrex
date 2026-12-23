//! Under and over the video: bottom panel (Play, timeline, time, volume), overlays, keyboard.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::menu::Command;
use super::{MarkChange, Gyrex, timeline};
use crate::app::widgets::checkbox;
use crate::insta360::stabilization::Mode;
use crate::playback::{self, format_time};
use crate::reframe::Framing;
use crate::tr;

/// Height of the information strip at the bottom of the video.
pub(crate) const STRIP_HEIGHT: f32 = 26.0;

impl Gyrex {
    /// Bottom: play/pause next to the timeline (strip of thumbnails, the only progress bar),
    /// then a thin row with the time on the left and the audio on the right.
    pub(super) fn bottom_panel(
        &mut self,
        ui: &mut egui::Ui,
        marks: &mut MarkChange,
        command: &mut Option<Command>,
        toggle_play: &mut bool,
        seek_to: &mut Option<f64>,
        scrub_to: &mut Option<f64>,
    ) {
        if let Some(v) = &mut self.video {
            egui::Panel::bottom("player").show(ui, |ui| {
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (icon, hint) = if v.is_playing() { (icons::PAUSE, tr!("player-pause")) } else { (icons::PLAY, tr!("player-play")) };
                    let r = ui
                        .add_sized([48.0, timeline::BUTTON_HEIGHT], egui::Button::new(egui::RichText::new(icon).size(24.0)))
                        .on_hover_text(hint);
                    if r.clicked() {
                        *toggle_play = true;
                    }
                    r.surrender_focus();

                    if let Some(duration) = v.duration {
                        let shown = self.dragging.unwrap_or(v.position);
                        let (range, follow) = (v.range(), v.is_playing() && self.dragging.is_none());
                        let timeline::Interaction {
                            response: r,
                            pointer_time: at,
                            drag_in,
                            drag_out,
                            keyframe_seek,
                            keyframes_changed,
                        } = timeline::show(
                                ui,
                                v.filmstrip.as_ref(),
                                &mut v.timeline_zoom,
                                duration,
                                shown,
                                range,
                                follow,
                                &mut v.keyframes,
                            );
                        if keyframes_changed {
                            v.keyframes_changed();
                        }
                        if keyframe_seek.is_some() {
                            *seek_to = keyframe_seek;
                        }
                        // only when a handle is dragged (not to undo a request from the menu)
                        if drag_in.is_some() {
                            marks.set_in = drag_in;
                        }
                        if drag_out.is_some() {
                            marks.set_out = drag_out;
                        }
                        // while dragging: quick preview with the keyframes; precise jump on release
                        if r.dragged()
                            && let Some(t) = at
                        {
                            self.dragging = Some(t);
                            *scrub_to = Some(t);
                        }
                        if (r.drag_stopped() || r.clicked())
                            && let Some(t) = at.or(self.dragging)
                        {
                            *seek_to = Some(t);
                            self.dragging = None;
                        }
                        // right click: range commands at the clicked point
                        if r.secondary_clicked() {
                            self.context_time = at;
                        }
                        let has_range = v.range().is_some();
                        r.context_menu(|ui| {
                            let here = self.context_time;
                            if let Some(t) = here {
                                ui.weak(tr!("timeline-menu-at-time", time = format_time(t)));
                            }
                            if ui.button(format!("{}  {}", icons::BRACKETS_SQUARE, tr!("timeline-mark-in-here"))).clicked() {
                                marks.set_in = here;
                                ui.close();
                            }
                            if ui.button(format!("{}  {}", icons::BRACKETS_SQUARE, tr!("timeline-mark-out-here"))).clicked() {
                                marks.set_out = here;
                                ui.close();
                            }
                            if ui.add_enabled(has_range, egui::Button::new(format!("{}  {}", icons::X, tr!("range-remove")))).clicked() {
                                marks.clear = true;
                                ui.close();
                            }
                            ui.separator();
                            if ui.add_enabled(here.is_some(), egui::Button::new(format!("{}  {}", icons::DIAMOND, tr!("timeline-add-keyframe-here")))).clicked() {
                                // the current framing of the view, at the clicked time
                                if let Some(t) = here {
                                    v.keyframes.set(t, Framing::from_view(&self.view));
                                    v.keyframes_changed();
                                }
                                ui.close();
                            }
                            ui.separator();
                            if ui.add_enabled(has_range, egui::Button::new(format!("{}  {}", icons::EXPORT, tr!("timeline-export-range")))).clicked() {
                                *command = Some(Command::Export(true));
                                ui.close();
                            }
                        });
                    }
                });
                ui.horizontal(|ui| {
                    let duration = v.duration.unwrap_or(0.0);
                    let shown = self.dragging.unwrap_or(v.position);
                    ui.monospace(format!("{} / {}", format_time(shown), format_time(duration)));
                    if let Some((a, b)) = v.range() {
                        ui.add_space(16.0);
                        ui.colored_label(
                            timeline::RANGE_COLOR,
                            tr!("player-range", start = format_time(a), arrow = icons::ARROW_RIGHT, end = format_time(b), length = format_time(b - a)),
                        )
                        .on_hover_text(tr!("player-range-hint"));
                        let r = ui
                            .add(egui::Button::new(egui::RichText::new(icons::X).size(13.0)).frame(false))
                            .on_hover_text(tr!("player-range-remove-hint"));
                        if r.clicked() {
                            marks.clear = true;
                        }
                        r.surrender_focus();
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().slider_width = 80.0;
                        let zoomed = v.timeline_zoom.is_zoomed();
                        let r = ui.add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false).trailing_fill(true));
                        r.surrender_focus();
                        let speaker = if self.muted { icons::SPEAKER_SLASH } else { icons::SPEAKER_HIGH };
                        let r = ui
                            .selectable_label(self.muted, egui::RichText::new(speaker).size(16.0))
                            .on_hover_text(tr!("player-mute"));
                        if r.clicked() {
                            self.muted = !self.muted;
                        }
                        r.surrender_focus();
                        if let Some(warning) = &v.audio_warning {
                            ui.colored_label(egui::Color32::YELLOW, format!("{}  {}", icons::WARNING, tr!("player-no-audio"))).on_hover_text(warning);
                        }
                        // zoom of the timeline (also Ctrl+wheel on it)
                        ui.separator();
                        let anchor = v.position;
                        let small = |icon: &str| egui::Button::new(egui::RichText::new(icon).size(15.0)).frame(false);
                        if ui.add_enabled(zoomed, small(icons::ARROWS_OUT_LINE_HORIZONTAL)).on_hover_text(tr!("player-zoom-all")).clicked() {
                            v.timeline_zoom = Default::default();
                        }
                        if ui.add(small(icons::MAGNIFYING_GLASS_PLUS)).on_hover_text(tr!("player-zoom-in")).clicked() {
                            v.timeline_zoom.zoom_around(2.0, anchor, duration);
                        }
                        if ui.add_enabled(zoomed, small(icons::MAGNIFYING_GLASS_MINUS)).on_hover_text(tr!("player-zoom-out")).clicked() {
                            v.timeline_zoom.zoom_around(0.5, anchor, duration);
                        }
                    });
                });
            });
        }
    }

    /// Over the video: an information strip at the bottom and, at the top right, a small
    /// floating panel with the stabilization and stitching settings.
    pub(super) fn video_overlays(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let Some(v) = &self.video else { return };
        let panel_frame = egui::Frame::new()
            .fill(egui::Color32::from_rgba_unmultiplied(20, 22, 27, 220))
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_white_alpha(26)))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(12, 10));

        if v.is_preparing() {
            let font = egui::FontId::proportional(20.0);
            let galley = ui.painter().layout_no_wrap(tr!("player-preparing"), font, egui::Color32::WHITE);
            let pos = rect.center() - galley.size() / 2.0;
            let background = egui::Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(16.0, 10.0));
            ui.painter().rect_filled(background, 8.0, egui::Color32::from_black_alpha(170));
            ui.painter().galley(pos, galley, egui::Color32::WHITE);
        }

        // information strip
        let name = v.path.file_name().unwrap_or_default().to_string_lossy();
        let [w, h] = v.size;
        let s = &self.view;
        let mut info = format!(
            "{name}  ({w}×{h})    yaw {:.0}°   pitch {:.0}°   roll {:.1}°   fov {:.0}°",
            s.yaw, s.pitch, s.roll, crate::gpu::projection::shown_angle(s.fov)
        );
        if let Some(a) = self.view_aspect {
            info += &format!("  {}", a.label());
        }
        // the diamond in the keyframes' colour, as on the timeline: the text around it is
        // split in two (before and after)
        let mut after = String::new();
        let keyframes = !v.keyframes.is_empty();
        if keyframes {
            info += "    ";
            after += &format!(" {}", tr!("player-keyframes", count = v.keyframes.len()));
            if v.free_view {
                after += &format!(" · {}", tr!("player-free-view"));
            }
        }
        let tail = if keyframes { &mut after } else { &mut info };
        if v.dropped > 0 {
            *tail += &format!("    {}", tr!("player-dropped", count = v.dropped));
        }
        let strip = egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - STRIP_HEIGHT), rect.right_bottom());
        let painter = ui.painter_at(rect);
        painter.rect_filled(strip, 0.0, egui::Color32::from_black_alpha(140));
        let mut job = egui::text::LayoutJob::default();
        let format = |color| egui::TextFormat { font_id: egui::FontId::proportional(13.0), color, ..Default::default() };
        job.append(&info, 0.0, format(egui::Color32::from_gray(210)));
        if keyframes {
            job.append(icons::DIAMOND, 0.0, format(crate::app::timeline::KEYFRAME_COLOR));
            job.append(&after, 0.0, format(egui::Color32::from_gray(210)));
        }
        let galley = painter.layout_job(job);
        let pos = strip.left_center() + egui::vec2(12.0, -galley.size().y / 2.0);
        painter.galley(pos, galley, egui::Color32::from_gray(210));

        // floating settings panel
        if !self.show_settings {
            return;
        }
        egui::Area::new(egui::Id::unique("view settings"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(rect.right_top() + egui::vec2(-12.0, 12.0))
            .show(ui.ctx(), |ui| {
                panel_frame.show(ui, |ui| {
                    ui.set_width(240.0);
                    ui.horizontal(|ui| {
                        ui.strong(format!("{}  {}", icons::SLIDERS_HORIZONTAL, tr!("player-panel-title")));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let close = ui
                                .add(egui::Button::new(egui::RichText::new(icons::X).size(15.0)).frame(false))
                                .on_hover_text(tr!("player-panel-close"));
                            if close.clicked() {
                                self.show_settings = false;
                            }
                        });
                    });
                    ui.separator();
                    if v.stabilizer.is_some() {
                        ui.label(tr!("player-stabilize"));
                        ui.horizontal(|ui| {
                            for m in [Mode::Off, Mode::Horizon, Mode::Locked] {
                                let r = ui.selectable_label(self.stabilize == m, m.label());
                                if r.clicked() {
                                    self.stabilize = m;
                                }
                                r.surrender_focus();
                            }
                        });
                        match &v.sync {
                            playback::SyncState::Running => {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.weak(tr!("player-syncing"));
                                });
                            }
                            playback::SyncState::FromFile { offset_ms } => {
                                ui.weak(tr!("player-synced", offset = format!("{offset_ms:.0}")))
                                    .on_hover_text(tr!("player-synced-file-hint"));
                            }
                            playback::SyncState::Done { offset_ms, points } => {
                                ui.weak(tr!("player-synced", offset = format!("{offset_ms:.0}")))
                                    .on_hover_text(tr!("player-synced-hint", points = points.to_owned()));
                            }
                            playback::SyncState::Failed(reason) => {
                                ui.colored_label(egui::Color32::YELLOW, tr!("player-sync-default"))
                                    .on_hover_text(tr!("player-sync-failed", reason = reason.as_str()));
                            }
                        }
                    } else {
                        ui.weak(tr!("player-no-gyro"));
                    }
                    ui.separator();
                    ui.label(tr!("player-format"));
                    ui.horizontal_wrapped(|ui| {
                        let r = ui.selectable_label(self.view_aspect.is_none(), tr!("aspect-free"));
                        if r.clicked() {
                            self.view_aspect = None;
                        }
                        r.surrender_focus();
                        for a in crate::export::Aspect::ALL {
                            let r = ui.selectable_label(self.view_aspect == Some(a), a.label()).on_hover_text(a.hint());
                            if r.clicked() {
                                self.view_aspect = Some(a);
                            }
                            r.surrender_focus();
                        }
                    });
                    ui.separator();
                    let r = checkbox(ui, &mut self.view.dynamic_seam, format!("{}  {}", icons::INTERSECT, tr!("menu-view-dynamic-seam")))
                        .on_hover_text(tr!("player-dynamic-seam-hint"));
                    if r.changed() {
                        self.view.seam_toggled = Some(std::time::Instant::now());
                    }
                    r.surrender_focus();
                });
            });
    }

    /// Playback keys: space, G, M, arrows, I/O (and applying the range marks), N/P.
    pub(super) fn playback_keys(
        &mut self,
        ctx: &egui::Context,
        frame: &eframe::Frame,
        marks: &mut MarkChange,
        toggle_play: &mut bool,
        seek_to: &mut Option<f64>,
    ) {
        // space bar: play/pause (if no button has the focus)
        if ctx.input(|i| i.key_pressed(egui::Key::Space)) && ctx.memory(|m| m.focused().is_none()) {
            *toggle_play = true;
        }
        // G: change stabilization mode (Off → Horizon → Locked)
        if ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::G)) {
            self.stabilize = self.stabilize.next();
        }

        // M: mute
        if ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::M)) {
            self.muted = !self.muted;
        }

        // arrows: ±5 s (with Shift ±30 s)
        if let Some(v) = &self.video
            && ctx.memory(|m| m.focused().is_none())
        {
            let step = if ctx.input(|i| i.modifiers.shift) { 30.0 } else { 5.0 };
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                *seek_to = Some(v.position + step);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                *seek_to = Some(v.position - step);
            }
        }

        // I / O: start and end of the range to export
        if self.video.is_some() && ctx.memory(|m| m.focused().is_none()) {
            if ctx.input(|i| i.key_pressed(egui::Key::I)) {
                marks.set_in = self.video.as_ref().map(|v| v.position);
            }
            if ctx.input(|i| i.key_pressed(egui::Key::O)) {
                marks.set_out = self.video.as_ref().map(|v| v.position);
            }
        }
        if let Some(v) = &mut self.video {
            if let Some(t) = marks.set_in {
                v.set_mark_in(t);
            }
            if let Some(t) = marks.set_out {
                v.set_mark_out(t);
            }
            if marks.clear {
                v.clear_marks();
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
