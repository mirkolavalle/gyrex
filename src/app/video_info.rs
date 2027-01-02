//! Information on a video of the list: a small panel beside its row, opened by the icon that
//! appears under the mouse or by the menu of the right button.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::thread;

use eframe::egui;

use super::Gyrex;
use crate::i18n::decimal;
use crate::media::library::{Entry, FileDate, format_size};
use crate::media::video::{Details, fps_text};
use crate::playback::format_time;
use crate::{theme, tr};

/// Long names and folders go on a new line (points).
const WIDTH: f32 = 380.0;
const SPINNER: f32 = 24.0;

/// The panel, while it is open.
pub(super) struct VideoInfo {
    path: PathBuf,
    /// Row of the list it is about.
    row: egui::Rect,
    /// From the thread that reads the file.
    found: Receiver<Result<Details, String>>,
    details: Option<Result<Details, String>>,
}

impl VideoInfo {
    /// The file is read in the background: it may be on a slow card.
    fn open(path: &Path, row: egui::Rect, ctx: &egui::Context) -> Self {
        let (sender, found) = mpsc::channel();
        let (file, ctx) = (path.to_path_buf(), ctx.clone());
        let started = thread::Builder::new().name("video info".into()).spawn(move || {
            let _ = sender.send(Details::read(&file));
            ctx.request_repaint();
        });
        let details = started.err().map(|e| Err(e.to_string()));
        Self { path: path.to_path_buf(), row, found, details }
    }
}

impl Gyrex {
    /// Asked again for the same video, it closes.
    pub(super) fn open_video_info(&mut self, path: &Path, row: egui::Rect, ctx: &egui::Context) {
        let again = self.video_info.as_ref().is_some_and(|i| i.path == path);
        self.video_info = (!again).then(|| VideoInfo::open(path, row, ctx));
        ctx.request_repaint();
    }

    /// It closes with Esc or a click outside, and when its video leaves the list.
    pub(super) fn video_info_panel(&mut self, ctx: &egui::Context) {
        let Some(info) = &mut self.video_info else { return };
        if let Ok(details) = info.found.try_recv() {
            info.details = Some(details);
        }
        let entry = self.library.as_ref().and_then(|l| l.index_of(&info.path).map(|i| &l.entries[i]));
        let mut open = entry.is_some();
        if let Some(entry) = entry {
            // one for each video: the click that opens another one must not close it as a click outside
            let id = egui::Id::unique("video info").with(&info.path);
            egui::Popup::new(id, ctx.clone(), info.row, egui::LayerId::background())
                .open_bool(&mut open)
                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                .align(egui::RectAlign::RIGHT_START)
                .gap(6.0)
                .frame(egui::Frame::popup(&ctx.global_style()).inner_margin(12))
                .show(|ui| {
                    ui.set_max_width(WIDTH);
                    heading(ui, entry);
                    // then a spinner, and all the rest at once: lines that come one after the other
                    // look like a fault
                    match &info.details {
                        None if !entry.missing => {
                            let size = egui::vec2(ui.min_rect().width(), SPINNER + 8.0);
                            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                            let middle = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(SPINNER));
                            egui::Spinner::new().paint_at(ui, middle);
                        }
                        details => contents(ui, entry, details.as_ref()),
                    }
                });
        }
        if !open {
            self.video_info = None;
        }
    }
}

/// Names of the files and folder: known from the start.
fn heading(ui: &mut egui::Ui, entry: &Entry) {
    // the `_00_` file first
    for (path, _) in entry.files.iter().rev() {
        ui.strong(path.file_name().unwrap_or_default().to_string_lossy());
    }
    if let Some(folder) = entry.path.parent() {
        ui.weak(folder.display().to_string());
    }
    ui.add_space(4.0);
}

/// What is below, once the file has been read.
fn contents(ui: &mut egui::Ui, entry: &Entry, details: Option<&Result<Details, String>>) {
    let read = details.and_then(|d| d.as_ref().ok());
    egui::Grid::new("video info").num_columns(2).spacing([14.0, 5.0]).show(ui, |ui| {
        for (name, value) in lines(entry, read) {
            ui.weak(name);
            ui.label(value);
            ui.end_row();
        }
    });
    if entry.missing {
        ui.colored_label(theme::colors().warning, tr!("library-missing"));
    } else if let Some(Err(e)) = details {
        ui.colored_label(theme::colors().warning, e);
    }
}

/// Names and values; what is not known is left out.
fn lines(entry: &Entry, read: Option<&Details>) -> Vec<(String, String)> {
    let mut lines = Vec::new();
    let mut add = |name: String, value: Option<String>| lines.extend(value.map(|v| (name, v)));
    add(tr!("video-info-recorded"), entry.date.as_ref().map(FileDate::text));
    let duration = read.and_then(|d| d.duration).or(entry.duration).map(format_time);
    add(tr!("video-info-duration"), duration.map(|t| match read.and_then(|d| d.frames) {
        Some(n) => format!("{t} ({})", tr!("video-info-frames", count = n)),
        None => t,
    }));
    if let Some(d) = read {
        add(tr!("video-info-image"), d.size.map(|[w, h]| joined([Some(format!("{w}×{h}")), d.fps.map(fps_text)])));
        let bits = d.bits.map(|b| tr!("video-info-bits", bits = b));
        let rate = d.bit_rate.map(|r| format!("{:.0} Mbit/s", r as f64 / 1e6));
        add(tr!("video-info-encoding"), Some(joined([Some(d.codec.clone()), bits, rate])));
        add(tr!("video-info-audio"), Some(d.audio.as_ref().map_or_else(|| tr!("video-info-none"), |a| {
            let khz = decimal(f64::from(a.rate) / 1000.0, usize::from(a.rate % 1000 != 0));
            joined([Some(a.codec.clone()), Some(format!("{khz} kHz")), Some(tr!("video-info-channels", count = a.channels))])
        })));
    }
    if !entry.missing {
        let size = format_size(entry.bytes);
        add(tr!("video-info-size"), Some(if entry.files.len() > 1 { tr!("video-info-two-files", size = size) } else { size }));
        add(tr!("video-info-small"), Some(entry.small.as_ref().map_or_else(|| tr!("video-info-none"), |(_, bytes)| format_size(*bytes))));
    }
    if let Some((d, camera)) = read.and_then(|d| Some((d, d.camera.as_ref()?))) {
        let firmware = (!camera.firmware.is_empty()).then(|| format!("firmware {}", camera.firmware));
        add(tr!("video-info-camera"), Some(joined([Some(camera.model.clone()), firmware])));
        let gyroscope = if d.stabilization { tr!("video-info-gyroscope") } else { tr!("video-info-no-gyroscope") };
        add(tr!("video-info-stabilization"), Some(gyroscope));
    }
    lines
}

/// The known parts, separated by commas.
fn joined<const N: usize>(parts: [Option<String>; N]) -> String {
    parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
}
