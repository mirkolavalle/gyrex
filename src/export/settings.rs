//! The choices of the Export window: what to export, format, options and file. One function per
//! group of options, in the order they appear.

use std::ops::RangeInclusive;

use eframe::egui;
use egui_phosphor::regular as icons;

use super::video_encoder::gpu_encoding;
use super::window::ExportWindow;
use super::{Aspect, Codec, Engine, Format, Framing, Quality, SPHERICAL_SIZE};
use crate::app::widgets::checkbox;
use crate::gpu::projection::{fov_showing, shown_angle};
use crate::gpu::view360::{FOV_MAX, FOV_MIN, View};
use crate::insta360::stabilization::Mode;
use crate::playback::format_time;
use crate::tr;

impl ExportWindow {
    /// All the choices. `player_view` is the player's current view ("Take from player").
    pub(super) fn settings(&mut self, ui: &mut egui::Ui, player_view: &View) {
        self.source_choice(ui);
        ui.add_space(6.0);
        ui.separator();

        self.format_choice(ui);
        ui.add_space(4.0);

        egui::Grid::new("export options").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            if self.format == Format::Flat {
                self.shape_row(ui);
            }
            self.resolution_row(ui);
            if self.format == Format::Flat {
                self.framing_row(ui, player_view);
            }
            self.codec_row(ui);
            self.quality_row(ui);
            self.speed_row(ui);
            self.stabilization_row(ui);
            self.seam_row(ui);
        });
        ui.add_space(4.0);
        ui.separator();

        self.output_choice(ui);
    }

    /// The video, and whether all of it or only the range.
    fn source_choice(&mut self, ui: &mut egui::Ui) {
        let name = self.video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        egui::Grid::new("export source").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
            ui.label(tr!("export-video"));
            ui.monospace(name);
            ui.end_row();

            ui.label(tr!("export-what"));
            ui.horizontal(|ui| {
                ui.add_enabled_ui(self.range.is_some(), |ui| {
                    let range = format!("{}  {}", icons::BRACKETS_SQUARE, tr!("export-what-range"));
                    ui.selectable_value(&mut self.only_range, true, range).on_disabled_hover_text(tr!("export-what-range-disabled"));
                });
                ui.selectable_value(&mut self.only_range, false, tr!("export-what-all"));
            });
            ui.end_row();

            ui.label("");
            let (a, b) = self.span();
            ui.weak(tr!(
                "export-span",
                start = format_time(a),
                arrow = icons::ARROW_RIGHT,
                end = format_time(b),
                length = format_time(b - a)
            ));
            ui.end_row();
        });
    }

    /// 360 or flat, with a note that says plainly what comes out.
    fn format_choice(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(tr!("export-format"));
            ui.selectable_value(&mut self.format, Format::Spherical, format!("{}  360", icons::GLOBE));
            ui.selectable_value(&mut self.format, Format::Flat, format!("{}  {}", icons::MONITOR, tr!("export-format-flat")));
        });
        let note = match self.format {
            Format::Spherical => tr!("export-note-spherical"),
            Format::Flat if self.follows_keyframes() => tr!("export-note-keyframes"),
            Format::Flat => tr!("export-note-fixed"),
        };
        egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(8.0).show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.label(icons::INFO);
                ui.add(egui::Label::new(note).wrap());
            });
        });
    }

    fn shape_row(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("export-shape"));
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                for a in Aspect::ALL {
                    ui.selectable_value(&mut self.aspect, a, a.label()).on_hover_text(a.hint());
                }
            });
            ui.weak(self.aspect.hint());
            if self.aspect != Aspect::Landscape {
                ui.weak(tr!("export-shape-cropped"));
            }
        });
        ui.end_row();
    }

    fn resolution_row(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("export-resolution"));
        match self.format {
            Format::Spherical => {
                ui.label(format!("{}×{}", SPHERICAL_SIZE[0], SPHERICAL_SIZE[1]));
            }
            Format::Flat => {
                ui.horizontal(|ui| {
                    for uhd in [false, true] {
                        let [w, h] = self.aspect.pixels(uhd);
                        let name = if uhd { "4K" } else { "Full HD" };
                        ui.selectable_value(&mut self.uhd, uhd, format!("{name}  {w}×{h}"));
                    }
                });
            }
        }
        ui.end_row();
    }

    /// The fixed framing with its numbers, or how many keyframes are followed.
    fn framing_row(&mut self, ui: &mut egui::Ui, player_view: &View) {
        ui.label(tr!("export-framing"));
        ui.vertical(|ui| {
            if self.follows_keyframes() {
                ui.label(format!("{}  {}", icons::DIAMOND, tr!("export-framing-follows", count = self.keyframes.len())));
                ui.weak(tr!("export-framing-follows-hint"));
            } else {
                self.framing_numbers(ui);
                self.take_from_player(ui, player_view);
            }
        });
        ui.end_row();
    }

    fn framing_numbers(&mut self, ui: &mut egui::Ui) {
        let f = &mut self.framing;
        ui.horizontal(|ui| {
            ui.label("yaw");
            ui.add(degrees(&mut f.yaw, -180.0..=180.0));
            ui.label("pitch");
            ui.add(degrees(&mut f.pitch, -90.0..=90.0));
            ui.label("roll");
            ui.add(degrees(&mut f.roll, -45.0..=45.0));
            ui.label("fov");
            // beyond 250 the fov is not an angle any more
            let parse = |t: &str| t.trim().trim_end_matches('°').replace(',', ".").parse().ok().map(|a: f32| fov_showing(a) as f64);
            ui.add(degrees(&mut f.fov, FOV_MIN..=FOV_MAX).custom_formatter(|x, _| format!("{:.1}", shown_angle(x as f32))).custom_parser(parse));
        });
    }

    fn take_from_player(&mut self, ui: &mut egui::Ui, player_view: &View) {
        let player = Framing::from(player_view);
        let button = egui::Button::new(format!("{}  {}", icons::CROSSHAIR, tr!("export-framing-take")));
        let taken = ui
            .add_enabled(self.framing != player, button)
            .on_hover_text(tr!("export-framing-take-hint"))
            .on_disabled_hover_text(tr!("export-framing-take-same"))
            .clicked();
        if taken {
            self.framing = player;
        }
    }

    fn codec_row(&mut self, ui: &mut egui::Ui) {
        ui.label("Codec:");
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.codec, Codec::H264, "H.264").on_hover_text(tr!("export-codec-h264-hint"));
            ui.selectable_value(&mut self.codec, Codec::H265, "H.265").on_hover_text(tr!("export-codec-h265-hint"));
        });
        ui.end_row();
    }

    fn quality_row(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("export-quality"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.quality, Quality::High, tr!("export-quality-high"))
                .on_hover_text(tr!("export-quality-high-hint"));
            ui.selectable_value(&mut self.quality, Quality::Medium, tr!("export-quality-medium"))
                .on_hover_text(tr!("export-quality-medium-hint"));
        });
        ui.end_row();
    }

    fn speed_row(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("export-speed"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut self.engine, Engine::Cpu, tr!("export-speed-cpu")).on_hover_text(tr!("export-speed-cpu-hint"));
            ui.add_enabled_ui(gpu_encoding().is_some(), |ui| {
                ui.selectable_value(&mut self.engine, Engine::Gpu, tr!("export-speed-gpu")).on_hover_text(tr!("export-speed-gpu-hint"));
            })
            .response
            .on_disabled_hover_text(tr!("export-speed-gpu-unavailable"));
        });
        ui.end_row();
    }

    fn stabilization_row(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("export-stabilization"));
        ui.add_enabled_ui(self.has_gyro, |ui| {
            ui.horizontal(|ui| {
                for m in [Mode::Off, Mode::Horizon, Mode::Locked] {
                    ui.selectable_value(&mut self.stabilization, m, m.label());
                }
            })
            .response
            .on_disabled_hover_text(tr!("export-stabilization-unavailable"));
        });
        ui.end_row();
        ui.label("");
        ui.add_enabled_ui(self.has_readout && self.stabilization != Mode::Off, |ui| {
            checkbox(ui, &mut self.rolling_shutter, tr!("export-rolling-shutter"))
                .on_hover_text(tr!("player-rolling-shutter-hint"))
                .on_disabled_hover_text(tr!("player-rolling-shutter-unavailable"));
        });
        ui.end_row();
    }

    fn seam_row(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("export-seam"));
        checkbox(ui, &mut self.dynamic_seam, tr!("export-dynamic-seam"));
        ui.end_row();
    }

    /// The file to write, with a warning if it is already there.
    fn output_choice(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.label(tr!("export-file"));
            if ui.button(format!("{}  {}", icons::FOLDER_OPEN, tr!("common-choose"))).clicked() {
                self.choose_output();
            }
        });
        let path = self.output.display().to_string();
        ui.add(egui::Label::new(egui::RichText::new(&path).monospace()).truncate()).on_hover_text(&path);
        if self.output.exists() {
            ui.colored_label(crate::theme::colors().warning, format!("{}  {}", icons::WARNING, tr!("export-file-exists")));
        }
    }

    /// Asks for the file with the system's dialog.
    fn choose_output(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title(tr!("export-save-title")).add_filter(tr!("export-mp4-filter"), &["mp4"]);
        if let Some(dir) = self.output.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(name) = self.output.file_name() {
            dialog = dialog.set_file_name(name.to_string_lossy());
        }
        if let Some(mut path) = dialog.save_file() {
            if path.extension().is_none() {
                path.set_extension("mp4");
            }
            self.output = path;
            self.output_chosen = true;
        }
    }
}

/// Number field for an angle.
fn degrees(value: &mut f32, range: RangeInclusive<f32>) -> egui::DragValue<'_> {
    egui::DragValue::new(value).range(range).speed(0.5).suffix("°").max_decimals(1)
}
