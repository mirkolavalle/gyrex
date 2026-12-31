//! Gyrex: 360 video viewer for the Insta360 ONE X2.

mod app;
mod color;
mod export;
mod gpu;
mod i18n;
mod import;
mod insta360;
mod marks;
mod media;
mod playback;
mod reframe;
mod settings;
mod system;
mod theme;

use eframe::egui;
use gpu::view360;
use media::video;
use settings::Settings;

fn main() -> eframe::Result {
    if let Err(e) = video::init() {
        eprintln!("could not initialize ffmpeg: {e}");
        std::process::exit(1);
    }

    let settings = Settings::load();
    i18n::select(&settings.language);
    if let Some(card) = &settings.graphics_card {
        media::hwdecode::prefer(card);
    }

    // a file or folder to open, given by the desktop (double click on a `.insv`)
    let open_at_start = std::env::args_os().nth(1).map(std::path::PathBuf::from);

    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../packaging/gyrex-256.png"))
        .expect("invalid app icon");
    let options = eframe::NativeOptions {
        wgpu_options: eframe::egui_wgpu::WgpuConfiguration { wgpu_setup: gpu::direct::setup().into(), ..Default::default() },
        viewport: egui::ViewportBuilder::default()
            .with_title("Gyrex")
            // must match the .desktop file name, so the desktop shows the right icon
            .with_app_id("gyrex")
            .with_icon(icon)
            // size used when the window is restored from maximized
            .with_inner_size(app::maximize::WINDOW_SIZE)
            .with_maximized(true),
        ..Default::default()
    };
    let result = eframe::run_native(
        "gyrex",
        options,
        Box::new(|cc| {
            // icon font (Phosphor), usable inside any text
            let mut fonts = egui::FontDefinitions::default();
            egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
            cc.egui_ctx.set_fonts(fonts);
            theme::apply(&cc.egui_ctx, settings.theme);
            let rs = cc.wgpu_render_state.as_ref().ok_or("wgpu not available")?;
            view360::init(rs);
            let ctx = cc.egui_ctx.clone();
            system::on_termination(move || ctx.send_viewport_cmd(egui::ViewportCommand::Close));
            Ok(Box::new(app::Gyrex::new(settings, open_at_start)))
        }),
    );
    // everything is saved by now
    if !media::background::finish() || media::stuck::any() {
        // SAFETY: ends the program at once, without the cleaning up of the libraries, which would
        // wait for the graphics card or crash under a thread that still uses it.
        unsafe { libc::_exit(i32::from(result.is_err())) }
    }
    result
}
