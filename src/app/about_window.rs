//! Help → About Gyrex… window: version, licence and links.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::Gyrex;
use crate::app::widgets::web_link;
use crate::tr;

const VERSION: &str = env!("CARGO_PKG_VERSION");
const SITE: &str = "https://mirkolavalle.github.io/gyrex/";
pub(super) const MANUAL: &str = "https://mirkolavalle.github.io/gyrex/manual/";
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");
pub(super) const ISSUES: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/issues");
const LICENSE: &str = concat!(env!("CARGO_PKG_REPOSITORY"), "/blob/main/LICENSE");

/// Side of the icon (points).
const ICON: f32 = 96.0;

/// The window, and the icon of the app once it was needed (the start screen shows it too).
#[derive(Default)]
pub(super) struct About {
    pub open: bool,
    icon: Option<egui::TextureHandle>,
}

impl About {
    pub fn icon(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
        self.icon
            .get_or_insert_with(|| {
                let image = eframe::icon_data::from_png_bytes(include_bytes!("../../packaging/gyrex-256.png")).unwrap_or_default();
                let size = [image.width as usize, image.height as usize];
                ctx.load_texture("gyrex icon", egui::ColorImage::from_rgba_unmultiplied(size, &image.rgba), egui::TextureOptions::LINEAR)
            })
            .clone()
    }
}

impl Gyrex {
    pub(super) fn about_window(&mut self, ctx: &egui::Context) {
        if !self.about.open {
            return;
        }
        let icon = self.about.icon(ctx);
        let mut open = true;
        egui::Window::new(format!("{}  {}", icons::INFO, tr!("about-title")))
            .id(egui::Id::unique("about"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(ICON), egui::Sense::hover());
                    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                    ui.painter().image(icon.id(), rect, uv, egui::Color32::WHITE);
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.heading("Gyrex");
                        ui.strong(tr!("about-version", version = VERSION));
                        ui.label(tr!("about-description"));
                        ui.add_space(6.0);
                        for (icon, text, address) in [
                            (icons::GLOBE, tr!("about-site"), SITE),
                            (icons::BOOK_OPEN, tr!("about-manual"), MANUAL),
                            (icons::CODE, tr!("about-code"), REPOSITORY),
                            (icons::BUG, tr!("about-report"), ISSUES),
                        ] {
                            web_link(ui, format!("{icon}  {text}"), address);
                        }
                    });
                });
                ui.separator();
                ui.horizontal(|ui| {
                    ui.weak("© 2026 Mirko La Valle ·");
                    web_link(ui, tr!("about-license"), LICENSE);
                });
                ui.weak(tr!("about-no-warranty"));
                ui.weak(tr!("about-independent"));
            });
        self.about.open = open;
    }
}
