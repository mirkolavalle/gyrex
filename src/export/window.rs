//! Export window (Export menu): its state, opening and closing, and the start of the export.
//! What it shows is in `settings` (the choices), `footer` (progress and buttons) and `preview`.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui;
use eframe::egui_wgpu;
use egui_phosphor::regular as icons;

use super::footer::Pressed;
use super::job::{Exporter, Outcome};
use super::video_encoder::gpu_encoding;
use super::{Aspect, Codec, Engine, Format, Framing, Job, Quality, Source, PREVIEW_BOX, SETTINGS_WIDTH, SPHERICAL_SIZE};
use crate::gpu::view360::{self, View};
use crate::insta360::stabilization::Mode;
use crate::reframe::Keyframes;
use crate::tr;

/// How often the window is redrawn during an export. Not at every frame: the window shares the
/// GPU with the export, and redrawing at its pace slowed it down ~4× (63 vs 13 ms per frame).
const REPAINT_EVERY: Duration = Duration::from_millis(250);

/// State of the Export window.
pub struct ExportWindow {
    pub open: bool,
    pub(super) video: PathBuf,
    pub(super) duration: f64,
    pub(super) range: Option<(f64, f64)>,
    /// Export only the range (otherwise the whole video).
    pub(super) only_range: bool,
    pub(super) format: Format,
    pub(super) aspect: Aspect,
    /// 4K instead of Full HD.
    pub(super) uhd: bool,
    pub(super) framing: Framing,
    /// Keyframes of the video: when there are some, the flat export always follows them.
    pub(super) keyframes: Keyframes,
    pub(super) codec: Codec,
    pub(super) quality: Quality,
    /// Last chosen engine (kept in the settings).
    pub engine: Engine,
    pub(super) stabilization: Mode,
    pub(super) has_gyro: bool,
    pub(super) rolling_shutter: bool,
    pub(super) has_readout: bool,
    pub(super) dynamic_seam: bool,
    /// Colour adjustments of the video, kept up to date by the app (they can change while
    /// the window is open).
    pub color: crate::color::ColorAdjust,
    pub(super) output: PathBuf,
    /// The output was chosen by hand: changing format no longer renames it.
    pub(super) output_chosen: bool,
    /// The export in progress, and how the last one ended.
    pub(super) exporter: Option<Exporter>,
    pub(super) last_outcome: Option<Outcome>,
    /// Closing was asked during the export: "Stop the export?".
    pub(super) confirm_close: bool,
    /// The last export failed to start.
    pub(super) start_error: Option<String>,
    /// Snapshot of the export in progress shown in the preview, with its serial.
    pub(super) snapshot: Option<(u64, f64, egui::TextureHandle)>,
}

impl Default for ExportWindow {
    fn default() -> Self {
        Self {
            open: false,
            video: PathBuf::new(),
            duration: 0.0,
            range: None,
            only_range: false,
            format: Format::Spherical,
            aspect: Aspect::Landscape,
            uhd: false,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: Keyframes::new(),
            codec: Codec::H264,
            quality: Quality::High,
            engine: Engine::Cpu,
            stabilization: Mode::Horizon,
            has_gyro: true,
            rolling_shutter: true,
            has_readout: true,
            dynamic_seam: true,
            color: Default::default(),
            output: PathBuf::new(),
            output_chosen: false,
            exporter: None,
            last_outcome: None,
            confirm_close: false,
            start_error: None,
            snapshot: None,
        }
    }
}

impl ExportWindow {
    /// Whether an export is running (the player then stays paused and is not drawn, to
    /// leave the GPU to the export).
    pub fn is_running(&self) -> bool {
        self.exporter.is_some()
    }

    /// Opens the window for `source`; `only_range` = "Export range…". Format, size,
    /// codec and quality stay as last chosen; the rest is taken from the player.
    pub fn open_for(&mut self, source: Source, only_range: bool) {
        self.open = true;
        if self.exporter.is_some() {
            // an export is running: the choices stay as they are
            return;
        }
        self.video = source.video.to_path_buf();
        self.duration = source.duration;
        self.range = source.range;
        self.only_range = only_range && source.range.is_some();
        self.framing = Framing::from(source.view);
        if let Some(a) = source.view_aspect {
            // the player is in a shape: the export starts from it
            self.format = Format::Flat;
            self.aspect = a;
        }
        self.keyframes = source.keyframes;
        self.stabilization = source.stabilization;
        self.has_gyro = source.has_gyro;
        self.rolling_shutter = source.rolling_shutter;
        self.has_readout = source.has_readout;
        self.dynamic_seam = source.view.dynamic_seam;
        self.output_chosen = false;
        if self.exporter.is_none() {
            self.last_outcome = None;
        }
        self.start_error = None;
        self.output = self.suggested_output();
    }

    /// Start and end (seconds) of what will be exported.
    pub(super) fn span(&self) -> (f64, f64) {
        match (self.only_range, self.range) {
            (true, Some(r)) => r,
            _ => (0.0, self.duration),
        }
    }

    /// The export as chosen in the window.
    pub fn job(&self) -> Job {
        Job {
            video: self.video.clone(),
            span: self.span(),
            format: self.format,
            size: match self.format {
                Format::Spherical => SPHERICAL_SIZE,
                Format::Flat => self.aspect.pixels(self.uhd),
            },
            framing: self.framing,
            keyframes: self.follows_keyframes().then(|| self.keyframes.clone()),
            codec: self.codec,
            quality: self.quality,
            engine: if self.engine == Engine::Gpu && gpu_encoding().is_some() { Engine::Gpu } else { Engine::Cpu },
            stabilization: if self.has_gyro { self.stabilization } else { Mode::Off },
            rolling_shutter: self.rolling_shutter,
            dynamic_seam: self.dynamic_seam,
            color: self.color,
            output: self.output.clone(),
        }
    }

    /// The flat video follows the keyframes (flat format, and the video has some).
    pub(super) fn follows_keyframes(&self) -> bool {
        self.format == Format::Flat && !self.keyframes.is_empty()
    }

    /// Next to the video: `NAME_360.mp4` / `NAME_flat.mp4`, with the range if any
    /// (`NAME_360_2m15s-3m40s.mp4`). The same in every language.
    fn suggested_output(&self) -> PathBuf {
        let stem = self.video.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "video".into());
        let kind = match self.format {
            Format::Spherical => "360",
            Format::Flat => "flat",
        };
        let mut name = format!("{stem}_{kind}");
        if self.format == Format::Flat && self.aspect != Aspect::Landscape {
            name.push_str(&format!("_{}", self.aspect.label().replace(':', "x")));
        }
        if self.follows_keyframes() {
            name.push_str("_reframe");
        }
        if self.only_range {
            let (a, b) = self.span();
            let t = |s: f64| {
                let s = s.max(0.0) as u64;
                format!("{}m{:02}s", s / 60, s % 60)
            };
            name.push_str(&format!("_{}-{}", t(a), t(b)));
        }
        name.push_str(".mp4");
        self.video.with_file_name(name)
    }

    /// Draws the window. `player_view` is the player's current view ("Take from player").
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        player_view: &View,
        rs: Option<&egui_wgpu::RenderState>,
        mut player: Option<&mut crate::playback::Playback>,
    ) {
        if !self.open {
            return;
        }
        self.follow_export(ctx);
        let running = self.is_running();
        let mut open = true;
        let mut pressed = None;
        let before = self.named_after();
        egui::Window::new(format!("{}  {}", icons::EXPORT, tr!("export-title")))
            .id(egui::Id::unique("export"))
            .open(&mut open)
            .collapsible(false)
            // only in width: the height follows the settings
            .resizable([true, false])
            .pivot(egui::Align2::CENTER_CENTER)
            .default_pos(ctx.content_rect().center())
            .min_width(SETTINGS_WIDTH + PREVIEW_BOX + 40.0)
            .show(ctx, |ui| {
                ui.horizontal_top(|ui| {
                    let column = ui.vertical(|ui| {
                        ui.set_width(SETTINGS_WIDTH);
                        ui.add_enabled_ui(!running, |ui| self.settings(ui, player_view));
                        ui.add_space(6.0);
                        self.footer(ui);
                        ui.add_space(4.0);
                        pressed = self.buttons(ui, rs.is_some());
                    });
                    ui.separator();
                    self.preview(ui, player.as_deref(), column.response.rect.height());
                });
            });
        if pressed == Some(Pressed::Export) && let Some(rs) = rs {
            // the graphics card is all for the export
            if let Some(player) = &mut player {
                player.rest();
            }
            self.start(ctx, rs);
        }
        // the suggested name follows the choices, until a file is chosen by hand
        if !self.output_chosen && before != self.named_after() {
            self.output = self.suggested_output();
        }
        if !open || pressed == Some(Pressed::Close) {
            self.close(rs);
        }
    }

    /// The choices the suggested name depends on.
    fn named_after(&self) -> (Format, bool, Aspect, bool) {
        (self.format, self.only_range, self.aspect, self.follows_keyframes())
    }

    /// Takes the outcome of the export when it is over; until then keeps the window up to date.
    fn follow_export(&mut self, ctx: &egui::Context) {
        let Some(e) = &self.exporter else { return };
        if let Some(outcome) = e.progress().outcome {
            self.last_outcome = Some(outcome);
            self.exporter = None;
            self.confirm_close = false;
        } else {
            ctx.request_repaint_after(REPAINT_EVERY);
        }
    }

    /// Starts the export as chosen.
    fn start(&mut self, ctx: &egui::Context, rs: &egui_wgpu::RenderState) {
        let ctx = ctx.clone();
        let wake = move || ctx.request_repaint_after(REPAINT_EVERY);
        match Exporter::start(self.job(), rs.device.clone(), rs.queue.clone(), wake) {
            Ok(e) => {
                self.exporter = Some(e);
                self.snapshot = None;
                self.last_outcome = None;
                self.start_error = None;
            }
            Err(e) => self.start_error = Some(e),
        }
    }

    /// Closes the window; during an export it asks first.
    fn close(&mut self, rs: Option<&egui_wgpu::RenderState>) {
        if self.is_running() {
            self.confirm_close = true;
            return;
        }
        // the preview's parameters on the GPU are no longer needed
        if let Some(rs) = rs {
            view360::release(rs, view360::Slot::Export);
        }
        self.open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggested_names() {
        let mut w = ExportWindow {
            video: PathBuf::from("/v/VID_20250304_160737_00_013.insv"),
            duration: 343.0,
            range: Some((135.0, 220.4)),
            ..Default::default()
        };
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_360.mp4"));
        w.only_range = true;
        w.format = Format::Flat;
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_flat_2m15s-3m40s.mp4"));
        assert_eq!(w.span(), (135.0, 220.4));
        w.aspect = Aspect::Portrait;
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_flat_9x16_2m15s-3m40s.mp4"));
        // keyframes: always followed when present
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_flat_9x16_2m15s-3m40s.mp4"));
        assert!(w.job().keyframes.is_none());
        w.keyframes.set(1.0, crate::reframe::Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 });
        assert_eq!(w.suggested_output(), PathBuf::from("/v/VID_20250304_160737_00_013_flat_9x16_reframe_2m15s-3m40s.mp4"));
        assert!(w.job().keyframes.is_some());
        w.format = Format::Spherical;
        assert!(w.job().keyframes.is_none());
    }
}
