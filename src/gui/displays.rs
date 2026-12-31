// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! displays.rs: the map of the displays, for those who have more than one.
//!
//! It opens with the window: pick a display, then change or remove what it shows. An arrangement of all
//! displays can be kept under a name and put back later.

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

#[derive(Default)]
pub(super) struct Displays {
    pub open: bool,
    picked: u32,
    /// What each display shows: known, but not from the library, is `Some(None)`.
    shows: BTreeMap<u32, Option<PathBuf>>,
    spanned: bool,
    sound: bool,
    muted: Vec<u32>,
    pub queue: std::collections::VecDeque<Waiting>,
    /// The name being typed for a profile.
    naming: Option<String>,
}

enum Do {
    Change,
    Remove,
    Sound(u32),
    Group,
    Save(String),
    Load(Profile),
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

impl WallkilnApp {
    /// Read what the displays show, and show them.
    pub(super) fn open_displays(&mut self) {
        self.displays.open = true;
        self.displays.naming = None;
        if let Some(n) = self.target_screen {
            self.displays.picked = n;
        }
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
        self.state.settings.sound = config.sound;
        if !self.screens.iter().any(|s| s.index == self.displays.picked) {
            self.displays.picked = self.screens[0].index;
        }
    }

    /// The next wallpaper of a profile, once the one before is there.
    pub(super) fn apply_waiting(&mut self) {
        if let Some((path, screen, span)) = self.displays.queue.pop_front() {
            self.start_applying(&path, screen, span);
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
            .fixed_size(Vec2::new((window.width() - 60.0).min(700.0), 0.0))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    close |= ui.add(egui::Button::new("⏶").frame(false)).on_hover_text(t!("To the library")).clicked();
                    ui.label(RichText::new(t!("Choose a display")).size(26.0).color(theme::text(ui)));
                });
                ui.add_space(8.0);
                self.draw_layout_choice(ui, &mut todo);
                ui.add_space(12.0);
                self.draw_map(ui, &mut todo);
                ui.add_space(12.0);
                let known = self.displays.shows.contains_key(&self.displays.picked) || self.target_screen.is_none();
                ui.columns(2, |c| {
                    let size = Vec2::new(c[0].available_width(), 30.0);
                    if c[0].add_sized(size, theme::primary(t!("Change wallpaper"))).clicked() {
                        todo = Some(Do::Change);
                    }
                    if c[1].add_enabled_ui(known, |ui| ui.add_sized(size, egui::Button::new(t!("Remove from display")))).inner.clicked() {
                        todo = Some(Do::Remove);
                    }
                });
                if ui.checkbox(&mut self.state.displays_on_start, t!("Show on start")).changed() {
                    save_gui_state(&self.state);
                }
            });
        if close {
            self.displays.open = false;
        }
        if let Some(todo) = todo {
            self.do_with_displays(todo);
        }
    }

    /// The layout, the group and the profiles.
    fn draw_layout_choice(&mut self, ui: &mut egui::Ui, todo: &mut Option<Do>) {
        let layouts =
            [t!("A wallpaper for each display"), t!("The same wallpaper on all displays"), t!("One wallpaper across all displays")];
        let now = if self.target_screen.is_some() { 0 } else { 1 + self.span as usize };
        let mut chosen = now;
        let width = ui.available_width();
        egui::ComboBox::from_id_salt("layout").selected_text(layouts[now]).width(width).show_ui(ui, |ui| {
            for (i, name) in layouts.into_iter().enumerate() {
                ui.selectable_value(&mut chosen, i, name);
            }
        });
        if chosen != now {
            self.set_target((chosen == 0).then_some(self.displays.picked), chosen == 2);
        }
        ui.columns(3, |c| {
            let size = Vec2::new(c[0].available_width(), 26.0);
            let (name, hint) = if self.displays.spanned {
                (t!("Ungroup"), t!("Each display gets its own wallpaper again"))
            } else {
                (t!("Group displays"), t!("The wallpaper of the chosen display goes over all displays"))
            };
            let group = c[0].add_enabled_ui(self.shown_on_picked().is_some(), |ui| ui.add_sized(size, egui::Button::new(name))).inner;
            if group.on_hover_text(hint).clicked() {
                *todo = Some(Do::Group);
            }
            let load = egui::Button::new(t!("Load profile ⏷")).min_size(size);
            let centred = egui::Layout::centered_and_justified(egui::Direction::LeftToRight);
            c[1].allocate_ui_with_layout(size, centred, |ui| {
                if self.state.profiles.is_empty() {
                    ui.disable();
                }
                egui::menu::menu_custom_button(ui, load, |ui| {
                    ui.set_min_width(160.0);
                    let mut gone = None;
                    for (name, profile) in &self.state.profiles {
                        ui.horizontal(|ui| {
                            if ui.button(name).clicked() {
                                *todo = Some(Do::Load(profile.clone()));
                                ui.close_menu();
                            }
                            if ui.small_button("✖").on_hover_text(t!("Remove")).clicked() {
                                gone = Some(name.clone());
                            }
                        });
                    }
                    if let Some(name) = gone {
                        self.state.profiles.remove(&name);
                        save_gui_state(&self.state);
                    }
                });
            });
            let any = self.displays.shows.values().any(Option::is_some);
            if c[2].add_enabled_ui(any, |ui| ui.add_sized(size, egui::Button::new(t!("Save profile")))).inner.clicked() {
                self.displays.naming = Some(String::new());
            }
        });
        if let Some(mut name) = self.displays.naming.take() {
            let mut keep = true;
            ui.horizontal(|ui| {
                let field = ui.add(egui::TextEdit::singleline(&mut name).hint_text(t!("Name of the profile")).desired_width(260.0));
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
        }
    }

    fn arrangement(&self) -> Profile {
        let wallpapers = self.displays.shows.iter().filter_map(|(n, p)| Some((*n, p.clone()?))).collect();
        Profile { span: self.displays.spanned, wallpapers }
    }

    fn shown_on_picked(&self) -> Option<PathBuf> {
        self.displays.shows.get(&self.displays.picked).cloned().flatten()
    }

    fn draw_map(&mut self, ui: &mut egui::Ui, todo: &mut Option<Do>) {
        let (area, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 210.0), egui::Sense::hover());
        let places = places(&self.screens, area);
        let whole = places.iter().copied().reduce(|a, b| a.union(b)).unwrap_or(area);
        let mut picked = None;
        for (screen, place) in self.screens.iter().zip(places) {
            let n = screen.index;
            let response = ui.interact(place, ui.id().with(("display", n)), egui::Sense::click());
            let shows = self.displays.shows.get(&n);
            let entry = shows.and_then(|p| p.as_ref()).and_then(|p| self.library.iter().find(|e| e.path == *p));
            let painter = ui.painter_at(place.expand(2.0));
            painter.rect_filled(place, 4.0, if shows.is_some() { theme::CARD } else { Color32::from_gray(0xc8) });
            if let Some(texture) = entry.and_then(|e| e.texture.as_ref()) {
                let part = if self.displays.spanned { whole } else { place };
                painter.image(texture.id(), place, seen(texture.size_vec2(), part, place), Color32::WHITE);
            }
            // Without a display of its own to pick, all are meant.
            let chosen = self.target_screen.is_none() || self.displays.picked == n;
            let edge = if chosen { egui::Stroke::new(3.0_f32, theme::EMBER) } else { egui::Stroke::new(1.0_f32, theme::LINE) };
            painter.rect_stroke(place, 4.0, edge);

            let [_, _, w, h] = screen.rect;
            let label = |at: egui::Pos2, align: egui::Align2, text: String| {
                let font = egui::FontId::proportional(11.0);
                let galley = painter.layout_no_wrap(text, font, Color32::WHITE);
                let rect = align.anchor_size(at, galley.size() + Vec2::new(8.0, 4.0));
                painter.rect_filled(rect, 2.0, Color32::from_black_alpha(190));
                painter.galley(rect.min + Vec2::new(4.0, 2.0), galley, Color32::WHITE);
            };
            label(place.min + Vec2::splat(4.0), egui::Align2::LEFT_TOP, format!("{w}x{h}, {}", tf!("Display {n}", n = n + 1)));
            painter.circle_filled(place.center(), 17.0, Color32::from_black_alpha(170));
            let big = egui::FontId::proportional(15.0);
            painter.text(place.center(), egui::Align2::CENTER_CENTER, (n + 1).to_string(), big, Color32::WHITE);

            let hint = match (shows, entry) {
                (_, Some(e)) => e.title.clone(),
                (Some(_), None) => t!("A wallpaper that is not in the library").to_owned(),
                (None, _) => t!("Not a wallpaper of WallKiln").to_owned(),
            };
            let on = self.displays.sound && (self.displays.spanned || !self.displays.muted.contains(&n));
            let corner = egui::Rect::from_min_size(place.left_bottom() + Vec2::new(4.0, -28.0), Vec2::splat(24.0));
            let speaker = egui::Button::new(if on { "🔊" } else { "🔇" }).fill(Color32::from_black_alpha(190));
            if ui.put(corner, speaker).on_hover_text(if on { t!("Turn its sound off") } else { t!("Turn its sound on") }).clicked() {
                *todo = Some(Do::Sound(n));
            }
            if response.clicked() || response.secondary_clicked() || response.double_clicked() {
                picked = Some(n);
            }
            if response.double_clicked() {
                *todo = Some(Do::Change);
            }
            response.context_menu(|ui| {
                if ui.button(t!("Change wallpaper")).clicked() {
                    *todo = Some(Do::Change);
                    ui.close_menu();
                }
                if ui.add_enabled(shows.is_some(), egui::Button::new(t!("Remove from display"))).clicked() {
                    *todo = Some(Do::Remove);
                    ui.close_menu();
                }
            });
            response.on_hover_text(hint);
        }
        if let Some(n) = picked {
            self.displays.picked = n;
            if self.target_screen.is_some() {
                self.set_target(Some(n), false);
            }
        }
    }

    fn do_with_displays(&mut self, todo: Do) {
        match todo {
            Do::Change => {
                self.displays.open = false;
                self.discover.open = false;
                // Its present wallpaper is picked, so its settings are at hand.
                let now = self.shown_on_picked();
                self.selected = now.and_then(|p| self.library.iter().position(|e| e.path == p));
                self.status_msg = match self.target_screen {
                    Some(n) => tf!("Pick a wallpaper for display {n}, then Apply.", n = n + 1),
                    None => t!("Pick a wallpaper for all displays, then Apply.").into(),
                };
            }
            Do::Remove => {
                self.displays.queue.clear();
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
            Do::Group => {
                let Some(path) = self.shown_on_picked() else { return };
                let span = !self.displays.spanned;
                // What was there before the group comes back after it.
                if span {
                    self.state.before_group = Some(self.arrangement());
                    save_gui_state(&self.state);
                } else if let Some(before) = self.state.before_group.take().filter(|p| !p.wallpapers.is_empty()) {
                    save_gui_state(&self.state);
                    return self.do_with_displays(Do::Load(before));
                }
                self.displays.queue.clear();
                self.set_target(if span { None } else { Some(self.displays.picked) }, span);
                self.start_applying(&path, None, span);
            }
            Do::Save(name) => {
                self.state.profiles.insert(name.clone(), self.arrangement());
                save_gui_state(&self.state);
                self.status_msg = tf!("Profile {name} is saved.", name = name);
            }
            Do::Load(profile) => {
                let all: Vec<u32> = self.screens.iter().map(|s| s.index).collect();
                let (steps, gone) = profile.steps(&all, |p| p.exists());
                self.displays.queue = steps.into();
                self.set_target(if profile.span { None } else { Some(self.displays.picked) }, profile.span);
                self.apply_waiting();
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
