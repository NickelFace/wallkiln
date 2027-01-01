// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The settings of one wallpaper (`general.properties` of its project.json),
//! shown beside the library. Only values the user changed are saved, in
//! `we::user_file`; the rest keep following the wallpaper (and its preset).

use super::rich::{self, Line};
use crate::i18n::setting;
use eframe::egui::{self, Color32, RichText};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// One setting as project.json describes it.
struct Def {
    name: String,
    kind: String,
    /// The words of the label, for where no looks can be shown.
    label: String,
    /// The label with its lines, links and colours.
    lines: Vec<Line>,
    def: Value,
    /// Not the wallpaper's own (the colours of a scene): never inside a group.
    outside: bool,
}

/// Whether a property of this type holds a value; the others only arrange the panel.
fn is_setting(kind: &str) -> bool {
    !matches!(kind, "text" | "title" | "group" | "groupend" | "divider" | "image")
}

/// What is drawn in one place: a row, or a group with its rows.
#[derive(Debug, PartialEq)]
enum Block {
    One(usize),
    Group(usize, Vec<usize>),
}

/// A group holds what follows it, up to the next group or the end of the group.
fn blocks(defs: &[Def]) -> Vec<Block> {
    let mut all = Vec::new();
    let mut open = false;
    for (i, d) in defs.iter().enumerate() {
        match d.kind.as_str() {
            "group" => {
                all.push(Block::Group(i, Vec::new()));
                open = true;
            }
            "groupend" => open = false,
            _ => {
                open &= !d.outside;
                match all.last_mut() {
                    Some(Block::Group(_, items)) if open => items.push(i),
                    _ => all.push(Block::One(i)),
                }
            }
        }
    }
    all
}

/// What the panel asks the window to do.
pub enum Action {
    None,
    /// A value changed (and was saved).
    Changed,
    /// Render and show the wallpaper again with its values.
    Apply,
    /// Show the wallpaper again if it is on the desktop: its page must start over.
    #[cfg(windows)]
    Reload,
}

pub struct Panel {
    /// The folder the user picked: its name keys the saved values.
    pub folder: PathBuf,
    kind: String,
    defs: Vec<Def>,
    /// project.json's values, then the preset's.
    defaults: Map<String, Value>,
    /// What the wallpaper shows: the defaults, then the user's.
    values: Map<String, Value>,
    /// A scene must be rendered again to show changed values.
    pub stale: bool,
    /// For a web wallpaper on Windows: whether the user lets it use the internet.
    #[cfg(windows)]
    internet: Option<bool>,
    /// The setting a file dialog is open for, and where its answer comes from.
    asking: Option<(String, std::sync::mpsc::Receiver<Result<String, ()>>)>,
    /// What a shortcut can open besides files: (value, name), listed when first needed.
    openable: Vec<(String, String)>,
    /// The folder of the wallpaper itself: for a preset of the Workshop, that of the one it is made from.
    base: PathBuf,
    /// The pictures of the panel, read when first drawn; `None`: it cannot be shown.
    pictures: HashMap<String, Option<egui::TextureHandle>>,
    /// The address of a link that was clicked, until the user says whether to open it.
    link: Option<String>,
    /// The user's preset that was loaded or saved last.
    preset: Option<String>,
    /// The name being typed for a preset to save.
    naming: Option<String>,
}

impl Panel {
    /// `None` when the wallpaper has no settings to show.
    pub fn load(folder: &Path) -> Option<Panel> {
        let (base, preset) = crate::library::resolve_preset(folder);
        let project = crate::library::read_project(&base).ok()?;
        let kind = crate::library::project_kind(&project);
        let mut props = project["general"]["properties"].as_object().cloned().unwrap_or_default();
        // The colours of a scene can always be changed, below its own settings.
        let extra = if kind == "scene" { crate::grade::settings() } else { Vec::new() };
        let mut usual = Map::new();
        for (i, (name, mut p)) in extra.into_iter().enumerate().filter(|(_, (name, _))| !project["general"]["properties"][name].is_object())
        {
            p["order"] = (i64::MAX - 100 + i as i64).into();
            usual.insert(name.to_owned(), p["value"].clone());
            props.insert(name.to_owned(), p);
        }
        let words = localization(&project["general"]["localization"], crate::i18n::current());
        let mut defs: Vec<(i64, Def)> = props
            .iter()
            .filter(|(name, p)| *name != "schemecolor" || named_by_author(p))
            .map(|(name, p)| {
                let mut p = p.clone();
                localize(&mut p, &words);
                let def = def_of(name, p, usual.contains_key(name));
                (def.def["order"].as_i64().unwrap_or(i64::MAX), def)
            })
            .filter(|(_, d)| !(matches!(d.kind.as_str(), "text" | "title") && d.label.is_empty()))
            .filter(|(_, d)| !(d.kind == "image" && picture_of(&base, &d.def).is_none()))
            .collect();
        defs.sort_by_key(|(order, d)| (*order, d.name.clone()));
        let defs: Vec<Def> = defs.into_iter().map(|(_, d)| d).collect();
        #[cfg(windows)]
        let internet = (kind == "web" && crate::address::of(folder).is_none()).then(|| crate::win::internet_allowed(folder));
        #[cfg(not(windows))]
        let internet: Option<bool> = None;
        if defs.is_empty() && internet.is_none() {
            return None;
        }
        let mut defaults = crate::we::Settings::from_project(&project).values().clone();
        defaults.extend(usual);
        defaults.extend(preset);
        // Web pages read the values of earlier versions from here too.
        let legacy =
            dirs::config_dir().zip(folder.file_name()).map(|(c, n)| c.join("wallkiln/web").join(format!("{}.json", n.to_string_lossy())));
        let mut values = defaults.clone();
        for file in legacy.into_iter().chain(crate::we::user_file(folder)) {
            if let Some(saved) = std::fs::read_to_string(&file).ok().and_then(|t| serde_json::from_str::<Map<String, Value>>(&t).ok()) {
                values.extend(saved);
            }
        }
        // As the page gets them: "false" written as text is off, not on.
        for d in defs.iter().filter(|d| d.kind == "bool") {
            for set in [&mut defaults, &mut values] {
                if let Some(value) = set.get_mut(&d.name) {
                    *value = crate::we::switch(&serde_json::json!({"type": "bool"}), value.take());
                }
            }
        }
        Some(Panel {
            folder: folder.to_path_buf(),
            kind,
            defs,
            defaults,
            values,
            stale: false,
            #[cfg(windows)]
            internet,
            asking: None,
            openable: Vec::new(),
            base,
            pictures: HashMap::new(),
            link: None,
            preset: None,
            naming: None,
        })
    }

    pub fn is_scene(&self) -> bool {
        self.kind == "scene"
    }

    /// The values that differ from the wallpaper's own, written to the user's
    /// file (which goes away when nothing differs).
    fn save(&self) -> anyhow::Result<()> {
        let file = crate::we::user_file(&self.folder).ok_or_else(|| anyhow::anyhow!("no config directory"))?;
        let changed = self.changed_values();
        if changed.is_empty() {
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
        std::fs::write(&file, serde_json::to_string_pretty(&changed)?)?;
        Ok(())
    }

    /// The settings as an assistant reads them.
    pub fn describe(&self) -> Value {
        let one = |d: &Def| {
            let kind = match d.kind.as_str() {
                "textinput" => "text",
                "combo" => "choice",
                "scenetexture" => "file",
                k => k,
            };
            let mut said = serde_json::json!({"setting": d.name, "label": d.label, "kind": kind, "value": self.values.get(&d.name)});
            for key in ["min", "max", "step"] {
                if d.kind == "slider" && d.def[key].is_number() {
                    said[key] = d.def[key].clone();
                }
            }
            if d.kind == "combo" {
                said["one_of"] = options(d).into_iter().map(|(label, value)| serde_json::json!({"label": label, "value": value})).collect();
            }
            if d.kind == "usershortcut" {
                said["note"] = "only the user can change it, in the window".into();
            }
            said
        };
        self.defs.iter().filter(|d| is_setting(&d.kind)).map(one).collect()
    }

    /// Change one setting for an assistant, and save it. `file` gives a file
    /// back when it may be used. What a click opens stays the user's choice.
    pub fn set(&mut self, name: &str, value: &Value, file: impl Fn(&str) -> anyhow::Result<String>) -> anyhow::Result<()> {
        let names = || self.defs.iter().filter(|d| is_setting(&d.kind)).map(|d| d.name.as_str()).collect::<Vec<_>>().join(", ");
        let d = self.defs.iter().find(|d| d.name == name && is_setting(&d.kind));
        let d = d.ok_or_else(|| anyhow::anyhow!("there is no setting \"{name}\"; there are {}", names()))?;
        let value = match d.kind.as_str() {
            "bool" => value.as_bool().map(Value::Bool).ok_or_else(|| anyhow::anyhow!("{name} is true or false"))?,
            "slider" => {
                let (min, max) = (d.def["min"].as_f64().unwrap_or(0.0), d.def["max"].as_f64().unwrap_or(1.0));
                let fits = value.as_f64().is_some_and(|v| (min..=max).contains(&v));
                anyhow::ensure!(fits, "{name} is a number from {min} to {max}");
                value.clone()
            }
            "color" => {
                let parts = value.as_str().and_then(color).ok_or_else(|| anyhow::anyhow!("{name} is a colour like #ff8800"))?;
                Value::String(format!("{} {} {}", parts[0], parts[1], parts[2]))
            }
            "combo" => {
                let all = options(d);
                let found =
                    all.iter().find(|(_, v)| loose_eq(v, value)).or_else(|| all.iter().find(|(l, _)| Some(l.as_str()) == value.as_str()));
                let said = || all.iter().map(|(l, v)| format!("{v} ({l})")).collect::<Vec<_>>().join(", ");
                found.ok_or_else(|| anyhow::anyhow!("{name} is one of {}", said()))?.1.clone()
            }
            "textinput" => {
                let text = value.as_str().filter(|t| t.len() <= 4000);
                Value::String(text.ok_or_else(|| anyhow::anyhow!("{name} is a text of at most 4000 letters"))?.to_owned())
            }
            "file" | "scenetexture" => match value.as_str().ok_or_else(|| anyhow::anyhow!("{name} is the whole path of a file"))? {
                "" => Value::String(String::new()),
                path => Value::String(file(path)?),
            },
            "usershortcut" => anyhow::bail!("{name} says what a click opens: only the user can choose that, in the WallKiln window"),
            other => anyhow::bail!("a setting of the kind {other} cannot be changed yet"),
        };
        self.values.insert(name.to_owned(), value);
        self.save()
    }

    /// The value of a setting, as `wallkiln property get` prints it.
    pub fn value(&self, name: &str) -> Option<&Value> {
        self.defs.iter().find(|d| d.name == name && is_setting(&d.kind)).and_then(|_| self.values.get(name))
    }

    /// The kind of a setting: "bool", "slider", "color", "combo" and so on.
    pub fn kind_of(&self, name: &str) -> Option<&str> {
        self.defs.iter().find(|d| d.name == name && is_setting(&d.kind)).map(|d| d.kind.as_str())
    }

    /// Where the user's presets of this wallpaper are kept.
    fn presets_file(&self) -> Option<PathBuf> {
        let name = self.folder.file_name()?.to_string_lossy().into_owned();
        Some(dirs::config_dir()?.join("wallkiln/presets").join(format!("{name}.json")))
    }

    /// The user's presets of this wallpaper: names, and the values that differ from its own.
    fn presets(&self) -> BTreeMap<String, Map<String, Value>> {
        let text = self.presets_file().and_then(|f| std::fs::read_to_string(f).ok()).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn write_presets(&self, all: &BTreeMap<String, Map<String, Value>>) -> anyhow::Result<()> {
        let file = self.presets_file().ok_or_else(|| anyhow::anyhow!("no config directory"))?;
        if all.is_empty() {
            let _ = std::fs::remove_file(&file);
            return Ok(());
        }
        std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
        std::fs::write(&file, serde_json::to_string_pretty(all)?)?;
        Ok(())
    }

    /// Keep the present values under `name`, in place of a preset of that name.
    fn save_preset(&mut self, name: &str) -> anyhow::Result<()> {
        let name: String = name.trim().chars().take(100).collect();
        anyhow::ensure!(!name.is_empty(), "a preset needs a name");
        let mut all = self.presets();
        all.insert(name.clone(), self.changed_values());
        self.write_presets(&all)?;
        self.preset = Some(name);
        Ok(())
    }

    /// Give every setting the value the preset has: the wallpaper's own where it has none.
    fn load_preset(&mut self, name: &str) -> anyhow::Result<()> {
        let preset = self.presets().remove(name).ok_or_else(|| anyhow::anyhow!("there is no preset \"{name}\""))?;
        self.values = self.defaults.clone();
        self.values.extend(preset);
        self.preset = Some(name.to_owned());
        self.save()
    }

    fn delete_preset(&mut self, name: &str) -> anyhow::Result<()> {
        let mut all = self.presets();
        all.remove(name);
        self.preset = None;
        self.write_presets(&all)
    }

    fn changed_values(&self) -> Map<String, Value> {
        self.values.iter().filter(|(k, v)| self.defaults.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect()
    }

    /// Give a setting of the kind `directory` its folder (`wallkiln property set`).
    pub fn set_folder(&mut self, name: &str, folder: String) -> anyhow::Result<()> {
        anyhow::ensure!(self.kind_of(name) == Some("directory"), "{name} is no folder");
        self.values.insert(name.to_owned(), Value::String(folder));
        self.save()
    }

    fn reset(&mut self) {
        self.preset = None;
        self.values = self.defaults.clone();
        if let Some(file) = crate::we::user_file(&self.folder) {
            let _ = std::fs::remove_file(file);
        }
    }

    pub fn draw(&mut self, ui: &mut egui::Ui) -> Action {
        let mut action = Action::None;
        let mut changed = false;
        if let Some((name, answer)) = &self.asking {
            match answer.try_recv() {
                Ok(chosen) => {
                    // An empty answer means the user cancelled.
                    if let Some(path) = chosen.ok().filter(|p| !p.is_empty()) {
                        self.values.insert(name.clone(), Value::String(path));
                        changed = true;
                    }
                    self.asking = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.asking = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)),
            }
        }
        ui.horizontal(|ui| {
            ui.heading(t!("Wallpaper settings"));
        });
        ui.horizontal(|ui| {
            if ui.button(t!("Reset")).on_hover_text(t!("Back to the wallpaper's own values")).clicked() {
                self.reset();
                changed = true;
            }
            // On Windows the desktop follows the settings by itself.
            if self.is_scene() && !cfg!(windows) {
                let apply = ui.add_enabled(self.stale, super::theme::primary(t!("Apply to desktop")));
                if apply.on_hover_text(t!("A scene is rendered again with these values")).clicked() {
                    action = Action::Apply;
                    self.stale = false;
                }
            }
        });
        #[cfg(windows)]
        if let Some(on) = self.internet.as_mut() {
            let answer = ui.checkbox(on, t!("Let this page use the internet")).on_hover_text(
                "Off: the page sees only its own files, nothing leaves the computer. \
                 On: it may reach secure (https) sites, for weather, lyrics or news; \
                 those sites then see your address. Turn it on only for pages you trust.",
            );
            if answer.changed() {
                match crate::win::allow_internet(&self.folder, *on) {
                    Ok(()) => action = Action::Reload,
                    Err(e) => log::warn!("the choice cannot be saved: {e:#}"),
                }
            }
        }
        changed |= self.preset_row(ui);
        ui.separator();
        let defs = std::mem::take(&mut self.defs);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for block in blocks(&defs) {
                match block {
                    Block::One(i) => changed |= self.row(ui, &defs[i]),
                    Block::Group(head, items) => {
                        let d = &defs[head];
                        if !self.shows(d) {
                            continue;
                        }
                        let title = if rich::is_plain(&d.lines) { setting(&d.label).to_owned() } else { d.label.clone() };
                        egui::CollapsingHeader::new(RichText::new(title).strong())
                            .id_salt((&self.folder, &d.name))
                            .default_open(d.def["open"] == true)
                            .show(ui, |ui| {
                                for i in items {
                                    changed |= self.row(ui, &defs[i]);
                                }
                            });
                        ui.add_space(4.0);
                    }
                }
            }
        });
        self.defs = defs;
        self.ask_to_open(ui.ctx());
        if changed {
            if let Err(e) = self.save() {
                log::warn!("the settings cannot be saved: {e:#}");
            }
            self.stale = self.is_scene();
            if matches!(action, Action::None) {
                action = Action::Changed;
            }
        }
        action
    }

    /// Whether the condition of a property lets it be seen.
    fn shows(&self, d: &Def) -> bool {
        d.def["condition"].as_str().is_none_or(|c| condition_holds(c, &self.values))
    }

    /// The user's own presets: load one, keep the present values, delete. `true` when the values changed.
    fn preset_row(&mut self, ui: &mut egui::Ui) -> bool {
        let mut changed = false;
        let names: Vec<String> = self.presets().into_keys().collect();
        ui.horizontal_wrapped(|ui| {
            if !names.is_empty() {
                let shown = self.preset.clone().unwrap_or_else(|| t!("Presets").into());
                let mut chosen = None;
                egui::ComboBox::from_id_salt("user_presets").selected_text(shown).show_ui(ui, |ui| {
                    for name in &names {
                        if ui.selectable_label(self.preset.as_ref() == Some(name), name).clicked() {
                            chosen = Some(name.clone());
                        }
                    }
                });
                if let Some(name) = chosen {
                    match self.load_preset(&name) {
                        Ok(()) => changed = true,
                        Err(e) => log::warn!("the preset cannot be loaded: {e:#}"),
                    }
                }
            }
            if ui.button(t!("Save preset…")).on_hover_text(t!("Keep these values under a name of your own")).clicked() {
                self.naming = Some(self.preset.clone().unwrap_or_default());
            }
            if let Some(name) = self.preset.clone() {
                if ui.button(t!("Delete preset")).clicked() {
                    if let Err(e) = self.delete_preset(&name) {
                        log::warn!("the preset cannot be deleted: {e:#}");
                    }
                }
            }
        });
        if let Some(mut name) = self.naming.take() {
            let mut done = false;
            let mut left = false;
            ui.horizontal(|ui| {
                let edit = ui.add(egui::TextEdit::singleline(&mut name).hint_text(t!("Name of the preset")).desired_width(160.0));
                let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                done =
                    (ui.add_enabled(!name.trim().is_empty(), egui::Button::new(t!("Save"))).clicked() || enter) && !name.trim().is_empty();
                left = ui.button(t!("Cancel")).clicked();
            });
            if done {
                if let Err(e) = self.save_preset(&name) {
                    log::warn!("the preset cannot be saved: {e:#}");
                }
            } else if !left {
                self.naming = Some(name);
            }
        }
        changed
    }

    /// One property as the panel shows it; `true` when its value changed.
    fn row(&mut self, ui: &mut egui::Ui, d: &Def) -> bool {
        if !self.shows(d) {
            return false;
        }
        match d.kind.as_str() {
            "divider" => divider(ui, d),
            "image" => self.picture(ui, d),
            "usershortcut" | "scenetexture" | "file" | "directory" => {
                if d.kind == "usershortcut" && self.openable.is_empty() {
                    self.openable = openable();
                }
                let value = text(&self.values.get(&d.name).cloned().unwrap_or(Value::Null));
                let (new, browse) = draw_choice(ui, d, &value, &self.openable, &mut self.link);
                let mut changed = false;
                if let Some(v) = new {
                    self.values.insert(d.name.clone(), Value::String(v));
                    changed = true;
                }
                if browse && self.asking.is_none() {
                    self.asking = Some((d.name.clone(), ask(d)));
                }
                return changed;
            }
            _ => return draw_one(ui, d, &mut self.values, &mut self.link),
        }
        ui.add_space(4.0);
        false
    }

    /// A picture of the panel; a click opens its address, if it has one.
    fn picture(&mut self, ui: &mut egui::Ui, d: &Def) {
        let base = &self.base;
        let texture = self.pictures.entry(d.name.clone()).or_insert_with(|| {
            let file = picture_of(base, &d.def)?;
            let image = read_picture(&file)?;
            let size = [image.width() as usize, image.height() as usize];
            Some(ui.ctx().load_texture(
                format!("property:{}", file.display()),
                egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                egui::TextureOptions::LINEAR,
            ))
        });
        let Some(texture) = texture else { return };
        let size = texture.size_vec2();
        let wide = ui.available_width();
        let fit = d.def["alignment"].as_str() == Some("fit");
        let scale = if fit { wide / size.x.max(1.0) } else { (wide / size.x.max(1.0)).min(1.0) };
        let address = d.def["url"].as_str().and_then(rich::address);
        let image = egui::Image::new((texture.id(), size * scale));
        ui.vertical_centered(|ui| match address {
            Some(to) => {
                let answer = ui.add(image.sense(egui::Sense::click())).on_hover_cursor(egui::CursorIcon::PointingHand);
                if answer.on_hover_text(&to).clicked() {
                    self.link = Some(to);
                }
            }
            None => {
                ui.add(image);
            }
        });
    }

    /// The links of a wallpaper are its author's: the address is shown before it is opened.
    fn ask_to_open(&mut self, ctx: &egui::Context) {
        let Some(to) = self.link.clone() else { return };
        egui::Window::new(t!("Open this link?")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(
            ctx,
            |ui| {
                ui.set_max_width(420.0);
                ui.label(t!("The link comes from the wallpaper's author and opens in your browser:"));
                ui.add(egui::Label::new(RichText::new(&to).monospace()).wrap());
                ui.horizontal(|ui| {
                    if ui.button(t!("Open")).clicked() {
                        if let Err(e) = open_link(&to) {
                            log::warn!("the link cannot be opened: {e:#}");
                        }
                        self.link = None;
                    }
                    if ui.button(t!("Cancel")).clicked() {
                        self.link = None;
                    }
                });
            },
        );
    }
}

/// Give the browser an address that [`rich::address`] let through. `shortcut::open` is not for this: it would
/// take an address ending in `.desktop` for a program.
fn open_link(address: &str) -> anyhow::Result<()> {
    #[cfg(windows)]
    let mut command = std::process::Command::new("rundll32");
    #[cfg(windows)]
    command.arg("url.dll,FileProtocolHandler");
    #[cfg(not(windows))]
    let mut command = std::process::Command::new("xdg-open");
    let mut child = command.arg(address).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn()?;
    // Waited for, so that no dead process stays behind.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// A property as it is read: its type and the words of its label.
fn def_of(name: &str, mut p: Value, outside: bool) -> Def {
    let mut kind = p["type"].as_str().unwrap_or("").to_lowercase();
    // Old wallpapers write notes without a type; "alertbox" is a note in a box.
    if kind == "alertbox" {
        if p["alerttype"].is_null() {
            p["alerttype"] = p["style"].clone();
        }
        kind = "text".into();
    } else if kind.is_empty() {
        kind = "text".into();
    }
    let lines = match kind.as_str() {
        "divider" | "groupend" | "image" => Vec::new(),
        _ => named(p["text"].as_str().unwrap_or(name), name, &kind),
    };
    let label = rich::words(&lines);
    Def { name: name.to_owned(), kind, label, lines, def: p, outside }
}

/// The picture of an `image` property: a file in the `assets` folder of the wallpaper, and no other.
fn picture_of(base: &Path, def: &Value) -> Option<PathBuf> {
    let file = def["image"].as_str()?.replace('\\', "/");
    let known = Path::new(&file)
        .extension()
        .is_some_and(|e| ["png", "jpg", "jpeg", "gif", "webp", "bmp"].iter().any(|k| e.eq_ignore_ascii_case(k)));
    (known && file.starts_with("assets/")).then(|| crate::library::inside(base, &file)).flatten()
}

/// A picture no larger than the panel needs; of an animated GIF the first picture.
fn read_picture(file: &Path) -> Option<image::RgbaImage> {
    let mut reader = image::ImageReader::open(file).and_then(|r| r.with_guessed_format()).ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = if picture.width().max(picture.height()) > 1024 { picture.thumbnail(1024, 1024) } else { picture };
    Some(picture.to_rgba8())
}

/// A line between parts of the panel, in the colour its author gave it.
fn divider(ui: &mut egui::Ui, d: &Def) {
    let colour = d.def["color"].as_str().and_then(color);
    match colour {
        Some([r, g, b]) => {
            let (place, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 6.0), egui::Sense::hover());
            let colour = Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8);
            ui.painter().hline(place.x_range(), place.center().y, egui::Stroke::new(1.0_f32, colour));
        }
        None => {
            ui.separator();
        }
    }
}

/// The label of a setting, above or beside what it names.
fn caption(ui: &mut egui::Ui, d: &Def, link: &mut Option<String>) {
    if rich::is_plain(&d.lines) {
        ui.label(setting(&d.label));
    } else if let Some(to) = rich::show(ui, &d.lines, false) {
        *link = Some(to);
    }
}

/// A note of the author: weak text, or a box in the colour of its kind.
fn note(ui: &mut egui::Ui, d: &Def, link: &mut Option<String>) {
    let colour = match d.def["alerttype"].as_str() {
        Some("success") => Some(Color32::from_rgb(0x5c, 0xb8, 0x5c)),
        Some("info") => Some(Color32::from_rgb(0x5b, 0xc0, 0xde)),
        Some("warning") => Some(Color32::from_rgb(0xf0, 0xad, 0x4e)),
        Some("danger") => Some(Color32::from_rgb(0xd9, 0x53, 0x4f)),
        _ => None,
    };
    let mut words = |ui: &mut egui::Ui, weak: bool| {
        if rich::is_plain(&d.lines) {
            let text = RichText::new(setting(&d.label));
            ui.label(if weak { text.weak() } else { text });
        } else if let Some(to) = rich::show(ui, &d.lines, weak) {
            *link = Some(to);
        }
    };
    match colour {
        Some(colour) => {
            let frame = egui::Frame::none().fill(colour.gamma_multiply(0.18)).stroke(egui::Stroke::new(1.0_f32, colour));
            frame.rounding(4.0).inner_margin(6.0).show(ui, |ui| {
                ui.set_width(ui.available_width() - 6.0);
                words(ui, false);
            });
        }
        None => words(ui, true),
    }
}

/// What a shortcut can open besides a file: buttons of the media player and
/// the installed programs.
fn openable() -> Vec<(String, String)> {
    let media = crate::shortcut::MEDIA.iter().map(|m| (m.0.to_owned(), m.1.to_owned()));
    let programs = crate::shortcut::programs().into_iter().map(|p| (p.file.to_string_lossy().into_owned(), p.name));
    media.chain(programs).collect()
}

/// Ask for a file without stopping the window.
fn ask(d: &Def) -> std::sync::mpsc::Receiver<Result<String, ()>> {
    let (send, answer) = std::sync::mpsc::channel();
    let (title, pick) = if d.kind == "directory" {
        (t!("Choose a folder"), super::Pick::Folder)
    } else if d.kind == "scenetexture" {
        (t!("Choose a picture or video"), super::Pick::OpenTexture)
    } else if d.kind == "usershortcut" || d.def["fileType"].as_str().is_some_and(|t| t != "image") {
        (t!("Choose a file"), super::Pick::OpenFile)
    } else {
        (t!("Choose a picture"), super::Pick::OpenPicture)
    };
    let start = dirs::home_dir().unwrap_or_default();
    std::thread::spawn(move || send.send(super::ask_path(title, pick, &start)));
    answer
}

/// A setting whose value is a file or something to open: the new value, and
/// whether to ask for a file.
fn draw_choice(
    ui: &mut egui::Ui,
    d: &Def,
    value: &str,
    openable: &[(String, String)],
    link: &mut Option<String>,
) -> (Option<String>, bool) {
    let (mut new, mut browse) = (None, false);
    if d.label.is_empty() {
        ui.label(setting(&d.name));
    } else {
        caption(ui, d, link);
    }
    let name = openable.iter().find(|(v, _)| v == value).map(|(_, n)| n.clone());
    let name =
        name.or_else(|| Path::new(value).file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_else(|| t!("Nothing").into());
    ui.horizontal(|ui| {
        if d.kind == "usershortcut" {
            egui::ComboBox::from_id_salt(&d.name).selected_text(name).show_ui(ui, |ui| {
                if ui.selectable_label(value.is_empty(), t!("Nothing")).clicked() {
                    new = Some(String::new());
                }
                for (v, n) in openable {
                    if ui.selectable_label(v == value, n).clicked() {
                        new = Some(v.clone());
                    }
                }
            });
        } else {
            ui.label(RichText::new(name).weak()).on_hover_text(value);
            if !value.is_empty() && ui.button(t!("Remove")).clicked() {
                new = Some(String::new());
            }
        }
        browse = ui.button(if d.kind == "directory" { t!("Choose folder") } else { t!("Choose file") }).clicked();
    });
    ui.add_space(4.0);
    (new, browse)
}

/// One row; `true` when its value changed.
fn draw_one(ui: &mut egui::Ui, d: &Def, values: &mut Map<String, Value>, link: &mut Option<String>) -> bool {
    let value = values.get(&d.name).cloned().unwrap_or(Value::Null);
    let mut new = None;
    match d.kind.as_str() {
        "text" => note(ui, d, link),
        "title" => {
            ui.add_space(4.0);
            if rich::is_plain(&d.lines) {
                ui.label(RichText::new(setting(&d.label)).strong().size(15.0));
            } else {
                caption(ui, d, link);
            }
        }
        "bool" => {
            let mut on = truthy(&value);
            let ticked = if rich::is_plain(&d.lines) {
                ui.checkbox(&mut on, setting(&d.label)).changed()
            } else {
                // A link of the label is not a click on the box.
                ui.horizontal_top(|ui| {
                    let ticked = ui.checkbox(&mut on, "").changed();
                    ui.vertical(|ui| caption(ui, d, link));
                    ticked
                })
                .inner
            };
            if ticked {
                new = Some(Value::Bool(on));
            }
        }
        "slider" => {
            caption(ui, d, link);
            let (min, max) = (d.def["min"].as_f64().unwrap_or(0.0), d.def["max"].as_f64().unwrap_or(1.0));
            let old = number(&value).unwrap_or(min);
            let mut v = old;
            // A value the wallpaper gives outside the range is kept as it is.
            let mut slider = egui::Slider::new(&mut v, min..=max).clamping(egui::SliderClamping::Never);
            if let Some(step) = d.def["step"].as_f64().filter(|s| *s > 0.0) {
                slider = slider.step_by(step);
            }
            let whole = d.def["fraction"] != true && d.def["step"].as_f64().is_none_or(|s| s.fract() == 0.0);
            if whole {
                slider = slider.integer();
            }
            let response = ui.add(slider);
            // Only what the user did counts: drawing alone may snap the value.
            if response.changed() && (response.dragged() || response.drag_stopped() || response.clicked() || response.has_focus()) {
                let digits = d.def["precision"].as_i64().unwrap_or(if whole { 0 } else { 3 }).clamp(0, 6) as i32;
                let k = 10f64.powi(digits);
                let v = (v * k).round() / k;
                if (v - old).abs() > 1e-9 {
                    new = Some(serde_json::json!(v));
                }
            }
        }
        "color" => {
            ui.horizontal(|ui| {
                let c = crate::we::numbers(&value);
                let mut rgb = [c.first().copied().unwrap_or(1.0), c.get(1).copied().unwrap_or(1.0), c.get(2).copied().unwrap_or(1.0)];
                if ui.color_edit_button_rgb(&mut rgb).changed() {
                    new = Some(Value::String(format!("{} {} {}", rgb[0], rgb[1], rgb[2])));
                }
                ui.vertical(|ui| caption(ui, d, link));
            });
        }
        "combo" => {
            caption(ui, d, link);
            let options = options(d);
            let shown = options.iter().find(|(_, v)| loose_eq(v, &value)).map_or_else(|| text(&value), |(l, _)| setting(l).to_owned());
            egui::ComboBox::from_id_salt(&d.name).selected_text(shown).show_ui(ui, |ui| {
                for (l, v) in &options {
                    if ui.selectable_label(loose_eq(v, &value), setting(l)).clicked() {
                        new = Some(v.clone());
                    }
                }
            });
        }
        "textinput" => {
            caption(ui, d, link);
            let mut t = text(&value);
            if ui.text_edit_singleline(&mut t).lost_focus() && t != text(&value) {
                new = Some(Value::String(t));
            }
        }
        other => {
            ui.add_enabled(false, egui::Label::new(tf!("{label} ({other}: not supported here)", label = setting(&d.label), other = other)))
                .on_disabled_hover_text(t!("WallKiln cannot change this kind of setting yet"));
        }
    }
    ui.add_space(4.0);
    match new {
        Some(v) => {
            values.insert(d.name.clone(), v);
            true
        }
        None => false,
    }
}

/// What a setting of the kind `combo` can be: labels and values.
fn options(d: &Def) -> Vec<(String, Value)> {
    let all = d.def["options"].as_array().into_iter().flatten();
    all.map(|o| {
        let raw = o["label"].as_str().unwrap_or("");
        // A choice of language is written in that language, Chinese too.
        let of_language = crate::i18n::LANGUAGES.iter().any(|(_, name)| *name == raw);
        let shown = if of_language { raw.to_owned() } else { rich::words(&named(raw, &text(&o["value"]), "combo")) };
        (shown, o["value"].clone())
    })
    .collect()
}

/// `#ff8800`, or three numbers from 0 to 1.
fn color(text: &str) -> Option<[f32; 3]> {
    if let Some(hex) = text.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii()) {
        let part = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok().map(|v| v as f32 / 255.0);
        return Some([part(0)?, part(2)?, part(4)?]);
    }
    let parts: Vec<f32> = text.split_whitespace().map(|p| p.parse().ok().filter(|v| (0.0..=1.0).contains(v))).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// The words a wallpaper brings for its settings (`general.localization` of
/// project.json: language → key → text) in the language `code`: that
/// language, else another of the same tongue, else American English, which
/// Wallpaper Engine asks every translated wallpaper to have.
fn localization(all: &Value, code: &str) -> Map<String, Value> {
    let Some(all) = all.as_object() else { return Map::new() };
    let code = code.to_lowercase();
    let tongue = code.split('-').next().unwrap_or("en");
    let of = |wanted: &dyn Fn(&str) -> bool| all.iter().find(|(k, _)| wanted(&k.to_lowercase())).and_then(|(_, v)| v.as_object());
    let found = of(&|k| k == code)
        .or_else(|| of(&|k| k == "zh-chs" && tongue == "zh"))
        .or_else(|| of(&|k| k.split('-').next() == Some(tongue)))
        .or_else(|| of(&|k| k == "en-us"));
    found.cloned().unwrap_or_default()
}

/// Put the wallpaper's own words in place of the keys in a setting's text and choices.
fn localize(property: &mut Value, words: &Map<String, Value>) {
    if words.is_empty() {
        return;
    }
    let say = |text: &mut Value| {
        if let Some(there) = text.as_str().and_then(|key| words.get(key)).filter(|w| w.is_string()) {
            *text = there.clone();
        }
    };
    if let Some(text) = property.get_mut("text") {
        say(text);
    }
    for option in property.get_mut("options").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(label) = option.get_mut("label") {
            say(label);
        }
    }
}

/// The label of a property: its lines, without Chinese, else the name of the
/// setting as words. A heading or note only in Chinese is left out (empty).
fn named(raw: &str, name: &str, kind: &str) -> Vec<Line> {
    let plain = |text: String| if text.is_empty() { Vec::new() } else { vec![vec![rich::Span { text, ..Default::default() }]] };
    let lines = rich::parse(raw);
    let chinese = super::words::has_chinese(raw);
    let lines = if chinese { rich::without_chinese(lines) } else { lines };
    if lines.is_empty() && chinese && !matches!(kind, "text" | "title") {
        return plain(super::words::readable(name));
    }
    match key_words(&rich::words(&lines)) {
        Some(words) => plain(words),
        None => lines,
    }
}

/// Every wallpaper has a scheme colour, which Wallpaper Engine uses for its own
/// window. The ones that draw with it give it a name, such as "Bar color".
fn named_by_author(scheme_color: &Value) -> bool {
    scheme_color["text"].as_str().is_some_and(|t| !t.trim().is_empty() && t != "ui_browse_properties_scheme_color")
}

/// Wallpaper Engine's own text keys made readable
/// (`ui_editor_properties_use_24h_format` → "Use 24h format").
fn key_words(out: &str) -> Option<String> {
    if !out.starts_with("ui_") || out.contains(' ') {
        return None;
    }
    let words =
        out.trim_start_matches("ui_").split('_').skip_while(|w| ["editor", "browse", "properties", "scene", "options", "user"].contains(w));
    let words: Vec<&str> = words.collect();
    let mut s = words.join(" ");
    if let Some(first) = s.get(0..1) {
        s = first.to_uppercase() + &s[1..];
    }
    Some(s)
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        Value::Bool(b) => Some(*b as u8 as f64),
        _ => None,
    }
}

fn text(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// JavaScript's truth of a value.
fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|n| n != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Null => false,
        _ => true,
    }
}

/// JavaScript's `==` for the values settings hold: "1" == 1, true == 1.
fn loose_eq(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::String(x), Value::String(y)) => x == y,
        _ => match (number(a), number(b)) {
            (Some(x), Some(y)) => x == y,
            _ => a == b,
        },
    }
}

/// Whether a setting is shown: its condition, a small part of JavaScript as
/// Wallpaper Engine uses it (`a.value`, `!a.value`, `a.value == 1`, `!=`,
/// `<`, `>`, `&&`, `||`, `[1, 2].includes(a.value)`). One it cannot read is
/// taken as true, so nothing is hidden by mistake.
pub fn condition_holds(condition: &str, values: &Map<String, Value>) -> bool {
    if condition.contains('(') && !condition.contains(".includes(") {
        return true;
    }
    condition.split("||").any(|any| any.split("&&").all(|term| term_holds(term.trim(), values).unwrap_or(true)))
}

fn term_holds(term: &str, values: &Map<String, Value>) -> Option<bool> {
    if let Some(rest) = term.strip_prefix('!').filter(|r| !r.starts_with('=')) {
        return term_holds(rest.trim(), values).map(|b| !b);
    }
    if let Some((list, arg)) = term.split_once(".includes(") {
        let list: Vec<Value> = serde_json::from_str(list.trim()).ok()?;
        let v = operand(arg.trim().trim_end_matches(')'), values)?;
        return Some(list.iter().any(|x| loose_eq(x, &v)));
    }
    for op in ["===", "!==", "==", "!=", ">=", "<=", ">", "<"] {
        if let Some((l, r)) = term.split_once(op) {
            let (l, r) = (operand(l.trim(), values)?, operand(r.trim(), values)?);
            let order = || number(&l).zip(number(&r));
            return Some(match op {
                "==" | "===" => loose_eq(&l, &r),
                "!=" | "!==" => !loose_eq(&l, &r),
                ">=" => order().is_some_and(|(a, b)| a >= b),
                "<=" => order().is_some_and(|(a, b)| a <= b),
                ">" => order().is_some_and(|(a, b)| a > b),
                _ => order().is_some_and(|(a, b)| a < b),
            });
        }
    }
    operand(term, values).map(|v| truthy(&v))
}

/// `name.value`, or a literal (number, true, false, quoted text).
fn operand(s: &str, values: &Map<String, Value>) -> Option<Value> {
    if let Some(name) = s.strip_suffix(".value") {
        return Some(values.get(name).cloned().unwrap_or(Value::Null));
    }
    let s = s.replace('\'', "\"");
    serde_json::from_str(&s).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_of_language_keeps_its_chinese() {
        let def = serde_json::json!({"options": [{"label": "中文 (简体)", "value": "zh"}, {"label": "Bar 颜色", "value": "bar"}]});
        let d = Def { name: "language".into(), kind: "combo".into(), label: "Language".into(), lines: Vec::new(), def, outside: false };
        let shown: Vec<String> = options(&d).into_iter().map(|(label, _)| label).collect();
        assert_eq!(shown, ["中文 (简体)", "Bar"]);
    }

    #[test]
    fn an_assistant_changes_only_what_it_may() {
        let defs = serde_json::json!([
            {"name": "on", "type": "bool"}, {"name": "speed", "type": "slider", "min": 0, "max": 10}, {"name": "tint", "type": "color"},
            {"name": "look", "type": "combo", "options": [{"label": "Day", "value": "1"}, {"label": "Night", "value": "2"}]},
            {"name": "app", "type": "usershortcut"}, {"name": "photo", "type": "file"}, {"name": "note", "type": "text"},
        ]);
        let one = |d: &Value| Def {
            name: text(&d["name"]),
            kind: text(&d["type"]),
            label: text(&d["name"]),
            lines: Vec::new(),
            def: d.clone(),
            outside: false,
        };
        let mut p = Panel {
            folder: PathBuf::from(format!("wallkiln-test-{}", std::process::id())),
            kind: "web".into(),
            defs: defs.as_array().unwrap().iter().map(one).collect(),
            defaults: Map::new(),
            values: Map::new(),
            stale: false,
            #[cfg(windows)]
            internet: None,
            asking: None,
            openable: Vec::new(),
            base: PathBuf::new(),
            pictures: HashMap::new(),
            link: None,
            preset: None,
            naming: None,
        };
        let mut set = |name: &str, value: Value| {
            let said = p.set(name, &value, |f| if f == "/ok.png" { Ok(f.into()) } else { anyhow::bail!("not there") });
            said.map(|_| p.values[name].clone()).map_err(|e| e.to_string())
        };
        assert_eq!(set("on", true.into()), Ok(true.into()));
        assert_eq!(set("speed", 10.into()), Ok(10.into()));
        assert_eq!(set("tint", "#ff0000".into()), Ok("1 0 0".into()));
        assert_eq!(set("look", "Night".into()), Ok("2".into()));
        assert_eq!(set("photo", "/ok.png".into()), Ok("/ok.png".into()));
        for (name, bad) in [
            ("on", Value::from("yes")),
            ("speed", 11.into()),
            ("tint", "red".into()),
            ("look", "3".into()),
            ("photo", "/secret".into()),
            ("app", "cmd.exe".into()),
            ("note", "x".into()),
            ("none", 1.into()),
        ] {
            assert!(set(name, bad).is_err(), "{name}");
        }
        p.reset();
        assert_eq!(p.describe().as_array().unwrap().len(), 6);
    }
    use serde_json::json;

    #[test]
    fn conditions_read_as_wallpaper_engine_writes_them() {
        let v = json!({"a": true, "n": "1", "z": 0, "dock": true, "count": 12}).as_object().unwrap().clone();
        assert!(condition_holds("a.value", &v));
        assert!(!condition_holds("!a.value", &v));
        assert!(condition_holds("n.value == 1", &v));
        assert!(!condition_holds("n.value == 2", &v));
        assert!(condition_holds("a.value&&z.value == false", &v));
        assert!(!condition_holds("a.value&&z.value!=0", &v));
        assert!(condition_holds("z.value || a.value", &v));
        assert!(condition_holds("dock.value == true && [10, 11, 12].includes(count.value)", &v));
        assert!(!condition_holds("dock.value == true && [13, 14].includes(count.value)", &v));
        assert!(condition_holds("count.value >= 12", &v));
        assert!(!condition_holds("missing.value", &v));
        assert!(condition_holds("someFunction(a)", &v));
    }

    #[test]
    fn a_wallpaper_brings_the_words_of_its_settings() {
        let all = json!({
            "en-us": {"ui_speed": "Speed", "ui_fast": "Fast"},
            "ru-ru": {"ui_speed": "Скорость"},
            "zh-cht": {"ui_speed": "速度 (繁)"}, "zh-chs": {"ui_speed": "速度"}
        });
        let said = |code: &str| {
            let mut p = json!({"text": "ui_speed", "options": [{"label": "ui_fast", "value": 1}, {"label": "Slow", "value": 0}]});
            localize(&mut p, &localization(&all, code));
            (p["text"].as_str().unwrap().to_owned(), p["options"][0]["label"].as_str().unwrap().to_owned())
        };
        // A language without a word of its own keeps the key, which is made readable later.
        assert_eq!(said("ru"), ("Скорость".to_owned(), "ui_fast".to_owned()));
        assert_eq!(said("en-AU"), ("Speed".to_owned(), "Fast".to_owned()));
        assert_eq!(said("zh").0, "速度");
        assert_eq!(said("it").0, "Speed");
        assert_eq!(localization(&Value::Null, "ru").len(), 0);
    }

    fn said(raw: &str, name: &str, kind: &str) -> String {
        rich::words(&named(raw, name, kind))
    }

    #[test]
    fn labels_are_shown_without_chinese() {
        assert_eq!(said("<br />旋转角度<br />Rotation angle<br />", "a", "slider"), "Rotation angle");
        assert_eq!(said("<font color=#4183F5> 背景颜色 </font>", "backgroundcolor", "color"), "Background color");
        assert_eq!(said("<h5>说明</h5>", "note", "text"), "");
        assert_eq!(said("Zoom", "zoom", "slider"), "Zoom");
    }

    #[test]
    fn labels_lose_html_and_keys_become_words() {
        assert_eq!(said("ui_editor_properties_use_24h_format", "a", "bool"), "Use 24h format");
        assert_eq!(said("<h3>🎵 Player<br/>Media</h3>", "a", "text"), "🎵 Player Media");
        assert_eq!(said("<img src=\"x.gif\" />", "a", "text"), "");
        assert_eq!(said("Zoom", "a", "slider"), "Zoom");
    }

    #[test]
    fn groups_hold_what_follows_them() {
        let of = |kind: &str, outside: bool| def_of("n", json!({"type": kind}), outside);
        let defs = [
            of("bool", false),
            of("group", false),
            of("bool", false),
            of("divider", false),
            of("group", false),
            of("slider", false),
            of("groupend", false),
            of("bool", false),
            // A group's end without a group is nothing.
            of("groupend", false),
            of("group", false),
            of("color", true),
        ];
        use Block::{Group, One};
        assert_eq!(blocks(&defs), [One(0), Group(1, vec![2, 3]), Group(4, vec![5]), One(7), Group(9, vec![]), One(10)]);
        assert_eq!(of("", false).kind, "text");
        assert_eq!(of("alertbox", false).kind, "text");
        assert!(["bool", "usershortcut", "scenetexture"].iter().all(|k| is_setting(k)));
        assert!(!["text", "title", "group", "groupend", "divider", "image"].iter().any(|k| is_setting(k)));
    }

    #[test]
    fn presets_are_kept_loaded_and_deleted() {
        // A name no wallpaper has: the files are the user's.
        let name = format!("wallkiln-preset-test-{}", std::process::id());
        let root = std::env::temp_dir().join(&name);
        let wall = root.join(&name);
        std::fs::create_dir_all(&wall).unwrap();
        std::fs::write(
            wall.join("project.json"),
            r#"{"type":"web","general":{"properties":{"zoom":{"type":"slider","value":1,"min":0,"max":9},"on":{"type":"bool","value":true}}}}"#,
        )
        .unwrap();
        let mut p = Panel::load(&wall).unwrap();
        p.set("zoom", &json!(3), |f| Ok(f.into())).unwrap();
        p.save_preset(" Big ").unwrap();
        p.set("zoom", &json!(5), |f| Ok(f.into())).unwrap();
        p.set("on", &json!(false), |f| Ok(f.into())).unwrap();
        p.load_preset("Big").unwrap();
        assert_eq!((p.value("zoom"), p.value("on")), (Some(&json!(3)), Some(&json!(true))));
        assert_eq!(Panel::load(&wall).unwrap().value("zoom"), Some(&json!(3)));
        assert!(p.load_preset("Small").is_err() && p.save_preset("  ").is_err());
        p.delete_preset("Big").unwrap();
        assert!(p.presets().is_empty() && !p.presets_file().unwrap().exists());
        p.reset();
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_picture_of_the_panel_stays_in_the_assets_of_its_wallpaper() {
        let root = std::env::temp_dir().join(format!("wallkiln-image-{}", std::process::id()));
        std::fs::create_dir_all(root.join("assets")).unwrap();
        std::fs::write(root.join("assets/a.PNG"), b"x").unwrap();
        std::fs::write(root.join("b.png"), b"x").unwrap();
        let of = |file: &str| picture_of(&root, &json!({"image": file})).is_some();
        assert!(of("assets/a.PNG") && of("assets\\a.PNG"));
        assert!(!of("b.png") && !of("assets/../b.png") && !of("/etc/a.png") && !of("assets/none.png"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_scheme_colour_is_shown_when_the_author_named_it() {
        assert!(named_by_author(&json!({"type": "color", "text": "Bar color"})));
        assert!(named_by_author(&json!({"type": "color", "text": "ui_browse_properties_background_color"})));
        assert!(!named_by_author(&json!({"type": "color", "text": "ui_browse_properties_scheme_color"})));
        assert!(!named_by_author(&json!({"type": "color"})));
    }

    #[test]
    fn only_changed_values_are_saved() {
        let root = std::env::temp_dir().join(format!("wallkiln-props-{}", std::process::id()));
        let wall = root.join("w1");
        std::fs::create_dir_all(&wall).unwrap();
        std::fs::write(
            wall.join("project.json"),
            r#"{"type":"scene","general":{"properties":{"zoom":{"type":"slider","value":1,"text":"Zoom","order":1},"on":{"type":"bool","value":true,"text":"On","order":2}}}}"#,
        )
        .unwrap();
        let mut p = Panel::load(&wall).unwrap();
        assert_eq!(p.defs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>()[..3], ["zoom", "on", crate::grade::FILTER]);
        p.values.insert("zoom".into(), json!(2.0));
        let changed: Map<String, Value> =
            p.values.iter().filter(|(k, v)| p.defaults.get(*k) != Some(*v)).map(|(k, v)| (k.clone(), v.clone())).collect();
        assert_eq!(Value::Object(changed), json!({"zoom": 2.0}));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
