// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! playback.rs — Settings → Playback, rules and shortcuts: what the wallpapers do under other windows and so on
//! (`playback.rs`), the rules for programs (`programs.rs`) and the keys (`hotkeys.rs`). Saved by its own button.

use super::*;
use crate::config::{Config, ProgramRule, When};
use crate::hotkeys::{Chord, Hotkey, ACTIONS};
use crate::playback::{Action, Busy, Playback};

/// What the window changes, as it was read when it opened.
struct Draft {
    playback: Playback,
    pause_on_battery: bool,
    pause_on_lock: bool,
    except: String,
    rules: Vec<ProgramRule>,
    keys: Vec<Hotkey>,
    playlists: Vec<String>,
}

#[derive(Default)]
pub(super) struct Window {
    draft: Option<Draft>,
}

fn action_name(action: Action) -> &'static str {
    match action {
        Action::Keep => t!("Keep playing"),
        Action::Mute => t!("Mute"),
        Action::Pause => t!("Pause"),
        Action::Stop => t!("Stop and free memory"),
    }
}

fn busy_name(busy: Busy) -> &'static str {
    match busy {
        Busy::Keep => t!("Keep playing"),
        Busy::Slow => t!("Slow down"),
        Busy::Still => t!("Slow down, then stand still"),
    }
}

const EVERY_ACTION: [Action; 4] = [Action::Keep, Action::Mute, Action::Pause, Action::Stop];

fn when_name(when: When) -> &'static str {
    match when {
        When::Running => t!("runs"),
        When::Focused => t!("is in front"),
        When::Maximized => t!("is maximized"),
        When::Fullscreen => t!("is full screen"),
    }
}

impl WallkilnApp {
    pub(super) fn draw_playback_row(&mut self, ui: &mut egui::Ui) {
        ui.label(t!("Playback:"));
        if ui.button(t!("Playback, rules and shortcuts…")).clicked() {
            self.open_playback();
        }
        ui.end_row();
    }

    pub(super) fn open_playback(&mut self) {
        let config = Config::load(&Config::system_path()).unwrap_or_default();
        self.running = crate::programs::running();
        self.playback_window.draft = Some(Draft {
            except: config.playback.audio_except.join(", "),
            playlists: std::iter::once(&config.playlist).chain(&config.playlists).map(|l| l.name.clone()).collect(),
            playback: config.playback,
            pause_on_battery: config.pause_on_battery,
            pause_on_lock: config.pause_on_lock,
            rules: config.programs,
            keys: config.hotkeys,
        });
    }

    pub(super) fn draw_playback_window(&mut self, ctx: &egui::Context) {
        let Some(mut draft) = self.playback_window.draft.take() else { return };
        let (mut open, mut save, mut cancel) = (true, false, false);
        let profiles: Vec<String> = self.state.profiles.keys().cloned().collect();
        egui::Window::new(t!("Playback, rules and shortcuts"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                // Save stays in sight in a small window, too.
                let most = (ctx.screen_rect().height() - 140.0).max(120.0);
                egui::ScrollArea::vertical().id_salt("playback_scroll").max_height(most).show(ui, |ui| {
                    draw_conditions(ui, &mut draft);
                    ui.separator();
                    draw_rules(ui, &mut draft, &self.running, &self.library, &profiles);
                    ui.separator();
                    draw_keys(ui, &mut draft, &self.library, &profiles);
                });
                ui.separator();
                ui.horizontal(|ui| {
                    save = ui.add(theme::primary(t!("Save"))).clicked();
                    cancel = ui.button(t!("Cancel")).clicked();
                });
            });
        if save {
            if let Err(e) = keep(draft) {
                self.status_msg = format!("{e:#}");
            }
        } else if open && !cancel {
            self.playback_window.draft = Some(draft);
        }
    }
}

fn keep(draft: Draft) -> anyhow::Result<()> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    let mut playback = draft.playback;
    playback.audio_except = draft.except.split(',').map(|p| p.trim().to_owned()).filter(|p| !p.is_empty()).collect();
    config.playback = playback;
    config.pause_on_battery = draft.pause_on_battery;
    config.pause_on_lock = draft.pause_on_lock;
    config.programs = draft.rules.into_iter().filter(|r| !r.program.trim().is_empty()).collect();
    config.hotkeys = draft.keys.into_iter().filter(|k| k.arguments().is_some()).collect();
    config.save(&path)?;
    crate::plasma::set_playback()
}

fn actions(ui: &mut egui::Ui, id: &str, action: &mut Action) {
    egui::ComboBox::from_id_salt(id).selected_text(action_name(*action)).width(190.0).show_ui(ui, |ui| {
        for a in EVERY_ACTION {
            ui.selectable_value(action, a, action_name(a));
        }
    });
}

fn draw_conditions(ui: &mut egui::Ui, draft: &mut Draft) {
    egui::Grid::new("playback_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
        let set = &mut draft.playback;
        ui.label(t!("When another window is in front:"));
        actions(ui, "on_focused", &mut set.focused);
        ui.end_row();
        ui.label(t!("When a window is maximized:"));
        actions(ui, "on_maximized", &mut set.maximized);
        ui.end_row();
        ui.label(t!("When a window is full screen:"));
        actions(ui, "on_fullscreen", &mut set.fullscreen);
        ui.end_row();
        ui.label(t!("A window counts for:"));
        ui.horizontal(|ui| {
            ui.selectable_value(&mut set.all_screens, false, t!("Its own screen"));
            ui.selectable_value(&mut set.all_screens, true, t!("Every screen"));
        });
        ui.end_row();
        ui.label(t!("On battery or saving power:"));
        ui.vertical(|ui| {
            let mut battery = set.on_battery(draft.pause_on_battery);
            let before = battery;
            let mut still = battery >= Action::Pause;
            if ui.checkbox(&mut still, t!("Stand still to save energy")).changed() {
                battery = if still { Action::Pause } else { Action::Keep };
            }
            actions(ui, "on_battery", &mut battery);
            if battery != before {
                set.battery = Some(battery);
                // An older version reads this one.
                draft.pause_on_battery = battery >= Action::Pause;
            }
            ui.add_enabled(still, egui::Checkbox::new(&mut set.tell_saving, t!("Tell me when they stop for it")));
        });
        ui.end_row();
        ui.label(t!("When the computer is busy:"));
        egui::ComboBox::from_id_salt("on_busy")
            .selected_text(busy_name(set.busy))
            .width(190.0)
            .show_ui(ui, |ui| {
                for busy in [Busy::Keep, Busy::Slow, Busy::Still] {
                    ui.selectable_value(&mut set.busy, busy, busy_name(busy));
                }
            })
            .response
            .on_hover_text(t!("Other programs come first: the wallpapers draw less often while they need the processor or the graphics card. Works while the tray icon runs"));
        ui.end_row();
        ui.label(t!("When the displays are off:"));
        actions(ui, "on_asleep", &mut set.asleep);
        ui.end_row();
        ui.label(t!("Pause when locked:"));
        ui.checkbox(&mut draft.pause_on_lock, "");
        ui.end_row();
        ui.label(t!("Other sounds:"));
        ui.checkbox(&mut set.mute_for_audio, t!("Silent while another program plays sound"));
        ui.end_row();
        if set.mute_for_audio {
            ui.label(t!("Except these programs:"));
            ui.add(egui::TextEdit::singleline(&mut draft.except).hint_text("firefox, discord").desired_width(260.0));
            ui.end_row();
        }
        ui.label(t!("Fade the sound:"));
        let mut seconds = set.fade_ms as f32 / 1000.0;
        if ui.add(egui::Slider::new(&mut seconds, 0.0..=3.0).step_by(0.1).suffix(" s")).changed() {
            set.fade_ms = (seconds * 1000.0).round() as u32;
        }
        ui.end_row();
    });
}

fn title_of(path: &Path, library: &[LibEntry]) -> String {
    let listed = library.iter().find(|e| e.path == path).map(|e| e.title.clone());
    listed.unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned())
}

/// What a rule does, in words.
fn does(rule: &ProgramRule, library: &[LibEntry]) -> String {
    if let Some(name) = &rule.profile {
        tf!("Profile: {name}", name = name)
    } else if let Some(name) = &rule.playlist {
        tf!("Playlist: {name}", name = crate::playlist::label(name))
    } else if let Some(wallpaper) = &rule.wallpaper {
        title_of(wallpaper, library)
    } else {
        action_name(rule.action).to_owned()
    }
}

fn draw_rules(ui: &mut egui::Ui, draft: &mut Draft, running: &[String], library: &[LibEntry], profiles: &[String]) {
    ui.label(RichText::new(t!("Rules for programs")).strong());
    ui.label(RichText::new(t!("The first rule that holds on a screen counts there. Works while the tray icon runs")).weak().size(11.5));
    let mut removed = None;
    for (i, rule) in draft.rules.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            let name = egui::TextEdit::singleline(&mut rule.program).hint_text(t!("Program")).desired_width(120.0);
            let name = ui.add(name);
            if running.contains(&rule.program) {
                name.on_hover_text(t!("Runs now"));
            }
            egui::ComboBox::from_id_salt(("rule_when", i)).selected_text(when_name(rule.when)).width(120.0).show_ui(ui, |ui| {
                for when in [When::Running, When::Focused, When::Maximized, When::Fullscreen] {
                    ui.selectable_value(&mut rule.when, when, when_name(when));
                }
            });
            egui::ComboBox::from_id_salt(("rule_does", i)).selected_text(does(rule, library)).width(190.0).truncate().show_ui(ui, |ui| {
                let (program, when) = (rule.program.clone(), rule.when);
                let plain = || ProgramRule { program: program.clone(), when, ..ProgramRule::default() };
                let mut choose = |ui: &mut egui::Ui, wanted: ProgramRule, name: String| {
                    if ui.selectable_label(*rule == wanted, name).clicked() {
                        *rule = wanted;
                    }
                };
                for action in EVERY_ACTION {
                    choose(ui, ProgramRule { action, ..plain() }, action_name(action).to_owned());
                }
                ui.separator();
                for name in &draft.playlists {
                    let wanted = ProgramRule { playlist: Some(name.clone()), ..plain() };
                    choose(ui, wanted, tf!("Playlist: {name}", name = crate::playlist::label(name)));
                }
                for name in profiles {
                    choose(ui, ProgramRule { profile: Some(name.clone()), ..plain() }, tf!("Profile: {name}", name = name));
                }
                ui.separator();
                for entry in library {
                    choose(ui, ProgramRule { wallpaper: Some(entry.path.clone()), ..plain() }, entry.title.clone());
                }
            });
            if ui.small_button("✖").on_hover_text(t!("Remove")).clicked() {
                removed = Some(i);
            }
        });
    }
    if let Some(i) = removed {
        draft.rules.remove(i);
    }
    ui.menu_button(t!("Add a program"), |ui| {
        egui::ScrollArea::vertical().id_salt("running_programs").max_height(240.0).show(ui, |ui| {
            if ui.button(t!("Type its name")).clicked() {
                draft.rules.push(ProgramRule::default());
                ui.close_menu();
            }
            ui.separator();
            for name in running {
                if ui.button(name).clicked() {
                    draft.rules.push(ProgramRule { program: name.clone(), ..ProgramRule::default() });
                    ui.close_menu();
                }
            }
        });
    });
}

fn draw_keys(ui: &mut egui::Ui, draft: &mut Draft, library: &[LibEntry], profiles: &[String]) {
    ui.label(RichText::new(t!("Keyboard shortcuts")).strong());
    let how = if cfg!(windows) {
        t!("These keys work in every program while the tray icon runs")
    } else {
        t!("These keys work in every program while the tray icon runs. Left empty, a key can be chosen in System Settings, Shortcuts, WallKiln")
    };
    ui.label(RichText::new(how).weak().size(11.5));
    let mut removed = None;
    for (i, key) in draft.keys.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt(("key_action", i)).selected_text(Hotkey::name_of(&key.action)).width(150.0).show_ui(ui, |ui| {
                for action in ACTIONS {
                    if ui.selectable_label(key.action == action, Hotkey::name_of(action)).clicked() && key.action != action {
                        key.action = action.to_owned();
                        key.target.clear();
                    }
                }
            });
            let targets: Vec<(String, String)> = match key.action.as_str() {
                "wallpaper" => library.iter().map(|e| (e.path.to_string_lossy().into_owned(), e.title.clone())).collect(),
                "playlist" => draft.playlists.iter().map(|n| (n.clone(), crate::playlist::label(n))).collect(),
                "profile" => profiles.iter().map(|n| (n.clone(), n.clone())).collect(),
                _ => Vec::new(),
            };
            if !targets.is_empty() {
                let chosen =
                    targets.iter().find(|(value, _)| *value == key.target).map_or_else(|| t!("Choose…").to_owned(), |t| t.1.clone());
                egui::ComboBox::from_id_salt(("key_target", i)).selected_text(chosen).width(150.0).truncate().show_ui(ui, |ui| {
                    for (value, name) in targets {
                        ui.selectable_value(&mut key.target, value, name);
                    }
                });
            }
            let wrong = !key.keys.is_empty() && Chord::read(&key.keys).is_none();
            let field = egui::TextEdit::singleline(&mut key.keys).hint_text("Ctrl+Alt+…").desired_width(110.0);
            let field = field.text_color_opt(wrong.then_some(theme::FLAME));
            let field = ui.add(field);
            if wrong {
                field.on_hover_text(t!("Not a key that can be taken"));
            }
            if let Some(command) = key.command() {
                if ui.small_button("⌘").on_hover_text(tf!("Copy the command that does the same: {command}", command = command)).clicked()
                {
                    ui.output_mut(|o| o.copied_text = command);
                }
            }
            if ui.small_button("✖").on_hover_text(t!("Remove")).clicked() {
                removed = Some(i);
            }
        });
    }
    if let Some(i) = removed {
        draft.keys.remove(i);
    }
    if ui.button(t!("Add a shortcut")).clicked() {
        draft.keys.push(Hotkey { action: ACTIONS[0].to_owned(), ..Hotkey::default() });
    }
}
