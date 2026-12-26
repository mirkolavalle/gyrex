//! File → Settings… window.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::Gyrex;
use std::time::{Duration, Instant};

use crate::app::widgets::checkbox;
use crate::i18n::Language;
use crate::media::hwdecode::{self, Card};
use crate::settings::Settings;
use crate::theme::{self, Theme};
use crate::tr;

/// How often the memory of the cards is read again while the window is open.
const CARDS_EVERY: Duration = Duration::from_secs(2);

/// Name of a card and its memory.
fn card_label(card: &Card) -> String {
    let Some(m) = card.memory else { return card.name.clone() };
    let gb = |bytes: u64| crate::i18n::decimal(bytes as f64 / f64::from(1 << 30), 1);
    let (name, free, total) = (card.name.as_str(), gb(m.free), gb(m.total));
    if m.shared {
        tr!("settings-card-shared", name = name, free = free, total = total)
    } else {
        tr!("settings-card-own", name = name, free = free, total = total)
    }
}

/// Choice of the graphics card; nothing if there is only one.
fn card_row(ui: &mut egui::Ui, cards: &[Card], choice: &mut Option<String>) {
    if cards.len() < 2 {
        return;
    }
    ui.add_space(8.0);
    // a card no longer there counts as "automatic"
    let chosen = cards.iter().find(|c| Some(&c.id) == choice.as_ref());
    ui.strong(tr!("settings-card"));
    egui::ComboBox::from_id_salt("graphics-card")
        .width(ui.available_width())
        .selected_text(chosen.map_or_else(|| tr!("settings-card-auto"), card_label))
        .show_ui(ui, |ui| {
            ui.selectable_value(choice, None, tr!("settings-card-auto"));
            for c in cards {
                ui.selectable_value(choice, Some(c.id.clone()), card_label(c));
            }
        })
        .response
        .on_hover_text(tr!("settings-card-hint"));
    if let Some(used) = cards.iter().find(|c| c.in_use) {
        ui.small(tr!("settings-card-in-use", name = used.name.as_str()));
    }
}

impl Gyrex {
    /// File → Settings… window. Changes apply (and are saved) immediately.
    pub(super) fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_window {
            return;
        }
        if self.cards.as_ref().is_none_or(|(at, _)| at.elapsed() >= CARDS_EVERY) {
            self.cards = Some((Instant::now(), hwdecode::cards()));
        }
        ctx.request_repaint_after(CARDS_EVERY);
        let mut open = true;
        let mut edited = self.settings.clone();
        let mut reset = false;
        egui::Window::new(format!("{}  {}", icons::GEAR, tr!("settings-title")))
            // fixed id: position and state do not change with the language
            .id(egui::Id::unique("settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.set_width(460.0);
                ui.horizontal(|ui| {
                    ui.strong(tr!("settings-language"));
                    egui::ComboBox::from_id_salt("language").selected_text(edited.language.label()).show_ui(ui, |ui| {
                        for l in Language::all() {
                            let label = l.label();
                            ui.selectable_value(&mut edited.language, l, label);
                        }
                    });
                });
                ui.horizontal(|ui| {
                    ui.strong(tr!("settings-theme"));
                    egui::ComboBox::from_id_salt("theme").selected_text(edited.theme.label()).show_ui(ui, |ui| {
                        for t in Theme::all() {
                            ui.selectable_value(&mut edited.theme, t, t.label());
                        }
                    });
                });
                if let Some((_, cards)) = &self.cards {
                    card_row(ui, cards, &mut edited.graphics_card);
                    if edited.graphics_card != self.card_at_start {
                        ui.colored_label(ui.visuals().warn_fg_color, tr!("settings-card-restart"));
                    }
                }
                ui.add_space(8.0);
                ui.strong(tr!("settings-startup"));
                checkbox(ui, &mut edited.reopen_last, tr!("settings-reopen-last"))
                    .on_hover_text(tr!("settings-reopen-last-hint"));
                checkbox(ui, &mut edited.remember_view, tr!("settings-remember-view"))
                    .on_hover_text(tr!("settings-remember-view-hint"));
                ui.add_space(8.0);

                ui.strong(tr!("settings-import"));
                ui.horizontal(|ui| {
                    ui.label(tr!("settings-destination"));
                    if ui.button(format!("{}  {}", icons::FOLDER_OPEN, tr!("common-choose"))).clicked()
                        && let Some(folder) = rfd::FileDialog::new()
                            .set_title(tr!("import-destination-title"))
                            .pick_folder()
                    {
                        edited.import_destination = Some(folder);
                    }
                });
                match &edited.import_destination {
                    Some(d) => ui.monospace(d.display().to_string()),
                    None => ui.weak(tr!("import-destination-none")),
                };
                ui.add_space(8.0);
                ui.separator();

                ui.horizontal(|ui| {
                    if self.confirm_reset {
                        ui.label(tr!("settings-reset-question"));
                        if ui.button(tr!("settings-reset-yes")).clicked() {
                            reset = true;
                            self.confirm_reset = false;
                        }
                        if ui.button(tr!("common-no")).clicked() {
                            self.confirm_reset = false;
                        }
                    } else if ui
                        .button(format!("{}  {}", icons::ARROW_COUNTER_CLOCKWISE, tr!("settings-reset")))
                        .on_hover_text(tr!("settings-reset-hint"))
                        .clicked()
                    {
                        self.confirm_reset = true;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(tr!("common-close")).clicked() {
                            self.settings_window = false;
                        }
                    });
                });
                if let Some(path) = Settings::path() {
                    ui.add_space(4.0);
                    ui.small(tr!("settings-file", path = path.display().to_string())).on_hover_text(tr!("settings-file-hint"));
                }
            });
        if !open {
            self.settings_window = false;
        }
        if !self.settings_window {
            self.confirm_reset = false;
            self.cards = None;
        }
        if reset {
            edited.reset_preferences();
            self.apply_preferences(&edited);
        }
        if edited.language != self.settings.language {
            crate::i18n::select(&edited.language);
        }
        if edited.theme != self.settings.theme {
            theme::apply(ctx, edited.theme);
        }
        self.note_settings(edited);
    }
}
