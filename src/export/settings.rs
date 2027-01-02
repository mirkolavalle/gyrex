//! The choices of the Export window: what to export, format, options and file. One function per
//! group of options, in the order they appear; those at the end are also in the window of all the videos.

use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use eframe::egui;
use egui_phosphor::regular as icons;

use super::video_encoder::gpu_encoding;
use super::window::ExportWindow;
use super::{Aspect, Codec, Engine, Format, Framing, Quality, SPHERICAL_SIZE, spherical_size};
use crate::app::widgets::{buttons_row, checkbox, dropdown, options_row};
use crate::gpu::projection::{fov_showing, shown_angle};
use crate::gpu::view360::{FOV_MAX, FOV_MIN, View};
use crate::insta360::stabilization::Mode;
use crate::playback::format_time;
use crate::tr;

/// Ranges shown in the list before it scrolls.
const LISTED_RANGES: usize = 5;

impl ExportWindow {
    /// All the choices. `player_view` is the player's current view ("Take from player").
    pub(super) fn settings(&mut self, ui: &mut egui::Ui, player_view: &View) {
        self.source_choice(ui);
        ui.add_space(3.0);
        ui.separator();

        self.format_choice(ui);
        ui.add_space(4.0);

        egui::Grid::new("export options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            if self.format == Format::Flat {
                self.shape_row(ui);
            }
            self.resolution_row(ui);
            if self.format == Format::Flat {
                self.framing_row(ui, player_view);
            } else {
                self.center_row(ui, player_view);
            }
            let only_h265 = self.only_h265();
            codec_row(ui, &mut self.codec, only_h265);
            quality_row(ui, &mut self.quality);
            speed_row(ui, &mut self.engine);
            self.stabilization_row(ui);
            self.seam_row(ui);
        });
        ui.add_space(2.0);
        ui.separator();

        self.output_choice(ui);
    }

    /// The video, and whether all of it or only its ranges, which are listed next to it (`range_list`).
    fn source_choice(&mut self, ui: &mut egui::Ui) {
        let name = self.video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        egui::Grid::new("export source").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            ui.label(tr!("export-video"));
            ui.monospace(name);
            ui.end_row();

            ui.label(tr!("export-what"));
            options_row(ui, |ui| {
                ui.add_enabled_ui(!self.ranges.is_empty(), |ui| {
                    let range = format!("{}  {}", icons::BRACKETS_SQUARE, tr!("export-what-ranges"));
                    ui.selectable_value(&mut self.only_ranges, true, range).on_disabled_hover_text(tr!("export-what-ranges-disabled"));
                });
                ui.selectable_value(&mut self.only_ranges, false, tr!("export-what-all"));
            });
            ui.end_row();

            ui.label("");
            ui.horizontal(|ui| {
                ui.weak(self.length_text());
                // on this row, so that the window keeps its height
                if self.only_ranges && self.ranges.iter().filter(|c| c.export).count() > 1 {
                    ui.add_space(12.0);
                    checkbox(ui, &mut self.join, tr!("export-join")).on_hover_text(tr!("export-join-hint"));
                }
            });
            ui.end_row();

            if !self.speeds.is_empty() {
                ui.label("");
                self.speeds_choice(ui);
                ui.end_row();
            }
        });
    }

    /// Whether to apply the speed changes, and how long the video becomes. If there is none in what is
    /// exported the row stays empty, so that nothing moves when ticking the ranges.
    fn speeds_choice(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let Some((recorded, shown)) = self.changed_length() else {
                ui.label(" ");
                return;
            };
            checkbox(ui, &mut self.apply_speeds, tr!("export-speeds")).on_hover_text(tr!("export-speeds-hint"));
            if self.apply_speeds {
                ui.add_space(12.0);
                ui.weak(tr!("export-speeds-length", recorded = format_time(recorded), shown = format_time(shown)));
            }
        });
    }

    /// How much of the video will be exported.
    fn length_text(&self) -> String {
        if self.only_ranges {
            let ticked: Vec<f64> = self.ranges.iter().filter(|c| c.export).map(|c| c.range.length()).collect();
            let length = format_time(ticked.iter().sum());
            return tr!("export-ranges-chosen", chosen = ticked.len(), count = self.ranges.len(), length = length);
        }
        let end = format_time(self.duration);
        tr!("export-span", start = format_time(0.0), arrow = icons::ARROW_RIGHT, end = end.clone(), length = end)
    }

    /// The marked ranges, each with its tick. It is above the preview, which leaves it the room, so that
    /// the window does not change size.
    pub(super) fn range_list(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.strong(tr!("export-what-ranges"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                for (text, export) in [(tr!("export-ranges-none"), false), (tr!("export-ranges-all"), true)] {
                    if ui.small_button(text).clicked() {
                        self.ranges.iter_mut().for_each(|c| c.export = export);
                    }
                }
            });
        });
        let spacing = ui.spacing().item_spacing.y;
        let row = ui.spacing().interact_size.y + spacing;
        // half a row more says that there are others
        let rows = if self.ranges.len() > LISTED_RANGES { LISTED_RANGES as f32 + 0.5 } else { self.ranges.len() as f32 };
        egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(6.0).show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("export ranges").max_height(rows * row - spacing).auto_shrink([false, true]).show(ui, |ui| {
                for (i, choice) in self.ranges.iter_mut().enumerate() {
                    let r = choice.range;
                    ui.horizontal(|ui| {
                        let text = format!("{}   {}  {}  {}", i + 1, format_time(r.start), icons::ARROW_RIGHT, format_time(r.end));
                        checkbox(ui, &mut choice.export, text);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            // clear of the scroll bar
                            ui.add_space(10.0);
                            ui.weak(format_time(r.length()));
                        });
                    });
                }
            });
        });
        ui.add_space(4.0);
    }

    /// 360 or flat, with a note that says plainly what comes out.
    fn format_choice(&mut self, ui: &mut egui::Ui) {
        options_row(ui, |ui| {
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
            options_row(ui, |ui| {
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
                let choice = |original| {
                    let size = spherical_size(original, self.video_size);
                    (original, if size == SPHERICAL_SIZE { named_size("4K", size) } else { named_size(&tr!("export-original"), size) })
                };
                let larger = self.video_size[1] > SPHERICAL_SIZE[1];
                let choices = if larger { vec![choice(true), choice(false)] } else { vec![choice(false)] };
                resolution_menu(ui, &mut self.original_size, choices);
            }
            Format::Flat => {
                let mut choices = vec![(false, named_size("Full HD", self.aspect.pixels(false)))];
                if self.is_4k() {
                    choices.push((true, named_size("4K", self.aspect.pixels(true))));
                }
                resolution_menu(ui, &mut self.uhd, choices);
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

    /// Where the 360 video looks when it opens.
    fn center_row(&mut self, ui: &mut egui::Ui, player_view: &View) {
        ui.label(tr!("export-center"));
        ui.vertical(|ui| {
            ui.horizontal(|ui| {
                ui.add(degrees(&mut self.center, -180.0..=180.0)).on_hover_text(tr!("export-center-hint"));
                if take_button(ui, self.center != player_view.yaw, tr!("export-center-take-hint")) {
                    self.center = player_view.yaw;
                }
            });
            ui.weak(tr!("export-center-drag"));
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
        if take_button(ui, self.framing != player, tr!("export-framing-take-hint")) {
            self.framing = player;
        }
    }

    fn stabilization_row(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("export-stabilization"));
        ui.add_enabled_ui(self.has_gyro, |ui| {
            options_row(ui, |ui| {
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

    /// The file to write, or the folder if there are several, with a warning if it is already there.
    fn output_choice(&mut self, ui: &mut egui::Ui) {
        let files: Vec<PathBuf> = self.files().into_iter().map(|(_, f)| f).collect();
        let several = files.len() > 1;
        buttons_row(ui, |ui| {
            ui.label(if several { tr!("export-folder") } else { tr!("export-file") });
            if ui.add_enabled(!files.is_empty(), egui::Button::new(format!("{}  {}", icons::FOLDER_OPEN, tr!("common-choose")))).clicked() {
                if several { self.choose_folder(&files[0]) } else { self.choose_file(&files[0]) }
            }
            // on this row, so that the window keeps its height; during an export they are its own, and
            // the question already says it
            let there = if self.is_running() || self.confirm_overwrite.is_some() { 0 } else { self.overwritten().len() };
            if there > 0 {
                let text = if several { tr!("export-files-exist", count = there) } else { tr!("export-file-exists") };
                let text = egui::RichText::new(format!("{}  {text}", icons::WARNING)).color(crate::theme::colors().warning);
                ui.add(egui::Label::new(text).truncate());
            }
        });
        let Some(first) = files.first() else {
            // the room of the path, so that nothing moves
            ui.label(egui::RichText::new(" ").monospace());
            return;
        };
        let (shown, all) = if several {
            let names: Vec<_> = files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy()).collect();
            (first.parent().unwrap_or(first).display().to_string(), names.join("\n"))
        } else {
            (first.display().to_string(), first.display().to_string())
        };
        ui.add(egui::Label::new(egui::RichText::new(shown).monospace()).truncate().show_tooltip_when_elided(false)).on_hover_text(all);
    }

    /// Asks for the folder of the files, `first` and others, with the system's dialog.
    fn choose_folder(&mut self, first: &Path) {
        let mut dialog = rfd::FileDialog::new().set_title(tr!("export-folder-title"));
        if let Some(dir) = first.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(folder) = dialog.pick_folder() {
            (self.folder, self.file) = (Some(folder), None);
            self.last_outcome = None;
        }
    }

    /// Asks for the file, now `file`, with the system's dialog.
    fn choose_file(&mut self, file: &Path) {
        let mut dialog = rfd::FileDialog::new().set_title(tr!("export-save-title")).add_filter(tr!("export-mp4-filter"), &["mp4"]);
        if let Some(dir) = file.parent() {
            dialog = dialog.set_directory(dir);
        }
        if let Some(name) = file.file_name() {
            dialog = dialog.set_file_name(name.to_string_lossy());
        }
        if let Some(mut path) = dialog.save_file() {
            // the dialog asks before replacing a file, but only the one with the name as written
            self.agreed = path.exists().then(|| path.clone());
            if path.extension().is_none() {
                path.set_extension("mp4");
            }
            self.take_file(path);
        }
    }
}

/// "Take from player", gray if there is nothing to take: `true` if clicked.
fn take_button(ui: &mut egui::Ui, different: bool, hint: String) -> bool {
    let button = egui::Button::new(format!("{}  {}", icons::CROSSHAIR, tr!("export-framing-take")));
    ui.add_enabled(different, button).on_hover_text(hint).on_disabled_hover_text(tr!("export-framing-take-same")).clicked()
}

/// Number field for an angle.
fn degrees(value: &mut f32, range: RangeInclusive<f32>) -> egui::DragValue<'_> {
    egui::DragValue::new(value).range(range).speed(0.5).suffix("°").max_decimals(1)
}

/// A resolution as it is shown: `4K (3840×1920)`.
pub(super) fn named_size(name: &str, [w, h]: [u32; 2]) -> String {
    format!("{name} ({w}×{h})")
}

/// Drop-down menu of the resolutions; only the text if there is nothing to choose.
pub(super) fn resolution_menu(ui: &mut egui::Ui, chosen: &mut bool, choices: Vec<(bool, String)>) {
    let shown = choices.iter().find(|(value, _)| value == chosen).unwrap_or(&choices[0]).1.clone();
    if choices.len() == 1 {
        ui.label(shown);
        return;
    }
    dropdown(ui, "resolution", Some(220.0), shown, |ui| {
        for (value, text) in choices {
            ui.selectable_value(chosen, value, text);
        }
    });
}

/// With `only_h265` the choice stays as it is, for when it counts again.
pub(super) fn codec_row(ui: &mut egui::Ui, codec: &mut Codec, only_h265: bool) {
    ui.label("Codec:");
    options_row(ui, |ui| {
        if only_h265 {
            ui.add_enabled(false, egui::Button::selectable(false, "H.264")).on_disabled_hover_text(tr!("export-codec-only-h265"));
            let _ = ui.selectable_label(true, "H.265").on_hover_text(tr!("export-codec-only-h265"));
            return;
        }
        ui.selectable_value(codec, Codec::H264, "H.264").on_hover_text(tr!("export-codec-h264-hint"));
        ui.selectable_value(codec, Codec::H265, "H.265").on_hover_text(tr!("export-codec-h265-hint"));
    });
    ui.end_row();
}

pub(super) fn quality_row(ui: &mut egui::Ui, quality: &mut Quality) {
    ui.label(tr!("export-quality"));
    options_row(ui, |ui| {
        ui.selectable_value(quality, Quality::High, tr!("export-quality-high"))
            .on_hover_text(tr!("export-quality-high-hint"));
        ui.selectable_value(quality, Quality::Medium, tr!("export-quality-medium"))
            .on_hover_text(tr!("export-quality-medium-hint"));
    });
    ui.end_row();
}

pub(super) fn speed_row(ui: &mut egui::Ui, engine: &mut Engine) {
    ui.label(tr!("export-speed"));
    options_row(ui, |ui| {
        ui.selectable_value(engine, Engine::Cpu, tr!("export-speed-cpu")).on_hover_text(tr!("export-speed-cpu-hint"));
        ui.add_enabled_ui(gpu_encoding().is_some(), |ui| {
            ui.selectable_value(engine, Engine::Gpu, tr!("export-speed-gpu")).on_hover_text(tr!("export-speed-gpu-hint"));
        })
        .response
        .on_disabled_hover_text(tr!("export-speed-gpu-unavailable"));
    });
    ui.end_row();
}
