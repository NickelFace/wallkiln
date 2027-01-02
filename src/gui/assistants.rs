// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! assistants.rs — Settings, AI assistants: whether they may use WallKiln
//! (`wallkiln mcp`), from which folders they may take files, and the text that
//! connects one. What is changed here counts at once.

use super::*;
use crate::mcp::guests::{self, About, Key};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Assistants {
    open: bool,
    on: bool,
    folders: Vec<PathBuf>,
    keys: Vec<Key>,
    /// For whom the next key is, and the last one made, until the dialog is closed.
    new_name: String,
    client: Client,
    new_key: Option<String>,
    choosing: Option<Receiver<Result<String, ()>>>,
    said: String,
    /// Those connected now, and when that was looked up.
    guests: Vec<About>,
    looked: Option<Instant>,
}

impl Assistants {
    /// Their dialog is open.
    pub fn asking(&self) -> bool {
        self.open
    }
}

/// How long ago, in whole minutes, hours or days.
fn ago(seconds: u64) -> String {
    match seconds {
        0..60 => t!("just now").to_owned(),
        60..3600 => tf!("{n} min ago", n = seconds / 60),
        3600..86400 => tf!("{n} h ago", n = seconds / 3600),
        _ => tf!("{n} d ago", n = seconds / 86400),
    }
}

/// A dot, green while it is so, and words.
fn light(ui: &mut egui::Ui, on: bool, words: &str) -> egui::Response {
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), egui::Sense::hover());
        let colour = if on { Color32::from_rgb(0x4c, 0xb8, 0x6a) } else { ui.visuals().weak_text_color() };
        ui.painter().circle_filled(rect.center(), 4.0, colour);
        ui.label(words)
    })
    .inner
}

/// `name`, with a number if another key has it already.
fn own_name(keys: &[Key], name: &str) -> String {
    let free = |name: &String| !keys.iter().any(|k| k.name == *name);
    std::iter::once(name.to_owned()).chain((2..).map(|n| format!("{name} {n}"))).find(free).unwrap_or_default()
}

/// A line about those that came with one key.
fn said_of(name: &str, state: &str, here: &[&About]) -> String {
    let last = here.iter().filter_map(|g| g.last.as_ref().map(|(_, at)| *at)).max();
    let used = last.map(|at| tf!("last used {when}", when = ago(guests::now().saturating_sub(at))));
    [Some(format!("{name}: {state}")), used].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// What is known of each: what it calls itself, and what started it.
fn details(here: &[&About]) -> String {
    let one = |g: &&About| {
        let calls = format!("{} {}", g.name, g.version);
        let lines = [
            (t!("Calls itself:"), calls.trim()),
            (t!("Started by:"), g.program.as_str()),
            (t!("Last asked for:"), g.last.as_ref().map_or("", |l| l.0.as_str())),
        ];
        lines.iter().filter(|(_, what)| !what.is_empty()).map(|(how, what)| format!("{how} {what}")).collect::<Vec<_>>().join("\n")
    };
    here.iter().map(one).collect::<Vec<_>>().join("\n\n")
}

/// The settings many clients read (`mcpServers` in a JSON file).
fn as_json(exe: &Path, key: &str) -> String {
    let server = serde_json::json!({"command": exe.to_string_lossy(), "args": ["mcp"], "env": {(guests::KEY): key}});
    serde_json::to_string_pretty(&serde_json::json!({"mcpServers": {"wallkiln": server}})).unwrap_or_default()
}

/// Programs of assistants that have a command of their own to add a server.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Client {
    #[default]
    Claude,
    Codex,
    Gemini,
    /// Takes the settings as JSON, as most do.
    Other,
}

impl Client {
    const ALL: [Client; 4] = [Client::Claude, Client::Codex, Client::Gemini, Client::Other];

    fn name(self) -> &'static str {
        match self {
            Client::Claude => "Claude Code",
            Client::Codex => "Codex (OpenAI)",
            Client::Gemini => "Gemini CLI",
            Client::Other => t!("Another program"),
        }
    }

    /// For all folders of the user, not only the one it is run in.
    fn command(self, exe: &Path, key: &str) -> Option<String> {
        let (env, exe) = (format!("{}={key}", guests::KEY), exe.display());
        match self {
            Client::Claude => Some(format!("claude mcp add wallkiln --scope user --env {env} -- \"{exe}\" mcp")),
            Client::Codex => Some(format!("codex mcp add wallkiln --env {env} -- \"{exe}\" mcp")),
            Client::Gemini => Some(format!("gemini mcp add --scope user --env {env} wallkiln \"{exe}\" mcp")),
            Client::Other => None,
        }
    }
}

impl Assistants {
    /// Look who is connected, every two seconds while it is shown.
    fn look(&mut self, ctx: &egui::Context) {
        if self.looked.is_none_or(|t| t.elapsed() > Duration::from_secs(2)) {
            self.guests = guests::connected();
            self.load();
            self.looked = Some(Instant::now());
        }
        ctx.request_repaint_after(Duration::from_secs(2));
    }

    /// The keys, whether their assistants are connected, and who is there without one. True when one was revoked.
    fn draw_guests(&mut self, ui: &mut egui::Ui) -> bool {
        let mut revoked = None;
        for key in &self.keys {
            let here: Vec<&About> = self.guests.iter().filter(|g| key.fits(&g.key)).collect();
            let state = match here.len() {
                0 => t!("not connected").to_owned(),
                1 => t!("connected").to_owned(),
                n => tf!("connected {n} times", n = n),
            };
            let (words, more) = (said_of(&key.name, &state, &here), details(&here));
            ui.horizontal(|ui| {
                let line = light(ui, !here.is_empty() && self.on, &words);
                if !more.is_empty() {
                    line.on_hover_text(more);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t!("Revoke key")).on_hover_text(t!("This assistant gets nothing more, at once and for good")).clicked() {
                        revoked = Some(key.hash.clone());
                    }
                    if !here.is_empty() {
                        let again = t!("Its program may connect again. To keep it out, revoke its key");
                        if ui.button(t!("Disconnect")).on_hover_text(again).clicked() {
                            here.iter().for_each(|g| guests::disconnect(g.id));
                        }
                    }
                });
            });
        }
        for guest in self.guests.iter().filter(|g| !self.keys.iter().any(|k| k.fits(&g.key))) {
            let name = if guest.name.is_empty() { t!("An assistant") } else { &guest.name };
            ui.horizontal(|ui| {
                let words = tf!("{name}: no valid key, gets nothing", name = name);
                light(ui, false, &words).on_hover_text(details(&[guest]));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(t!("Disconnect")).clicked() {
                        guests::disconnect(guest.id);
                    }
                });
            });
        }
        if self.keys.is_empty() {
            ui.label(RichText::new(t!("No assistant has a key yet.")).weak());
        } else {
            ui.label(
                RichText::new(t!("An assistant connects when its program starts or first needs WallKiln, and leaves with it.")).weak(),
            );
        }
        let Some(hash) = revoked else { return false };
        self.guests.iter().filter(|g| g.key == hash).for_each(|g| guests::disconnect(g.id));
        self.keys.retain(|k| k.hash != hash);
        if self.new_key.as_ref().is_some_and(|key| guests::hash(key) == hash) {
            self.new_key = None;
        }
        true
    }

    /// Make a key for one more, and the text that connects it. True when there is a new key.
    fn draw_new_key(&mut self, ui: &mut egui::Ui) -> bool {
        let mut made = false;
        ui.horizontal(|ui| {
            ui.label(t!("Connect one more:"));
            egui::ComboBox::from_id_salt("assistant_client").selected_text(self.client.name()).width(130.0).show_ui(ui, |ui| {
                for client in Client::ALL {
                    ui.selectable_value(&mut self.client, client, client.name());
                }
            });
            let name = egui::TextEdit::singleline(&mut self.new_name).hint_text(self.client.name()).desired_width(140.0).char_limit(40);
            ui.add(name).on_hover_text(t!("Its name in this list"));
            if ui.button(t!("Make a key")).clicked() {
                let name = self.new_name.trim();
                let name = own_name(&self.keys, if name.is_empty() { self.client.name() } else { name });
                let (key, secret) = Key::new(&name);
                self.keys.push(key);
                self.new_key = Some(secret);
                self.new_name.clear();
                made = true;
            }
        });
        let Some(key) = &self.new_key else { return made };
        let exe = crate::desktop::executable();
        let command = self.client.command(&exe, key);
        ui.label(if command.is_some() {
            t!("The key is in this command and is shown only now. Run the command in a terminal and start the assistant again:")
        } else {
            t!("The key is in the text below and is shown only now. Put the text into the settings of this assistant and start it again:")
        });
        let text = command.unwrap_or_else(|| as_json(&exe, key));
        ui.add(egui::Label::new(RichText::new(&text).monospace().small()).wrap());
        if ui.button(t!("Copy")).clicked() {
            ui.output_mut(|o| o.copied_text = text);
            self.said = t!("Copied.").into();
        }
        made
    }

    fn load(&mut self) {
        let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
        self.on = config.ai;
        self.folders = config.ai_folders;
        self.keys = config.ai_keys;
    }

    fn save(&mut self) {
        let path = crate::config::Config::system_path();
        let saved = crate::config::Config::load(&path).and_then(|mut config| {
            config.ai = self.on;
            config.ai_folders = self.folders.clone();
            config.ai_keys = self.keys.clone();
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
        self.assistants.look(ui.ctx());
        ui.horizontal(|ui| {
            if ui.button(t!("Set up…")).on_hover_text(t!("Let Claude, ChatGPT and others choose and make wallpapers")).clicked() {
                self.assistants.load();
                self.assistants.said.clear();
                self.assistants.open = true;
                self.settings_open = false;
            }
            // One without a key gets nothing: it does not count.
            let keys = &self.assistants.keys;
            match self.assistants.guests.iter().filter(|g| keys.iter().any(|k| k.fits(&g.key))).count() {
                0 => light(ui, false, t!("Not connected")),
                n => light(ui, true, &tf!("Connected: {n}", n = n)),
            };
        });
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
        a.look(ctx);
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
                changed |= a.draw_guests(ui);
                changed |= a.draw_new_key(ui);
                ui.label(
                    RichText::new(t!(
                        "Several can be connected at once. Each works on designs of its own; on the same screen the last wallpaper stays."
                    ))
                    .weak(),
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
                ui.label(&a.said);
            });
        if changed {
            a.save();
        }
        a.open = open;
        if !open {
            a.new_key = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_keys_do_not_look_the_same() {
        let keys = [Key::of("Codex", "a"), Key::of("Codex 2", "b")];
        assert_eq!([own_name(&keys, "Codex"), own_name(&keys, "Cline")], ["Codex 3", "Cline"]);
    }

    #[test]
    fn the_text_to_connect_keeps_the_path_whole() {
        let exe = Path::new(r"C:\Users\Анна Б\WallKiln\wallkiln.exe");
        let all: serde_json::Value = serde_json::from_str(&as_json(exe, "wk-1")).unwrap();
        assert_eq!(all["mcpServers"]["wallkiln"]["command"], exe.to_string_lossy().as_ref());
        assert_eq!(all["mcpServers"]["wallkiln"]["env"]["WALLKILN_KEY"], "wk-1");
        let path = r#""C:\Users\Анна Б\WallKiln\wallkiln.exe" mcp"#;
        let of = |client: Client| client.command(exe, "wk-1").unwrap_or_default();
        assert_eq!(of(Client::Claude), format!("claude mcp add wallkiln --scope user --env WALLKILN_KEY=wk-1 -- {path}"));
        assert_eq!(of(Client::Codex), format!("codex mcp add wallkiln --env WALLKILN_KEY=wk-1 -- {path}"));
        assert_eq!(of(Client::Gemini), format!("gemini mcp add --scope user --env WALLKILN_KEY=wk-1 wallkiln {path}"));
        assert_eq!(of(Client::Other), "");
    }
}
