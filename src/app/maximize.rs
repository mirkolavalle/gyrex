//! Gyrex opens maximized: on some desktops asking once is not enough.

use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2, ViewportCommand, vec2};

/// Size of the window when it is not maximized.
pub(crate) const WINDOW_SIZE: Vec2 = vec2(1280.0, 760.0);

/// Time given to the desktop to maximize the window before checking.
const SETTLE: Duration = Duration::from_millis(300);

/// What is still to be done, frame after frame.
pub(super) enum Maximize {
    /// Some window managers (XFCE on X11) ignore the request made when the window is
    /// created: it is repeated on the first frame.
    Ask,
    /// Some Wayland desktops (labwc) call the window maximized but leave it at its first
    /// size: checked once, at this instant.
    CheckAt(Instant),
    /// It was so: restored on the previous frame, to be maximized again.
    Again,
    Done,
}

impl Maximize {
    /// To be called at every frame.
    pub(super) fn update(&mut self, ctx: &egui::Context) {
        *self = match *self {
            Maximize::Ask => {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
                if on_wayland() { Maximize::CheckAt(Instant::now() + SETTLE) } else { Maximize::Done }
            }
            Maximize::CheckAt(at) if Instant::now() < at => Maximize::CheckAt(at),
            Maximize::CheckAt(_) => {
                let maximized = ctx.input(|i| i.viewport().maximized);
                if left_small(maximized, ctx.content_rect().size()) {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
                    ctx.request_repaint();
                    Maximize::Again
                } else {
                    Maximize::Done
                }
            }
            Maximize::Again => {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
                Maximize::Done
            }
            Maximize::Done => Maximize::Done,
        };
        // asked at every frame: a frame drawn earlier for other reasons cancels the wait
        if let Maximize::CheckAt(at) = *self {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
    }
}

fn on_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// The desktop says maximized, but the window still has the size it was created with.
fn left_small(maximized: Option<bool>, size: Vec2) -> bool {
    // a couple of points of tolerance: scaled screens round the size
    maximized == Some(true) && (size - WINDOW_SIZE).abs().max_elem() < 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_left_small() {
        assert!(left_small(Some(true), WINDOW_SIZE));
        assert!(left_small(Some(true), WINDOW_SIZE + vec2(0.6, -0.4)));
        assert!(!left_small(Some(true), vec2(1920.0, 1031.0)));
        // tiled or restored by the user: left alone
        assert!(!left_small(Some(false), WINDOW_SIZE));
        assert!(!left_small(None, WINDOW_SIZE));
    }
}
