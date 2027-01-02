//! Start screen, shown while no video is open: a framed box with the buttons to open
//! a video or a folder, which also accepts files dragged onto the window
//! (same look as the web player).

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2, epaint};

use crate::{theme, tr};

/// Side of the icon and the space below it (points).
const ICON: f32 = 120.0;
const ICON_GAP: f32 = 14.0;
/// Height of the box without the icon.
const BOX: f32 = 250.0;

/// What the user chose on the start screen.
pub enum Choice {
    OpenFile,
    OpenFolder,
}

/// Draws the start screen in the available space. `hovering`: files are being dragged
/// over the window (the box lights up). In a low window the icon is left out.
pub fn show(ui: &mut egui::Ui, hovering: bool, icon: &egui::TextureHandle) -> Option<Choice> {
    let colors = theme::colors();
    let rect = ui.max_rect();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.start);
    painter.add(radial_glow(rect));

    // the box in the middle
    // the box alone has some room left at the bottom: with the icon it is taken away
    let full = BOX + ICON + ICON_GAP - 30.0;
    let with_icon = rect.height() >= full + 40.0;
    let size = Vec2::new(540.0_f32.min(rect.width() - 40.0), if with_icon { full } else { BOX });
    let frame = Rect::from_center_size(rect.center(), size);
    if hovering {
        painter.rect_filled(frame, 18.0, colors.start_accent.gamma_multiply(0.16));
    }
    let border = if hovering { colors.start_accent } else { colors.start_line };
    painter.extend(egui::Shape::dashed_line(&rounded_rect_path(frame, 18.0), Stroke::new(1.5, border), 7.0, 5.0));

    let mut choice = None;
    let inner = frame.shrink2(Vec2::new(40.0, 36.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.vertical_centered(|ui| {
            if with_icon {
                ui.add(egui::Image::new((icon.id(), Vec2::splat(ICON))));
                ui.add_space(ICON_GAP - ui.spacing().item_spacing.y);
            }
            ui.label(egui::RichText::new("Gyrex").size(24.0).strong().color(colors.start_text));
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(tr!("welcome-intro"))
                .size(14.0)
                .color(colors.start_weak),
            );
            ui.add_space(26.0);
            // two buttons side by side, centered
            let button_size = Vec2::new(160.0, 38.0);
            let spacing = 12.0;
            let total = 2.0 * button_size.x + spacing;
            ui.allocate_ui_with_layout(
                Vec2::new(total, button_size.y),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = spacing;
                    let open = egui::Button::new(egui::RichText::new(format!("{}  {}", egui_phosphor::regular::FILE_VIDEO, tr!("menu-file-open-video"))).strong().size(15.0).color(colors.on_accent))
                        .fill(colors.main_button)
                        .corner_radius(8.0)
                        .min_size(button_size);
                    if ui.add(open).on_hover_text(tr!("welcome-open-file-shortcut")).clicked() {
                        choice = Some(Choice::OpenFile);
                    }
                    let folder = egui::Button::new(egui::RichText::new(format!("{}  {}", egui_phosphor::regular::FOLDER_OPEN, tr!("menu-file-open-folder"))).size(15.0).color(colors.start_text))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0, colors.start_line))
                        .corner_radius(8.0)
                        .min_size(button_size);
                    if ui.add(folder).on_hover_text(tr!("welcome-open-folder-shortcut")).clicked() {
                        choice = Some(Choice::OpenFolder);
                    }
                },
            );
        });
    });
    choice
}

/// Shown after the start screen while no video is open: only a hint, on the same background.
/// Dragging files over the window still lights the screen up.
pub fn hint(ui: &mut egui::Ui, hovering: bool, text: String) {
    let colors = theme::colors();
    let rect = ui.max_rect();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, colors.start);
    painter.add(radial_glow(rect));
    if hovering {
        painter.rect_filled(rect.shrink(12.0), 18.0, colors.start_accent.gamma_multiply(0.16));
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(16.0),
        colors.start_weak,
    );
}

/// Soft light in the middle that fades into the background (as the web player's
/// radial gradient), drawn as a fan of triangles.
fn radial_glow(rect: Rect) -> egui::Shape {
    let colors = theme::colors();
    let mut mesh = epaint::Mesh::default();
    let center = rect.center();
    let radius = rect.size() * 0.6;
    mesh.colored_vertex(center, colors.start_glow);
    const STEPS: u32 = 72;
    for i in 0..=STEPS {
        let angle = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        let p = center + Vec2::new(angle.cos() * radius.x, angle.sin() * radius.y);
        mesh.colored_vertex(p, colors.start);
        if i > 0 {
            mesh.add_triangle(0, i, i + 1);
        }
    }
    egui::Shape::mesh(mesh)
}

/// Closed outline of a rounded rectangle (for the dashed border).
fn rounded_rect_path(r: Rect, radius: f32) -> Vec<Pos2> {
    let corners = [
        (Pos2::new(r.right() - radius, r.top() + radius), -90.0f32),
        (Pos2::new(r.right() - radius, r.bottom() - radius), 0.0),
        (Pos2::new(r.left() + radius, r.bottom() - radius), 90.0),
        (Pos2::new(r.left() + radius, r.top() + radius), 180.0),
    ];
    let mut path = Vec::new();
    for (c, start) in corners {
        for k in 0..=8 {
            let a = (start + k as f32 * 90.0 / 8.0).to_radians();
            path.push(c + Vec2::new(a.cos(), a.sin()) * radius);
        }
    }
    path.push(path[0]);
    path
}
