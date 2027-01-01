// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! shelves.rs — favourites, and folders of the user's own in the library.
//!
//! Both are lists of paths in gui.json: no wallpaper is moved or changed on
//! the disk. A wallpaper lies in one folder at most.

use super::*;
use std::collections::{BTreeMap, BTreeSet};

/// A folder's name is shown in a list, so it stays short.
const LONGEST_NAME: usize = 40;

#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Shelves {
    favourites: BTreeSet<PathBuf>,
    /// The folders by name, with their wallpapers; an empty one stays.
    folders: BTreeMap<String, BTreeSet<PathBuf>>,
}

impl Shelves {
    pub fn is_favourite(&self, wallpaper: &Path) -> bool {
        self.favourites.contains(wallpaper)
    }

    pub fn set_favourite(&mut self, wallpaper: &Path, on: bool) {
        if on {
            self.favourites.insert(wallpaper.to_path_buf());
        } else {
            self.favourites.remove(wallpaper);
        }
    }

    pub fn folder_of(&self, wallpaper: &Path) -> Option<&str> {
        self.folders.iter().find(|(_, inside)| inside.contains(wallpaper)).map(|(name, _)| name.as_str())
    }

    pub fn names(&self) -> impl Iterator<Item = &String> {
        self.folders.keys()
    }

    pub fn has(&self, folder: &str) -> bool {
        self.folders.contains_key(folder)
    }

    /// Put a wallpaper into `folder`, or with `None` out of the one it is in.
    pub fn put(&mut self, wallpaper: &Path, folder: Option<&str>) {
        for inside in self.folders.values_mut() {
            inside.remove(wallpaper);
        }
        if let Some(inside) = folder.and_then(|name| self.folders.get_mut(name)) {
            inside.insert(wallpaper.to_path_buf());
        }
    }

    /// The name as it would be kept, when it can be one: not empty, and no other
    /// folder's in any case, `but` being the one that gets the name.
    pub fn free_name(&self, name: &str, but: Option<&str>) -> Option<String> {
        let name: String = name.trim().chars().take(LONGEST_NAME).collect();
        let name = name.trim_end().to_owned();
        let taken = self.folders.keys().any(|k| Some(k.as_str()) != but && k.to_lowercase() == name.to_lowercase());
        (!name.is_empty() && !taken).then_some(name)
    }

    /// A new empty folder; gives its name.
    pub fn create(&mut self, name: &str) -> Option<String> {
        let name = self.free_name(name, None)?;
        self.folders.insert(name.clone(), BTreeSet::new());
        Some(name)
    }

    pub fn rename(&mut self, old: &str, new: &str) -> Option<String> {
        let new = self.free_name(new, Some(old))?;
        let inside = self.folders.remove(old)?;
        self.folders.insert(new.clone(), inside);
        Some(new)
    }

    /// The folder goes; its wallpapers stay in the library.
    pub fn delete(&mut self, name: &str) {
        self.folders.remove(name);
    }

    /// The wallpaper is now at `to` (copied from Steam, or another copy of it
    /// stayed): its star and folder go with it.
    pub fn carry(&mut self, from: &Path, to: &Path) {
        if self.favourites.remove(from) {
            self.favourites.insert(to.to_path_buf());
        }
        if let Some(folder) = self.folder_of(from).map(str::to_owned) {
            let keeps = self.folder_of(to).is_some();
            self.put(from, None);
            if !keeps {
                self.put(to, Some(&folder));
            }
        }
    }

    /// The wallpaper is gone: a later one of the same name starts bare.
    pub fn forget(&mut self, wallpaper: &Path) {
        self.favourites.remove(wallpaper);
        self.put(wallpaper, None);
    }
}

/// What the menu of a wallpaper, or its details, asked for.
#[derive(Clone, Debug)]
pub(super) enum Asked {
    Favourite(bool),
    Move(Option<String>),
    NewFolder,
}

enum Naming {
    /// A new folder, and the wallpapers that go into it at once.
    New(Vec<PathBuf>),
    Rename(String),
}

#[derive(Default)]
pub(super) struct View {
    favourites_only: bool,
    folder: Option<String>,
    naming: Option<(Naming, String)>,
    deleting: Option<String>,
}

impl View {
    /// A dialog of these is open.
    pub fn asking(&self) -> bool {
        self.naming.is_some() || self.deleting.is_some()
    }

    /// Nothing is left out any more.
    pub fn show_all(&mut self) {
        self.favourites_only = false;
        self.folder = None;
    }

    pub fn narrowed(&self) -> bool {
        self.favourites_only || self.folder.is_some()
    }
}

/// The lines of the menu of a wallpaper, for one or several at once.
pub(super) fn menu(ui: &mut egui::Ui, shelves: &Shelves, wallpaper: &Path) -> Option<Asked> {
    let mut asked = None;
    let starred = shelves.is_favourite(wallpaper);
    if ui.button(if starred { t!("Remove from favourites") } else { t!("Add to favourites") }).clicked() {
        asked = Some(Asked::Favourite(!starred));
        ui.close_menu();
    }
    ui.menu_button(t!("Move to folder"), |ui| {
        if let Some(chosen) = folder_lines(ui, shelves, shelves.folder_of(wallpaper)) {
            asked = Some(chosen);
            ui.close_menu();
        }
    });
    asked
}

fn folder_lines(ui: &mut egui::Ui, shelves: &Shelves, in_now: Option<&str>) -> Option<Asked> {
    let mut asked = None;
    if ui.selectable_label(in_now.is_none(), t!("No folder")).clicked() {
        asked = Some(Asked::Move(None));
    }
    for name in shelves.names() {
        if ui.selectable_label(in_now == Some(name.as_str()), name).clicked() {
            asked = Some(Asked::Move(Some(name.clone())));
        }
    }
    ui.separator();
    if ui.button(t!("New folder…")).clicked() {
        asked = Some(Asked::NewFolder);
    }
    asked
}

/// The star and the folder of the selected wallpaper, in its details.
pub(super) fn details(ui: &mut egui::Ui, shelves: &Shelves, wallpaper: &Path) -> Option<Asked> {
    let mut asked = None;
    ui.horizontal_wrapped(|ui| {
        let starred = shelves.is_favourite(wallpaper);
        let text = format!("{} {}", if starred { "★" } else { "☆" }, t!("Favourite"));
        if ui.selectable_label(starred, text).clicked() {
            asked = Some(Asked::Favourite(!starred));
        }
        let in_now = shelves.folder_of(wallpaper);
        egui::ComboBox::from_id_salt("shelf_of").selected_text(in_now.unwrap_or_else(|| t!("No folder"))).show_ui(ui, |ui| {
            if let Some(chosen) = folder_lines(ui, shelves, in_now) {
                asked = Some(chosen);
                ui.memory_mut(|m| m.close_popup());
            }
        });
    });
    asked
}

impl WallkilnApp {
    /// Whether the chosen folder and the star filter let this one through.
    pub(super) fn on_shelf(&self, wallpaper: &Path) -> bool {
        let shelves = &self.state.shelves;
        (!self.shelf.favourites_only || shelves.is_favourite(wallpaper))
            && self.shelf.folder.as_deref().is_none_or(|f| shelves.folder_of(wallpaper) == Some(f))
    }

    /// Those an order of the menu of `wallpaper` is for: all marked ones when it
    /// is one of them.
    fn meant(&self, wallpaper: &Path) -> Vec<PathBuf> {
        if self.marked.len() > 1 && self.marked.contains(wallpaper) {
            self.library.iter().map(|e| &e.path).filter(|p| self.marked.contains(*p)).cloned().collect()
        } else {
            vec![wallpaper.to_path_buf()]
        }
    }

    pub(super) fn do_shelf(&mut self, wallpaper: &Path, asked: Asked) {
        let meant = self.meant(wallpaper);
        match asked {
            Asked::Favourite(on) => meant.iter().for_each(|p| self.state.shelves.set_favourite(p, on)),
            Asked::Move(folder) => meant.iter().for_each(|p| self.state.shelves.put(p, folder.as_deref())),
            Asked::NewFolder => self.shelf.naming = Some((Naming::New(meant), String::new())),
        }
        self.keep_selected_in_sight();
        save_gui_state(&self.state);
    }

    /// What no longer shows is no longer picked: Delete must not reach it.
    fn keep_selected_in_sight(&mut self) {
        if !self.shelf.narrowed() {
            return;
        }
        let shown: std::collections::HashSet<PathBuf> = self.shown().into_iter().map(|i| self.library[i].path.clone()).collect();
        self.marked.retain(|p| shown.contains(p));
        if self.selected.and_then(|i| self.library.get(i)).is_some_and(|e| !shown.contains(&e.path)) {
            self.selected = None;
        }
    }

    /// The star and the folder chooser of the filter bar.
    pub(super) fn draw_shelf_choice(&mut self, ui: &mut egui::Ui) {
        let mut changed = false;
        // The folder may be gone: renamed, deleted, or by another window.
        if self.shelf.folder.as_deref().is_some_and(|f| !self.state.shelves.has(f)) {
            self.shelf.folder = None;
            changed = true;
        }
        let count = |keep: &dyn Fn(&Path) -> bool| self.library.iter().filter(|e| keep(&e.path)).count();
        let shelves = &self.state.shelves;
        let stars = format!("★ {} ({})", t!("Favourites"), count(&|p| shelves.is_favourite(p)));
        if ui.selectable_label(self.shelf.favourites_only, stars).clicked() {
            self.shelf.favourites_only = !self.shelf.favourites_only;
            changed = true;
        }
        let name_of = |folder: &str| format!("{folder} ({})", count(&|p| shelves.folder_of(p) == Some(folder)));
        let mut chosen = self.shelf.folder.clone();
        let (mut new, mut rename, mut delete) = (false, false, false);
        let label = chosen.as_deref().map_or_else(|| t!("All folders").to_owned(), name_of);
        // A menu, not a combo box: that one keeps the height it first had.
        ui.menu_button(format!("{label} ⏷"), |ui| {
            ui.set_min_width(180.0);
            let mut pick = |ui: &mut egui::Ui, folder: Option<String>, text: String| {
                if ui.selectable_label(chosen == folder, text).clicked() {
                    chosen = folder;
                    ui.close_menu();
                }
            };
            pick(ui, None, t!("All folders").to_owned());
            egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                for name in shelves.names() {
                    pick(ui, Some(name.clone()), name_of(name));
                }
            });
            ui.separator();
            new = ui.button(t!("New folder…")).clicked();
            if self.shelf.folder.is_some() {
                rename = ui.button(t!("Rename folder…")).clicked();
                delete = ui.button(t!("Delete folder…")).clicked();
            }
            if new || rename || delete {
                ui.close_menu();
            }
        });
        if chosen != self.shelf.folder {
            self.shelf.folder = chosen;
            changed = true;
        }
        if new {
            self.shelf.naming = Some((Naming::New(Vec::new()), String::new()));
        }
        if let Some(folder) = self.shelf.folder.clone() {
            if rename {
                self.shelf.naming = Some((Naming::Rename(folder.clone()), folder.clone()));
            }
            if delete {
                self.shelf.deleting = Some(folder);
            }
        }
        if changed {
            self.keep_selected_in_sight();
        }
    }

    pub(super) fn draw_shelf_dialogs(&mut self, ctx: &egui::Context) {
        self.draw_naming(ctx);
        self.draw_deleting(ctx);
    }

    fn draw_naming(&mut self, ctx: &egui::Context) {
        let Some((naming, mut name)) = self.shelf.naming.take() else { return };
        let (mut done, mut cancel) = (false, ctx.input(|i| i.key_pressed(egui::Key::Escape)));
        let old = match &naming {
            Naming::Rename(old) => Some(old.as_str()),
            Naming::New(_) => None,
        };
        let free = self.state.shelves.free_name(&name, old).is_some();
        let (title, button) = match old {
            Some(_) => (t!("Rename folder"), t!("Rename")),
            None => (t!("New folder"), t!("Create")),
        };
        egui::Window::new(title).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(ctx, |ui| {
            ui.label(t!("Name of the folder:"));
            let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(300.0).char_limit(LONGEST_NAME));
            done = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if !field.has_focus() && !done {
                field.request_focus();
            }
            if !free && !name.trim().is_empty() {
                ui.label(RichText::new(t!("There is a folder of that name already.")).size(11.5).color(theme::ERROR));
            }
            ui.horizontal(|ui| {
                done |= ui.add_enabled(free, egui::Button::new(button)).clicked();
                cancel |= ui.button(t!("Cancel")).clicked();
            });
        });
        if cancel {
            return;
        }
        if !(done && free) {
            self.shelf.naming = Some((naming, name));
            return;
        }
        match naming {
            Naming::Rename(old) => {
                let new = self.state.shelves.rename(&old, &name);
                if self.shelf.folder.as_deref() == Some(old.as_str()) {
                    self.shelf.folder = new;
                }
            }
            Naming::New(wallpapers) => {
                if let Some(folder) = self.state.shelves.create(&name) {
                    // Opened from the menu of a wallpaper: that goes in. Else the new folder is shown.
                    if wallpapers.is_empty() {
                        self.shelf.folder = Some(folder);
                        self.status_msg = t!("Right click a wallpaper to move it into the folder.").into();
                    } else {
                        wallpapers.iter().for_each(|p| self.state.shelves.put(p, Some(&folder)));
                    }
                }
            }
        }
        self.keep_selected_in_sight();
        save_gui_state(&self.state);
    }

    fn draw_deleting(&mut self, ctx: &egui::Context) {
        let Some(folder) = self.shelf.deleting.clone() else { return };
        let mut answer = ctx.input(|i| i.key_pressed(egui::Key::Escape)).then_some(false);
        egui::Window::new(t!("Delete folder")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(
            ctx,
            |ui| {
                ui.label(tf!("Delete the folder \"{name}\"? Its wallpapers stay in the library.", name = folder));
                ui.horizontal(|ui| {
                    if ui.button(t!("Delete folder")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(t!("Cancel")).clicked() {
                        answer = Some(false);
                    }
                });
            },
        );
        let Some(yes) = answer else { return };
        self.shelf.deleting = None;
        if yes {
            self.state.shelves.delete(&folder);
            self.shelf.folder = None;
            save_gui_state(&self.state);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wallpaper_lies_in_one_folder_and_keeps_its_star_when_it_moves() {
        let (a, b, copy) = (Path::new("/w/a"), Path::new("/w/b"), Path::new("/lib/a"));
        let mut shelves = Shelves::default();
        assert_eq!(shelves.create("  Calm  ").as_deref(), Some("Calm"));
        assert_eq!(shelves.create("calm"), None, "one folder of a name, in any case");
        assert_eq!(shelves.create("   "), None);
        assert_eq!(shelves.create("Loud").as_deref(), Some("Loud"));
        shelves.put(a, Some("Calm"));
        shelves.put(a, Some("Loud"));
        assert_eq!(shelves.folder_of(a), Some("Loud"));
        shelves.put(b, Some("no such folder"));
        assert_eq!(shelves.folder_of(b), None);
        shelves.set_favourite(a, true);
        shelves.carry(a, copy);
        assert!(shelves.is_favourite(copy) && !shelves.is_favourite(a));
        assert_eq!((shelves.folder_of(copy), shelves.folder_of(a)), (Some("Loud"), None));
        assert_eq!(shelves.rename("Loud", "CALM"), None);
        assert_eq!(shelves.rename("Loud", "loud").as_deref(), Some("loud"), "its own name in another case");
        assert_eq!(shelves.folder_of(copy), Some("loud"));
        shelves.forget(copy);
        assert!(!shelves.is_favourite(copy) && shelves.folder_of(copy).is_none() && shelves.has("loud"));
        shelves.delete("Calm");
        assert_eq!(shelves.names().collect::<Vec<_>>(), ["loud"]);
    }

    #[test]
    fn the_shelves_come_back_and_move_with_the_library() {
        let mut shelves = Shelves::default();
        shelves.create("Empty");
        shelves.create("Calm");
        shelves.put(Path::new("/old/Rain"), Some("Calm"));
        shelves.set_favourite(Path::new("/old/Rain"), true);
        let text = serde_json::to_string(&shelves).unwrap();
        assert_eq!(serde_json::from_str::<Shelves>(&text).unwrap(), shelves);
        // A settings file of an earlier version has none.
        assert_eq!(serde_json::from_str::<Shelves>("{}").unwrap(), Shelves::default());
        // Moving the library rewrites every path in the file (storage.rs): they are plain strings in it.
        let moved = text.replace("/old/", "/new/");
        let after: Shelves = serde_json::from_str(&moved).unwrap();
        assert!(after.is_favourite(Path::new("/new/Rain")) && after.folder_of(Path::new("/new/Rain")) == Some("Calm"));
    }
}
