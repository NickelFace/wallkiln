// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! assistants.rs — Settings, AI assistants: whether they may use WallKiln
//! (`wallkiln mcp`), from which folders they may take files, and the text that
//! connects one. What is changed here counts at once.

use super::*;
use std::sync::mpsc::{channel, Receiver};

#[derive(Default)]
pub struct Assistants {
    open: bool,
    on: bool,
    folders: Vec<PathBuf>,
    choosing: Option<Receiver<Result<String, ()>>>,
    said: String,
}

impl Assistants {
    /// Their dialog is open.
    pub fn asking(&self) -> bool {
        self.open
    }
}

/// The settings many clients read (`mcpServers` in a JSON file).
fn as_json(exe: &Path) -> String {
    let all = serde_json::json!({"mcpServers": {"wallkiln": {"command": exe.to_string_lossy(), "args": ["mcp"]}}});
    serde_json::to_string_pretty(&all).unwrap_or_default()
}

fn as_command(exe: &Path) -> String {
    format!("claude mcp add wallkiln -- \"{}\" mcp", exe.display())
}

impl Assistants {
    fn load(&mut self) {
        let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
        self.on = config.ai;
        self.folders = config.ai_folders;
    }

    fn save(&mut self) {
        let path = crate::config::Config::system_path();
        let saved = crate::config::Config::load(&path).and_then(|mut config| {
            config.ai = self.on;
            config.ai_folders = self.folders.clone();
            config.save(&path)
        });
        self.said = saved.err().map(|e| tf!("Not saved: {e}", e = format!("{e:#}"))).unwrap_or_default();
        // Show what is true, not what was wished.
        self.load();
    }
}

impl WallkilnApp {
    /// The row of Settings.
    pub(super) fn draw_assistants_row(&mut self, ui: &mut egui::Ui) {
        ui.label(t!("AI assistants:"));
        if ui.button(t!("Set up…")).on_hover_text(t!("Let Claude, ChatGPT and others choose and make wallpapers")).clicked() {
            self.assistants.load();
            self.assistants.said.clear();
            self.assistants.open = true;
            self.settings_open = false;
        }
        ui.end_row();
    }

    pub(super) fn draw_assistants(&mut self, ctx: &egui::Context) {
        let a = &mut self.assistants;
        // Settings opened again would lie over it.
        a.open &= !self.settings_open;
        if !a.open {
            return;
        }
        if let Some(answer) = a.choosing.as_ref().and_then(|r| r.try_recv().ok()) {
            a.choosing = None;
            let folder = answer.ok().filter(|p| !p.is_empty()).map(PathBuf::from);
            if let Some(folder) = folder.filter(|f| f.is_dir() && !a.folders.contains(f)) {
                a.folders.push(folder);
                a.save();
            }
        }
        if a.choosing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        let mut changed = false;
        let mut open = true;
        egui::Window::new(t!("AI assistants"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_max_width(520.0);
                changed |= ui.checkbox(&mut a.on, t!("Let AI assistants on this computer use WallKiln")).changed();
                ui.label(
                    "They can list, apply and stop wallpapers, change their settings, and make new ones. They cannot start wallpapers \
                     that are programs, give a page the internet, or remove or overwrite your wallpapers.",
                );
                ui.separator();
                ui.label(t!("Folders they may take files from, and export to:"));
                let mut remove = None;
                for (i, folder) in a.folders.iter().enumerate() {
                    ui.horizontal(|ui| {
                        if ui.button(t!("Remove")).on_hover_text(t!("The folder itself stays")).clicked() {
                            remove = Some(i);
                        }
                        ui.add(egui::Label::new(folder.to_string_lossy()).truncate());
                    });
                }
                if a.folders.is_empty() {
                    ui.label(RichText::new(t!("None: they can make wallpapers, but not from your files.")).weak());
                }
                if let Some(i) = remove {
                    a.folders.remove(i);
                    changed = true;
                }
                if ui.add_enabled(a.choosing.is_none(), egui::Button::new(t!("Add folder…"))).clicked() {
                    let (send, receive) = channel();
                    a.choosing = Some(receive);
                    std::thread::spawn(move || {
                        send.send(ask_path(t!("Folder for AI assistants"), Pick::Folder, &dirs::home_dir().unwrap_or_default()))
                    });
                }
                ui.separator();
                let exe = crate::desktop::executable();
                ui.label(t!("To connect an assistant that knows MCP, put this into its settings and start it again:"));
                let json = as_json(&exe);
                ui.add(egui::Label::new(RichText::new(&json).monospace().small()).wrap());
                ui.horizontal(|ui| {
                    if ui.button(t!("Copy")).clicked() {
                        ui.output_mut(|o| o.copied_text = json.clone());
                        a.said = t!("Copied.").into();
                    }
                    if ui.button(t!("Copy the command for Claude Code")).on_hover_text(as_command(&exe)).clicked() {
                        ui.output_mut(|o| o.copied_text = as_command(&exe));
                        a.said = t!("Copied.").into();
                    }
                    ui.label(&a.said);
                });
            });
        if changed {
            a.save();
        }
        a.open = open;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_text_to_connect_keeps_the_path_whole() {
        let exe = Path::new(r"C:\Users\Анна Б\WallKiln\wallkiln.exe");
        let all: serde_json::Value = serde_json::from_str(&as_json(exe)).unwrap();
        assert_eq!(all["mcpServers"]["wallkiln"]["command"], exe.to_string_lossy().as_ref());
        assert_eq!(as_command(exe), r#"claude mcp add wallkiln -- "C:\Users\Анна Б\WallKiln\wallkiln.exe" mcp"#);
    }
}
