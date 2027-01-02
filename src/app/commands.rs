//! Carrying out what was asked during a frame: menu commands, files to open, jumps.

use std::path::PathBuf;

use eframe::egui;

use super::menu::Command;
use super::{Asked, Gyrex, timeline};
use crate::export::{self, What};
use crate::insta360::stabilization::Stabilizer;
use crate::reframe::Framing;

impl Gyrex {
    /// Carries out the requests of this frame. The order matters: a video is opened before
    /// the commands act on it, and the commands on the keyframes may ask for a jump.
    pub(super) fn carry_out(&mut self, mut asked: Asked, dropped: &[PathBuf], exporting: bool, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some(p) = asked.open.take() {
            self.open(&p, ctx, frame);
        }
        if let Some(p) = asked.remove.take() {
            self.remove_from_list(&p);
        }
        if let Some((p, row)) = asked.info.take() {
            self.open_video_info(&p, row, ctx);
        }
        if let Some(p) = asked.find.take() {
            self.find_missing(&p);
        }
        if let Some((p, archived)) = asked.archive.take()
            && let Some(library) = &mut self.library
        {
            library.set_archived(&p, archived);
        }
        if let Some(library) = &mut self.library {
            if let Some(sorting) = asked.sorting.take() {
                library.sort(sorting);
                library.reveal = self.video.as_ref().map(|v| v.path.clone());
            }
            if let Some((p, to)) = asked.moved.take() {
                library.move_to(&p, to);
            }
        }
        if asked.empty_list {
            self.empty_list();
        }
        if !dropped.is_empty() {
            self.take_dropped(dropped, ctx, frame);
        }
        if let Some(command) = asked.command.take() {
            self.run(command, &mut asked.seek_to, ctx, frame);
        }
        // during an export the player rests
        if let Some(t) = asked.scrub_to
            && !exporting
            && let Some(v) = &mut self.video
        {
            v.scrub(t);
        }
        if let Some(t) = asked.seek_to
            && !exporting
        {
            self.seek(t, ctx, frame);
        }
        if asked.toggle_play && !exporting && !self.stop_waiting() {
            self.toggle_play(ctx, frame);
        }
    }

    fn run(&mut self, command: Command, seek_to: &mut Option<f64>, ctx: &egui::Context, frame: &eframe::Frame) {
        // a key pressed where there is nothing to do must not stop a subject being followed
        let here = self.video.as_ref().is_some_and(|v| v.keyframe_here().is_some());
        if matches!(command, Command::RemoveKeyframeHere) && !here || matches!(command, Command::PasteKeyframes(_)) && self.clipboard.len() == 0 {
            return;
        }
        // these work on the keyframes, or need the whole graphics card: first those of the subject being followed
        if matches!(command, Command::ExportRange(_) | Command::ExportVideo | Command::ExportBatch | Command::AddKeyframe | Command::RemoveKeyframeHere | Command::PasteKeyframes(_) | Command::AddMove(..) | Command::ClearKeyframes) {
            self.end_follow(None);
        }
        match command {
            Command::OpenFile => self.pick_file(ctx, frame),
            Command::OpenFolder => self.pick_folder(ctx),
            Command::Import => self.import.open = true,
            // one export at a time
            Command::ExportRange(_) | Command::ExportVideo if self.batch.is_running() => self.batch.open = true,
            Command::ExportBatch if self.export.is_running() => self.export.open = true,
            Command::ExportBatch => {
                self.export.open = false;
                self.batch.open(self.stabilize);
            }
            Command::ExportRange(t) => {
                let range = self.video.as_ref().and_then(|v| v.marks().meant_at(t));
                self.open_export(range.map_or(What::Video, What::Range));
            }
            Command::ExportVideo => self.open_export(What::Video),
            Command::AddKeyframe => self.add_keyframe(),
            Command::RemoveKeyframeHere => self.remove_keyframe_here(),
            Command::CopyKeyframe(t) => self.copy_keyframe(t, ctx),
            Command::CopyAllKeyframes => self.copy_all_keyframes(ctx),
            Command::PasteKeyframes(t) => self.paste_keyframes(t),
            Command::AddMove(m, t) => self.add_move(m, t, seek_to),
            Command::PreviousKeyframe => {
                if let Some(v) = &self.video {
                    *seek_to = v.keyframes.previous_time(v.position, timeline::HERE).or(*seek_to);
                }
            }
            Command::NextKeyframe => {
                if let Some(v) = &self.video {
                    *seek_to = v.keyframes.next_time(v.position, timeline::HERE).or(*seek_to);
                }
            }
            Command::Follow => self.toggle_follow(),
            Command::FollowFrom(t) => {
                let shown = self.video.as_ref().map_or(t, |v| v.position);
                self.end_follow(Some(t.min(shown)));
                self.choose_subject();
                *seek_to = Some(t);
            }
            Command::EndFollow(t) => self.end_follow(Some(t)),
            Command::RemoveFollowed(t) => self.remove_followed(t),
            Command::ClearKeyframes => self.confirm_clear_keyframes = true,
            Command::Settings => self.settings_window = true,
            Command::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    /// Opens the Export window for the video being played.
    fn open_export(&mut self, what: What) {
        let Some(v) = &self.video else { return };
        self.batch.open = false;
        let source = export::Source {
            video: &v.path,
            size: v.size.map(|n| n as u32),
            duration: v.duration.unwrap_or(0.0),
            ranges: v.marks().ranges().to_vec(),
            view: &self.view,
            view_aspect: self.view_aspect,
            keyframes: v.keyframes.clone(),
            speeds: v.speeds().clone(),
            stabilization: self.stabilize,
            has_gyro: v.stabilizer.is_some(),
            rolling_shutter: self.rolling_shutter,
            has_readout: v.stabilizer.as_ref().is_some_and(Stabilizer::has_readout),
        };
        self.export.open_for(source, what);
    }

    /// The current framing at the current time; on an existing keyframe (within a frame) it
    /// is that one that is updated.
    fn add_keyframe(&mut self) {
        let Some(v) = &mut self.video else { return };
        let t = v.keyframe_here().unwrap_or(v.position);
        v.keyframes.set(t, Framing::from_view(&self.view));
        v.free_view = false;
        v.keyframes_changed();
    }

    fn remove_keyframe_here(&mut self) {
        if let Some(v) = &mut self.video
            && let Some(i) = v.keyframes.nearest_within(v.position, timeline::HERE)
        {
            v.keyframes.remove(i);
            v.keyframes_changed();
        }
    }
}
