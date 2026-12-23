//! Over the video: the information strip at the bottom and the floating settings panel.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::Gyrex;
use super::timeline::KEYFRAME_COLOR;
use super::widgets::checkbox;
use crate::export::Aspect;
use crate::gpu::projection::shown_angle;
use crate::gpu::view360::View;
use crate::insta360::stabilization::Mode;
use crate::playback::{Playback, SyncState};
use crate::tr;

/// Height of the information strip at the bottom of the video.
pub(crate) const STRIP_HEIGHT: f32 = 26.0;

/// The information strip of a video drawn in `rect`.
pub(super) fn strip_rect(rect: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - STRIP_HEIGHT), rect.right_bottom())
}

impl Gyrex {
    pub(super) fn video_overlays(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(v) = &self.video else { return };
        if v.is_preparing() {
            preparing_notice(ui, rect);
        }
        information_strip(ui, rect, v, &self.view, self.view_aspect);
        if self.show_settings {
            self.settings_panel(ui, rect);
        }
    }

    /// Small floating panel at the top right: stabilization, shape of the view, stitching.
    fn settings_panel(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some(v) = &self.video else { return };
        let panel_frame = egui::Frame::new()
            .fill(egui::Color32::from_rgba_unmultiplied(20, 22, 27, 220))
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_white_alpha(26)))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(12, 10));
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
                        stabilization_choice(ui, &mut self.stabilize);
                        sync_state(ui, &v.sync);
                    } else {
                        ui.weak(tr!("player-no-gyro"));
                    }
                    ui.separator();
                    format_choice(ui, &mut self.view_aspect);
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
}

/// In the middle of a video just opened, which waits for its first images.
fn preparing_notice(ui: &egui::Ui, rect: egui::Rect) {
    let font = egui::FontId::proportional(20.0);
    let galley = ui.painter().layout_no_wrap(tr!("player-preparing"), font, egui::Color32::WHITE);
    let pos = rect.center() - galley.size() / 2.0;
    let background = egui::Rect::from_min_size(pos, galley.size()).expand2(egui::vec2(16.0, 10.0));
    ui.painter().rect_filled(background, 8.0, egui::Color32::from_black_alpha(170));
    ui.painter().galley(pos, galley, egui::Color32::WHITE);
}

/// File, framing and keyframes, at the bottom of the video.
fn information_strip(ui: &egui::Ui, rect: egui::Rect, v: &Playback, view: &View, aspect: Option<Aspect>) {
    let name = v.path.file_name().unwrap_or_default().to_string_lossy();
    let [w, h] = v.size;
    let mut info = format!(
        "{name}  ({w}×{h})    yaw {:.0}°   pitch {:.0}°   roll {:.1}°   fov {:.0}°",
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
    let strip = strip_rect(rect);
    let painter = ui.painter_at(rect);
    painter.rect_filled(strip, 0.0, egui::Color32::from_black_alpha(140));
    let mut job = egui::text::LayoutJob::default();
    let format = |color| egui::TextFormat { font_id: egui::FontId::proportional(13.0), color, ..Default::default() };
    job.append(&info, 0.0, format(egui::Color32::from_gray(210)));
    if keyframes {
        job.append(icons::DIAMOND, 0.0, format(KEYFRAME_COLOR));
        job.append(&after, 0.0, format(egui::Color32::from_gray(210)));
    }
    let galley = painter.layout_job(job);
    let pos = strip.left_center() + egui::vec2(12.0, -galley.size().y / 2.0);
    painter.galley(pos, galley, egui::Color32::from_gray(210));
}

fn stabilization_choice(ui: &mut egui::Ui, mode: &mut Mode) {
    ui.label(tr!("player-stabilize"));
    ui.horizontal(|ui| {
        for m in [Mode::Off, Mode::Horizon, Mode::Locked] {
            let r = ui.selectable_label(*mode == m, m.label());
            if r.clicked() {
                *mode = m;
            }
            r.surrender_focus();
        }
    });
}

/// How the gyroscope was matched to the images.
fn sync_state(ui: &mut egui::Ui, sync: &SyncState) {
    match sync {
        SyncState::Running => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.weak(tr!("player-syncing"));
            });
        }
        SyncState::FromFile { offset_ms } => {
            ui.weak(tr!("player-synced", offset = format!("{offset_ms:.0}")))
                .on_hover_text(tr!("player-synced-file-hint"));
        }
        SyncState::Done { offset_ms, points } => {
            ui.weak(tr!("player-synced", offset = format!("{offset_ms:.0}")))
                .on_hover_text(tr!("player-synced-hint", points = points.to_owned()));
        }
        SyncState::Failed(reason) => {
            ui.colored_label(egui::Color32::YELLOW, tr!("player-sync-default"))
                .on_hover_text(tr!("player-sync-failed", reason = reason.as_str()));
        }
    }
}

/// Shape of the view.
fn format_choice(ui: &mut egui::Ui, aspect: &mut Option<Aspect>) {
    ui.label(tr!("player-format"));
    ui.horizontal_wrapped(|ui| {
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
