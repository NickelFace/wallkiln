// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Display" beside the library: how the selected wallpaper is shown (`crate::showing`).

use std::path::{Path, PathBuf};

use crate::i18n::setting;
use crate::showing::{Showing, ALIGNMENTS};
use eframe::egui::{self, RichText};

pub struct Section {
    /// The folder the user picked: its name keys the saved values.
    pub folder: PathBuf,
    kind: String,
    values: Showing,
}

/// What can be chosen for a kind of wallpaper (`library::project_kind`).
struct Offers {
    align: bool,
    volume: bool,
    rate: bool,
    frames: bool,
    parallax: bool,
    colours: bool,
}

fn offers(kind: &str) -> Option<Offers> {
    let o = |align, volume, rate, frames, parallax, colours| Some(Offers { align, volume, rate, frames, parallax, colours });
    match kind {
        "video" => o(true, true, true, false, false, true),
        "scene" => o(true, true, true, true, true, false),
        "web" => o(false, true, false, true, false, true),
        "image" => o(true, false, false, false, false, true),
        _ => None,
    }
}

impl Section {
    /// `None` for what cannot be shown at all.
    pub fn load(folder: &Path, kind: &str) -> Option<Section> {
        offers(kind)?;
        Some(Section { folder: folder.to_path_buf(), kind: kind.to_owned(), values: Showing::of(folder) })
    }

    /// `true` when something changed and was saved.
    pub fn draw(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let tall = (ui.available_height() * 0.65).max(160.0);
        egui::CollapsingHeader::new(t!("Display")).id_salt("display_section").show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("display_scroll").max_height(tall).show(ui, |ui| changed = self.rows(ui));
        });
        if changed {
            if let Err(e) = self.values.save(&self.folder) {
                log::warn!("the display settings cannot be saved: {e:#}");
            }
        }
        changed
    }

    fn rows(&mut self, ui: &mut egui::Ui) -> bool {
        let Some(can) = offers(&self.kind) else { return false };
        let v = &mut self.values;
        let mut changed = false;
        if can.align {
            ui.label(t!("Alignment"));
            let name = ALIGNMENTS.iter().find(|a| a.0 == v.align).map_or("", |a| a.1);
            egui::ComboBox::from_id_salt("align_cb").selected_text(crate::i18n::t(name)).show_ui(ui, |ui| {
                for (key, name) in ALIGNMENTS {
                    changed |= ui.selectable_value(&mut v.align, key.to_owned(), crate::i18n::t(name)).changed();
                }
            });
            changed |= slider(ui, t!("Shift right, %"), &mut v.x, -100.0..=100.0, 1.0);
            changed |= slider(ui, t!("Shift down, %"), &mut v.y, -100.0..=100.0, 1.0);
        }
        if can.volume {
            changed |= slider(ui, t!("Volume"), &mut v.volume, 0.0..=100.0, 1.0);
            ui.label(RichText::new(t!("Sound as a whole is turned on in Settings")).weak().small());
        }
        if can.rate {
            ui.label(t!("Playback speed"));
            let mut rate = v.rate;
            let response = ui.add(egui::Slider::new(&mut rate, 0.1..=4.0).logarithmic(true).suffix("×").max_decimals(2));
            if settled(&response) && (rate - v.rate).abs() > 1e-6 {
                v.rate = (rate * 100.0).round() / 100.0;
                changed = true;
            }
        }
        if can.frames {
            ui.label(t!("Frame limit (live scenes and pages)"));
            let mut fps = v.fps;
            let response = ui.add(frames(&mut fps));
            if settled(&response) && fps != v.fps {
                v.fps = if fps == 0 { 0 } else { fps.max(5) };
                changed = true;
            }
        }
        if can.parallax {
            changed |= ui.checkbox(&mut v.parallax, t!("Mouse parallax")).changed();
        }
        if can.colours {
            ui.add_space(4.0);
            changed |= slider(ui, setting("Brightness"), &mut v.brightness, 0.0..=100.0, 1.0);
            changed |= slider(ui, setting("Contrast"), &mut v.contrast, 0.0..=100.0, 1.0);
            changed |= slider(ui, setting("Saturation"), &mut v.saturation, 0.0..=100.0, 1.0);
            changed |= slider(ui, setting("Hue shift"), &mut v.hue, 0.0..=100.0, 1.0);
            ui.label(setting("Colour filter"));
            let name = crate::grade::FILTERS.iter().find(|f| f.key == v.filter).map_or("No filter", |f| f.name);
            egui::ComboBox::from_id_salt("display_filter_cb").selected_text(setting(name)).height(320.0).show_ui(ui, |ui| {
                changed |= ui.selectable_value(&mut v.filter, String::new(), setting("No filter")).changed();
                for f in &crate::grade::FILTERS {
                    changed |= ui.selectable_value(&mut v.filter, f.key.to_owned(), setting(f.name)).changed();
                }
            });
            if !v.filter.is_empty() {
                changed |= slider(ui, setting("Filter strength"), &mut v.strength, 0.0..=100.0, 1.0);
            }
        }
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            if ui.button(t!("Reset")).on_hover_text(t!("Back to the values for all wallpapers")).clicked() {
                Showing::forget(&self.folder);
                *v = Showing::of(&self.folder);
                changed = true;
            }
            let all = ui
                .button(t!("Use for all wallpapers"))
                .on_hover_text(t!("Alignment, volume, speed, frame limit and mouse parallax of every wallpaper that has none of its own"));
            if all.clicked() {
                match v.save_for_all() {
                    Ok(()) => changed = true,
                    Err(e) => log::warn!("the display settings cannot be saved: {e:#}"),
                }
            }
        });
        changed
    }
}

/// A drag that has ended, or a change made otherwise: the desktop is not told of every step of a drag.
fn settled(response: &egui::Response) -> bool {
    response.drag_stopped() || (response.changed() && !response.dragged())
}

fn slider(ui: &mut egui::Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, step: f64) -> bool {
    ui.label(label);
    // The value follows the drag; it counts when the drag ends.
    settled(&ui.add(egui::Slider::new(value, range).step_by(step)))
}

/// A number of frames a second; 0 is WallKiln's own.
pub fn frames(value: &mut u32) -> egui::DragValue<'_> {
    egui::DragValue::new(value).range(0..=240).speed(0.5).custom_formatter(|n, _| {
        if n < 1.0 {
            t!("As in Settings").to_owned()
        } else {
            tf!("{n} fps", n = n as u32)
        }
    })
}
