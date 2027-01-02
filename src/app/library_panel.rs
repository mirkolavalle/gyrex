//! The list of the videos being worked on, on the left of the window: files from any folder.

use std::path::Path;

use eframe::egui;
use egui_phosphor::regular as icons;

use super::list_order::{drag_row, dragged, sort_button};
use super::widgets::{library_row, library_row_height, menu_entries, menu_inset, panel_buttons};
use super::{Asked, Gyrex};
use crate::media::library::Entry;
use crate::reframe;
use crate::{theme, tr};

/// Around the titles of the two lists.
const TITLE_MARGIN: egui::Margin = egui::Margin::symmetric(8, 5);
/// Side of the icon for the information on a video, in the corner of its row.
const INFO_SIDE: f32 = 24.0;

impl Gyrex {
    /// Beside the video only: added after the bottom panels, so the timeline takes the whole width.
    /// `hovering`: files are being dragged over the window. `locked`: an export is running, and
    /// the open video has to stay.
    pub(super) fn library_panel(&mut self, ui: &mut egui::Ui, hovering: bool, locked: bool, asked: &mut Asked) {
        let Some(library) = &mut self.library else { return };
        let opened = self.video.as_ref().map(|v| v.path.as_path());
        let reveal = library.reveal.take();
        let library = &*library;
        let archive_open = &mut self.archive_open;
        let colors = theme::colors().rows;
        // no margin: the rows reach the edges of the panel
        let frame = egui::Frame::new().fill(ui.visuals().panel_fill);
        let panel = egui::Panel::left("library").frame(frame).resizable(true).default_size(320.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let rows = |ui: &mut egui::Ui, archived: bool, asked: &mut Asked| {
                ui.painter().rect_filled(ui.available_rect_before_wrap(), 0.0, colors[0]);
                let dragged = dragged(ui.ctx());
                egui::ScrollArea::vertical().id_salt(archived).auto_shrink(false).show(ui, |ui| {
                    ui.reset_style();
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let (mut rects, mut from) = (Vec::new(), None);
                    for (i, entry) in library.part(archived).enumerate() {
                        let selected = opened == Some(entry.path.as_path());
                        let background = ui.painter().add(egui::Shape::Noop);
                        let r = row(ui, entry, selected, !(locked && selected), asked);
                        ui.painter().set(background, egui::epaint::RectShape::filled(r.rect, 0.0, colors[i % 2]));
                        if reveal.as_ref() == Some(&entry.path) {
                            r.scroll_to_me(None);
                        }
                        if dragged.as_ref() == Some(&entry.path) {
                            from = Some(i);
                        }
                        rects.push(r.rect);
                    }
                    if let (Some(path), Some(from)) = (dragged, from) {
                        asked.moved = drag_row(ui, &rects, from).map(|to| (path, to)).or(asked.moved.take());
                    }
                });
            };
            let selected = opened.and_then(|p| library.index_of(p)).map(|i| &library.entries[i]);
            let count = library.part(false).count();
            egui::Frame::new().inner_margin(TITLE_MARGIN).show(ui, |ui| ui.horizontal(|ui| {
                ui.reset_style();
                ui.strong(tr!("app-library-title", count = count));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| panel_buttons(ui, |ui| {
                    ui.add_enabled_ui(!locked && count > 0, |ui| empty_button(ui, asked));
                    let remove = ui.add_enabled(selected.is_some() && !locked, egui::Button::new(icons::TRASH));
                    if remove.on_hover_text(tr!("library-remove-hint")).clicked() {
                        asked.remove = selected.map(|e| e.path.clone());
                    }
                    let (icon, _, hint) = archive_label(selected.is_some_and(|e| e.archived));
                    if ui.add_enabled(selected.is_some(), egui::Button::new(icon)).on_hover_text(hint).clicked() {
                        asked.archive = selected.map(|e| (e.path.clone(), !e.archived));
                    }
                    ui.add_enabled_ui(library.entries.len() > 1, |ui| sort_button(ui, library.sorting(), asked));
                }));
            }));
            let archived = library.part(true).count();
            if archived > 0 {
                archive(ui, archive_open, archived, |ui| rows(ui, true, asked));
            }
            let list = ui.available_rect_before_wrap();
            rows(ui, false, asked);
            if count == 0 {
                empty_note(ui, list);
            }
            list
        });
        if hovering {
            drop_hint(ui, panel.response.rect);
        }
        self.copies_notice(ui, panel.inner);
    }
}

/// The archive, at the bottom of the panel: a title that opens and closes it, and its rows.
fn archive(ui: &mut egui::Ui, open: &mut bool, count: usize, rows: impl FnOnce(&mut egui::Ui)) {
    let title = |ui: &mut egui::Ui, open: &mut bool| {
        let caret = if *open { icons::CARET_DOWN } else { icons::CARET_RIGHT };
        let text = egui::RichText::new(format!("{caret}  {}", tr!("library-archived", count = count))).strong();
        let button = egui::Button::new(text).frame(false).min_size(egui::vec2(ui.available_width() - TITLE_MARGIN.sum().x, 20.0));
        egui::Frame::new().inner_margin(TITLE_MARGIN).show(ui, |ui| {
            if ui.add(button.right_text("")).clicked() {
                *open = !*open;
            }
        });
    };
    // each with its own height
    if *open {
        egui::Panel::bottom("archive").frame(egui::Frame::NONE).resizable(true).default_size(230.0).show(ui, |ui| {
            title(ui, open);
            rows(ui);
        });
    } else {
        egui::Panel::bottom("archive closed").frame(egui::Frame::NONE).resizable(false).show(ui, |ui| title(ui, open));
    }
}

/// Icon, name and explanation of the command that archives a video or brings it back.
fn archive_label(archived: bool) -> (&'static str, String, String) {
    if archived {
        (icons::TRAY_ARROW_UP, tr!("library-bring-back"), tr!("library-bring-back-hint"))
    } else {
        (icons::ARCHIVE, tr!("library-archive"), tr!("library-archive-hint"))
    }
}

/// A video of the list: a click opens it, or shows its information if it is on the icon that appears
/// under the mouse; dragging moves it, the right button has the menu to archive it or take it off.
fn row(ui: &mut egui::Ui, entry: &Entry, selected: bool, removable: bool, asked: &mut Asked) -> egui::Response {
    // the texts leave room for the icon only when it is there
    let place = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(ui.available_width(), library_row_height()));
    let with_icon = ui.rect_contains_pointer(place);
    let r = library_row(ui, entry, selected, None, if with_icon { INFO_SIDE } else { 0.0 }, 0.0).interact(egui::Sense::drag());
    // part of the row, not a button over it: the row stays lit, and can be dragged from there too
    let icon = egui::Rect::from_min_size(r.rect.right_top() + egui::vec2(-INFO_SIDE - 2.0, 2.0), egui::Vec2::splat(INFO_SIDE));
    let on_icon = with_icon && ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| icon.contains(p));
    if with_icon && r.hovered() {
        info_icon(ui, icon, selected, on_icon);
    }
    let r = r.on_hover_text(if on_icon { tr!("video-info") } else { entry.path.display().to_string() });
    r.dnd_set_drag_payload(entry.path.clone());
    if r.clicked() && on_icon {
        asked.info = Some((entry.path.clone(), r.rect));
    } else if r.clicked() && !selected {
        asked.open = Some(entry.path.clone());
    }
    r.context_menu(|ui| {
        menu_entries(ui);
        if entry.missing && ui.button(format!("{}  {}", icons::MAGNIFYING_GLASS, tr!("library-find"))).clicked() {
            asked.find = Some(entry.path.clone());
        }
        if ui.button(format!("{}  {}", icons::INFO, tr!("video-info"))).clicked() {
            asked.info = Some((entry.path.clone(), r.rect));
        }
        let (icon, name, _) = archive_label(entry.archived);
        if ui.button(format!("{icon}  {name}")).clicked() {
            asked.archive = Some((entry.path.clone(), !entry.archived));
        }
        let button = egui::Button::new(format!("{}  {}", icons::TRASH, tr!("library-remove")));
        if ui.add_enabled(removable, button).clicked() {
            asked.remove = Some(entry.path.clone());
        }
    });
    r
}

/// `lit`: the mouse is on it.
fn info_icon(ui: &egui::Ui, rect: egui::Rect, selected: bool, lit: bool) {
    let colors = theme::colors();
    let color = match (selected, lit) {
        (true, _) => colors.on_accent_strong,
        (false, true) => colors.strong,
        (false, false) => ui.visuals().weak_text_color(),
    };
    let size = if lit { 19.0 } else { 17.0 };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icons::INFO, egui::FontId::proportional(size), color);
}

/// Empties the list; it asks for confirmation in a small menu.
fn empty_button(ui: &mut egui::Ui, asked: &mut Asked) {
    let menu = ui.menu_button(icons::BROOM, |ui| {
        menu_entries(ui);
        menu_inset(ui, |ui| ui.weak(tr!("library-empty-note")));
        if ui.button(tr!("library-empty-yes")).clicked() {
            asked.empty_list = true;
            ui.close();
        }
    });
    menu.response.on_hover_text(tr!("library-empty"));
}

/// In the middle of the list when there are no videos in it: how to add some.
fn empty_note(ui: &egui::Ui, rect: egui::Rect) {
    let (font, color) = (egui::FontId::proportional(13.0), ui.visuals().weak_text_color());
    let mut job = egui::text::LayoutJob::simple(tr!("library-nothing"), font, color, rect.width() - 48.0);
    job.halign = egui::Align::Center;
    let text = ui.painter().layout_job(job);
    let top = rect.center() - egui::vec2(0.0, text.size().y / 2.0);
    ui.painter().with_clip_rect(rect).galley(top, text, color);
}

/// Over the list, while files are dragged onto the window.
fn drop_hint(ui: &egui::Ui, rect: egui::Rect) {
    let accent = ui.visuals().selection.bg_fill;
    let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::unique("drop on the list")));
    let rect = rect.shrink(4.0);
    painter.rect_filled(rect, 8.0, ui.visuals().panel_fill.gamma_multiply(0.85));
    painter.rect(rect, 8.0, accent.gamma_multiply(0.16), egui::Stroke::new(2.0, accent), egui::StrokeKind::Inside);
    let color = ui.visuals().strong_text_color();
    painter.text(rect.center(), egui::Align2::CENTER_CENTER, tr!("library-drop"), egui::FontId::proportional(16.0), color);
}

impl Gyrex {
    /// Takes a video off the list; if it is the open one, it is closed (its edits are saved).
    pub(super) fn remove_from_list(&mut self, path: &Path) {
        if self.video.as_ref().is_some_and(|v| v.path == path) {
            self.close_video();
        }
        if let Some(library) = &mut self.library {
            library.remove(path);
        }
    }

    /// Asks where a missing video is now; its keyframes and color adjustments follow it.
    pub(super) fn find_missing(&mut self, old: &Path) {
        let name = old.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut dialog = rfd::FileDialog::new()
            .set_title(tr!("library-find-title", name = name))
            .add_filter(tr!("app-video-filter"), &["insv", "mp4"]);
        if let Some(folder) = old.parent().filter(|f| f.is_dir()) {
            dialog = dialog.set_directory(folder);
        }
        let (Some(new), Some(library)) = (dialog.pick_file(), &mut self.library) else { return };
        self.error = match library.relocate(old, &new) {
            Ok(moved) => {
                for (old, new) in &moved {
                    // moved while it was open: what is changed from now on belongs to the new file
                    if let Some(v) = self.video.as_mut().filter(|v| v.path == *old) {
                        v.path = new.clone();
                    }
                    reframe::follow_rename(old, new);
                }
                None
            }
            Err(e) => Some(e),
        };
    }

    /// The archive stays, and the video being played too if it is there.
    pub(super) fn empty_list(&mut self) {
        let Some(library) = &mut self.library else { return };
        library.empty();
        if self.video.as_ref().is_some_and(|v| library.index_of(&v.path).is_none()) {
            self.close_video();
        }
    }
}
