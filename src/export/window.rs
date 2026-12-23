//! Export window (Export menu): what to export and how; starts the export and shows its
//! progress.

use std::path::PathBuf;

use eframe::egui;
use eframe::egui_wgpu;
use egui_phosphor::regular as icons;

use super::encoder::{Exporter, Outcome, State};
use super::{Aspect, Codec, Engine, Format, Framing, Job, Quality, Source, PREVIEW_BOX, SETTINGS_WIDTH, SPHERICAL_SIZE};
use crate::app::widgets::checkbox;
use crate::gpu::view360::View;
use crate::insta360::stabilization::Mode;
use crate::media::library::format_size;
use crate::playback::format_time;
use crate::reframe::Keyframes;
use crate::tr;

/// State of the Export window.
pub struct ExportWindow {
    pub open: bool,
    pub(super) video: PathBuf,
    pub(super) duration: f64,
    pub(super) range: Option<(f64, f64)>,
    /// Export only the range (otherwise the whole video).
    pub(super) only_range: bool,
    pub(super) format: Format,
    pub(super) aspect: Aspect,
    /// 4K instead of Full HD.
    pub(super) uhd: bool,
    pub(super) framing: Framing,
    /// Keyframes of the video: when there are some, the flat export always follows them.
    pub(super) keyframes: Keyframes,
    pub(super) codec: Codec,
    pub(super) quality: Quality,
    /// Last chosen engine (kept in the settings).
    pub engine: Engine,
    pub(super) stabilization: Mode,
    pub(super) has_gyro: bool,
    pub(super) dynamic_seam: bool,
    /// Colour adjustments of the video, kept up to date by the app (they can change while
    /// the window is open).
    pub color: crate::color::ColorAdjust,
    pub(super) gyro_offset_ms: Option<f64>,
    pub(super) output: PathBuf,
    /// The output was chosen by hand: changing format no longer renames it.
    pub(super) output_chosen: bool,
    /// The export in progress, and how the last one ended.
    pub(super) exporter: Option<Exporter>,
    pub(super) last_outcome: Option<Outcome>,
    /// Closing was asked during the export: "Stop the export?".
    pub(super) confirm_close: bool,
    /// The last export failed to start.
    pub(super) start_error: Option<String>,
    /// Snapshot of the export in progress shown in the preview, with its serial.
    pub(super) snapshot: Option<(u64, f64, egui::TextureHandle)>,
}

impl Default for ExportWindow {
    fn default() -> Self {
        Self {
            open: false,
            video: PathBuf::new(),
            duration: 0.0,
            range: None,
            only_range: false,
            format: Format::Spherical,
            aspect: Aspect::Landscape,
            uhd: false,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: Keyframes::new(),
            codec: Codec::H264,
            quality: Quality::High,
            engine: Engine::Cpu,
            stabilization: Mode::Horizon,
            has_gyro: true,
            dynamic_seam: true,
            color: Default::default(),
            gyro_offset_ms: None,
            output: PathBuf::new(),
            output_chosen: false,
            exporter: None,
            last_outcome: None,
            confirm_close: false,
            start_error: None,
            snapshot: None,
        }
    }
}

impl ExportWindow {
    /// Whether an export is running (the player then stays paused and is not drawn, to
    /// leave the GPU to the export).
    pub fn is_running(&self) -> bool {
        self.exporter.is_some()
    }

    /// Opens the window for `source`; `only_range` = "Export range…". Format, size,
    /// codec and quality stay as last chosen; the rest is taken from the player.
    pub fn open_for(&mut self, source: Source, only_range: bool) {
        self.open = true;
        if self.exporter.is_some() {
            // an export is running: the choices stay as they are
            return;
        }
        self.video = source.video.to_path_buf();
        self.duration = source.duration;
        self.range = source.range;
        self.only_range = only_range && source.range.is_some();
        self.framing = Framing::from(source.view);
        if let Some(a) = source.view_aspect {
            // the player is in a shape: the export starts from it
            self.format = Format::Flat;
            self.aspect = a;
        }
        self.keyframes = source.keyframes;
        self.stabilization = source.stabilization;
        self.has_gyro = source.has_gyro;
        self.dynamic_seam = source.view.dynamic_seam;
        self.gyro_offset_ms = source.gyro_offset_ms;
        self.output_chosen = false;
        if self.exporter.is_none() {
            self.last_outcome = None;
        }
        self.start_error = None;
        self.output = self.suggested_output();
    }

    /// Start and end (seconds) of what will be exported.
    pub(super) fn span(&self) -> (f64, f64) {
        match (self.only_range, self.range) {
            (true, Some(r)) => r,
            _ => (0.0, self.duration),
        }
    }

    /// The export as chosen in the window.
    pub fn job(&self) -> Job {
        Job {
            video: self.video.clone(),
            span: self.span(),
            format: self.format,
            size: match self.format {
                Format::Spherical => SPHERICAL_SIZE,
                Format::Flat => self.aspect.pixels(self.uhd),
            },
            framing: self.framing,
            keyframes: self.follows_keyframes().then(|| self.keyframes.clone()),
            codec: self.codec,
            quality: self.quality,
            engine: if self.engine == Engine::Gpu && crate::export::encoder::gpu_encoding().is_some() { Engine::Gpu } else { Engine::Cpu },
            stabilization: if self.has_gyro { self.stabilization } else { Mode::Off },
            dynamic_seam: self.dynamic_seam,
            color: self.color,
            gyro_offset_ms: self.gyro_offset_ms,
            output: self.output.clone(),
        }
    }

    /// The flat video follows the keyframes (flat format, and the video has some).
    pub(super) fn follows_keyframes(&self) -> bool {
        self.format == Format::Flat && !self.keyframes.is_empty()
    }

    /// Next to the video: `NAME_360.mp4` / `NAME_flat.mp4`, with the range if any
    /// (`NAME_360_2m15s-3m40s.mp4`). The same in every language.
    fn suggested_output(&self) -> PathBuf {
        let stem = self.video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
        let kind = match self.format {
            Format::Spherical => "360",
            Format::Flat => "flat",
        };
        let mut name = format!("{stem}_{kind}");
        if self.format == Format::Flat && self.aspect != Aspect::Landscape {
            name.push_str(&format!("_{}", self.aspect.label().replace(':', "x")));
        }
        if self.follows_keyframes() {
            name.push_str("_reframe");
        }
        if self.only_range {
            let (a, b) = self.span();
            let t = |s: f64| {
                let s = s.max(0.0) as u64;
                format!("{}m{:02}s", s / 60, s % 60)
            };
            name.push_str(&format!("_{}-{}", t(a), t(b)));
        }
        name.push_str(".mp4");
        self.video.with_file_name(name)
    }

    /// Draws the window. `player_view` is the player's current view ("Take from player").
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        player_view: &View,
        rs: Option<&egui_wgpu::RenderState>,
        player: Option<&crate::playback::Playback>,
    ) {
        if !self.open {
            return;
        }
        if let Some(e) = &self.exporter {
            if let Some(outcome) = e.progress().outcome {
                self.last_outcome = Some(outcome);
                self.exporter = None;
                self.confirm_close = false;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(250));
            }
        }
        let running = self.exporter.is_some();
        let mut open = true;
        let mut close = false;
        let mut start = false;
        let before = (self.format, self.only_range, self.aspect, self.follows_keyframes());
        egui::Window::new(format!("{}  {}", icons::EXPORT, tr!("export-title")))
            .id(egui::Id::unique("export"))
            .open(&mut open)
            .collapsible(false)
            // only in width: the height follows the settings
            .resizable([true, false])
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .min_width(SETTINGS_WIDTH + PREVIEW_BOX + 40.0)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    let settings_height = ui
                        .vertical(|ui| {
                            ui.set_width(SETTINGS_WIDTH);
                            ui.add_enabled_ui(!running, |ui| {
                                let name = self.video.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                                egui::Grid::new("export source").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                                    ui.label(tr!("export-video"));
                                    ui.monospace(name);
                                    ui.end_row();
                                    ui.label(tr!("export-what"));
                                    ui.horizontal(|ui| {
                                        ui.add_enabled_ui(self.range.is_some(), |ui| {
                                            ui.selectable_value(
                                                &mut self.only_range,
                                                true,
                                                format!("{}  {}", icons::BRACKETS_SQUARE, tr!("export-what-range")),
                                            )
                                            .on_disabled_hover_text(tr!("export-what-range-disabled"));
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
                                ui.add_space(6.0);
                                ui.separator();

                                ui.horizontal(|ui| {
                                    ui.label(tr!("export-format"));
                                    ui.selectable_value(&mut self.format, Format::Spherical, format!("{}  360", icons::GLOBE));
                                    ui.selectable_value(&mut self.format, Format::Flat, format!("{}  {}", icons::MONITOR, tr!("export-format-flat")));
                                });
                                // what comes out, said plainly (not the reframing of Stage 6)
                                let note = match self.format {
                                    Format::Spherical => tr!("export-note-spherical"),
                                    Format::Flat if self.follows_keyframes() => tr!("export-note-keyframes"),
                                    Format::Flat => tr!("export-note-fixed"),
                                };
                                egui::Frame::new().fill(ui.visuals().extreme_bg_color).corner_radius(4.0).inner_margin(8.0).show(
                                    ui,
                                    |ui| {
                                        ui.horizontal_top(|ui| {
                                            ui.label(icons::INFO);
                                            ui.add(egui::Label::new(note).wrap());
                                        });
                                    },
                                );
                                ui.add_space(4.0);

                                egui::Grid::new("export options").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                                    if self.format == Format::Flat {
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

                                    if self.format == Format::Flat {
                                        ui.label(tr!("export-framing"));
                                        ui.vertical(|ui| {
                                            if self.follows_keyframes() {
                                                let n = self.keyframes.len();
                                                ui.label(format!("{}  {}", icons::DIAMOND, tr!("export-framing-follows", count = n)));
                                                ui.weak(tr!("export-framing-follows-hint"));
                                            } else {
                                            ui.horizontal(|ui| {
                                                let f = &mut self.framing;
                                                ui.label("yaw");
                                                ui.add(
                                                    egui::DragValue::new(&mut f.yaw)
                                                        .range(-180.0..=180.0)
                                                        .speed(0.5)
                                                        .suffix("°")
                                                        .max_decimals(1),
                                                );
                                                ui.label("pitch");
                                                ui.add(
                                                    egui::DragValue::new(&mut f.pitch)
                                                        .range(-90.0..=90.0)
                                                        .speed(0.5)
                                                        .suffix("°")
                                                        .max_decimals(1),
                                                );
                                                ui.label("roll");
                                                ui.add(
                                                    egui::DragValue::new(&mut f.roll)
                                                        .range(-45.0..=45.0)
                                                        .speed(0.5)
                                                        .suffix("°")
                                                        .max_decimals(1),
                                                );
                                                ui.label("fov");
                                                ui.add(
                                                    egui::DragValue::new(&mut f.fov)
                                                        .range(crate::gpu::view360::FOV_MIN..=crate::gpu::view360::FOV_MAX)
                                                        .speed(0.5)
                                                        .suffix("°")
                                                        .max_decimals(1)
                                                        // beyond 250 the fov is not an angle any more
                                                        .custom_formatter(|x, _| format!("{:.1}", crate::gpu::projection::shown_angle(x as f32)))
                                                        .custom_parser(|t| t.trim().trim_end_matches('°').replace(',', ".").parse().ok().map(|a: f32| crate::gpu::projection::fov_showing(a) as f64)),
                                                );
                                            });
                                            let same = self.framing == Framing::from(player_view);
                                            if ui
                                                .add_enabled(
                                                    !same,
                                                    egui::Button::new(format!("{}  {}", icons::CROSSHAIR, tr!("export-framing-take"))),
                                                )
                                                .on_hover_text(tr!("export-framing-take-hint"))
                                                .on_disabled_hover_text(tr!("export-framing-take-same"))
                                                .clicked()
                                            {
                                                self.framing = Framing::from(player_view);
                                            }
                                            }
                                        });
                                        ui.end_row();
                                    }

                                    ui.label("Codec:");
                                    ui.horizontal(|ui| {
                                        ui.selectable_value(&mut self.codec, Codec::H264, "H.264")
                                            .on_hover_text(tr!("export-codec-h264-hint"));
                                        ui.selectable_value(&mut self.codec, Codec::H265, "H.265")
                                            .on_hover_text(tr!("export-codec-h265-hint"));
                                    });
                                    ui.end_row();

                                    ui.label(tr!("export-quality"));
                                    ui.horizontal(|ui| {
                                        ui.selectable_value(&mut self.quality, Quality::High, tr!("export-quality-high"))
                                            .on_hover_text(tr!("export-quality-high-hint"));
                                        ui.selectable_value(&mut self.quality, Quality::Medium, tr!("export-quality-medium"))
                                            .on_hover_text(tr!("export-quality-medium-hint"));
                                    });
                                    ui.end_row();

                                    ui.label(tr!("export-speed"));
                                    ui.horizontal(|ui| {
                                        ui.selectable_value(&mut self.engine, Engine::Cpu, tr!("export-speed-cpu"))
                                            .on_hover_text(tr!("export-speed-cpu-hint"));
                                        let gpu = crate::export::encoder::gpu_encoding().is_some();
                                        ui.add_enabled_ui(gpu, |ui| {
                                            ui.selectable_value(&mut self.engine, Engine::Gpu, tr!("export-speed-gpu"))
                                                .on_hover_text(tr!("export-speed-gpu-hint"));
                                        })
                                        .response
                                        .on_disabled_hover_text(tr!("export-speed-gpu-unavailable"));
                                    });
                                    ui.end_row();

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

                                    ui.label(tr!("export-seam"));
                                    checkbox(ui, &mut self.dynamic_seam, tr!("export-dynamic-seam"));
                                    ui.end_row();
                                });
                                ui.add_space(4.0);
                                ui.separator();

                                ui.horizontal(|ui| {
                                    ui.label(tr!("export-file"));
                                    if ui.button(format!("{}  {}", icons::FOLDER_OPEN, tr!("common-choose"))).clicked() {
                                        let mut dialog = rfd::FileDialog::new()
                                            .set_title(tr!("export-save-title"))
                                            .add_filter(tr!("export-mp4-filter"), &["mp4"]);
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
                                });
                                ui.add(
                                    egui::Label::new(egui::RichText::new(self.output.display().to_string()).monospace()).truncate(),
                                )
                                .on_hover_text(self.output.display().to_string());
                                if self.output.exists() {
                                    ui.colored_label(
                                        egui::Color32::YELLOW,
                                        format!("{}  {}", icons::WARNING, tr!("export-file-exists")),
                                    );
                                }
                            });
                            ui.add_space(6.0);

                            self.footer(ui, running);
                            ui.add_space(4.0);

                            ui.horizontal(|ui| {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    let ready = rs.is_some() && !self.output.as_os_str().is_empty();
                                    if ui
                                        .add_enabled(ready && !running, egui::Button::new(format!("{}  {}", icons::EXPORT, tr!("export-button"))))
                                        .on_disabled_hover_text(if running {
                                            tr!("export-in-progress")
                                        } else {
                                            tr!("export-choose-output")
                                        })
                                        .clicked()
                                    {
                                        start = true;
                                    }
                                    if ui.button(tr!("common-close")).clicked() {
                                        close = true;
                                    }
                                });
                            });
                        })
                        .response
                        .rect
                        .height();
                    ui.separator();
                    self.preview(ui, player, settings_height);
                });
            });
        if start && let Some(rs) = rs {
            let ctx = ctx.clone();
            // not a repaint per frame: the window shares the GPU with the export, and
            // redrawing the player at the export's pace slowed it down ~4× (63 vs 13 ms per frame)
            let wake = move || ctx.request_repaint_after(std::time::Duration::from_millis(250));
            match Exporter::start(self.job(), rs.device.clone(), rs.queue.clone(), wake) {
                Ok(e) => {
                    self.exporter = Some(e);
                    self.snapshot = None;
                    self.last_outcome = None;
                    self.start_error = None;
                }
                Err(e) => self.start_error = Some(e),
            }
        }
        let mut closing = !open || close;
        if closing && self.exporter.is_some() {
            // not while exporting: ask first
            self.confirm_close = true;
            closing = false;
        }
        if self.confirm_close && self.exporter.is_none() {
            self.confirm_close = false;
        }
        if closing {
            // the preview's parameters on the GPU are no longer needed
            if let Some(rs) = rs {
                crate::gpu::view360::release(rs, crate::gpu::view360::Slot::Export);
            }
        }
        // the suggested name follows format and range, until a file is chosen by hand
        if !self.output_chosen && before != (self.format, self.only_range, self.aspect, self.follows_keyframes()) {
            self.output = self.suggested_output();
        }
        if closing {
            self.open = false;
        }
    }

    /// Fixed-height part above the buttons: the progress while exporting, otherwise the
    /// outcome of the last export (the height never changes: the window is resizable and
    /// would grow at every frame if the content overflowed).
    fn footer(&mut self, ui: &mut egui::Ui, running: bool) {
        let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        ui.allocate_ui(egui::vec2(SETTINGS_WIDTH, FOOTER_ROWS * row), |ui| {
            ui.set_min_size(egui::vec2(SETTINGS_WIDTH, FOOTER_ROWS * row));
            if let Some(e) = &self.exporter {
                let p = e.progress();
                let fraction = if p.frames_total > 0 { (p.frames_done as f32 / p.frames_total as f32).min(1.0) } else { 0.0 };
                ui.add(egui::ProgressBar::new(fraction).show_percentage());
                ui.horizontal(|ui| {
                    let text = match p.state {
                        State::Starting => tr!("export-starting"),
                        State::Finishing => tr!("export-finishing"),
                        State::Encoding => {
                            let mut t = tr!("export-frame", done = p.frames_done, total = p.frames_total);
                            if p.fps() > 0.0 {
                                t += &format!(" · {} fps", crate::i18n::decimal(p.fps(), 1));
                            }
                            if let Some(left) = p.seconds_left() {
                                t += &format!(" · {}", tr!("common-time-left", time = format_time(left)));
                            }
                            t
                        }
                    };
                    ui.add(egui::Label::new(text).truncate());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(format!("{}  {}", icons::X_CIRCLE, tr!("common-cancel"))).clicked() {
                            e.cancel();
                        }
                    });
                });
                if self.confirm_close {
                    let mut stop = false;
                    ui.horizontal(|ui| {
                        ui.colored_label(egui::Color32::YELLOW, tr!("export-stop-question"));
                        if ui.button(tr!("common-yes-stop")).clicked() {
                            stop = true;
                        }
                        if ui.button(tr!("common-no")).clicked() {
                            self.confirm_close = false;
                        }
                    });
                    if stop {
                        // dropping the exporter cancels it and waits for the thread
                        self.exporter = None;
                        self.confirm_close = false;
                        self.open = false;
                    }
                }
                return;
            }
            debug_assert!(!running);
            if let Some(e) = &self.start_error {
                ui.colored_label(egui::Color32::LIGHT_RED, format!("{}  {e}", icons::WARNING));
            }
            match &self.last_outcome {
                Some(Outcome::Completed { bytes, elapsed }) => {
                    let name = self.output.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!(
                                "{}  {}",
                                icons::CHECK_CIRCLE,
                                tr!(
                                    "export-done",
                                    name = name,
                                    size = format_size(*bytes),
                                    time = format_time(elapsed.as_secs_f64())
                                )
                            ))
                            .color(egui::Color32::LIGHT_GREEN),
                        )
                        .truncate(),
                    );
                    if ui.button(format!("{}  {}", icons::PLAY, tr!("export-open"))).clicked() {
                        let mut open = std::process::Command::new("xdg-open");
                        if std::env::var_os("APPDIR").is_some() {
                            // the libraries of the AppImage are not for the player of the system
                            open.env_remove("LD_LIBRARY_PATH");
                        }
                        let _ = open.arg(&self.output).spawn();
                    }
                }
                Some(Outcome::Cancelled) => {
                    ui.colored_label(egui::Color32::YELLOW, format!("{}  {}", icons::WARNING, tr!("export-cancelled")));
                }
                Some(Outcome::Failed(e)) => {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("{}  {}", icons::WARNING, tr!("export-failed", error = e.as_str())))
                                .color(egui::Color32::LIGHT_RED),
                        )
                        .wrap(),
                    );
                }
                None => {}
            }
        });
    }
}

/// Rows of the part above the buttons (progress bar, text, confirmation).
const FOOTER_ROWS: f32 = 3.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_names() {
        let mut w = ExportWindow {
            video: PathBuf::from("/v/VID_20250304_160737_00_013.insv"),
            duration: 343.0,
            range: Some((135.0, 220.4)),
            ..Default::default()
        };
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_360.mp4"));
        w.only_range = true;
        w.format = Format::Flat;
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_flat_2m15s-3m40s.mp4"));
        assert_eq!(w.span(), (135.0, 220.4));
        w.aspect = Aspect::Portrait;
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_flat_9x16_2m15s-3m40s.mp4"));
        // keyframes: always followed when present
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_flat_9x16_2m15s-3m40s.mp4"));
        assert!(w.job().keyframes.is_none());
        w.keyframes.set(1.0, crate::reframe::Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 });
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_flat_9x16_reframe_2m15s-3m40s.mp4"));
        assert!(w.job().keyframes.is_some());
        w.format = Format::Spherical;
        assert!(w.job().keyframes.is_none());
    }
}
