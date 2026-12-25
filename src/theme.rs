//! Colours of the interface: the ready-made themes, and the one in use.
//!
//! What is drawn over the video (information strip, zoom slider) stays dark in
//! every theme: it has to be readable on any picture.

use std::sync::RwLock;

use eframe::egui::{self, Color32, CornerRadius, Shadow, Stroke, Visuals};
use serde::{Deserialize, Serialize};

use crate::reframe::follow::Trust;
use crate::tr;

/// The ready-made themes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    Midnight,
    Classic,
    Black,
    Dusk,
    Light,
    /// Also for a name written by another version of the app.
    #[default]
    #[serde(other)]
    Graphite,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub dark: bool,
    /// Background of menus, side panel and bar at the bottom.
    pub panel: Color32,
    /// Background of windows and drop-down menus.
    pub window: Color32,
    /// Background of what is carved in: text fields, notes, sliders.
    pub deep: Color32,
    /// Separators and borders.
    pub line: Color32,
    pub button: Color32,
    pub button_hovered: Color32,
    /// Normal text, text of buttons, titles.
    pub text: Color32,
    pub button_text: Color32,
    pub strong: Color32,
    /// Chosen options, ticked boxes, bars.
    pub accent: Color32,
    /// Text on `accent`.
    pub on_accent: Color32,
    pub link: Color32,
    pub ok: Color32,
    pub warning: Color32,
    pub error: Color32,
    /// Timeline: bar of the whole video, strip of the thumbnails, lane of the keyframes.
    pub track: Color32,
    pub strip: Color32,
    pub lane: Color32,
    /// In place of a thumbnail not ready yet.
    pub placeholder: Color32,
    pub keyframe: Color32,
    pub range: Color32,
    /// The range written on the panel.
    pub range_text: Color32,
    /// Start screen.
    pub start: Color32,
    pub start_glow: Color32,
    pub start_text: Color32,
    pub start_weak: Color32,
    pub start_line: Color32,
    pub start_accent: Color32,
    pub rounding: u8,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

const MINT: Color32 = rgb(0x5ae1c8);
const AMBER: Color32 = rgb(0xf0aa28);

/// Following a subject, the same in every theme: the box over the video and its stretch on the
/// timeline (green further from the `MINT` of the other keyframes).
pub fn trust(trust: Trust) -> Color32 {
    match trust {
        Trust::Sure => rgb(0x7be04a),
        Trust::Unsure => rgb(0xffa03c),
        Trust::Poor => rgb(0xff5a4f),
    }
}

const CLASSIC: Colors = Colors {
    dark: true,
    panel: rgb(0x1b1b1b),
    window: rgb(0x1b1b1b),
    deep: rgb(0x0a0a0a),
    line: rgb(0x3c3c3c),
    button: rgb(0x3c3c3c),
    button_hovered: rgb(0x464646),
    text: rgb(0x8c8c8c),
    button_text: rgb(0xb4b4b4),
    strong: Color32::WHITE,
    accent: rgb(0x005c80),
    on_accent: rgb(0xc0deff),
    link: rgb(0x5aaaff),
    ok: Color32::LIGHT_GREEN,
    warning: Color32::YELLOW,
    error: Color32::LIGHT_RED,
    track: rgb(0x202020),
    strip: rgb(0x161616),
    lane: rgb(0x1a1a1a),
    placeholder: rgb(0x2d2d2d),
    keyframe: MINT,
    range: AMBER,
    range_text: AMBER,
    start: rgb(0x0e0f12),
    start_glow: rgb(0x1a1d24),
    start_text: rgb(0xe9eaee),
    start_weak: rgb(0x9a9ea8),
    start_line: Color32::from_rgba_premultiplied(26, 26, 26, 26),
    start_accent: rgb(0x4f9cff),
    rounding: 6,
};

/// Dark blue, like the start screen and the icon.
const MIDNIGHT: Colors = Colors {
    panel: rgb(0x12151d),
    window: rgb(0x171b25),
    deep: rgb(0x0b0d13),
    line: rgb(0x2a3040),
    button: rgb(0x262c3b),
    button_hovered: rgb(0x323a4e),
    text: rgb(0xa7afc0),
    button_text: rgb(0xccd3e0),
    strong: rgb(0xf0f3f9),
    accent: rgb(0x2563c9),
    on_accent: rgb(0xdce8ff),
    ok: rgb(0x7fdc9a),
    warning: rgb(0xffd166),
    error: rgb(0xff8a8a),
    track: rgb(0x1d222e),
    strip: rgb(0x0b0d13),
    lane: rgb(0x171b25),
    placeholder: rgb(0x262c3b),
    start: rgb(0x0b0d13),
    start_glow: rgb(0x1a2233),
    rounding: 8,
    ..CLASSIC
};

/// Softer, neutral grey.
const GRAPHITE: Colors = Colors {
    panel: rgb(0x2b2d31),
    window: rgb(0x313338),
    deep: rgb(0x1f2023),
    line: rgb(0x43464d),
    button: rgb(0x42454c),
    button_hovered: rgb(0x50545c),
    text: rgb(0xb3b7bf),
    button_text: rgb(0xd5d8dd),
    strong: rgb(0xf4f5f7),
    accent: rgb(0x2163c4),
    on_accent: rgb(0xeaf2ff),
    ok: rgb(0x8bd8a0),
    warning: rgb(0xffd166),
    error: rgb(0xff9490),
    track: rgb(0x3a3d43),
    strip: rgb(0x1f2023),
    lane: rgb(0x232529),
    placeholder: rgb(0x42454c),
    start: rgb(0x232529),
    start_glow: rgb(0x34373d),
    start_accent: rgb(0x2a6fd6),
    rounding: 6,
    ..CLASSIC
};

/// As little light as possible around the video.
const BLACK: Colors = Colors {
    panel: Color32::BLACK,
    window: rgb(0x0d0d0d),
    deep: rgb(0x050505),
    line: rgb(0x2a2a2a),
    button: rgb(0x1f1f1f),
    button_hovered: rgb(0x2e2e2e),
    text: rgb(0x9a9a9a),
    button_text: rgb(0xc8c8c8),
    accent: rgb(0x14746b),
    on_accent: rgb(0xd2fff7),
    ok: rgb(0x7fdc9a),
    warning: rgb(0xffd54a),
    error: rgb(0xff8080),
    track: rgb(0x1c1c1c),
    strip: rgb(0x0a0a0a),
    lane: rgb(0x101010),
    placeholder: rgb(0x222222),
    start: Color32::BLACK,
    start_glow: rgb(0x101514),
    start_accent: rgb(0x1f9c90),
    rounding: 4,
    ..CLASSIC
};

/// Warm: earth and orange.
const DUSK: Colors = Colors {
    panel: rgb(0x1f1a18),
    window: rgb(0x272120),
    deep: rgb(0x151110),
    line: rgb(0x423733),
    button: rgb(0x3a302d),
    button_hovered: rgb(0x4a3e3a),
    text: rgb(0xb8aaa3),
    button_text: rgb(0xdccfc8),
    strong: rgb(0xfaf3ee),
    accent: rgb(0xa8481b),
    on_accent: rgb(0xffe7da),
    link: rgb(0xffa36b),
    ok: rgb(0xa5d68a),
    warning: rgb(0xffd166),
    error: rgb(0xff8f80),
    track: rgb(0x322a27),
    strip: rgb(0x151110),
    lane: rgb(0x272120),
    placeholder: rgb(0x3a302d),
    range: rgb(0xffd23f),
    range_text: rgb(0xffd23f),
    start: rgb(0x171312),
    start_glow: rgb(0x33241d),
    start_text: rgb(0xfaf3ee),
    start_weak: rgb(0xb8aaa3),
    start_accent: rgb(0xd9652c),
    rounding: 8,
    ..CLASSIC
};

/// The timeline stays dark: thumbnails and diamonds stand out better.
const LIGHT: Colors = Colors {
    dark: false,
    panel: rgb(0xeef0f3),
    window: rgb(0xf8f9fb),
    deep: rgb(0xe0e4e9),
    line: rgb(0xc9ced6),
    button: rgb(0xd9dde4),
    button_hovered: rgb(0xc8ced8),
    text: rgb(0x4d545f),
    button_text: rgb(0x2c323b),
    strong: rgb(0x12161c),
    accent: rgb(0x2163c4),
    on_accent: rgb(0xeaf2ff),
    link: rgb(0x1a5fc4),
    ok: rgb(0x1c7a3e),
    warning: rgb(0x9a5b00),
    error: rgb(0xc02a2a),
    track: rgb(0x5a626e),
    strip: rgb(0x2c323b),
    lane: rgb(0x3a414c),
    placeholder: rgb(0xc8ced8),
    range_text: rgb(0x9a5b00),
    start: rgb(0xe4e7ec),
    start_glow: rgb(0xf8f9fb),
    start_text: rgb(0x12161c),
    start_weak: rgb(0x4d545f),
    start_line: rgb(0xa9b0bb),
    start_accent: rgb(0x2a6fd6),
    rounding: 8,
    ..CLASSIC
};

impl Theme {
    /// Name shown in the settings.
    pub fn label(self) -> String {
        match self {
            Self::Classic => tr!("theme-classic"),
            Self::Midnight => tr!("theme-midnight"),
            Self::Graphite => tr!("theme-graphite"),
            Self::Black => tr!("theme-black"),
            Self::Dusk => tr!("theme-dusk"),
            Self::Light => tr!("theme-light"),
        }
    }

    pub const ALL: [Self; 6] = [Self::Graphite, Self::Midnight, Self::Classic, Self::Black, Self::Dusk, Self::Light];

    pub const fn colors(self) -> Colors {
        match self {
            Self::Classic => CLASSIC,
            Self::Midnight => MIDNIGHT,
            Self::Graphite => GRAPHITE,
            Self::Black => BLACK,
            Self::Dusk => DUSK,
            Self::Light => LIGHT,
        }
    }
}

static CURRENT: RwLock<Colors> = RwLock::new(GRAPHITE);

/// The colours in use.
pub fn colors() -> Colors {
    *CURRENT.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Uses `theme` from the next repaint.
pub fn apply(ctx: &egui::Context, theme: Theme) {
    let colors = theme.colors();
    *CURRENT.write().unwrap_or_else(std::sync::PoisonError::into_inner) = colors;
    // the same for both, so that it does not depend on the desktop being light or dark
    for t in [egui::Theme::Dark, egui::Theme::Light] {
        ctx.set_visuals_of(t, colors.visuals());
    }
    // the title bar too, where the desktop leaves it to us (GNOME on Wayland)
    ctx.set_theme(if colors.dark { egui::Theme::Dark } else { egui::Theme::Light });
}

impl Colors {
    fn visuals(&self) -> Visuals {
        let mut v = if self.dark { Visuals::dark() } else { Visuals::light() };
        v.warn_fg_color = self.warning;
        v.error_fg_color = self.error;
        if *self == CLASSIC {
            // the look of the library, as it is
            return v;
        }
        v.panel_fill = self.panel;
        v.window_fill = self.window;
        v.window_stroke = Stroke::new(1.0, self.line);
        v.extreme_bg_color = self.deep;
        v.hyperlink_color = self.link;
        v.selection.bg_fill = self.accent;
        v.selection.stroke = Stroke::new(1.0, self.on_accent);
        let corners = CornerRadius::same(self.rounding);
        v.window_corner_radius = CornerRadius::same(self.rounding + 2);
        v.menu_corner_radius = v.window_corner_radius;
        if !self.dark {
            // grey on white fades sooner than grey on black
            v.weak_text_alpha = 0.8;
            v.window_shadow = Shadow { color: Color32::from_black_alpha(50), ..v.window_shadow };
        }

        let w = &mut v.widgets;
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = corners;
        }
        w.noninteractive.bg_fill = self.panel;
        w.noninteractive.weak_bg_fill = self.panel;
        w.noninteractive.bg_stroke.color = self.line;
        w.noninteractive.fg_stroke.color = self.text;
        w.inactive.bg_fill = self.button;
        w.inactive.weak_bg_fill = self.button;
        w.inactive.fg_stroke.color = self.button_text;
        w.hovered.bg_fill = self.button_hovered;
        w.hovered.weak_bg_fill = self.button_hovered;
        w.hovered.bg_stroke.color = self.text;
        w.hovered.fg_stroke.color = self.strong;
        w.active.bg_fill = self.button;
        w.active.weak_bg_fill = self.button;
        w.active.bg_stroke.color = self.strong;
        w.active.fg_stroke.color = self.strong;
        w.open.bg_fill = self.panel;
        w.open.weak_bg_fill = self.button;
        w.open.bg_stroke.color = self.line;
        w.open.fg_stroke.color = self.button_text;
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contrast between two colours, as defined by WCAG (1 = same, 21 = black on white).
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let c = egui::Rgba::from(c);
            0.2126 * c.r() + 0.7152 * c.g() + 0.0722 * c.b() + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn texts_are_readable() {
        for theme in Theme::ALL {
            let c = theme.colors();
            for (what, text, background, least) in [
                ("text", c.text, c.panel, 4.5),
                ("text in windows", c.text, c.window, 4.5),
                ("notes", c.text, c.deep, 4.5),
                ("buttons", c.button_text, c.button, 4.5),
                ("chosen", c.on_accent, c.accent, 4.5),
                ("ok", c.ok, c.window, 4.5),
                ("warning", c.warning, c.window, 4.5),
                ("error", c.error, c.window, 4.5),
                ("range", c.range_text, c.panel, 4.5),
                ("start", c.start_weak, c.start, 4.5),
                ("keyframes", c.keyframe, c.lane, 4.5),
                // shapes, not texts
                ("followed, sure", trust(Trust::Sure), c.lane, 3.0),
                ("followed, unsure", trust(Trust::Unsure), c.lane, 3.0),
                ("followed, poor", trust(Trust::Poor), c.lane, 3.0),
                ("range on the timeline", c.range, c.strip, 4.5),
            ] {
                let r = contrast(text, background);
                assert!(r >= least, "{theme:?}, {what}: {r:.1}");
            }
        }
    }

    #[test]
    fn unknown_name() {
        assert_eq!(serde_json::from_str::<Theme>("\"dusk\"").unwrap(), Theme::Dusk);
        assert_eq!(serde_json::from_str::<Theme>("\"from the future\"").unwrap(), Theme::default());
    }
}
