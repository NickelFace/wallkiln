// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! lights.rs: Settings → the lights of the keyboard, the sound wallpapers
//! react to, album covers, and what of Plasma follows the wallpaper; and the switch of one wallpaper for the lights.

use super::*;
use crate::config::Config;

/// The settings of these rows, kept in the settings file alone.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Extras {
    lights_screen: u32,
    lights_brightness: u32,
    lights_boost: bool,
    covers_online: bool,
    audio_device: String,
    audio_threshold: u32,
    accent_from_wallpaper: bool,
    lock_screen_from_wallpaper: bool,
}

impl Default for Extras {
    fn default() -> Self {
        Extras::of(&Config::default())
    }
}

impl Extras {
    pub(super) fn of(config: &Config) -> Extras {
        Extras {
            lights_screen: config.lights_screen,
            lights_brightness: config.lights_brightness,
            lights_boost: config.lights_boost,
            covers_online: config.covers_online,
            audio_device: config.audio_device.clone(),
            audio_threshold: config.audio_threshold,
            accent_from_wallpaper: config.accent_from_wallpaper,
            lock_screen_from_wallpaper: config.lock_screen_from_wallpaper,
        }
    }

    pub(super) fn put(&self, config: &mut Config) {
        config.lights_screen = self.lights_screen;
        config.lights_brightness = self.lights_brightness;
        config.lights_boost = self.lights_boost;
        config.covers_online = self.covers_online;
        config.audio_device = self.audio_device.clone();
        config.audio_threshold = self.audio_threshold;
        config.accent_from_wallpaper = self.accent_from_wallpaper;
        config.lock_screen_from_wallpaper = self.lock_screen_from_wallpaper;
    }

    /// Whether a switch of what follows the wallpaper was turned off since `config` was written.
    pub(super) fn lets_go(&self, config: &Config) -> bool {
        config.accent_from_wallpaper && !self.accent_from_wallpaper || config.lock_screen_from_wallpaper && !self.lock_screen_from_wallpaper
    }
}

/// What these rows choose from, read when Settings opens.
#[derive(Default)]
pub(super) struct Found {
    screens: Vec<u32>,
    devices: Vec<(String, String)>,
}

impl Found {
    pub(super) fn now() -> Found {
        Found { screens: crate::plasma::screens().iter().map(|s| s.index).collect(), devices: crate::audio::devices() }
    }
}

impl WallkilnApp {
    pub(super) fn draw_lights_rows(&mut self, ui: &mut egui::Ui) {
        ui.label(t!("Lights follow the wallpaper:")).on_hover_text(t!(
            "Videos, scenes and web wallpapers made for it colour the lights of the keyboard, the mouse and the case. Needs the OpenRGB program running with its SDK server on. A wallpaper can be kept from the lights with a right click"
        ));
        ui.checkbox(&mut self.state.settings.lights, "");
        ui.end_row();

        if self.state.settings.lights {
            let extras = &mut self.state.settings.extras;
            ui.label(t!("Colours of the lights from:"));
            let name = |n: u32| tf!("Display {n}", n = n + 1);
            egui::ComboBox::from_id_salt("lights_screen_cb").selected_text(name(extras.lights_screen)).show_ui(ui, |ui| {
                for &n in &self.found.screens {
                    ui.selectable_value(&mut extras.lights_screen, n, name(n));
                }
            });
            ui.end_row();

            ui.label(t!("Brightness of the lights:"));
            ui.add(egui::Slider::new(&mut extras.lights_brightness, 5..=100).suffix(" %"));
            ui.end_row();

            ui.label(t!("Stronger light colours:"));
            ui.checkbox(&mut extras.lights_boost, "");
            ui.end_row();
        }

        let extras = &mut self.state.settings.extras;
        ui.label(t!("Wallpapers listen to:"))
            .on_hover_text(t!("The sound that wallpapers with a spectrum react to: what goes to the speakers, or a microphone"));
        let devices = &self.found.devices;
        let shown = if extras.audio_device.is_empty() {
            t!("Default").to_owned()
        } else {
            devices.iter().find(|(n, _)| *n == extras.audio_device).map_or_else(|| extras.audio_device.clone(), |(_, d)| d.clone())
        };
        egui::ComboBox::from_id_salt("listen_cb").selected_text(shown).width(220.0).show_ui(ui, |ui| {
            ui.selectable_value(&mut extras.audio_device, String::new(), t!("Default"));
            for (name, description) in devices {
                ui.selectable_value(&mut extras.audio_device, name.clone(), description);
            }
        });
        ui.end_row();

        ui.label(t!("Noise threshold:")).on_hover_text(t!("Sound quieter than this does not move the wallpapers"));
        ui.add(egui::Slider::new(&mut extras.audio_threshold, 0..=60).suffix(" %"));
        ui.end_row();

        if cfg!(target_os = "linux") && crate::plasma::is_plasma() {
            ui.label(t!("Accent colour from the wallpaper:")).on_hover_text(t!(
                "The accent colour of Plasma follows the wallpaper of the first display. Turned off, the colour from before comes back. Works while the tray icon runs"
            ));
            ui.checkbox(&mut extras.accent_from_wallpaper, "");
            ui.end_row();

            ui.label(t!("Lock screen shows the wallpaper:")).on_hover_text(t!(
                "A still picture of the wallpaper of the first display. Turned off, the picture from before comes back. Works while the tray icon runs"
            ));
            ui.checkbox(&mut extras.lock_screen_from_wallpaper, "");
            ui.end_row();
        }

        // Windows hands the covers over itself.
        if cfg!(target_os = "linux") {
            ui.label(t!("Album covers from the internet:")).on_hover_text(t!(
                "Some players, such as Spotify, name the cover by a web address. WallKiln then fetches it, over https only"
            ));
            ui.checkbox(&mut extras.covers_online, "");
            ui.end_row();
        }
    }

    /// Switch the lights off for a wallpaper, or on again.
    pub(super) fn toggle_lights(&mut self, path: &std::path::Path) {
        let file = Config::system_path();
        let saved = Config::load(&file).and_then(|mut config| {
            let off = config.lights_off.iter().any(|p| p == path);
            config.lights_off.retain(|p| p != path);
            if !off {
                config.lights_off.push(path.to_path_buf());
            }
            config.save(&file).map(|()| off)
        });
        self.status_msg = match saved {
            Ok(true) => t!("This wallpaper colours the lights again.").into(),
            Ok(false) => t!("This wallpaper leaves the lights alone.").into(),
            Err(e) => tf!("Failed: {e}", e = format!("{e:#}")),
        };
    }

    /// For the menu of a wallpaper: whether it colours the lights; `None` while they are off.
    pub(super) fn lights_of(&self, idx: usize, ui: &egui::Ui) -> Option<bool> {
        // A site colours no lights.
        if !self.state.settings.lights || self.library[idx].online.is_some() {
            return None;
        }
        // Not read from the disk for every picture of the window.
        let (id, now) = (egui::Id::new("lights_off"), ui.input(|i| i.time));
        type Known = (f64, std::sync::Arc<Vec<PathBuf>>);
        let off = match ui.data(|d| d.get_temp::<Known>(id)).filter(|k| now - k.0 < 1.0) {
            Some((_, off)) => off,
            None => {
                let off = std::sync::Arc::new(Config::load(&Config::system_path()).unwrap_or_default().lights_off);
                ui.data_mut(|d| d.insert_temp(id, (now, off.clone())));
                off
            }
        };
        Some(!off.contains(&self.library[idx].path))
    }
}
