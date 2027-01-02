//! The application: state of the window (`Gyrex`), what happens at every frame, opening of
//! files and folders, settings.

mod about_window;
mod camera_info;
mod clipboard;
mod color_window;
mod commands;
mod follow;
mod library_panel;
mod list_order;
pub(crate) mod maximize;
mod menu;
mod moves;
pub(crate) mod overlays;
mod player;
mod progress;
mod settings_window;
pub(crate) mod timeline;
mod video_area;
mod video_info;
mod welcome;
pub(crate) mod widgets;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui;
use crate::export;
use crate::gpu::view360;
use crate::import;
use crate::marks::Change;
use crate::reframe::speed;
use crate::media::hwdecode::Card;
use crate::media::library::{Library, Order, listed_file};
use crate::media::list_order::Sorting;
use crate::playback::Playback;
use crate::settings::Settings;
use crate::tr;
use crate::insta360::stabilization::Mode;
use maximize::Maximize;
use menu::Command;

/// What is asked during a frame by menus, keys, panels and video: it is carried out
/// after everything has been drawn (see `commands.rs`).
#[derive(Default)]
struct Asked {
    command: Option<Command>,
    /// Change to the export ranges (keys, menus, timeline handles).
    marks: Option<Change>,
    /// The same for the speed changes.
    speeds: Option<speed::Change>,
    /// Video chosen in the library.
    open: Option<PathBuf>,
    /// Video to take off the library.
    remove: Option<PathBuf>,
    /// Video to archive (`true`) or to bring back.
    archive: Option<(PathBuf, bool)>,
    /// Video to show the information of, and its row.
    info: Option<(PathBuf, egui::Rect)>,
    /// Missing video to look for.
    find: Option<PathBuf>,
    empty_list: bool,
    /// New order of the list.
    sorting: Option<Sorting>,
    /// Video dragged to another place of its part of the list (see `Library::move_to`).
    moved: Option<(PathBuf, usize)>,
    /// Second to jump to.
    seek_to: Option<f64>,
    /// Second under the pointer while the timeline is dragged: quick preview.
    scrub_to: Option<f64>,
    toggle_play: bool,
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
    /// Videos being worked on; it stays, empty, when the last one is taken off.
    library: Option<Library>,
    /// Videos left out of the list because they are copies of others: since when it is said, how many.
    copies_notice: Option<(Instant, usize)>,
    /// No video was listed or opened since the start: the start screen is shown.
    start_screen: bool,
    /// Stabilization from the gyroscope (stays the same when changing video).
    stabilize: Mode,
    /// With the stabilization, also correct the rolling shutter.
    rolling_shutter: bool,
    /// Floating settings panel over the video (closed with its ×, reopened from View).
    show_settings: bool,
    /// Settings as last read or written (see `sync_settings`).
    settings: Settings,
    /// Changes not yet written to the settings file, since this instant.
    unsaved_since: Option<Instant>,
    /// The archive of the list is open.
    archive_open: bool,
    /// List and video of the last session still to be reopened (on the first frame,
    /// when the GPU is ready).
    restore_pending: bool,
    /// File or folder given on the command line (double click on a `.insv`): opened on
    /// the first frame instead of the last video.
    open_pending: Option<PathBuf>,
    /// The window opens maximized (see `maximize.rs`).
    maximize: Maximize,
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
    /// Window to export all the videos.
    batch: export::BatchWindow,
    /// "Remove all keyframes…" was chosen: asking for confirmation.
    confirm_clear_keyframes: bool,
    /// Copied keyframes.
    clipboard: clipboard::Clipboard,
    /// Quitting was asked during an export or a copy: asking for confirmation.
    confirm_quit: bool,
    /// The answer was yes.
    quit: bool,
    /// Photos of the camera models and the Camera information window.
    camera_photos: camera_info::CameraPhotos,
    /// Information on a video of the list, while it is shown.
    video_info: Option<video_info::VideoInfo>,
    /// Help → About Gyrex… window.
    about: about_window::About,
    /// Follow subject: choosing it, or following it.
    follow: Option<follow::Follow>,
    /// View → Color adjustments… window.
    color_open: bool,
    /// Its "original" button is held down: the video is shown without adjustments.
    color_compare: bool,
}

/// How long to wait after a change before writing the settings (a dragged slider
/// changes them at every frame).
const SAVE_DELAY: Duration = Duration::from_secs(1);

impl Gyrex {
    pub fn new(settings: Settings, open_at_start: Option<PathBuf>) -> Self {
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
            copies_notice: None,
            start_screen: true,
            stabilize: Mode::Horizon,
            rolling_shutter: true,
            show_settings: true,
            archive_open: false,
            restore_pending: true,
            open_pending: open_at_start,
            maximize: Maximize::Ask,
            settings_window: false,
            cards: None,
            card_at_start: settings.graphics_card.clone(),
            confirm_reset: false,
            import: Default::default(),
            export: Default::default(),
            batch: Default::default(),
            confirm_clear_keyframes: false,
            clipboard: Default::default(),
            confirm_quit: false,
            quit: false,
            camera_photos: Default::default(),
            video_info: None,
            about: Default::default(),
            follow: None,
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
        self.rolling_shutter = s.rolling_shutter;
        if self.view.dynamic_seam != s.dynamic_seam {
            self.view.dynamic_seam = s.dynamic_seam;
            self.view.seam_toggled = Some(Instant::now());
        }
        self.view_aspect = s.view_aspect;
        self.volume = s.volume.clamp(0.0, 1.0);
        self.muted = s.muted;
        self.show_settings = s.show_panel;
        let engine = |gpu| if gpu { export::Engine::Gpu } else { export::Engine::Cpu };
        self.export.engine = engine(s.export_gpu);
        self.batch.engine = engine(s.batch_gpu);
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
        if !events.show.is_empty() {
            self.add_to_list(&events.show, ctx);
        }
        self.note_settings(edited);
    }

    /// Brings back the archive and, if the settings say so, the list of the last session and,
    /// unless another file is waiting, its video (from the beginning, paused).
    fn restore(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let reopen = self.settings.reopen_last;
        let archived = self.settings.archived.clone();
        let mut listed = archived.clone();
        if reopen {
            listed.extend(self.settings.videos.iter().cloned());
            // up to version 0.1.8 the list was a folder
            listed.extend(self.settings.last_folder.clone().filter(|f| f.is_dir()));
        }
        if !listed.is_empty() {
            self.add_to_list(&listed, ctx);
        }
        if let Some(l) = &mut self.library {
            // up to version 0.4.0 a small copy could be listed: its video takes its place
            archived.iter().filter_map(|p| listed_file(p).ok()).for_each(|p| l.set_archived(&p, true));
            l.reveal = None;
        }
        if reopen
            && self.open_pending.is_none()
            && let Some(video) = self.settings.last_video.clone().filter(|v| v.is_file())
        {
            self.open(&video, ctx, frame);
            if let Some(v) = &mut self.video {
                v.pause();
            }
        }
    }

    /// The settings as they are now in the app.
    fn current_settings(&self) -> Settings {
        if self.restore_pending {
            // closed before the first frame: the list is still the one in the settings
            return self.settings.clone();
        }
        let part = |archived| self.library.as_ref().map(|l| l.paths(archived)).unwrap_or_default();
        Settings {
            videos: part(false),
            archived: part(true),
            sorting: self.library.as_ref().map_or(self.settings.sorting, Library::sorting),
            last_folder: None,
            last_video: self.video.as_ref().map(|v| v.path.clone()),
            stabilization: self.stabilize,
            rolling_shutter: self.rolling_shutter,
            dynamic_seam: self.view.dynamic_seam,
            view_aspect: self.view_aspect,
            volume: self.volume,
            muted: self.muted,
            show_panel: self.show_settings,
            export_gpu: self.export.engine == export::Engine::Gpu,
            batch_gpu: self.batch.engine == export::Engine::Gpu,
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
        if let Some(paths) = rfd::FileDialog::new()
            .set_title(tr!("app-open-video-title"))
            .add_filter(tr!("app-video-filter"), &["insv", "mp4"])
            .pick_files()
        {
            self.add_to_list(&paths, ctx);
            if let Some(first) = paths.first() {
                self.open(first, ctx, frame);
            }
        }
    }

    fn pick_folder(&mut self, ctx: &egui::Context) {
        if let Some(folder) = rfd::FileDialog::new().set_title(tr!("app-open-folder-title")).pick_folder() {
            self.add_to_list(&[folder], ctx);
        }
    }

    /// What was followed so far is kept.
    fn close_video(&mut self) {
        self.keep_follow();
        self.video = None;
    }

    /// Adds files, and the videos of folders, to the list. The video being played goes on.
    fn add_to_list(&mut self, paths: &[PathBuf], ctx: &egui::Context) {
        let new = self.library.is_none();
        let library = self.library.get_or_insert_with(|| {
            let ctx = ctx.clone();
            let mut library = Library::new(Order::OldestFirst, move || ctx.request_repaint());
            library.sort(self.settings.sorting);
            library
        });
        self.error = match library.add(paths) {
            Ok(0) => Some(tr!("error-no-videos-to-add")),
            Ok(_) => None,
            Err(e) => Some(e),
        };
        if new && library.entries.is_empty() {
            self.library = None;
        }
    }

    /// Files and folders dragged onto the window are added to the list. A file alone is also
    /// opened, if no video is: the one being watched is not interrupted.
    fn take_dropped(&mut self, paths: &[PathBuf], ctx: &egui::Context, frame: &eframe::Frame) {
        match paths {
            [file] if self.video.is_none() && !file.is_dir() => self.open(file, ctx, frame),
            _ => self.add_to_list(paths, ctx),
        }
    }

    fn open(&mut self, path: &Path, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(rs) = frame.wgpu_render_state() else { return };
        // the `_10_` file of a 5.7K pair opens the pair (through its `_00_` file), a small copy its video
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let main = match listed_file(&path) {
            Ok(main) => main,
            Err(e) => {
                self.error = Some(e);
                return;
            }
        };
        let path = main.as_path();
        if !path.exists() {
            if let Some(l) = &mut self.library {
                l.set_missing(path);
            }
            self.error = Some(tr!("error-file-not-found", path = path.display().to_string()));
            return;
        }
        // close the previous video before opening the new one
        self.close_video();
        match Playback::open(path, view360::Slot::Main, ctx, rs) {
            Ok(p) => {
                self.video = Some(p);
                self.add_to_list(std::slice::from_ref(&main), ctx);
                self.error = None;
            }
            Err(e) => self.error = Some(format!("{}: {e}", path.display())),
        }
        if let Some(l) = &mut self.library {
            l.reveal = Some(main);
        }
    }

    /// Opens the next (+1) or previous (-1) video of the library, in the same part of it.
    fn open_adjacent(&mut self, step: isize, ctx: &egui::Context, frame: &eframe::Frame) {
        let (Some(library), Some(v)) = (&self.library, &self.video) else { return };
        let Some(path) = library.adjacent(&v.path, step).map(|e| e.path.clone()) else { return };
        self.open(&path, ctx, frame);
    }

    /// Jumps to second `t`.
    fn seek(&mut self, t: f64, ctx: &egui::Context, frame: &eframe::Frame) {
        let (Some(v), Some(rs)) = (&mut self.video, frame.wgpu_render_state()) else { return };
        // it plays: an error of before, a disk that was away, is over
        self.error = v.seek(t, ctx, rs).err();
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
                ui.colored_label(crate::theme::colors().warning, tr!("app-clear-keyframes-question", count = count));
                widgets::buttons_row(ui, |ui| {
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
            self.error = None;
        } else {
            v.pause();
        }
    }

    /// The files to open, which wait for the first frame.
    fn first_frame(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if std::mem::take(&mut self.restore_pending) {
            self.restore(ctx, frame);
        }
        if let Some(p) = self.open_pending.take() {
            if p.is_dir() {
                self.add_to_list(&[p], ctx);
            } else {
                self.open(&p, ctx, frame);
            }
        }
    }

    /// Takes the new images of the video, of the timeline and of the library.
    fn update_media(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        if let (Some(v), Some(rs)) = (&mut self.video, frame.wgpu_render_state()) {
            v.update(rs, if self.muted { 0.0 } else { self.volume });
            view360::set_color(rs, view360::Slot::Main, if self.color_compare { Default::default() } else { v.color });
            if v.is_playing() {
                ctx.request_repaint();
            }
            if v.take_interrupted() {
                self.error = Some(tr!("error-playback-interrupted"));
            }
        }
        self.update_follow();
        if let Some(l) = &mut self.library {
            // back from another program, which may have moved some files
            if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
                l.check();
            }
            l.update(ctx);
            let copies = l.take_copies();
            for (old, new) in copies.replaced {
                // the open video is the same, in the file that stays in the list
                if let Some(v) = self.video.as_mut().filter(|v| v.path == old) {
                    v.path = new.clone();
                    l.reveal = Some(new);
                }
            }
            if copies.left_out > 0 {
                self.copies_notice = Some((Instant::now(), copies.left_out));
            }
        }
        if let Some(f) = self.video.as_mut().and_then(|v| v.filmstrip.as_mut()) {
            f.update(ctx);
        }
        if let (Some(l), Some(v)) = (&mut self.library, &self.video)
            && let Some(image) = v.filmstrip.as_ref().and_then(|f| f.take_cover())
        {
            l.give_thumbnail(&v.path, image, ctx);
        }
    }

    fn error_panel(&self, ui: &mut egui::Ui) {
        if let Some(error) = &self.error {
            egui::Panel::bottom("error").show(ui, |ui| {
                ui.reset_style();
                ui.colored_label(crate::theme::colors().error, error);
            });
        }
    }

    /// Saves keyframes and color adjustments of the video, shortly after their last change.
    fn save_video_edits(&mut self, ctx: &egui::Context) {
        // these windows come first: they can change the keyframes
        self.clear_keyframes_window(ctx);
        self.paste_window(ctx);
        if let Some(v) = &mut self.video {
            if let Some(wait) = v.save_keyframes_if_due() {
                ctx.request_repaint_after(wait);
            }
            if let Some(wait) = v.save_color_if_due() {
                ctx.request_repaint_after(wait);
            }
            if let Some(wait) = v.save_marks_if_due() {
                ctx.request_repaint_after(wait);
            }
            if let Some(wait) = v.save_speeds_if_due() {
                ctx.request_repaint_after(wait);
            }
            self.export.color = v.color;
        }
    }

    /// Quitting stops an export or a copy from the camera: it asks first, as closing their windows does.
    fn quit_window(&mut self, ctx: &egui::Context) {
        let (exporting, copying) = (self.is_exporting(), self.import.is_copying());
        // they may end while it asks
        self.confirm_quit &= exporting || copying;
        if !self.confirm_quit {
            return;
        }
        egui::Window::new(tr!("menu-file-quit"))
            .id(egui::Id::unique("quit"))
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                if exporting {
                    ui.colored_label(crate::theme::colors().warning, tr!("export-stop-question"));
                }
                if copying {
                    ui.colored_label(crate::theme::colors().warning, tr!("import-stop-question"));
                }
                widgets::buttons_row(ui, |ui| {
                    if ui.button(tr!("common-yes-stop")).clicked() {
                        self.quit = true;
                        self.confirm_quit = false;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button(tr!("common-no")).clicked() {
                        self.confirm_quit = false;
                    }
                });
            });
    }

    /// The windows over the main one, those that are open.
    fn windows(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        self.quit_window(ctx);
        self.settings_window(ctx);
        self.color_window(ctx);
        self.camera_window(ctx);
        self.video_info_panel(ctx);
        self.about_window(ctx);
        self.import_window(ctx, frame);
        // the Export window belongs to the video it was opened for
        if self.export.open && self.video.is_none() {
            self.export.open = false;
        }
        let rs = frame.wgpu_render_state();
        self.export.show(ctx, &self.view, rs, self.video.as_mut());
        let listed = self.library.iter().flat_map(|l| l.part(false));
        self.batch.show(ctx, listed, rs, self.video.as_mut());
        // it rests during an export
        if !self.is_exporting()
            && let (Some(v), Some(rs)) = (&mut self.video, rs)
        {
            match v.wake(ctx, rs) {
                Ok(true) => self.error = None,
                Ok(false) => {}
                Err(e) => self.error = Some(e),
            }
        }
    }

    fn is_exporting(&self) -> bool {
        self.export.is_running() || self.batch.is_running()
    }
}

impl eframe::App for Gyrex {
    /// Unlike `ui`, called also while the window is minimized: there too quitting must ask.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let working = self.export.is_working() || self.batch.is_running() || self.import.is_copying();
        self.quit |= crate::system::is_terminating();
        if working && !self.quit && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            // the question must be seen
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            self.confirm_quit = true;
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.maximize.update(&ctx);
        self.first_frame(&ctx, frame);
        self.update_media(&ctx, frame);

        let mut asked = Asked { command: menu::read_shortcuts(&ctx), ..Default::default() };
        // files dragged onto the window
        let dropped: Vec<PathBuf> =
            ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect());
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());

        crate::theme::divide_panels(ui);
        self.menu_bar(ui, &mut asked);
        self.bottom_panel(ui, &mut asked);
        self.error_panel(ui);
        let exporting = self.is_exporting();
        self.library_panel(ui, hovering, exporting, &mut asked);
        // during an export the player is paused and not drawn: the GPU is left to the export
        // (drawing the player at the same time slowed the export down several times)
        if exporting && let Some(v) = &mut self.video {
            v.pause();
        }
        self.progress_bar(ui, exporting, &mut asked);
        self.video_area(ui, hovering, exporting, &mut asked);
        self.playback_keys(&ctx, frame, &mut asked);

        self.carry_out(asked, &dropped, exporting, &ctx, frame);
        self.save_video_edits(&ctx);
        self.windows(&ctx, frame);
        self.sync_settings(&ctx);
    }

    fn on_exit(&mut self) {
        self.keep_follow();
        if let Some(v) = &mut self.video {
            v.save_keyframes();
            v.save_color();
            v.save_marks();
            v.save_speeds();
        }
        self.settings = self.current_settings();
        self.save_settings();
        if crate::media::stuck::is_drawing_stuck() {
            // SAFETY: ends the program at once. Everything is saved, and closing the window would wait for
            // the graphics card, which does not answer.
            unsafe { libc::_exit(0) }
        }
    }
}
