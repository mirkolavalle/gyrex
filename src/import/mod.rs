//! Import from the camera (USB) or the microSD: finding the source and the File → Import… window.
//! Source, destination, choice of the videos, a small 360 preview and the copy (see `copier`).

pub(crate) mod copier;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui_wgpu;
use egui_phosphor::regular as icons;

use copier::{Copier, Outcome};
use crate::media::library::{self, Library, Order};
use crate::playback::{Playback, format_time};
use crate::insta360::seam::{SECTORS, Shift};
use crate::settings::Settings;
use crate::insta360::stabilization::Mode;
use crate::gpu::view360::{self, Slot, View};
use crate::app::widgets::{buttons_row, checkbox, dropdown, library_row, main_button};
use crate::tr;

/// Size of the 360 preview, to the right of the list.
const PREVIEW_WIDTH: f32 = 480.0;
const PREVIEW_HEIGHT: f32 = 270.0;

/// Folder of the videos on the X2's card, from its root.
const CAMERA_FOLDER: [&str; 2] = ["DCIM", "Camera01"];

/// How often to look again for a camera or microSD while the window is open.
const SCAN_INTERVAL: Duration = Duration::from_secs(2);

/// Mounted cards that contain `DCIM/Camera01`, as paths to that folder.
/// Looks under `/media/$USER` (Ubuntu, Debian) and `/run/media/$USER` (Fedora, Arch…).
pub fn find_sources() -> Vec<PathBuf> {
    let Some(user) = std::env::var_os("USER") else { return Vec::new() };
    let mut found = Vec::new();
    for base in [Path::new("/media"), Path::new("/run/media")] {
        let Ok(mounts) = std::fs::read_dir(base.join(&user)) else { continue };
        for mount in mounts.filter_map(Result::ok) {
            let folder = CAMERA_FOLDER.iter().fold(mount.path(), |p, part| p.join(part));
            if folder.is_dir() {
                found.push(folder);
            }
        }
    }
    found.sort();
    found
}

/// The folder with the videos, starting from one chosen by hand: if it is the root of the
/// card (or `DCIM`), goes down to `DCIM/Camera01`; otherwise the folder itself.
pub fn camera_folder(chosen: &Path) -> PathBuf {
    let from_root = CAMERA_FOLDER.iter().fold(chosen.to_path_buf(), |p, part| p.join(part));
    let from_dcim = chosen.join(CAMERA_FOLDER[1]);
    [from_root, from_dcim].into_iter().find(|p| p.is_dir()).unwrap_or_else(|| chosen.to_path_buf())
}

/// The video is already in the destination: all its files (two for a 5.7K pair)
/// with the same names and sizes (a different size, e.g. an interrupted copy, does not count).
fn is_imported(entry: &library::Entry, destination: &Path) -> bool {
    entry.files.iter().all(|(path, bytes)| copier::already_there(path, *bytes, destination))
}

/// Space left free in the destination beyond the videos, to be safe.
const SPACE_MARGIN: u64 = 256 * 1024 * 1024;

/// State of the File → Import… window.
#[derive(Default)]
pub struct ImportWindow {
    pub open: bool,
    /// Cards found by the last search.
    detected: Vec<PathBuf>,
    last_scan: Option<Instant>,
    /// Source in use (a detected card or the one chosen by hand).
    source: Option<PathBuf>,
    /// Videos of the source (with thumbnails and durations arriving in the background),
    /// for the source they were read from.
    list: Option<(PathBuf, Result<Library, String>)>,
    /// Videos of the list already in the destination, for the destination they were checked against.
    imported: HashSet<PathBuf>,
    imported_for: Option<PathBuf>,
    /// Videos chosen for importing.
    selected: HashSet<PathBuf>,
    /// Leave out the small copies of the camera. Not kept: every time the window opens they are
    /// included again.
    without_small: bool,
    /// Do not check the copies by reading the source again. Not kept either.
    without_check: bool,
    /// Video being watched in the preview.
    preview: Option<Preview>,
    /// Why the last preview could not be opened.
    preview_error: Option<String>,
    /// A video to open in the preview (asked by the list, opened in `show`).
    preview_request: Option<PathBuf>,
    /// Copy in progress.
    copier: Option<Copier>,
    /// The Import button was clicked (the copy starts in `show`).
    copy_request: bool,
    /// How the last copy went, and how long it took.
    last_copy: Option<(Outcome, Duration)>,
    /// Why the copy could not start (e.g. not enough space).
    copy_error: Option<String>,
    /// The window was closed during the copy: asking whether to stop it.
    confirm_close: bool,
    /// "Show in the list" was clicked.
    show_request: bool,
    /// Where the videos of the last copy are, or would be if it had not been stopped.
    copies: Vec<PathBuf>,
}

/// What the main window should do after `ImportWindow::show`.
#[derive(Default)]
pub struct Events {
    /// A preview has just started: the main player should pause.
    pub preview_started: bool,
    /// Add these videos (those just imported) to the list of the main window.
    pub show: Vec<PathBuf>,
}

/// The small 360 player of the window (in the `Preview` view, light mode).
struct Preview {
    playback: Playback,
    view: View,
    /// Value of the progress slider while it is being dragged.
    dragging: Option<f64>,
}

/// What the player of the main window needs to know about the preview.
pub struct PlayerState {
    /// Volume already including mute.
    pub volume: f32,
    pub stabilization: Mode,
}

impl ImportWindow {
    pub fn is_copying(&self) -> bool {
        self.copier.as_ref().is_some_and(|c| c.progress().outcome.is_none())
    }

    /// Shows the window; source chosen by hand and destination are read from and written to `settings`.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        rs: &egui_wgpu::RenderState,
        settings: &mut Settings,
        player: &PlayerState,
    ) -> Events {
        let mut events = Events::default();
        if !self.open {
            return events;
        }
        // end of the copy: note the outcome and check again what is already imported
        if let Some(c) = &self.copier
            && let Some(outcome) = c.progress().outcome
        {
            self.last_copy = Some((outcome, c.progress().started.elapsed()));
            self.copier = None;
            self.confirm_close = false;
            self.imported_for = None;
        }
        if self.last_scan.is_none_or(|t| t.elapsed() >= SCAN_INTERVAL) {
            self.detected = find_sources();
            self.last_scan = Some(Instant::now());
        }
        ctx.request_repaint_after(SCAN_INTERVAL);

        // possible sources: the cards found, then the one chosen by hand (if it still exists)
        let mut sources = self.detected.clone();
        if let Some(manual) = settings.import_source.as_ref().filter(|p| p.is_dir())
            && !sources.contains(manual)
        {
            sources.push(manual.clone());
        }
        // keep the current source while it is available; otherwise the first one
        if self.source.as_ref().is_none_or(|s| !sources.contains(s)) {
            self.source = sources.first().cloned();
        }
        self.refresh(ctx, settings.import_destination.as_deref());

        events.preview_started = self.open_requested_preview(ctx, rs);
        if std::mem::take(&mut self.copy_request)
            && let Some(destination) = settings.import_destination.clone()
        {
            self.start_copy(ctx, rs, &destination);
        }
        if std::mem::take(&mut self.show_request) {
            events.show = self.copies.iter().filter(|p| p.is_file()).cloned().collect();
        }
        let copying = self.copier.is_some();
        if let Some(p) = &mut self.preview {
            p.playback.update(rs, player.volume);
            if p.playback.is_playing() {
                ctx.request_repaint();
            }
        }

        let mut open = true;
        let center = ctx.content_rect().center();
        egui::Window::new(format!("{}  {}", icons::DOWNLOAD_SIMPLE, tr!("import-title")))
            .id(egui::Id::unique("import"))
            .open(&mut open)
            .collapsible(false)
            .resizable(true)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(center)
            .default_size([1080.0, 680.0])
            .min_width(860.0)
            .show(ctx, |ui| {
                ui.add_enabled_ui(!copying, |ui| self.header(ui, settings, &sources));
                ui.separator();
                ui.horizontal_top(|ui| {
                    // what sits between list and preview: the separator and the spacing on both
                    // sides; the total must not exceed the window, or the window grows every frame
                    let spacing = ui.spacing().item_spacing.x;
                    let between = 2.0 * spacing + 6.0 + 2.0;
                    let list_width = (ui.available_width() - PREVIEW_WIDTH - between).max(340.0);
                    let height = ui.available_height();
                    ui.allocate_ui_with_layout(
                        egui::vec2(list_width, height),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            ui.set_width(list_width);
                            self.video_list(ui, settings.import_destination.as_deref());
                        },
                    );
                    ui.separator();
                    ui.vertical(|ui| {
                        ui.set_min_width(PREVIEW_WIDTH);
                        ui.set_max_width(PREVIEW_WIDTH);
                        self.preview_panel(ui, rs, player.stabilization);
                    });
                });
            });
        if !open {
            if copying {
                self.confirm_close = true;
            } else {
                self.open = false;
            }
        }
        if !self.open {
            // next time: search again right away and read the card again
            // (dropping a copier would stop the copy: here there is none left)
            self.close_preview(rs);
            *self = Self::default();
        }
        events
    }

    /// Starts copying the selected videos, oldest first, after checking the free space.
    fn start_copy(&mut self, ctx: &egui::Context, rs: &egui_wgpu::RenderState, destination: &Path) {
        self.copy_error = None;
        self.last_copy = None;
        if self.source.as_deref() == Some(destination) {
            self.copy_error = Some(tr!("import-same-folder"));
            return;
        }
        let selected: Vec<&library::Entry> = self.entries().iter().filter(|e| self.selected.contains(&e.path)).collect();
        let copies = selected.iter().map(|e| destination.join(e.name())).collect();
        let videos: Vec<Vec<(PathBuf, u64)>> = selected.iter().map(|e| e.to_import(!self.without_small)).collect();
        self.copies = copies;
        let needed: u64 = videos
            .iter()
            .flatten()
            .filter(|(p, b)| !copier::already_there(p, *b, destination))
            .map(|(_, b)| b)
            .sum();
        match copier::free_space(destination) {
            Ok(free) if free < needed + SPACE_MARGIN => {
                self.copy_error = Some(tr!(
                    "import-no-space",
                    needed = library::format_size(needed),
                    free = library::format_size(free)
                ));
                return;
            }
            Ok(_) => {}
            Err(e) => {
                self.copy_error = Some(e);
                return;
            }
        }
        // reading the card for two things at once would slow the copy down
        self.close_preview(rs);
        let ctx = ctx.clone();
        match Copier::start(videos, destination, !self.without_check, move || ctx.request_repaint()) {
            Ok(c) => self.copier = Some(c),
            Err(e) => self.copy_error = Some(e),
        }
    }

    /// Opens in the preview the video asked by the list, if any; `true` if it started.
    fn open_requested_preview(&mut self, ctx: &egui::Context, rs: &egui_wgpu::RenderState) -> bool {
        let Some(path) = self.preview_request.take() else { return false };
        if self.preview.as_ref().is_some_and(|p| p.playback.path == path) {
            return false;
        }
        // first close the previous one (its audio and threads stop)
        self.preview = None;
        match Playback::open(&path, Slot::Preview, ctx, rs) {
            Ok(playback) => {
                let view = View { dynamic_seam: false, ..Default::default() };
                self.preview = Some(Preview { playback, view, dragging: None });
                self.preview_error = None;
                true
            }
            Err(e) => {
                self.preview_error = Some(e);
                false
            }
        }
    }

    fn close_preview(&mut self, rs: &egui_wgpu::RenderState) {
        if self.preview.take().is_some() {
            view360::release(rs, Slot::Preview);
        }
    }

    /// The preview: 360 view, play/pause and progress bar; a hint while there is none.
    fn preview_panel(&mut self, ui: &mut egui::Ui, rs: &egui_wgpu::RenderState, stabilization: Mode) {
        let size = egui::vec2(PREVIEW_WIDTH, PREVIEW_HEIGHT);
        let Some(p) = &mut self.preview else {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect_filled(rect, 6.0, crate::theme::colors().deep);
            let (icon, text) = match &self.preview_error {
                Some(e) => (icons::WARNING, tr!("import-preview-unavailable", error = e.as_str())),
                None => (icons::EYE, tr!("import-preview-placeholder")),
            };
            hint(ui, rect, icon, text);
            return;
        };

        let mut close = false;
        ui.horizontal(|ui| {
            let name = p.playback.path.file_name().unwrap_or_default().to_string_lossy();
            ui.strong(name);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let r = ui
                    .add(egui::Button::new(egui::RichText::new(icons::X).size(15.0)).frame(false))
                    .on_hover_text(tr!("import-preview-close"));
                close = r.clicked();
            });
        });

        let correction = p.playback.correction(stabilization, false);
        let response = ui
            .allocate_ui(size, |ui| {
                view360::show(ui, Slot::Preview, &mut p.view, None, correction, [Shift::default(); SECTORS], false)
            })
            .inner;
        let mut toggle = response.double_clicked();

        let mut seek_to = None;
        let mut scrub_to = None;
        ui.horizontal(|ui| {
            let icon = if p.playback.is_playing() { icons::PAUSE } else { icons::PLAY };
            if ui.add_sized([32.0, 22.0], egui::Button::new(egui::RichText::new(icon).size(15.0))).clicked() {
                toggle = true;
            }
            let duration = p.playback.duration.unwrap_or(0.0);
            let shown = p.dragging.unwrap_or(p.playback.position);
            if duration > 0.0 {
                ui.spacing_mut().slider_width = (ui.available_width() - 110.0).max(60.0);
                let mut value = shown;
                let r = ui.add(egui::Slider::new(&mut value, 0.0..=duration).show_value(false).trailing_fill(true));
                if r.dragged() {
                    p.dragging = Some(value);
                    if r.changed() {
                        scrub_to = Some(value);
                    }
                }
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    seek_to = Some(value);
                    p.dragging = None;
                }
            }
            ui.monospace(format!("{} / {}", format_time(shown), format_time(duration)));
        });
        ui.weak(tr!("common-view-drag-hint"));

        let ctx = ui.ctx().clone();
        if let Some(t) = scrub_to {
            p.playback.scrub(t);
        }
        if let Some(t) = seek_to
            && let Err(e) = p.playback.seek(t, &ctx, rs)
        {
            self.preview_error = Some(e);
        }
        if toggle {
            if p.playback.finished {
                // at the end: start again from the beginning
                let _ = p.playback.seek(0.0, &ctx, rs);
                p.playback.resume();
            } else if p.playback.paused {
                p.playback.resume();
            } else {
                p.playback.pause();
            }
        }
        if close {
            self.close_preview(rs);
        }
    }

    /// Reads the list again if the source changed; checks again what is already imported
    /// if the destination changed. In both cases the selection goes back to the new videos.
    fn refresh(&mut self, ctx: &egui::Context, destination: Option<&Path>) {
        let mut changed = false;
        if self.list.as_ref().map(|(p, _)| p) != self.source.as_ref() {
            self.list = self.source.as_ref().map(|source| {
                let ctx = ctx.clone();
                (source.clone(), Library::read(source, Order::NewestFirst, move || ctx.request_repaint()))
            });
            changed = true;
        }
        if changed || self.imported_for.as_deref() != destination {
            self.imported_for = destination.map(Path::to_path_buf);
            self.imported = match (&self.list, destination) {
                (Some((_, Ok(list))), Some(d)) => {
                    list.entries.iter().filter(|e| is_imported(e, d)).map(|e| e.path.clone()).collect()
                }
                _ => HashSet::new(),
            };
            self.select_new();
        }
        if let Some((_, Ok(list))) = &mut self.list {
            list.update(ctx);
        }
    }

    fn entries(&self) -> &[library::Entry] {
        match &self.list {
            Some((_, Ok(list))) => &list.entries,
            _ => &[],
        }
    }

    fn select_new(&mut self) {
        self.selected =
            self.entries().iter().map(|e| e.path.clone()).filter(|p| !self.imported.contains(p)).collect();
    }

    /// Source and destination.
    fn header(&mut self, ui: &mut egui::Ui, settings: &mut Settings, sources: &[PathBuf]) {
        buttons_row(ui, |ui| {
            ui.strong(tr!("import-source"));
            if ui.button(format!("{}  {}", icons::FOLDER_OPEN, tr!("common-choose"))).clicked()
                && let Some(folder) = rfd::FileDialog::new().set_title(tr!("import-source-title")).pick_folder()
            {
                let folder = camera_folder(&folder);
                settings.import_source = Some(folder.clone());
                self.source = Some(folder);
            }
        });
        match sources.len() {
            0 => {
                ui.weak(tr!("import-source-none"));
            }
            1 => {
                ui.monospace(source_label(&sources[0], &self.detected));
            }
            _ => {
                let current = self.source.as_ref().map(|s| source_label(s, &self.detected)).unwrap_or_default();
                let width = ui.available_width();
                dropdown(ui, "source", Some(width), current, |ui| {
                    for s in sources {
                        ui.selectable_value(&mut self.source, Some(s.clone()), source_label(s, &self.detected));
                    }
                });
            }
        }
        ui.add_space(8.0);

        buttons_row(ui, |ui| {
            ui.strong(tr!("import-destination"));
            let label = if settings.import_destination.is_some() { tr!("import-destination-change") } else { tr!("common-choose") };
            if ui.button(format!("{}  {label}", icons::FOLDER_OPEN)).clicked()
                && let Some(folder) = rfd::FileDialog::new().set_title(tr!("import-destination-title")).pick_folder()
            {
                settings.import_destination = Some(folder);
            }
        });
        match &settings.import_destination {
            Some(d) => ui.monospace(d.display().to_string()),
            None => ui.weak(tr!("import-destination-none")),
        };
        ui.add_space(4.0);
        let mut with_small = !self.without_small;
        checkbox(ui, &mut with_small, tr!("import-small")).on_hover_text(tr!("import-small-hint"));
        self.without_small = !with_small;
        let mut check = !self.without_check;
        checkbox(ui, &mut check, tr!("import-verify")).on_hover_text(tr!("import-verify-hint"));
        self.without_check = !check;
    }

    /// Videos of the source, newest first, with a checkbox each; summary and Import button.
    fn video_list(&mut self, ui: &mut egui::Ui, destination: Option<&Path>) {
        let total = self.entries().len();
        if total == 0 {
            if let Some((_, Err(e))) = &self.list {
                ui.colored_label(crate::theme::colors().error, e);
            } else if self.source.is_some() {
                ui.colored_label(crate::theme::colors().warning, tr!("import-no-videos"));
            }
            // a camera unplugged during the copy: how it is going, or why it stopped, must be seen
            if self.copier.is_some() {
                self.footer(ui, destination);
            } else {
                self.outcome(ui);
            }
            return;
        }

        // The part at the bottom has a fixed height (the most it can need), so
        // list + bottom never exceed the window: if they did, the resizable window would
        // grow at every frame.
        let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let footer_height = FOOTER_ROWS * row;
        let separator = 6.0 + 2.0 * ui.spacing().item_spacing.y;
        self.list_body(ui, total, footer_height + separator);
        ui.separator();
        let width = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(width, footer_height),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_height(footer_height);
                ui.set_max_height(footer_height);
                self.footer(ui, destination);
            },
        );
    }

    /// Selection buttons and the scrolling list of the videos, leaving `below` free at the bottom.
    fn list_body(&mut self, ui: &mut egui::Ui, total: usize, below: f32) {
        let copying = self.copier.is_some();
        ui.add_enabled_ui(!copying, |ui| buttons_row(ui, |ui| {
            ui.label(tr!("import-select"));
            if ui.button(tr!("import-select-all")).clicked() {
                self.selected = self.entries().iter().map(|e| e.path.clone()).collect();
            }
            if ui.button(tr!("import-select-new")).on_hover_text(tr!("import-select-new-hint")).clicked() {
                self.select_new();
            }
            if ui.button(tr!("import-select-none")).clicked() {
                self.selected.clear();
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let text = match self.imported.len() {
                    0 => tr!("import-count", total = total),
                    n => tr!("import-count-imported", total = total, imported = n),
                };
                ui.weak(text);
            });
        }));

        let mut toggle: Option<PathBuf> = None;
        let mut request: Option<PathBuf> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .max_height((ui.available_height() - below).max(120.0))
            .show(ui, |ui| ui.add_enabled_ui(!copying, |ui| {
                let previewing = self.preview.as_ref().map(|p| p.playback.path.clone());
                // newest first (the names start with date and time)
                for entry in self.entries().iter().rev() {
                    let mut on = self.selected.contains(&entry.path);
                    let mut notes = Vec::new();
                    if self.imported.contains(&entry.path) {
                        notes.push(tr!("import-note-imported"));
                    }
                    if previewing.as_ref() == Some(&entry.path) {
                        notes.push(tr!("import-note-previewing"));
                    }
                    let note = (!notes.is_empty()).then(|| notes.join(" · "));
                    let in_preview = previewing.as_ref() == Some(&entry.path);
                    ui.horizontal(|ui| {
                        // the checkbox selects; a click on the row opens the preview
                        if checkbox(ui, &mut on, "").on_hover_text(tr!("import-check-hint")).changed() {
                            toggle = Some(entry.path.clone());
                        }
                        let row = library_row(ui, entry, on, note.as_deref(), EYE_SPACE, 4.0).on_hover_text(tr!("import-row-hint"));
                        if row.hovered() {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        }
                        if row.hovered() || in_preview {
                            preview_eye(ui, row.rect, in_preview);
                        }
                        if row.clicked() {
                            request = Some(entry.path.clone());
                        }
                    });
                }
            }));
        if request.is_some() {
            self.preview_request = request;
        }
        if let Some(p) = toggle
            && !self.selected.remove(&p)
        {
            self.selected.insert(p);
        }

    }

    /// Below the list: selection and Import button, or the progress of the copy;
    /// then the outcome of the last copy.
    fn footer(&mut self, ui: &mut egui::Ui, destination: Option<&Path>) {
        if let Some(c) = &self.copier {
            let p = c.progress();
            let fraction = if p.total_bytes > 0 { p.done_bytes as f32 / p.total_bytes as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(fraction).show_percentage());
            buttons_row(ui, |ui| {
                let index = (p.index + 1) as u64;
                let mut text = if p.checking {
                    tr!("import-verifying", index = index, total = p.files, name = p.current.as_str())
                } else {
                    tr!("import-copying", index = index, total = p.files, name = p.current.as_str())
                };
                if p.speed() > 0.0 {
                    text += &format!(" · {}/s", library::format_size(p.speed() as u64));
                }
                if let Some(left) = p.seconds_left() {
                    text += &format!(" · {}", tr!("common-time-left", time = format_time(left)));
                }
                ui.label(text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(format!("{}  {}", icons::X_CIRCLE, tr!("common-cancel"))).clicked() {
                        c.cancel();
                    }
                });
            });
            if self.confirm_close {
                buttons_row(ui, |ui| {
                    ui.colored_label(crate::theme::colors().warning, tr!("import-stop-question"));
                    if ui.button(tr!("common-yes-stop")).clicked() {
                        c.cancel();
                        self.confirm_close = false;
                        self.open = false;
                    }
                    if ui.button(tr!("common-no")).clicked() {
                        self.confirm_close = false;
                    }
                });
            }
            return;
        }

        buttons_row(ui, |ui| {
            let bytes: u64 = self.entries().iter().filter(|e| self.selected.contains(&e.path)).flat_map(|e| e.to_import(!self.without_small)).map(|(_, b)| b).sum();
            ui.label(tr!("import-selected", count = self.selected.len(), size = library::format_size(bytes)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ready = !self.selected.is_empty() && destination.is_some();
                let r = main_button(ui, ready, format!("{}  {}", icons::DOWNLOAD_SIMPLE, tr!("import-button")))
                    .on_disabled_hover_text(if destination.is_none() {
                        tr!("import-disabled-destination")
                    } else {
                        tr!("import-disabled-selection")
                    });
                if r.clicked() {
                    self.copy_request = true;
                }
            });
        });
        self.outcome(ui);
    }

    /// How the last copy went, or why it could not start.
    fn outcome(&mut self, ui: &mut egui::Ui) {
        if let Some(e) = &self.copy_error {
            ui.colored_label(crate::theme::colors().error, e);
        }
        if let Some((outcome, took)) = &self.last_copy {
            buttons_row(ui, |ui| {
                match outcome {
                    Outcome::Completed { copied, skipped, bytes, repaired } => {
                        let mut text = format!(
                            "{}  {}",
                            icons::CHECK_CIRCLE,
                            tr!(
                                "import-done",
                                copied = copied.to_owned(),
                                size = library::format_size(*bytes),
                                time = format_time(took.as_secs_f64())
                            )
                        );
                        if *skipped > 0 {
                            text += &format!(" {}", tr!("import-done-skipped", skipped = skipped.to_owned()));
                        }
                        if *repaired > 0 {
                            text += &format!(" · {}", tr!("import-done-repaired", files = repaired.to_owned()));
                        }
                        ui.colored_label(crate::theme::colors().ok, text);
                    }
                    Outcome::Cancelled { copied } => {
                        ui.colored_label(crate::theme::colors().warning, tr!("import-cancelled", copied = copied.to_owned()));
                    }
                    Outcome::Failed(e) => {
                        ui.colored_label(crate::theme::colors().error, tr!("import-failed", error = e.as_str()));
                    }
                }
                if !matches!(outcome, Outcome::Failed(_) | Outcome::Cancelled { copied: 0 })
                    && ui.button(format!("{}  {}", icons::LIST, tr!("import-show-folder"))).clicked()
                {
                    self.show_request = true;
                }
            });
        }
    }
}

/// Height, in rows of text, of the part below the list (selection or progress, then error/outcome or confirmation).
const FOOTER_ROWS: f32 = 4.0;

/// Space kept free on the right of a row for the preview eye.
const EYE_SPACE: f32 = 40.0;

/// A large icon with a text below, both centered in `rect`.
fn hint(ui: &egui::Ui, rect: egui::Rect, icon: &str, text: String) {
    const GAP: f32 = 10.0;
    let color = ui.visuals().weak_text_color();
    let painter = ui.painter();
    let icon = painter.layout_no_wrap(icon.to_owned(), egui::FontId::proportional(40.0), color);
    let mut job = egui::text::LayoutJob::simple(text, egui::FontId::proportional(15.0), color, rect.width() - 40.0);
    job.halign = egui::Align::Center;
    let text = painter.layout_job(job);
    let top = rect.center().y - (icon.size().y + GAP + text.size().y) / 2.0;
    let below = top + icon.size().y + GAP;
    painter.galley(egui::pos2(rect.center().x - icon.size().x / 2.0, top), icon, color);
    painter.galley(egui::pos2(rect.center().x, below), text, color);
}

/// The "preview" eye on the right of a row, after the texts: on hover, and fixed (colored)
/// on the row being previewed.
fn preview_eye(ui: &egui::Ui, row: egui::Rect, active: bool) {
    let painter = ui.painter();
    let center = egui::pos2(row.right() - EYE_SPACE / 2.0, row.center().y);
    let (fill, eye) = if active {
        (ui.visuals().selection.bg_fill, crate::theme::colors().on_accent_strong)
    } else {
        (egui::Color32::from_black_alpha(170), egui::Color32::WHITE)
    };
    painter.circle_filled(center, 15.0, fill);
    painter.text(center, egui::Align2::CENTER_CENTER, icons::EYE, egui::FontId::proportional(18.0), eye);
}

/// How a source is shown: detected cards with the name of their volume.
fn source_label(source: &Path, detected: &[PathBuf]) -> String {
    if detected.iter().any(|d| d == source) {
        // …/<volume>/DCIM/Camera01
        let volume = source.ancestors().nth(2).and_then(Path::file_name).unwrap_or_default();
        tr!("import-source-card", volume = volume.to_string_lossy().into_owned(), path = source.display().to_string())
    } else {
        source.display().to_string()
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// From the card's root, or from DCIM, it goes down to DCIM/Camera01.
    #[test]
    fn camera_folder_from_root() {
        let root = std::env::temp_dir().join(format!("gyrex_import_{}", std::process::id()));
        let camera = root.join("DCIM").join("Camera01");
        std::fs::create_dir_all(&camera).unwrap();
        std::fs::write(camera.join("VID_20250304_153759_00_011.insv"), b"").unwrap();
        std::fs::write(camera.join("LRV_20250304_153759_01_011.lrv"), b"").unwrap();

        assert_eq!(camera_folder(&root), camera);
        assert_eq!(camera_folder(&root.join("DCIM")), camera);
        assert_eq!(camera_folder(&camera), camera);
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// Already imported = same name and same size in the destination.
    #[test]
    fn imported_needs_same_size() {
        let root = std::env::temp_dir().join(format!("gyrex_imported_{}", std::process::id()));
        let destination = root.join("pc");
        std::fs::create_dir_all(&destination).unwrap();
        let entry = |name: &str, bytes: u64| library::Entry {
            path: root.join("card").join(name),
            files: vec![(root.join("card").join(name), bytes)],
            small: None,
            date: None,
            recorded: None,
            bytes,
            duration: None,
            thumbnail: None,
            missing: false,
            archived: false,
        };
        std::fs::write(destination.join("VID_a.insv"), b"12345").unwrap();
        std::fs::write(destination.join("VID_b.insv"), b"12").unwrap();
        assert!(is_imported(&entry("VID_a.insv", 5), &destination));
        assert!(!is_imported(&entry("VID_b.insv", 5), &destination)); // interrupted copy
        assert!(!is_imported(&entry("VID_c.insv", 5), &destination)); // missing
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// The small copy of the camera is imported with its video, also for a video imported before
    /// without it; one that cannot be read does not stop the import.
    #[test]
    fn small_copy_comes_with_the_video() {
        let root = std::env::temp_dir().join(format!("gyrex_small_{}", std::process::id()));
        let (card, pc) = (root.join("card"), root.join("pc"));
        std::fs::create_dir_all(&card).unwrap();
        std::fs::create_dir_all(&pc).unwrap();
        let (video, small) = ("VID_20250304_160430_00_012.insv", "LRV_20250304_160430_01_012.insv");
        std::fs::write(card.join(video), b"original").unwrap();
        std::fs::write(card.join(small), b"small").unwrap();
        std::fs::write(card.join("LRV_20250304_170000_01_013.insv"), b"alone").unwrap();
        let import = |files: Vec<(PathBuf, u64)>| {
            let copier = Copier::start(vec![files], &pc, true, || {}).unwrap();
            loop {
                if let Some(o) = copier.progress().outcome {
                    let p = copier.progress();
                    assert_eq!(p.done_bytes, p.total_bytes);
                    return o;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        let list = Library::read(&card, Order::NewestFirst, || {}).unwrap();
        assert_eq!(list.entries.len(), 1);
        let entry = &list.entries[0];
        assert_eq!(entry.to_import(true), vec![(card.join(small), 5), (card.join(video), 8)]);

        assert_eq!(import(entry.to_import(true)), Outcome::Completed { copied: 1, skipped: 0, bytes: 13, repaired: 0 });
        assert!(is_imported(entry, &pc) && pc.join(small).is_file());
        assert_eq!(import(entry.to_import(true)), Outcome::Completed { copied: 0, skipped: 1, bytes: 0, repaired: 0 });

        std::fs::remove_file(pc.join(small)).unwrap();
        assert!(is_imported(entry, &pc));
        // not wanted: only the video, which is already there
        assert_eq!(entry.to_import(false), vec![(card.join(video), 8)]);
        assert_eq!(import(entry.to_import(false)), Outcome::Completed { copied: 0, skipped: 1, bytes: 0, repaired: 0 });
        assert_eq!(import(entry.to_import(true)), Outcome::Completed { copied: 1, skipped: 0, bytes: 5, repaired: 0 });

        std::fs::remove_file(pc.join(video)).unwrap();
        std::fs::remove_file(pc.join(small)).unwrap();
        std::fs::remove_file(card.join(small)).unwrap();
        assert_eq!(import(entry.to_import(true)), Outcome::Completed { copied: 1, skipped: 0, bytes: 8, repaired: 0 });
        std::fs::remove_dir_all(&root).unwrap();
    }
}
