//! Over the video: the information strip at the bottom and the floating settings panel.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::Gyrex;
use super::widgets::{checkbox, options_row};
use crate::export::Aspect;
use crate::gpu::projection::shown_angle;
use crate::gpu::view360::View;
use crate::insta360::stabilization::{Mode, Stabilizer};
use crate::media::hwdecode::DecodeOn;
use crate::media::video::{Decoding, fps_text};
use crate::playback::Playback;
use crate::tr;

/// Height of the information strip at the bottom of the video.
pub(crate) const STRIP_HEIGHT: f32 = 26.0;

/// The information strip of a video drawn in `rect`.
fn strip_rect(rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - STRIP_HEIGHT), rect.right_bottom())
}

impl Gyrex {
    pub(super) fn video_overlays(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(v) = &self.video else { return };
        if v.is_preparing() {
            preparing_notice(ui, rect);
        }
        if let Some((_, speed)) = v.speeds().change_at(v.position) {
            let text = format!("{}  {}", icons::GAUGE, speed.rate.label());
            label_on_video(ui, text, 16.0, |size| egui::pos2(rect.center().x - size.x / 2.0, rect.top() + 18.0));
        }
        let strip = strip_rect(rect);
        ui.painter_at(rect).rect_filled(strip, 0.0, egui::Color32::from_black_alpha(140));
        let badge = self.camera_badge(ui, strip);
        self.information_strip(ui, strip.with_max_x(badge));
        self.decoding_notice(ui, rect);
        self.clipboard_notice(ui, rect);
        if self.show_settings {
            self.settings_panel(ui, rect);
        }
    }

    /// File, framing and keyframes, at the bottom of the video: what does not fit in `space` is cut,
    /// and shown under the mouse.
    fn information_strip(&self, ui: &egui::Ui, space: egui::Rect) {
        let Some(v) = &self.video else { return };
        let mut job = information(v, &self.view, self.view_aspect);
        let whole = job.text.clone();
        job.wrap = egui::text::TextWrapping::truncate_at_width((space.width() - 24.0).max(0.0));
        let galley = ui.painter().layout_job(job);
        if galley.elided {
            ui.interact(space, ui.scope_id().with("information"), egui::Sense::hover()).on_hover_text(whole);
        }
        let pos = space.left_center() + egui::vec2(12.0, -galley.size().y / 2.0);
        ui.painter_at(space).galley(pos, galley, egui::Color32::from_gray(210));
    }

    /// Says for a while who decodes the video, and whether its images are reduced.
    fn decoding_notice(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(v) = &mut self.video else { return };
        let Some(since) = v.decoding_notice else { return };
        let Some((text, left)) = decoding_text(v.decoding).zip(NOTICE_TIME.checked_sub(since.elapsed())) else {
            v.decoding_notice = None;
            return;
        };
        ui.ctx().request_repaint_after(left);
        // beside the settings panel
        let width = (rect.width() - 360.0).clamp(160.0, 420.0);
        let area = egui::Area::new(egui::Id::unique("decoding notice")).fixed_pos(rect.left_top() + egui::vec2(12.0, 12.0));
        if notice(ui, area, width, text) {
            v.decoding_notice = None;
        }
    }

    /// Says for a while, at the bottom of the list, that some videos were already in it.
    pub(super) fn copies_notice(&mut self, ui: &egui::Ui, list: egui::Rect) {
        let Some((since, count)) = self.copies_notice else { return };
        let Some(left) = NOTICE_TIME.checked_sub(since.elapsed()) else {
            self.copies_notice = None;
            return;
        };
        ui.ctx().request_repaint_after(left);
        let area = egui::Area::new(egui::Id::unique("copies notice")).pivot(egui::Align2::LEFT_BOTTOM);
        let area = area.fixed_pos(list.left_bottom() + egui::vec2(12.0, -12.0));
        // the icon, the × and the margins
        if notice(ui, area, (list.width() - 100.0).clamp(120.0, 420.0), tr!("library-copies", count = count)) {
            self.copies_notice = None;
        }
    }

    /// Small floating panel at the top right: stabilization, shape of the view, stitching.
    fn settings_panel(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(v) = &self.video else { return };
        let colors = crate::theme::colors();
        let panel_frame = egui::Frame::new()
            .fill(colors.window)
            .stroke(egui::Stroke::new(1.0, colors.line))
            .corner_radius(colors.window_rounding)
            .inner_margin(egui::Margin::symmetric(12, 10));
        egui::Area::new(egui::Id::unique("view settings"))
            // same level as the windows: one opened later goes in front of the panel
            .order(egui::Order::Middle)
            .pivot(egui::Align2::RIGHT_TOP)
            .fixed_pos(rect.right_top() + egui::vec2(-12.0, 12.0))
            .show(ui.ctx(), |ui| {
                panel_frame.show(ui, |ui| {
                    ui.set_width(260.0);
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
                        stabilization_choice(ui, &mut self.stabilize);
                        let possible = v.stabilizer.as_ref().is_some_and(Stabilizer::has_readout) && self.stabilize != Mode::Off;
                        ui.add_enabled_ui(possible, |ui| {
                            let r = checkbox(ui, &mut self.rolling_shutter, format!("{}  {} (R)", icons::ROWS, tr!("menu-view-rolling-shutter")));
                            r.surrender_focus();
                            r.on_hover_text(tr!("player-rolling-shutter-hint")).on_disabled_hover_text(tr!("player-rolling-shutter-unavailable"));
                        });
                    } else {
                        ui.weak(tr!("player-no-gyro"));
                    }
                    ui.separator();
                    format_choice(ui, &mut self.view_aspect);
                    ui.separator();
                    let r = checkbox(ui, &mut self.view.dynamic_seam, format!("{}  {} (K)", icons::INTERSECT, tr!("menu-view-dynamic-seam")))
                        .on_hover_text(tr!("player-dynamic-seam-hint"));
                    if r.changed() {
                        self.view.seam_toggled = Some(std::time::Instant::now());
                    }
                    r.surrender_focus();
                });
            });
    }
}

/// A notice with its ×: `true` if that was clicked.
pub(super) fn notice(ui: &egui::Ui, area: egui::Area, width: f32, text: String) -> bool {
    let colors = crate::theme::colors();
    let frame = egui::Frame::new().fill(colors.window).stroke(egui::Stroke::new(1.0, colors.line));
    let frame = frame.corner_radius(colors.window_rounding).inner_margin(egui::Margin::symmetric(12, 10));
    let row = |ui: &mut egui::Ui| {
        ui.label(icons::INFO);
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.label(text);
        });
        let close = ui.add(egui::Button::new(egui::RichText::new(icons::X).size(15.0)).frame(false));
        close.on_hover_text(tr!("player-notice-close")).clicked()
    };
    area.order(egui::Order::Middle).show(ui.ctx(), |ui| frame.show(ui, |ui| ui.horizontal_top(row).inner).inner).inner
}

/// How long a notice stays.
const NOTICE_TIME: std::time::Duration = std::time::Duration::from_secs(20);

/// What there is to say about who decodes a video, if it is not as usual. The names of the cards
/// are those of this computer.
fn decoding_text(d: Decoding) -> Option<String> {
    // the other card is not even opened for the usual videos
    if !d.replacement && !d.reduced {
        return None;
    }
    let (chosen, other) = (DecodeOn::Chosen.name(), DecodeOn::Other.name());
    let mut lines = Vec::new();
    if let Some(card) = chosen.filter(|_| d.replacement) {
        lines.push(match (d.card, &other) {
            (Some(_), Some(other)) if d.short_of_memory => tr!("player-low-memory-other", card = card, other = other.as_str()),
            _ if d.short_of_memory => tr!("player-low-memory-cpu", card = card),
            (Some(_), Some(other)) => tr!("player-decoded-by-other", card = card, other = other.as_str()),
            _ => tr!("player-decoded-by-cpu", card = card),
        });
    }
    if d.reduced {
        lines.push(tr!("player-reduced"));
        // only if there is another card to try
        lines.extend(other.map(|other| tr!("player-reduced-try", other = other)));
    }
    Some(lines.join(" "))
}

/// In the middle of a video just opened, which waits for its first images.
fn preparing_notice(ui: &egui::Ui, rect: egui::Rect) {
    label_on_video(ui, tr!("player-preparing"), 20.0, |size| rect.center() - size / 2.0);
}

/// White on a dark patch; `place`: where its text starts, from how large it is.
fn label_on_video(ui: &egui::Ui, text: String, font: f32, place: impl FnOnce(egui::Vec2) -> egui::Pos2) {
    let galley = ui.painter().layout_no_wrap(text, egui::FontId::proportional(font), egui::Color32::WHITE);
    let pos = place(galley.size());
    let background = egui::Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(16.0, 10.0));
    ui.painter().rect_filled(background, 8.0, egui::Color32::from_black_alpha(170));
    ui.painter().galley(pos, galley, egui::Color32::WHITE);
}

/// The text of the information strip.
fn information(v: &Playback, view: &View, aspect: Option<Aspect>) -> egui::text::LayoutJob {
    let name = v.path.file_name().unwrap_or_default().to_string_lossy();
    let [w, h] = v.size;
    let fps = v.fps.map(|f| format!(", {}", fps_text(f))).unwrap_or_default();
    let mut info = format!(
        "{name}  ({w}×{h}{fps})    yaw {:.0}°   pitch {:.0}°   roll {:.1}°   fov {:.0}°",
        view.yaw, view.pitch, view.roll, shown_angle(view.fov)
    );
    if let Some(a) = aspect {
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
    let mut job = egui::text::LayoutJob::default();
    let format = |color| egui::TextFormat { font_id: egui::FontId::proportional(13.0), color, ..Default::default() };
    job.append(&info, 0.0, format(egui::Color32::from_gray(210)));
    if keyframes {
        job.append(icons::DIAMOND, 0.0, format(crate::theme::KEYFRAME_ON_VIDEO));
        job.append(&after, 0.0, format(egui::Color32::from_gray(210)));
    }
    job
}

fn stabilization_choice(ui: &mut egui::Ui, mode: &mut Mode) {
    ui.label(tr!("player-stabilize"));
    options_row(ui, |ui| {
        for m in [Mode::Off, Mode::Horizon, Mode::Locked] {
            let r = ui.selectable_label(*mode == m, m.label());
            if r.clicked() {
                *mode = m;
            }
            r.surrender_focus();
        }
    });
}

/// Shape of the view.
fn format_choice(ui: &mut egui::Ui, aspect: &mut Option<Aspect>) {
    ui.label(tr!("player-format"));
    options_row(ui, |ui| {
        let r = ui.selectable_label(aspect.is_none(), tr!("aspect-free"));
        if r.clicked() {
            *aspect = None;
        }
        r.surrender_focus();
        for a in Aspect::ALL {
            let r = ui.selectable_label(*aspect == Some(a), a.label()).on_hover_text(a.hint());
            if r.clicked() {
                *aspect = Some(a);
            }
            r.surrender_focus();
        }
    });
}
