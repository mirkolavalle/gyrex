//! Framing preview of the Export window.

use std::f32::consts::TAU;

use eframe::egui;

use super::window::ExportWindow;
use super::{Format, Framing, PREVIEW_BOX, flat_tpp};
use crate::gpu::view360::{self, FOV_MAX, FOV_MIN, Slot, View};
use crate::gpu::{projection, zoom};
use crate::insta360::seam::{SECTORS, Shift};
use crate::insta360::stabilization::Mode;
use crate::playback::{Playback, format_time};
use crate::tr;

/// Part of the sphere seen when a 360 video opens, across and down: about 90° × 50°.
const OPENING_VIEW: egui::Vec2 = egui::vec2(90.0 / 360.0, 50.0 / 180.0);

impl ExportWindow {
    /// Preview of what will come out, with the real shape, on the frame shown by the player:
    /// in the flat video drag to turn and wheel to zoom (they change the framing), in the 360 one drag to
    /// choose where it looks when it opens. Above it, the ranges.
    pub(super) fn preview(&mut self, ui: &mut egui::Ui, player: Option<&Playback>, settings_height: f32) {
        // the box takes the width left by the settings and their height, minus the lines of
        // text around it. Not the available height: in a resizable window, content that
        // depends on it makes the window grow at every frame.
        let line = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
        let width = ui.available_width().max(PREVIEW_BOX);
        ui.vertical(|ui| {
            ui.set_width(width);
            let top = ui.cursor().top();
            if self.only_ranges {
                ui.add_enabled_ui(!self.is_running(), |ui| self.range_list(ui));
            }
            let list = ui.cursor().top() - top;
            let box_size = egui::vec2(width, (settings_height - 3.0 * line - list).max(PREVIEW_BOX));
            ui.strong(tr!("export-preview"));
            let size = self.size();
            // the shape centred in a fixed box, so the window does not change size with it
            let (area, _) = ui.allocate_exact_size(box_size, egui::Sense::hover());
            let rect = egui::Rect::from_center_size(area.center(), fitted(size, box_size));
            let response = ui.interact(rect, ui.scope_id().with("export preview"), egui::Sense::click_and_drag());
            ui.painter().rect_filled(area, 4.0, crate::theme::colors().behind_video(14));

            let shown = self.shown_framing(player);
            // tangent per physical pixel of the preview: the output's, scaled to its width
            let tpp = flat_tpp(shown.fov, size) * size[0] as f32 / (rect.width() * ui.ctx().pixels_per_point());
            // following the keyframes there is nothing to edit
            let editable = self.format == Format::Flat && !self.follows_keyframes();
            if editable {
                self.drag_framing(ui, &response, tpp);
            } else if self.format == Format::Spherical && response.dragged() {
                self.center = turned(self.center, response.drag_delta().x / rect.width() * 360.0);
            }
            match player {
                // the player is not drawn, to leave the GPU to the export
                Some(_) if self.is_running() => self.exported_frame(ui, rect),
                Some(v) => self.player_frame(ui, rect, v, shown, tpp),
                None => message(ui, rect, tr!("export-preview-no-video")),
            }
            if self.format == Format::Spherical && player.is_some() && !self.is_running() {
                opening_view(ui, rect);
            }
            ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0, ui.visuals().weak_text_color()), egui::StrokeKind::Outside);
            if self.follows_keyframes() {
                response.on_hover_text(tr!("export-preview-keyframes-hint"));
                ui.weak(tr!("export-preview-follows"));
            } else if editable {
                response.on_hover_cursor(egui::CursorIcon::Grab);
                ui.weak(tr!("common-view-drag-hint"));
            } else {
                response.on_hover_cursor(egui::CursorIcon::ResizeHorizontal).on_hover_text(tr!("export-center-hint"));
                ui.weak(tr!("export-preview-spherical"));
            }
            ui.weak(tr!("export-preview-frame"));
        });
    }

    /// The framing to show: following the keyframes, the one at the player's time.
    fn shown_framing(&self, player: Option<&Playback>) -> Framing {
        match player {
            Some(v) if self.follows_keyframes() => {
                let f = self.keyframes.framing_at(v.position).unwrap_or(crate::reframe::Framing::from_view(&View::default()));
                Framing { yaw: f.yaw, pitch: f.pitch, roll: f.roll, fov: f.fov }
            }
            _ => self.framing,
        }
    }

    /// Dragging turns the framing, the wheel changes its zoom.
    fn drag_framing(&mut self, ui: &egui::Ui, response: &egui::Response, tpp: f32) {
        let f = &mut self.framing;
        if response.dragged() {
            let degrees = tpp.atan().to_degrees();
            let d = response.drag_delta() * ui.ctx().pixels_per_point();
            f.yaw = turned(f.yaw, d.x * degrees);
            f.pitch = (f.pitch + d.y * degrees).clamp(-90.0, 90.0);
        }
        if response.hovered() {
            f.fov = (f.fov * zoom::wheel_zoom(ui)).clamp(FOV_MIN, FOV_MAX);
        }
    }

    /// During the export: every few seconds the frame just exported, with its time.
    fn exported_frame(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        if let Some(e) = &self.exporter
            && let Some(s) = e.progress().snapshot
            && self.snapshot.as_ref().is_none_or(|(serial, ..)| *serial != s.serial)
        {
            let image = egui::ColorImage::from_rgba_unmultiplied([s.width as usize, s.height as usize], &s.rgba);
            let texture = ui.ctx().load_texture("exported frame", image, egui::TextureOptions::LINEAR);
            self.snapshot = Some((s.serial, s.time, texture));
        }
        let Some((_, time, texture)) = &self.snapshot else {
            return message(ui, rect, tr!("export-in-progress"));
        };
        let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
        ui.painter().image(texture.id(), rect, uv, egui::Color32::WHITE);
        // the time on a dark band, readable on any picture
        let text = tr!("export-preview-exported-to", time = format_time(*time));
        let galley = ui.painter().layout_no_wrap(text, egui::FontId::proportional(12.0), egui::Color32::WHITE);
        let pos = rect.left_bottom() + egui::vec2(6.0, -6.0 - galley.size().y);
        let band = egui::Rect::from_min_size(pos, galley.size()).expand(3.0);
        ui.painter().rect_filled(band, 3.0, egui::Color32::from_black_alpha(160));
        ui.painter().galley(pos, galley, egui::Color32::WHITE);
    }

    /// The player's frame, drawn as it will be exported.
    fn player_frame(&self, ui: &egui::Ui, rect: egui::Rect, player: &Playback, shown: Framing, tpp: f32) {
        let ppp = ui.ctx().pixels_per_point();
        let center = rect.center() * ppp;
        let (tpp, eye, [yaw, pitch, roll]) = match self.format {
            Format::Flat => (tpp, projection::eye(shown.fov), [shown.yaw, shown.pitch, shown.roll].map(f32::to_radians)),
            Format::Spherical => (TAU / (rect.width() * ppp), view360::EQUIRECTANGULAR, [self.center.to_radians(), 0.0, 0.0]),
        };
        let head = [center.x, center.y, tpp, eye, yaw, pitch, roll, view360::blend()];
        let mode = if self.has_gyro { self.stabilization } else { Mode::Off };
        let seam = if self.dynamic_seam { player.seam_shifts } else { [Shift::default(); SECTORS] };
        view360::show_frame_of(ui, rect, Slot::Export, Slot::Main, head, player.correction(mode, self.rolling_shutter), seam);
    }
}

/// The yaw of a view dragged to the right by `degrees`.
fn turned(yaw: f32, degrees: f32) -> f32 {
    (yaw - degrees + 180.0).rem_euclid(360.0) - 180.0
}

/// Outlines, on the whole sphere in `rect`, about what is seen when the video opens.
fn opening_view(ui: &egui::Ui, rect: egui::Rect) {
    let seen = egui::Rect::from_center_size(rect.center(), rect.size() * OPENING_VIEW);
    let line = |width, color| egui::Stroke::new(width, color);
    ui.painter().rect_stroke(seen, 2.0, line(3.0, egui::Color32::from_black_alpha(90)), egui::StrokeKind::Middle);
    ui.painter().rect_stroke(seen, 2.0, line(1.0, egui::Color32::from_white_alpha(200)), egui::StrokeKind::Middle);
}

/// The largest rectangle with the shape of `size` that fits in `space`.
fn fitted(size: [u32; 2], space: egui::Vec2) -> egui::Vec2 {
    let aspect = size[0] as f32 / size[1] as f32;
    if aspect >= space.x / space.y { egui::vec2(space.x, space.x / aspect) } else { egui::vec2(space.y * aspect, space.y) }
}

/// Text in place of the picture.
fn message(ui: &egui::Ui, rect: egui::Rect, text: String) {
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, egui::FontId::proportional(14.0), ui.visuals().weak_text_color());
}
