//! Menu bar (File / View / Framing / Export), its commands and shortcuts.

use eframe::egui;
use egui_phosphor::regular as icons;

use super::{MarkChange, Gyrex};
use crate::app::widgets::checkbox;
use crate::gpu::view360;
use crate::insta360::stabilization::Mode;
use crate::tr;

/// Commands of the File menu (also from shortcuts and the start screen).
pub(super) enum Command {
    OpenFile,
    OpenFolder,
    Import,
    /// Export window: `true` = only the marked range.
    Export(bool),
    Settings,
    Quit,
    /// Framing menu (and keys F, comma, period).
    AddKeyframe,
    RemoveKeyframeHere,
    PreviousKeyframe,
    NextKeyframe,
    ClearKeyframes,
}

pub(super) const OPEN_FILE: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
pub(super) const OPEN_FOLDER: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT), egui::Key::O);
pub(super) const IMPORT: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::I);
pub(super) const EXPORT_RANGE: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::E);
pub(super) const EXPORT_ALL: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT), egui::Key::E);
pub(super) const SETTINGS: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Comma);
pub(super) const QUIT: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::Q);

/// Reads the shortcuts of the menu commands (this frame).
pub(super) fn read_shortcuts(ctx: &egui::Context) -> Option<Command> {
        // with Shift first: Ctrl+O would match it too
        let mut command: Option<Command> = None;
        ctx.input_mut(|i| {
            if i.consume_shortcut(&OPEN_FOLDER) {
                command = Some(Command::OpenFolder);
            } else if i.consume_shortcut(&OPEN_FILE) {
                command = Some(Command::OpenFile);
            } else if i.consume_shortcut(&IMPORT) {
                command = Some(Command::Import);
            } else if i.consume_shortcut(&EXPORT_ALL) {
                command = Some(Command::Export(false));
            } else if i.consume_shortcut(&EXPORT_RANGE) {
                command = Some(Command::Export(true));
            } else if i.consume_shortcut(&SETTINGS) {
                command = Some(Command::Settings);
            } else if i.consume_shortcut(&QUIT) {
                command = Some(Command::Quit);
            }
        });
        // plain keys of the reframing (no modifiers, no widget with the focus):
        // F = add/update a keyframe, comma / period = previous / next keyframe
        // (Shift+arrows are taken: ±30 s)
        if command.is_none() && ctx.memory(|m| m.focused().is_none()) {
            ctx.input(|i| {
                if i.modifiers.is_none() {
                    if i.key_pressed(egui::Key::F) {
                        command = Some(Command::AddKeyframe);
                    } else if i.key_pressed(egui::Key::Comma) {
                        command = Some(Command::PreviousKeyframe);
                    } else if i.key_pressed(egui::Key::Period) {
                        command = Some(Command::NextKeyframe);
                    }
                }
            });
        }
        command
}

/// Zoom of the ready-made planet and tunnel: the whole planet with some sky around it.
const PLANET_FOV: f32 = 330.0;

impl Gyrex {
    /// To be called after moving the view from a menu, like a change by hand: paused on a
    /// keyframe it goes into it, elsewhere it frees the view from the keyframes.
    fn view_moved(&mut self) {
        let Some(p) = self.video.as_mut().filter(|p| !p.keyframes.is_empty()) else { return };
        match p.keyframe_here().filter(|_| !p.is_playing()) {
            Some(t) => {
                p.keyframes.set(t, crate::reframe::Framing::from_view(&self.view));
                p.keyframes_changed();
            }
            None => p.free_view = true,
        }
    }

    /// The menu bar (top panel). Commands and range changes are returned through `command` and `marks`.
    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui, command: &mut Option<Command>, marks: &mut MarkChange) {
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                {
                    ui.menu_button(tr!("menu-file"), |ui| {
                        let menu_ctx = ui.ctx().clone();
                        let shortcut = |s: &egui::KeyboardShortcut| menu_ctx.format_shortcut(s);
                        if ui.add(egui::Button::new(format!("{}  {}", icons::FILE_VIDEO, tr!("menu-file-open-video"))).shortcut_text(shortcut(&OPEN_FILE))).clicked() {
                            *command = Some(Command::OpenFile);
                        }
                        if ui.add(egui::Button::new(format!("{}  {}", icons::FOLDER_OPEN, tr!("menu-file-open-folder"))).shortcut_text(shortcut(&OPEN_FOLDER))).clicked() {
                            *command = Some(Command::OpenFolder);
                        }
                        if ui.add(egui::Button::new(format!("{}  {}", icons::DOWNLOAD_SIMPLE, tr!("menu-file-import"))).shortcut_text(shortcut(&IMPORT))).clicked() {
                            *command = Some(Command::Import);
                        }
                        ui.separator();
                        if ui.add(egui::Button::new(format!("{}  {}", icons::GEAR, tr!("menu-file-settings"))).shortcut_text(shortcut(&SETTINGS))).clicked() {
                            *command = Some(Command::Settings);
                        }
                        ui.separator();
                        if ui.add(egui::Button::new(format!("{}  {}", icons::SIGN_OUT, tr!("menu-file-quit"))).shortcut_text(shortcut(&QUIT))).clicked() {
                            *command = Some(Command::Quit);
                        }
                    });
                }
                ui.menu_button(tr!("menu-view"), |ui| {
                    let has_gyro = self.video.as_ref().is_none_or(|v| v.stabilizer.is_some());
                    ui.add_enabled_ui(has_gyro, |ui| {
                        ui.menu_button(format!("{}  {}", icons::CROSSHAIR, tr!("menu-view-stabilization")), |ui| {
                            for m in [Mode::Off, Mode::Horizon, Mode::Locked] {
                                ui.radio_value(&mut self.stabilize, m, m.label());
                            }
                        });
                    });
                    if checkbox(ui, &mut self.view.dynamic_seam, format!("{}  {}", icons::INTERSECT, tr!("menu-view-dynamic-seam"))).changed() {
                        self.view.seam_toggled = Some(std::time::Instant::now());
                    }
                    checkbox(ui, &mut self.view.show_seam, format!("{}  {}", icons::EYE, tr!("menu-view-show-seam")));
                    ui.menu_button(format!("{}  {}", icons::FRAME_CORNERS, tr!("menu-view-format")), |ui| {
                        ui.radio_value(&mut self.view_aspect, None, tr!("aspect-free"));
                        for a in crate::export::Aspect::ALL {
                            ui.radio_value(&mut self.view_aspect, Some(a), a.menu_label());
                        }
                    });
                    ui.separator();
                    checkbox(ui, &mut self.show_settings, format!("{}  {}", icons::SLIDERS_HORIZONTAL, tr!("menu-view-panel")));
                    if ui.add_enabled(self.video.is_some(), egui::Button::new(format!("{}  {}", icons::PALETTE, tr!("menu-view-color")))).clicked() {
                        self.color_open = true;
                    }
                    if ui.add_enabled(self.video.is_some(), egui::Button::new(format!("{}  {}", icons::CAMERA, tr!("menu-view-camera-info")))).clicked() {
                        self.camera_photos.open = true;
                    }
                    ui.separator();
                    // ready-made wide views, towards the same side as now
                    for (icon, label, pitch) in [
                        (icons::GLOBE_HEMISPHERE_WEST, tr!("menu-view-planet"), -90.0),
                        (icons::SPIRAL, tr!("menu-view-tunnel"), 90.0),
                    ] {
                        if ui.add_enabled(self.video.is_some(), egui::Button::new(format!("{icon}  {label}"))).clicked() {
                            self.view.set(self.view.yaw, pitch, PLANET_FOV);
                            self.view.set_roll(0.0);
                            self.view_moved();
                        }
                    }
                    if ui.button(format!("{}  {}", icons::ARROW_COUNTER_CLOCKWISE, tr!("menu-view-reset"))).clicked() {
                        let v = self.view;
                        self.view = view360::View {
                            show_seam: v.show_seam,
                            dynamic_seam: v.dynamic_seam,
                            seam_toggled: v.seam_toggled,
                            ..Default::default()
                        };
                        self.view_moved();
                    }
                });
                ui.menu_button(tr!("menu-framing"), |ui| {
                    let has_video = self.video.is_some();
                    let (count, here) = match &self.video {
                        Some(v) => (v.keyframes.len(), v.keyframes.nearest_within(v.position, super::timeline::HERE).is_some()),
                        None => (0, false),
                    };
                    ui.add_enabled_ui(has_video, |ui| {
                        if ui.add(egui::Button::new(format!("{}  {}", icons::DIAMOND, tr!("menu-framing-add"))).shortcut_text("F")).clicked() {
                            *command = Some(Command::AddKeyframe);
                        }
                        if ui.add_enabled(here, egui::Button::new(format!("{}  {}", icons::X, tr!("menu-framing-remove-here")))).clicked() {
                            *command = Some(Command::RemoveKeyframeHere);
                        }
                        ui.separator();
                        if ui.add_enabled(count > 0, egui::Button::new(format!("{}  {}", icons::SKIP_BACK, tr!("menu-framing-previous"))).shortcut_text(",")).clicked() {
                            *command = Some(Command::PreviousKeyframe);
                        }
                        if ui.add_enabled(count > 0, egui::Button::new(format!("{}  {}", icons::SKIP_FORWARD, tr!("menu-framing-next"))).shortcut_text(".")).clicked() {
                            *command = Some(Command::NextKeyframe);
                        }
                        ui.separator();
                        if ui.add_enabled(count > 0, egui::Button::new(format!("{}  {}", icons::TRASH, tr!("menu-framing-clear")))).clicked() {
                            *command = Some(Command::ClearKeyframes);
                        }
                    });
                });
                ui.menu_button(tr!("menu-export"), |ui| {
                    let menu_ctx = ui.ctx().clone();
                    let shortcut = |s: &egui::KeyboardShortcut| menu_ctx.format_shortcut(s);
                    let position = self.video.as_ref().map(|v| v.position);
                    let has_range = self.video.as_ref().is_some_and(|v| v.range().is_some());
                    ui.add_enabled_ui(position.is_some(), |ui| {
                        if ui.add(egui::Button::new(format!("{}  {}", icons::BRACKETS_SQUARE, tr!("menu-export-mark-in"))).shortcut_text("I")).clicked() {
                            marks.set_in = position;
                        }
                        if ui.add(egui::Button::new(format!("{}  {}", icons::BRACKETS_SQUARE, tr!("menu-export-mark-out"))).shortcut_text("O")).clicked() {
                            marks.set_out = position;
                        }
                    });
                    if ui.add_enabled(has_range, egui::Button::new(format!("{}  {}", icons::X, tr!("range-remove")))).clicked() {
                        marks.clear = true;
                    }
                    ui.separator();
                    if ui
                        .add_enabled(has_range, egui::Button::new(format!("{}  {}", icons::EXPORT, tr!("menu-export-range"))).shortcut_text(shortcut(&EXPORT_RANGE)))
                        .on_disabled_hover_text(tr!("menu-export-range-disabled"))
                        .clicked()
                    {
                        *command = Some(Command::Export(true));
                    }
                    if ui
                        .add_enabled(position.is_some(), egui::Button::new(format!("{}  {}", icons::EXPORT, tr!("menu-export-all"))).shortcut_text(shortcut(&EXPORT_ALL)))
                        .clicked()
                    {
                        *command = Some(Command::Export(false));
                    }
                });
            });
        });
    }
}
