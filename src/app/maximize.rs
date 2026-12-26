//! Gyrex opens maximized: on some desktops asking once is not enough.

use std::time::{Duration, Instant};

use eframe::egui::{self, Vec2, ViewportCommand, vec2};

/// Size of the window when it is not maximized.
pub(crate) const WINDOW_SIZE: Vec2 = vec2(1280.0, 760.0);

/// Time given to the desktop to maximize the window before checking.
const SETTLE: Duration = Duration::from_millis(300);

/// How many times to check, and to ask again, where the request may go unheard.
const CHECKS: u8 = 5;

/// What is still to be done, frame after frame.
pub(super) enum Maximize {
    /// Some window managers (XFCE on X11) ignore the request made when the window is
    /// created: it is repeated on the first frame.
    Ask,
    /// To be checked at this instant, and this many times at most. XFCE sometimes ignores the
    /// second request too; some Wayland desktops (labwc) call the window maximized but leave it
    /// at its first size.
    CheckAt(Instant, u8),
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
                Maximize::CheckAt(Instant::now() + SETTLE, CHECKS)
            }
            Maximize::CheckAt(at, left) if Instant::now() < at => Maximize::CheckAt(at, left),
            Maximize::CheckAt(_, left) => {
                let maximized = ctx.input(|i| i.viewport().maximized);
                let size = ctx.content_rect().size();
                if on_wayland() && left_small(maximized, size) {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(false));
                    ctx.request_repaint();
                    Maximize::Again
                } else if !on_wayland() && unheard(maximized, size) && left > 1 {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(true));
                    Maximize::CheckAt(Instant::now() + SETTLE, left - 1)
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
        if let Maximize::CheckAt(at, _) = *self {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
    }
}

fn on_wayland() -> bool {
    std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

/// The desktop says maximized, but the window still has the size it was created with.
fn left_small(maximized: Option<bool>, size: Vec2) -> bool {
    maximized == Some(true) && is_first_size(size)
}

/// The window is as it was created: nobody maximized it, nor changed it since.
fn unheard(maximized: Option<bool>, size: Vec2) -> bool {
    maximized == Some(false) && is_first_size(size)
}

fn is_first_size(size: Vec2) -> bool {
    // a couple of points of tolerance: scaled screens round the size
    (size - WINDOW_SIZE).abs().max_elem() < 2.0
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

        assert!(unheard(Some(false), WINDOW_SIZE));
        assert!(!unheard(Some(true), vec2(1920.0, 1031.0)));
        // already moved to a size of its own
        assert!(!unheard(Some(false), vec2(1000.0, 700.0)));
    }
}
