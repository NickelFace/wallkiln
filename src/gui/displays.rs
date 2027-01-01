// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! displays.rs: the map of the displays, for those who have more than one.
//!
//! It opens with the window. Each display on the map has its own buttons: change the wallpaper, turn its sound off,
//! take the wallpaper away. An arrangement of all displays can be kept under a name and put back later.

use super::*;
use crate::plasma::Screen;
use std::collections::BTreeMap;

/// What the displays showed when the user kept them under a name.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
pub(super) struct Profile {
    /// One wallpaper over all displays: the first of the list.
    #[serde(default)]
    span: bool,
    wallpapers: BTreeMap<u32, PathBuf>,
}

/// A wallpaper that waits to be applied.
type Waiting = (PathBuf, Option<u32>, bool);

impl Profile {
    /// What to apply, one after the other, on the displays there are, and how many wallpapers are gone.
    fn steps(&self, screens: &[u32], there: impl Fn(&Path) -> bool) -> (Vec<Waiting>, usize) {
        let all = self.wallpapers.iter().filter(|(n, _)| self.span || screens.contains(n)).take(if self.span { 1 } else { usize::MAX });
        let (fine, gone): (Vec<_>, Vec<_>) = all.partition(|(_, p)| there(p));
        (fine.into_iter().map(|(n, p)| (p.clone(), (!self.span).then_some(*n), self.span)).collect(), gone.len())
    }
}

/// How the displays share wallpapers.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Layout {
    Each,
    Same,
    Across,
}

#[derive(Default)]
pub(super) struct Displays {
    pub open: bool,
    /// The user is picking a wallpaper in the library for the target; the map comes back after it.
    pub choosing: bool,
    /// The displays show different wallpapers, and the user is asked which goes on all: copies or one across.
    asking: Option<Layout>,
    /// What each display shows: known, but not from the library, is `Some(None)`.
    shows: BTreeMap<u32, Option<PathBuf>>,
    spanned: bool,
    sound: bool,
    muted: Vec<u32>,
    flipped: Vec<u32>,
    pub queue: std::collections::VecDeque<Waiting>,
    /// The name being typed for a profile.
    naming: Option<String>,
}

enum Do {
    Change(Option<u32>),
    Remove(Option<u32>),
    Sound(u32),
    Flip(u32),
    Lay(Layout),
    Everywhere(PathBuf, Layout),
    Save(String),
    Load(Profile),
    Forget(String),
}

/// Where the displays lie in `area`, all of them as large as fits.
fn places(screens: &[Screen], area: egui::Rect) -> Vec<egui::Rect> {
    let rect = |s: &Screen| {
        let [x, y, w, h] = s.rect.map(|v| v as f32);
        egui::Rect::from_min_size(egui::pos2(x, y), Vec2::new(w, h))
    };
    let Some(all) = screens.iter().map(rect).reduce(|a, b| a.union(b)) else { return Vec::new() };
    let scale = (area.width() / all.width().max(1.0)).min(area.height() / all.height().max(1.0));
    let corner = area.center() - all.size() * scale / 2.0;
    screens
        .iter()
        .map(|s| {
            let r = rect(s);
            egui::Rect::from_min_size(corner + (r.min - all.min) * scale, r.size() * scale).shrink(2.0)
        })
        .collect()
}

/// The part of a picture of `size` that fills `whole`, seen through `part` of it.
fn seen(size: Vec2, whole: egui::Rect, part: egui::Rect) -> egui::Rect {
    let scale = (whole.width() / size.x).max(whole.height() / size.y);
    let shown = size * scale;
    let corner = whole.center() - shown / 2.0;
    let at = |p: egui::Pos2| egui::pos2((p.x - corner.x) / shown.x, (p.y - corner.y) / shown.y);
    egui::Rect::from_min_max(at(part.min), at(part.max))
}

/// A layout to choose: two small displays drawn as it fills them, and its name.
fn layout_card(ui: &mut egui::Ui, layout: Layout, name: &str, chosen: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 66.0), egui::Sense::click());
    let fill = if chosen || response.hovered() { theme::CARD_HOVER } else { theme::CARD };
    let edge = if chosen { egui::Stroke::new(2.0_f32, theme::EMBER) } else { egui::Stroke::new(1.0_f32, theme::LINE) };
    ui.painter().rect(rect, 6.0, fill, edge);
    let size = Vec2::new(34.0, 20.0);
    let left = egui::Rect::from_min_size(egui::pos2(rect.center().x - size.x - 1.5, rect.top() + 9.0), size);
    let right = left.translate(Vec2::new(size.x + 3.0, 0.0));
    let paint = ui.painter();
    paint.rect_filled(left, 2.0, theme::EMBER);
    paint.rect_filled(right, 2.0, if layout == Layout::Each { theme::FLAME } else { theme::EMBER });
    let sun = |at: egui::Pos2, radius: f32, clip: egui::Rect| {
        ui.painter_at(clip).circle_filled(at, radius, Color32::WHITE);
    };
    match layout {
        Layout::Each => sun(left.center(), 5.0, left),
        Layout::Same => {
            sun(left.center(), 5.0, left);
            sun(right.center(), 5.0, right);
        }
        Layout::Across => {
            let middle = left.union(right).center();
            sun(middle, 9.0, left);
            sun(middle, 9.0, right);
        }
    }
    let mut job = egui::text::LayoutJob::simple(name.to_owned(), egui::FontId::proportional(12.0), theme::TEXT, rect.width() - 10.0);
    job.halign = egui::Align::Center;
    job.wrap.max_rows = 2;
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(egui::pos2(rect.center().x, rect.top() + 48.0 - galley.size().y / 2.0), galley, theme::TEXT);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

impl WallkilnApp {
    /// Read what the displays show, and show them.
    pub(super) fn open_displays(&mut self) {
        self.displays.open = true;
        self.displays.choosing = false;
        self.displays.naming = None;
        self.displays.asking = None;
        self.read_displays();
    }

    pub(super) fn read_displays(&mut self) {
        let shown = crate::plasma::shown();
        if shown.is_empty() {
            return;
        }
        self.screens = shown.iter().map(|(s, _)| s.clone()).collect();
        let entry = |what: &str| {
            let listed = |e: &&LibEntry| {
                let id = e.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
                crate::mcp::Listed { folder: e.path.clone(), id, title: String::new() }.is_shown_by(what)
            };
            self.library.iter().find(listed).map(|e| e.path.clone())
        };
        self.displays.shows = shown.iter().filter_map(|(s, what)| Some((s.index, entry(what.as_deref()?)))).collect();
        self.displays.spanned = crate::plasma::spanned_now();
        let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
        (self.displays.sound, self.displays.muted) = (config.sound, config.muted_screens);
        self.displays.flipped = config.flipped_screens;
        self.state.settings.sound = config.sound;
    }

    /// The next wallpaper of a profile, once the one before is there.
    pub(super) fn apply_waiting(&mut self, fine: bool) {
        if let Some((path, screen, span)) = self.displays.queue.pop_front() {
            self.start_applying(&path, screen, span);
        } else if self.displays.choosing && fine {
            self.open_displays();
        } else if self.displays.open {
            self.read_displays();
        }
    }

    pub(super) fn set_target(&mut self, screen: Option<u32>, span: bool) {
        (self.target_screen, self.span) = (screen, span);
        let all = if span { "span" } else { "all" };
        self.state.target_screen = Some(screen.map_or(all.to_owned(), |n| n.to_string()));
        save_gui_state(&self.state);
    }

    /// The different wallpapers the displays show now.
    fn wallpapers_shown(&self) -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = self.displays.shows.values().flatten().cloned().collect();
        all.sort();
        all.dedup();
        all
    }

    fn layout_now(&self) -> Layout {
        if self.displays.spanned {
            return Layout::Across;
        }
        let known = self.displays.shows.values().flatten().count();
        let same = known == self.screens.len() && self.wallpapers_shown().len() == 1;
        if same && self.target_screen.is_none() {
            Layout::Same
        } else {
            Layout::Each
        }
    }

    /// Over the library while a wallpaper is picked for a display.
    pub(super) fn draw_choosing(&mut self, ctx: &egui::Context) {
        if !self.displays.choosing {
            return;
        }
        let frame = egui::Frame::none().fill(theme::EMBER.gamma_multiply(0.25)).inner_margin(egui::Margin::symmetric(12.0, 6.0));
        egui::TopBottomPanel::top("choosing").frame(frame).show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.button(t!("⬅ Back to the displays")).clicked() {
                    self.open_displays();
                }
                ui.label(RichText::new(match self.target_screen {
                    Some(n) => tf!("Double-click a wallpaper to put it on display {n}", n = n + 1),
                    None => t!("Double-click a wallpaper to put it on all displays").into(),
                }));
            });
        });
    }

    pub(super) fn draw_displays(&mut self, ctx: &egui::Context) {
        if !self.displays.open {
            return;
        }
        let window = ctx.screen_rect();
        // What lies behind is dark, and a click on it goes back there.
        let behind = egui::Area::new("behind_displays".into()).order(egui::Order::Middle).fixed_pos(window.min).show(ctx, |ui| {
            ui.painter().rect_filled(window, 0.0, Color32::from_black_alpha(170));
            ui.allocate_rect(window, egui::Sense::click()).clicked()
        });
        let mut todo = None;
        let mut close = behind.inner || (self.displays.naming.is_none() && ctx.input(|i| i.key_pressed(egui::Key::Escape)));
        egui::Window::new("displays")
            .title_bar(false)
            .resizable(false)
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new((window.width() - 60.0).min(720.0), 0.0))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().max_height(window.height() - 50.0).min_scrolled_height(window.height() - 50.0).show(
                    ui,
                    |ui| {
                        self.draw_heading(ui);
                        ui.add_space(8.0);
                        self.draw_layouts(ui, &mut todo);
                        ui.add_space(10.0);
                        self.draw_map(ui, (window.height() - 370.0).clamp(110.0, 260.0), &mut todo);
                        self.draw_for_all(ui, &mut todo);
                        ui.add_space(6.0);
                        ui.separator();
                        self.draw_profiles(ui, &mut todo);
                        ui.separator();
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut self.state.displays_on_start, t!("Show on start")).changed() {
                                save_gui_state(&self.state);
                            }
                            at_right(ui, |ui| close |= ui.add(theme::primary(t!("To the library"))).clicked());
                        });
                    },
                );
            });
        if close {
            self.displays.open = false;
        }
        if let Some(todo) = todo {
            self.do_with_displays(todo);
        }
    }

    /// What this is, and what to do next.
    fn draw_heading(&self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(t!("Your displays")).size(22.0).color(theme::text(ui)));
            let next = if self.daemon_process.is_some() {
                self.applying.fraction().map_or(t!("Applying…").to_owned(), |f| format!("{} {:.0}%", t!("Applying…"), f * 100.0))
            } else if self.displays.asking.is_some() {
                t!("Which wallpaper should all displays show?").to_owned()
            } else if self.layout_now() == Layout::Each {
                t!("Click a display to choose its wallpaper").to_owned()
            } else {
                t!("Click the picture to choose a wallpaper for all displays").to_owned()
            };
            let color = if self.displays.asking.is_some() { theme::FLAME } else { theme::MUTED };
            ui.label(RichText::new(next).color(color));
        });
    }

    fn draw_layouts(&mut self, ui: &mut egui::Ui, todo: &mut Option<Do>) {
        let now = self.displays.asking.unwrap_or(self.layout_now());
        ui.add_enabled_ui(self.daemon_process.is_none(), |ui| {
            ui.columns(3, |c| {
                let all = [
                    (Layout::Each, t!("A wallpaper for each display")),
                    (Layout::Same, t!("The same wallpaper on all displays")),
                    (Layout::Across, t!("One wallpaper across all displays")),
                ];
                for (c, (layout, name)) in c.iter_mut().zip(all) {
                    if layout_card(c, layout, name, layout == now) && layout != now {
                        *todo = Some(Do::Lay(layout));
                    }
                }
            });
        });
    }

    fn draw_map(&mut self, ui: &mut egui::Ui, height: f32, todo: &mut Option<Do>) {
        let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), height), egui::Sense::hover());
        let places = places(&self.screens, area);
        let whole = places.iter().copied().reduce(|a, b| a.union(b)).unwrap_or(area);
        let layout = self.layout_now();
        let idle = self.daemon_process.is_none();
        for (i, (screen, place)) in self.screens.iter().zip(places).enumerate() {
            let n = screen.index;
            let response = ui.interact(place, ui.id().with(("display", n)), egui::Sense::click());
            let shows = self.displays.shows.get(&n);
            let entry = shows.and_then(|p| p.as_ref()).and_then(|p| self.library.iter().find(|e| e.path == *p));
            let painter = ui.painter_at(place.expand(2.0));
            painter.rect_filled(place, 4.0, theme::CARD);
            if let Some(texture) = entry.and_then(|e| e.texture.as_ref()) {
                let part = if self.displays.spanned { whole } else { place };
                let mut uv = seen(texture.size_vec2(), part, place);
                if self.displays.flipped.contains(&n) && !self.displays.spanned && cfg!(target_os = "linux") {
                    (uv.min.x, uv.max.x) = (uv.max.x, uv.min.x);
                }
                painter.image(texture.id(), place, uv, Color32::WHITE);
            }
            let edge = if response.hovered() && idle { (2.5_f32, theme::EMBER) } else { (1.0_f32, theme::LINE) };
            painter.rect_stroke(place, 4.0, egui::Stroke::new(edge.0, edge.1));

            // Which display this is, and what it shows.
            let title = match (shows, entry) {
                (_, Some(e)) => e.title.clone(),
                (Some(_), None) => t!("A wallpaper that is not in the library").to_owned(),
                (None, _) => t!("Not a wallpaper of WallKiln").to_owned(),
            };
            let [_, _, w, h] = screen.rect;
            let mut at = place.min + Vec2::splat(5.0);
            for (text, size) in [(format!("{} · {w}x{h}", tf!("Display {n}", n = n + 1)), 13.0), (title, 11.0)] {
                let mut job = egui::text::LayoutJob::simple_singleline(text, egui::FontId::proportional(size), Color32::WHITE);
                job.wrap = egui::text::TextWrapping::truncate_at_width((place.width() - 18.0).max(0.0));
                let galley = ui.fonts(|f| f.layout_job(job));
                let back = egui::Rect::from_min_size(at, galley.size() + Vec2::new(8.0, 2.0));
                painter.rect_filled(back, 2.0, Color32::from_black_alpha(190));
                painter.galley(back.min + Vec2::new(4.0, 1.0), galley, Color32::WHITE);
                at.y = back.bottom();
            }

            let line = place.bottom() - 32.0;
            let corner = |x: f32| egui::Rect::from_min_size(egui::pos2(x, line), Vec2::splat(27.0));
            let dark = |text: &str| egui::Button::new(text.to_owned()).fill(Color32::from_black_alpha(200));
            let asked = self.displays.asking;
            let target = (layout == Layout::Each).then_some(n);
            if response.clicked() && idle {
                *todo = match (asked, entry) {
                    (Some(layout), Some(e)) => Some(Do::Everywhere(e.path.clone(), layout)),
                    (Some(_), None) => None,
                    (None, _) => Some(Do::Change(target)),
                };
            }
            if !idle {
                continue;
            }
            response.on_hover_cursor(egui::CursorIcon::PointingHand);
            // The button in the middle, as wide as there is room for between the corners.
            let label = match (asked, entry) {
                (Some(_), Some(_)) => Some((t!("Show this one"), "✔")),
                (Some(_), None) => None,
                (None, _) if layout != Layout::Each => None,
                (None, _) if shows.is_some() => Some((t!("Change wallpaper"), "✏")),
                (None, _) => Some((t!("Choose a wallpaper"), "➕")),
            };
            if let Some((words, sign)) = label {
                let font = egui::TextStyle::Button.resolve(ui.style());
                let wide = painter.layout_no_wrap(words.to_owned(), font, Color32::WHITE).size().x + 24.0;
                let fits = wide <= place.width() - 140.0;
                let size = Vec2::new(if fits { wide } else { 30.0 }, 27.0);
                let middle = egui::Rect::from_center_size(egui::pos2(place.center().x, line + 13.5), size);
                if ui.put(middle, theme::primary(if fits { words } else { sign })).on_hover_text(words).clicked() {
                    *todo = match (asked, entry) {
                        (Some(layout), Some(e)) => Some(Do::Everywhere(e.path.clone(), layout)),
                        _ => Some(Do::Change(target)),
                    };
                }
            }
            if asked.is_some() || shows.is_none() {
                continue;
            }
            // One wallpaper across all has one sound.
            if !self.displays.spanned || i == 0 {
                let on = self.displays.sound && (self.displays.spanned || !self.displays.muted.contains(&n));
                let hint = if on { t!("Turn its sound off") } else { t!("Turn its sound on") };
                if ui.put(corner(place.left() + 5.0), dark(if on { "🔊" } else { "🔇" })).on_hover_text(hint).clicked() {
                    *todo = Some(Do::Sound(n));
                }
            }
            // Windows shows them as they are.
            if cfg!(target_os = "linux") && !self.displays.spanned {
                let on = self.displays.flipped.contains(&n);
                let hint = if on { t!("Show it as it is") } else { t!("Show it as in a mirror") };
                let button = dark("⬌").fill(if on { theme::EMBER } else { Color32::from_black_alpha(200) });
                if ui.put(corner(place.left() + 37.0), button).on_hover_text(hint).clicked() {
                    *todo = Some(Do::Flip(n));
                }
            }
            if layout == Layout::Each
                && ui.put(corner(place.right() - 32.0), dark("✖")).on_hover_text(t!("Take the wallpaper off this display")).clicked()
            {
                *todo = Some(Do::Remove(Some(n)));
            }
        }
    }

    /// The buttons that are for all displays at once.
    fn draw_for_all(&mut self, ui: &mut egui::Ui, todo: &mut Option<Do>) {
        let asking = self.displays.asking;
        if self.daemon_process.is_some() || (asking.is_none() && self.layout_now() == Layout::Each) {
            return;
        }
        ui.add_space(6.0);
        ui.columns(2, |c| {
            let size = Vec2::new(c[0].available_width(), 28.0);
            let words = if asking.is_some() { t!("Choose another wallpaper") } else { t!("Change wallpaper on all displays") };
            if c[0].add_sized(size, theme::primary(words)).clicked() {
                *todo = Some(Do::Change(None));
            }
            let words = if asking.is_some() { t!("Cancel") } else { t!("Take it off all displays") };
            if c[1].add_sized(size, egui::Button::new(words)).clicked() {
                match asking {
                    Some(_) => self.displays.asking = None,
                    None => *todo = Some(Do::Remove(None)),
                }
            }
        });
    }

    fn draw_profiles(&mut self, ui: &mut egui::Ui, todo: &mut Option<Do>) {
        if let Some(mut name) = self.displays.naming.take() {
            let mut keep = true;
            ui.horizontal_wrapped(|ui| {
                let field = ui.add(egui::TextEdit::singleline(&mut name).hint_text(t!("Name of the profile")).desired_width(220.0));
                let done = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if name.is_empty() && !field.has_focus() && !done {
                    field.request_focus();
                }
                let named = !name.trim().is_empty();
                if (ui.add_enabled(named, egui::Button::new(t!("Save"))).clicked() || done) && named {
                    *todo = Some(Do::Save(name.trim().to_owned()));
                    keep = false;
                }
                keep &= !ui.button(t!("Cancel")).clicked() && !ui.input(|i| i.key_pressed(egui::Key::Escape));
            });
            self.displays.naming = keep.then_some(name);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            ui.label(t!("Profiles:")).on_hover_text(t!("A profile remembers which wallpaper is on which display"));
            for (name, profile) in &self.state.profiles {
                let button = ui.add_enabled(self.daemon_process.is_none(), egui::Button::new(name));
                if button.on_hover_text(t!("Put these wallpapers back")).clicked() {
                    *todo = Some(Do::Load(profile.clone()));
                }
                if ui.small_button("✖").on_hover_text(t!("Delete this profile")).clicked() {
                    *todo = Some(Do::Forget(name.clone()));
                }
                ui.add_space(6.0);
            }
            let any = self.displays.shows.values().any(Option::is_some);
            if ui.add_enabled(any, egui::Button::new(t!("➕ Save what is shown now"))).clicked() {
                self.displays.naming = Some(String::new());
            }
        });
    }

    fn arrangement(&self) -> Profile {
        let wallpapers = self.displays.shows.iter().filter_map(|(n, p)| Some((*n, p.clone()?))).collect();
        Profile { span: self.displays.spanned, wallpapers }
    }

    /// What each display showed comes back when each gets its own again.
    fn remember_arrangement(&mut self) {
        if self.layout_now() == Layout::Each {
            self.state.before_group = Some(self.arrangement());
            save_gui_state(&self.state);
        }
    }

    fn do_with_displays(&mut self, todo: Do) {
        match todo {
            Do::Change(target) => {
                let layout = self.displays.asking.take().unwrap_or(self.layout_now());
                if target.is_none() {
                    self.remember_arrangement();
                }
                self.set_target(target, target.is_none() && layout == Layout::Across);
                self.displays.open = false;
                self.displays.choosing = true;
                self.discover.open = false;
                // Its present wallpaper is picked, so its settings are at hand.
                let now = target.and_then(|n| self.displays.shows.get(&n).cloned().flatten());
                self.selected = now.and_then(|p| self.library.iter().position(|e| e.path == p));
            }
            Do::Remove(target) => {
                self.displays.queue.clear();
                self.set_target(target, false);
                self.stop_wallpaper();
                self.read_displays();
            }
            Do::Sound(n) => {
                let all: Vec<u32> = self.screens.iter().map(|s| s.index).collect();
                let done = if self.displays.spanned {
                    crate::playlist::set_muted(None).map(|_| ())
                } else {
                    crate::playlist::switch_sound_of(n, &all)
                };
                if let Err(e) = done {
                    self.status_msg = tf!("The sound could not be changed: {e}", e = format!("{e:#}"));
                }
                self.read_displays();
            }
            Do::Flip(n) => {
                if let Err(e) = crate::playlist::turn_around(n) {
                    self.status_msg = tf!("The display cannot be turned around: {e}", e = format!("{e:#}"));
                }
                self.read_displays();
            }
            Do::Lay(Layout::Each) => {
                self.displays.asking = None;
                if self.layout_now() == Layout::Each {
                    return;
                }
                let before = self.state.before_group.take().filter(|p| !p.wallpapers.is_empty() && !p.span);
                save_gui_state(&self.state);
                let now = self.wallpapers_shown().into_iter().next();
                match (before, now) {
                    (Some(before), _) => self.do_with_displays(Do::Load(before)),
                    (None, Some(path)) if self.displays.spanned => {
                        self.set_target(self.screens.first().map(|s| s.index), false);
                        self.start_applying(&path, None, false);
                    }
                    _ => self.set_target(self.screens.first().map(|s| s.index), false),
                }
            }
            Do::Lay(layout) => match &self.wallpapers_shown()[..] {
                [] => {
                    self.displays.asking = Some(layout);
                    self.do_with_displays(Do::Change(None));
                }
                [one] => self.do_with_displays(Do::Everywhere(one.clone(), layout)),
                _ => self.displays.asking = Some(layout),
            },
            Do::Everywhere(path, layout) => {
                self.remember_arrangement();
                self.displays.asking = None;
                self.displays.queue.clear();
                self.set_target(None, layout == Layout::Across);
                self.start_applying(&path, None, layout == Layout::Across);
            }
            Do::Save(name) => {
                self.state.profiles.insert(name.clone(), self.arrangement());
                save_gui_state(&self.state);
                self.status_msg = tf!("Profile {name} is saved.", name = name);
            }
            Do::Forget(name) => {
                self.state.profiles.remove(&name);
                save_gui_state(&self.state);
            }
            Do::Load(profile) => {
                self.displays.asking = None;
                let all: Vec<u32> = self.screens.iter().map(|s| s.index).collect();
                let (steps, gone) = profile.steps(&all, |p| p.exists());
                self.set_target(if profile.span { None } else { all.first().copied() }, profile.span);
                if !steps.is_empty() && !profile.span {
                    // Displays that were empty in it are emptied.
                    for n in all.iter().filter(|n| !profile.wallpapers.contains_key(n) && self.displays.shows.contains_key(n)) {
                        if let Err(e) = crate::plasma::restore_previous(Some(*n)) {
                            log::warn!("display {}: {e:#}", n + 1);
                        }
                    }
                }
                self.displays.queue = steps.into();
                self.apply_waiting(true);
                if gone > 0 {
                    self.status_msg = tf!("{count} wallpapers of this profile are gone.", count = gone);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(index: u32, rect: [i32; 4]) -> Screen {
        Screen { index, label: String::new(), rect }
    }

    #[test]
    fn the_map_keeps_how_the_displays_stand() {
        let area = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), Vec2::new(400.0, 200.0));
        let [a, b] = places(&[screen(0, [0, 0, 1920, 1080]), screen(1, [1920, -200, 1080, 1920])], area)[..] else { panic!() };
        assert!(area.contains_rect(a) && area.contains_rect(b));
        assert!(a.right() <= b.left() && b.top() < a.top() && b.height() > a.height());
        assert!(places(&[], area).is_empty());
    }

    #[test]
    fn a_picture_fills_its_display() {
        let place = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), Vec2::new(160.0, 90.0));
        // A square loses its top and bottom.
        let part = seen(Vec2::splat(100.0), place, place);
        assert!((part.left(), part.right()) == (0.0, 1.0) && part.top() > 0.2 && part.bottom() < 0.8);
        // The left one of two displays shows the left half of a wide picture.
        let whole = egui::Rect::from_min_size(place.min, Vec2::new(320.0, 90.0));
        assert_eq!(seen(Vec2::new(320.0, 90.0), whole, place).right(), 0.5);
    }

    #[test]
    fn a_profile_goes_to_the_displays_there_are() {
        let wallpapers = [(0, PathBuf::from("a")), (1, PathBuf::from("gone")), (2, PathBuf::from("c"))].into();
        let mut profile = Profile { span: false, wallpapers };
        let there = |p: &Path| p != Path::new("gone");
        assert_eq!(profile.steps(&[0, 1], there), (vec![("a".into(), Some(0), false)], 1));
        profile.span = true;
        assert_eq!(profile.steps(&[5], there), (vec![("a".into(), None, true)], 0));
    }
}
