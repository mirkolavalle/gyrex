//! The middle of the window: the 360 view of the open video, or the start screen.

use eframe::egui;

use super::menu::Command;
use super::{Asked, Gyrex, overlays, welcome};
use crate::gpu::view360;
use crate::insta360::seam;
use crate::insta360::stabilization::Correction;
use crate::reframe::Framing;
use crate::tr;

impl Gyrex {
    /// `hovering`: files are being dragged over the window.
    pub(super) fn video_area(&mut self, ui: &mut egui::Ui, hovering: bool, exporting: bool, asked: &mut Asked) {
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if self.video.is_some() && exporting {
                exporting_notice(ui);
            } else if self.video.is_some() {
                self.player_view(ui, asked);
            } else if self.library.is_some() {
                welcome::hint(ui, hovering);
            } else {
                match welcome::show(ui, hovering) {
                    Some(welcome::Choice::OpenFile) => asked.command = Some(Command::OpenFile),
                    Some(welcome::Choice::OpenFolder) => asked.command = Some(Command::OpenFolder),
                    None => {}
                }
            }
        });
    }

    /// The 360 view with what is drawn over it.
    fn player_view(&mut self, ui: &mut egui::Ui, asked: &mut Asked) {
        self.follow_keyframes();
        let before = Framing::from_view(&self.view);
        let correction = self.video.as_ref().map_or(Correction::NONE, |v| v.correction(self.stabilize, self.rolling_shutter));
        let seam_shifts = self.video.as_ref().map_or([seam::Shift::default(); seam::SECTORS], |v| v.seam_shifts);
        // mouse, wheel and view keys act inside `view360::show`
        let response = view360::show(ui, view360::Slot::Main, &mut self.view, self.view_aspect, correction, seam_shifts);
        if Framing::from_view(&self.view) != before {
            self.view_moved();
        }
        if response.double_clicked() {
            asked.toggle_play = true;
        }
        self.video_overlays(ui, response.rect);
        self.camera_badge(ui, overlays::strip_rect(response.rect));
    }

    /// With keyframes the view shows their framing at the time shown (also while dragging
    /// the timeline), unless it was moved by hand.
    fn follow_keyframes(&mut self) {
        if let Some(v) = &self.video
            && !v.free_view
            && let Some(f) = v.keyframes.framing_at(self.dragging.unwrap_or(v.position))
        {
            f.apply_to(&mut self.view);
        }
    }

    /// To be called after a change made by hand (on the video or from a menu): it goes into
    /// the keyframe when paused on one (white diamond), otherwise it frees the view from the
    /// keyframes until the next Play, jump or F, or until playback reaches a keyframe.
    pub(super) fn view_moved(&mut self) {
        let dragging = self.dragging.is_some();
        let Some(v) = self.video.as_mut().filter(|v| !v.keyframes.is_empty()) else { return };
        match v.keyframe_here().filter(|_| !dragging && !v.is_playing()) {
            Some(t) => {
                v.keyframes.set(t, Framing::from_view(&self.view));
                v.keyframes_changed();
            }
            None => v.free_view = true,
        }
    }
}

/// Shown instead of the video during an export.
fn exporting_notice(ui: &egui::Ui) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, egui::Color32::from_gray(14));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        tr!("app-exporting"),
        egui::FontId::proportional(16.0),
        ui.visuals().weak_text_color(),
    );
}
