//! The videos of the current folder, on the left of the window.

use eframe::egui;

use super::widgets::library_row;
use super::{Asked, Gyrex};
use crate::tr;

impl Gyrex {
    /// Beside the video only: added after the bottom panels, so the timeline takes the whole width.
    pub(super) fn library_panel(&self, ui: &mut egui::Ui, asked: &mut Asked) {
        let Some(library) = &self.library else { return };
        let opened = self.video.as_ref().map(|v| v.path.as_path());
        egui::Panel::left("library").resizable(true).default_size(320.0).show(ui, |ui| {
            let folder = library.folder.file_name().unwrap_or_default().to_string_lossy();
            ui.strong(tr!("app-library-title", folder = folder.as_ref(), count = library.entries.len()))
                .on_hover_text(library.folder.display().to_string());
            ui.separator();
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for entry in &library.entries {
                    let selected = opened == Some(entry.path.as_path());
                    let r = library_row(ui, entry, selected, None, 0.0).on_hover_text(entry.name());
                    if r.clicked() && !selected {
                        asked.open = Some(entry.path.clone());
                    }
                }
            });
        });
    }
}
