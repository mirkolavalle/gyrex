//! Playback: clock, pause/play, choice of the frame to show.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread;
use std::time::Instant;

use eframe::egui;
use eframe::egui_wgpu;

use crate::marks::{self, Change, Marks};
use crate::media::audio::Audio;
use crate::insta360::lenses::Lenses;
use crate::insta360::seam::{SECTORS, SeamTracker, Shift};
use crate::insta360::stabilization::{Correction, Mode, Stabilizer};
use crate::app::timeline::{Filmstrip, Zoom};
use crate::color::ColorAdjust;
use crate::insta360::trailer::Trailer;
use crate::media::background::{FrameServer, Scrubber};
use crate::media::hwdecode::{self, DecodeOn};
use crate::media::stuck;
use crate::media::video::{self, Decoding, Hardware, Next, Picture, VideoReader};
use crate::gpu::view360::{self, Slot};
use crate::reframe::speed::{self, Speeds};
use crate::reframe::{self, Keyframes};
use crate::tr;

/// How long to wait after a keyframes change before writing the file (a drag changes them
/// at every frame).
const KEYFRAMES_SAVE_DELAY: std::time::Duration = std::time::Duration::from_millis(500);

/// A video starts when its thumbnail and the first ones of the timeline are done, but at most
/// after this time.
const PREPARE: std::time::Duration = std::time::Duration::from_secs(3);

/// How long the speeds must stay as they are before the audio follows them (a drag changes them at every
/// frame); meanwhile the video goes on without.
const SPEEDS_SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

pub struct Playback {
    pub path: PathBuf,
    /// The 360 view this video is shown in.
    slot: Slot,
    reader: VideoReader<Picture>,
    /// `None` if the file has no audio or the audio output is not available.
    audio: Option<Audio>,
    /// The speeds have changed since this instant, and with them the audio, which is to be opened again.
    audio_outdated: Option<Instant>,
    /// Why there is no audio (if it is because of an error).
    pub audio_warning: Option<String>,
    /// Camera orientation from the gyroscope; `None` if the file has no usable IMU data.
    pub stabilizer: Option<Stabilizer>,
    pub duration: Option<f64>,
    pub size: [usize; 2],
    /// Frames per second, if the file says them.
    pub fps: Option<f64>,
    /// Who decodes the video.
    pub decoding: Decoding,
    /// Since when it is not as usual, until the user has been told (see `overlays`).
    pub decoding_notice: Option<Instant>,
    /// Time of the frame shown, in seconds.
    pub position: f64,
    /// Frames dropped because decoding was lagging behind: not those that the screen has no time to show,
    /// nor those left out where the video goes faster.
    pub dropped: u64,
    /// Where the clock was at the last repaint.
    looked: f64,
    pub paused: bool,
    pub finished: bool,
    /// Just opened, waiting to start by itself (see `PREPARE`), since this instant.
    preparing: Option<Instant>,
    /// Video time at the instant `start` (playback clock).
    base: f64,
    start: Instant,
    /// The frames of this video have stayed on the GPU: if they no longer do, it is a passing fault.
    direct: bool,
    /// When decoding was last started again after an error, and how many times in a row.
    restarted: Option<(Instant, u32)>,
    /// When the audio was last opened again after an error.
    audio_reopened: Option<Instant>,
    /// Decoding stopped and could not be started again (see `take_interrupted`).
    interrupted: bool,
    /// The decoder is closed, to leave the graphics card to an export (see `rest`).
    resting: bool,
    /// Already decoded, waiting for its moment to come.
    next: Option<Picture>,
    /// Shifts of the dynamic stitching for the frame shown (latest measurement).
    pub seam_shifts: [Shift; SECTORS],
    /// The camera that recorded the file (from the trailer), if known.
    pub camera: Option<crate::insta360::trailer::Camera>,
    /// Where the lens geometry comes from (factory calibration or default values).
    pub lens_source: crate::insta360::lenses::Source,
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
    /// Start and end of the range to export (I/O keys), if marked, and since when they wait to be written.
    marks: Marks,
    marks_unsaved: Option<Instant>,
    /// Where it goes faster or slower, and since when it waits to be written.
    speeds: Speeds,
    speeds_unsaved: Option<Instant>,
    /// Reframing keyframes of this video (main player only; empty in the preview).
    pub keyframes: Keyframes,
    /// Keyframes changed and not yet written, since this instant.
    keyframes_unsaved: Option<Instant>,
    /// Colour adjustments of this video (main player only), and since when they wait to be written.
    pub color: ColorAdjust,
    color_unsaved: Option<Instant>,
    /// The view was moved by hand away from the keyframes (between two of them, or while
    /// playing): it stays where the user put it until the next Play, jump or F, or until playback
    /// reaches a keyframe.
    pub free_view: bool,
}

/// Decoding errors closer than this are one series.
const SAME_FAULT: std::time::Duration = std::time::Duration::from_secs(3);
/// In a series, how many times decoding starts again as before; then once on the CPU.
const RESTARTS: u32 = 3;

/// A frame to measure the seam on.
struct SeamJob {
    picture: Picture,
    /// After opening or a jump: forget the previous values.
    reset: bool,
}

impl Playback {
    /// Opens the file, shows the first frame and starts.
    /// In the `Preview` view it is lighter: no dynamic stitching, a heavy job not worth it for a
    /// small preview.
    pub fn open(path: &Path, slot: Slot, ctx: &egui::Context, rs: &egui_wgpu::RenderState) -> Result<Self, String> {
        let (reader, first) = start_reader(path, slot, 0.0, false, ctx, rs)?;
        let speeds = match reader.duration {
            Some(duration) if slot == Slot::Main => speed::load(path, duration),
            duration => Speeds::new(duration.unwrap_or(0.0)),
        };
        reader.pace.set_speeds(speeds.clone());
        let (audio, audio_warning) = open_audio(path, 0.0, &reader, &speeds);
        let trailer = Trailer::read(path).unwrap_or_else(|e| {
            eprintln!("trailer: {e}");
            None
        });
        let stabilizer = trailer.as_ref().and_then(Stabilizer::from_trailer);
        let size = reader.size;
        let lenses = Lenses::from_trailer(trailer.as_ref(), size[0] as f32, size[1] as f32);
        view360::set_lenses(rs, slot, lenses);
        let light = slot == Slot::Preview;
        let (seam_jobs, seam_results) = if light {
            // nobody measures: what is sent is dropped, nothing comes back
            (mpsc::sync_channel(1).0, mpsc::channel().1)
        } else {
            start_seam(lenses, size[0], size[1], ctx)?
        };
        // one reader for all the work beside playback, on the small copy of the video if there is one
        // (looked for by its thread: it takes ~0.1 s)
        let frames = {
            let path = path.to_path_buf();
            FrameServer::start(&path.clone(), move || video::proxy(&path))?
        };
        let scrubber = {
            let ctx = ctx.clone();
            Scrubber::new(frames.clone(), move || ctx.request_repaint())
        };
        let filmstrip = match reader.duration {
            Some(duration) if !light => {
                let ctx = ctx.clone();
                Filmstrip::start(frames, duration, lenses, move || ctx.request_repaint())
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
        let marks = match reader.duration {
            Some(duration) if slot == Slot::Main => marks::load(path, duration),
            duration => Marks::new(duration.unwrap_or(0.0)),
        };
        let _ = seam_jobs.send(SeamJob { picture: first, reset: true });
        let camera = trailer.as_ref().and_then(Trailer::camera);
        Ok(Self {
            path: path.to_path_buf(),
            slot,
            audio,
            audio_outdated: None,
            audio_warning,
            stabilizer,
            duration: reader.duration,
            direct: reader.direct,
            size,
            fps: reader.fps,
            decoding: reader.decoding,
            decoding_notice: Some(Instant::now()),
            reader,
            position,
            dropped: 0,
            looked: position,
            paused: preparing.is_some(),
            finished: false,
            preparing,
            base: position,
            start: Instant::now(),
            restarted: None,
            audio_reopened: None,
            interrupted: false,
            resting: false,
            next: None,
            seam_shifts: [Shift::default(); SECTORS],
            camera,
            lens_source: lenses.source,
            ctx: ctx.clone(),
            seam_jobs,
            seam_results,
            scrubber,
            filmstrip,
            timeline_zoom: Zoom::default(),
            marks,
            marks_unsaved: None,
            speeds,
            speeds_unsaved: None,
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
        let (reader, first) = start_reader(&self.path, self.slot, t, self.direct, ctx, rs)?;
        // end of the preview: forget its frames still on the way
        self.scrubbing = false;
        let _ = self.scrubber.latest();
        // first close the old audio, then open the new one
        self.audio = None;
        self.audio_outdated = None;
        (self.audio, self.audio_warning) = open_audio(&self.path, first.time(), &reader, &self.speeds);
        self.set_reader(reader);
        self.position = first.time();
        self.looked = self.position;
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

    fn set_reader(&mut self, reader: VideoReader<Picture>) {
        self.resting = false;
        if reader.decoding != self.decoding {
            self.decoding = reader.decoding;
            self.decoding_notice = Some(Instant::now());
        }
        reader.pace.set_speeds(self.speeds.clone());
        reader.pace.set_most(self.reader.pace.most());
        self.reader = reader;
    }

    /// Pauses and closes the decoder, which takes a good part of the memory of a small graphics card. The
    /// frame shown stays there.
    pub fn rest(&mut self) {
        self.pause();
        self.next = None;
        self.reader.close();
        self.resting = true;
    }

    /// After `rest`: ready to play again from the same frame.
    pub fn wake(&mut self, ctx: &egui::Context, rs: &egui_wgpu::RenderState) -> Result<bool, String> {
        // at the end of the video Play starts again from the beginning, with a new decoder
        if !std::mem::take(&mut self.resting) || self.finished {
            return Ok(false);
        }
        let free_view = self.free_view;
        let result = self.seek(self.position, ctx, rs);
        self.free_view = free_view;
        result.map(|()| true)
    }

    /// Keeps for the player the memory of its decoder, while it is closed and opened again.
    fn promise(&self) -> hwdecode::Promise {
        let [w, h] = self.size;
        hwdecode::Promise::new(hwdecode::decoder_memory(w as u32, h as u32))
    }

    /// Starts decoding again from second `t` after an error: with the
    /// 8K videos of the X5 the decoder of some GPUs now and then hangs and is reset by the system,
    /// sometimes more than once in a row. False if it is not possible in any way.
    fn restart(&mut self, t: f64, rs: &egui_wgpu::RenderState) -> bool {
        let mut times = self.restarted.take().filter(|(last, _)| last.elapsed() < SAME_FAULT).map_or(0, |(_, n)| n);
        let ctx = self.ctx.clone();
        let _promise = self.promise();
        self.reader.close();
        while times <= RESTARTS {
            // the sound goes on during a single interruption, but in a series it would run ahead
            if times > 0 && let Some(a) = &self.audio {
                a.set_paused(true);
            }
            let hw = match times {
                RESTARTS => Hardware::Never,
                _ if self.direct => Hardware::Direct,
                _ => Hardware::ToMemory,
            };
            if hw == Hardware::Never {
                eprintln!("decoding goes on with the CPU");
            }
            times += 1;
            match start_reader_with(hw, &self.path, self.slot, t, &ctx, rs) {
                // the GPU is still being reset, and the frames would take the slow way
                Ok((reader, _)) if hw == Hardware::Direct && !reader.direct && !stuck::is_stuck(DecodeOn::Chosen) => {
                    drop(reader);
                    thread::sleep(stuck::RESET);
                }
                Ok((reader, first)) => {
                    self.set_reader(reader);
                    self.position = first.time();
                    self.restarted = Some((Instant::now(), times));
                    if let Some(a) = &self.audio {
                        a.set_paused(false);
                    }
                    return true;
                }
                Err(e) => eprintln!("{e}"),
            }
        }
        false
    }

    /// The audio stopped because of an error: tries again from where it was. If it has just been
    /// tried, the video goes on without, and `audio_warning` says so.
    fn reopen_audio(&mut self, volume: f32) {
        if self.audio_reopened.replace(Instant::now()).is_some_and(|last| last.elapsed() < SAME_FAULT) {
            self.audio_warning = Some(tr!("error-audio-interrupted"));
            return;
        }
        (self.audio, self.audio_warning) = open_audio(&self.path, self.base, &self.reader, &self.speeds);
        if let Some(a) = &self.audio {
            a.set_volume(volume);
            a.set_paused(self.paused);
        }
    }

    /// Whether playback has just been paused because the video could not be decoded any more
    /// (Play tries again from there). Says it once.
    pub fn take_interrupted(&mut self) -> bool {
        std::mem::take(&mut self.interrupted)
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

    /// The ranges marked for the export.
    pub fn marks(&self) -> &Marks {
        &self.marks
    }

    /// Changes the marked ranges, which are written soon (`save_marks_if_due`).
    pub fn change_marks(&mut self, change: Change) {
        if self.marks.apply(change) {
            self.marks_unsaved.get_or_insert_with(Instant::now);
        }
    }

    /// Like `save_keyframes_if_due`, for the marked ranges.
    pub fn save_marks_if_due(&mut self) -> Option<std::time::Duration> {
        let elapsed = self.marks_unsaved?.elapsed();
        if elapsed < KEYFRAMES_SAVE_DELAY {
            return Some(KEYFRAMES_SAVE_DELAY - elapsed);
        }
        self.save_marks();
        None
    }

    /// Writes the marked ranges now, if they changed.
    pub fn save_marks(&mut self) {
        if self.marks_unsaved.take().is_some()
            && let Err(e) = marks::save(&self.path, &self.marks)
        {
            eprintln!("range: {e}");
        }
    }

    /// The speed changes.
    pub fn speeds(&self) -> &Speeds {
        &self.speeds
    }

    /// Changes them; they are written soon (`save_speeds_if_due`).
    pub fn change_speeds(&mut self, change: speed::Change) {
        // until now it has gone as before
        let now = self.clock();
        if !self.speeds.apply(change) {
            return;
        }
        self.speeds_unsaved.get_or_insert_with(Instant::now);
        (self.base, self.start) = (now, Instant::now());
        self.reader.pace.set_speeds(self.speeds.clone());
        if self.audio.take().is_some() || self.audio_outdated.is_some() {
            self.audio_outdated = Some(Instant::now());
        }
    }

    /// Like `save_keyframes_if_due`, for the speed changes.
    pub fn save_speeds_if_due(&mut self) -> Option<std::time::Duration> {
        let elapsed = self.speeds_unsaved?.elapsed();
        if elapsed < KEYFRAMES_SAVE_DELAY {
            return Some(KEYFRAMES_SAVE_DELAY - elapsed);
        }
        self.save_speeds();
        None
    }

    /// Writes the speed changes now, if they changed.
    pub fn save_speeds(&mut self) {
        if self.speeds_unsaved.take().is_some()
            && let Err(e) = speed::save(&self.path, &self.speeds)
        {
            eprintln!("speed: {e}");
        }
    }

    /// Stabilization of the frame shown.
    pub fn correction(&self, mode: Mode, rolling_shutter: bool) -> Correction {
        self.stabilizer
            .as_ref()
            .map_or(Correction::NONE, |s| s.correction(self.position, mode, rolling_shutter))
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
            None => self.speeds.after(self.base, self.start.elapsed().as_secs_f64()),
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
        if self.audio_outdated.is_some_and(|since| since.elapsed() > SPEEDS_SETTLE) {
            self.audio_outdated = None;
            self.base = self.clock();
            (self.audio, self.audio_warning) = open_audio(&self.path, self.base, &self.reader, &self.speeds);
            self.start = Instant::now();
            if let Some(a) = &self.audio {
                a.set_volume(volume);
                a.set_paused(false);
            }
        }
        // audio finished before the video: continue with the system clock
        if self.audio.as_ref().is_some_and(Audio::is_exhausted) {
            self.base = self.clock();
            self.start = Instant::now();
            // (an error in the last instants is the same as the end)
            let failed = self.audio.take().is_some_and(|a| a.failed()) && self.duration.is_none_or(|d| self.base < d - 0.5);
            if failed {
                self.reopen_audio(volume);
            }
        }
        let t = self.clock();
        let mut to_show: Option<Picture> = None;
        loop {
            if self.next.is_none() {
                match self.reader.next() {
                    Next::Ready(f) => self.next = Some(f),
                    Next::Pending => break,
                    // (an error in the last instants is the same as the end)
                    Next::End if self.reader.failed() && self.duration.is_none_or(|d| t < d - 0.5) => {
                        if !self.restart(t, rs) {
                            self.interrupted = true;
                            self.pause();
                        }
                        break;
                    }
                    Next::End => {
                        self.finished = true;
                        break;
                    }
                }
            }
            match &self.next {
                Some(f) if f.time() <= t => {
                    // its moment had already come at the last repaint, but it was not there
                    let late = |f: &Picture| {
                        f.time() <= self.looked && self.speeds.change_at(f.time()).is_none_or(|(_, speed)| speed.rate.times() <= 1.0)
                    };
                    self.dropped += u64::from(to_show.as_ref().is_some_and(late));
                    to_show = self.next.take();
                }
                _ => break,
            }
        }
        if let Some(f) = to_show {
            if let Err(e) = view360::show_picture(rs, self.slot, &f) {
                eprintln!("{e}");
            }
            // a view moved by hand while playing lasts until the next keyframe, which takes over
            if self.free_view && self.keyframes.reached_between(self.position, f.time()) {
                self.free_view = false;
            }
            self.position = f.time();
            // if the measurement is still busy with the previous frame, this one is skipped
            let _ = self.seam_jobs.try_send(SeamJob { picture: f, reset: false });
        }
        self.looked = t;
        self.reader.pace.report(self.position, t);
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
        self.save_marks();
        self.save_speeds();
    }
}

/// Opens the audio from second `from`; on error the video goes on without audio.
fn open_audio(path: &Path, from: f64, reader: &VideoReader<Picture>, speeds: &Speeds) -> (Option<Audio>, Option<String>) {
    match Audio::open(path, from, reader.start_seconds, speeds) {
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

/// Starts a reader from second `from` and shows the first frame. `was_direct`: the frames of this
/// video have already stayed on the GPU.
fn start_reader(
    path: &Path,
    slot: Slot,
    from: f64,
    was_direct: bool,
    ctx: &egui::Context,
    rs: &egui_wgpu::RenderState,
) -> Result<(VideoReader<Picture>, Picture), String> {
    let start = |hw| start_reader_with(hw, path, slot, from, ctx, rs);
    if !crate::gpu::direct::supported(&rs.device) || NOT_DIRECT.load(Ordering::Relaxed) {
        return start(Hardware::ToMemory);
    }
    let first_try = start(Hardware::Direct);
    let answers = !stuck::is_stuck(DecodeOn::Chosen);
    if was_direct && answers && !first_try.as_ref().is_ok_and(|(reader, _)| reader.direct) {
        // the GPU is being reset: in a moment it works again
        drop(first_try);
        thread::sleep(stuck::RESET);
        return start(Hardware::Direct).or_else(|_| start(Hardware::ToMemory));
    }
    first_try.or_else(|e| {
        eprintln!("frames through memory: {e}");
        let r = start(Hardware::ToMemory)?;
        // memory works and the GPU does not: do not try again at every jump
        if answers {
            NOT_DIRECT.store(true, Ordering::Relaxed);
        }
        Ok(r)
    })
}

fn start_reader_with(
    hw: Hardware,
    path: &Path,
    slot: Slot,
    from: f64,
    ctx: &egui::Context,
    rs: &egui_wgpu::RenderState,
) -> Result<(VideoReader<Picture>, Picture), String> {
    let ctx = ctx.clone();
    let reader = VideoReader::open_for_screen(path, from, hw, move || ctx.request_repaint())?;
    let first = reader.next_blocking().ok_or_else(|| tr!("error-no-frame-decoded"))?;
    view360::show_picture(rs, slot, &first)?;
    Ok((reader, first))
}

/// Formats seconds as m:ss.
pub fn format_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::media::video::faults;
    use eframe::egui_wgpu::wgpu;

    fn block_on<T>(f: impl Future<Output = T>) -> T {
        let mut f = std::pin::pin!(f);
        let mut cx = std::task::Context::from_waker(std::task::Waker::noop());
        loop {
            if let std::task::Poll::Ready(v) = f.as_mut().poll(&mut cx) {
                return v;
            }
            thread::yield_now();
        }
    }

    /// With a decoder that stops, playback must go on; if it cannot, it must pause where it is
    /// and go on from there with Play.
    /// `GYREX_VIDEO=… cargo test --release playback_with_faults -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn playback_with_faults() {
        video::init().unwrap();
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let config = egui_wgpu::WgpuConfiguration { wgpu_setup: crate::gpu::direct::setup().into(), ..Default::default() };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let rs = block_on(egui_wgpu::RenderState::create(&config, &instance, None, Default::default())).unwrap();
        view360::init(&rs);
        let ctx = egui::Context::default();
        // the preview: nothing else decodes at the same time
        let mut v = Playback::open(&path, Slot::Preview, &ctx, &rs).unwrap();
        let direct = v.direct;
        println!("frames on the GPU: {direct}");
        let run = |v: &mut Playback, until: f64| {
            let start = Instant::now();
            while v.position < until && v.is_playing() && start.elapsed().as_secs() < 15 {
                v.update(&rs, 0.0);
                thread::sleep(std::time::Duration::from_millis(8));
            }
            println!("at {:.2} s after {:.1} s, playing {}, on the GPU {}", v.position, start.elapsed().as_secs_f64(), v.is_playing(), v.reader.direct);
        };
        if std::env::var_os("GYREX_BLOCK").is_some() {
            // the card stops answering: the video goes on elsewhere, also after a jump
            faults::set_blocks(&[(0, 1.0)]);
            run(&mut v, 4.0);
            assert!(v.is_playing() && v.position >= 4.0 && !v.reader.direct && stuck::any());
            v.seek(6.0, &ctx, &rs).unwrap();
            run(&mut v, 7.0);
            assert!(v.is_playing() && v.position >= 7.0);
            return;
        }
        // once, then (more than `SAME_FAULT` later) three times in a row
        for (at, times, until) in [(1.0, 1, 4.6), (5.0, 3, 6.0)] {
            faults::set(&[(0, at, times)]);
            run(&mut v, until);
            assert!(v.is_playing() && v.position >= until && v.reader.direct == direct);
        }
        // for good
        faults::set(&[(0, 6.5, 1000)]);
        run(&mut v, 9.0);
        assert!(!v.is_playing() && !v.finished && v.take_interrupted() && !v.take_interrupted());
        let stopped = v.position;
        assert!(stopped > 5.9 && stopped < 7.5);
        faults::set(&[]);
        v.resume();
        run(&mut v, stopped + 1.5);
        assert!(v.is_playing() && v.position < stopped + 4.0 && v.reader.direct == direct);
    }

    /// A video that is opened stays silent until it starts to play.
    /// `GYREX_VIDEO=… cargo test --release silent_until_it_plays -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn silent_until_it_plays() {
        video::init().unwrap();
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let config = egui_wgpu::WgpuConfiguration { wgpu_setup: crate::gpu::direct::setup().into(), ..Default::default() };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let rs = block_on(egui_wgpu::RenderState::create(&config, &instance, None, Default::default())).unwrap();
        view360::init(&rs);
        let mut v = Playback::open(&path, Slot::Main, &egui::Context::default(), &rs).unwrap();
        let audio = v.audio.as_ref().expect("no audio");
        thread::sleep(std::time::Duration::from_millis(500));
        assert!(!v.is_playing() && audio.time().is_none(), "heard before it plays, until {:?} s", audio.time());
        v.resume();
        thread::sleep(std::time::Duration::from_millis(500));
        assert!(v.audio.as_ref().unwrap().time().is_some());
    }

    /// With an audio that stops, the sound must come back by itself; if it cannot, the video must go
    /// on without it and say so, until a jump finds it again.
    /// `GYREX_VIDEO=… cargo test --release playback_with_audio_faults -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn playback_with_audio_faults() {
        use crate::media::audio::FAULTY_AUDIO;
        video::init().unwrap();
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let config = egui_wgpu::WgpuConfiguration { wgpu_setup: crate::gpu::direct::setup().into(), ..Default::default() };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let rs = block_on(egui_wgpu::RenderState::create(&config, &instance, None, Default::default())).unwrap();
        view360::init(&rs);
        let ctx = egui::Context::default();
        let mut v = Playback::open(&path, Slot::Preview, &ctx, &rs).unwrap();
        assert!(v.audio.is_some(), "no audio: {:?}", v.audio_warning);
        let run = |v: &mut Playback, until: f64| {
            let (start, from) = (Instant::now(), v.position);
            while v.position < until && start.elapsed().as_secs() < 15 {
                v.update(&rs, 0.0);
                thread::sleep(std::time::Duration::from_millis(8));
            }
            let late = start.elapsed().as_secs_f64() - (v.position - from);
            println!("at {:.2} s, {late:.2} s late, audio {}, warning {:?}", v.position, v.audio.is_some(), v.audio_warning);
            assert!(v.is_playing() && v.position >= until && late < 1.0);
        };
        // once
        faults::set(&[(FAULTY_AUDIO, 1.5, 1)]);
        run(&mut v, 5.0);
        assert!(v.audio.as_ref().is_some_and(|a| !a.failed()) && v.audio_warning.is_none());
        // for good
        faults::set(&[(FAULTY_AUDIO, 6.0, 1000)]);
        run(&mut v, 8.0);
        assert!(v.audio.is_none() && v.audio_warning.is_some());
        faults::set(&[]);
        v.seek(3.0, &ctx, &rs).unwrap();
        run(&mut v, 4.0);
        assert!(v.audio.is_some() && v.audio_warning.is_none());
    }

    /// An export of the video open in the player, which rests and then goes on from the same frame:
    /// `GYREX_VIDEO=… GYREX_OUT=/dir cargo test --release rests_during_an_export -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn rests_during_an_export() {
        use crate::export::{Codec, Engine, Exporter, Format, Framing, Job, Outcome, Quality, SPHERICAL_SIZE};
        video::init().unwrap();
        crate::media::hwdecode::prefer(&std::env::var("GYREX_CARD").unwrap_or_default());
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let output = PathBuf::from(std::env::var("GYREX_OUT").expect("missing GYREX_OUT")).join("resting.mp4");
        let config = egui_wgpu::WgpuConfiguration { wgpu_setup: crate::gpu::direct::setup().into(), ..Default::default() };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let rs = block_on(egui_wgpu::RenderState::create(&config, &instance, None, Default::default())).unwrap();
        view360::init(&rs);
        let ctx = egui::Context::default();
        let mut v = Playback::open(&path, Slot::Main, &ctx, &rs).unwrap();
        let run = |v: &mut Playback, until: f64| {
            let start = Instant::now();
            while v.position < until && start.elapsed().as_secs() < 25 {
                v.update(&rs, 0.0);
                thread::sleep(std::time::Duration::from_millis(8));
            }
            println!("at {:.2} s after {:.1} s", v.position, start.elapsed().as_secs_f64());
            assert!(v.is_playing() && v.position >= until, "stopped at {}", v.position);
        };
        run(&mut v, 5.0);
        v.free_view = true;
        let (position, direct) = (v.position, v.reader.direct);
        v.rest();
        let job = Job {
            video: path,
            spans: vec![(2.0, 4.0)],
            format: Format::Spherical,
            size: SPHERICAL_SIZE,
            framing: Framing { yaw: 0.0, pitch: 0.0, roll: 0.0, fov: 100.0 },
            keyframes: None,
            codec: Codec::H264,
            quality: Quality::High,
            engine: Engine::Gpu,
            stabilization: Mode::Horizon,
            rolling_shutter: true,
            dynamic_seam: true,
            color: Default::default(),
            output,
            light: false,
            speeds: Default::default(),
        };
        let exporter = Exporter::start(vec![job], rs.device.clone(), rs.queue.clone(), || {}).unwrap();
        let outcome = loop {
            v.update(&rs, 0.0);
            if let Some(outcome) = exporter.progress().outcome {
                break outcome;
            }
            thread::sleep(std::time::Duration::from_millis(50));
        };
        println!("{outcome:?}, player at {position:.2} s, on the GPU {direct}");
        assert!(matches!(outcome, Outcome::Completed { .. }) && !v.is_playing());
        v.wake(&ctx, &rs).unwrap();
        assert!((v.position - position).abs() < 1e-6 && v.free_view && !v.is_playing() && v.reader.direct == direct);
        v.resume();
        run(&mut v, position + 1.0);
    }

    /// How far behind the clock the video is while it plays, and how many frames are shown.
    /// `GYREX_VIDEO=… cargo test --release stays_on_time -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn stays_on_time() {
        video::init().unwrap();
        crate::media::hwdecode::prefer(&std::env::var("GYREX_CARD").unwrap_or_default());
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let config = egui_wgpu::WgpuConfiguration { wgpu_setup: crate::gpu::direct::setup().into(), ..Default::default() };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let rs = block_on(egui_wgpu::RenderState::create(&config, &instance, None, Default::default())).unwrap();
        view360::init(&rs);
        let mut v = Playback::open(&path, Slot::Preview, &egui::Context::default(), &rs).unwrap();
        // the clock of the system: the sound card is not part of the measure
        v.audio = None;
        v.start = Instant::now();
        v.paused = false;
        let (start, mut shown, mut second) = (Instant::now(), 0, 1);
        while start.elapsed().as_secs_f64() < 14.0 && v.is_playing() {
            let before = v.position;
            v.update(&rs, 0.0);
            shown += u32::from(v.position != before);
            if start.elapsed().as_secs() >= second {
                println!("{second} s: {shown} frames, {:.2} s behind", v.clock() - v.position);
                (second, shown) = (second + 1, 0);
            }
            thread::sleep(std::time::Duration::from_millis(8));
        }
        println!("on the GPU: {}", v.reader.direct);
    }

    /// A part `GYREX_RATE` times faster (`GYREX_SHARP=1`: not little by little), from second 2: it must last as long as it has to, and then the video
    /// must be with the audio again. Silent, but with the sound card.
    /// `GYREX_VIDEO=… GYREX_RATE=8 cargo test --release plays_at_its_speed -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn plays_at_its_speed() {
        use crate::marks::Change::{MarkEnd, MarkStart};
        video::init().unwrap();
        crate::media::hwdecode::prefer(&std::env::var("GYREX_CARD").unwrap_or_default());
        let path = PathBuf::from(std::env::var("GYREX_VIDEO").expect("missing GYREX_VIDEO"));
        let rate: f64 = std::env::var("GYREX_RATE").expect("missing GYREX_RATE").parse().unwrap();
        let config = egui_wgpu::WgpuConfiguration { wgpu_setup: crate::gpu::direct::setup().into(), ..Default::default() };
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let rs = block_on(egui_wgpu::RenderState::create(&config, &instance, None, Default::default())).unwrap();
        view360::init(&rs);
        let ctx = egui::Context::default();
        let mut v = Playback::open(&path, Slot::Preview, &ctx, &rs).unwrap();
        v.pause();
        let end = (2.0 + 3.0 * rate).min(v.duration.unwrap() - 3.5);
        v.change_speeds(speed::Change::Place(MarkStart(2.0)));
        v.change_speeds(speed::Change::Place(MarkEnd(end)));
        v.change_speeds(speed::Change::Rate(0, speed::Rate::try_from(rate).unwrap()));
        v.change_speeds(speed::Change::Gradual(0, std::env::var_os("GYREX_SHARP").is_none()));
        v.seek(0.5, &ctx, &rs).unwrap();
        v.resume();
        let audio = v.audio.is_some();
        let (mut shown, mut entered, mut left) = ([0; 3], None, None);
        let (mut behind, mut back) = ([0.0f64; 3], None);
        let begun = Instant::now();
        while v.position < end + 2.5 && v.is_playing() && begun.elapsed().as_secs() < 40 {
            let before = v.position;
            v.update(&rs, 0.0);
            let clock = v.clock();
            let part = usize::from(clock >= 2.0) + usize::from(clock >= end);
            shown[part] += u32::from(v.position != before);
            let late = v.speeds.lasting(v.position, clock);
            behind[part] = behind[part].max(late);
            if part == 1 {
                entered.get_or_insert_with(Instant::now);
            }
            if part == 2 {
                let since: &mut Instant = left.get_or_insert_with(Instant::now);
                if late < 0.06 && v.position >= end {
                    back.get_or_insert(since.elapsed().as_secs_f64());
                }
            }
            thread::sleep(std::time::Duration::from_millis(15));
        }
        let (entered, left) = (entered.expect("never there"), left.expect("never over"));
        let (lasted, expected) = (left.duration_since(entered).as_secs_f64(), v.speeds.lasting(2.0, end));
        println!(
            "{rate}x 2-{end:.1} s: lasted {lasted:.2} of {expected:.2} s, {:.0} images/s; behind {:.2} {:.2} {:.2} s; on time {:.2} s after the end, {:.0} images/s; dropped {}, most {:.1}, audio {audio}, on the GPU {}",
            f64::from(shown[1]) / lasted, behind[0], behind[1], behind[2], back.unwrap_or(f64::NAN),
            f64::from(shown[2]) / left.elapsed().as_secs_f64(), v.dropped, v.reader.pace.most(), v.reader.direct
        );
        assert!((lasted - expected).abs() < 0.1 && v.is_playing() && back.is_some());
    }
}
