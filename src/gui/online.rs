// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! online.rs — a wallpaper that is a page from the internet: its address is
//! asked for, and the user's yes before it is ever loaded (`crate::address`).

use super::*;

enum Step {
    /// The address being typed.
    Typing(String),
    /// A new one, waiting for a yes.
    Add(String),
    /// A folder that came from elsewhere is about to be applied.
    Apply { folder: PathBuf, path: PathBuf, address: String, screen: Option<u32>, span: bool },
}

#[derive(Default)]
pub(super) struct Online {
    step: Option<Step>,
    wrong: bool,
}

impl Online {
    pub fn asking(&self) -> bool {
        self.step.is_some()
    }

    pub fn ask_address(&mut self) {
        self.step = Some(Step::Typing(String::new()));
        self.wrong = false;
    }
}

impl WallkilnApp {
    /// Whether applying `path` has to wait for the user: it loads a page from
    /// the internet and was not agreed to. Then the question is on the screen.
    pub(super) fn ask_before_online(&mut self, path: &Path, screen: Option<u32>, span: bool) -> bool {
        let folder = crate::library::resolve_preset(path).0;
        let Some(address) = crate::address::of(&folder).filter(|a| !crate::address::allowed(&folder, a)) else { return false };
        self.online.step = Some(Step::Apply { folder, path: path.to_path_buf(), address, screen, span });
        true
    }

    pub(super) fn draw_online(&mut self, ctx: &egui::Context) {
        let Some(step) = self.online.step.take() else { return };
        let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        match step {
            Step::Typing(mut text) => {
                let (mut done, mut cancel) = (false, escape);
                dialog(t!("Wallpaper from a web address")).show(ctx, |ui| {
                    ui.label(t!("Address of the page (http or https):"));
                    let field = ui.add(egui::TextEdit::singleline(&mut text).hint_text("https://…").desired_width(420.0));
                    done = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if field.changed() {
                        self.online.wrong = false;
                    }
                    if !field.has_focus() && !done {
                        field.request_focus();
                    }
                    if self.online.wrong {
                        ui.label(RichText::new(t!("That is not a web address.")).size(11.5).color(theme::ERROR));
                    }
                    ui.horizontal(|ui| {
                        done |= ui.add(theme::primary(t!("Continue"))).clicked();
                        cancel |= ui.button(t!("Cancel")).clicked();
                    });
                });
                if cancel {
                    return;
                }
                self.online.step = Some(match crate::address::parse(&text).filter(|_| done) {
                    Some(address) => Step::Add(address),
                    None => {
                        self.online.wrong |= done;
                        Step::Typing(text)
                    }
                });
            }
            Step::Add(address) => match confirm(ctx, &address, t!("Add"), escape) {
                Some(true) => {
                    let added = crate::library::root()
                        .ok_or_else(|| anyhow::anyhow!("no data directory"))
                        .and_then(|root| crate::address::add(&address, &root));
                    self.discover.open = false;
                    self.show_imported(added.map(|f| vec![f]).map_err(|e| format!("{e:#}")));
                }
                Some(false) => {}
                None => self.online.step = Some(Step::Add(address)),
            },
            Step::Apply { folder, path, address, screen, span } => match confirm(ctx, &address, t!("Apply"), escape) {
                Some(true) => match crate::address::allow(&folder, &address) {
                    Ok(()) => self.start_applying(&path, screen, span),
                    Err(e) => self.status_msg = tf!("Failed: {e}", e = format!("{e:#}")),
                },
                Some(false) => {}
                None => self.online.step = Some(Step::Apply { folder, path, address, screen, span }),
            },
        }
    }
}

fn dialog(title: &str) -> egui::Window<'_> {
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
}

/// What a page from the internet means, and the user's answer; `None` for none yet.
fn confirm(ctx: &egui::Context, address: &str, yes: &str, escape: bool) -> Option<bool> {
    let mut answer = escape.then_some(false);
    dialog(t!("Load a page from the internet?")).show(ctx, |ui| {
        ui.set_max_width(440.0);
        ui.label(RichText::new(crate::address::host(address)).size(17.0).strong());
        ui.add(egui::Label::new(RichText::new(address).size(11.5).color(theme::MUTED)).wrap());
        ui.add_space(6.0);
        ui.label(t!(
            "This wallpaper is loaded from the internet while it is shown, and its owner can change it at any time. The site sees your internet address. It may hear the sound spectrum; it cannot read your files. Add only sites you trust."
        ));
        if address.starts_with("http://") {
            ui.label(RichText::new(t!("Not encrypted (http): others on the network can read and change the page.")).color(theme::FLAME));
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            // Neither Enter nor a second click of a double one says yes.
            if ui.button(yes).clicked() {
                answer = Some(true);
            }
            if ui.button(t!("Cancel")).clicked() {
                answer = Some(false);
            }
        });
    });
    answer
}
