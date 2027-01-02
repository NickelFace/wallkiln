// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! playlists.rs — the window of the playlists and the schedule. What is changed in it is written at once.

use super::*;
use crate::config::{Config, Item, Playlist, Slot};
use crate::daynight::clock;

#[derive(Default)]
pub(super) struct Window {
    pub open: bool,
    /// The playlist shown, by its name; empty for the main one.
    list: String,
    /// The name typed for a new one.
    new_name: String,
}

const DAYS: [(&str, &str); 7] = [("mon", "Mo"), ("tue", "Tu"), ("wed", "We"), ("thu", "Th"), ("fri", "Fr"), ("sat", "Sa"), ("sun", "Su")];

fn every(minutes: u32, usual: &str) -> String {
    match minutes {
        0 => usual.to_owned(),
        m if m < 60 => tf!("every {n} min", n = m),
        m => tf!("every {n} h", n = m / 60),
    }
}

fn minutes_choice(ui: &mut egui::Ui, id: impl std::hash::Hash, minutes: &mut u32, never: &str) {
    egui::ComboBox::from_id_salt(id).selected_text(every(*minutes, never)).show_ui(ui, |ui| {
        for m in [0, 1, 5, 10, 15, 30, 60, 120, 360, 720, 1440] {
            ui.selectable_value(minutes, m, every(m, never));
        }
    });
}

impl WallkilnApp {
    /// The title the window has for a wallpaper.
    fn title_in_list(&self, path: &Path) -> String {
        self.library.iter().find(|e| e.path == path).map_or_else(|| title_of(path), |e| e.title.clone())
    }

    /// Read the lists of the settings file again, for the menu of the wallpapers.
    pub(super) fn read_lists(&mut self) {
        let config = Config::load(&Config::system_path()).unwrap_or_default();
        self.named_lists = config.playlists.into_iter().map(|l| (l.name, l.wallpapers)).collect();
        (self.playlist, self.night_playlist) = (config.playlist.wallpapers, config.playlist.night);
    }

    /// The named playlists and whether the wallpaper is in each.
    pub(super) fn named_of(&self, idx: usize) -> Vec<(String, bool)> {
        let path = &self.library[idx].path;
        self.named_lists.iter().map(|(name, list)| (name.clone(), list.contains(path))).collect()
    }

    pub(super) fn toggle_named(&mut self, named: usize, path: &Path) {
        let Some(name) = self.named_lists.get(named).map(|(name, _)| name.clone()) else { return };
        self.status_msg = match crate::playlist::toggle_in(&name, path) {
            Ok(true) => t!("In the playlist.").into(),
            Ok(false) => t!("Not in the playlist any more.").into(),
            Err(e) => tf!("Failed: {e}", e = format!("{e:#}")),
        };
        self.read_lists();
    }

    pub(super) fn draw_playlists(&mut self, ctx: &egui::Context) {
        if !self.lists_window.open {
            return;
        }
        let path = Config::system_path();
        // Read anew each time: the tray and the command line change it too.
        let Ok(mut config) = Config::load(&path) else { return };
        if config.list(&self.lists_window.list).is_none() {
            self.lists_window.list.clear();
        }
        let before = config.clone();
        let mut removed = None;
        let mut renamed = None;
        let mut use_on: Option<Option<u32>> = None;
        let mut open = true;
        egui::Window::new(t!("Playlists")).open(&mut open).collapsible(false).min_width(460.0).show(ctx, |ui| {
            let most = (ctx.screen_rect().height() - 120.0).max(120.0);
            egui::ScrollArea::vertical().id_salt("playlists_scroll").max_height(most).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let chosen = &mut self.lists_window.list;
                    egui::ComboBox::from_id_salt("which_list").selected_text(crate::playlist::label(chosen)).width(180.0).show_ui(
                        ui,
                        |ui| {
                            ui.selectable_value(chosen, String::new(), crate::playlist::label(""));
                            for list in &config.playlists {
                                ui.selectable_value(chosen, list.name.clone(), &list.name);
                            }
                        },
                    );
                    if !chosen.is_empty() && ui.button(t!("Delete")).clicked() {
                        removed = Some(chosen.clone());
                    }
                    let typed = &mut self.lists_window.new_name;
                    ui.add(egui::TextEdit::singleline(typed).hint_text(t!("Name of a playlist")).desired_width(170.0));
                    let name = typed.trim().to_owned();
                    let free = !name.is_empty() && config.list(&name).is_none();
                    let explained = t!("Give this playlist the name typed here");
                    if !chosen.is_empty() && ui.add_enabled(free, egui::Button::new(t!("Rename"))).on_hover_text(explained).clicked() {
                        renamed = Some((chosen.clone(), name.clone()));
                        typed.clear();
                    }
                    if ui.add_enabled(free, egui::Button::new(t!("New"))).clicked() {
                        config.playlists.push(Playlist { name: name.clone(), minutes: 30, ..Playlist::default() });
                        *chosen = name;
                        typed.clear();
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(t!("Show on:"));
                    if ui.button(t!("All screens")).clicked() {
                        use_on = Some(None);
                    }
                    let mut screens: Vec<u32> = self.places.iter().map(|p| crate::place::screen(p.index)).collect();
                    screens.dedup();
                    if screens.len() > 1 {
                        for n in screens {
                            let here = config.list_of_screen(n) == self.lists_window.list;
                            if ui.selectable_label(here, tf!("Display {n}", n = n + 1)).clicked() {
                                use_on = Some(Some(n));
                            }
                        }
                    }
                });
                let name = self.lists_window.list.clone();
                if let Some(list) = config.list_mut(&name) {
                    self.draw_one_list(ui, list);
                }
                ui.separator();
                self.draw_schedule(ui, &mut config);
            });
        });
        self.lists_window.open = open;
        if config.playlist != before.playlist || config.playlists != before.playlists || config.schedule != before.schedule {
            self.state.settings.playlist_minutes = config.playlist.minutes;
            self.state.settings.playlist_shuffle = config.playlist.shuffle;
            if let Err(e) = config.save(&path) {
                self.status_msg = tf!("Failed: {e}", e = format!("{e:#}"));
            }
            self.read_lists();
        }
        if let Some(name) = removed {
            config.remove_list(&name);
            if let Err(e) = config.save(&path) {
                self.status_msg = tf!("Failed: {e}", e = format!("{e:#}"));
            }
            self.read_lists();
        }
        if let Some((old, new)) = renamed {
            match crate::playlist::rename(&old, &new) {
                Ok(()) => self.lists_window.list = new,
                Err(e) => self.status_msg = tf!("Failed: {e}", e = format!("{e:#}")),
            }
            self.read_lists();
        }
        if let Some(screen) = use_on {
            crate::traymenu::open_list(self.lists_window.list.clone(), screen);
            if config.list(&self.lists_window.list).is_none_or(|l| l.of(l.at_night()).is_empty()) {
                self.status_msg = t!("This playlist is empty.").into();
            }
        }
    }

    fn draw_one_list(&mut self, ui: &mut egui::Ui, list: &mut Playlist) {
        ui.horizontal_wrapped(|ui| {
            ui.label(t!("Change the wallpaper:"));
            minutes_choice(ui, "list_minutes", &mut list.minutes, t!("Never"));
            ui.checkbox(&mut list.shuffle, t!("Shuffle"));
        });
        ui.checkbox(&mut list.from_first, t!("Always start with the first wallpaper"));
        ui.checkbox(&mut list.intro, t!("The first wallpaper is an introduction, shown once at the start"));
        ui.checkbox(&mut list.at_login, t!("Change the wallpaper at login")).on_hover_text(t!("Needs Start at login in the settings"));
        ui.checkbox(&mut list.video_end, t!("Change when a video has played to its end"));
        ui.add_space(4.0);

        let mut change = None;
        let last = list.wallpapers.len().saturating_sub(1);
        egui::Grid::new("list_items").num_columns(3).striped(true).show(ui, |ui| {
            for (i, wallpaper) in list.wallpapers.iter().enumerate() {
                let key = wallpaper.to_string_lossy().into_owned();
                ui.horizontal(|ui| {
                    if ui.add_enabled(i > 0, egui::Button::new("⬆")).clicked() {
                        change = Some((i, Some(i - 1)));
                    }
                    if ui.add_enabled(i < last, egui::Button::new("⬇")).clicked() {
                        change = Some((i, Some(i + 1)));
                    }
                    if ui.button("✖").on_hover_text(t!("Remove from playlist")).clicked() {
                        change = Some((i, None));
                    }
                });
                ui.add(egui::Label::new(self.title_in_list(wallpaper)).truncate()).on_hover_text(&key);
                ui.horizontal(|ui| {
                    let mut item = list.items.get(&key).cloned().unwrap_or_default();
                    let before = item.clone();
                    minutes_choice(ui, ("item_minutes", i), &mut item.minutes, t!("as the playlist"));
                    let mut keeps = !item.preset.is_empty();
                    let explained = t!("While this playlist shows it, the wallpaper has the settings it has now");
                    if ui.checkbox(&mut keeps, t!("Keep its settings")).on_hover_text(explained).changed() {
                        item.preset.clear();
                        if keeps {
                            let values = crate::we::Settings::of(wallpaper).1.values().clone();
                            item.preset = values.into_iter().filter(|(_, v)| !v.is_null()).collect();
                            if item.preset.is_empty() {
                                self.status_msg = t!("This wallpaper has no settings.").into();
                            }
                        }
                    }
                    if item != before {
                        if item == Item::default() {
                            list.items.remove(&key);
                        } else {
                            list.items.insert(key.clone(), item);
                        }
                    }
                });
                ui.end_row();
            }
        });
        match change {
            Some((from, Some(to))) => list.wallpapers.swap(from, to),
            Some((at, None)) => {
                let gone = list.wallpapers.remove(at);
                list.items.remove(gone.to_string_lossy().as_ref());
            }
            None => {}
        }
        let selected = self.selected.and_then(|i| self.library.get(i)).map(|e| (e.path.clone(), e.title.clone()));
        if let Some((path, title)) = selected.filter(|(path, _)| !list.wallpapers.contains(path)) {
            if ui.button(tf!("Add {title}", title = title)).clicked() {
                list.wallpapers.push(path);
            }
        }
        if list.wallpapers.is_empty() {
            ui.label(RichText::new(t!("Right click a wallpaper to add it to a playlist.")).weak());
        }
    }

    fn draw_schedule(&mut self, ui: &mut egui::Ui, config: &mut Config) {
        ui.label(RichText::new(t!("Schedule")).strong());
        ui.label(
            RichText::new(t!("A wallpaper or a playlist for some hours. The first line that fits counts; outside them all is as usual. Works while the tray icon runs"))
                .weak()
                .size(11.0),
        );
        let names: Vec<String> = std::iter::once(String::new()).chain(config.playlists.iter().map(|l| l.name.clone())).collect();
        let selected = self.selected.and_then(|i| self.library.get(i)).map(|e| (e.path.clone(), e.title.clone()));
        let mut gone = None;
        let mut screens: Vec<u32> = self.places.iter().map(|p| crate::place::screen(p.index)).collect();
        screens.dedup();
        let on = |screen: Option<u32>| screen.map_or_else(|| t!("All screens").to_owned(), |n| tf!("Display {n}", n = n + 1));
        for (i, slot) in config.schedule.iter_mut().enumerate() {
            ui.group(|ui| {
                ui.horizontal_wrapped(|ui| {
                    for (key, day) in DAYS {
                        let every = slot.days.is_empty();
                        let mut on = every || slot.days.iter().any(|d| d == key);
                        if ui.toggle_value(&mut on, crate::i18n::t(day)).changed() {
                            if every {
                                slot.days = DAYS.iter().map(|(k, _)| (*k).to_owned()).collect();
                            }
                            slot.days.retain(|d| d != key);
                            if on {
                                slot.days.push(key.to_owned());
                            }
                            // All of them, as well as none, is every day.
                            if slot.days.len() == DAYS.len() {
                                slot.days.clear();
                            }
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.label(t!("From"));
                    time(ui, &mut slot.from);
                    ui.label(t!("To"));
                    time(ui, &mut slot.to);
                    let shown = match &slot.wallpaper {
                        Some(wallpaper) => self.title_in_list(wallpaper),
                        None => crate::playlist::label(&slot.playlist),
                    };
                    egui::ComboBox::from_id_salt(("slot_target", i)).selected_text(shown).width(180.0).show_ui(ui, |ui| {
                        for name in &names {
                            let here = slot.wallpaper.is_none() && slot.playlist == *name;
                            if ui.selectable_label(here, crate::playlist::label(name)).clicked() {
                                (slot.playlist, slot.wallpaper) = (name.clone(), None);
                            }
                        }
                        if let Some((path, title)) = &selected {
                            if ui.selectable_label(slot.wallpaper.as_ref() == Some(path), title).clicked() {
                                (slot.playlist, slot.wallpaper) = (String::new(), Some(path.clone()));
                            }
                        }
                    });
                    // A line for a display that is not there now keeps its choice.
                    if screens.len() > 1 || slot.screen.is_some() {
                        egui::ComboBox::from_id_salt(("slot_screen", i)).selected_text(on(slot.screen)).show_ui(ui, |ui| {
                            for screen in std::iter::once(None).chain(screens.iter().copied().map(Some)) {
                                ui.selectable_value(&mut slot.screen, screen, on(screen));
                            }
                        });
                    }
                    if ui.button("✖").on_hover_text(t!("Remove")).clicked() {
                        gone = Some(i);
                    }
                });
            });
        }
        if let Some(i) = gone {
            config.schedule.remove(i);
        }
        if ui.button(t!("Add a time")).clicked() {
            config.schedule.push(Slot { from: 9 * 60, to: 17 * 60, ..Slot::default() });
        }
    }
}

/// A time of the day, to drag or to type.
fn time(ui: &mut egui::Ui, minutes: &mut u32) {
    let field = egui::DragValue::new(minutes).range(0..=1439).speed(5.0);
    ui.add(field.custom_formatter(|m, _| clock::text(m as u32)).custom_parser(|t| clock::parse(t).map(f64::from)));
}
