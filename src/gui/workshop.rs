// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The Workshop page of the window: what can be installed (`crate::workshop`).

use super::theme;
use crate::workshop::Item;
use eframe::egui::{self, RichText, TextureHandle, Vec2};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

/// What the page asks the window to do.
pub enum Action {
    None,
    Close,
    Install(Item),
    /// Ask, then move this library copy to the trash.
    Remove(PathBuf),
    /// Ask for the catalogue folder.
    Choose,
    /// Use no catalogue folder any more.
    Forget,
    Publish,
}

struct Row {
    item: Item,
    installed: bool,
    /// WallKiln's own copy in the library, which can go to the trash.
    copy: Option<PathBuf>,
    /// Titles of the presets in the library that wait for this wallpaper.
    needed_by: Vec<String>,
    picture: Option<egui::ColorImage>,
    texture: Option<TextureHandle>,
}

struct Loaded {
    rows: Vec<Row>,
    catalogue: Option<PathBuf>,
    error: Option<String>,
}

pub struct View {
    rows: Vec<Row>,
    catalogue: Option<PathBuf>,
    error: Option<String>,
    loading: Option<Receiver<Loaded>>,
    search: String,
}

impl View {
    pub fn open(ctx: &egui::Context) -> View {
        let mut view = View { rows: Vec::new(), catalogue: None, error: None, loading: None, search: String::new() };
        view.refresh(ctx);
        view
    }

    /// Read everything again, off the drawing thread: a network folder is slow.
    pub fn refresh(&mut self, ctx: &egui::Context) {
        let (send, receive) = std::sync::mpsc::channel();
        self.loading = Some(receive);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = send.send(load());
            ctx.request_repaint();
        });
    }

    /// `selected` is the title of the library wallpaper that Publish would
    /// take; `busy` while something is being installed or published.
    pub fn draw(&mut self, ui: &mut egui::Ui, selected: Option<&str>, busy: bool) -> Action {
        if let Some(loaded) = self.loading.as_ref().and_then(|r| r.try_recv().ok()) {
            self.loading = None;
            self.rows = loaded.rows;
            self.catalogue = loaded.catalogue;
            self.error = loaded.error;
        }
        for (i, row) in self.rows.iter_mut().enumerate() {
            if let Some(picture) = row.picture.take() {
                row.texture = Some(ui.ctx().load_texture(format!("workshop-{i}-{}", row.item.id), picture, Default::default()));
            }
        }

        let mut action = Action::None;
        ui.horizontal(|ui| {
            if ui.button("⏴ Library").clicked() {
                action = Action::Close;
            }
            ui.label(RichText::new("Workshop").strong().size(16.0).color(theme::text(ui)));
            ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("🔍 Search").desired_width(180.0));
            if ui.add_enabled(self.loading.is_none(), egui::Button::new("⟳ Refresh")).clicked() {
                self.refresh(ui.ctx());
            }
            if self.loading.is_some() || busy {
                ui.spinner();
            }
        });
        ui.horizontal(|ui| {
            match &self.catalogue {
                Some(folder) => {
                    ui.label(RichText::new(format!("Shared folder: {}", folder.display())).color(theme::muted(ui)));
                    if ui.button("Change…").clicked() {
                        action = Action::Choose;
                    }
                    if ui.button("Do not use").on_hover_text("The folder and its files stay as they are").clicked() {
                        action = Action::Forget;
                    }
                    let publish = match selected {
                        Some(title) => ui
                            .add_enabled(!busy, egui::Button::new("Publish selected"))
                            .on_hover_text(format!("Put \"{title}\" into the shared folder. Publish only what you made or may pass on.")),
                        None => ui
                            .add_enabled(false, egui::Button::new("Publish selected"))
                            .on_disabled_hover_text("Select a wallpaper in the library first"),
                    };
                    if publish.clicked() {
                        action = Action::Publish;
                    }
                }
                None => {
                    ui.label(RichText::new("Share wallpapers through a folder, such as one a cloud drive syncs.").color(theme::muted(ui)));
                    if ui.button("Choose shared folder…").clicked() {
                        action = Action::Choose;
                    }
                }
            }
        });
        if let Some(error) = &self.error {
            ui.colored_label(theme::ERROR, error);
        }
        ui.separator();

        let shown: Vec<usize> =
            (0..self.rows.len()).filter(|&i| super::matches_search(&self.search, &self.rows[i].item.title, &self.rows[i].item.id)).collect();
        if shown.is_empty() && self.loading.is_none() {
            ui.add_space(40.0);
            ui.vertical_centered(|ui| ui.label(RichText::new("Nothing here matches your search").color(theme::muted(ui))));
        }
        egui::ScrollArea::vertical().id_salt("workshop").auto_shrink([false; 2]).show(ui, |ui| {
            for i in shown {
                match draw_row(ui, &self.rows[i], busy) {
                    Action::None => {}
                    asked => action = asked,
                }
                ui.add_space(8.0);
            }
        });
        action
    }
}

/// One wallpaper, and what the user asks to do with it.
fn draw_row(ui: &mut egui::Ui, row: &Row, busy: bool) -> Action {
    const PICTURE: Vec2 = Vec2::new(160.0, 90.0);
    let mut action = Action::None;
    egui::Frame::none()
        .fill(theme::CARD)
        .stroke(egui::Stroke::new(1.0_f32, if row.needed_by.is_empty() { theme::LINE } else { theme::EMBER }))
        .rounding(8.0)
        .inner_margin(egui::Margin::same(8.0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width() - 4.0);
            ui.horizontal_top(|ui| {
                match &row.texture {
                    Some(tex) => {
                        let s = tex.size();
                        let uv = super::cover_uv(Vec2::new(s[0] as f32, s[1] as f32), PICTURE);
                        let image = egui::Image::new(egui::load::SizedTexture::new(tex.id(), PICTURE)).uv(uv).maintain_aspect_ratio(false);
                        ui.add(image.fit_to_exact_size(PICTURE).rounding(5.0));
                    }
                    None => {
                        let (rect, _) = ui.allocate_exact_size(PICTURE, egui::Sense::hover());
                        ui.painter().rect_filled(rect, 5.0, theme::DEEP);
                    }
                }
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&row.item.title).strong().size(14.0).color(theme::TEXT));
                        theme::pill(ui, &row.item.kind, super::kind_color(&row.item.kind));
                        theme::pill(ui, if row.item.is_built_in() { "built in" } else { "shared folder" }, theme::MUTED);
                    });
                    if !row.item.about.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&row.item.about).size(11.5).color(theme::MUTED)).wrap());
                    }
                    if !row.needed_by.is_empty() {
                        let text = format!("Makes these presets in your library work: {}", row.needed_by.join(", "));
                        ui.add(egui::Label::new(RichText::new(text).size(11.5).color(theme::FLAME)).wrap());
                    }
                    ui.horizontal(|ui| {
                        if row.installed {
                            ui.label(RichText::new("✔ In your library").size(11.5).color(theme::MUTED));
                            let again = ui.add_enabled(!busy, egui::Button::new("Install again"));
                            if again.on_hover_text("Replace the copy in your library with a fresh one").clicked() {
                                action = Action::Install(row.item.clone());
                            }
                            if let Some(copy) = &row.copy {
                                let remove = ui.add_enabled(!busy, egui::Button::new("Remove"));
                                if remove.on_hover_text("Move the copy in your library to the trash; it can be installed again from here").clicked() {
                                    action = Action::Remove(copy.clone());
                                }
                            }
                        } else {
                            if ui.add_enabled(!busy, theme::primary("Install")).clicked() {
                                action = Action::Install(row.item.clone());
                            }
                        }
                    });
                });
            });
        });
    action
}

fn load() -> Loaded {
    let catalogue = crate::workshop::catalogue();
    let mut items = crate::workshop::built_in();
    let mut error = None;
    if let Some(folder) = &catalogue {
        match crate::workshop::list(folder) {
            Ok(more) => items.extend(more),
            Err(e) => error = Some(format!("{e:#}")),
        }
    }
    let folders = super::known_folders();
    let sources: HashMap<String, PathBuf> = folders
        .iter()
        .filter_map(|f| Some((crate::library::read_project(f).ok()?["source"].as_str()?.to_owned(), f.clone())))
        .collect();
    let missing: Vec<(String, String)> =
        folders.iter().filter_map(|f| Some((crate::library::missing_dependency(f)?, super::folder_info(f).0))).collect();
    let rows = items
        .into_iter()
        .map(|item| Row {
            installed: sources.contains_key(&item.source_name()),
            copy: sources.get(&item.source_name()).filter(|f| super::in_library(f)).cloned(),
            needed_by: missing.iter().filter(|(id, _)| item.stands_for.contains(id)).map(|(_, title)| title.clone()).collect(),
            picture: item.preview().and_then(|bytes| picture(&bytes)),
            texture: None,
            item,
        })
        .collect();
    Loaded { rows, catalogue, error }
}

fn picture(bytes: &[u8]) -> Option<egui::ColorImage> {
    let image = image::load_from_memory(bytes).ok()?.resize(320, 200, image::imageops::FilterType::Triangle).to_rgba8();
    let (w, h) = image.dimensions();
    Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &image.into_raw()))
}
