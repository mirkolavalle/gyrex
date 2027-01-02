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
use super::{Aspect, Codec, Engine, Format, Framing, Job, Quality, Source, What, PREVIEW_BOX, SETTINGS_WIDTH, SPHERICAL_SIZE, needs_h265, spherical_size};
use crate::gpu::view360::{self, View};
use crate::insta360::stabilization::Mode;
use crate::marks::Range;
use crate::reframe::Keyframes;
use crate::reframe::speed::Speeds;
use crate::tr;

/// How often the window is redrawn during an export. Not at every frame: the window shares the
/// GPU with the export, and redrawing at its pace slowed it down ~4× (63 vs 13 ms per frame).
const REPAINT_EVERY: Duration = Duration::from_millis(250);

/// A marked range in the list, and whether it is ticked.
pub(super) struct RangeChoice {
    pub range: Range,
    pub export: bool,
}

/// State of the Export window.
pub struct ExportWindow {
    pub open: bool,
    pub(super) video: PathBuf,
    /// Pixels of the video, with the two lenses side by side.
    pub(super) video_size: [u32; 2],
    pub(super) duration: f64,
    /// The ranges marked on the video, as in the player.
    pub(super) ranges: Vec<RangeChoice>,
    /// Export the ticked ranges (otherwise the whole video).
    pub(super) only_ranges: bool,
    /// All of them in one file, one after the other (otherwise a file for each).
    pub(super) join: bool,
    /// The speed changes of the video, as in the player, and whether to apply them.
    pub(super) speeds: Speeds,
    pub(super) apply_speeds: bool,
    pub(super) format: Format,
    pub(super) aspect: Aspect,
    /// Flat video in 4K instead of Full HD, if the video is large enough.
    pub(super) uhd: bool,
    /// 360 video as large as the original instead of 4K.
    pub(super) original_size: bool,
    pub(super) framing: Framing,
    /// Where the 360 video looks when it opens (degrees, 0 = ahead).
    pub(super) center: f32,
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
    /// Folder and file chosen by hand; otherwise next to the video, with a name that follows the
    /// choices. The file only counts when there is one to make.
    pub(super) folder: Option<PathBuf>,
    pub(super) file: Option<PathBuf>,
    /// The export in progress, and how the last one ended.
    pub(super) exporter: Option<Exporter>,
    pub(super) last_outcome: Option<Outcome>,
    /// The files it finished, and how many it had to make.
    pub(super) last_done: (Vec<PathBuf>, usize),
    /// What it was asked, with all the choices of that moment.
    pub(super) last_jobs: Vec<Job>,
    /// Closing was asked during the export: "Stop the export?".
    pub(super) confirm_close: bool,
    /// Export was pressed with files to overwrite, and these choices: "Overwrite it?".
    pub(super) confirm_overwrite: Option<Vec<Job>>,
    /// The file that the system's dialog has just asked about: not to be asked twice.
    pub(super) agreed: Option<PathBuf>,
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
            video_size: SPHERICAL_SIZE,
            duration: 0.0,
            ranges: Vec::new(),
            only_ranges: false,
            join: false,
            speeds: Speeds::default(),
            apply_speeds: true,
            format: Format::Spherical,
            aspect: Aspect::Landscape,
            uhd: false,
            original_size: false,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            center: 0.0,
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
            folder: None,
            file: None,
            exporter: None,
            last_outcome: None,
            last_jobs: Vec::new(),
            last_done: (Vec::new(), 0),
            confirm_close: false,
            confirm_overwrite: None,
            agreed: None,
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

    /// Like `is_running`, but false as soon as the export is over, even while nothing is drawn.
    pub fn is_working(&self) -> bool {
        self.exporter.as_ref().is_some_and(|e| e.progress().outcome.is_none())
    }

    /// Opens the window for `source`, to export `what`. Format, shape, codec and quality stay as
    /// last chosen, the 360 video starts from 4K and looks ahead; the rest is taken from the player.
    pub fn open_for(&mut self, source: Source, what: What) {
        self.open = true;
        if self.exporter.is_some() {
            // an export is running: the choices stay as they are
            return;
        }
        self.video = source.video.to_path_buf();
        self.video_size = source.size;
        self.original_size = false;
        self.center = 0.0;
        self.duration = source.duration;
        self.only_ranges = !source.ranges.is_empty();
        let ticked = |i: usize| !matches!(what, What::Range(only) if only != i);
        self.ranges = source.ranges.into_iter().enumerate().map(|(i, range)| RangeChoice { range, export: ticked(i) }).collect();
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
        self.join = false;
        (self.speeds, self.apply_speeds) = (source.speeds, true);
        (self.folder, self.file) = (None, None);
        (self.confirm_overwrite, self.agreed) = (None, None);
        self.last_outcome = None;
        self.last_jobs.clear();
        self.start_error = None;
    }

    /// The ranges of the player, which can change while the window is open: one that has kept its
    /// start or its end keeps its tick, a new one is ticked.
    fn follow_ranges(&mut self, ranges: &[Range]) {
        if ranges.iter().eq(self.ranges.iter().map(|c| &c.range)) {
            return;
        }
        let ticked = |r: &Range| self.ranges.iter().find(|c| c.range.start == r.start || c.range.end == r.end).is_none_or(|c| c.export);
        self.ranges = ranges.iter().map(|r| RangeChoice { range: *r, export: ticked(r) }).collect();
        self.only_ranges &= !ranges.is_empty();
    }

    /// The files to make: the spans (seconds) in each, and where it goes.
    pub(super) fn files(&self) -> Vec<(Vec<(f64, f64)>, PathBuf)> {
        let mut files: Vec<_> = if self.only_ranges {
            let ticked = self.ranges.iter().enumerate().filter(|(_, c)| c.export);
            let ticked: Vec<_> = ticked.map(|(i, c)| (i, (c.range.start, c.range.end))).collect();
            if self.join && ticked.len() > 1 {
                let output = self.suggested_output(&format!("_{}_ranges", ticked.len()));
                vec![(ticked.into_iter().map(|(_, span)| span).collect(), output)]
            } else {
                ticked.into_iter().map(|(i, span)| (vec![span], self.suggested_output(&self.range_suffix(i)))).collect()
            }
        } else {
            vec![(vec![(0.0, self.duration)], self.suggested_output(""))]
        };
        if let ([(_, output)], Some(file)) = (&mut files[..], &self.file) {
            output.clone_from(file);
        }
        files
    }

    /// The speed changes for a file made of `spans`: none if they do not touch it.
    fn speeds_for(&self, spans: &[(f64, f64)]) -> Speeds {
        if self.apply_speeds && spans.iter().any(|(a, b)| self.speeds.any_between(*a, *b)) { self.speeds.clone() } else { Speeds::default() }
    }

    /// Seconds of the recording in all the files and how long they last with the speed changes; `None` if
    /// there is no change in them.
    pub(super) fn changed_length(&self) -> Option<(f64, f64)> {
        let spans: Vec<_> = self.files().into_iter().flat_map(|(spans, _)| spans).collect();
        let sum = |length: &dyn Fn(f64, f64) -> f64| spans.iter().map(|(a, b)| length(*a, *b)).sum();
        let changed = spans.iter().any(|(a, b)| self.speeds.any_between(*a, *b));
        changed.then(|| (sum(&|a, b| b - a), sum(&|a, b| self.speeds.lasting(a, b))))
    }

    /// Size in pixels of what comes out.
    pub(super) fn size(&self) -> [u32; 2] {
        match self.format {
            Format::Spherical => spherical_size(self.original_size, self.video_size),
            Format::Flat => self.aspect.pixels(self.uhd && self.is_4k()),
        }
    }

    /// The video is 4K or larger.
    pub(super) fn is_4k(&self) -> bool {
        self.video_size[0] >= SPHERICAL_SIZE[0]
    }

    /// The chosen engine, or the processor if the graphics card cannot encode.
    fn engine(&self) -> Engine {
        if gpu_encoding().is_some() { self.engine } else { Engine::Cpu }
    }

    /// The codec is H.265 whatever was chosen: the graphics card has no other for this size.
    pub(super) fn only_h265(&self) -> bool {
        needs_h265(self.engine(), self.size())
    }

    /// The export as chosen in the window, a job for each file.
    fn jobs(&self) -> Vec<Job> {
        let job = |(spans, output): (Vec<_>, _)| Job {
            video: self.video.clone(),
            speeds: self.speeds_for(&spans),
            spans,
            format: self.format,
            size: self.size(),
            framing: if self.format == Format::Spherical { Framing::center(self.center) } else { self.framing },
            keyframes: self.follows_keyframes().then(|| self.keyframes.clone()),
            codec: if self.only_h265() { Codec::H265 } else { self.codec },
            quality: self.quality,
            engine: self.engine(),
            stabilization: if self.has_gyro { self.stabilization } else { Mode::Off },
            rolling_shutter: self.rolling_shutter,
            dynamic_seam: self.dynamic_seam,
            color: self.color,
            output,
            light: false,
        };
        self.files().into_iter().map(job).collect()
    }

    /// The files that the export would overwrite. Not those that it has just made with these very
    /// choices: right after an export the warning would look like a problem.
    pub(super) fn overwritten(&self) -> Vec<PathBuf> {
        let just_made = |j: &Job| self.last_done.0.contains(&j.output) && self.last_jobs.contains(j);
        self.jobs().into_iter().filter(|j| j.output.exists() && !just_made(j)).map(|j| j.output).collect()
    }

    /// How many of them are still to be asked about.
    pub(super) fn to_ask(&self) -> usize {
        self.overwritten().iter().filter(|f| self.agreed.as_ref() != Some(f)).count()
    }

    /// The file chosen in the system's dialog. With the suggested name only the folder counts, so that
    /// the name still follows the choices.
    pub(super) fn take_file(&mut self, file: PathBuf) {
        self.last_outcome = None;
        (self.folder, self.file) = (file.parent().map(PathBuf::from), None);
        if self.files().first().is_none_or(|(_, suggested)| *suggested != file) {
            self.file = Some(file);
        }
    }

    /// How the last export ended, and the question about the files, are of the choices of that moment:
    /// gone as soon as one changes.
    fn forget_if_changed(&mut self) {
        if self.last_outcome.is_none() && self.start_error.is_none() && self.confirm_overwrite.is_none() {
            return;
        }
        let jobs = self.jobs();
        if jobs != self.last_jobs {
            (self.last_outcome, self.start_error) = (None, None);
        }
        if self.confirm_overwrite.as_ref().is_some_and(|asked| *asked != jobs) {
            self.confirm_overwrite = None;
        }
    }

    /// The flat video follows the keyframes (flat format, and the video has some).
    pub(super) fn follows_keyframes(&self) -> bool {
        self.format == Format::Flat && !self.keyframes.is_empty()
    }

    /// What tells the file of a range from the others: its times (`_2m15s-3m40s`).
    fn range_suffix(&self, i: usize) -> String {
        let t = |s: f64| {
            let s = s.max(0.0) as u64;
            format!("{}m{:02}s", s / 60, s % 60)
        };
        let times = |c: &RangeChoice| format!("_{}-{}", t(c.range.start), t(c.range.end));
        let these = times(&self.ranges[i]);
        // short ranges within the same seconds, ticked or not: the name of one does not depend on it
        let same = self.ranges[..i].iter().filter(|c| times(c) == these).count();
        if same > 0 { format!("{these}_{}", same + 1) } else { these }
    }

    /// Next to the video, or in the chosen folder: `NAME_360.mp4` / `NAME_flat.mp4`, with `suffix` for
    /// the ranges. The same in every language.
    fn suggested_output(&self, suffix: &str) -> PathBuf {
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
        name.push_str(suffix);
        name.push_str(".mp4");
        match &self.folder {
            Some(folder) => folder.join(name),
            None => self.video.with_file_name(name),
        }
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
        if let Some(player) = player.as_deref()
            && !running
            && player.path == self.video
        {
            self.follow_ranges(player.marks().ranges());
            if self.speeds != *player.speeds() {
                self.speeds = player.speeds().clone();
            }
        }
        if !running {
            self.forget_if_changed();
        }
        let mut open = true;
        let mut pressed = None;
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
                        ui.add_space(2.0);
                        let agreed = self.footer(ui);
                        pressed = self.buttons(ui, rs.is_some()).or(agreed);
                    });
                    // as tall as the settings: by itself it takes the whole window, which then never gets shorter
                    let height = column.response.rect.height();
                    ui.allocate_ui(egui::vec2(0.0, height), |ui| ui.separator());
                    self.preview(ui, player.as_deref(), height);
                });
            });
        if pressed == Some(Pressed::Export) && self.to_ask() > 0 {
            self.confirm_overwrite = Some(self.jobs());
        } else if let Some(Pressed::Export | Pressed::Overwrite) = pressed
            && let Some(rs) = rs
        {
            // the graphics card is all for the export
            if let Some(player) = &mut player {
                player.rest();
            }
            self.start(ctx, rs);
        }
        if !open || pressed == Some(Pressed::Close) {
            self.close(rs);
        }
    }

    /// Takes the outcome of the export when it is over; until then keeps the window up to date.
    fn follow_export(&mut self, ctx: &egui::Context) {
        let Some(e) = &self.exporter else { return };
        let p = e.progress();
        if let Some(outcome) = p.outcome {
            self.last_outcome = Some(outcome);
            self.last_done = (p.done, p.files);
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
        let jobs = self.jobs();
        let (device, queue) = crate::gpu::direct::for_export(rs);
        (self.confirm_overwrite, self.agreed) = (None, None);
        (self.last_outcome, self.start_error) = (None, None);
        self.last_done = (Vec::new(), 0);
        self.last_jobs.clone_from(&jobs);
        match Exporter::start(jobs, device, queue, wake) {
            Ok(e) => {
                self.exporter = Some(e);
                self.snapshot = None;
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

    fn window(ranges: &[(f64, f64)], what: What) -> ExportWindow {
        let mut w = ExportWindow::default();
        w.open_for(source(&View::default(), ranges), what);
        w
    }

    fn source<'a>(view: &'a View, ranges: &[(f64, f64)]) -> Source<'a> {
        Source {
            video: std::path::Path::new("/v/VID_20250304_160737_00_013.insv"),
            size: SPHERICAL_SIZE,
            duration: 343.0,
            ranges: list(ranges),
            view,
            view_aspect: None,
            stabilization: Mode::Horizon,
            has_gyro: true,
            rolling_shutter: true,
            has_readout: true,
            keyframes: Keyframes::new(),
            speeds: Speeds::default(),
        }
    }

    /// No warning about the files just made, but it is back as soon as a choice changes.
    #[test]
    fn warns_before_overwriting() {
        let folder = std::env::temp_dir().join(format!("gyrex-overwritten-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut w = window(&[(1.0, 5.0), (10.0, 20.0)], What::Video);
        w.folder = Some(folder.clone());
        assert_eq!(w.overwritten().len(), 0);
        let jobs = w.jobs();
        for j in &jobs {
            std::fs::write(&j.output, "").unwrap();
        }
        assert_eq!(w.overwritten().len(), 2, "files of before");

        w.last_done = (jobs.iter().map(|j| j.output.clone()).collect(), 2);
        w.last_jobs = jobs;
        assert_eq!(w.overwritten().len(), 0, "just made");
        w.quality = if w.quality == Quality::High { Quality::Medium } else { Quality::High };
        assert_eq!(w.overwritten().len(), 2, "another quality, same names");
        w.quality = if w.quality == Quality::High { Quality::Medium } else { Quality::High };
        w.last_done.0.pop();
        assert_eq!(w.overwritten().len(), 1, "stopped before the second");

        w.open_for(source(&View::default(), &[(1.0, 5.0), (10.0, 20.0)]), What::Video);
        w.folder = Some(folder.clone());
        assert_eq!(w.overwritten().len(), 2, "opened again");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// Asked before overwriting, once, and the last export is forgotten when a choice changes.
    #[test]
    fn asks_and_forgets() {
        let folder = std::env::temp_dir().join(format!("gyrex-asked-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut w = window(&[], What::Video);
        w.take_file(folder.join("mine.mp4"));
        assert_eq!(w.to_ask(), 0, "not there yet");
        std::fs::write(folder.join("mine.mp4"), "").unwrap();
        assert_eq!(w.to_ask(), 1);
        w.agreed = Some(folder.join("mine.mp4"));
        assert_eq!((w.to_ask(), w.overwritten().len()), (0, 1), "the dialog has asked");

        // exported: nothing to ask with the same choices
        let ended = |w: &mut ExportWindow| {
            (w.agreed, w.last_jobs, w.last_done) = (None, w.jobs(), (vec![w.jobs()[0].output.clone()], 1));
            w.last_outcome = Some(Outcome::Completed { bytes: 1, elapsed: Duration::ZERO });
            w.forget_if_changed();
            assert!(w.last_outcome.is_some() && w.to_ask() == 0);
        };
        ended(&mut w);
        w.format = Format::Flat;
        w.forget_if_changed();
        assert_eq!((w.last_outcome.is_none(), w.to_ask()), (true, 1), "another format in the same file");

        // the question is about the choices of when it was asked
        w.confirm_overwrite = Some(w.jobs());
        w.forget_if_changed();
        assert!(w.confirm_overwrite.is_some());
        w.quality = if w.quality == Quality::High { Quality::Medium } else { Quality::High };
        w.forget_if_changed();
        assert!(w.confirm_overwrite.is_none());

        // the same file chosen again
        ended(&mut w);
        w.take_file(folder.join("mine.mp4"));
        assert!(w.last_outcome.is_none());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    /// The suggested name, accepted in another folder, still follows the choices; one's own does not.
    #[test]
    fn name_chosen_by_hand() {
        let mut w = window(&[], What::Video);
        w.format = Format::Flat;
        w.take_file("/out/VID_20250304_160737_00_013_flat.mp4".into());
        w.format = Format::Spherical;
        assert_eq!(w.files()[0].1, PathBuf::from("/out/VID_20250304_160737_00_013_360.mp4"));
        w.take_file("/out/mine.mp4".into());
        w.format = Format::Flat;
        assert_eq!(w.files()[0].1, PathBuf::from("/out/mine.mp4"));
        // and back to the suggested one
        w.take_file("/other/VID_20250304_160737_00_013_flat.mp4".into());
        w.aspect = Aspect::Square;
        assert_eq!(w.files()[0].1, PathBuf::from("/other/VID_20250304_160737_00_013_flat_1x1.mp4"));
    }

    fn list(ranges: &[(f64, f64)]) -> Vec<Range> {
        ranges.iter().map(|&(start, end)| Range { start, end }).collect()
    }

    fn names(w: &ExportWindow) -> Vec<String> {
        w.files().iter().map(|(_, f)| f.to_string_lossy().replace("/v/VID_20250304_160737_00_013", "")).collect()
    }

    fn ticks(w: &ExportWindow) -> Vec<bool> {
        w.ranges.iter().map(|c| c.export).collect()
    }

    #[test]
    fn suggested_names() {
        let mut w = window(&[(135.0, 220.4)], What::Video);
        w.only_ranges = false;
        assert_eq!(names(&w), ["_360.mp4"]);
        w.only_ranges = true;
        w.format = Format::Flat;
        assert_eq!(names(&w), ["_flat_2m15s-3m40s.mp4"]);
        assert_eq!(w.files()[0].0, [(135.0, 220.4)]);
        w.aspect = Aspect::Portrait;
        assert_eq!(names(&w), ["_flat_9x16_2m15s-3m40s.mp4"]);
        // keyframes: always followed when present
        assert!(w.jobs()[0].keyframes.is_none());
        w.keyframes.set(1.0, crate::reframe::Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 });
        assert_eq!(names(&w), ["_flat_9x16_reframe_2m15s-3m40s.mp4"]);
        assert!(w.jobs()[0].keyframes.is_some());
        w.format = Format::Spherical;
        assert!(w.jobs()[0].keyframes.is_none());
    }

    /// A file for each ticked range, in order, all with different names.
    #[test]
    fn a_file_for_each_range() {
        let ranges = [(5.0, 15.0), (20.1, 20.4), (20.5, 20.9), (60.0, 90.0)];
        assert_eq!(ticks(&window(&ranges, What::Range(2))), [false, false, true, false]);
        let mut w = window(&ranges, What::Video);
        assert_eq!(names(&w), ["_360_0m05s-0m15s.mp4", "_360_0m20s-0m20s.mp4", "_360_0m20s-0m20s_2.mp4", "_360_1m00s-1m30s.mp4"]);
        w.ranges[1].export = false;
        w.ranges[3].export = false;
        assert_eq!(names(&w), ["_360_0m05s-0m15s.mp4", "_360_0m20s-0m20s_2.mp4"]);
        assert_eq!(w.jobs().iter().map(|j| j.spans.clone()).collect::<Vec<_>>(), [[(5.0, 15.0)], [(20.5, 20.9)]]);
        // the chosen folder is for all, the chosen name only if there is one file
        w.folder = Some("/out".into());
        w.file = Some("/out/mine.mp4".into());
        assert_eq!(names(&w), ["/outVID_20250304_160737_00_013_360_0m05s-0m15s.mp4", "/outVID_20250304_160737_00_013_360_0m20s-0m20s_2.mp4"].map(|n| n.replace("/out", "/out/")));
        w.ranges[0].export = false;
        assert_eq!(names(&w), ["/out/mine.mp4"]);
        w.ranges[2].export = false;
        assert!(w.files().is_empty());
        w.only_ranges = false;
        assert_eq!(w.files().len(), 1);
        assert_eq!(window(&[], What::Video).files()[0].0, [(0.0, 343.0)]);
    }

    /// Never larger than the video, 4K unless asked; flat in 4K only from a 4K video.
    #[test]
    fn sizes() {
        let mut w = window(&[], What::Video);
        let mut size = |video, format, large| {
            (w.video_size, w.format, w.original_size, w.uhd) = (video, format, large, large);
            w.jobs()[0].size
        };
        for (video, small) in [([2560, 1280], [2560, 1280]), ([3840, 1920], [3840, 1920]), ([5760, 2880], [3840, 1920]), ([9824, 4912], [3840, 1920])] {
            assert_eq!([size(video, Format::Spherical, false), size(video, Format::Spherical, true)], [small, video]);
            let flat = if video[0] < 3840 { [1920, 1080] } else { [3840, 2160] };
            assert_eq!([size(video, Format::Flat, false), size(video, Format::Flat, true)], [[1920, 1080], flat]);
        }
        // the window opens on 4K, whatever was chosen before
        w.open_for(source(&View::default(), &[]), What::Video);
        assert!(!w.original_size);
    }

    /// The center is only of the 360 video, and is straight ahead each time the window opens.
    #[test]
    fn center_of_the_360() {
        let mut w = window(&[], What::Video);
        w.framing.yaw = 30.0;
        assert_eq!(w.jobs()[0].framing.yaw, 0.0);
        w.center = -120.0;
        assert_eq!(w.jobs()[0].framing, Framing::center(-120.0));
        w.format = Format::Flat;
        assert_eq!(w.jobs()[0].framing.yaw, 30.0);
        w.open_for(source(&View::default(), &[]), What::Video);
        assert_eq!(w.center, 0.0);
    }

    /// The ticked ranges in one file; it only matters with at least two.
    #[test]
    fn one_file_for_all() {
        let mut w = window(&[(5.0, 15.0), (20.0, 30.0), (60.0, 90.0)], What::Video);
        assert_eq!(w.files().len(), 3);
        w.join = true;
        assert_eq!(names(&w), ["_360_3_ranges.mp4"]);
        w.ranges[1].export = false;
        assert_eq!(names(&w), ["_360_2_ranges.mp4"]);
        assert_eq!(w.jobs()[0].spans, [(5.0, 15.0), (60.0, 90.0)]);
        w.file = Some("/out/mine.mp4".into());
        assert_eq!(names(&w), ["/out/mine.mp4"]);
        w.file = None;
        w.ranges[0].export = false;
        assert_eq!(names(&w), ["_360_1m00s-1m30s.mp4"]);
        w.only_ranges = false;
        assert_eq!(names(&w), ["_360.mp4"]);
    }

    /// Applied unless asked not to, and only to the files that they touch.
    #[test]
    fn speed_changes() {
        use crate::marks::Change::{MarkEnd, MarkStart};
        use crate::reframe::speed::Change;
        let mut speeds = Speeds::new(343.0);
        speeds.apply(Change::Place(MarkStart(10.0)));
        speeds.apply(Change::Place(MarkEnd(20.0)));
        speeds.apply(Change::Gradual(0, false));
        let mut w = ExportWindow::default();
        w.open_for(Source { speeds: speeds.clone(), ..source(&View::default(), &[(5.0, 14.0), (60.0, 90.0)]) }, What::Video);
        let applied = |w: &ExportWindow| w.jobs().iter().map(|j| !j.speeds.is_empty()).collect::<Vec<_>>();
        assert_eq!((applied(&w), w.changed_length()), (vec![true, false], Some((39.0, 37.0))));
        w.ranges[0].export = false;
        assert_eq!((applied(&w), w.changed_length()), (vec![false], None));
        w.only_ranges = false;
        assert_eq!((applied(&w), w.changed_length()), (vec![true], Some((343.0, 338.0))));
        w.apply_speeds = false;
        assert_eq!(applied(&w), [false]);
        w.open_for(Source { speeds, ..source(&View::default(), &[]) }, What::Video);
        assert!(w.apply_speeds, "opened again");
    }

    /// The ranges changed in the player while the window is open.
    #[test]
    fn follows_the_player() {
        let mut w = window(&[(5.0, 15.0), (20.0, 30.0)], What::Video);
        w.ranges[1].export = false;
        w.follow_ranges(&list(&[(5.0, 15.0), (20.0, 25.0), (40.0, 50.0)]));
        assert_eq!(ticks(&w), [true, false, true]);
        w.follow_ranges(&list(&[(22.0, 25.0)]));
        assert_eq!((ticks(&w), w.only_ranges), (vec![false], true));
        w.follow_ranges(&[]);
        assert!(!w.only_ranges && w.files().len() == 1);
    }
}
