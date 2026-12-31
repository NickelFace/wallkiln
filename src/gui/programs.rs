// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! programs.rs — Settings → While a program runs.

use super::*;
use crate::config::ProgramRule;

impl WallkilnApp {
    pub(super) fn draw_programs_row(&mut self, ui: &mut egui::Ui) {
        ui.label(t!("While a program runs:")).on_hover_text(t!(
            "The wallpapers pause, or another one is shown until the program ends. The first program of the list that runs counts. Works while the tray icon runs"
        ));
        ui.vertical(|ui| {
            // A long list must not push Apply out of the window.
            egui::ScrollArea::vertical().id_salt("program_rules").max_height(84.0).auto_shrink([true, true]).show(ui, |ui| {
                let mut removed = None;
                for (i, rule) in self.state.settings.programs.iter_mut().enumerate() {
                    ui.horizontal(|ui| removed = removed.or(draw_rule(ui, i, rule, &self.running, &self.library)));
                }
                if let Some(i) = removed {
                    self.state.settings.programs.remove(i);
                }
            });
            ui.menu_button(t!("Add a program"), |ui| {
                egui::ScrollArea::vertical().id_salt("running_programs").max_height(240.0).show(ui, |ui| {
                    if ui.button(t!("Type its name")).clicked() {
                        self.state.settings.programs.push(ProgramRule::default());
                        ui.close_menu();
                    }
                    ui.separator();
                    for name in &self.running {
                        if ui.button(name).clicked() {
                            self.state.settings.programs.push(ProgramRule { program: name.clone(), wallpaper: None });
                            ui.close_menu();
                        }
                    }
                });
            });
        });
        ui.end_row();
    }
}

/// One rule. Returns its number when the user takes it out.
fn draw_rule(ui: &mut egui::Ui, i: usize, rule: &mut ProgramRule, running: &[String], library: &[LibEntry]) -> Option<usize> {
    let name = egui::TextEdit::singleline(&mut rule.program).hint_text(t!("Program")).desired_width(110.0);
    let name = ui.add(name);
    if running.contains(&rule.program) {
        name.on_hover_text(t!("Runs now"));
    }
    let title = |path: &Path| {
        let listed = library.iter().find(|e| e.path == path).map(|e| e.title.clone());
        listed.unwrap_or_else(|| path.file_name().unwrap_or_default().to_string_lossy().into_owned())
    };
    let chosen = rule.wallpaper.as_deref().map_or_else(|| t!("Pause").to_owned(), title);
    egui::ComboBox::from_id_salt(("program_rule", i)).selected_text(chosen).width(150.0).truncate().show_ui(ui, |ui| {
        ui.selectable_value(&mut rule.wallpaper, None, t!("Pause"));
        ui.separator();
        for entry in library {
            ui.selectable_value(&mut rule.wallpaper, Some(entry.path.clone()), &entry.title);
        }
    });
    ui.small_button("✖").on_hover_text(t!("Remove")).clicked().then_some(i)
}
