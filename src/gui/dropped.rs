// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! dropped.rs — files and folders dragged into the window are imported.
//!
//! On Windows and X11 the window library hands them over. On Wayland it does
//! not, so `dnd_wayland.rs` asks the compositor itself.

use super::*;
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(super) struct Drops {
    /// What could not be imported of the last lot, for the message.
    failed: Arc<Mutex<Vec<String>>>,
}

impl Drops {
    #[cfg_attr(not(target_os = "linux"), allow(unused_variables))]
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        #[cfg(target_os = "linux")]
        super::dnd_wayland::watch(cc.egui_ctx.clone());
        Self::default()
    }

    /// Where the thread that imports writes what it could not.
    pub fn failures(&self) -> Arc<Mutex<Vec<String>>> {
        self.failed.clone()
    }

    pub fn take_failed(&self) -> Vec<String> {
        self.failed.lock().map(|mut f| std::mem::take(&mut *f)).unwrap_or_default()
    }

    /// What was dropped, and whether something is held over the window.
    fn read(&mut self, ctx: &egui::Context) -> (Vec<PathBuf>, bool) {
        let (mut paths, mut over) = ctx.input(|i| {
            let paths: Vec<PathBuf> = i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect();
            (paths, !i.raw.hovered_files.is_empty())
        });
        #[cfg(target_os = "linux")]
        {
            paths.extend(super::dnd_wayland::dropped());
            over |= super::dnd_wayland::over();
        }
        (paths, over)
    }
}

impl WallkilnApp {
    pub(super) fn follow_drops(&mut self, ctx: &egui::Context) {
        let (paths, over) = self.drops.read(ctx);
        if self.library_moves() {
            return;
        }
        if !paths.is_empty() {
            log::info!("{} dropped into the window", paths.len());
            self.discover.open = false;
            self.add_entries(paths);
        } else if over {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, "drop".into()));
            painter.rect_filled(screen, 0.0, theme::DEEP.gamma_multiply(0.85));
            painter.rect_stroke(screen.shrink(12.0), 12.0, egui::Stroke::new(2.0_f32, theme::EMBER));
            let words = t!("Drop to import: videos, pictures, GIFs, web pages, ZIPs and wallpaper folders");
            let mut job =
                egui::text::LayoutJob::simple(words.to_owned(), egui::FontId::proportional(18.0), theme::TEXT, screen.width() - 80.0);
            job.halign = egui::Align::Center;
            let galley = painter.layout_job(job);
            painter.galley(egui::pos2(screen.center().x, screen.center().y - galley.size().y / 2.0), galley, theme::TEXT);
        }
    }
}
