//! Timeline: a strip of thumbnails under the view, with a thin overview bar on top.
//! Click to jump, drag to scroll (with the keyframe preview); Ctrl+wheel zooms around the
//! pointer, the wheel moves along; the overview shows (and moves) the visible part, a double
//! click on it shows the whole video again. It carries the export range (I/O) and, in a thin
//! lane under the thumbnails, the reframing keyframes (diamonds).

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use eframe::egui;

use crate::insta360::lenses::Lenses;
use crate::playback::format_time;
use crate::media::background::{FrameServer, Priority};
use crate::media::thumbnail;
use crate::reframe::{Curve, Keyframes};
use crate::tr;

/// Thumbnails are computed on a grid of this step (seconds), about one per X2 keyframe.
const GRID: f64 = 0.5;
/// Thumbnails computed at the start, evenly spread, so the whole video is covered at once.
const INITIAL: usize = 64;
/// How many of those come before the thumbnails of the library.
const FIRST: usize = 16;
/// Size of a thumbnail (16:9).
const THUMB: [usize; 2] = [96, 54];
/// Shortest part of the video the strip can show (most zoomed in), seconds.
const MIN_LENGTH: f64 = 10.0;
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
/// Half-size of a keyframe diamond (normal, under the pointer).
const DIAMOND: f32 = 5.5;
const DIAMOND_HOVER: f32 = 7.5;
/// A keyframe this close (seconds, about one frame) to the position is "here": a jump to a
/// keyframe lands on the first frame at or after its time, up to one frame later.
pub const HERE: f64 = 0.04;

/// Colour of the export range (I/O), distinct from the blue of selections.
pub const RANGE_COLOR: egui::Color32 = egui::Color32::from_rgb(240, 170, 40);
/// Colour of the reframing keyframes: mint/teal, distinct from the amber range and from the
/// blue of selections.
pub const KEYFRAME_COLOR: egui::Color32 = egui::Color32::from_rgb(90, 225, 200);

/// Name of a curve (menus).
pub fn curve_label(curve: Curve) -> String {
    match curve {
        Curve::Smooth => tr!("timeline-curve-smooth"),
        Curve::Linear => tr!("timeline-curve-linear"),
        Curve::EaseIn => tr!("timeline-curve-ease-in"),
        Curve::EaseOut => tr!("timeline-curve-ease-out"),
        Curve::Quick => tr!("timeline-curve-quick"),
        Curve::Cut => tr!("timeline-curve-cut"),
        Curve::Continuous => tr!("timeline-curve-continuous"),
        Curve::Back => tr!("timeline-curve-back"),
        Curve::Elastic => tr!("timeline-curve-elastic"),
        Curve::ContinuousElastic => tr!("timeline-curve-continuous-elastic"),
    }
}

const CURVES: [Curve; 10] =
    [Curve::Smooth, Curve::Linear, Curve::EaseIn, Curve::EaseOut, Curve::Quick, Curve::Cut, Curve::Continuous, Curve::Back, Curve::Elastic, Curve::ContinuousElastic];

/// What the context menu of a diamond asked.
enum KeyAction {
    Goto,
    Remove,
    SetCurve(Curve),
}

/// Grid key of second `t`.
fn key(t: f64) -> i64 {
    (t / GRID).round() as i64
}

/// Thumbnails of one video, computed in the background on demand.
pub struct Filmstrip {
    images: BTreeMap<i64, egui::TextureHandle>,
    found: Receiver<(i64, egui::ColorImage)>,
    /// Keys the strip needs now (visible and missing), most urgent first.
    wanted: Arc<Mutex<Vec<i64>>>,
    stop: Arc<AtomicBool>,
    /// Thumbnail of the video for the library, from its first frame.
    cover: Receiver<egui::ColorImage>,
    /// The first thumbnails, those spread over the whole strip, are done.
    covered: Arc<AtomicBool>,
}

impl Filmstrip {
    /// Starts computing the thumbnails of the video of `frames` (`wake` is called for each one).
    pub fn start(frames: FrameServer, duration: f64, lenses: Lenses, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let (sender, found) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        let wanted: Arc<Mutex<Vec<i64>>> = Arc::default();
        let (stopped, asked) = (Arc::clone(&stop), Arc::clone(&wanted));
        let (cover_sender, cover) = mpsc::channel();
        let covered = Arc::new(AtomicBool::new(false));
        let first_done = Arc::clone(&covered);
        let last = key(duration).max(0);
        let initial: Vec<i64> = coarse_to_fine(INITIAL)
            .into_iter()
            .map(|i| key((i as f64 + 0.5) / INITIAL as f64 * duration))
            .collect();
        thread::Builder::new()
            .name("filmstrip".into())
            .spawn(move || {
                match frames.keyframe(Priority::Timeline, 0.0) {
                    Ok(Some(frame)) => {
                        let _ = cover_sender.send(thumbnail::from_frame(&frame, &lenses, [thumbnail::WIDTH, thumbnail::HEIGHT]));
                        wake();
                    }
                    Ok(None) => {}
                    Err(e) => eprintln!("thumbnail: {e}"),
                }
                let mut done = HashSet::new();
                while !stopped.load(Ordering::Relaxed) {
                    // first what the strip shows now, then the spread ones
                    let next = asked.lock().unwrap().iter().copied().find(|k| !done.contains(k));
                    let next = next.or_else(|| initial.iter().copied().find(|k| !done.contains(k)));
                    if (done.len() >= FIRST || next.is_none()) && !first_done.swap(true, Ordering::Relaxed) {
                        wake();
                    }
                    let Some(k) = next else {
                        thread::sleep(Duration::from_millis(40));
                        continue;
                    };
                    let t = (k.clamp(0, last) as f64 * GRID).min((duration - 0.05).max(0.0));
                    // what is on screen is covered first, coarsely: then others can go ahead
                    let priority = if done.len() < FIRST { Priority::Timeline } else { Priority::TimelineRest };
                    done.insert(k);
                    match frames.keyframe(priority, t) {
                        Ok(Some(frame)) => {
                            let image = thumbnail::from_frame(&frame, &lenses, THUMB);
                            if sender.send((k, image)).is_err() {
                                return;
                            }
                            wake();
                        }
                        Ok(None) => {}
                        Err(e) => eprintln!("filmstrip: {e}"),
                    }
                }
            })
            .map_err(|e| format!("could not start the filmstrip thread: {e}"))?;
        Ok(Self { images: BTreeMap::new(), found, wanted, stop, cover, covered })
    }

    /// Turns the thumbnails that arrived into textures.
    pub fn update(&mut self, ctx: &egui::Context) {
        while let Ok((k, image)) = self.found.try_recv() {
            let texture = ctx.load_texture(format!("frame {k}"), image, egui::TextureOptions::LINEAR);
            self.images.insert(k, texture);
        }
    }

    /// The thumbnail of the video for the library, once, when it is ready.
    pub fn take_cover(&self) -> Option<egui::ColorImage> {
        self.cover.try_recv().ok()
    }

    /// Whether the thumbnail of the video and the first ones of the strip are done.
    pub fn covered(&self) -> bool {
        self.covered.load(Ordering::Relaxed)
    }

    /// Tells the thread which thumbnails are needed now (replaces the previous request).
    fn request(&self, keys: Vec<i64>) {
        *self.wanted.lock().unwrap() = keys;
    }

    fn has(&self, k: i64) -> bool {
        self.images.contains_key(&k)
    }

    /// The thumbnail closest to second `t` among those ready.
    fn nearest(&self, t: f64) -> Option<&egui::TextureHandle> {
        let k = key(t);
        let before = self.images.range(..=k).next_back();
        let after = self.images.range(k..).next();
        match (before, after) {
            (Some(b), Some(a)) => Some(if k - b.0 <= a.0 - k { b.1 } else { a.1 }),
            (b, a) => b.or(a).map(|(_, texture)| texture),
        }
    }
}

impl Drop for Filmstrip {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Indices from coarse to fine (0, 32, 16, 48, 8, …): the strip fills evenly from the start.
fn coarse_to_fine(n: usize) -> Vec<usize> {
    let mut order = Vec::with_capacity(n);
    let mut done = vec![false; n];
    let mut step = n.next_power_of_two();
    while step > 0 {
        for i in (0..n).step_by(step) {
            if !done[i] {
                done[i] = true;
                order.push(i);
            }
        }
        step /= 2;
    }
    order
}

/// The part of the video shown by the strip (per video; the default is the whole video).
#[derive(Clone, Copy, Debug, Default)]
pub struct Zoom {
    start: f64,
    /// Seconds shown; `None` = the whole video.
    length: Option<f64>,
    /// Until when (egui time) the "Ctrl + wheel" hint stays on the strip.
    hint_until: f64,
}

impl Zoom {
    /// (start, length) shown, kept inside the video.
    fn window(&self, duration: f64) -> (f64, f64) {
        let length = self.length.unwrap_or(duration).clamp(MIN_LENGTH.min(duration), duration);
        (self.start.clamp(0.0, (duration - length).max(0.0)), length)
    }

    /// Zooms by `factor` (> 1 = closer) keeping second `anchor` at the same place on screen.
    pub fn zoom_around(&mut self, factor: f64, anchor: f64, duration: f64) {
        let (start, length) = self.window(duration);
        let fraction = if length > 0.0 { ((anchor - start) / length).clamp(0.0, 1.0) } else { 0.5 };
        let new_length = length / factor;
        self.set(anchor - fraction * new_length, new_length, duration);
    }

    /// Whether only a part of the video is shown.
    pub fn is_zoomed(&self) -> bool {
        self.length.is_some()
    }

    fn set(&mut self, start: f64, length: f64, duration: f64) {
        if length >= duration * 0.999 {
            *self = Self::default();
        } else {
            let length = length.max(MIN_LENGTH.min(duration));
            self.length = Some(length);
            self.start = start.clamp(0.0, (duration - length).max(0.0));
        }
    }
}

/// What happened on the timeline.
pub struct Interaction {
    /// The strip of thumbnails (click to jump, drag to scroll).
    pub response: egui::Response,
    /// Time under the pointer while it is pressed or released on the strip.
    pub pointer_time: Option<f64>,
    /// New position of the range start / end, while their handle is dragged.
    pub drag_in: Option<f64>,
    pub drag_out: Option<f64>,
    /// A keyframe was clicked or "Go to keyframe" chosen: jump to this second.
    pub keyframe_seek: Option<f64>,
    /// The keyframes were changed (moved, removed, curve) and must be saved.
    pub keyframes_changed: bool,
}

/// Draws the timeline for a video of `duration` seconds: position marker at `shown`, export
/// range `range` (start, end) with draggable ends. While `follow` (playing), the visible part
/// keeps the position in view. The keyframes are drawn in the lane under the strip, and edited
/// there (drag = move in time, click = jump, right click = menu).
#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &mut egui::Ui,
    strip: Option<&Filmstrip>,
    zoom: &mut Zoom,
    duration: f64,
    shown: f64,
    range: Option<(f64, f64)>,
    follow: bool,
    keyframes: &mut Keyframes,
) -> Interaction {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), HEIGHT), egui::Sense::hover());
    let overview_rect = egui::Rect::from_x_y_ranges(rect.x_range(), rect.top()..=rect.top() + OVERVIEW_HEIGHT);
    let strip_rect = egui::Rect::from_x_y_ranges(
        rect.x_range(),
        (overview_rect.bottom() + GAP)..=(overview_rect.bottom() + GAP + STRIP_HEIGHT),
    );
    let lane_rect = egui::Rect::from_x_y_ranges(rect.x_range(), (rect.bottom() - LANE_HEIGHT)..=rect.bottom());
    let overview = ui.interact(overview_rect, ui.scope_id().with("overview"), egui::Sense::click_and_drag());
    let response = ui.interact(strip_rect, ui.scope_id().with("strip"), egui::Sense::click_and_drag());
    let empty = |response| Interaction {
        response,
        pointer_time: None,
        drag_in: None,
        drag_out: None,
        keyframe_seek: None,
        keyframes_changed: false,
    };
    if duration <= 0.0 {
        return empty(response);
    }

    // zoom (Ctrl+wheel, around the pointer) and moving along (wheel), over the strip
    let (mut start, mut length) = zoom.window(duration);
    if let Some(pos) = response.hover_pos() {
        let (zoom_delta, scroll) = ui.input(|i| (i.zoom_delta(), i.smooth_scroll_delta));
        let fraction = ((pos.x - strip_rect.left()) / strip_rect.width()) as f64;
        if zoom_delta != 1.0 {
            let anchor = start + fraction * length;
            let new_length = length / zoom_delta as f64;
            zoom.set(anchor - fraction * new_length, new_length, duration);
        }
        let along = (scroll.x + scroll.y) as f64;
        if along != 0.0 && zoom.length.is_some() {
            zoom.set(start - along / strip_rect.width() as f64 * length, length, duration);
        }
    }
    // the overview: click or drag centres the visible part there; double click = whole video
    if overview.double_clicked() {
        *zoom = Zoom::default();
    } else if (overview.dragged() || overview.clicked())
        && let Some(pos) = overview.interact_pointer_pos()
    {
        let t = ((pos.x - overview_rect.left()) / overview_rect.width()) as f64 * duration;
        zoom.set(t - length / 2.0, length, duration);
    }
    if overview.hovered() {
        overview.clone().on_hover_text(tr!("timeline-overview-hint"));
    }
    let now = ui.input(|i| i.time);
    if response.hovered() && !zoom.is_zoomed() && ui.input(|i| i.smooth_scroll_delta != egui::Vec2::ZERO) {
        // the wheel alone does nothing on the whole video: say how to zoom (shown for a moment)
        zoom.hint_until = now + 1.5;
    }
    // while playing, keep the position in view ("turn the page" at the right edge)
    (start, length) = zoom.window(duration);
    if follow && zoom.length.is_some() && (shown < start || shown > start + length * 0.98) {
        zoom.set(shown - length * 0.02, length, duration);
        (start, length) = zoom.window(duration);
    }

    let time_at = |x: f32| (start + ((x - strip_rect.left()) / strip_rect.width()) as f64 * length).clamp(0.0, duration);
    let x_of = |t: f64| strip_rect.left() + ((t - start) / length) as f32 * strip_rect.width();
    let pointer_time = response.interact_pointer_pos().map(|p| time_at(p.x));

    // handles of the range: registered after the strip, so they win where they overlap
    let mut drag_in = None;
    let mut drag_out = None;
    let mut handles = Vec::new();
    if let Some((a, b)) = range {
        for (end, t) in [(0, a), (1, b)] {
            let x = x_of(t);
            if x < strip_rect.left() - 1.0 || x > strip_rect.right() + 1.0 {
                continue; // outside the visible part
            }
            // the whole height near the end, slightly more towards the inside of the range
            let inward = if end == 0 { 1.0 } else { -1.0 };
            let area = egui::Rect::from_x_y_ranges((x - 8.0 + 4.0 * inward)..=(x + 8.0 + 4.0 * inward), strip_rect.y_range());
            let r = ui.interact(area, ui.scope_id().with(("range end", end)), egui::Sense::drag());
            if r.hovered() || r.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if r.dragged()
                && let Some(p) = r.interact_pointer_pos()
            {
                // a handle stops at the other one (no swapping while dragging)
                let t = time_at(p.x);
                if end == 0 {
                    drag_in = Some(t.min(b));
                } else {
                    drag_out = Some(t.max(a));
                }
            }
            handles.push((x, end == 0, r.hovered() || r.dragged()));
        }
    }

    // keyframe diamonds in the lane (separate from the strip: no click-to-seek conflict, and
    // the strip's own context menu does not open on them). Drag = move, click = jump.
    let mut keyframe_seek = None;
    let mut keyframes_changed = false;
    let mut diamonds: Vec<(usize, f32, bool)> = Vec::new(); // index, x, active
    let mut dragging_time = None;
    let mut action: Option<(usize, KeyAction)> = None;
    let snapshot: Vec<(f64, Curve)> = keyframes.iter().map(|k| (k.time, k.curve)).collect();
    let last = snapshot.len().saturating_sub(1);
    for (i, &(t, curve)) in snapshot.iter().enumerate() {
        let x = x_of(t);
        if x < lane_rect.left() - DIAMOND || x > lane_rect.right() + DIAMOND {
            continue; // outside the visible part
        }
        let area = egui::Rect::from_center_size(egui::pos2(x, lane_rect.center().y), egui::vec2(18.0, LANE_HEIGHT));
        let r = ui.interact(area, ui.scope_id().with(("punto chiave", i)), egui::Sense::click_and_drag());
        if r.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if r.hovered() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        if r.dragged()
            && let Some(p) = r.interact_pointer_pos()
            && let Some(new_time) = keyframes.move_to(i, time_at(p.x))
        {
            keyframes_changed = true;
            dragging_time = Some((new_time, x));
        }
        if r.clicked() {
            keyframe_seek = Some(t);
        }
        r.context_menu(|ui| {
            ui.weak(tr!("timeline-keyframe-at", time = format_time(t)));
            if ui.button(tr!("timeline-keyframe-go")).clicked() {
                action = Some((i, KeyAction::Goto));
                ui.close();
            }
            if ui.button(tr!("timeline-keyframe-remove")).clicked() {
                action = Some((i, KeyAction::Remove));
                ui.close();
            }
            ui.add_enabled_ui(i < last, |ui| {
                ui.menu_button(tr!("timeline-keyframe-curve"), |ui| {
                    for c in CURVES {
                        if ui.radio(curve == c, curve_label(c)).clicked() {
                            action = Some((i, KeyAction::SetCurve(c)));
                            ui.close();
                        }
                    }
                });
            });
        });
        diamonds.push((i, x, r.hovered() || r.dragged()));
    }
    match action {
        Some((i, KeyAction::Goto)) => keyframe_seek = snapshot.get(i).map(|k| k.0),
        Some((i, KeyAction::Remove)) => {
            keyframes.remove(i);
            keyframes_changed = true;
        }
        Some((i, KeyAction::SetCurve(c))) => {
            keyframes.set_curve(i, c);
            keyframes_changed = true;
        }
        None => {}
    }

    if !ui.is_rect_visible(rect) {
        return Interaction { response, pointer_time, drag_in, drag_out, keyframe_seek, keyframes_changed };
    }

    draw_overview(ui, overview_rect, duration, (start, length), shown, range);

    // thumbnails: one tile per thumbnail width; missing ones asked to the thread, from the centre
    let painter = ui.painter_at(strip_rect);
    painter.rect_filled(strip_rect, 4.0, egui::Color32::from_gray(22));
    let tiles_rect = strip_rect.shrink2(egui::vec2(0.0, 3.0));
    let tile_width = tiles_rect.height() * THUMB[0] as f32 / THUMB[1] as f32;
    let tiles = (tiles_rect.width() / tile_width).ceil() as usize;
    let middle_time = start + length / 2.0;
    let mut missing: Vec<(f64, i64)> = Vec::new();
    for k in 0..tiles {
        let left = tiles_rect.left() + k as f32 * tile_width;
        let tile = egui::Rect::from_min_size(egui::pos2(left, tiles_rect.top()), egui::vec2(tile_width, tiles_rect.height()));
        let middle = time_at(left + tile_width / 2.0);
        if let Some(s) = strip
            && !s.has(key(middle))
        {
            missing.push(((middle - middle_time).abs(), key(middle)));
        }
        match strip.and_then(|s| s.nearest(middle)) {
            Some(texture) => {
                let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                painter.image(texture.id(), tile.shrink(0.5), uv, egui::Color32::WHITE);
            }
            None => {
                painter.rect_filled(tile.shrink(0.5), 0.0, egui::Color32::from_gray(40));
            }
        }
    }
    if let Some(s) = strip {
        missing.sort_by(|a, b| a.0.total_cmp(&b.0));
        s.request(missing.into_iter().map(|(_, k)| k).collect());
    }

    // export range: darker outside and a band on top (its ends are drawn after the position
    // marker, so they stay visible when they are at the same place)
    if let Some((a, b)) = range {
        let (xa, xb) = (x_of(a).max(strip_rect.left()), x_of(b).min(strip_rect.right()));
        let shade = egui::Color32::from_black_alpha(150);
        painter.rect_filled(egui::Rect::from_x_y_ranges(strip_rect.left()..=xa, strip_rect.y_range()), 0.0, shade);
        painter.rect_filled(egui::Rect::from_x_y_ranges(xb..=strip_rect.right(), strip_rect.y_range()), 0.0, shade);
        if xa < xb {
            let band = egui::Rect::from_x_y_ranges(xa..=xb, strip_rect.top()..=strip_rect.top() + 4.0);
            painter.rect_filled(band, 0.0, RANGE_COLOR);
        }
    }

    // where the pointer is: a faint line and the time
    if let Some(pos) = response.hover_pos() {
        painter.vline(pos.x, strip_rect.y_range(), egui::Stroke::new(1.0, egui::Color32::from_white_alpha(90)));
        response.clone().on_hover_text_at_pointer(format_time(time_at(pos.x)));
    }

    // position marker: white line with a small triangle on top
    let x = x_of(shown);
    painter.vline(x, strip_rect.y_range(), egui::Stroke::new(2.0, egui::Color32::WHITE));
    let top = strip_rect.top();
    painter.add(egui::Shape::convex_polygon(
        vec![egui::pos2(x - 6.0, top), egui::pos2(x + 6.0, top), egui::pos2(x, top + 7.0)],
        egui::Color32::WHITE,
        egui::Stroke::NONE,
    ));

    // ends of the range as brackets: "[" at the start, "]" at the end, wings towards the inside
    for (x, is_start, active) in handles {
        let width = if active { 4.0 } else { 3.0 };
        let wing = if active { 12.0 } else { 9.0 };
        let inward = if is_start { 1.0 } else { -1.0 };
        let bar = egui::Rect::from_x_y_ranges((x - width / 2.0)..=(x + width / 2.0), strip_rect.y_range());
        painter.rect_filled(bar, 1.0, RANGE_COLOR);
        for y in [strip_rect.top(), strip_rect.bottom() - width] {
            let (x0, x1) = (x, x + inward * wing);
            let flag = egui::Rect::from_x_y_ranges(x0.min(x1)..=x0.max(x1), y..=y + width);
            painter.rect_filled(flag, 1.0, RANGE_COLOR);
        }
    }

    // keyframe lane: segments (thin line: dashed = hard cut, brighter and thicker = continuous),
    // then the diamonds; white fill = the position is on that keyframe
    let lane = ui.painter_at(lane_rect);
    lane.rect_filled(lane_rect, 3.0, egui::Color32::from_gray(26));
    let cy = lane_rect.center().y;
    for pair in keyframes.as_slice().windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let (xa, xb) = (x_of(a.time), x_of(b.time));
        if xb < lane_rect.left() || xa > lane_rect.right() {
            continue;
        }
        let points = [egui::pos2(xa, cy), egui::pos2(xb, cy)];
        match a.curve {
            Curve::Cut => {
                let stroke = egui::Stroke::new(1.5, KEYFRAME_COLOR.gamma_multiply(0.55));
                lane.extend(egui::Shape::dashed_line(&points, stroke, 4.0, 3.0));
            }
            Curve::Continuous | Curve::ContinuousElastic => {
                lane.line_segment(points, egui::Stroke::new(2.5, KEYFRAME_COLOR.gamma_multiply(0.9)));
            }
            _ => {
                lane.line_segment(points, egui::Stroke::new(1.5, KEYFRAME_COLOR.gamma_multiply(0.55)));
            }
        }
    }
    for (i, x, active) in diamonds {
        let on_it = keyframes.get(i).is_some_and(|k| (k.time - shown).abs() <= HERE);
        let h = if active { DIAMOND_HOVER } else { DIAMOND };
        let fill = if on_it { egui::Color32::WHITE } else { KEYFRAME_COLOR };
        lane.add(egui::Shape::convex_polygon(
            vec![egui::pos2(x - h, cy), egui::pos2(x, cy - h), egui::pos2(x + h, cy), egui::pos2(x, cy + h)],
            fill,
            egui::Stroke::new(1.0, egui::Color32::from_black_alpha(200)),
        ));
    }
    // time of the keyframe being dragged, above the lane (like the time under the pointer)
    if let Some((t, x)) = dragging_time {
        let galley = painter.layout_no_wrap(format_time(t), egui::FontId::proportional(13.0), egui::Color32::WHITE);
        let label = egui::Rect::from_center_size(
            egui::pos2(x.clamp(strip_rect.left() + 30.0, strip_rect.right() - 30.0), strip_rect.bottom() - 14.0),
            galley.size() + egui::vec2(12.0, 6.0),
        );
        painter.rect_filled(label, 4.0, egui::Color32::from_black_alpha(210));
        painter.galley(label.center() - galley.size() / 2.0, galley, egui::Color32::WHITE);
    }
    if now < zoom.hint_until {
        let galley = painter.layout_no_wrap(
            format!("{}  {}", egui_phosphor::regular::MAGNIFYING_GLASS_PLUS, tr!("timeline-zoom-hint")),
            egui::FontId::proportional(14.0),
            egui::Color32::WHITE,
        );
        let label = egui::Rect::from_center_size(strip_rect.center(), galley.size() + egui::vec2(20.0, 10.0));
        painter.rect_filled(label, 6.0, egui::Color32::from_black_alpha(200));
        painter.galley(label.center() - galley.size() / 2.0, galley, egui::Color32::WHITE);
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(zoom.hint_until - now));
    }
    Interaction { response, pointer_time, drag_in, drag_out, keyframe_seek, keyframes_changed }
}

/// The overview bar: the whole video, with the visible part, the range and the position.
fn draw_overview(
    ui: &egui::Ui,
    rect: egui::Rect,
    duration: f64,
    (start, length): (f64, f64),
    shown: f64,
    range: Option<(f64, f64)>,
) {
    let painter = ui.painter_at(rect);
    let x_of = |t: f64| rect.left() + (t / duration) as f32 * rect.width();
    painter.rect_filled(rect, 3.0, egui::Color32::from_gray(32));
    if let Some((a, b)) = range {
        let band = egui::Rect::from_x_y_ranges(x_of(a)..=x_of(b).max(x_of(a) + 1.0), rect.y_range());
        painter.rect_filled(band, 0.0, RANGE_COLOR.gamma_multiply(0.6));
    }
    let visible = egui::Rect::from_x_y_ranges(x_of(start)..=x_of(start + length), rect.y_range());
    painter.rect(
        visible,
        3.0,
        egui::Color32::from_white_alpha(40),
        egui::Stroke::new(1.0, egui::Color32::from_white_alpha(140)),
        egui::StrokeKind::Inside,
    );
    painter.vline(x_of(shown), rect.y_range(), egui::Stroke::new(2.0, egui::Color32::WHITE));
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn coarse_to_fine_covers_all_once() {
        let order = coarse_to_fine(INITIAL);
        assert_eq!(order.len(), INITIAL);
        assert_eq!(&order[..4], &[0, 32, 16, 48]);
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(sorted, (0..INITIAL).collect::<Vec<_>>());
    }

    /// The visible part stays inside the video; zooming all the way out means "whole video".
    #[test]
    fn zoom_window() {
        let mut z = Zoom::default();
        assert_eq!(z.window(600.0), (0.0, 600.0));
        z.set(590.0, 60.0, 600.0);
        assert_eq!(z.window(600.0), (540.0, 60.0));
        z.set(-5.0, 1.0, 600.0);
        assert_eq!(z.window(600.0), (0.0, MIN_LENGTH));
        z.set(0.0, 1000.0, 600.0);
        assert!(z.length.is_none());
    }
}
