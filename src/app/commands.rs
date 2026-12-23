//! Carrying out what was asked during a frame: menu commands, files to open, jumps.

use std::path::Path;

use eframe::egui;

use super::menu::Command;
use super::{Asked, Gyrex, timeline};
use crate::export;
use crate::playback::SyncState;
use crate::reframe::Framing;

impl Gyrex {
    /// Carries out the requests of this frame. The order matters: a video is opened before
    /// the commands act on it, and the commands on the keyframes may ask for a jump.
    pub(super) fn carry_out(&mut self, mut asked: Asked, dropped: Option<&Path>, exporting: bool, ctx: &egui::Context, frame: &eframe::Frame) {
        if let Some(p) = asked.open.take() {
            self.open(&p, ctx, frame);
        }
        if let Some(p) = dropped {
            self.open_dropped(p, ctx, frame);
        }
        if let Some(command) = asked.command.take() {
            self.run(command, &mut asked.seek_to, ctx, frame);
        }
        if let Some(t) = asked.scrub_to
            && let Some(v) = &mut self.video
        {
            v.scrub(t);
        }
        if let Some(t) = asked.seek_to {
            self.seek(t, ctx, frame);
        }
        if asked.toggle_play && !exporting {
            self.toggle_play(ctx, frame);
        }
    }

    fn run(&mut self, command: Command, seek_to: &mut Option<f64>, ctx: &egui::Context, frame: &eframe::Frame) {
        match command {
            Command::OpenFile => self.pick_file(ctx, frame),
            Command::OpenFolder => self.pick_folder(ctx),
            Command::Import => self.import.open = true,
            Command::Export(only_range) => self.open_export(only_range),
            Command::AddKeyframe => self.add_keyframe(),
            Command::RemoveKeyframeHere => self.remove_keyframe_here(),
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
            Command::ClearKeyframes => self.confirm_clear_keyframes = true,
            Command::Settings => self.settings_window = true,
            Command::Quit => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
    }

    /// Opens the Export window for the video being played.
    fn open_export(&mut self, only_range: bool) {
        let Some(v) = &self.video else { return };
        let gyro_offset_ms = match v.sync {
            SyncState::Done { offset_ms, .. } | SyncState::FromFile { offset_ms } => Some(offset_ms),
            _ => None,
        };
        let source = export::Source {
            video: &v.path,
            duration: v.duration.unwrap_or(0.0),
            range: v.range(),
            view: &self.view,
            view_aspect: self.view_aspect,
            keyframes: v.keyframes.clone(),
            stabilization: self.stabilize,
            has_gyro: v.stabilizer.is_some(),
            gyro_offset_ms,
        };
        self.export.open_for(source, only_range);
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
