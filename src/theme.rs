//! Colours of the interface: the ready-made themes, and the one in use. Each theme is a file in
//! `themes/`, embedded in the executable: a new file is enough to have a new theme. Its name in the
//! settings is the message `theme-<file>` of each language; without it, the name of the file.
//!
//! What is drawn over the video (information strip, zoom slider) stays dark in
//! every theme: it has to be readable on any picture.

use std::collections::BTreeMap;
use std::sync::{LazyLock, RwLock};

use eframe::egui::{self, Color32, CornerRadius, Shadow, Stroke, Visuals};
use serde::{Deserialize, Deserializer, Serialize};

use crate::i18n::LOADER;
use crate::reframe::follow::Trust;

#[derive(rust_embed::RustEmbed)]
#[folder = "themes/"]
struct Files;

/// The theme used until another one is chosen.
const DEFAULT: &str = "slate";

/// The themes in `themes/`, by the name of their files.
static THEMES: LazyLock<BTreeMap<String, Colors>> = LazyLock::new(|| {
    let read = |file: &str| {
        let colors = serde_json::from_slice(&Files::get(file)?.data).inspect_err(|e| eprintln!("themes/{file}: {e}"));
        Some((file.strip_suffix(".json")?.to_owned(), colors.ok()?))
    };
    Files::iter().filter_map(|file| read(&file)).collect()
});

/// One of the ready-made themes. Saved as the name of its file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Theme(&'static str);

impl Default for Theme {
    fn default() -> Self {
        Self::named(DEFAULT).or_else(|| THEMES.keys().next().map(|name| Self(name))).expect("no theme can be read")
    }
}

impl<'de> Deserialize<'de> for Theme {
    /// A name written by another version of the app is like the default.
    fn deserialize<D: Deserializer<'de>>(file: D) -> Result<Self, D::Error> {
        Ok(Self::named(&String::deserialize(file)?).unwrap_or_default())
    }
}

/// The keys of a theme's file: all of them are needed, except where a default is given.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colors {
    pub dark: bool,
    /// Background of menus, side panel and bar at the bottom.
    #[serde(deserialize_with = "hex")]
    pub panel: Color32,
    /// Background of windows and drop-down menus.
    #[serde(deserialize_with = "hex")]
    pub window: Color32,
    /// Background of what is carved in: text fields, notes, sliders.
    #[serde(deserialize_with = "hex")]
    pub deep: Color32,
    /// Separators and borders.
    #[serde(deserialize_with = "hex")]
    pub line: Color32,
    /// Between the panels of the main window: colour and thickness.
    #[serde(deserialize_with = "hex")]
    pub divider: Color32,
    pub divider_width: f32,
    #[serde(deserialize_with = "hex")]
    pub button: Color32,
    #[serde(deserialize_with = "hex")]
    pub button_hovered: Color32,
    /// Buttons of the windows, options and drop-down menus: room around the text (at the sides,
    /// above and below), and size of the text.
    pub button_padding: [f32; 2],
    pub button_text_size: f32,
    /// The chosen one in a row of options, in a menu or among the buttons of the panels: text, and
    /// background (only in a row of options).
    #[serde(deserialize_with = "hex")]
    pub chosen: Color32,
    #[serde(deserialize_with = "hex")]
    pub chosen_fill: Color32,
    /// Background of an option under the mouse: with `none` it could be mistaken for the chosen one.
    #[serde(deserialize_with = "hex")]
    pub choice_hovered: Color32,
    /// Text under the mouse where there is nothing to choose: menus, buttons of the panels.
    #[serde(deserialize_with = "hex")]
    pub hovered_text: Color32,
    /// Background of the buttons of the panels: Play, those of the list, those above the timeline.
    #[serde(deserialize_with = "hex")]
    pub panel_button: Color32,
    #[serde(deserialize_with = "hex")]
    pub panel_button_hovered: Color32,
    /// The one that is on: mute, "Follow subject".
    #[serde(deserialize_with = "hex")]
    pub panel_button_chosen: Color32,
    /// What is filled with a full colour: the button that does what a window is for (Export, Import),
    /// the one of the start screen, the boxes that are ticked. What is written on it is `on_accent`.
    #[serde(deserialize_with = "hex")]
    pub main_button: Color32,
    #[serde(deserialize_with = "hex")]
    pub main_button_hovered: Color32,
    /// The box of the options that are on or off: its side and corners; background and line when it
    /// is empty. When it is not, it is like the main button.
    pub check_size: f32,
    pub check_rounding: f32,
    #[serde(deserialize_with = "hex")]
    pub check_fill: Color32,
    #[serde(deserialize_with = "hex")]
    pub check_line: Color32,
    /// The bar under the video: its thickness, the size of the knob, and the colours of the whole, of
    /// the part already played and of the knob.
    pub progress_height: f32,
    /// Empty space on each side of that bar.
    pub progress_margin: f32,
    pub progress_knob_size: f32,
    #[serde(deserialize_with = "hex")]
    pub progress_track: Color32,
    #[serde(deserialize_with = "hex")]
    pub progress_played: Color32,
    #[serde(deserialize_with = "hex")]
    pub progress_knob: Color32,
    /// Background of the row of buttons above the timeline.
    #[serde(deserialize_with = "hex")]
    pub tools: Color32,
    /// The ruler of the timeline: background, times, ticks and the marker of the position.
    #[serde(deserialize_with = "hex")]
    pub ruler: Color32,
    #[serde(deserialize_with = "hex")]
    pub ruler_text: Color32,
    #[serde(deserialize_with = "hex")]
    pub ruler_tick: Color32,
    #[serde(deserialize_with = "hex")]
    pub ruler_marker: Color32,
    /// Entries of the menus: room around the text, and background under the mouse.
    pub menu_padding: [f32; 2],
    #[serde(deserialize_with = "hex")]
    pub menu_hovered: Color32,
    /// Background of the entry in use.
    #[serde(deserialize_with = "hex")]
    pub menu_chosen: Color32,
    /// Normal text, text of buttons, titles.
    #[serde(deserialize_with = "hex")]
    pub text: Color32,
    #[serde(deserialize_with = "hex")]
    pub button_text: Color32,
    #[serde(deserialize_with = "hex")]
    pub strong: Color32,
    /// Chosen options, ticked boxes, bars.
    #[serde(deserialize_with = "hex")]
    pub accent: Color32,
    /// Text and ticks on any full colour: `accent`, `main_button`.
    #[serde(deserialize_with = "hex")]
    pub on_accent: Color32,
    /// The name of the selected video, on the same background.
    #[serde(deserialize_with = "hex")]
    pub on_accent_strong: Color32,
    #[serde(deserialize_with = "hex")]
    pub link: Color32,
    #[serde(deserialize_with = "hex")]
    pub ok: Color32,
    #[serde(deserialize_with = "hex")]
    pub warning: Color32,
    #[serde(deserialize_with = "hex")]
    pub error: Color32,
    /// Timeline: bar of the whole video, strip of the thumbnails, lane of the keyframes.
    #[serde(deserialize_with = "hex")]
    pub track: Color32,
    /// On that bar, the part shown when the timeline is zoomed in, and the same under the mouse.
    #[serde(deserialize_with = "hex")]
    pub track_visible: Color32,
    #[serde(deserialize_with = "hex")]
    pub track_hovered: Color32,
    #[serde(deserialize_with = "hex")]
    pub strip: Color32,
    #[serde(deserialize_with = "hex")]
    pub lane: Color32,
    /// Rows of the video list, in turn.
    #[serde(deserialize_with = "hexes")]
    pub rows: [Color32; 2],
    /// In place of a thumbnail not ready yet.
    #[serde(deserialize_with = "hex")]
    pub placeholder: Color32,
    /// On the lane: keyframes, the one at the position shown, and those of a subject followed.
    #[serde(deserialize_with = "hex")]
    pub keyframe: Color32,
    #[serde(deserialize_with = "hex")]
    pub keyframe_here: Color32,
    #[serde(deserialize_with = "hexes")]
    followed: [Color32; 3],
    #[serde(deserialize_with = "hex")]
    pub range: Color32,
    /// The range written on the panel.
    #[serde(deserialize_with = "hex")]
    pub range_text: Color32,
    /// The speed changes on their lane, and what is written on them.
    #[serde(deserialize_with = "hex")]
    pub speed: Color32,
    #[serde(deserialize_with = "hex")]
    pub speed_text: Color32,
    /// Start screen.
    #[serde(deserialize_with = "hex")]
    pub start: Color32,
    #[serde(deserialize_with = "hex")]
    pub start_glow: Color32,
    #[serde(deserialize_with = "hex")]
    pub start_text: Color32,
    #[serde(deserialize_with = "hex")]
    pub start_weak: Color32,
    #[serde(deserialize_with = "hex")]
    pub start_line: Color32,
    #[serde(deserialize_with = "hex")]
    pub start_accent: Color32,
    /// Corners of buttons and entries, and of windows, menus and panels over the video.
    pub rounding: u8,
    pub window_rounding: u8,
    /// Keeps the look that the interface library gives to its widgets, with only the colours of
    /// the warnings and the corners from here, and without borders under the mouse.
    #[serde(default)]
    library_look: bool,
}

/// A colour written as `#rrggbb`, `#rrggbbaa` if it lets something through, or `none`.
fn hex<'de, D: Deserializer<'de>>(file: D) -> Result<Color32, D::Error> {
    color(&String::deserialize(file)?)
}

fn hexes<'de, D: Deserializer<'de>, const N: usize>(file: D) -> Result<[Color32; N], D::Error> {
    let colors: Vec<Color32> = Vec::<String>::deserialize(file)?.iter().map(|c| color(c)).collect::<Result<_, _>>()?;
    let found = colors.len();
    colors.try_into().map_err(|_| serde::de::Error::custom(format!("{found} colours instead of {N}")))
}

fn color<E: serde::de::Error>(text: &str) -> Result<Color32, E> {
    if text == "none" {
        return Ok(Color32::TRANSPARENT);
    }
    Color32::from_hex(text).map_err(|_| E::custom(format!("\u{201c}{text}\u{201d} is not a colour")))
}



const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

/// Thickness of a line between the panels under the mouse, if it can be dragged.
const DIVIDER: f32 = 3.0;

const MINT: Color32 = rgb(0x5ae1c8);

/// Following a subject: sure (green further from the `MINT` of the other keyframes), unsure, poor.
const TRUST: [Color32; 3] = [rgb(0x7be04a), rgb(0xffa03c), rgb(0xff5a4f)];

/// Over the video, in every theme: the keyframes, and the box around the subject followed.
pub const KEYFRAME_ON_VIDEO: Color32 = MINT;

pub fn trust_on_video(trust: Trust) -> Color32 {
    of_trust(TRUST, trust)
}

fn of_trust([sure, unsure, poor]: [Color32; 3], trust: Trust) -> Color32 {
    match trust {
        Trust::Sure => sure,
        Trust::Unsure => unsure,
        Trust::Poor => poor,
    }
}

impl Theme {
    fn named(name: &str) -> Option<Self> {
        THEMES.get_key_value(name).map(|(name, _)| Self(name))
    }

    /// All the choices: the default one, then the others by the name shown.
    pub fn all() -> Vec<Self> {
        let mut all: Vec<Self> = THEMES.keys().map(|name| Self(name)).collect();
        all.sort_by_key(|t| (*t != Self::default(), t.label()));
        all
    }

    /// Name shown in the settings.
    pub fn label(self) -> String {
        let id = format!("theme-{}", self.0);
        if LOADER.has(&id) { LOADER.get(&id) } else { self.0.to_owned() }
    }

    fn colors(self) -> Colors {
        THEMES[self.0]
    }
}

static CURRENT: LazyLock<RwLock<Colors>> = LazyLock::new(|| RwLock::new(Theme::default().colors()));

/// The colours in use.
pub fn colors() -> Colors {
    *CURRENT.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// To be called on the main window before adding its panels: the lines between them. Inside a
/// panel, `reset_style` brings back the usual thin lines.
pub fn divide_panels(ui: &mut egui::Ui) {
    let w = &mut ui.visuals_mut().widgets;
    w.noninteractive.bg_stroke = Stroke::new(colors().divider_width, colors().divider);
    // under the mouse, for those that can be dragged
    w.hovered.fg_stroke = Stroke::new(DIVIDER, colors().start_accent);
    w.active.fg_stroke = w.hovered.fg_stroke;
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
    /// Around a video that does not fill its space, or in its place; `dark`: the grey in the dark themes.
    pub fn behind_video(&self, dark: u8) -> Color32 {
        if self.dark { Color32::from_gray(dark) } else { self.deep }
    }

    /// Inside a speed change, between its two ends; `active`: under the mouse.
    pub fn speed_fill(&self, active: bool) -> Color32 {
        self.speed.gamma_multiply(if active { 0.55 } else { 0.38 })
    }

    /// On the lane of the keyframes.
    pub fn trust(&self, trust: Trust) -> Color32 {
        of_trust(self.followed, trust)
    }

    fn visuals(&self) -> Visuals {
        let mut v = if self.dark { Visuals::dark() } else { Visuals::light() };
        v.warn_fg_color = self.warning;
        v.error_fg_color = self.error;
        // no borders: under the mouse, or with the keyboard focus, only the background changes
        for state in [&mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            state.bg_stroke = Stroke::NONE;
        }
        let corners = CornerRadius::same(self.rounding);
        v.window_corner_radius = CornerRadius::same(self.window_rounding);
        v.menu_corner_radius = v.window_corner_radius;
        let w = &mut v.widgets;
        for state in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            state.corner_radius = corners;
        }
        if self.library_look {
            return v;
        }
        v.panel_fill = self.panel;
        v.window_fill = self.window;
        v.window_stroke = Stroke::new(1.0, self.line);
        v.extreme_bg_color = self.deep;
        v.hyperlink_color = self.link;
        v.selection.bg_fill = self.accent;
        v.selection.stroke = Stroke::new(1.0, self.on_accent);
        if !self.dark {
            // grey on white fades sooner than grey on black
            v.weak_text_alpha = 0.8;
            v.window_shadow = Shadow { color: Color32::from_black_alpha(50), ..v.window_shadow };
        }

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = self.panel;
        w.noninteractive.weak_bg_fill = self.panel;
        w.noninteractive.bg_stroke.color = self.line;
        w.noninteractive.fg_stroke.color = self.text;
        w.inactive.bg_fill = self.button;
        w.inactive.weak_bg_fill = self.button;
        w.inactive.fg_stroke.color = self.button_text;
        w.hovered.bg_fill = self.button_hovered;
        w.hovered.weak_bg_fill = self.button_hovered;
        w.hovered.fg_stroke.color = self.strong;
        w.active.bg_fill = self.button_hovered;
        w.active.weak_bg_fill = self.button_hovered;
        w.active.fg_stroke.color = self.strong;
        w.open.bg_fill = self.panel;
        w.open.weak_bg_fill = self.button;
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

    /// What is seen behind a text: `fill`, or what is around it if there is none.
    fn over(fill: Color32, around: Color32) -> Color32 {
        around.blend(fill)
    }

    #[test]
    fn texts_are_readable() {
        for theme in Theme::all() {
            let c = theme.colors();
            for (what, text, background, least) in [
                ("text", c.text, c.panel, 4.5),
                ("text in windows", c.text, c.window, 4.5),
                ("notes", c.text, c.deep, 4.5),
                ("rows", c.text, c.rows[0], 4.5),
                ("other rows", c.text, c.rows[1], 4.5),
                // enough to tell them apart
                ("rows from each other", c.rows[0], c.rows[1], 1.15),
                ("panels from each other", c.divider, c.panel, 1.2),
                ("buttons", c.button_text, c.button, 4.5),
                ("chosen", c.on_accent, c.accent, 4.5),
                ("name of the chosen video", c.on_accent_strong, c.accent, 4.5),
                ("chosen option", c.chosen, over(c.chosen_fill, c.window), 4.5),
                ("chosen button of a panel", c.chosen, over(c.panel_button_chosen, c.panel), 4.5),
                ("chosen entry of a menu", c.chosen, over(c.menu_chosen, c.window), 4.5),
                ("option under the mouse", c.strong, over(c.choice_hovered, c.window), 4.5),
                ("button of a panel under the mouse", c.hovered_text, over(c.panel_button_hovered, c.panel), 4.5),
                ("main button", c.on_accent, c.main_button, 4.5),
                ("main button under the mouse", c.on_accent, c.main_button_hovered, 4.5),
                ("empty box", c.check_line, c.window, 3.0),
                ("menu under the mouse", c.hovered_text, over(c.menu_hovered, c.window), 4.5),
                ("ok", c.ok, c.window, 4.5),
                ("warning", c.warning, c.window, 4.5),
                ("error", c.error, c.window, 4.5),
                ("range", c.range_text, c.panel, 4.5),
                ("start", c.start_weak, c.start, 4.5),
                // shapes, not texts
                // these have a dark outline too
                ("times of the ruler", c.ruler_text, over(c.ruler, c.panel), 4.5),
                ("buttons above the timeline", c.text, over(c.tools, c.panel), 4.5),
                ("keyframes", c.keyframe, c.lane, 2.5),
                ("followed, sure", c.trust(Trust::Sure), c.lane, 3.0),
                ("followed, unsure", c.trust(Trust::Unsure), c.lane, 3.0),
                ("followed, poor", c.trust(Trust::Poor), c.lane, 3.0),
                ("range on the timeline", c.range, c.strip, 4.5),
                ("speed changes", c.speed, over(c.tools, c.panel), 3.0),
                ("speed written on them", c.speed_text, over(c.speed_fill(true), over(c.tools, c.panel)), 4.5),
            ] {
                let r = contrast(text, background);
                assert!(r >= least, "{theme:?}, {what}: {r:.1}");
            }
        }
    }

    #[test]
    fn every_file_is_a_theme() {
        for file in Files::iter() {
            let data = Files::get(&file).unwrap().data;
            serde_json::from_slice::<Colors>(&data).unwrap_or_else(|e| panic!("themes/{file}: {e}"));
        }
        assert_eq!(THEMES.len(), Files::iter().count());
        assert_eq!(Theme::default().0, DEFAULT);
    }

    #[test]
    fn wrong_files() {
        let good = String::from_utf8(Files::get("slate.json").unwrap().data.into_owned()).unwrap();
        let read = |text: &str| serde_json::from_str::<Colors>(text).map_err(|e| e.to_string());
        assert!(read(&good).is_ok());
        assert!(read(&good.replace("\"panel\"", "\"pannel\"")).unwrap_err().contains("pannel"));
        assert!(read(&good.replace("  \"rounding\": 3", "  \"dark\": true")).is_err());
        assert!(read(&good.replace("#202326", "blue")).unwrap_err().contains("blue"));
        assert!(read(&good.replace("\"rows\": [", "\"rows\": [\"#000000\", ")).unwrap_err().contains("3 colours"));
    }

    #[test]
    fn unknown_name() {
        assert_eq!(serde_json::from_str::<Theme>("\"dusk\"").unwrap(), Theme::named("dusk").unwrap());
        assert_eq!(serde_json::from_str::<Theme>("\"from the future\"").unwrap(), Theme::default());
        // each is read back as it was written
        for theme in Theme::all() {
            let text = serde_json::to_string(&theme).unwrap();
            assert_eq!(serde_json::from_str::<Theme>(&text).unwrap(), theme);
        }
    }
}
