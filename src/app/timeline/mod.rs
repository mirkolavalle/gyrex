//! Timeline: a strip of thumbnails under the view, with a thin overview bar on top.
//! Click to jump, drag to scroll (with the keyframe preview); Ctrl+wheel zooms around the
//! pointer, the wheel moves along; the overview shows (and moves) the visible part, a double
//! click on it shows the whole video again. It carries the export ranges (I/O) and, in a thin
//! lane under the thumbnails, the reframing keyframes (diamonds).
//!
//! `show` first reads the mouse, then draws. The parts: `zoom` (what is visible), `range`,
//! `keyframes`, `filmstrip` (the thumbnails) and `draw` (what only needs drawing).

mod curves;
mod draw;
mod filmstrip;
mod keyframes;
mod range;
mod zoom;

use eframe::egui;

use crate::marks::{Change, Range};
use crate::reframe::Keyframes;

pub use filmstrip::Filmstrip;
pub use keyframes::HERE;
pub use zoom::Zoom;

/// Heights: overview bar, gap, strip of thumbnails.
const OVERVIEW_HEIGHT: f32 = 8.0;
const GAP: f32 = 4.0;
const STRIP_HEIGHT: f32 = 60.0;
/// Overview bar + strip: the height of the Play button next to the timeline.
pub const BUTTON_HEIGHT: f32 = OVERVIEW_HEIGHT + GAP + STRIP_HEIGHT;
/// Lane of the reframing keyframes under the strip (fixed height).
const LANE_GAP: f32 = 2.0;
const LANE_HEIGHT: f32 = 14.0;
/// Height of the whole timeline on screen.
pub const HEIGHT: f32 = BUTTON_HEIGHT + LANE_GAP + LANE_HEIGHT;

/// What happened on the timeline.
pub struct Interaction {
    /// The strip of thumbnails (click to jump, drag to scroll).
    pub response: egui::Response,
    /// Time under the pointer while it is pressed or released on the strip.
    pub pointer_time: Option<f64>,
    /// New position of the start or end of a range, while its handle is dragged.
    pub dragged_end: Option<Change>,
    /// The handles of the ranges, each with the second of its range where the pointer is pressed.
    pub on_handles: Vec<(egui::Response, Option<f64>)>,
    /// A keyframe or the end of a range was clicked, or "Go to keyframe" chosen: jump to this second.
    pub seek_to: Option<f64>,
    /// The keyframes were changed (moved, removed, curve) and must be saved.
    pub keyframes_changed: bool,
    /// "Copy keyframe" was chosen on the one at this second.
    pub copy: Option<f64>,
    /// "Remove the followed path" was chosen, at this second.
    pub remove_followed: Option<f64>,
}

/// Which second is where on the strip (and on the lane, which is as wide).
#[derive(Clone, Copy)]
struct Scale {
    strip: egui::Rect,
    /// The visible part, seconds.
    start: f64,
    length: f64,
    duration: f64,
}

impl Scale {
    fn time_at(&self, x: f32) -> f64 {
        (self.start + ((x - self.strip.left()) / self.strip.width()) as f64 * self.length).clamp(0.0, self.duration)
    }

    fn x_of(&self, t: f64) -> f32 {
        self.strip.left() + ((t - self.start) / self.length) as f32 * self.strip.width()
    }
}

/// Draws the timeline for a video of `duration` seconds: position marker at `shown`, export
/// `ranges` with draggable ends. While `follow` (playing), the visible part
/// keeps the position in view. The keyframes are drawn in the lane under the strip, and edited
/// there (drag = move in time, click = jump, right click = menu). `followed`: the last
/// part of a subject being followed, not written yet as keyframes (from, to, score).
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    filmstrip: Option<&Filmstrip>,
    zoom: &mut Zoom,
    duration: f64,
    shown: f64,
    ranges: &[Range],
    follow: bool,
    keyframes: &mut Keyframes,
    followed: Option<(f64, f64, f32)>,
) -> Interaction {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), HEIGHT), egui::Sense::hover());
    let [overview_rect, strip_rect, lane_rect] = areas(rect);
    let overview = ui.interact(overview_rect, ui.scope_id().with("overview"), egui::Sense::click_and_drag());
    let response = ui.interact(strip_rect, ui.scope_id().with("strip"), egui::Sense::click_and_drag());
    let mut result =
        Interaction { response, pointer_time: None, dragged_end: None, on_handles: Vec::new(), seek_to: None, keyframes_changed: false, copy: None, remove_followed: None };
    if duration <= 0.0 {
        return result;
    }

    // the mouse
    zoom.wheel(ui, &result.response, duration);
    zoom.overview(overview, duration);
    if follow {
        zoom.follow(shown, duration);
    }
    let (start, length) = zoom.window(duration);
    let scale = Scale { strip: strip_rect, start, length, duration };
    result.pointer_time = result.response.interact_pointer_pos().map(|p| scale.time_at(p.x));
    // registered after the strip, so they win where they overlap
    let handles = range::handles(ui, &scale, ranges, &mut result);
    let lane = keyframes::edit(ui, lane_rect, &scale, keyframes, &mut result);

    // the drawing, from back to front
    if ui.is_rect_visible(rect) {
        draw::overview(ui, overview_rect, &scale, shown, ranges);
        draw::thumbnails(ui, &scale, filmstrip);
        range::draw_bands(ui, &scale, ranges);
        draw::pointer(ui, &scale, &result.response);
        draw::position(ui, &scale, shown);
        // after the position marker, to stay visible when they are at the same place
        range::draw_handles(ui, &scale, &handles);
        lane.draw(ui, lane_rect, &scale, keyframes, shown, followed);
        zoom.draw_hint(ui, strip_rect);
    }
    result
}

/// The timeline when there is no video: as high as the real one, with nothing on it.
pub fn show_empty(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), HEIGHT), egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        draw::empty(ui, areas(rect));
    }
}

/// Overview bar, strip of thumbnails and keyframe lane inside `rect`.
fn areas(rect: egui::Rect) -> [egui::Rect; 3] {
    let strip_top = rect.top() + OVERVIEW_HEIGHT + GAP;
    [
        rect.top()..=rect.top() + OVERVIEW_HEIGHT,
        strip_top..=strip_top + STRIP_HEIGHT,
        rect.bottom() - LANE_HEIGHT..=rect.bottom(),
    ]
    .map(|y| egui::Rect::from_x_y_ranges(rect.x_range(), y))
}
