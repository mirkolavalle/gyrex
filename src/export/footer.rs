//! Lower part of the Export window: the progress of the export, how the last one ended, and
//! the buttons.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::SETTINGS_WIDTH;
use super::job::{Outcome, Progress, State};
use super::pipeline::Slower;
use super::window::ExportWindow;
use crate::app::widgets::{buttons_row, main_button};
use crate::media::hwdecode::DecodeOn;
use crate::media::library::format_size;
use crate::playback::format_time;
use crate::tr;

/// Rows of the part above the buttons (progress bar, text, confirmation or a notice of two lines).
const FOOTER_ROWS: f32 = 4.0;

/// The buttons at the bottom: which one was pressed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pressed {
    Export,
    Close,
}

impl ExportWindow {
    /// Fixed-height part above the buttons: the progress while exporting, otherwise the
    /// outcome of the last export (the height never changes: the window is resizable and
    /// would grow at every frame if the content overflowed).
    pub(super) fn footer(&mut self, ui: &mut egui::Ui) {
        let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let size = egui::vec2(SETTINGS_WIDTH, FOOTER_ROWS * row);
        ui.allocate_ui(size, |ui| {
            ui.set_min_size(size);
            if self.is_running() {
                self.export_progress(ui);
            } else {
                self.export_result(ui);
            }
        });
    }

    /// Progress bar, frames and time left, Cancel, and the question asked when closing.
    fn export_progress(&mut self, ui: &mut egui::Ui) {
        let Some(e) = &self.exporter else { return };
        let p = e.progress();
        let fraction = if p.frames_total > 0 { (p.frames_done as f32 / p.frames_total as f32).min(1.0) } else { 0.0 };
        ui.add(egui::ProgressBar::new(fraction).show_percentage());
        buttons_row(ui, |ui| {
            ui.add(egui::Label::new(progress_text(&p)).truncate());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(format!("{}  {}", icons::X_CIRCLE, tr!("common-cancel"))).clicked() {
                    e.cancel();
                }
            });
        });
        if self.confirm_close {
            self.stop_question(ui);
        } else if let Some(slower) = p.slower {
            let text = format!("{}  {}", icons::WARNING, slower_text(slower));
            ui.add(egui::Label::new(egui::RichText::new(text).color(crate::theme::colors().warning)).wrap());
        }
    }

    /// "Stop the export?": yes also closes the window.
    fn stop_question(&mut self, ui: &mut egui::Ui) {
        buttons_row(ui, |ui| {
            ui.colored_label(crate::theme::colors().warning, tr!("export-stop-question"));
            let stop = ui.button(tr!("common-yes-stop")).clicked();
            if ui.button(tr!("common-no")).clicked() {
                self.confirm_close = false;
            }
            if stop {
                // dropping the exporter cancels it and waits for the thread
                self.exporter = None;
                self.confirm_close = false;
                self.open = false;
            }
        });
    }

    /// How the last export ended, or why it did not start.
    fn export_result(&self, ui: &mut egui::Ui) {
        if let Some(e) = &self.start_error {
            ui.colored_label(crate::theme::colors().error, format!("{}  {e}", icons::WARNING));
        }
        match &self.last_outcome {
            Some(Outcome::Completed { bytes, elapsed }) => {
                let (size, time) = (format_size(*bytes), format_time(elapsed.as_secs_f64()));
                let files = &self.last_done.0;
                let Some(first) = files.first() else { return };
                // several: their folder
                let (done, target, open) = if files.len() > 1 {
                    let done = tr!("export-done-files", count = files.len(), size = size, time = time);
                    (done, first.parent().unwrap_or(first), format!("{}  {}", icons::FOLDER_OPEN, tr!("export-open-folder")))
                } else {
                    let name = first.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let done = tr!("export-done", name = name, size = size, time = time);
                    (done, first.as_path(), format!("{}  {}", icons::PLAY, tr!("export-open")))
                };
                let text = egui::RichText::new(format!("{}  {done}", icons::CHECK_CIRCLE)).color(crate::theme::colors().ok);
                ui.add(egui::Label::new(text).truncate());
                if buttons_row(ui, |ui| ui.button(open)).inner.clicked() {
                    crate::system::open(target);
                }
            }
            Some(Outcome::Cancelled) => {
                ui.colored_label(crate::theme::colors().warning, format!("{}  {}", icons::WARNING, tr!("export-cancelled")));
            }
            Some(Outcome::Failed(e)) => {
                let text = format!("{}  {}", icons::WARNING, tr!("export-failed", error = e.as_str()));
                ui.add(egui::Label::new(egui::RichText::new(text).color(crate::theme::colors().error)).wrap());
            }
            None => {}
        }
        let (done, asked) = (&self.last_done.0, self.last_done.1);
        if matches!(self.last_outcome, Some(Outcome::Cancelled | Outcome::Failed(_))) && !done.is_empty() {
            ui.label(tr!("export-finished-before", done = done.len(), count = asked));
        }
    }

    /// Export and Close; `ready` if there is a graphics card to draw with.
    pub(super) fn buttons(&self, ui: &mut egui::Ui, ready: bool) -> Option<Pressed> {
        let running = self.is_running();
        let ready = ready && !self.files().is_empty();
        let mut pressed = None;
        buttons_row(ui, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let export = format!("{}  {}", icons::EXPORT, tr!("export-button"));
                let why_not = if running { tr!("export-in-progress") } else { tr!("export-choose-range") };
                if main_button(ui, ready && !running, export).on_disabled_hover_text(why_not).clicked() {
                    pressed = Some(Pressed::Export);
                }
                if ui.button(tr!("common-close")).clicked() {
                    pressed = Some(Pressed::Close);
                }
            });
        });
        pressed
    }
}

fn slower_text(slower: Slower) -> String {
    match slower {
        Slower::Memory => tr!("export-slower-memory"),
        Slower::OtherCard => match DecodeOn::Other.name() {
            Some(other) => tr!("export-slower-other", other = other),
            None => tr!("export-slower-cpu"),
        },
        Slower::Cpu => tr!("export-slower-cpu"),
    }
}

fn progress_text(p: &Progress) -> String {
    let text = file_progress_text(p);
    if p.spans > 1 { format!("{} · {text}", tr!("export-range-of", number = p.span.max(1), count = p.spans)) } else { text }
}

fn file_progress_text(p: &Progress) -> String {
    match p.state {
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
    }
}
