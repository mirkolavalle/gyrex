//! Small widgets shared by the windows of the app.

use eframe::egui;

use crate::media::library;
use crate::playback::format_time;
use crate::media::thumbnail;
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

/// A checkbox whose box, when ticked, takes the colour of selected buttons (the text stays
/// as usual): the same blue as the progress bar and the chosen options.
pub fn checkbox<'a>(ui: &mut egui::Ui, checked: &'a mut bool, text: impl egui::IntoAtoms<'a>) -> egui::Response {
    ui.scope(|ui| {
        if *checked {
            let blue = ui.visuals().selection.bg_fill;
            let tick = ui.visuals().selection.stroke.color;
            if !ui.visuals().dark_mode {
                // the tick and the text share one colour: light on the box, dark beside it
                let text = ui.visuals().widgets.inactive.fg_stroke.color;
                ui.visuals_mut().override_text_color = Some(text);
                let w = &mut ui.visuals_mut().widgets;
                for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                    v.fg_stroke.color = tick;
                }
            }
            let w = &mut ui.visuals_mut().widgets;
            for v in [&mut w.inactive, &mut w.hovered, &mut w.active] {
                v.bg_fill = blue;
                v.weak_bg_fill = blue;
            }
        }
        ui.checkbox(checked, text)
    })
    .inner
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
    let thumb = row_thumbnail_size();
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(ui.available_width(), thumb.y + 2.0 * ROW_PADDING), egui::Sense::click());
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
    // on the blue background of the selected row the usual greys are hard to read
    let (strong, weak) = if selected {
        (egui::Color32::WHITE, ui.visuals().selection.stroke.color)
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
