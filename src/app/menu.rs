//! Menu bar (File / View / Framing / Export / Help), its commands and shortcuts.

use eframe::egui::{self, IntoAtoms};
use eframe::egui::containers::menu::SubMenuButton;
use egui_phosphor::regular as icons;

use super::moves::{moves_menu, remove_text};
use super::{Asked, Gyrex, about_window};
use crate::app::widgets::{checkbox, menu_bar_style, menu_entries, menu_inset};
use crate::gpu::view360;
use crate::insta360::stabilization::{Mode, Stabilizer};
use crate::marks::Change;
use crate::reframe::{Move, speed};
use crate::tr;

/// Commands of the File menu (also from shortcuts and the start screen).
pub(super) enum Command {
    OpenFile,
    OpenFolder,
    Import,
    /// Export window for the marked range at this second (the only one, wherever it is), or for all.
    ExportRange(f64),
    ExportVideo,
    /// Window to export all the videos of the list.
    ExportBatch,
    Settings,
    Quit,
    /// Framing menu (and keys F, Delete, comma, period).
    AddKeyframe,
    RemoveKeyframeHere,
    /// Ctrl+C, Ctrl+V and menus: at this second, or at the one shown.
    CopyKeyframe(Option<f64>),
    PasteKeyframes(Option<f64>),
    CopyAllKeyframes,
    PreviousKeyframe,
    NextKeyframe,
    ClearKeyframes,
    /// A ready-made move from this second, or from the one shown.
    AddMove(Move, Option<f64>),
    /// Follow subject (key T): choose it here; while it is followed, end here.
    Follow,
    /// The same at a second of the timeline.
    FollowFrom(f64),
    EndFollow(f64),
    /// Removes the followed path, or the ready-made move, at that second.
    RemoveFollowed(f64),
}

pub(super) const OPEN_FILE: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::O);
pub(super) const OPEN_FOLDER: egui::KeyboardShortcut =
    egui::KeyboardShortcut::new(egui::Modifiers::COMMAND.plus(egui::Modifiers::SHIFT), egui::Key::O);
pub(super) const IMPORT: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::I);
pub(super) const EXPORT: egui::KeyboardShortcut = egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, egui::Key::E);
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
        } else if i.consume_shortcut(&EXPORT) {
            command = Some(Command::ExportVideo);
        } else if i.consume_shortcut(&SETTINGS) {
            command = Some(Command::Settings);
        } else if i.consume_shortcut(&QUIT) {
            command = Some(Command::Quit);
        }
    });
    // plain keys of the reframing (no modifiers, no widget with the focus):
    // F = add/update a keyframe, Delete = remove it, comma / period = previous / next keyframe, T = follow a subject
    // (Shift+arrows are taken: ±30 s)
    if command.is_none() && ctx.memory(|m| m.focused().is_none()) {
        let text_selected = ctx.plugin::<egui::text_selection::LabelSelectionState>().lock().has_selection();
        ctx.input(|i| {
            if i.modifiers.is_none() {
                if i.key_pressed(egui::Key::F) {
                    command = Some(Command::AddKeyframe);
                } else if i.key_pressed(egui::Key::Delete) {
                    command = Some(Command::RemoveKeyframeHere);
                } else if i.key_pressed(egui::Key::Comma) {
                    command = Some(Command::PreviousKeyframe);
                } else if i.key_pressed(egui::Key::Period) {
                    command = Some(Command::NextKeyframe);
                } else if i.key_pressed(egui::Key::T) {
                    command = Some(Command::Follow);
                }
            }
            // Ctrl+C and Ctrl+V arrive as events of their own; whatever is on the system clipboard, it is
            // the copied keyframes that are pasted
            for event in &i.events {
                match event {
                    egui::Event::Copy if !text_selected => command = Some(Command::CopyKeyframe(None)),
                    egui::Event::Paste(_) | egui::Event::PasteImage(_) => command = Some(Command::PasteKeyframes(None)),
                    _ => {}
                }
            }
        });
    }
    command
}

/// Zoom of the ready-made planet and tunnel: the whole planet with some sky around it.
const PLANET_FOV: f32 = 330.0;

/// A menu entry: icon and text.
pub(super) fn item(icon: &str, label: String) -> egui::Button<'static> {
    egui::Button::new(format!("{icon}  {label}"))
}

/// The content of a checkbox of a menu: icon, text and, on the right, its key.
fn option<'a>(icon: &str, label: String, key: &str) -> egui::Atoms<'a> {
    (format!("{icon}  {label}"), egui::Atom::grow(), egui::RichText::new(key).weak()).into_atoms()
}

/// The key as in the other entries: copy and paste of the keyframes.
pub(super) fn command_key(ctx: &egui::Context, key: egui::Key) -> String {
    ctx.format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, key))
}

impl Gyrex {
    /// The menu bar (top panel). What is chosen goes into `asked`, except for the options
    /// of the View menu, which change at once.
    pub(super) fn menu_bar(&mut self, ui: &mut egui::Ui, asked: &mut Asked) {
        egui::Panel::top("menu").show(ui, |ui| {
            ui.reset_style();
            egui::MenuBar::new().style(menu_bar_style).ui(ui, |ui| {
                ui.menu_button(tr!("menu-file"), |ui| {
                    menu_entries(ui);
                    file_menu(ui, asked);
                });
                ui.menu_button(tr!("menu-view"), |ui| {
                    menu_entries(ui);
                    self.view_options(ui);
                    ui.separator();
                    self.ready_made_views(ui);
                });
                ui.menu_button(tr!("menu-framing"), |ui| {
                    menu_entries(ui);
                    self.framing_menu(ui, asked);
                });
                ui.menu_button(tr!("menu-export"), |ui| {
                    menu_entries(ui);
                    self.export_menu(ui, asked);
                });
                ui.menu_button(tr!("menu-help"), |ui| {
                    menu_entries(ui);
                    self.help_menu(ui);
                });
            });
        });
    }

    /// View menu: stabilization, stitching, shape, and the windows about the video.
    fn view_options(&mut self, ui: &mut egui::Ui) {
        let has_gyro = self.video.as_ref().is_none_or(|v| v.stabilizer.is_some());
        ui.add_enabled_ui(has_gyro, |ui| {
            // the key, then the arrow of the submenus
            let button = item(icons::CROSSHAIR, tr!("menu-view-stabilization")).shortcut_text(("G", SubMenuButton::arrow_atom(None)));
            SubMenuButton::from_button(button).ui(ui, |ui| {
                menu_entries(ui);
                for m in [Mode::Off, Mode::Horizon, Mode::Locked] {
                    ui.radio_value(&mut self.stabilize, m, m.label());
                }
            });
        });
        let has_readout = self.video.as_ref().is_none_or(|v| v.stabilizer.as_ref().is_some_and(Stabilizer::has_readout));
        ui.add_enabled_ui(has_readout && self.stabilize != Mode::Off, |ui| {
            menu_inset(ui, |ui| checkbox(ui, &mut self.rolling_shutter, option(icons::ROWS, tr!("menu-view-rolling-shutter"), "R")));
        });
        if menu_inset(ui, |ui| checkbox(ui, &mut self.view.dynamic_seam, option(icons::INTERSECT, tr!("menu-view-dynamic-seam"), "K"))).changed() {
            self.view.seam_toggled = Some(std::time::Instant::now());
        }
        menu_inset(ui, |ui| checkbox(ui, &mut self.view.show_seam, option(icons::EYE, tr!("menu-view-show-seam"), "J")));
        ui.menu_button(format!("{}  {}", icons::FRAME_CORNERS, tr!("menu-view-format")), |ui| {
            menu_entries(ui);
            ui.radio_value(&mut self.view_aspect, None, tr!("aspect-free"));
            for a in crate::export::Aspect::ALL {
                ui.radio_value(&mut self.view_aspect, Some(a), a.menu_label());
            }
        });
        ui.separator();
        menu_inset(ui, |ui| checkbox(ui, &mut self.show_settings, format!("{}  {}", icons::SLIDERS_HORIZONTAL, tr!("menu-view-panel"))));
        if ui.add_enabled(self.video.is_some(), item(icons::PALETTE, tr!("menu-view-color"))).clicked() {
            self.color_open = true;
        }
        if ui.add_enabled(self.video.is_some(), item(icons::CAMERA, tr!("menu-view-camera-info"))).clicked() {
            self.camera_photos.open = true;
        }
    }

    /// View menu: planet, tunnel and back to the center.
    fn ready_made_views(&mut self, ui: &mut egui::Ui) {
        // towards the same side as now
        for (icon, label, pitch) in [
            (icons::GLOBE_HEMISPHERE_WEST, tr!("menu-view-planet"), -90.0),
            (icons::SPIRAL, tr!("menu-view-tunnel"), 90.0),
        ] {
            if ui.add_enabled(self.video.is_some(), item(icon, label)).clicked() {
                self.view.set(self.view.yaw, pitch, PLANET_FOV);
                self.view.set_roll(0.0);
                self.view_moved();
            }
        }
        if ui.add(item(icons::ARROW_COUNTER_CLOCKWISE, tr!("menu-view-reset")).shortcut_text("0")).clicked() {
            let v = self.view;
            self.view = view360::View {
                show_seam: v.show_seam,
                dynamic_seam: v.dynamic_seam,
                seam_toggled: v.seam_toggled,
                ..Default::default()
            };
            self.view_moved();
        }
    }

    /// Framing menu: the keyframes and the speed changes.
    fn framing_menu(&self, ui: &mut egui::Ui, asked: &mut Asked) {
        let has_video = self.video.is_some();
        let is_move = self.video.as_ref().is_some_and(|v| v.keyframes.is_move_at(v.position));
        let followed = self.video.as_ref().filter(|v| v.keyframes.stretch_at(v.position).is_some()).map(|v| v.position);
        let (count, here) = match &self.video {
            Some(v) => (v.keyframes.len(), v.keyframes.nearest_within(v.position, super::timeline::HERE).is_some()),
            None => (0, false),
        };
        ui.add_enabled_ui(has_video, |ui| {
            if ui.add(item(icons::DIAMOND, tr!("menu-framing-add")).shortcut_text("F")).clicked() {
                asked.command = Some(Command::AddKeyframe);
            }
            if ui.add_enabled(here, item(icons::X, tr!("menu-framing-remove-here")).shortcut_text(tr!("key-delete"))).clicked() {
                asked.command = Some(Command::RemoveKeyframeHere);
            }
            ui.separator();
            let (copy, paste) = (command_key(ui.ctx(), egui::Key::C), command_key(ui.ctx(), egui::Key::V));
            if ui.add_enabled(here, item(icons::COPY, tr!("keyframes-copy")).shortcut_text(copy)).clicked() {
                asked.command = Some(Command::CopyKeyframe(None));
            }
            if ui.add_enabled(count > 0, item(icons::COPY, tr!("keyframes-copy-all"))).clicked() {
                asked.command = Some(Command::CopyAllKeyframes);
            }
            let copied = self.clipboard.len();
            if ui.add_enabled(copied > 0, item(icons::CLIPBOARD, tr!("keyframes-paste", count = copied)).shortcut_text(paste)).clicked() {
                asked.command = Some(Command::PasteKeyframes(None));
            }
            ui.separator();
            if ui.add_enabled(count > 0, item(icons::SKIP_BACK, tr!("menu-framing-previous")).shortcut_text(",")).clicked() {
                asked.command = Some(Command::PreviousKeyframe);
            }
            if ui.add_enabled(count > 0, item(icons::SKIP_FORWARD, tr!("menu-framing-next")).shortcut_text(".")).clicked() {
                asked.command = Some(Command::NextKeyframe);
            }
            ui.separator();
            if let Some(m) = moves_menu(ui) {
                asked.command = Some(Command::AddMove(m, None));
            }
            let follow = if self.is_following() { tr!("menu-framing-follow-end") } else { tr!("menu-framing-follow") };
            if ui.add(item(icons::CROSSHAIR, follow).shortcut_text("T")).clicked() {
                asked.command = Some(Command::Follow);
            }
            if ui.add_enabled(followed.is_some(), item(icons::X, remove_text(is_move))).clicked() {
                asked.command = followed.map(Command::RemoveFollowed);
            }
            ui.separator();
            self.speed_entries(ui, asked);
            ui.separator();
            if ui.add_enabled(count > 0, item(icons::TRASH, tr!("menu-framing-clear"))).clicked() {
                asked.command = Some(Command::ClearKeyframes);
            }
            let has_ranges = self.video.as_ref().is_some_and(|v| !v.marks().ranges().is_empty());
            if ui.add_enabled(has_ranges, item(icons::TRASH, tr!("range-remove-all"))).clicked() {
                asked.marks = Some(Change::Clear);
            }
            let has_speeds = self.video.as_ref().is_some_and(|v| !v.speeds().is_empty());
            if ui.add_enabled(has_speeds, item(icons::TRASH, tr!("speed-remove-all"))).clicked() {
                asked.speeds = Some(speed::Change::Place(Change::Clear));
            }
        });
    }

    /// Start and end of a speed change at the frame shown, and removing the one there (or the only one).
    fn speed_entries(&self, ui: &mut egui::Ui, asked: &mut Asked) {
        let position = self.video.as_ref().map(|v| v.position);
        let here = self.video.as_ref().and_then(|v| v.speeds().meant_at(v.position));
        for (text, key, mark) in [
            (tr!("speed-start"), egui::Key::I, position.map(Change::MarkStart)),
            (tr!("speed-end"), egui::Key::O, position.map(Change::MarkEnd)),
        ] {
            let keys = ui.ctx().format_shortcut(&egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, key));
            if ui.add(item(icons::GAUGE, text).shortcut_text(keys)).clicked() {
                asked.speeds = mark.map(speed::Change::Place);
            }
        }
        if ui.add_enabled(here.is_some(), item(icons::X, tr!("speed-remove"))).clicked() {
            asked.speeds = here.map(|i| speed::Change::Place(Change::Remove(i)));
        }
    }

    /// Help menu: the pages on the web and the About window.
    fn help_menu(&mut self, ui: &mut egui::Ui) {
        if ui.add(item(icons::BOOK_OPEN, tr!("menu-help-manual"))).clicked() {
            crate::system::open(about_window::MANUAL);
        }
        if ui.add(item(icons::BUG, tr!("menu-help-report"))).clicked() {
            crate::system::open(about_window::ISSUES);
        }
        ui.separator();
        if ui.add(item(icons::INFO, tr!("menu-help-about"))).clicked() {
            self.about.open = true;
        }
    }

    /// Export menu: the marked ranges and the Export window.
    fn export_menu(&self, ui: &mut egui::Ui, asked: &mut Asked) {
        let menu_ctx = ui.ctx().clone();
        let shortcut = |s: &egui::KeyboardShortcut| menu_ctx.format_shortcut(s);
        let position = self.video.as_ref().map(|v| v.position);
        let here = self.video.as_ref().and_then(|v| v.marks().meant_at(v.position));
        let ranges = self.video.as_ref().map_or(0, |v| v.marks().ranges().len());
        ui.add_enabled_ui(position.is_some(), |ui| {
            if ui.add(item(icons::BRACKETS_SQUARE, tr!("menu-export-mark-in")).shortcut_text("I")).clicked() {
                asked.marks = position.map(Change::MarkStart);
            }
            if ui.add(item(icons::BRACKETS_SQUARE, tr!("menu-export-mark-out")).shortcut_text("O")).clicked() {
                asked.marks = position.map(Change::MarkEnd);
            }
        });
        if ui.add_enabled(here.is_some(), item(icons::X, tr!("range-remove"))).clicked() {
            asked.marks = here.map(Change::Remove);
        }
        if ui.add_enabled(ranges > 1, item(icons::TRASH, tr!("range-remove-all"))).clicked() {
            asked.marks = Some(Change::Clear);
        }
        ui.separator();
        let export = item(icons::EXPORT, tr!("menu-export-video")).shortcut_text(shortcut(&EXPORT));
        if ui.add_enabled(position.is_some(), export).clicked() {
            asked.command = Some(Command::ExportVideo);
        }
        if ui.add(item(icons::STACK, tr!("menu-export-batch"))).clicked() {
            asked.command = Some(Command::ExportBatch);
        }
    }
}

fn file_menu(ui: &mut egui::Ui, asked: &mut Asked) {
    let menu_ctx = ui.ctx().clone();
    let shortcut = |s: &egui::KeyboardShortcut| menu_ctx.format_shortcut(s);
    if ui.add(item(icons::FILE_VIDEO, tr!("menu-file-open-video")).shortcut_text(shortcut(&OPEN_FILE))).clicked() {
        asked.command = Some(Command::OpenFile);
    }
    if ui.add(item(icons::FOLDER_OPEN, tr!("menu-file-open-folder")).shortcut_text(shortcut(&OPEN_FOLDER))).clicked() {
        asked.command = Some(Command::OpenFolder);
    }
    if ui.add(item(icons::DOWNLOAD_SIMPLE, tr!("menu-file-import")).shortcut_text(shortcut(&IMPORT))).clicked() {
        asked.command = Some(Command::Import);
    }
    ui.separator();
    if ui.add(item(icons::GEAR, tr!("menu-file-settings")).shortcut_text(shortcut(&SETTINGS))).clicked() {
        asked.command = Some(Command::Settings);
    }
    ui.separator();
    if ui.add(item(icons::SIGN_OUT, tr!("menu-file-quit")).shortcut_text(shortcut(&QUIT))).clicked() {
        asked.command = Some(Command::Quit);
    }
}
