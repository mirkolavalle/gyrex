//! The application: state of the window (`Gyrex`) and its `eframe::App`.

mod camera_info;
mod color_window;
mod menu;
pub(crate) mod player;
mod settings_window;
pub(crate) mod timeline;
mod welcome;
pub(crate) mod widgets;

use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui;
use crate::export;
use crate::gpu::view360;
use crate::import;
use crate::insta360::{seam, stabilization};
use crate::media::hwdecode::Card;
use crate::media::library::{Library, Order};
use crate::playback::{self, Playback};
use crate::reframe::Framing;
use crate::settings::Settings;
use crate::tr;
use crate::insta360::stabilization::Mode;
use menu::Command;
use widgets::library_row;

/// Changes to the export range asked during a frame (keys, menu, timeline handles).
#[derive(Default)]
struct MarkChange {
    set_in: Option<f64>,
    set_out: Option<f64>,
    clear: bool,
}

pub struct Gyrex {
    video: Option<Playback>,
    view: view360::View,
    /// Shape of the player's view (`None` = free, the whole window).
    view_aspect: Option<export::Aspect>,
    error: Option<String>,
    /// Time under the pointer while the timeline is being dragged.
    dragging: Option<f64>,
    /// Time where the timeline was right-clicked (for its context menu).
    context_time: Option<f64>,
    /// Volume 0..1 and mute (they stay the same when changing video).
    volume: f32,
    muted: bool,
    /// Videos of the current folder.
    library: Option<Library>,
    /// Stabilization from the gyroscope (stays the same when changing video).
    stabilize: Mode,
    /// Floating settings panel over the video (closed with its ×, reopened from View).
    show_settings: bool,
    /// Settings as last read or written (see `sync_settings`).
    settings: Settings,
    /// Changes not yet written to the settings file, since this instant.
    unsaved_since: Option<Instant>,
    /// Folder and video of the last session still to be reopened (on the first frame,
    /// when the GPU is ready).
    restore_pending: bool,
    /// File or folder given on the command line (double click on a `.insv`): opened on
    /// the first frame instead of the last session.
    open_pending: Option<std::path::PathBuf>,
    /// Maximize the window on the first frame: some window managers (XFCE on X11)
    /// ignore the request made when the window is created.
    maximize_pending: bool,
    /// The File → Settings… window is open.
    settings_window: bool,
    /// Graphics cards shown there, and when their memory was read.
    cards: Option<(Instant, Vec<Card>)>,
    /// The card chosen in the settings when the app started: a change counts from the next start.
    card_at_start: Option<String>,
    /// "Reset to defaults" was clicked: asking for confirmation.
    confirm_reset: bool,
    /// File → Import… window.
    import: import::ImportWindow,
    /// Export window.
    export: export::ExportWindow,
    /// "Remove all keyframes…" was chosen: asking for confirmation.
    confirm_clear_keyframes: bool,
    /// Photos of the camera models and the Informazioni sulla camera window.
    camera_photos: camera_info::CameraPhotos,
    /// View → Color adjustments… window.
    color_open: bool,
    /// Its "original" button is held down: the video is shown without adjustments.
    color_compare: bool,
}

/// How long to wait after a change before writing the settings (a dragged slider
/// changes them at every frame).
const SAVE_DELAY: Duration = Duration::from_secs(1);

impl Gyrex {
    pub fn new(settings: Settings, open_at_start: Option<std::path::PathBuf>) -> Self {
        let mut app = Self {
            video: None,
            view: Default::default(),
            view_aspect: None,
            error: None,
            dragging: None,
            context_time: None,
            volume: 1.0,
            muted: false,
            library: None,
            stabilize: Mode::Horizon,
            show_settings: true,
            restore_pending: settings.reopen_last && open_at_start.is_none(),
            open_pending: open_at_start,
            maximize_pending: true,
            settings_window: false,
            cards: None,
            card_at_start: settings.graphics_card.clone(),
            confirm_reset: false,
            import: Default::default(),
            export: Default::default(),
            confirm_clear_keyframes: false,
            camera_photos: Default::default(),
            color_open: false,
            color_compare: false,
            settings,
            unsaved_since: None,
        };
        // viewing preferences as they were left, or the defaults
        let preferences = if app.settings.remember_view { app.settings.clone() } else { Settings::default() };
        app.apply_preferences(&preferences);
        app
    }

    /// Takes the viewing preferences (stabilization, stitching, volume, mute, panel) from `s`.
    fn apply_preferences(&mut self, s: &Settings) {
        self.stabilize = s.stabilization;
        if self.view.dynamic_seam != s.dynamic_seam {
            self.view.dynamic_seam = s.dynamic_seam;
            self.view.seam_toggled = Some(Instant::now());
        }
        self.view_aspect = s.view_aspect;
        self.volume = s.volume.clamp(0.0, 1.0);
        self.muted = s.muted;
        self.show_settings = s.show_panel;
        self.export.engine = if s.export_gpu { export::Engine::Gpu } else { export::Engine::Cpu };
    }


    /// Takes settings changed by a window (options that are not part of `current_settings`)
    /// and schedules saving them.
    fn note_settings(&mut self, edited: Settings) {
        if edited != self.settings {
            self.settings = edited;
            self.unsaved_since.get_or_insert_with(Instant::now);
        }
    }

    /// File → Import… window. When its preview starts, the main player pauses.
    fn import_window(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(rs) = frame.wgpu_render_state() else { return };
        let mut edited = self.settings.clone();
        let player = import::PlayerState {
            volume: if self.muted { 0.0 } else { self.volume },
            stabilization: self.stabilize,
        };
        let events = self.import.show(ctx, rs, &mut edited, &player);
        if events.preview_started
            && let Some(v) = &mut self.video
        {
            v.pause();
        }
        if let Some(folder) = events.show_folder {
            self.open_folder(&folder, ctx);
        }
        self.note_settings(edited);
    }

    /// Reopens folder and video of the last session (the video from the beginning, paused).
    fn restore(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some(folder) = self.settings.last_folder.clone().filter(|f| f.is_dir()) {
            self.read_folder(&folder, ctx);
        }
        if let Some(video) = self.settings.last_video.clone().filter(|v| v.is_file()) {
            self.open(&video, ctx, frame);
            if let Some(v) = &mut self.video {
                v.pause();
            }
        }
    }

    /// The settings as they are now in the app.
    fn current_settings(&self) -> Settings {
        Settings {
            last_folder: self.library.as_ref().map(|l| l.folder.clone()),
            last_video: self.video.as_ref().map(|v| v.path.clone()),
            stabilization: self.stabilize,
            dynamic_seam: self.view.dynamic_seam,
            view_aspect: self.view_aspect,
            volume: self.volume,
            muted: self.muted,
            show_panel: self.show_settings,
            export_gpu: self.export.engine == export::Engine::Gpu,
            ..self.settings.clone()
        }
    }

    /// Notices changes to the settings and writes them, `SAVE_DELAY` after the first one.
    fn sync_settings(&mut self, ctx: &egui::Context) {
        let now = self.current_settings();
        if now != self.settings {
            self.settings = now;
            self.unsaved_since.get_or_insert_with(Instant::now);
        }
        if let Some(since) = self.unsaved_since {
            if since.elapsed() >= SAVE_DELAY {
                self.save_settings();
            } else {
                ctx.request_repaint_after(SAVE_DELAY - since.elapsed());
            }
        }
    }

    fn save_settings(&mut self) {
        self.unsaved_since = None;
        if let Err(e) = self.settings.save() {
            eprintln!("settings: {e}");
        }
    }

    fn pick_file(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some(path) = rfd::FileDialog::new()
            .set_title(tr!("app-open-video-title"))
            .add_filter(tr!("app-video-filter"), &["insv", "mp4"])
            .pick_file()
        {
            self.open(&path, ctx, frame);
        }
    }

    fn pick_folder(&mut self, ctx: &egui::Context) {
        if let Some(folder) = rfd::FileDialog::new().set_title(tr!("app-open-folder-title")).pick_folder() {
            self.open_folder(&folder, ctx);
        }
    }

    /// A folder chosen by the user: the video being played is closed (its keyframes are
    /// saved on drop) and the list shows the new folder, waiting for a choice.
    fn open_folder(&mut self, folder: &Path, ctx: &egui::Context) {
        self.video = None;
        self.read_folder(folder, ctx);
    }

    fn read_folder(&mut self, folder: &Path, ctx: &egui::Context) {
        let ctx = ctx.clone();
        match Library::read(folder, Order::OldestFirst, move || ctx.request_repaint()) {
            Ok(mut l) => {
                l.watch();
                self.library = Some(l);
            }
            Err(e) => self.error = Some(e),
        }
    }

    /// A file or folder dragged onto the window: a folder becomes the library,
    /// a file is opened.
    fn open_dropped(&mut self, path: &Path, ctx: &egui::Context, frame: &eframe::Frame) {
        if path.is_dir() {
            self.open_folder(path, ctx);
        } else {
            self.open(path, ctx, frame);
        }
    }

    fn open(&mut self, path: &Path, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(rs) = frame.wgpu_render_state() else { return };
        // the `_10_` file of a 5.7K pair opens the pair (through its `_00_` file)
        let main = crate::media::library::main_file(path);
        let path = main.as_path();
        // close the previous video before opening the new one
        self.video = None;
        match Playback::open(path, view360::Slot::Main, ctx, rs) {
            Ok(p) => {
                self.video = Some(p);
                self.error = None;
            }
            Err(e) => self.error = Some(format!("{}: {e}", path.display())),
        }
        // the library shows the folder of the open video
        if let Some(folder) = path.parent()
            && self.library.as_ref().is_none_or(|l| l.folder != folder)
        {
            self.read_folder(folder, ctx);
        }
    }

    /// Opens the next (+1) or previous (-1) video of the library.
    fn open_adjacent(&mut self, step: isize, ctx: &egui::Context, frame: &eframe::Frame) {
        let (Some(library), Some(v)) = (&self.library, &self.video) else { return };
        let Some(i) = library.index_of(&v.path) else { return };
        let Some(entry) = i.checked_add_signed(step).and_then(|j| library.entries.get(j)) else { return };
        let path = entry.path.clone();
        self.open(&path, ctx, frame);
    }

    /// Jumps to second `t`.
    fn seek(&mut self, t: f64, ctx: &egui::Context, frame: &eframe::Frame) {
        let (Some(v), Some(rs)) = (&mut self.video, frame.wgpu_render_state()) else { return };
        if let Err(e) = v.seek(t, ctx, rs) {
            self.error = Some(e);
        }
    }


    /// Confirmation of "Remove all keyframes…".
    fn clear_keyframes_window(&mut self, ctx: &egui::Context) {
        if !self.confirm_clear_keyframes {
            return;
        }
        let count = self.video.as_ref().map_or(0, |v| v.keyframes.len());
        if count == 0 {
            self.confirm_clear_keyframes = false;
            return;
        }
        let mut clear = false;
        egui::Window::new(tr!("app-clear-keyframes-title"))
            .id(egui::Id::unique("clear keyframes"))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.colored_label(egui::Color32::YELLOW, tr!("app-clear-keyframes-question", count = count));
                ui.horizontal(|ui| {
                    if ui.button(tr!("app-clear-keyframes-yes")).clicked() {
                        clear = true;
                        self.confirm_clear_keyframes = false;
                    }
                    if ui.button(tr!("common-no")).clicked() {
                        self.confirm_clear_keyframes = false;
                    }
                });
            });
        if clear && let Some(v) = &mut self.video {
            v.keyframes.clear();
            v.keyframes_changed();
        }
    }

    /// Play/pause; when the video has finished it starts again from the beginning.
    fn toggle_play(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(v) = &mut self.video else { return };
        if v.finished {
            let path = v.path.clone();
            self.open(&path, ctx, frame);
            // seen already: no need to wait
            if let Some(v) = &mut self.video {
                v.resume();
            }
        } else if v.paused {
            v.resume();
        } else {
            v.pause();
        }
    }
}

impl eframe::App for Gyrex {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();

        if std::mem::take(&mut self.maximize_pending) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        }
        if std::mem::take(&mut self.restore_pending) {
            self.restore(&ctx, frame);
        }
        if let Some(p) = self.open_pending.take() {
            self.open_dropped(&p, &ctx, frame);
        }

        if let (Some(v), Some(rs)) = (&mut self.video, frame.wgpu_render_state()) {
            v.update(rs, if self.muted { 0.0 } else { self.volume });
            view360::set_color(rs, view360::Slot::Main, if self.color_compare { Default::default() } else { v.color });
            if v.is_playing() {
                ctx.request_repaint();
            }
        }

        if let Some(l) = &mut self.library {
            l.update(&ctx);
        }
        if let Some(f) = self.video.as_mut().and_then(|v| v.filmstrip.as_mut()) {
            f.update(&ctx);
        }
        if let (Some(l), Some(v)) = (&mut self.library, &self.video)
            && let Some(image) = v.filmstrip.as_ref().and_then(|f| f.take_cover())
        {
            l.give_thumbnail(&v.path, image, &ctx);
        }

        let mut toggle_play = false;
        let mut marks = MarkChange::default();
        // menu commands and their shortcuts
        let mut command = menu::read_shortcuts(&ctx);
        // files dragged onto the window
        let dropped: Option<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()));
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        self.menu_bar(ui, &mut command, &mut marks);

        // video library on the left, full height (added before the bottom panels, so these
        // stay under the video only)
        let mut to_open: Option<std::path::PathBuf> = None;
        if let Some(library) = &self.library {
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
                            to_open = Some(entry.path.clone());
                        }
                    }
                });
            });
        }

        // bottom: play/pause next to the timeline (strip of thumbnails, the only progress bar),
        // then a thin row with the time on the left and the audio on the right
        let mut seek_to: Option<f64> = None;
        let mut scrub_to: Option<f64> = None;
        self.bottom_panel(ui, &mut marks, &mut command, &mut toggle_play, &mut seek_to, &mut scrub_to);

        if let Some(error) = &self.error {
            egui::Panel::bottom("error").show(ui, |ui| {
                ui.colored_label(egui::Color32::LIGHT_RED, error);
            });
        }

        // during an export the player is paused and not drawn: the GPU is left to the export
        // (drawing the player at the same time slowed the export down several times)
        let exporting = self.export.is_running();
        if exporting && let Some(v) = &mut self.video {
            v.pause();
        }
        egui::CentralPanel::no_frame().show(ui, |ui| {
            if self.video.is_some() && exporting {
                let rect = ui.max_rect();
                ui.painter().rect_filled(rect, 0.0, egui::Color32::from_gray(14));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    tr!("app-exporting"),
                    egui::FontId::proportional(16.0),
                    ui.visuals().weak_text_color(),
                );
            } else if self.video.is_some() {
                // with keyframes the view shows their framing at the time shown (also while
                // dragging the timeline); a change made by hand during this frame (mouse, wheel,
                // view keys: they act inside `view360::show`) goes into the keyframe when paused
                // on one (white diamond), otherwise it frees the view until the next Play, jump or F
                if let Some(v) = &self.video
                    && !v.free_view
                    && let Some(f) = v.keyframes.framing_at(self.dragging.unwrap_or(v.position))
                {
                    f.apply_to(&mut self.view);
                }
                let before = Framing::from_view(&self.view);
                let correction = self.video.as_ref().map_or(stabilization::IDENTITY, |v| v.correction(self.stabilize));
                let seam_shifts = self.video.as_ref().map_or([seam::Shift::default(); seam::SECTORS], |v| v.seam_shifts);
                let response = view360::show(ui, view360::Slot::Main, &mut self.view, self.view_aspect, correction, seam_shifts);
                let after = Framing::from_view(&self.view);
                if after != before
                    && let Some(v) = &mut self.video
                    && !v.keyframes.is_empty()
                {
                    if self.dragging.is_none() && !v.is_playing() && let Some(t) = v.keyframe_here() {
                        v.keyframes.set(t, after);
                        v.keyframes_changed();
                    } else {
                        v.free_view = true;
                    }
                }
                if response.double_clicked() {
                    toggle_play = true;
                }
                self.video_overlays(ui, response.rect);
                let strip = egui::Rect::from_min_max(
                    egui::pos2(response.rect.left(), response.rect.bottom() - player::STRIP_HEIGHT),
                    response.rect.right_bottom(),
                );
                self.camera_badge(ui, strip);
            } else if self.library.is_some() {
                welcome::hint(ui, hovering);
            } else {
                match welcome::show(ui, hovering) {
                    Some(welcome::Choice::OpenFile) => command = Some(Command::OpenFile),
                    Some(welcome::Choice::OpenFolder) => command = Some(Command::OpenFolder),
                    None => {}
                }
            }
        });

        self.playback_keys(&ctx, frame, &mut marks, &mut toggle_play, &mut seek_to);
        if let Some(p) = to_open {
            self.open(&p, &ctx, frame);
        }
        if let Some(p) = dropped {
            self.open_dropped(&p, &ctx, frame);
        }
        match command {
            Some(Command::OpenFile) => self.pick_file(&ctx, frame),
            Some(Command::OpenFolder) => self.pick_folder(&ctx),
            Some(Command::Import) => self.import.open = true,
            Some(Command::Export(only_range)) => {
                if let Some(v) = &self.video {
                    self.export.open_for(
                        export::Source {
                            video: &v.path,
                            duration: v.duration.unwrap_or(0.0),
                            range: v.range(),
                            view: &self.view,
                            view_aspect: self.view_aspect,
                            keyframes: v.keyframes.clone(),
                            stabilization: self.stabilize,
                            has_gyro: v.stabilizer.is_some(),
                            gyro_offset_ms: match v.sync {
                                playback::SyncState::Done { offset_ms, .. } | playback::SyncState::FromFile { offset_ms } => {
                                    Some(offset_ms)
                                }
                                _ => None,
                            },
                        },
                        only_range,
                    );
                }
            }
            Some(Command::AddKeyframe) => {
                if let Some(v) = &mut self.video {
                    // on an existing keyframe (within a frame) it is that one that is updated
                    let t = v.keyframe_here().unwrap_or(v.position);
                    v.keyframes.set(t, Framing::from_view(&self.view));
                    v.free_view = false;
                    v.keyframes_changed();
                }
            }
            Some(Command::RemoveKeyframeHere) => {
                if let Some(v) = &mut self.video
                    && let Some(i) = v.keyframes.nearest_within(v.position, timeline::HERE)
                {
                    v.keyframes.remove(i);
                    v.keyframes_changed();
                }
            }
            Some(Command::PreviousKeyframe) => {
                if let Some(v) = &self.video {
                    seek_to = v.keyframes.previous_time(v.position, timeline::HERE).or(seek_to);
                }
            }
            Some(Command::NextKeyframe) => {
                if let Some(v) = &self.video {
                    seek_to = v.keyframes.next_time(v.position, timeline::HERE).or(seek_to);
                }
            }
            Some(Command::ClearKeyframes) => self.confirm_clear_keyframes = true,
            Some(Command::Settings) => self.settings_window = true,
            Some(Command::Quit) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            None => {}
        }

        if let Some(t) = scrub_to
            && let Some(v) = &mut self.video
        {
            v.scrub(t);
        }
        if let Some(t) = seek_to {
            self.seek(t, &ctx, frame);
        }
        if toggle_play && !exporting {
            self.toggle_play(&ctx, frame);
        }
        self.clear_keyframes_window(&ctx);
        if let Some(v) = &mut self.video
            && let Some(wait) = v.save_keyframes_if_due()
        {
            ctx.request_repaint_after(wait);
        }
        if let Some(v) = &mut self.video {
            if let Some(wait) = v.save_color_if_due() {
                ctx.request_repaint_after(wait);
            }
            self.export.color = v.color;
        }
        self.settings_window(&ctx);
        self.color_window(&ctx);
        self.camera_window(&ctx);
        self.import_window(&ctx, frame);
        // the Export window belongs to the video it was opened for
        if self.export.open && self.video.is_none() {
            self.export.open = false;
        }
        self.export.show(&ctx, &self.view, frame.wgpu_render_state(), self.video.as_ref());
        self.sync_settings(&ctx);
    }

    fn on_exit(&mut self) {
        if let Some(v) = &mut self.video {
            v.save_keyframes();
            v.save_color();
        }
        self.settings = self.current_settings();
        self.save_settings();
    }
}
