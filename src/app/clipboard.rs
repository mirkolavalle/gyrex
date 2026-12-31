//! Copy and paste of the keyframes, also from one video to another; the ready-made moves are pasted too.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;

use super::widgets::buttons_row;
use super::{Gyrex, overlays, timeline};
use crate::reframe::{Keyframe, Keyframes};
use crate::{theme, tr};

/// How long the notices stay: that something was copied, how to use a move, and that something could not be
/// pasted.
const SHORT: Duration = Duration::from_secs(5);
const MEDIUM: Duration = Duration::from_secs(8);
const LONG: Duration = Duration::from_secs(20);

#[derive(Default)]
pub(super) struct Clipboard {
    /// In order of time; they stay until the next copy.
    copied: Vec<Keyframe>,
    /// Keyframes that would replace others: asking for confirmation.
    waiting: Option<Pasting>,
    /// What to say over the video, and until when.
    notice: Option<(Instant, String)>,
}

/// Keyframes about to be written: pasted, or a ready-made move.
struct Pasting {
    video: PathBuf,
    /// At their new times.
    points: Vec<Keyframe>,
    /// How many would be after the end of the video.
    left_out: usize,
    /// The number of the stretch, for a move.
    stretch: Option<u32>,
}

impl Pasting {
    /// How many keyframes it replaces.
    fn count_replaced(&self, keyframes: &Keyframes) -> usize {
        match self.stretch {
            Some(stretch) => keyframes.count_replaced(stretch, &self.points),
            None => keyframes.count_under(&self.points),
        }
    }
}

impl Clipboard {
    /// How many keyframes can be pasted.
    pub(super) fn len(&self) -> usize {
        self.copied.len()
    }

    fn say(&mut self, text: String, time: Duration) {
        self.notice = Some((Instant::now() + time, text));
    }
}

impl Gyrex {
    /// Copies the keyframe at second `t` (`None` = the one shown).
    pub(super) fn copy_keyframe(&mut self, t: Option<f64>, ctx: &egui::Context) {
        let Some(v) = &self.video else { return };
        let index = v.keyframes.nearest_within(t.unwrap_or(v.position), timeline::HERE);
        match index.and_then(|i| v.keyframes.get(i)) {
            Some(k) => self.copy(vec![*k], ctx),
            None => self.clipboard.say(tr!("keyframes-none-here"), SHORT),
        }
    }

    pub(super) fn copy_all_keyframes(&mut self, ctx: &egui::Context) {
        if let Some(v) = self.video.as_ref().filter(|v| !v.keyframes.is_empty()) {
            self.copy(v.keyframes.as_slice().to_vec(), ctx);
        }
    }

    fn copy(&mut self, keyframes: Vec<Keyframe>, ctx: &egui::Context) {
        let text = tr!("keyframes-copied", count = keyframes.len());
        // with an empty system clipboard Ctrl+V would not even arrive here
        ctx.copy_text(format!("Gyrex: {text}"));
        self.clipboard.say(text, SHORT);
        self.clipboard.copied = keyframes;
    }

    /// Pastes the copied keyframes, the first at second `t` (`None` = the one shown). One alone updates
    /// the keyframe that is there; many ask before replacing others.
    pub(super) fn paste_keyframes(&mut self, t: Option<f64>) {
        let Some(v) = &self.video else { return };
        let t = t.unwrap_or(v.position);
        // exactly on the keyframe that is there, if any
        let t = v.keyframes.nearest_within(t, timeline::HERE).and_then(|i| v.keyframes.get(i)).map_or(t, |k| k.time);
        let points = Keyframes::placed(&self.clipboard.copied, t, v.duration.unwrap_or(f64::INFINITY));
        let pasting = Pasting { video: v.path.clone(), left_out: self.clipboard.len() - points.len(), points, stretch: None };
        if self.clipboard.len() > 1 && v.keyframes.count_under(&pasting.points) > 0 {
            self.clipboard.waiting = Some(pasting);
        } else {
            self.paste(pasting);
        }
    }

    /// Like `paste_keyframes`, for the keyframes of a ready-made move.
    pub(super) fn write_move(&mut self, stretch: u32, points: Vec<Keyframe>) {
        let Some(v) = &self.video else { return };
        let pasting = Pasting { video: v.path.clone(), points, left_out: 0, stretch: Some(stretch) };
        if pasting.count_replaced(&v.keyframes) > 0 {
            self.clipboard.waiting = Some(pasting);
        } else {
            self.paste(pasting);
        }
    }

    /// Something to say over the video, for a while.
    pub(super) fn say(&mut self, text: String) {
        self.clipboard.say(text, LONG);
    }

    fn paste(&mut self, pasting: Pasting) {
        let (Some(v), Some(first)) = (&mut self.video, pasting.points.first()) else { return };
        if (first.time - v.position).abs() <= timeline::HERE {
            v.free_view = false;
        }
        match pasting.stretch {
            Some(stretch) => v.keyframes.write_stretch(stretch, pasting.points),
            None => v.keyframes.paste(&pasting.points),
        }
        v.keyframes_changed();
        if pasting.stretch.is_some() {
            self.clipboard.say(tr!("move-added"), MEDIUM);
        }
        if pasting.left_out > 0 {
            self.clipboard.say(tr!("keyframes-left-out", count = pasting.left_out), LONG);
        }
    }

    /// Asks before replacing the keyframes that are where others are pasted.
    pub(super) fn paste_window(&mut self, ctx: &egui::Context) {
        let Some(waiting) = self.clipboard.waiting.take() else { return };
        let Some(v) = self.video.as_ref().filter(|v| v.path == waiting.video) else { return };
        let count = waiting.count_replaced(&v.keyframes);
        let (title, question) = match waiting.stretch {
            Some(_) => (tr!("app-move-title"), tr!("app-move-question", count = count)),
            None => (tr!("app-paste-keyframes-title"), tr!("app-paste-keyframes-question", count = count)),
        };
        let mut answer = None;
        egui::Window::new(title)
            .id(egui::Id::unique("paste keyframes"))
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.colored_label(theme::colors().warning, question);
                buttons_row(ui, |ui| {
                    if ui.button(tr!("app-paste-keyframes-yes")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(tr!("common-no")).clicked() {
                        answer = Some(false);
                    }
                });
            });
        match answer {
            Some(true) => self.paste(waiting),
            Some(false) => {}
            None => self.clipboard.waiting = Some(waiting),
        }
    }

    /// What was copied, or could not be pasted, at the bottom of the video.
    pub(super) fn clipboard_notice(&mut self, ui: &egui::Ui, rect: egui::Rect) {
        let Some((until, text)) = &self.clipboard.notice else { return };
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.clipboard.notice = None;
            return;
        }
        ui.ctx().request_repaint_after(left);
        let area = egui::Area::new(egui::Id::unique("clipboard notice")).pivot(egui::Align2::LEFT_BOTTOM);
        let area = area.fixed_pos(rect.left_bottom() + egui::vec2(12.0, -12.0 - overlays::STRIP_HEIGHT));
        // the icon, the × and the margins
        if overlays::notice(ui, area, (rect.width() - 100.0).clamp(120.0, 340.0), text.clone()) {
            self.clipboard.notice = None;
        }
    }
}
