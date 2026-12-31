//! Follow subject: drawing a box around it on the video, then showing it being followed. When it
//! ends, what was found becomes keyframes.

use eframe::egui::{self, Color32};
use egui_phosphor::regular as icons;

use super::Gyrex;
use super::overlays::STRIP_HEIGHT;
use crate::gpu::sight::Sight;
use crate::reframe::Framing;
use crate::reframe::follow::{Following, Request, Subject, Trust};
use crate::theme::trust_on_video;
use crate::tr;

/// A box with a side shorter than this is a click with an unsteady hand (points).
const SHORT_SIDE: f32 = 10.0;

/// The box while it is drawn; then its color shows how sure the search is.
const CHOOSING: Color32 = Color32::from_rgb(90, 169, 255);
/// Darkens the video outside the box while it is drawn.
const SHADE: Color32 = Color32::from_black_alpha(80);

/// What is being done with the subject.
pub(super) enum Follow {
    Choosing {
        /// The corner where the box began.
        from: Option<egui::Pos2>,
    },
    Following {
        job: Following,
        /// The player was stopped because the search is behind.
        waiting: bool,
    },
}

impl Gyrex {
    pub(super) fn is_following(&self) -> bool {
        matches!(self.follow, Some(Follow::Following { .. }))
    }

    pub(super) fn is_choosing(&self) -> bool {
        matches!(self.follow, Some(Follow::Choosing { .. }))
    }

    /// Whether the left button draws the box: with Ctrl it turns the view, unless the box is begun.
    pub(super) fn is_drawing(&self, ui: &egui::Ui) -> bool {
        matches!(self.follow, Some(Follow::Choosing { from }) if from.is_some() || !turning(ui))
    }

    /// The T key: chooses a subject; while one is followed, it ends there.
    pub(super) fn toggle_follow(&mut self) {
        match self.follow {
            None => self.choose_subject(),
            Some(Follow::Choosing { .. }) => self.follow = None,
            Some(Follow::Following { .. }) => self.end_follow(None),
        }
    }

    /// Stops the video, to draw a box around the subject.
    pub(super) fn choose_subject(&mut self) {
        let Some(v) = &mut self.video else { return };
        v.pause();
        self.follow = Some(Follow::Choosing { from: None });
    }

    /// Stops following at `until` (`None` = at the frame shown); outside the stretch nothing of it
    /// is cut.
    pub(super) fn end_follow(&mut self, until: Option<f64>) {
        let Some(Follow::Following { mut job, waiting }) = self.follow.take() else { return };
        let Some(v) = &mut self.video else { return };
        let until = until.or(Some(v.position)).filter(|t| job.contains(*t)).unwrap_or(job.written());
        job.write(&mut v.keyframes, until);
        v.keyframes_changed();
        if waiting {
            v.resume();
        }
        v.free_view = false;
    }

    /// Takes away the followed path at `time`: the keyframes that were there come back.
    pub(super) fn remove_followed(&mut self, time: f64) {
        self.end_follow(None);
        if let Some(v) = &mut self.video
            && let Some(stretch) = v.keyframes.stretch_at(time)
        {
            v.keyframes.remove_stretch(stretch);
            v.free_view = false;
            v.keyframes_changed();
        }
    }

    /// Above the timeline: starts and stops, like the T key.
    pub(super) fn follow_button(&self, ui: &mut egui::Ui) -> bool {
        let text = match self.follow {
            None => tr!("follow-button"),
            Some(Follow::Choosing { .. }) => tr!("follow-button-cancel"),
            Some(Follow::Following { .. }) => tr!("menu-framing-follow-end"),
        };
        let text = format!("{}  {text}", icons::CROSSHAIR);
        let r = super::widgets::panel_buttons(ui, |ui| ui.selectable_label(self.follow.is_some(), text))
            .on_hover_text(tr!("follow-button-hint"));
        r.surrender_focus();
        r.clicked()
    }

    /// Ends what is being followed because the video is closed: nothing already shown is lost.
    pub(super) fn keep_follow(&mut self) {
        if let (Some(Follow::Following { job, .. }), Some(v)) = (&self.follow, &self.video) {
            self.end_follow(Some(job.written().max(v.position)));
        }
        self.follow = None;
    }

    /// What was followed after the last keyframe written, up to the frame shown: from, to, score.
    pub(super) fn followed_last(&self) -> Option<(f64, f64, f32)> {
        match (&self.follow, &self.video) {
            (Some(Follow::Following { job, .. }), Some(v)) => {
                let from = job.written();
                Some((from, v.position.max(from), job.lowest_score(from, v.position)))
            }
            _ => None,
        }
    }

    /// Takes what was found, makes the video wait if the search is behind, ends at the end.
    pub(super) fn update_follow(&mut self) {
        let (Some(Follow::Following { job, waiting }), Some(v)) = (&mut self.follow, &mut self.video) else { return };
        if let Err(e) = job.update() {
            self.error = Some(e);
        }
        let ready = !job.contains(v.position) || job.is_ready(v.position, *waiting);
        if v.is_playing() && !ready {
            v.pause();
            *waiting = true;
        } else if *waiting && ready {
            v.resume();
            *waiting = false;
        }
        if ready && job.trace(&mut v.keyframes, v.position) {
            v.keyframes_changed();
        }
        if job.is_over(v.position) || (v.finished && job.is_ready(v.position, false)) {
            self.end_follow(None);
        }
    }

    /// Play or pause pressed while the video waits for the search: it stays paused.
    pub(super) fn stop_waiting(&mut self) -> bool {
        match &mut self.follow {
            Some(Follow::Following { waiting, .. }) => std::mem::take(waiting),
            _ => false,
        }
    }

    /// The box and the hint over the video (`area`); while choosing, also the mouse.
    pub(super) fn follow_overlay(&mut self, ui: &egui::Ui, area: &egui::Response) {
        let rect = area.rect;
        let Some(follow) = &mut self.follow else { return };
        let Some(v) = &self.video else { return };
        let escape = ui.memory(|m| m.focused().is_none()) && ui.input(|i| i.key_pressed(egui::Key::Escape));
        let sight = Sight::new(&self.view, rect, self.view_aspect, ui.pixels_per_point());
        match follow {
            Follow::Choosing { from } => {
                let subject = choose(ui, area, &sight, from);
                notice(ui, rect, &tr!("follow-choose-hint"), Some(&tr!("follow-choose-keys")));
                if escape {
                    self.follow = None;
                } else if let Some(subject) = subject {
                    self.start_follow(subject, ui.ctx());
                }
            }
            Follow::Following { job, waiting } => {
                if let Some((subject, score)) = job.box_at(v.position) {
                    draw_box(ui, rect, &sight, &subject, trust_on_video(Trust::of(score)));
                }
                if *waiting {
                    wait_notice(ui, rect, &tr!("follow-waiting"));
                } else {
                    notice(ui, rect, &tr!("follow-hint"), None);
                }
                if escape {
                    self.end_follow(None);
                }
            }
        }
    }

    fn start_follow(&mut self, subject: Subject, ctx: &egui::Context) {
        self.follow = None;
        let Some(v) = &mut self.video else { return };
        let request = Request {
            video: v.path.clone(),
            start: v.position,
            subject,
            framing: Framing::from_view(&self.view),
            mode: self.stabilize,
            rolling_shutter: self.rolling_shutter,
        };
        let ctx = ctx.clone();
        match Following::start(request, v.keyframes.new_stretch(), move || ctx.request_repaint()) {
            // the video starts as soon as something has been found
            Ok(job) => self.follow = Some(Follow::Following { job, waiting: true }),
            Err(e) => self.error = Some(e),
        }
    }
}

/// Ctrl is held: while choosing, to turn the view.
fn turning(ui: &egui::Ui) -> bool {
    ui.input(|i| i.modifiers.ctrl)
}

/// Drawing the box: a drag from one corner to the other. Returns what is in it, when it is finished.
fn choose(ui: &egui::Ui, area: &egui::Response, sight: &Sight, from: &mut Option<egui::Pos2>) -> Option<Subject> {
    let (rect, left) = (area.rect, egui::PointerButton::Primary);
    if area.drag_started_by(left) && !turning(ui) {
        // (kept: on release egui has already forgotten it)
        *from = ui.input(|i| i.pointer.press_origin());
    }
    let finished = area.drag_stopped_by(left);
    let pointer = area.interact_pointer_pos().or(area.hover_pos()).map(|p| rect.clamp(p));
    let drawn = from.zip(pointer).map(|(from, to)| egui::Rect::from_two_pos(from, to));
    shade(ui, rect, drawn);
    if let Some(pointer) = pointer {
        let turns = drawn.is_none() && (turning(ui) || area.dragged());
        area.ctx.set_cursor_icon(match (turns, area.dragged()) {
            (true, true) => egui::CursorIcon::Grabbing,
            (true, false) => egui::CursorIcon::Grab,
            _ => egui::CursorIcon::Crosshair,
        });
        if drawn.is_none() && !turns {
            guides(ui, rect, pointer);
        }
    }
    if finished {
        *from = None;
    }
    let d = drawn.filter(|d| finished && d.width().min(d.height()) >= SHORT_SIDE)?;
    let across = |a: egui::Pos2, b: egui::Pos2| sight.direction(a).angle_between(sight.direction(b)).to_degrees();
    let (width, height) = (across(d.left_center(), d.right_center()), across(d.center_top(), d.center_bottom()));
    Some(Subject::new(sight.direction(d.center()), width, height))
}

/// Darkens the video, except in the box being drawn.
fn shade(ui: &egui::Ui, rect: egui::Rect, drawn: Option<egui::Rect>) {
    let painter = ui.painter_at(rect);
    let Some(d) = drawn else {
        painter.rect_filled(rect, 0.0, SHADE);
        return;
    };
    let part = |a: egui::Pos2, b: egui::Pos2| painter.rect_filled(egui::Rect::from_min_max(a, b), 0.0, SHADE);
    part(rect.min, egui::pos2(rect.right(), d.top()));
    part(egui::pos2(rect.left(), d.bottom()), rect.max);
    part(egui::pos2(rect.left(), d.top()), d.left_bottom());
    part(d.right_top(), egui::pos2(rect.right(), d.bottom()));
    painter.rect_stroke(d, 0.0, egui::Stroke::new(2.0, CHOOSING), egui::StrokeKind::Outside);
}

/// Two lines crossing at the pointer, to place the first corner.
fn guides(ui: &egui::Ui, rect: egui::Rect, at: egui::Pos2) {
    let painter = ui.painter_at(rect);
    for (width, color) in [(3.0, Color32::from_black_alpha(90)), (1.0, CHOOSING)] {
        painter.hline(rect.x_range(), at.y, egui::Stroke::new(width, color));
        painter.vline(at.x, rect.y_range(), egui::Stroke::new(width, color));
    }
}

fn draw_box(ui: &egui::Ui, rect: egui::Rect, sight: &Sight, subject: &Subject, color: Color32) {
    let corners: Option<Vec<egui::Pos2>> = subject.corners().into_iter().map(|d| sight.position(d)).collect();
    let Some(corners) = corners else { return };
    let painter = ui.painter_at(rect);
    // a dark edge, to be seen on any background
    for (width, color) in [(4.0, Color32::from_black_alpha(130)), (2.0, color)] {
        for i in 0..corners.len() {
            let side = [corners[i], corners[(i + 1) % corners.len()]];
            let (dash, gap) = dashes(side[0].distance(side[1]));
            painter.extend(egui::Shape::dashed_line(&side, egui::Stroke::new(width, color), dash, gap));
        }
    }
}

/// Dash and gap for a side this long: a whole dash at each end, so that the corners are always drawn.
fn dashes(side: f32) -> (f32, f32) {
    const DASH: f32 = 9.0;
    const GAP: f32 = 6.0;
    // a corner almost at the side of the viewer is drawn very far away
    const MOST: f32 = 200.0;
    let gaps = ((side - DASH) / (DASH + GAP)).round().clamp(1.0, MOST);
    let scale = side / (gaps * (DASH + GAP) + DASH);
    (DASH * scale, GAP * scale)
}

/// The video is stopped until the search is far enough ahead: something turns, to show that the
/// program is at work.
fn wait_notice(ui: &egui::Ui, rect: egui::Rect, text: &str) {
    const WHEEL: f32 = 22.0;
    const GAP: f32 = 12.0;
    let text = ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(18.0), Color32::WHITE);
    let size = egui::vec2(WHEEL + GAP + text.size().x, text.size().y.max(WHEEL));
    let middle = egui::pos2(rect.center().x, rect.bottom() - STRIP_HEIGHT - 20.0 - size.y / 2.0);
    let inside = egui::Rect::from_center_size(middle, size);
    ui.painter().rect_filled(inside.expand2(egui::vec2(16.0, 10.0)), 8.0, Color32::from_black_alpha(210));
    let wheel = egui::Rect::from_min_size(egui::pos2(inside.left(), middle.y - WHEEL / 2.0), egui::Vec2::splat(WHEEL));
    egui::Spinner::new().color(CHOOSING).paint_at(ui, wheel);
    ui.painter().galley(egui::pos2(wheel.right() + GAP, middle.y - text.size().y / 2.0), text, Color32::WHITE);
}

/// What to do now, at the bottom of the video (the floating settings panel is at the top); under it,
/// how to turn the view meanwhile.
fn notice(ui: &egui::Ui, rect: egui::Rect, text: &str, more: Option<&str>) {
    let width = (rect.width() - 60.0).max(100.0);
    let line = |text: String, size: f32, color: Color32| ui.painter().layout(text, egui::FontId::proportional(size), color, width);
    let mut lines = vec![line(format!("{}  {text}", icons::CROSSHAIR), if more.is_some() { 18.0 } else { 15.0 }, Color32::WHITE)];
    lines.extend(more.map(|m| line(format!("{}  {m}", icons::HAND_GRABBING), 16.0, Color32::from_rgb(150, 200, 255))));
    let size = lines.iter().fold(egui::Vec2::ZERO, |s, g| egui::vec2(s.x.max(g.size().x), s.y + g.size().y));
    let gap = 4.0 * (lines.len() - 1) as f32;
    let top = rect.bottom() - STRIP_HEIGHT - 20.0 - size.y - gap;
    let background = egui::Rect::from_min_size(egui::pos2(rect.center().x - size.x / 2.0, top), size + egui::vec2(0.0, gap));
    ui.painter().rect_filled(background.expand2(egui::vec2(14.0, 8.0)), 8.0, Color32::from_black_alpha(190));
    let mut y = top;
    for g in lines {
        let height = g.size().y;
        ui.painter().galley(egui::pos2(rect.center().x - g.size().x / 2.0, y), g, Color32::WHITE);
        y += height + 4.0;
    }
}
