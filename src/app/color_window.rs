//! View → Color adjustments… window.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::Gyrex;
use super::widgets::buttons_row;
use crate::color::ColorAdjust;
use crate::tr;

impl Gyrex {
    /// The adjustments of the open video: they apply at once, and to its exports.
    pub(super) fn color_window(&mut self, ctx: &egui::Context) {
        self.color_compare = false;
        let Some(v) = &mut self.video else { return };
        if !self.color_open {
            return;
        }
        let before = v.color;
        egui::Window::new(format!("{}  {}", icons::PALETTE, tr!("color-title")))
            .id(egui::Id::unique("color"))
            .open(&mut self.color_open)
            .collapsible(false)
            .resizable(false)
            .default_pos(egui::pos2(350.0, 60.0))
            .show(ctx, |ui| {
                egui::Grid::new("color values").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    let c = &mut v.color;
                    for (label, value) in [
                        (tr!("color-saturation"), &mut c.saturation),
                        (tr!("color-contrast"), &mut c.contrast),
                        (tr!("color-shadows"), &mut c.shadows),
                    ] {
                        ui.label(label);
                        let mut percent = *value * 100.0;
                        let r = ui.add(egui::Slider::new(&mut percent, -100.0..=100.0).fixed_decimals(0));
                        if r.changed() {
                            *value = percent.round() / 100.0;
                        }
                        // typing a number keeps the keyboard, dragging gives it back to the player
                        if r.drag_stopped() {
                            r.surrender_focus();
                        }
                        ui.end_row();
                    }
                });
                ui.add_space(4.0);
                buttons_row(ui, |ui| {
                    let changed = !v.color.is_neutral();
                    let hold = ui
                        .add_enabled(changed, egui::Button::new(format!("{}  {}", icons::EYE, tr!("color-compare"))))
                        .on_hover_text(tr!("color-compare-hint"));
                    self.color_compare = hold.is_pointer_button_down_on();
                    let reset = ui.add_enabled(changed, egui::Button::new(format!("{}  {}", icons::ARROW_COUNTER_CLOCKWISE, tr!("color-reset"))));
                    if reset.clicked() {
                        v.color = ColorAdjust::default();
                    }
                    hold.surrender_focus();
                    reset.surrender_focus();
                });
                ui.weak(tr!("color-note"));
            });
        if v.color != before {
            v.color_changed();
        }
        if self.color_compare || v.color != before {
            ctx.request_repaint();
        }
    }
}
