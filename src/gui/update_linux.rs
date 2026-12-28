// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! update_linux.rs — the Update button on Linux. It opens the page of the newer
//! version: the package manager installs it, not WallKiln.

use super::*;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// How often an open window, minimised too, looks for a newer version.
const EVERY: Duration = Duration::from_secs(60 * 60);

#[derive(Default)]
pub struct Update {
    /// The answer: the newer version, if there is one.
    asked: Option<Receiver<Option<String>>>,
    /// When it last asked.
    when: Option<Instant>,
    found: Option<String>,
}

impl Update {
    /// Ask once, off the drawing thread. Without an answer nothing is said:
    /// the computer may be offline.
    pub fn ask(&mut self, ctx: &egui::Context) {
        let (send, receive) = channel();
        self.asked = Some(receive);
        self.when = Some(Instant::now());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let found = crate::update::newer().unwrap_or_else(|e| {
                log::info!("no news of a newer version: {e:#}");
                None
            });
            let _ = send.send(found.map(|release| release.version));
            ctx.request_repaint();
        });
    }
}

impl WallkilnApp {
    /// At the right end of the top bar.
    pub(super) fn draw_update(&mut self, ui: &mut egui::Ui) {
        if let Some(found) = self.update.asked.as_ref().and_then(|r| r.try_recv().ok()) {
            self.update.asked = None;
            // No answer, offline perhaps, does not take away a version found before.
            self.update.found = found.or(self.update.found.take());
        }
        // Again once an hour, unless it was turned off.
        if self.state.settings.look_for_updates && self.update.asked.is_none() {
            match self.update.when.map(|w| w.elapsed()) {
                Some(since) if since < EVERY => ui.ctx().request_repaint_after(EVERY - since),
                _ => self.update.ask(ui.ctx()),
            }
        }
        let Some(version) = &self.update.found else { return };
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add(theme::primary(t!("Update"))).on_hover_text(tf!("WallKiln {version} is out", version = version)).clicked() {
                if let Err(e) = crate::update::open_page(version) {
                    self.status_msg = format!("{e:#}");
                }
            }
        });
    }
}
