//! Small widgets shared by the windows of the app.

use eframe::egui;
use egui_phosphor::regular as icons;

use crate::media::library;
use crate::playback::format_time;
use crate::media::thumbnail;
use crate::theme;
use crate::tr;

/// A link that opens a web page; the address shows under the pointer.
pub fn web_link(ui: &mut egui::Ui, text: impl Into<egui::WidgetText>, address: &str) {
    if ui.link(text).on_hover_text(address).clicked() {
        crate::system::open(address);
    }
}

/// Margin around the content of a library row.
const ROW_PADDING: f32 = 6.0;

fn row_thumbnail_size() -> egui::Vec2 {
    egui::vec2(thumbnail::WIDTH as f32 * 0.6, thumbnail::HEIGHT as f32 * 0.6)
}

/// Where the thumbnail is, in a row drawn by `library_row` that occupies `row`.
fn row_thumbnail_rect(row: egui::Rect) -> egui::Rect {
    egui::Rect::from_min_size(row.min + egui::vec2(ROW_PADDING, ROW_PADDING), row_thumbnail_size())
}

/// An option that is on or off: a box as the theme wants it, then the text.
pub fn checkbox<'a>(ui: &mut egui::Ui, checked: &mut bool, text: impl egui::IntoAtoms<'a>) -> egui::Response {
    let on = *checked;
    let side = theme::colors().check_size;
    let square = egui::Atom::paint(egui::Vec2::splat(side), move |ui, args| check_box(ui, args.rect, on));
    let mut atoms = text.into_atoms();
    atoms.push_left(square);
    ui.scope(|ui| {
        ui.spacing_mut().button_padding = egui::Vec2::ZERO;
        let mut response = ui.add(egui::Button::new(atoms).frame(false));
        if response.clicked() {
            *checked = !on;
            response.mark_changed();
        }
        response
    })
    .inner
}

fn check_box(ui: &egui::Ui, rect: egui::Rect, on: bool) {
    let colors = theme::colors();
    let faded = |color: egui::Color32| if ui.is_enabled() { color } else { color.gamma_multiply(0.5) };
    let square = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(colors.check_size));
    let painter = ui.painter();
    if !on {
        let line = egui::Stroke::new(1.0, faded(colors.check_line));
        painter.rect(square, colors.check_rounding, faded(colors.check_fill), line, egui::StrokeKind::Inside);
        return;
    }
    painter.rect_filled(square, colors.check_rounding, faded(colors.main_button));
    let at = |x: f32, y: f32| square.min + egui::vec2(x, y) * colors.check_size;
    let tick = [at(0.25, 0.52), at(0.43, 0.70), at(0.76, 0.32)];
    let width = colors.check_size / 9.0;
    painter.line(tick.to_vec(), egui::Stroke::new(width, faded(colors.on_accent)));
    // round ends
    for end in [tick[0], tick[2]] {
        painter.circle_filled(end, width / 2.0, faded(colors.on_accent));
    }
}

/// The buttons of the windows as the theme wants them, bigger than those of the panels: for
/// `options_row`, `buttons_row` and `dropdown`.
fn window_buttons(ui: &mut egui::Ui) {
    let colors = theme::colors();
    let font = egui::FontId::proportional(colors.button_text_size);
    let padding = egui::Vec2::from(colors.button_padding);
    // rows as high as their buttons from the start, or what is beside them would not be centered
    let height = ui.ctx().fonts_mut(|f| f.row_height(&font)) + 2.0 * padding.y;
    let style = ui.style_mut();
    style.spacing.interact_size.y = height;
    style.spacing.button_padding = padding;
    style.text_styles.insert(egui::TextStyle::Button, font);
    // as they are elsewhere, also inside a row of options
    style.visuals.widgets.inactive.weak_bg_fill = colors.button;
    under_the_mouse(&mut style.visuals, colors.button_hovered, colors.strong);
}

/// A row of options, one of which is chosen.
pub fn options_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    ui.scope(|ui| {
        window_buttons(ui);
        choices(ui.visuals_mut(), theme::colors().chosen_fill);
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.horizontal(add).inner
    })
}

/// A row with buttons that do something (Export, Close, Choose…), or with a drop-down menu.
pub fn buttons_row<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
    ui.scope(|ui| {
        window_buttons(ui);
        ui.horizontal(add).inner
    })
}

/// The button of a `buttons_row` that does what the window is for, in the colour of the theme.
pub fn main_button(ui: &mut egui::Ui, enabled: bool, text: String) -> egui::Response {
    ui.scope(|ui| {
        let colors = theme::colors();
        let widgets = &mut ui.visuals_mut().widgets;
        for state in [&mut widgets.inactive, &mut widgets.hovered, &mut widgets.active] {
            state.weak_bg_fill = colors.main_button;
            state.fg_stroke.color = colors.on_accent;
        }
        widgets.hovered.weak_bg_fill = colors.main_button_hovered;
        ui.add_enabled(enabled, egui::Button::new(text))
    })
    .inner
}

/// The titles of the menu bar.
pub fn menu_bar_style(style: &mut egui::Style) {
    egui::containers::menu::menu_style(style);
    menu_look(style);
}

/// To be called at the start of every menu: the look of its entries.
pub fn menu_entries(ui: &mut egui::Ui) {
    menu_look(ui.style_mut());
}

/// What is not a button in a menu (ticks, notes), in line with the text of the entries.
pub fn menu_inset<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let sides = ui.spacing().button_padding.x as i8;
    egui::Frame::new().inner_margin(egui::Margin::symmetric(sides, 0)).show(ui, add).inner
}

/// As `menu_entries`, for a menu where one of the entries is the one in use.
pub fn menu_options(ui: &mut egui::Ui) {
    menu_entries(ui);
    choices(ui.visuals_mut(), theme::colors().menu_chosen);
}

/// Options, in a row or in a menu: the chosen one is told by the colour of its text, the one under the
/// mouse by its background, or it would seem chosen too.
fn choices(visuals: &mut egui::Visuals, chosen_fill: egui::Color32) {
    chosen_in_color(visuals, chosen_fill);
    let colors = theme::colors();
    under_the_mouse(visuals, colors.choice_hovered, colors.strong);
}

fn chosen_in_color(visuals: &mut egui::Visuals, fill: egui::Color32) {
    visuals.selection.bg_fill = fill;
    visuals.selection.stroke.color = theme::colors().chosen;
}

fn under_the_mouse(visuals: &mut egui::Visuals, fill: egui::Color32, text: egui::Color32) {
    let widgets = &mut visuals.widgets;
    for state in [&mut widgets.hovered, &mut widgets.active, &mut widgets.open] {
        state.weak_bg_fill = fill;
        state.fg_stroke.color = text;
    }
}

/// The buttons of the panels.
pub fn panel_buttons<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    ui.scope(|ui| {
        let colors = theme::colors();
        let visuals = ui.visuals_mut();
        chosen_in_color(visuals, colors.panel_button_chosen);
        visuals.widgets.inactive.weak_bg_fill = colors.panel_button;
        under_the_mouse(visuals, colors.panel_button_hovered, colors.hovered_text);
        add(ui)
    })
    .inner
}

fn menu_look(style: &mut egui::Style) {
    let colors = theme::colors();
    style.spacing.button_padding = colors.menu_padding.into();
    // the entries with a tick as high as the others
    style.spacing.interact_size.y = 16.0 + 2.0 * colors.menu_padding[1];
    style.spacing.item_spacing.y = 1.0;
    // the ticks keep their own colour
    under_the_mouse(&mut style.visuals, colors.menu_hovered, colors.hovered_text);
}

/// A drop-down menu, `width` wide (the usual width if `None`), which shows `shown` when closed.
pub fn dropdown(ui: &mut egui::Ui, id: &str, width: Option<f32>, shown: String, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    /// Enough for all the themes without scrolling.
    const HEIGHT: f32 = 320.0;
    ui.scope(|ui| {
        window_buttons(ui);
        let width = width.unwrap_or(ui.spacing().combo_width);
        egui::ComboBox::from_id_salt(id)
            .width(width)
            .height(HEIGHT)
            .selected_text(shown)
            .icon(|ui, rect, visuals, open| {
                let icon = if open { icons::CARET_UP } else { icons::CARET_DOWN };
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, icon, egui::FontId::proportional(14.0), visuals.text_color());
            })
            .show_ui(ui, |ui| {
                window_buttons(ui);
                ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
                choices(ui.visuals_mut(), theme::colors().menu_chosen);
                add(ui);
            })
            .response
    })
    .inner
}

/// Height of a row of the library.
pub fn library_row_height() -> f32 {
    row_thumbnail_size().y + 2.0 * ROW_PADDING
}

/// One row of the library: thumbnail fixed on the left, then three lines of text that
/// never wrap (cut with "…" when the panel is narrow): file name, date, duration and size.
/// `note`, if any, is added after the date (e.g. "already imported"); `reserve_right` is
/// space left free on the right for something drawn by the caller (e.g. an icon); `rounding`
/// is that of the corners when the row is chosen or under the mouse.
pub fn library_row(
    ui: &mut egui::Ui,
    entry: &library::Entry,
    selected: bool,
    note: Option<&str>,
    reserve_right: f32,
    rounding: f32,
) -> egui::Response {
    const GAP: f32 = 12.0;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), library_row_height()), egui::Sense::click());
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let painter = ui.painter_at(rect);
    let visuals = ui.style().interact_selectable(&response, selected);
    if selected || response.hovered() {
        painter.rect(rect, rounding, visuals.weak_bg_fill, visuals.bg_stroke, egui::StrokeKind::Inside);
    }

    let thumb_rect = row_thumbnail_rect(rect);
    match &entry.thumbnail {
        Some(t) => egui::Image::new(t).corner_radius(3.0).paint_at(ui, thumb_rect),
        // grey box while the thumbnail is not ready yet
        None => {
            painter.rect_filled(thumb_rect, 3.0, crate::theme::colors().placeholder);
        }
    }

    let left = thumb_rect.right() + GAP;
    let max_width = rect.right() - ROW_PADDING - reserve_right - left;
    if max_width < 16.0 {
        return response;
    }
    let body = egui::TextStyle::Body.resolve(ui.style());
    let small = egui::FontId::proportional(body.size * 0.85);
    // on the background of the selected row the usual greys are hard to read
    let (strong, weak) = if selected {
        (theme::colors().on_accent_strong, ui.visuals().selection.stroke.color)
    } else {
        let strong = if entry.missing { ui.visuals().weak_text_color() } else { ui.visuals().strong_text_color() };
        (strong, ui.visuals().weak_text_color())
    };
    let duration = entry.duration.map(format_time).unwrap_or_else(|| "…".into());
    let lines = [
        (entry.name(), body, strong),
        (
            match note {
                Some(n) => format!("{} · {n}", entry.date.as_ref().map(library::FileDate::text).unwrap_or_default()),
                None => entry.date.as_ref().map(library::FileDate::text).unwrap_or_default(),
            },
            small.clone(),
            weak,
        ),
        if entry.missing {
            (tr!("library-missing"), small, weak)
        } else {
            (format!("{duration} · {}", library::format_size(entry.bytes)), small, weak)
        },
    ];
    // one line each, cut at the panel's edge
    let galleys: Vec<_> = lines
        .into_iter()
        .map(|(text, font, color)| {
            let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
            job.wrap = egui::text::TextWrapping::truncate_at_width(max_width);
            painter.layout_job(job)
        })
        .collect();
    let spacing = 3.0;
    let total: f32 = galleys.iter().map(|g| g.size().y).sum::<f32>() + spacing * (galleys.len() - 1) as f32;
    let mut y = rect.center().y - total / 2.0;
    for g in galleys {
        let height = g.size().y;
        painter.galley(egui::pos2(left, y), g, strong);
        y += height + spacing;
    }
    response
}
