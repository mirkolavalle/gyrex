//! Start screen, shown while no video is open: a framed box with the buttons to open
//! a video or a folder, which also accepts files dragged onto the window
//! (same look as the web player).

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2, epaint};

use crate::tr;

/// What the user chose on the start screen.
pub enum Choice {
    OpenFile,
    OpenFolder,
}

const BACKGROUND: Color32 = Color32::from_rgb(0x0e, 0x0f, 0x12);
const GLOW: Color32 = Color32::from_rgb(0x1a, 0x1d, 0x24);
const TEXT: Color32 = Color32::from_rgb(0xe9, 0xea, 0xee);
const MUTED: Color32 = Color32::from_rgb(0x9a, 0x9e, 0xa8);
const ACCENT: Color32 = Color32::from_rgb(0x4f, 0x9c, 0xff);
const LINE: Color32 = Color32::from_rgba_premultiplied(26, 26, 26, 26);

/// Draws the start screen in the available space. `hovering`: files are being dragged
/// over the window (the box lights up).
pub fn show(ui: &mut egui::Ui, hovering: bool) -> Option<Choice> {
    let rect = ui.max_rect();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BACKGROUND);
    painter.add(radial_glow(rect));

    // the box in the middle
    let size = Vec2::new(540.0_f32.min(rect.width() - 40.0), 250.0);
    let frame = Rect::from_center_size(rect.center(), size);
    if hovering {
        painter.rect_filled(frame, 18.0, ACCENT.gamma_multiply(0.16));
    }
    let border = if hovering { ACCENT } else { LINE };
    painter.extend(egui::Shape::dashed_line(&rounded_rect_path(frame, 18.0), Stroke::new(1.5, border), 7.0, 5.0));

    let mut choice = None;
    let inner = frame.shrink2(Vec2::new(40.0, 36.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new("Gyrex").size(24.0).strong().color(TEXT));
            ui.add_space(10.0);
            ui.label(
                egui::RichText::new(tr!("welcome-intro"))
                .size(14.0)
                .color(MUTED),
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
                    let open = egui::Button::new(egui::RichText::new(format!("{}  {}", egui_phosphor::regular::FILE_VIDEO, tr!("menu-file-open-video"))).strong().size(15.0).color(Color32::WHITE))
                        .fill(ACCENT)
                        .corner_radius(8.0)
                        .min_size(button_size);
                    if ui.add(open).on_hover_text(tr!("welcome-open-file-shortcut")).clicked() {
                        choice = Some(Choice::OpenFile);
                    }
                    let folder = egui::Button::new(egui::RichText::new(format!("{}  {}", egui_phosphor::regular::FOLDER_OPEN, tr!("menu-file-open-folder"))).size(15.0).color(TEXT))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::new(1.0, LINE))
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

/// Shown when a folder is open but no video yet: only a hint, on the same background.
/// Dragging files over the window still lights the screen up.
pub fn hint(ui: &mut egui::Ui, hovering: bool) {
    let rect = ui.max_rect();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, BACKGROUND);
    painter.add(radial_glow(rect));
    if hovering {
        painter.rect_filled(rect.shrink(12.0), 18.0, ACCENT.gamma_multiply(0.16));
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        tr!("welcome-pick-video"),
        egui::FontId::proportional(16.0),
        MUTED,
    );
}

/// Soft light in the middle that fades into the background (as the web player's
/// radial gradient), drawn as a fan of triangles.
fn radial_glow(rect: Rect) -> egui::Shape {
    let mut mesh = epaint::Mesh::default();
    let center = rect.center();
    let radius = rect.size() * 0.6;
    mesh.colored_vertex(center, GLOW);
    const STEPS: u32 = 72;
    for i in 0..=STEPS {
        let angle = i as f32 / STEPS as f32 * std::f32::consts::TAU;
        let p = center + Vec2::new(angle.cos() * radius.x, angle.sin() * radius.y);
        mesh.colored_vertex(p, BACKGROUND);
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
