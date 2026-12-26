//! The camera that recorded the video: a small photo of the model with its name at the
//! right end of the information strip, and the View → Camera info window.
//! Photos with a free licence, credited in the window and in assets/CREDITS.md.

use std::collections::HashMap;

use eframe::egui;
use egui_phosphor::regular as icons;

use super::Gyrex;
use crate::app::widgets::web_link;
use crate::insta360::lenses::Source;
use crate::tr;

/// Photo of a camera model.
struct Photo {
    /// As written by the camera in the file (record `0x101`).
    model: &'static str,
    png: &'static [u8],
    credit: Credit,
    link: &'static str,
}

/// Author, licence and source of a photo: of a drawn image or of a photograph.
enum Credit {
    Image(&'static str),
    Photo(&'static str),
}

impl Credit {
    fn text(&self) -> String {
        match *self {
            Credit::Image(credit) => tr!("camera-credit-image", credit = credit),
            Credit::Photo(credit) => tr!("camera-credit-photo", credit = credit),
        }
    }
}

const PHOTOS: &[Photo] = &[
    Photo {
        model: "Insta360 ONE X2",
        png: include_bytes!("../../assets/cameras/insta360-one-x2.png"),
        credit: Credit::Image("Lexi Liang, CC BY-SA 4.0, Wikimedia Commons"),
        link: "https://commons.wikimedia.org/wiki/File:ONE_X2_Transparent_Back.png",
    },
    Photo {
        model: "Insta360 X3",
        png: include_bytes!("../../assets/cameras/insta360-x3.png"),
        credit: Credit::Photo("-stk, CC BY-SA 4.0, Wikimedia Commons"),
        link: "https://commons.wikimedia.org/wiki/File:Insta360_X3_P1110439.jpg",
    },
    Photo {
        model: "Insta360 X4",
        png: include_bytes!("../../assets/cameras/insta360-x4.png"),
        credit: Credit::Photo("ItzANormalFioko, CC BY-SA 4.0, Wikimedia Commons"),
        link: "https://commons.wikimedia.org/wiki/File:Insta360_X4_senza_protezione_lenti_ma_cover_termica.jpg",
    },
    Photo {
        model: "Insta360 X5",
        png: include_bytes!("../../assets/cameras/insta360-x5.png"),
        credit: Credit::Photo("VlaDexa, CC BY 4.0, Wikimedia Commons"),
        link: "https://commons.wikimedia.org/wiki/File:Insta360_X5.webp",
    },
    Photo {
        model: "Insta360 X6",
        png: include_bytes!("../../assets/cameras/insta360-x6.png"),
        credit: Credit::Photo("PantheraLeo1359531, CC BY-SA 4.0, Wikimedia Commons"),
        link: "https://commons.wikimedia.org/wiki/File:2026-10-04_Frontalaufnahme_Insta360_X6_HOF9321-HDR_RAW-Export_-Staub.png",
    },
];

/// Short name of a model for matching: "Insta360 ONE X2" → "x2", "Insta360 X5" → "x5"
/// (all these names were seen in files of the cameras).
fn model_key(model: &str) -> String {
    model.to_lowercase().replace("insta360", "").replace("one", "").split_whitespace().collect()
}

/// Height of the photo in the window and of the icon in the strip (points).
const PHOTO_HEIGHT: f32 = 240.0;
const ICON_HEIGHT: f32 = 20.0;
/// Average brightness of the icon, at least (0–255): the strip is almost black, and so are
/// some of the cameras.
const ICON_BRIGHTNESS: f32 = 110.0;
/// Room around the photo in the window (points).
const PHOTO_PADDING: f32 = 20.0;

/// Textures of the photos (full and small for the strip), made the first time they are needed.
#[derive(Default)]
pub(super) struct CameraPhotos {
    textures: HashMap<&'static str, Option<[egui::TextureHandle; 2]>>,
    /// The Camera information window is open.
    pub open: bool,
}

impl CameraPhotos {
    fn photo(model: &str) -> Option<&'static Photo> {
        let key = model_key(model);
        PHOTOS.iter().find(|p| !key.is_empty() && model_key(p.model) == key)
    }

    /// Full photo and icon of `model`, if there is a photo of it.
    fn textures(&mut self, ctx: &egui::Context, model: &str) -> Option<[egui::TextureHandle; 2]> {
        let photo = Self::photo(model)?;
        self.textures.entry(photo.model).or_insert_with(|| load(ctx, photo)).clone()
    }
}

/// Decodes a photo; the icon is reduced on the CPU (the GPU texture has no mipmaps, and
/// a 400-pixel photo shrunk to 20 would flicker).
fn load(ctx: &egui::Context, photo: &Photo) -> Option<[egui::TextureHandle; 2]> {
    let image = image::load_from_memory_with_format(photo.png, image::ImageFormat::Png).ok()?.to_rgba8();
    let texture = |name: &str, image: &image::RgbaImage| {
        let size = [image.width() as usize, image.height() as usize];
        let pixels = egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw());
        ctx.load_texture(format!("camera {name} {}", photo.model), pixels, egui::TextureOptions::LINEAR)
    };
    // enough pixels for a screen with 2 pixels per point
    let icon_height = (ICON_HEIGHT * 2.0) as u32;
    let icon_width = (image.width() * icon_height).div_ceil(image.height());
    let mut icon = image::imageops::resize(&image, icon_width, icon_height, image::imageops::FilterType::Lanczos3);
    lighten(&mut icon, ICON_BRIGHTNESS);
    Some([texture("foto", &image), texture("icona", &icon)])
}

/// Average brightness (0–255) of the pixels that belong to the camera, not to the background.
fn brightness(image: &image::RgbaImage) -> f32 {
    let (mut sum, mut count) = (0.0, 0u32);
    for image::Rgba([r, g, b, a]) in image.pixels() {
        if *a > 128 {
            sum += 0.299 * f32::from(*r) + 0.587 * f32::from(*g) + 0.114 * f32::from(*b);
            count += 1;
        }
    }
    sum / count.max(1) as f32
}

/// Lightens a dark image to about this average brightness, with a gamma curve: black and
/// white stay where they are. Lighter images are left as they are.
fn lighten(image: &mut image::RgbaImage, target: f32) {
    let now = brightness(image);
    if now < 1.0 || now >= target {
        return;
    }
    let gamma = (target / 255.0).ln() / (now / 255.0).ln();
    let curve: [u8; 256] = std::array::from_fn(|v| ((v as f32 / 255.0).powf(gamma) * 255.0).round() as u8);
    for image::Rgba([r, g, b, _]) in image.pixels_mut() {
        for c in [r, g, b] {
            *c = curve[usize::from(*c)];
        }
    }
}

/// Generic camera, for the models without a photo: a rounded body with a lens.
fn silhouette(painter: &egui::Painter, rect: egui::Rect) {
    let body = egui::Rect::from_center_size(rect.center(), egui::vec2(rect.height() * 0.38, rect.height()));
    painter.rect_filled(body, body.width() * 0.25, egui::Color32::from_gray(95));
    let lens = egui::pos2(body.center().x, body.top() + body.width() * 0.55);
    painter.circle_filled(lens, body.width() * 0.36, egui::Color32::from_gray(25));
    painter.circle_stroke(lens, body.width() * 0.36, egui::Stroke::new(1.0, egui::Color32::from_gray(140)));
}

/// Draws the photo (or the silhouette) of `model` with height `height` at `left_center`;
/// returns the rectangle used.
fn draw_camera(
    painter: &egui::Painter,
    textures: Option<&[egui::TextureHandle; 2]>,
    small: bool,
    left_center: egui::Pos2,
    height: f32,
) -> egui::Rect {
    match textures {
        Some(t) => {
            let texture = &t[usize::from(small)];
            let [w, h] = texture.resolution();
            let size = egui::vec2(height * w as f32 / h as f32, height);
            let rect = egui::Rect::from_min_size(left_center - egui::vec2(0.0, height / 2.0), size);
            let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
            painter.image(texture.id(), rect, uv, egui::Color32::WHITE);
            rect
        }
        None => {
            let rect = egui::Rect::from_min_size(left_center - egui::vec2(0.0, height / 2.0), egui::vec2(height * 0.5, height));
            silhouette(painter, rect);
            rect
        }
    }
}

fn lenses_text(source: Source) -> String {
    match source {
        Source::Factory => tr!("camera-lenses-factory"),
        Source::Default => tr!("camera-lenses-default"),
    }
}

impl Gyrex {
    /// At the right end of the information strip over the video (`strip`): icon of the
    /// camera, model and lens geometry; a click opens the camera window. Returns where it starts.
    pub(super) fn camera_badge(&mut self, ui: &egui::Ui, strip: egui::Rect) -> f32 {
        let Some(v) = &self.video else { return strip.right() };
        let model = v.camera.as_ref().map(|c| c.model.clone()).filter(|m| !m.is_empty());
        let text = match &model {
            Some(m) => format!("{m} · {}", lenses_text(v.lens_source)),
            None => lenses_text(v.lens_source),
        };
        let textures = model.as_deref().and_then(|m| self.camera_photos.textures(ui.ctx(), m));
        let painter = ui.painter_at(strip);
        let lay_out = |text| painter.layout_no_wrap(text, egui::FontId::proportional(13.0), egui::Color32::from_gray(210));
        let mut galley = lay_out(text);
        // in a small window the rest of the strip needs the space
        if let Some(m) = model.filter(|_| galley.size().x > strip.width() / 3.0) {
            galley = lay_out(m);
        }
        // right-aligned: icon and text measured first
        let icon_width = textures.as_ref().map_or(ICON_HEIGHT * 0.5, |t| {
            let [w, h] = t[1].resolution();
            ICON_HEIGHT * w as f32 / h as f32
        });
        let width = icon_width + 6.0 + galley.size().x;
        let left = egui::pos2(strip.right() - 12.0 - width, strip.center().y);
        let icon = draw_camera(&painter, textures.as_ref(), true, left, ICON_HEIGHT);
        let text_pos = egui::pos2(icon.right() + 6.0, strip.center().y - galley.size().y / 2.0);
        painter.galley(text_pos, galley, egui::Color32::from_gray(210));
        let area = egui::Rect::from_min_max(egui::pos2(left.x - 4.0, strip.top()), egui::pos2(strip.right(), strip.bottom()));
        let response = ui
            .interact(area, ui.scope_id().with("camera"), egui::Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tr!("camera-badge-hint"));
        if response.clicked() {
            self.camera_photos.open = true;
        }
        area.left()
    }

    /// View → Camera info: photo, model, serial number, firmware, lens geometry.
    pub(super) fn camera_window(&mut self, ctx: &egui::Context) {
        if !self.camera_photos.open {
            return;
        }
        let mut open = true;
        let camera =
            self.video.as_ref().map(|v| (v.camera.clone().unwrap_or_default(), v.lens_source));
        let textures = camera.as_ref().and_then(|(c, _)| self.camera_photos.textures(ctx, &c.model));
        egui::Window::new(format!("{}  {}", icons::CAMERA, tr!("camera-title")))
            .id(egui::Id::unique("camera info"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .show(ctx, |ui| {
                let Some((camera, source)) = &camera else {
                    ui.label(tr!("camera-no-video"));
                    return;
                };
                ui.horizontal(|ui| {
                    // photo (or silhouette) in a box of its own size
                    let width = textures.as_ref().map_or(PHOTO_HEIGHT * 0.5, |t| {
                        let [w, h] = t[0].resolution();
                        PHOTO_HEIGHT * w as f32 / h as f32
                    });
                    // with some room around it, on a slightly darker background
                    let size = egui::vec2(width, PHOTO_HEIGHT) + egui::Vec2::splat(2.0 * PHOTO_PADDING);
                    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
                    ui.painter().rect_filled(rect, 8.0, ui.visuals().extreme_bg_color);
                    let left = rect.left_center() + egui::vec2(PHOTO_PADDING, 0.0);
                    draw_camera(ui.painter(), textures.as_ref(), false, left, PHOTO_HEIGHT);
                    ui.add_space(16.0);
                    ui.vertical(|ui| {
                        let unknown = |s: &str| if s.is_empty() { tr!("camera-unknown") } else { s.to_string() };
                        egui::Grid::new("camera").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                            ui.weak(tr!("camera-model"));
                            ui.strong(unknown(&camera.model));
                            ui.end_row();
                            ui.weak(tr!("camera-serial"));
                            ui.label(unknown(&camera.serial));
                            ui.end_row();
                            ui.weak("Firmware");
                            ui.label(unknown(&camera.firmware));
                            ui.end_row();
                            ui.weak(tr!("camera-lenses"));
                            ui.label(match source {
                                Source::Factory => tr!("camera-lenses-from-file"),
                                Source::Default => tr!("camera-lenses-measured"),
                            });
                            ui.end_row();
                        });
                        if *source == Source::Default {
                            ui.add_space(6.0);
                            ui.weak(tr!("camera-no-calibration"));
                        }
                    });
                });
                if let Some(photo) = CameraPhotos::photo(&camera.model) {
                    ui.add_space(4.0);
                    web_link(ui, egui::RichText::new(photo.credit.text()).small().weak(), photo.link);
                }
            });
        self.camera_photos.open = open;
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn photos_by_model() {
        assert_eq!(model_key("Insta360 ONE X2"), "x2");
        assert_eq!(CameraPhotos::photo("Insta360 X5").map(|p| p.model), Some("Insta360 X5"));
        assert_eq!(CameraPhotos::photo("insta360 one x2").map(|p| p.model), Some("Insta360 ONE X2"));
        // the ONE X and the ONE RS are other cameras
        assert!(CameraPhotos::photo("Insta360 ONE X").is_none());
        assert!(CameraPhotos::photo("Insta360 ONE RS").is_none());
        assert!(CameraPhotos::photo("").is_none());
        // every photo is a valid PNG, and its icon can be seen on the dark strip
        for p in PHOTOS {
            let mut image = image::load_from_memory_with_format(p.png, image::ImageFormat::Png).expect(p.model).to_rgba8();
            lighten(&mut image, ICON_BRIGHTNESS);
            assert!(brightness(&image) > 90.0, "{}: {}", p.model, brightness(&image));
        }
    }
}
