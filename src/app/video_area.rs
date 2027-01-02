//! The middle of the window: the 360 view of the open video, or the start screen.

use eframe::egui;

use super::menu::Command;
use super::follow::Follow;
use super::{Asked, Gyrex, welcome};
use crate::gpu::view360;
use crate::insta360::seam;
use crate::insta360::stabilization::Correction;
use crate::reframe::Framing;
use crate::tr;

impl Gyrex {
    /// `hovering`: files are being dragged over the window.
    pub(super) fn video_area(&mut self, ui: &mut egui::Ui, hovering: bool, exporting: bool, asked: &mut Asked) {
        let listed = self.library.as_ref().is_some_and(|l| l.part(false).next().is_some());
        if listed || self.video.is_some() {
            self.start_screen = false;
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            ui.reset_style();
            if self.video.is_some() && exporting {
                exporting_notice(ui);
            } else if self.video.is_some() {
                self.player_view(ui, asked);
            } else if !self.start_screen {
                let text = if listed { tr!("welcome-pick-video") } else { tr!("welcome-no-video") };
                welcome::hint(ui, hovering, text);
            } else {
                let icon = self.about.icon(ui.ctx());
                match welcome::show(ui, hovering, &icon) {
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
        let drawing = self.is_drawing(ui);
        // mouse, wheel and view keys act inside `view360::show`
        let response = view360::show(ui, view360::Slot::Main, &mut self.view, self.view_aspect, correction, seam_shifts, drawing);
        if Framing::from_view(&self.view) != before {
            self.view_moved();
        }
        self.follow_overlay(ui, &response);
        if response.double_clicked() && !self.is_choosing() {
            asked.toggle_play = true;
        }
        self.video_overlays(ui, response.rect);
    }

    /// While a subject is followed the view is on it. With keyframes the view shows their framing at the time shown (also while dragging
    /// the timeline), unless it was moved by hand.
    fn follow_keyframes(&mut self) {
        let shown = self.dragging.or(self.video.as_ref().map(|v| v.position));
        if let Some(Follow::Following { job, .. }) = &self.follow
            && let Some(f) = shown.and_then(|t| job.framing_at(t))
        {
            f.apply_to(&mut self.view);
        } else if let Some(v) = &self.video
            && !v.free_view
            && let Some(f) = v.keyframes.framing_at(self.dragging.unwrap_or(v.position))
        {
            f.apply_to(&mut self.view);
        }
    }

    /// To be called after a change made by hand (on the video or from a menu): it goes into
    /// the keyframe when paused on one (white diamond), otherwise it frees the view from the
    /// keyframes until the next Play, jump or F, or until playback reaches a keyframe.
    /// While a subject is followed only zoom and roll change, for the whole stretch.
    pub(super) fn view_moved(&mut self) {
        if let (Some(Follow::Following { job, .. }), Some(v)) = (&mut self.follow, &self.video)
            && job.contains(v.position)
        {
            (job.framing.roll, job.framing.fov) = (self.view.roll, self.view.fov);
            return;
        }
        // while choosing a subject the view is only turned to find it
        let dragging = self.dragging.is_some() || self.is_choosing();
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
    ui.painter().rect_filled(rect, 0.0, crate::theme::colors().behind_video(14));
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        tr!("app-exporting"),
        egui::FontId::proportional(16.0),
        ui.visuals().weak_text_color(),
    );
}
