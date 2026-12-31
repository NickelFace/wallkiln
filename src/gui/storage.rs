// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! storage.rs — the library's folder and its duplicates, from Settings.

use super::*;

/// A copy in the library of a wallpaper that Steam or the library has too.
pub struct Double {
    path: PathBuf,
    title: String,
    bytes: u64,
    /// The other copy, when that one is in the library.
    kept: Option<PathBuf>,
    /// What the other copy is.
    note: String,
    /// It has files that Steam's copy lacks, so "All" leaves it out.
    own_files: bool,
    marked: bool,
}

#[derive(Default)]
pub struct Storage {
    /// The dialog that asks for the folder.
    choosing: Option<std::sync::mpsc::Receiver<Result<String, ()>>>,
    /// The folder to move to, with how many wallpapers and bytes: to be confirmed.
    confirm: Option<(PathBuf, usize, u64)>,
    moving: Option<(Child, progress::Progress)>,
    doubles: Option<Vec<Double>>,
    /// The marked doubles are to be put into the trash: to be confirmed.
    sure: bool,
}

/// While the library moves, another process changes gui.json: this one must not.
static HANDS_OFF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn may_save() -> bool {
    !HANDS_OFF.load(std::sync::atomic::Ordering::Relaxed)
}

pub(super) fn size(bytes: u64) -> String {
    match bytes as f64 / 1e6 {
        mb if mb >= 1000.0 => format!("{:.1} GB", mb / 1000.0),
        mb if mb >= 1.0 => format!("{mb:.0} MB"),
        mb => format!("{:.0} KB", (mb * 1000.0).max(1.0)),
    }
}

fn window(title: &str) -> egui::Window<'_> {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
}

impl WallkilnApp {
    /// The rows of Settings.
    pub(super) fn draw_storage_rows(&mut self, ui: &mut egui::Ui) {
        ui.label(t!("Library folder:"));
        ui.horizontal(|ui| {
            let root = crate::library::root().unwrap_or_default();
            ui.add_sized([220.0, 18.0], egui::Label::new(root.to_string_lossy()).truncate()).on_hover_text(root.to_string_lossy());
            if ui.add_enabled(self.storage.choosing.is_none(), egui::Button::new(t!("Change…"))).clicked() {
                let (send, receive) = std::sync::mpsc::channel();
                self.storage.choosing = Some(receive);
                std::thread::spawn(move || {
                    send.send(ask_path(t!("Folder for the library"), Pick::Folder, &dirs::home_dir().unwrap_or_default()))
                });
            }
        });
        ui.end_row();

        ui.label(t!("Duplicates:"));
        if ui.button(t!("Show…")).on_hover_text(t!("Wallpapers that are in the library twice, or in Steam too")).clicked() {
            self.storage.doubles = Some(self.find_doubles());
            self.settings_open = false;
        }
        ui.end_row();
    }

    fn find_doubles(&self) -> Vec<Double> {
        let steam = crate::library::wallpaper_engine_folders();
        let listed = self.library.iter().map(|e| (e.path.clone(), e.title.clone(), e.own_title.clone()));
        let hidden = self.twins.iter().map(|p| {
            let own = folder_info(p).0;
            (p.clone(), self.listed_as(p, &own), own)
        });
        let all: Vec<_> = listed.chain(hidden).collect();
        let mut found = self.find_second_copies(&all);
        let key = |title: &str| title.trim().to_lowercase();
        let there: std::collections::HashMap<String, PathBuf> =
            all.iter().filter(|a| steam.contains(&a.0)).map(|a| (key(&a.2), a.0.clone())).collect();
        let in_steam: Vec<Double> = all
            .into_iter()
            .filter(|(path, _, _)| !steam.contains(path) && in_library(path))
            .filter_map(|(path, title, own)| {
                let other = there.get(&key(&own))?;
                let video = folder_info(&path).1 == "video" && folder_info(other).1 != "video";
                let own_files = !video && crate::storage::has_more(&path, other);
                let note = match (video, own_files) {
                    (true, _) => t!("video; Steam has the scene"),
                    (_, true) => t!("has files Steam lacks"),
                    _ => "",
                }
                .to_string();
                Some(Double { bytes: crate::storage::bytes(&path), path, title, kept: None, note, own_files, marked: false })
            })
            .collect();
        for double in in_steam {
            if found.iter().all(|f| f.path != double.path) {
                found.push(double);
            }
        }
        found.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.title.cmp(&b.title)));
        found.dedup_by(|a, b| a.path == b.path);
        found
    }

    /// The same wallpaper in several folders of the library: all of them but
    /// the one that stays.
    fn find_second_copies(&self, all: &[(PathBuf, String, String)]) -> Vec<Double> {
        let mut own: Vec<_> = all.iter().filter(|(p, _, _)| in_library(p)).collect();
        // First, and so kept: what is in use, then what has settings of the user.
        let screens: Vec<String> = crate::plasma::shown().into_iter().filter_map(|(_, what)| what).collect();
        let listed = crate::gui::listed();
        let mut used: Vec<&PathBuf> = listed.iter().filter(|l| screens.iter().any(|s| l.is_shown_by(s))).map(|l| &l.folder).collect();
        used.extend(&self.playlist);
        own.sort_by_key(|(p, _, _)| (!used.contains(&p), !crate::we::user_file(p).is_some_and(|f| f.is_file()), p.clone()));
        own.dedup_by(|a, b| a.0 == b.0);
        let mut kept: Vec<&PathBuf> = Vec::new();
        let mut found = Vec::new();
        for (path, title, _) in own {
            let Some(other) = kept.iter().find(|k| crate::storage::same_wallpaper(k, path)) else {
                kept.push(path);
                continue;
            };
            // On another screen, or in the playlist.
            if used.contains(&path) {
                continue;
            }
            let name = other.file_name().unwrap_or_default().to_string_lossy();
            found.push(Double {
                bytes: crate::storage::bytes(path),
                path: path.clone(),
                title: title.clone(),
                kept: Some(other.to_path_buf()),
                note: tf!("the same as {name}", name = name),
                own_files: false,
                marked: false,
            });
        }
        found
    }

    pub(super) fn draw_storage(&mut self, ctx: &egui::Context) {
        if let Some(answer) = self.storage.choosing.as_ref().and_then(|r| r.try_recv().ok()) {
            self.storage.choosing = None;
            if let Some(chosen) = answer.ok().filter(|p| !p.is_empty()) {
                let to = crate::storage::target(Path::new(&chosen));
                let (count, bytes) = crate::storage::size(&to);
                self.settings_open = false;
                self.storage.confirm = Some((to, count, bytes));
            }
        }
        if self.storage.choosing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        self.draw_move(ctx);
        self.draw_doubles(ctx);
    }

    fn draw_move(&mut self, ctx: &egui::Context) {
        if let Some((to, count, bytes)) = self.storage.confirm.take() {
            let mut answer = None;
            window(t!("Move the library")).show(ctx, |ui| {
                ui.label(tf!("{count} wallpapers ({size}) move to", count = count, size = size(bytes)));
                ui.label(RichText::new(to.to_string_lossy()).strong());
                ui.label(t!("Every copy is checked first; then the old ones go to the trash."));
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(t!("Move"))).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(t!("Cancel")).clicked() {
                        answer = Some(false);
                    }
                });
            });
            match answer {
                Some(true) => self.start_move(&to),
                Some(false) => {}
                None => self.storage.confirm = Some((to, count, bytes)),
            }
        }
        let Some((child, progress)) = &mut self.storage.moving else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        if let Some(status) = child.try_wait().ok().flatten() {
            self.storage.moving = None;
            HANDS_OFF.store(false, std::sync::atomic::Ordering::Relaxed);
            self.reload_library();
            self.status_msg = if status.success() {
                t!("The library has moved.").into()
            } else {
                t!("The library could not be moved completely. Nothing is lost: try again.").into()
            };
            return;
        }
        let (fraction, text) = (progress.fraction().unwrap_or(0.0), progress.text());
        window(t!("Moving the library")).show(ctx, |ui| {
            ui.add(egui::ProgressBar::new(fraction).desired_width(320.0).text(text).animate(true));
        });
    }

    fn start_move(&mut self, to: &Path) {
        self.sync_state();
        HANDS_OFF.store(true, std::sync::atomic::Ordering::Relaxed);
        match progress::Progress::spawn(std::process::Command::new(crate::desktop::executable()).arg("library").arg("--move-to").arg(to)) {
            Ok(started) => self.storage.moving = Some(started),
            Err(e) => {
                HANDS_OFF.store(false, std::sync::atomic::Ordering::Relaxed);
                self.status_msg = tf!("Failed to start: {e}", e = e);
            }
        }
    }

    /// Nothing else may be clicked while the library moves.
    pub(super) fn library_moves(&self) -> bool {
        self.storage.moving.is_some()
    }

    fn reload_library(&mut self) {
        crate::library::forget_root();
        self.state = load_gui_state();
        self.library.clear();
        self.twins.clear();
        self.marked.clear();
        self.selected = None;
        self.props = None;
        self.load_library();
        self.sync_state();
    }

    fn draw_doubles(&mut self, ctx: &egui::Context) {
        let Some(mut doubles) = self.storage.doubles.take() else { return };
        let (mut close, mut remove) = (false, false);
        window(t!("Duplicates")).min_width(560.0).show(ctx, |ui| {
            if doubles.is_empty() {
                ui.label(t!("There are no duplicates."));
                close = ui.button(t!("Close")).clicked();
                return;
            }
            let all: u64 = doubles.iter().map(|d| d.bytes).sum();
            ui.label(tf!("{count} duplicates: {size}. The other copy of each stays.", count = doubles.len(), size = size(all)));
            let mut every = doubles.iter().all(|d| d.marked || d.own_files);
            if ui.checkbox(&mut every, t!("All")).changed() {
                doubles.iter_mut().for_each(|d| d.marked = every && !d.own_files);
            }
            ui.separator();
            egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                for d in &mut doubles {
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut d.marked, "");
                        let mut cell = |width: f32, label: egui::Label| {
                            let left = egui::Layout::left_to_right(egui::Align::Center);
                            ui.allocate_ui_with_layout(Vec2::new(width, 18.0), left, |ui| {
                                ui.set_min_width(width);
                                ui.add(label.truncate())
                            });
                        };
                        cell(270.0, egui::Label::new(&d.title));
                        cell(60.0, egui::Label::new(RichText::new(size(d.bytes)).weak()));
                        ui.label(RichText::new(&d.note).weak());
                    });
                }
            });
            ui.separator();
            let marked: Vec<u64> = doubles.iter().filter(|d| d.marked).map(|d| d.bytes).collect();
            ui.horizontal(|ui| {
                let text = format!("{} ({})", marked.len(), size(marked.iter().sum()));
                if self.storage.sure && !marked.is_empty() {
                    ui.label(tf!("Move {text} to the trash?", text = text));
                    remove = ui.add(theme::primary(t!("Yes"))).clicked();
                    if ui.button(t!("No")).clicked() {
                        self.storage.sure = false;
                    }
                } else {
                    self.storage.sure = ui.add_enabled(!marked.is_empty(), egui::Button::new(tf!("Remove {text}…", text = text))).clicked();
                    close = ui.button(t!("Close")).clicked();
                }
            });
        });
        if remove {
            self.storage.sure = false;
            let mut failed = 0;
            doubles.retain(|d| {
                if !d.marked {
                    return true;
                }
                let marked = d.kept.as_ref().map_or(Ok(()), |kept| crate::catalogue::take_origin(kept, &d.path));
                if let Err(e) = marked.and_then(|_| move_to_trash(&d.path)) {
                    log::warn!("{}: {e:#}", d.path.display());
                    failed += 1;
                    return true;
                }
                self.drop_entry(&d.path);
                false
            });
            self.status_msg = if failed == 0 {
                t!("The duplicates are in the trash.").into()
            } else {
                tf!("{failed} could not be moved to the trash.", failed = failed)
            };
        }
        if !close {
            self.storage.doubles = Some(doubles);
        }
    }
}
