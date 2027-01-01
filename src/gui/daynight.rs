// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! daynight.rs: Settings → Day and night.

use super::*;
use crate::daynight::{clock, place_of_time_zone, By, DayNight};

impl WallkilnApp {
    pub(super) fn has_night(&self) -> bool {
        self.state.settings.daynight.by != By::Off
    }

    /// Whether a wallpaper is in the playlist, and in the one for the night.
    pub(super) fn lists_of(&self, idx: usize) -> [bool; 2] {
        let path = &self.library[idx].path;
        [self.playlist.contains(path), self.night_playlist.contains(path)]
    }

    pub(super) fn draw_daynight_row(&mut self, ui: &mut egui::Ui) {
        ui.label(t!("Day and night:")).on_hover_text(t!(
            "The night gets a playlist of its own, and the wallpaper changes when the day or the night begins. Works while the tray icon runs"
        ));
        ui.vertical(|ui| {
            let it = &mut self.state.settings.daynight;
            // Asking the system takes a moment, so not for every picture.
            let (id, time_now) = (ui.id().with("daynight_now"), ui.input(|i| i.time));
            type Known = (f64, DayNight, Option<bool>, Option<[f64; 2]>);
            let known = ui.data(|d| d.get_temp::<Known>(id)).filter(|k| time_now - k.0 < 5.0 && k.1 == *it);
            let (_, _, night, city) = known.unwrap_or_else(|| {
                let known = (time_now, it.clone(), it.is_night(), place_of_time_zone());
                ui.data_mut(|d| d.insert_temp(id, known.clone()));
                known
            });
            let name = |by: By| match by {
                By::Off => t!("One playlist"),
                By::Clock => t!("By the times below"),
                By::Sun => t!("By sunrise and sunset"),
                By::Theme => t!("By the system's light or dark theme"),
            };
            egui::ComboBox::from_id_salt("daynight").selected_text(name(it.by)).width(230.0).show_ui(ui, |ui| {
                for by in [By::Off, By::Clock, By::Sun, By::Theme] {
                    ui.selectable_value(&mut it.by, by, name(by));
                }
            });
            match it.by {
                By::Clock => {
                    ui.horizontal(|ui| {
                        ui.label(t!("Day from"));
                        time(ui, &mut it.day);
                        ui.label(t!("Night from"));
                        time(ui, &mut it.night);
                    });
                }
                By::Sun => {
                    let mut place = it.place.or(city).unwrap_or_default();
                    let before = place;
                    ui.horizontal(|ui| {
                        ui.label(t!("Latitude"));
                        ui.add(egui::DragValue::new(&mut place[0]).range(-90.0..=90.0).speed(0.1).max_decimals(2));
                        ui.label(t!("Longitude"));
                        ui.add(egui::DragValue::new(&mut place[1]).range(-180.0..=180.0).speed(0.1).max_decimals(2));
                    });
                    if place != before {
                        it.place = Some(place);
                    }
                    ui.label(
                        RichText::new(match (it.place, city) {
                            (None, Some(_)) => t!("The city of your time zone. Nothing is asked from the internet."),
                            (None, None) => t!("Enter where you are. Until then the day is from 07:00 to 19:00."),
                            (Some(_), _) => t!("Less than 0 is south and west."),
                        })
                        .weak()
                        .size(11.0),
                    );
                }
                By::Off | By::Theme => {}
            }
            if it.by != By::Off {
                let now = match night {
                    Some(true) => t!("Now it is night."),
                    Some(false) => t!("Now it is day."),
                    None => t!("The system does not say whether it is dark."),
                };
                let counts = tf!("{day} for the day, {night} for the night", day = self.playlist.len(), night = self.night_playlist.len());
                ui.label(RichText::new(format!("{counts}. {now}")).weak());
                if self.night_playlist.is_empty() {
                    ui.label(RichText::new(t!("Right click a wallpaper and choose Add to night playlist.")).color(theme::FLAME).size(11.5));
                }
            }
        });
        ui.end_row();
    }
}

/// A time of the day, to drag or to type.
fn time(ui: &mut egui::Ui, minutes: &mut u32) {
    let field = egui::DragValue::new(minutes).range(0..=1439).speed(5.0);
    ui.add(field.custom_formatter(|m, _| clock::text(m as u32)).custom_parser(|t| clock::parse(t).map(f64::from)));
}
