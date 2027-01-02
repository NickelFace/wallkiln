// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! update.rs — the Update button, which is there only when a newer version is.
//! When the tray has downloaded it already, the button restarts WallKiln into
//! it at once, as in Claude. On Linux a copy that cannot replace itself opens
//! the page of the version instead.

use super::*;
use crate::update::{install, newer, Release};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often an open window, minimised too, looks for a newer version.
const EVERY: Duration = Duration::from_secs(60 * 60);

/// A newer version, and its Setup when that is downloaded and checked already.
type Found = (Release, Option<PathBuf>);

#[derive(Default)]
pub struct Update {
    asked: Option<Receiver<Option<Found>>>,
    /// When it last asked.
    when: Option<Instant>,
    found: Option<Release>,
    /// Its Setup, ready to start.
    ready: Option<PathBuf>,
    /// The user pressed Update and is asked whether now is a good time.
    sure: bool,
    /// Opened from the notification: ask as soon as the version is found.
    ask_when_found: bool,
    getting: Option<Getting>,
}

impl Update {
    /// The user is being asked whether to update now.
    pub fn asking(&self) -> bool {
        self.sure
    }
}

struct Getting {
    got: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    done: Receiver<Result<(), String>>,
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
            #[cfg(windows)]
            crate::update::clear_setups();
            #[cfg(windows)]
            let ready = crate::update::ready();
            #[cfg(not(windows))]
            let ready = None;
            let found = match ready {
                Some((release, setup)) => Some((release, Some(setup))),
                None => newer()
                    .unwrap_or_else(|e| {
                        log::info!("no news of a newer version: {e:#}");
                        None
                    })
                    .map(|release| (release, None)),
            };
            let _ = send.send(found);
            ctx.request_repaint();
        });
    }

    /// Look now, even with looking turned off, and ask whether to install what
    /// is found.
    pub fn install_when_found(&mut self, ctx: &egui::Context) {
        self.ask_when_found = true;
        // The window looks as it opens. Two at once would share a folder, and the first to
        // finish would take the files of the other away.
        if self.asked.is_none() {
            self.ask(ctx);
        }
    }

    /// The Setup that was ready is gone: the tray is downloading a newer one. What
    /// was found has no address to download from (`release.json` does not keep it),
    /// so look anew and ask about that.
    #[cfg(any(windows, test))]
    fn look_again(&mut self, ctx: &egui::Context) {
        self.found = None;
        self.ready = None;
        self.install_when_found(ctx);
    }
}

impl WallkilnApp {
    /// At the right end of the top bar.
    pub(super) fn draw_update(&mut self, ui: &mut egui::Ui) {
        if let Some(found) = self.update.asked.as_ref().and_then(|r| r.try_recv().ok()) {
            self.update.asked = None;
            // No answer, offline perhaps, does not take away a version found before.
            let ask = std::mem::take(&mut self.update.ask_when_found);
            if let Some((release, ready)) = found {
                self.update.found = Some(release);
                self.update.ready = ready;
                self.update.sure |= ask;
            }
        }
        // Again once an hour, unless it is downloading or was turned off.
        if self.state.settings.look_for_updates && self.update.asked.is_none() && self.update.getting.is_none() {
            match self.update.when.map(|w| w.elapsed()) {
                Some(since) if since < EVERY => ui.ctx().request_repaint_after(EVERY - since),
                _ => self.update.ask(ui.ctx()),
            }
        }
        let Some(release) = self.update.found.clone() else { return };
        at_right(ui, |ui| {
            let Some(getting) = &self.update.getting else {
                let (label, hint) = match self.update.ready {
                    Some(_) => (t!("Restart to update"), tf!("WallKiln {version} is ready", version = release.version)),
                    None => (t!("Update"), tf!("WallKiln {version} is out", version = release.version)),
                };
                if ui.add(theme::primary(label)).on_hover_text(hint).clicked() {
                    self.update.sure = true;
                }
                return;
            };
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            if ui.small_button("✖").on_hover_text(t!("Cancel the update")).clicked() {
                getting.stop.store(true, Ordering::Relaxed);
            }
            let part = getting.got.load(Ordering::Relaxed) as f32 / release.download_bytes() as f32;
            ui.add(egui::ProgressBar::new(part.min(1.0)).desired_width(130.0).text(format!("{:.0}%", part.min(1.0) * 100.0)).animate(true));
            match getting.done.try_recv() {
                Ok(Ok(())) => {
                    self.status_msg = if cfg!(windows) {
                        t!("Setup is running. WallKiln starts again by itself.")
                    } else {
                        t!("The new version is starting.")
                    }
                    .into();
                    self.update = Update::default();
                }
                Ok(Err(e)) => {
                    self.status_msg = e;
                    self.update.getting = None;
                }
                Err(_) => {}
            }
        });
    }

    pub(super) fn draw_confirm_update(&mut self, ctx: &egui::Context) {
        let Some(release) = self.update.found.clone().filter(|_| self.update.sure) else { return };
        egui::Window::new(t!("Update")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(
            ctx,
            |ui| {
                #[cfg(windows)]
                if self.update.ready.is_some() {
                    // Downloaded already: nothing to wait for.
                    ui.label(tf!("WallKiln {version} is ready", version = release.version));
                    ui.label(t!("WallKiln closes and starts again. If the editor is open, save your work first."));
                    ui.horizontal(|ui| {
                        if ui.add(theme::primary(t!("Restart"))).clicked() {
                            self.update.sure = false;
                            match crate::update::start_ready(crate::update::Then::Window) {
                                Ok(true) => {
                                    self.status_msg = t!("Setup is running. WallKiln starts again by itself.").into();
                                    self.update = Update::default();
                                }
                                Ok(false) => self.update.look_again(ctx),
                                Err(e) => {
                                    log::warn!("the update did not start: {e:#}");
                                    self.status_msg = format!("{e:#}");
                                }
                            }
                        }
                        if ui.button(t!("Later")).clicked() {
                            self.update.sure = false;
                        }
                    });
                    return;
                }
                #[cfg(target_os = "linux")]
                match crate::update::way(&release) {
                    crate::update::Way::Page => {
                        ui.label(tf!("WallKiln {version} is out", version = release.version));
                        ui.label(t!("This copy of WallKiln cannot update itself. Its page has the package."));
                        ui.horizontal(|ui| {
                            if ui.add(theme::primary(t!("Open the page"))).clicked() {
                                self.update.sure = false;
                                self.status_msg = match crate::update::open_page(&release.version) {
                                    Ok(()) => t!("The page is open in your browser.").into(),
                                    Err(e) => format!("{e:#}"),
                                };
                            }
                            if ui.button(t!("Later")).clicked() {
                                self.update.sure = false;
                            }
                        });
                        return;
                    }
                    crate::update::Way::Apt => {
                        ui.label(t!("The system asks for the administrator's password."));
                    }
                    crate::update::Way::Home => {}
                }
                ui.label(tf!(
                    "Install WallKiln {version} ({size})?",
                    version = release.version,
                    size = storage::size(release.download_bytes())
                ));
                ui.label(t!("WallKiln closes and starts again. If the editor is open, save your work first."));
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(t!("Install"))).clicked() {
                        self.update.sure = false;
                        let (send, done) = channel();
                        let (got, stop) = (Arc::new(AtomicU64::new(0)), Arc::new(AtomicBool::new(false)));
                        let (got2, stop2) = (got.clone(), stop.clone());
                        std::thread::spawn(move || send.send(install(&release, &got2, &stop2).map_err(|e| format!("{e:#}"))));
                        self.update.getting = Some(Getting { got, stop, done });
                    }
                    if ui.button(t!("Later")).clicked() {
                        self.update.sure = false;
                    }
                });
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_look_that_is_under_way_is_not_doubled() {
        let (send, receive) = channel();
        let mut update = Update { asked: Some(receive), ..Default::default() };
        update.install_when_found(&egui::Context::default());
        assert!(update.ask_when_found);
        send.send(None).unwrap();
        assert!(matches!(update.asked.unwrap().try_recv(), Ok(None)));
    }

    #[test]
    fn a_setup_that_is_gone_is_not_offered_again() {
        let release = serde_json::from_str(r#"{"version":"0.25.0","bytes":1,"sha256":""}"#).unwrap();
        let (_send, receive) = channel();
        let mut update = Update { asked: Some(receive), found: Some(release), ready: Some("gone.exe".into()), ..Default::default() };
        update.look_again(&egui::Context::default());
        assert!(update.found.is_none() && update.ready.is_none() && update.ask_when_found);
    }
}
