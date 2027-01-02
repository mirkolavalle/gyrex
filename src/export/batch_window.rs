//! Window of the export of all the videos (Export menu): the choices, then how each video goes.

use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;
use eframe::egui_wgpu;
use egui_phosphor::regular as icons;

use super::batch::{Batch, Choices, State, Status};
use super::settings::{codec_row, named_size, quality_row, resolution_menu, speed_row};
use super::video_encoder::gpu_encoding;
use super::{Codec, Engine, Quality, SPHERICAL_SIZE};
use crate::app::widgets::{buttons_row, checkbox, main_button, options_row};
use crate::insta360::stabilization::Mode;
use crate::media::library::{Entry, format_size, is_video_name};
use crate::playback::{Playback, format_time};
use crate::tr;

const WIDTH: f32 = 620.0;
/// Height of the list of videos.
const LIST_HEIGHT: f32 = 220.0;
/// As in the Export window: drawing at every frame would slow the export down.
const REPAINT_EVERY: Duration = Duration::from_millis(250);

/// State of the window.
pub struct BatchWindow {
    pub open: bool,
    /// Last chosen engine (kept in the settings), apart from that of the Export window.
    pub engine: Engine,
    choices: Choices,
    /// The export in progress, or the last one until the window is closed.
    batch: Option<Batch>,
    /// Closing was asked during the export: "Stop the export?".
    confirm_close: bool,
    start_error: Option<String>,
}

impl Default for BatchWindow {
    fn default() -> Self {
        let choices = Choices {
            folder: None,
            original_size: true,
            light: false,
            codec: Codec::H265,
            quality: Quality::High,
            engine: Engine::Cpu,
            stabilization: Mode::Horizon,
            redo: false,
            left_out: HashSet::new(),
        };
        Self { open: false, engine: choices.engine, choices, batch: None, confirm_close: false, start_error: None }
    }
}

impl BatchWindow {
    pub fn is_running(&self) -> bool {
        self.batch.as_ref().is_some_and(|b| !b.is_over())
    }

    /// Opens the window, with all the videos ticked. The stabilization is taken from the player, unless it is
    /// off there; the rest stays as last chosen.
    pub fn open(&mut self, stabilization: Mode) {
        self.open = true;
        if self.is_running() {
            return;
        }
        self.batch = None;
        self.start_error = None;
        self.choices.left_out.clear();
        if stabilization != Mode::Off {
            self.choices.stabilization = stabilization;
        }
    }

    /// Draws the window. `listed` = the videos of the list, without the archived ones: those of a camera
    /// are exported.
    pub fn show<'a>(
        &mut self,
        ctx: &egui::Context,
        listed: impl Iterator<Item = &'a Entry>,
        rs: Option<&egui_wgpu::RenderState>,
        player: Option<&mut Playback>,
    ) {
        if !self.open {
            return;
        }
        let state = self.batch.as_ref().map(Batch::state);
        let running = state.as_ref().is_some_and(|s| !s.over);
        if running {
            ctx.request_repaint_after(REPAINT_EVERY);
        } else {
            self.confirm_close = false;
        }
        let videos: Vec<&Entry> = listed.filter(|e| !e.missing && is_video_name(&e.name())).collect();
        let (mut open, mut start, mut close) = (true, false, false);
        egui::Window::new(format!("{}  {}", icons::STACK, tr!("batch-title")))
            .id(egui::Id::unique("batch"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                match &state {
                    Some(s) => {
                        results(ui, s);
                        if running {
                            self.progress(ui, s);
                        }
                    }
                    None => {
                        self.settings(ui);
                        ui.add_space(4.0);
                        ui.separator();
                        to_export(ui, &videos, &mut self.choices.left_out);
                    }
                }
                if let Some(e) = &self.start_error {
                    ui.colored_label(crate::theme::colors().error, format!("{}  {e}", icons::WARNING));
                }
                ui.add_space(4.0);
                buttons_row(ui, |ui| ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if state.is_none() {
                        let export = format!("{}  {}", icons::EXPORT, tr!("export-button"));
                        let some = videos.iter().any(|v| !self.choices.left_out.contains(&v.path));
                        let button = main_button(ui, some && rs.is_some(), export);
                        start = if videos.is_empty() { button } else { button.on_disabled_hover_text(tr!("batch-choose")) }.clicked();
                    }
                    if let Some(b) = self.batch.as_ref().filter(|_| running)
                        && ui.button(format!("{}  {}", icons::X_CIRCLE, tr!("common-cancel"))).clicked()
                    {
                        b.cancel();
                    }
                    close = ui.button(tr!("common-close")).clicked();
                }));
            });
        if start && let Some(rs) = rs {
            // the graphics card is all for the export
            if let Some(player) = player {
                player.rest();
            }
            self.start(ctx, videos.iter().map(|e| e.path.clone()).collect(), rs);
        }
        if !open || close {
            if running {
                self.confirm_close = true;
            } else {
                self.open = false;
            }
        }
    }

    fn start(&mut self, ctx: &egui::Context, videos: Vec<PathBuf>, rs: &egui_wgpu::RenderState) {
        let ctx = ctx.clone();
        let wake = move || ctx.request_repaint_after(REPAINT_EVERY);
        self.choices.engine = if gpu_encoding().is_some() { self.engine } else { Engine::Cpu };
        let (device, queue) = crate::gpu::direct::for_export(rs);
        match Batch::start(videos, self.choices.clone(), device, queue, wake) {
            Ok(b) => {
                self.batch = Some(b);
                self.start_error = None;
            }
            Err(e) => self.start_error = Some(e),
        }
    }

    fn settings(&mut self, ui: &mut egui::Ui) {
        ui.label(tr!("batch-note"));
        ui.add_space(6.0);
        let c = &mut self.choices;
        egui::Grid::new("batch options").num_columns(2).spacing([12.0, 4.0]).show(ui, |ui| {
            ui.label(tr!("export-folder"));
            options_row(ui, |ui| {
                ui.selectable_value(&mut c.folder, None, tr!("batch-beside"));
                if ui.button(format!("{}  {}", icons::FOLDER_OPEN, tr!("common-choose"))).clicked()
                    && let Some(folder) = rfd::FileDialog::new().set_title(tr!("export-folder-title")).pick_folder()
                {
                    c.folder = Some(folder);
                }
                if let Some(folder) = &c.folder {
                    let path = folder.display().to_string();
                    ui.add(egui::Label::new(egui::RichText::new(&path).monospace()).truncate().show_tooltip_when_elided(false)).on_hover_text(&path);
                }
            });
            ui.end_row();

            ui.label(tr!("export-resolution"));
            ui.scope(|ui| {
                resolution_menu(ui, &mut c.original_size, vec![(true, tr!("batch-original")), (false, named_size("4K", SPHERICAL_SIZE))]);
            })
            .response
            .on_hover_text(if c.original_size { tr!("batch-original-hint") } else { tr!("batch-smaller-hint") });
            ui.end_row();
            ui.label("");
            checkbox(ui, &mut c.light, tr!("batch-light")).on_hover_text(tr!("batch-light-hint"));
            ui.end_row();

            codec_row(ui, &mut c.codec, false);
            quality_row(ui, &mut c.quality);
            speed_row(ui, &mut self.engine);
            if c.original_size && c.codec == Codec::H264 && self.engine == Engine::Gpu {
                ui.label("");
                ui.weak(tr!("batch-wide-h265"));
                ui.end_row();
            }

            ui.label(tr!("export-stabilization"));
            options_row(ui, |ui| {
                for m in [Mode::Horizon, Mode::Locked] {
                    ui.selectable_value(&mut c.stabilization, m, m.label());
                }
            });
            ui.end_row();

            ui.label("");
            checkbox(ui, &mut c.redo, tr!("batch-redo")).on_hover_text(tr!("batch-redo-hint"));
            ui.end_row();
        });
    }

    /// The bar of the video in progress, the time left for all, and the question asked when closing.
    fn progress(&mut self, ui: &mut egui::Ui, s: &State) {
        ui.add_space(4.0);
        ui.add(egui::ProgressBar::new(s.fraction() as f32).show_percentage());
        let fps = s.current.as_ref().map_or(0.0, |p| p.fps());
        let mut text = if fps > 0.0 { format!("{} fps", crate::i18n::decimal(fps, 1)) } else { tr!("export-starting") };
        if let Some(left) = s.seconds_left() {
            text += &format!(" · {}", tr!("batch-time-left", time = format_time(left)));
        }
        if s.disk_away {
            ui.colored_label(crate::theme::colors().warning, format!("{}  {}", icons::WARNING, tr!("batch-disk-away")));
        } else {
            ui.label(text);
        }
        if self.confirm_close {
            buttons_row(ui, |ui| {
                ui.colored_label(crate::theme::colors().warning, tr!("export-stop-question"));
                if ui.button(tr!("common-yes-stop")).clicked() {
                    if let Some(b) = &self.batch {
                        b.cancel();
                    }
                    self.confirm_close = false;
                }
                if ui.button(tr!("common-no")).clicked() {
                    self.confirm_close = false;
                }
            });
        }
    }
}

/// The videos of the list, each with its tick.
fn to_export(ui: &mut egui::Ui, videos: &[&Entry], left_out: &mut HashSet<PathBuf>) {
    if videos.is_empty() {
        ui.colored_label(crate::theme::colors().warning, tr!("batch-empty"));
    } else {
        ui.horizontal(|ui| {
            let chosen: Vec<_> = videos.iter().filter(|v| !left_out.contains(&v.path)).collect();
            let seconds = chosen.iter().filter_map(|v| v.duration).sum();
            ui.strong(tr!("batch-videos", chosen = chosen.len(), count = videos.len(), time = format_time(seconds)))
                .on_hover_text(tr!("batch-videos-hint"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button(tr!("export-ranges-none")).clicked() {
                    left_out.extend(videos.iter().map(|v| v.path.clone()));
                }
                if ui.small_button(tr!("export-ranges-all")).clicked() {
                    left_out.clear();
                }
            });
        });
    }
    list(ui, videos.len(), |ui, i| {
        let path = &videos[i].path;
        let mut export = !left_out.contains(path);
        if checkbox(ui, &mut export, egui::RichText::new(videos[i].name()).monospace()).changed() {
            if export {
                left_out.remove(path);
            } else {
                left_out.insert(path.clone());
            }
        }
        ui.weak(videos[i].duration.map(format_time).unwrap_or_default());
    });
}

/// How many are ready and how many failed, then each one; at the end the failed ones come first.
fn results(ui: &mut egui::Ui, s: &State) {
    let c = crate::theme::colors();
    let is_failed = |s: &Status| matches!(s, Status::Failed(_));
    let ready = s.count(|s| matches!(s, Status::Done { .. } | Status::AlreadyThere));
    ui.horizontal(|ui| {
        ui.strong(tr!("batch-ready", ready = ready, count = s.items.len()));
        let failed = s.count(is_failed);
        if failed > 0 {
            ui.colored_label(c.error, tr!("batch-failed", count = failed));
        }
        if s.over && s.count(|s| *s == Status::Waiting) > 0 {
            ui.colored_label(c.warning, tr!("export-cancelled"));
        }
    });
    let mut items: Vec<_> = s.items.iter().collect();
    if s.over {
        items.sort_by_key(|i| !is_failed(&i.status));
    }
    list(ui, items.len(), |ui, i| {
        let (icon, color) = match &items[i].status {
            Status::Waiting => (icons::CLOCK, ui.visuals().weak_text_color()),
            Status::Running => (icons::PLAY, ui.visuals().text_color()),
            Status::Done { .. } | Status::AlreadyThere => (icons::CHECK_CIRCLE, c.ok),
            Status::Failed(_) => (icons::WARNING, c.error),
        };
        ui.colored_label(color, icon);
        ui.monospace(items[i].video.file_name().map(|n| n.to_string_lossy()).unwrap_or_default());
        match &items[i].status {
            Status::Waiting => {}
            Status::Running => {
                ui.label(format!("{:.0}%", s.fraction() * 100.0));
            }
            Status::Done { bytes, stabilized } => {
                ui.weak(format_size(*bytes));
                if !stabilized {
                    ui.colored_label(c.warning, tr!("batch-not-stabilized"));
                }
            }
            Status::AlreadyThere => {
                ui.weak(tr!("batch-already-there"));
            }
            Status::Failed(e) => {
                ui.add(egui::Label::new(egui::RichText::new(e).color(c.error)).truncate().show_tooltip_when_elided(false)).on_hover_text(e);
            }
        }
    });
}

/// Rows of the same height, only those in sight drawn.
fn list(ui: &mut egui::Ui, rows: usize, mut row: impl FnMut(&mut egui::Ui, usize)) {
    let height = ui.spacing().interact_size.y;
    egui::ScrollArea::vertical().max_height(LIST_HEIGHT).auto_shrink([false, true]).show_rows(ui, height, rows, |ui, seen| {
        for i in seen {
            ui.horizontal(|ui| row(ui, i));
        }
    });
}
