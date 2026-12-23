//! Framing preview of the Export window.

use eframe::egui;

use super::window::ExportWindow;
use crate::gpu::view360::View;
use super::{Format, PREVIEW_BOX, flat_tpp};
use crate::insta360::seam::{SECTORS, Shift};
use crate::insta360::stabilization::Mode;
use crate::tr;

impl ExportWindow {
    /// Preview of what will come out, with the real shape, on the frame shown by the player:
    /// in the flat video drag to turn and wheel to zoom (they change the framing).
    pub(super) fn preview(&mut self, ui: &mut egui::Ui, player: Option<&crate::playback::Playback>, settings_height: f32) {
        // the box takes the width left by the settings and their height, minus the lines of
        // text around it. Not the available height: in a resizable window, content that
        // depends on it makes the window grow at every frame.
        let line = ui.text_style_height(&egui::TextStyle::Body) + ui.spacing().item_spacing.y;
        let box_size = egui::vec2(ui.available_width().max(PREVIEW_BOX), (settings_height - 3.0 * line).max(PREVIEW_BOX));
        ui.vertical(|ui| {
            ui.set_width(box_size.x);
            ui.strong(tr!("export-preview"));
            let size = self.job().size;
            let aspect = size[0] as f32 / size[1] as f32;
            let shape = if aspect >= box_size.x / box_size.y {
                egui::vec2(box_size.x, box_size.x / aspect)
            } else {
                egui::vec2(box_size.y * aspect, box_size.y)
            };
            // the shape centred in a fixed box, so the window does not change size with it
            let (area, _) = ui.allocate_exact_size(box_size, egui::Sense::hover());
            let rect = egui::Rect::from_center_size(area.center(), shape);
            let response = ui.interact(rect, ui.scope_id().with("export preview"), egui::Sense::click_and_drag());
            ui.painter().rect_filled(area, 4.0, egui::Color32::from_gray(14));

            let ppp = ui.ctx().pixels_per_point();
            let flat = self.format == Format::Flat;
            // following the keyframes: the framing at the player's time, nothing to edit
            let follows = self.follows_keyframes();
            let shown = match (follows, player) {
                (true, Some(v)) => {
                    let f = self.keyframes.framing_at(v.position).unwrap_or(crate::reframe::Framing::from_view(&View::default()));
                    super::Framing { yaw: f.yaw, pitch: f.pitch, roll: f.roll, fov: f.fov }
                }
                _ => self.framing,
            };
            // tangent per physical pixel of the preview: the output's, scaled to its width
            let tpp = flat_tpp(shown.fov, size) * size[0] as f32 / (rect.width() * ppp);
            if flat && !follows {
                if response.dragged() {
                    let degrees = tpp.atan().to_degrees();
                    let d = response.drag_delta() * ppp;
                    let f = &mut self.framing;
                    f.yaw = (f.yaw - d.x * degrees + 180.0).rem_euclid(360.0) - 180.0;
                    f.pitch = (f.pitch + d.y * degrees).clamp(-90.0, 90.0);
                }
                if response.hovered() {
                    let fov = self.framing.fov * crate::gpu::zoom::wheel_zoom(ui);
                    self.framing.fov = fov.clamp(crate::gpu::view360::FOV_MIN, crate::gpu::view360::FOV_MAX);
                }
            }

            match player {
                // during the export: every few seconds the frame just exported (the player is
                // not drawn, to leave the GPU to the export)
                Some(_) if let Some(e) = &self.exporter => {
                    if let Some(s) = e.progress().snapshot
                        && self.snapshot.as_ref().is_none_or(|(serial, ..)| *serial != s.serial)
                    {
                        let image = egui::ColorImage::from_rgba_unmultiplied([s.width as usize, s.height as usize], &s.rgba);
                        let texture = ui.ctx().load_texture("exported frame", image, egui::TextureOptions::LINEAR);
                        self.snapshot = Some((s.serial, s.time, texture));
                    }
                    match &self.snapshot {
                        Some((_, time, texture)) => {
                            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                            ui.painter().image(texture.id(), rect, uv, egui::Color32::WHITE);
                            // the time on a dark band, readable on any picture
                            let text = tr!("export-preview-exported-to", time = crate::playback::format_time(*time));
                            let galley = ui.painter().layout_no_wrap(text, egui::FontId::proportional(12.0), egui::Color32::WHITE);
                            let pos = rect.left_bottom() + egui::vec2(6.0, -6.0 - galley.size().y);
                            let band = egui::Rect::from_min_size(pos, galley.size()).expand(3.0);
                            ui.painter().rect_filled(band, 3.0, egui::Color32::from_black_alpha(160));
                            ui.painter().galley(pos, galley, egui::Color32::WHITE);
                        }
                        None => {
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                tr!("export-in-progress"),
                                egui::FontId::proportional(14.0),
                                ui.visuals().weak_text_color(),
                            );
                        }
                    }
                }
                Some(v) => {
                    let center = rect.center() * ppp;
                    let head = if flat {
                        let f = &shown;
                        [
                            center.x,
                            center.y,
                            tpp,
                            crate::gpu::projection::eye(f.fov),
                            f.yaw.to_radians(),
                            f.pitch.to_radians(),
                            f.roll.to_radians(),
                            crate::gpu::view360::blend(),
                        ]
                    } else {
                        let tpp = std::f32::consts::TAU / (rect.width() * ppp);
                        [center.x, center.y, tpp, crate::gpu::view360::EQUIRECTANGULAR, 0.0, 0.0, 0.0, crate::gpu::view360::blend()]
                    };
                    let mode = if self.has_gyro { self.stabilization } else { Mode::Off };
                    let seam = if self.dynamic_seam { v.seam_shifts } else { [Shift::default(); SECTORS] };
                    crate::gpu::view360::show_frame_of(
                        ui,
                        rect,
                        crate::gpu::view360::Slot::Export,
                        crate::gpu::view360::Slot::Main,
                        head,
                        v.correction(mode),
                        seam,
                    );
                }
                None => {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        tr!("export-preview-no-video"),
                        egui::FontId::proportional(14.0),
                        ui.visuals().weak_text_color(),
                    );
                }
            }
            ui.painter().rect_stroke(rect, 0.0, egui::Stroke::new(1.0, ui.visuals().weak_text_color()), egui::StrokeKind::Outside);
            if follows {
                response.on_hover_text(tr!("export-preview-keyframes-hint"));
                ui.weak(tr!("export-preview-follows"));
            } else if flat {
                response.on_hover_cursor(egui::CursorIcon::Grab);
                ui.weak(tr!("common-view-drag-hint"));
            } else {
                ui.weak(tr!("export-preview-spherical"));
            }
            ui.weak(tr!("export-preview-frame"));
        });
    }
}
