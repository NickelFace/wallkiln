// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! discover.rs — the page of wallpapers to download (`catalogue.rs`).

use super::*;
use crate::catalogue::{self, Item};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;

struct Download {
    item: Item,
    got: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    done: Receiver<Result<PathBuf, String>>,
}

/// A line of the menu of a wallpaper of the catalogue.
enum Picked {
    Apply,
    Download,
    Remove,
}

#[derive(Default)]
pub struct Discover {
    /// It is shown instead of the library.
    pub open: bool,
    asked: Option<Receiver<Result<Vec<Item>, String>>>,
    /// What the catalogue has, or why that is not known.
    items: Option<Result<Vec<Item>, String>>,
    pictures: HashMap<String, TextureHandle>,
    coming: Option<Receiver<(String, egui::ColorImage)>>,
    search: String,
    selected: Option<String>,
    hovered: Option<String>,
    download: Option<Download>,
    /// Wallpapers of the catalogue in the library: version and folder by id.
    here: HashMap<String, (u32, PathBuf)>,
}

impl Discover {
    /// Read the list, off the drawing thread.
    fn ask(&mut self, ctx: &egui::Context) {
        let (send, receive) = channel();
        self.asked = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(catalogue::list().map_err(|e| format!("{e:#}")));
            ctx.request_repaint();
        });
    }

    /// Get the pictures one after another, in the order of the list.
    fn ask_pictures(&mut self, ctx: &egui::Context) {
        let Some(Ok(items)) = &self.items else { return };
        let wanted: Vec<Item> = items.iter().filter(|i| !self.pictures.contains_key(&i.name())).cloned().collect();
        let (send, receive) = channel();
        self.coming = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            for item in wanted {
                let image = catalogue::preview(&item).and_then(|file| {
                    let image = image::open(file)?.thumbnail(640, 360).to_rgba8();
                    let size = [image.width() as usize, image.height() as usize];
                    Ok(egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()))
                });
                match image {
                    Ok(image) => {
                        if send.send((item.name(), image)).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                    Err(e) => log::warn!("no picture of {}: {e:#}", item.id),
                }
            }
        });
    }

    fn receive(&mut self, ctx: &egui::Context) {
        if let Some(answer) = self.asked.as_ref().and_then(|r| r.try_recv().ok()) {
            self.asked = None;
            self.items = Some(answer);
            self.ask_pictures(ctx);
        }
        while let Some((name, image)) = self.coming.as_ref().and_then(|r| r.try_recv().ok()) {
            self.pictures.insert(name.clone(), ctx.load_texture(format!("catalogue {name}"), image, Default::default()));
        }
    }
}

impl WallkilnApp {
    /// The two pages of the window.
    pub(super) fn draw_pages(&mut self, ui: &mut egui::Ui) {
        if ui.selectable_label(!self.discover.open, t!("Library")).clicked() {
            self.discover.open = false;
        }
        if ui.selectable_label(self.discover.open, t!("Discover")).on_hover_text(t!("Wallpapers to download")).clicked()
            && !self.discover.open
        {
            self.discover.open = true;
            self.find_downloaded();
            if self.discover.asked.is_none() && !matches!(self.discover.items, Some(Ok(_))) {
                self.discover.ask(ui.ctx());
            }
        }
    }

    pub(super) fn find_downloaded(&mut self) {
        let folders = self.library.iter().map(|e| e.path.clone());
        self.discover.here = folders.filter_map(|p| catalogue::origin(&p).map(|(id, version)| (id, (version, p)))).collect();
    }

    /// Also while the library is shown: a download goes on.
    pub(super) fn follow_download(&mut self, ctx: &egui::Context) {
        self.discover.receive(ctx);
        let Some(download) = &self.discover.download else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
        let Ok(done) = download.done.try_recv() else { return };
        let title = download.item.title.clone();
        self.discover.download = None;
        match done {
            Ok(folder) => {
                let filter = self.filter;
                self.show_imported(Ok(vec![folder]));
                self.filter = filter;
                self.status_msg = tf!("{title} is in the library.", title = title);
                self.find_downloaded();
                self.clean_duplicates();
            }
            Err(e) => self.status_msg = format!("{title}: {e}"),
        }
    }

    fn start_download(&mut self, item: &Item) {
        let Some(root) = crate::library::root() else { return };
        let (send, done) = channel();
        let (got, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
        let (item2, got2, stop2) = (item.clone(), got.clone(), stop.clone());
        std::thread::spawn(move || send.send(catalogue::download(&item2, &root, &got2, &stop2).map_err(|e| format!("{e:#}"))));
        self.status_msg.clear();
        self.discover.download = Some(Download { item: item.clone(), got, stop, done });
    }

    pub(super) fn draw_discover(&mut self, ctx: &egui::Context) {
        let items = match &self.discover.items {
            Some(Ok(items)) => items.clone(),
            _ => Vec::new(),
        };
        let chosen = self.discover.selected.as_ref().and_then(|id| items.iter().find(|i| &i.id == id)).cloned();
        if let Some(item) = chosen {
            egui::SidePanel::right("discover_details").default_width(320.0).min_width(240.0).resizable(true).show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| self.draw_item(ui, &item));
            });
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.add_space(4.0);
                let field = egui::TextEdit::singleline(&mut self.discover.search).hint_text(t!("🔍 Search (Ctrl+F)")).desired_width(220.0);
                let field = ui.add(field);
                if std::mem::take(&mut self.focus_search) {
                    field.request_focus();
                }
                if self.discover.asked.is_some() {
                    ui.spinner();
                } else if ui.button("⟳").on_hover_text(t!("Look for new wallpapers")).clicked() {
                    self.discover.ask(ctx);
                }
            });
            ui.separator();
            self.draw_items(ui, &items);
        });
    }

    fn draw_items(&mut self, ui: &mut egui::Ui, items: &[Item]) {
        let shown: Vec<&Item> = items.iter().filter(|i| matches_search(&self.discover.search, &i.title, &i.author)).collect();
        if shown.is_empty() {
            let (text, again) = match &self.discover.items {
                None => (t!("Reading the catalogue…").to_owned(), false),
                Some(Err(e)) => (e.clone(), true),
                Some(Ok(all)) if all.is_empty() => (t!("The catalogue is still empty.").to_owned(), true),
                Some(Ok(_)) => (t!("Nothing matches your search.").to_owned(), false),
            };
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() * 0.35).max(20.0));
                ui.label(RichText::new(text).size(17.0).strong());
                ui.add_space(8.0);
                if again && self.discover.asked.is_none() && ui.button(t!("Try again")).clicked() {
                    self.discover.ask(ui.ctx());
                }
            });
            return;
        }
        const GAP: f32 = 8.0;
        egui::ScrollArea::vertical().id_salt("discover_scroll").auto_shrink([false; 2]).show(ui, |ui| {
            let (cols, width) = grid_columns(ui.available_width() - 6.0, 165.0, GAP);
            let mut hovered = None;
            let mut picked = None;
            let free = self.discover.download.is_none();
            for row in shown.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(GAP);
                    for item in row {
                        let card = Card {
                            texture: self.discover.pictures.get(&item.name()),
                            waiting: true,
                            title: &item.title,
                            selected: self.discover.selected.as_ref() == Some(&item.id),
                            hovered: self.discover.hovered.as_ref() == Some(&item.id),
                        };
                        let r = card.show(ui, width, 18.0, |ui| {
                            let have = self.discover.here.contains_key(&item.id);
                            let text = if have { tf!("{author} · in the library", author = item.author) } else { item.author.clone() };
                            ui.add(egui::Label::new(RichText::new(text).size(11.0).color(theme::MUTED)).selectable(false));
                        });
                        if r.hovered() {
                            hovered = Some(item.id.clone());
                        }
                        // The right button: the same as the buttons beside the list.
                        let here = self.discover.here.get(&item.id);
                        let newer = here.is_some_and(|(version, _)| *version < item.version);
                        r.context_menu(|ui| {
                            if here.is_some() && ui.button(t!("Apply")).clicked() {
                                picked = Some((*item, Picked::Apply));
                                ui.close_menu();
                            }
                            if here.is_none() || newer {
                                let text = if newer { "Update" } else { "Download" };
                                if ui.add_enabled(free, egui::Button::new(text)).clicked() {
                                    picked = Some((*item, Picked::Download));
                                    ui.close_menu();
                                }
                            }
                            if here.is_some() {
                                ui.separator();
                                if ui.button(t!("Remove")).clicked() {
                                    picked = Some((*item, Picked::Remove));
                                    ui.close_menu();
                                }
                            }
                        });
                        if r.clicked() || r.secondary_clicked() {
                            // What is said below was about the one picked before.
                            if self.discover.selected.as_ref() != Some(&item.id) {
                                self.status_msg.clear();
                            }
                            self.discover.selected = Some(item.id.clone());
                        }
                        ui.add_space(GAP);
                    }
                });
                ui.add_space(GAP);
            }
            if let Some((item, picked)) = picked {
                let folder = self.discover.here.get(&item.id).map(|(_, folder)| folder.clone());
                match (picked, folder) {
                    (Picked::Download, _) => self.start_download(item),
                    (Picked::Apply, Some(folder)) => self.apply_wallpaper(&folder),
                    (Picked::Remove, Some(folder)) => self.remove_folder(&folder),
                    _ => {}
                }
            }
            if hovered != self.discover.hovered {
                self.discover.hovered = hovered;
                ui.ctx().request_repaint();
            }
        });
    }

    fn draw_item(&mut self, ui: &mut egui::Ui, item: &Item) {
        ui.add_space(6.0);
        draw_picture(ui, self.discover.pictures.get(&item.name()));
        ui.add_space(6.0);
        ui.add(egui::Label::new(RichText::new(&item.title).strong().size(15.0).color(theme::text(ui))).wrap());
        ui.label(RichText::new(format!("{} · {}", item.author, item.license)).weak());
        if !item.description.is_empty() {
            ui.add(egui::Label::new(&item.description).wrap());
        }
        ui.add_space(4.0);
        let here = self.discover.here.get(&item.id).cloned();
        let (mut start, mut apply, mut remove) = (false, None, None);
        match &self.discover.download {
            Some(d) if d.item.id == item.id => {
                let got = d.got.load(Ordering::Relaxed).min(item.bytes);
                let part = got as f32 / item.bytes as f32;
                let text = if got == item.bytes {
                    t!("Checking…").to_owned()
                } else {
                    format!("{:.0}% of {}", part * 100.0, storage::size(item.bytes))
                };
                ui.add(egui::ProgressBar::new(part).text(text).animate(true));
                if ui.button(t!("Cancel")).clicked() {
                    d.stop.store(true, Ordering::Relaxed);
                }
            }
            other => {
                let free = other.is_none();
                ui.horizontal(|ui| {
                    let newer = here.as_ref().is_some_and(|(version, _)| *version < item.version);
                    if let Some((_, folder)) = &here {
                        if ui.add(theme::primary(t!("▶  Apply"))).clicked() {
                            apply = Some(folder.clone());
                        }
                    }
                    if here.is_none() || newer {
                        let text = format!("{} ({})", if newer { "Update" } else { "Download" }, storage::size(item.bytes));
                        let button = if newer { egui::Button::new(text) } else { theme::primary(&text) };
                        start = ui.add_enabled(free, button).clicked();
                    }
                    if let Some((_, folder)) = &here {
                        if ui.button(t!("Remove")).on_hover_text(t!("Take it out of the library; it can be downloaded again")).clicked() {
                            remove = Some(folder.clone());
                        }
                    }
                });
            }
        }
        if start {
            self.start_download(item);
        }
        if let Some(folder) = apply {
            self.apply_wallpaper(&folder);
        }
        if let Some(folder) = remove {
            self.remove_folder(&folder);
        }
    }
}
