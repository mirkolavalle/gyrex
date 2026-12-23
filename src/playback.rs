//! Playback: clock, pause/play, choice of the frame to show.

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::Instant;

use eframe::egui;
use eframe::egui_wgpu;

use crate::media::audio::Audio;
use crate::insta360::gyro_sync;
use crate::insta360::camera_store::{self, Measurement};
use crate::insta360::lens_rotation;
use crate::insta360::lenses::{Lenses, RotationSource, Source};
use crate::insta360::seam::{SECTORS, SeamTracker, Shift};
use crate::insta360::stabilization::{self, Mode, Stabilizer};
use crate::app::timeline::{Filmstrip, Zoom};
use crate::color::ColorAdjust;
use crate::insta360::trailer::Trailer;
use crate::media::background::{FrameServer, Priority, Scrubber};
use crate::media::hwdecode;
use crate::media::video::{self, Next, Picture, VideoReader};
use crate::gpu::view360::{self, Slot};
use crate::reframe::{self, Keyframes};
use crate::tr;

/// How long to wait after a keyframes change before writing the file (a drag changes them
/// at every frame).
const KEYFRAMES_SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

/// A video starts when its thumbnail and the first ones of the timeline are done, but at most
/// after this time.
const PREPARE: std::time::Duration = std::time::Duration::from_secs(3);

pub struct Playback {
    pub path: PathBuf,
    /// The 360 view this video is shown in.
    slot: Slot,
    reader: VideoReader<Picture>,
    /// `None` if the file has no audio or the audio output is not available.
    audio: Option<Audio>,
    /// Why there is no audio (if it is because of an error).
    pub audio_warning: Option<String>,
    /// Camera orientation from the gyroscope; `None` if the file has no IMU data.
    pub stabilizer: Option<Stabilizer>,
    pub sync: SyncState,
    /// Result of the automatic synchronization, when it arrives.
    sync_result: Option<Receiver<Result<Vec<gyro_sync::SyncPoint>, String>>>,
    /// Stops the synchronization if the video is closed earlier.
    stop_sync: Arc<AtomicBool>,
    pub duration: Option<f64>,
    pub size: [usize; 2],
    /// Time of the frame shown, in seconds.
    pub position: f64,
    /// Frames dropped because decoding was lagging behind.
    pub dropped: u64,
    pub paused: bool,
    pub finished: bool,
    /// Just opened, waiting to start by itself (see `PREPARE`), since this instant.
    preparing: Option<Instant>,
    /// Video time at the instant `start` (playback clock).
    base: f64,
    start: Instant,
    /// When decoding was last started again after an error.
    reopened: Option<Instant>,
    /// Already decoded, waiting for its moment to come.
    next: Option<Picture>,
    /// Shifts of the dynamic stitching for the frame shown (latest measurement).
    pub seam_shifts: [Shift; SECTORS],
    /// The camera that recorded the file (from the trailer), if known.
    pub camera: Option<crate::insta360::trailer::Camera>,
    /// Where the lens geometry comes from (factory calibration or default values).
    pub lens_source: crate::insta360::lenses::Source,
    /// Geometry of the lenses now in use (changes when the rotation measurement ends).
    lenses: Lenses,
    /// Rotation between the lenses of this camera: stored, being measured, or the default.
    pub rotation: RotationState,
    /// Result of the measurement of the rotation, when it arrives.
    rotation_result: Option<Receiver<Result<Measurement, String>>>,
    /// Stops the measurement of the rotation if the video is closed earlier.
    stop_rotation: Arc<AtomicBool>,
    ctx: egui::Context,
    /// Frames sent to the seam measurement thread, and its results.
    seam_jobs: SyncSender<SeamJob>,
    seam_results: Receiver<[Shift; SECTORS]>,
    /// Keyframe preview while dragging the progress bar.
    scrubber: Scrubber,
    /// The progress bar is being dragged: normal playback is suspended.
    scrubbing: bool,
    /// Thumbnails for the timeline (main player only).
    pub filmstrip: Option<Filmstrip>,
    /// Part of the video shown by the timeline.
    pub timeline_zoom: Zoom,
    /// Start and end of the range to export (I/O keys), if marked.
    mark_in: Option<f64>,
    mark_out: Option<f64>,
    /// Reframing keyframes of this video (main player only; empty in the preview).
    pub keyframes: Keyframes,
    /// Keyframes changed and not yet written, since this instant.
    keyframes_unsaved: Option<Instant>,
    /// Colour adjustments of this video (main player only), and since when they wait to be written.
    pub color: ColorAdjust,
    color_unsaved: Option<Instant>,
    /// The view was moved by hand away from the keyframes (between two of them, or while
    /// playing): it stays where the user put it until the next Play, jump or F.
    pub free_view: bool,
}

/// A decoder that fails again within this time is given up.
const REOPEN_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(3);

/// A frame to measure the seam on.
struct SeamJob {
    picture: Picture,
    /// After opening or a jump: forget the previous values.
    reset: bool,
}

impl Playback {
    /// Opens the file, shows the first frame and starts.
    /// In the `Preview` view it is lighter: no gyroscope synchronization (default offset)
    /// and no dynamic stitching, two heavy jobs not worth it for a small preview.
    pub fn open(path: &Path, slot: Slot, ctx: &egui::Context, rs: &egui_wgpu::RenderState) -> Result<Self, String> {
        let (reader, first) = start_reader(path, slot, 0.0, ctx, rs)?;
        let (audio, audio_warning) = open_audio(path, 0.0, &reader);
        let trailer = Trailer::read(path).unwrap_or_else(|e| {
            eprintln!("trailer: {e}");
            None
        });
        let stabilizer = trailer.as_ref().and_then(Stabilizer::from_trailer);
        let size = first.size();
        let lenses = Lenses::from_trailer(trailer.as_ref(), size[0] as f32, size[1] as f32);
        view360::set_lenses(rs, slot, lenses);
        let light = slot == Slot::Preview;
        let (seam_jobs, seam_results) = if light {
            // nobody measures: what is sent is dropped, nothing comes back
            (mpsc::sync_channel(1).0, mpsc::channel().1)
        } else {
            start_seam(lenses, size[0], size[1], ctx)?
        };
        // the small copy of the video, if there is one, for the work that does not need the details:
        // looked for once, by the first thread that needs it (it takes ~0.1 s)
        let small = {
            let path = path.to_path_buf();
            Arc::new(LazyLock::new(move || video::proxy(&path)))
        };
        // the offset of the gyroscope: from the times of the file, or measured on the images in the
        // background (only if there is a gyroscope)
        let file_offset = trailer.as_ref().and_then(stabilization::file_offset_ms);
        let stop_sync = Arc::new(AtomicBool::new(false));
        let (sync, sync_result) = match (&stabilizer, reader.duration) {
            // already in the stabilizer
            (Some(_), _) if let Some(offset_ms) = file_offset => (SyncState::FromFile { offset_ms }, None),
            _ if light => (SyncState::Failed(tr!("player-sync-preview")), None),
            (Some(_), Some(duration)) => {
                let (send, receive) = mpsc::channel();
                let (p, small, stop, ctx) = (path.to_path_buf(), Arc::clone(&small), Arc::clone(&stop_sync), ctx.clone());
                let spawned = thread::Builder::new().name("gyro-sync".into()).spawn(move || {
                    let measure = |images: &Path| gyro_sync::measure_offsets(&p, images, duration, &|| stop.load(Ordering::Relaxed));
                    let outcome = match small.as_deref().map(measure) {
                        Some(Ok(points)) => Ok(points),
                        Some(Err(e)) => {
                            eprintln!("small copy not used: {e}");
                            measure(&p)
                        }
                        None => measure(&p),
                    };
                    let _ = send.send(outcome);
                    ctx.request_repaint();
                });
                match spawned {
                    Ok(_) => (SyncState::Running, Some(receive)),
                    Err(e) => (SyncState::Failed(e.to_string()), None),
                }
            }
            _ => (SyncState::Failed(tr!("player-sync-no-gyro")), None),
        };
        // one reader for all the work beside playback
        let frames = FrameServer::start(path, move || (**small).clone())?;
        let scrubber = {
            let ctx = ctx.clone();
            Scrubber::new(frames.clone(), move || ctx.request_repaint())
        };
        let filmstrip = match reader.duration {
            Some(duration) if !light => {
                let ctx = ctx.clone();
                Filmstrip::start(frames.clone(), duration, lenses, move || ctx.request_repaint())
                    .inspect_err(|e| eprintln!("filmstrip: {e}"))
                    .ok()
            }
            _ => None,
        };
        // still on the first frame until the quick work is done
        let preparing = filmstrip.is_some().then(Instant::now);
        if let Some(a) = &audio {
            a.set_paused(preparing.is_some());
        }
        let position = first.time();
        let _ = seam_jobs.send(SeamJob { picture: first, reset: true });
        let camera = trailer.as_ref().and_then(Trailer::camera);
        // rotation between the lenses: measured once per camera, in the background
        let stop_rotation = Arc::new(AtomicBool::new(false));
        let stored = camera.as_ref().and_then(|c| camera_store::cached(&c.serial));
        // the first `camera_store::VIDEOS` videos of each camera are measured, then averaged
        let video_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let more = stored.as_ref().is_none_or(|m| m.wants_more() && !m.has_video(&video_name));
        let (rotation, rotation_result) = match (&camera, stored) {
            (_, Some(m)) if lenses.rotation == RotationSource::Measured && (light || !more) => {
                (RotationState::Measured(m), None)
            }
            (Some(c), _) if !light && more && lenses.source == Source::Factory && !c.serial.is_empty() => {
                match start_rotation_measurement(path, reader.duration, frames, c, Arc::clone(&stop_rotation), ctx) {
                    Ok(receive) => (RotationState::Running, Some(receive)),
                    Err(e) => (RotationState::Failed(e), None),
                }
            }
            _ => (RotationState::Default, None),
        };
        Ok(Self {
            path: path.to_path_buf(),
            slot,
            audio,
            audio_warning,
            stabilizer,
            sync,
            sync_result,
            stop_sync,
            duration: reader.duration,
            reader,
            size,
            position,
            dropped: 0,
            paused: preparing.is_some(),
            finished: false,
            preparing,
            base: position,
            start: Instant::now(),
            reopened: None,
            next: None,
            seam_shifts: [Shift::default(); SECTORS],
            camera,
            lens_source: lenses.source,
            lenses,
            rotation,
            rotation_result,
            stop_rotation,
            ctx: ctx.clone(),
            seam_jobs,
            seam_results,
            scrubber,
            filmstrip,
            timeline_zoom: Zoom::default(),
            mark_in: None,
            mark_out: None,
            keyframes: if slot == Slot::Main { reframe::load(path) } else { Keyframes::new() },
            keyframes_unsaved: None,
            color: if slot == Slot::Main { crate::color::load(path) } else { ColorAdjust::default() },
            color_unsaved: None,
            free_view: false,
            scrubbing: false,
        })
    }

    /// Jumps to second `t` (keeping pause or playback).
    pub fn seek(&mut self, t: f64, ctx: &egui::Context, rs: &egui_wgpu::RenderState) -> Result<(), String> {
        let max = self.duration.map_or(f64::MAX, |d| (d - 0.5).max(0.0));
        let t = t.clamp(0.0, max);
        self.free_view = false;
        // first close the old decoder, then open the new one: never the memory of both
        self.next = None;
        let _promise = self.promise();
        self.reader.close();
        let (reader, first) = start_reader(&self.path, self.slot, t, ctx, rs)?;
        // end of the preview: forget its frames still on the way
        self.scrubbing = false;
        let _ = self.scrubber.latest();
        // first close the old audio, then open the new one
        self.audio = None;
        (self.audio, self.audio_warning) = open_audio(&self.path, first.time(), &reader);
        self.reader = reader;
        self.position = first.time();
        self.base = first.time();
        self.start = Instant::now();
        self.next = None;
        if self.finished {
            // after the end, restart paused at the chosen point
            self.finished = false;
            self.paused = true;
        }
        if let Some(a) = &self.audio {
            a.set_paused(self.paused);
        }
        let _ = self.seam_jobs.send(SeamJob { picture: first, reset: true });
        Ok(())
    }

    /// Keeps for the player the memory of its decoder, while it is closed and opened again.
    fn promise(&self) -> hwdecode::Promise {
        let [w, h] = self.size;
        hwdecode::Promise::new(hwdecode::decoder_memory(w as u32, h as u32))
    }

    /// Starts decoding again from second `t` after an error, without touching the audio: with the
    /// 8K videos of the X5 the decoder of some GPUs now and then hangs and is reset by the system.
    /// False if it has just been done, or is not possible.
    fn reopen(&mut self, t: f64, rs: &egui_wgpu::RenderState) -> bool {
        if self.reopened.is_some_and(|i| i.elapsed() < REOPEN_AGAIN_AFTER) {
            return false;
        }
        self.reopened = Some(Instant::now());
        let ctx = self.ctx.clone();
        let _promise = self.promise();
        self.reader.close();
        match start_reader(&self.path, self.slot, t, &ctx, rs) {
            Ok((reader, first)) => {
                self.reader = reader;
                self.position = first.time();
                true
            }
            Err(e) => {
                eprintln!("{e}");
                false
            }
        }
    }

    /// While the progress bar is dragged: shows the keyframe at or before second `t`, without
    /// moving playback (the real jump, with audio, happens on release with `seek`).
    pub fn scrub(&mut self, t: f64) {
        self.free_view = false;
        if !self.scrubbing {
            self.scrubbing = true;
            if let Some(a) = &self.audio {
                a.set_paused(true);
            }
        }
        let max = self.duration.unwrap_or(f64::MAX);
        self.scrubber.request(t.clamp(0.0, max));
    }

    /// To be called after changing `keyframes`: they are written soon (`save_keyframes_if_due`).
    pub fn keyframes_changed(&mut self) {
        self.keyframes_unsaved.get_or_insert_with(Instant::now);
    }

    /// Writes the keyframes if they changed more than `KEYFRAMES_SAVE_DELAY` ago.
    /// Returns the time left to wait if some are still waiting.
    pub fn save_keyframes_if_due(&mut self) -> Option<std::time::Duration> {
        let since = self.keyframes_unsaved?;
        if since.elapsed() >= KEYFRAMES_SAVE_DELAY {
            self.save_keyframes();
            None
        } else {
            Some(KEYFRAMES_SAVE_DELAY - since.elapsed())
        }
    }

    /// Writes the keyframes now, if they changed.
    pub fn save_keyframes(&mut self) {
        if self.keyframes_unsaved.take().is_some()
            && let Err(e) = reframe::save(&self.path, &self.keyframes)
        {
            eprintln!("keyframes: {e}");
        }
    }

    /// To be called after changing `color`: written soon (`save_color_if_due`).
    pub fn color_changed(&mut self) {
        self.color_unsaved.get_or_insert_with(Instant::now);
    }

    /// Like `save_keyframes_if_due`, for the colour adjustments.
    pub fn save_color_if_due(&mut self) -> Option<std::time::Duration> {
        let elapsed = self.color_unsaved?.elapsed();
        if elapsed < KEYFRAMES_SAVE_DELAY {
            return Some(KEYFRAMES_SAVE_DELAY - elapsed);
        }
        self.save_color();
        None
    }

    /// Writes the colour adjustments now, if they changed.
    pub fn save_color(&mut self) {
        if self.color_unsaved.take().is_some()
            && let Err(e) = crate::color::save(&self.path, &self.color)
        {
            eprintln!("color: {e}");
        }
    }

    /// Marks the start of the range at second `t`.
    pub fn set_mark_in(&mut self, t: f64) {
        self.mark_in = Some(self.clamp_time(t));
        self.order_marks();
    }

    /// Marks the end of the range at second `t`.
    pub fn set_mark_out(&mut self, t: f64) {
        self.mark_out = Some(self.clamp_time(t));
        self.order_marks();
    }

    pub fn clear_marks(&mut self) {
        self.mark_in = None;
        self.mark_out = None;
    }

    /// The marked range (start, end) in seconds: `None` if neither end is marked; a missing
    /// end is the start or the end of the video.
    pub fn range(&self) -> Option<(f64, f64)> {
        if self.mark_in.is_none() && self.mark_out.is_none() {
            return None;
        }
        let end = self.mark_out.or(self.duration).unwrap_or(self.position);
        Some((self.mark_in.unwrap_or(0.0), end))
    }

    fn clamp_time(&self, t: f64) -> f64 {
        t.clamp(0.0, self.duration.unwrap_or(f64::MAX))
    }

    /// A start after the end: the two are swapped.
    fn order_marks(&mut self) {
        if let (Some(a), Some(b)) = (self.mark_in, self.mark_out)
            && a > b
        {
            (self.mark_in, self.mark_out) = (Some(b), Some(a));
        }
    }

    /// Stabilization rotation for the frame shown.
    pub fn correction(&self, mode: Mode) -> [[f32; 3]; 3] {
        self.stabilizer
            .as_ref()
            .map_or(stabilization::IDENTITY, |s| s.correction(self.position, mode))
    }

    /// Time of the keyframe at the position shown (within about a frame), if any.
    pub fn keyframe_here(&self) -> Option<f64> {
        let i = self.keyframes.nearest_within(self.position, crate::app::timeline::HERE)?;
        self.keyframes.get(i).map(|k| k.time)
    }

    pub fn is_playing(&self) -> bool {
        !self.paused && !self.finished
    }

    /// Video time to show now: the audio's if there is audio, otherwise the system clock.
    fn clock(&self) -> f64 {
        if self.paused {
            return self.base;
        }
        match &self.audio {
            // until the audio starts, the video stays on the first frame
            Some(a) => a.time().unwrap_or(self.base),
            None => self.base + self.start.elapsed().as_secs_f64(),
        }
    }

    /// Whether it is about to start by itself.
    pub fn is_preparing(&self) -> bool {
        self.preparing.is_some()
    }

    /// Starts a video just opened, when the quick work is done or has taken too long.
    fn start_if_prepared(&mut self) {
        let Some(since) = self.preparing else { return };
        match PREPARE.checked_sub(since.elapsed()) {
            Some(left) if self.filmstrip.as_ref().is_some_and(|f| !f.covered()) => self.ctx.request_repaint_after(left),
            _ => self.resume(),
        }
    }

    pub fn pause(&mut self) {
        self.preparing = None;
        if !self.paused {
            self.base = self.clock();
            self.paused = true;
            if let Some(a) = &self.audio {
                a.set_paused(true);
            }
        }
    }

    pub fn resume(&mut self) {
        self.preparing = None;
        self.free_view = false;
        if self.paused {
            self.start = Instant::now();
            self.paused = false;
            if let Some(a) = &self.audio {
                a.set_paused(false);
            }
        }
    }

    /// To be called at every repaint: uploads to the GPU the right frame for the clock.
    /// `volume` is already 0 if the audio is muted.
    pub fn update(&mut self, rs: &egui_wgpu::RenderState, volume: f32) {
        self.receive_sync();
        self.receive_rotation(rs);
        while let Ok(shifts) = self.seam_results.try_recv() {
            self.seam_shifts = shifts;
        }
        if let Some(a) = &self.audio {
            a.set_volume(volume);
        }
        if self.scrubbing {
            if let Some(f) = self.scrubber.latest() {
                self.position = f.time;
                let picture = Picture::Memory(Arc::new(f));
                if let Err(e) = view360::show_picture(rs, self.slot, &picture) {
                    eprintln!("{e}");
                }
                let _ = self.seam_jobs.try_send(SeamJob { picture, reset: true });
            }
            return;
        }
        self.start_if_prepared();
        if !self.is_playing() {
            return;
        }
        // audio finished before the video: continue with the system clock
        if self.audio.as_ref().is_some_and(Audio::is_exhausted) {
            self.base = self.clock();
            self.start = Instant::now();
            self.audio = None;
        }
        let t = self.clock();
        let mut to_show: Option<Picture> = None;
        loop {
            if self.next.is_none() {
                match self.reader.next() {
                    Next::Ready(f) => self.next = Some(f),
                    Next::Pending => break,
                    Next::End if self.reader.failed() && self.reopen(t, rs) => break,
                    Next::End => {
                        self.finished = true;
                        break;
                    }
                }
            }
            match &self.next {
                Some(f) if f.time() <= t => {
                    if to_show.is_some() {
                        self.dropped += 1;
                    }
                    to_show = self.next.take();
                }
                _ => break,
            }
        }
        if let Some(f) = to_show {
            if let Err(e) = view360::show_picture(rs, self.slot, &f) {
                eprintln!("{e}");
            }
            self.position = f.time();
            // if the measurement is still busy with the previous frame, this one is skipped
            let _ = self.seam_jobs.try_send(SeamJob { picture: f, reset: false });
        }
        if self.finished {
            self.base = self.position;
            self.paused = true;
            if let Some(a) = &self.audio {
                a.set_paused(true);
            }
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.save_keyframes();
        self.save_color();
        self.stop_sync.store(true, Ordering::Relaxed);
        self.stop_rotation.store(true, Ordering::Relaxed);
    }
}

/// State of the rotation between the two lenses of the camera.
#[derive(Clone, Debug)]
pub enum RotationState {
    /// The rotation measured on the reference X2 (not measurable: old model, or preview).
    Default,
    Running,
    /// Measured for this camera (now or on an earlier day) and saved.
    Measured(Measurement),
    Failed(String),
}

/// Serials whose rotation is being measured in this process: one measurement per camera at a time.
static MEASURING: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Removes the serial from `MEASURING` when the measurement thread ends, however it ends.
struct MeasuringGuard(String);

impl Drop for MeasuringGuard {
    fn drop(&mut self) {
        MEASURING.lock().unwrap_or_else(|e| e.into_inner()).retain(|s| *s != self.0);
    }
}

/// Starts the thread `lens-rotation` that measures the rotation between the lenses on `path`, whose
/// keyframes come from `frames`, and saves it.
fn start_rotation_measurement(
    path: &Path,
    duration: Option<f64>,
    frames: FrameServer,
    camera: &crate::insta360::trailer::Camera,
    stop: Arc<AtomicBool>,
    ctx: &egui::Context,
) -> Result<Receiver<Result<Measurement, String>>, String> {
    {
        let mut running = MEASURING.lock().unwrap_or_else(|e| e.into_inner());
        if running.contains(&camera.serial) {
            return Err(tr!("error-measure-busy"));
        }
        running.push(camera.serial.clone());
    }
    let guard = MeasuringGuard(camera.serial.clone());
    let (send, receive) = mpsc::channel();
    let (path, ctx) = (path.to_path_buf(), ctx.clone());
    thread::Builder::new()
        .name("lens-rotation".into())
        .spawn(move || {
            // combined with the videos of the camera measured before, then saved
            let mut keyframe = |t| frames.keyframe(Priority::Measure, t);
            let outcome = lens_rotation::measure_video(&path, duration, &mut keyframe, &|| stop.load(Ordering::Relaxed)).and_then(|m| {
                let all = camera_store::cached(&m.serial).map_or_else(|| m.clone(), |stored| stored.combined_with(&m));
                camera_store::save(&all).map(|()| all)
            });
            drop(guard);
            let _ = send.send(outcome);
            ctx.request_repaint();
        })
        .map_err(|e| tr!("error-measure-start", error = e.to_string()))?;
    Ok(receive)
}

/// State of the automatic gyroscope ↔ video synchronization.
pub enum SyncState {
    Running,
    /// Offset known from the times of the file.
    FromFile { offset_ms: f64 },
    /// Measured offset (median) and number of segments used.
    Done { offset_ms: f64, points: usize },
    Failed(String),
}

impl Playback {
    fn receive_sync(&mut self) {
        let Some(r) = &self.sync_result else { return };
        let Ok(outcome) = r.try_recv() else { return };
        self.sync_result = None;
        self.sync = match outcome {
            Ok(points) if !points.is_empty() => {
                let mut v: Vec<f64> = points.iter().map(|p| p.offset_ms).collect();
                v.sort_by(f64::total_cmp);
                let median = v[v.len() / 2];
                if let Some(s) = &mut self.stabilizer {
                    s.set_offset(median);
                }
                SyncState::Done { offset_ms: median, points: points.len() }
            }
            Ok(_) => SyncState::Failed(tr!("player-sync-little-motion")),
            Err(e) => SyncState::Failed(e),
        };
    }
}

impl Playback {
    /// When the measurement of the rotation ends: the lenses are rebuilt with it, sent to the
    /// GPU, and the seam thread is restarted with them.
    fn receive_rotation(&mut self, rs: &egui_wgpu::RenderState) {
        let Some(r) = &self.rotation_result else { return };
        let Ok(outcome) = r.try_recv() else { return };
        self.rotation_result = None;
        match outcome {
            Ok(m) => {
                self.lenses = self.lenses.with_back_rotation_deg(m.back_rotation_deg);
                view360::set_lenses(rs, self.slot, self.lenses);
                match start_seam(self.lenses, self.size[0], self.size[1], &self.ctx) {
                    Ok((jobs, results)) => (self.seam_jobs, self.seam_results) = (jobs, results),
                    Err(e) => eprintln!("{e}"),
                }
                self.rotation = RotationState::Measured(m);
            }
            Err(e) => {
                eprintln!("lens rotation: {e}");
                self.rotation = RotationState::Failed(e);
            }
        }
    }
}

/// Opens the audio from second `from`; on error the video goes on without audio.
fn open_audio(path: &Path, from: f64, reader: &VideoReader<Picture>) -> (Option<Audio>, Option<String>) {
    match Audio::open(path, from, reader.start_seconds) {
        Ok(a) => (a, None),
        Err(e) => {
            eprintln!("{e}");
            (None, Some(e))
        }
    }
}

/// Starts the thread that measures the seam of the frames shown (dynamic stitching).
/// It stops by itself when the `Playback` is dropped (its channel closes).
fn start_seam(
    lenses: Lenses,
    width: usize,
    height: usize,
    ctx: &egui::Context,
) -> Result<(SyncSender<SeamJob>, Receiver<[Shift; SECTORS]>), String> {
    let (job_send, job_receive) = mpsc::sync_channel::<SeamJob>(1);
    let (result_send, result_receive) = mpsc::channel();
    let ctx = ctx.clone();
    thread::Builder::new()
        .name("seam".into())
        .spawn(move || {
            let mut tracker = SeamTracker::new(lenses, width, height);
            for job in job_receive {
                if job.reset {
                    tracker.reset();
                }
                tracker.set_size(job.picture.size());
                match job.picture.luma() {
                    Ok(y) => tracker.update(&y),
                    Err(e) => eprintln!("seam: {e}"),
                }
                if result_send.send(tracker.shifts()).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        })
        .map_err(|e| tr!("error-seam-thread", error = e.to_string()))?;
    Ok((job_send, result_receive))
}

/// Set if the frames could not stay on the GPU: from then on they pass through memory.
static NOT_DIRECT: AtomicBool = AtomicBool::new(false);

/// Starts a reader from second `from` and shows the first frame.
fn start_reader(
    path: &Path,
    slot: Slot,
    from: f64,
    ctx: &egui::Context,
    rs: &egui_wgpu::RenderState,
) -> Result<(VideoReader<Picture>, Picture), String> {
    let start = |direct| {
        let ctx = ctx.clone();
        let reader = VideoReader::open_for_screen(path, from, direct, move || ctx.request_repaint())?;
        let first = reader.next_blocking().ok_or_else(|| tr!("error-no-frame-decoded"))?;
        view360::show_picture(rs, slot, &first)?;
        Ok((reader, first))
    };
    if crate::gpu::direct::supported(&rs.device) && !NOT_DIRECT.load(Ordering::Relaxed) {
        match start(true) {
            Ok(r) => return Ok(r),
            Err(e) => eprintln!("frames through memory: {e}"),
        }
        let r = start(false)?;
        // memory works and the GPU does not: do not try again at every jump
        NOT_DIRECT.store(true, Ordering::Relaxed);
        return Ok(r);
    }
    start(false)
}

/// Formats seconds as m:ss.
pub fn format_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
