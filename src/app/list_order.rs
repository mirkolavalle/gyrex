//! Sorting the list of videos: the menu in its title, and dragging the rows.

use std::path::PathBuf;

use eframe::egui;
use egui_phosphor::regular as icons;

use super::Asked;
use super::widgets::{menu_inset, menu_options};
use crate::media::list_order::{SortBy, Sorting};
use crate::{theme, tr};

/// Near the top and the bottom of the list, a dragged row makes it scroll.
const SCROLL_EDGE: f32 = 36.0;
/// Points per second, at most.
const SCROLL_SPEED: f32 = 700.0;

/// The button with the menu of the orders.
pub(super) fn sort_button(ui: &mut egui::Ui, sorting: Sorting, asked: &mut Asked) {
    let icon = if sorting.descending { icons::SORT_DESCENDING } else { icons::SORT_ASCENDING };
    let menu = ui.menu_button(icon, |ui| {
        menu_options(ui);
        let mut choice = |ui: &mut egui::Ui, text: String, new: Sorting| {
            if ui.selectable_label(sorting == new, text).clicked() {
                asked.sorting = Some(new);
            }
        };
        for (by, name) in [
            (SortBy::Name, tr!("sort-name")),
            (SortBy::Date, tr!("sort-date")),
            (SortBy::Duration, tr!("sort-duration")),
            (SortBy::Size, tr!("sort-size")),
        ] {
            choice(ui, name, Sorting { by, ..sorting });
        }
        ui.separator();
        ui.add_enabled_ui(sorting.by != SortBy::Hand, |ui| {
            choice(ui, tr!("sort-ascending"), Sorting { descending: false, ..sorting });
            choice(ui, tr!("sort-descending"), Sorting { descending: true, ..sorting });
        });
        ui.separator();
        choice(ui, tr!("sort-hand"), Sorting { by: SortBy::Hand, ..sorting });
        menu_inset(ui, |ui| ui.weak(tr!("sort-hand-note")));
    });
    menu.response.on_hover_text(tr!("sort-hint"));
}

/// The video whose row is being dragged.
pub(super) fn dragged(ctx: &egui::Context) -> Option<PathBuf> {
    egui::DragAndDrop::payload::<PathBuf>(ctx).map(|p| (*p).clone())
}

/// While row `from` is dragged over `rows`: shows where it would go and scrolls the list. When it
/// is dropped, returns its new place: before the row with that number, or after the last one.
pub(super) fn drag_row(ui: &mut egui::Ui, rows: &[egui::Rect], from: usize) -> Option<usize> {
    let visible = ui.clip_rect();
    let pointer = ui.ctx().pointer_interact_pos().filter(|p| visible.x_range().contains(p.x))?;
    ui.painter().rect_filled(rows[from], 0.0, ui.visuals().panel_fill.gamma_multiply(0.6));

    // how far into one of the edges, 0..1, or beyond it
    let into = |distance: f32| (1.0 - distance / SCROLL_EDGE).clamp(0.0, 1.0);
    let speed = into(pointer.y - visible.top()) - into(visible.bottom() - pointer.y);
    if speed != 0.0 {
        let step = speed * SCROLL_SPEED * ui.input(|i| i.stable_dt).min(0.1);
        ui.scroll_with_delta_animation(egui::vec2(0.0, step), egui::style::ScrollAnimation::none());
        ui.ctx().request_repaint();
    }

    if !visible.contains(pointer) {
        return None;
    }
    let to = rows.iter().take_while(|r| r.center().y < pointer.y).count();
    if to == from || to == from + 1 {
        return None; // where it already is
    }
    let y = rows.get(to).map_or_else(|| rows[rows.len() - 1].bottom(), |r| r.top());
    let y = y.clamp(visible.top() + 1.5, visible.bottom() - 1.5);
    ui.painter().hline(visible.x_range(), y, egui::Stroke::new(3.0, theme::colors().start_accent));
    ui.input(|i| i.pointer.any_released()).then_some(to)
}
