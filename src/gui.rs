// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! gui.rs — egui-based wallpaper library picker and manager.
//!
//! # Layout
//! ```text
//! ┌──────────────────────────────────────────────────┐
//! │ [+ Add Folder] [path input]  [Stop] [⚙ Settings] │  ← top bar
//! ├──────────────────────────────────────────────────┤
//! │  ┌──────┐ ┌──────┐ ┌──────┐ ┌──────┐            │
//! │  │ prev │ │ prev │ │ prev │ │ prev │            │  ← library grid
//! │  │title │ │      │ │      │ │      │            │
//! │  │type  │ │      │ │      │ │      │            │
//! │  │●works│ │      │ │      │ │      │            │
//! │  └──────┘ └──────┘ └──────┘ └──────┘            │
//! ├──────────────────────────────────────────────────┤
//! │ [Apply] [Prepare video]                          │  ← action bar
//! └──────────────────────────────────────────────────┘
//! ```

mod assistants;
mod daynight;
mod discover;
mod displays;
pub(crate) use displays::profile;
#[cfg(target_os = "linux")]
mod dnd_wayland;
mod dropped;
mod lights;
mod online;
mod playback;
mod playlists;
mod progress;
pub mod properties;
mod rich;
mod shelves;
mod showing;
mod storage;
mod theme;
mod update;
mod words;

use eframe::egui;
use egui::{Color32, RichText, TextureHandle, Vec2};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Child;

// ── Persistent state ──────────────────────────────────────────────────────────

#[derive(Serialize, Deserialize, Default, Clone)]
struct GuiState {
    library_paths: Vec<PathBuf>,
    settings: GuiSettings,
    last_applied: Option<PathBuf>,
    /// Screen chosen for Apply: "all" or a screen index; absent until the user picks one.
    target_screen: Option<String>,
    /// Folders outside the library the user removed from the window.
    #[serde(default)]
    hidden: Vec<PathBuf>,
    /// Names the user gave to wallpapers.
    #[serde(default)]
    names: std::collections::BTreeMap<PathBuf, String>,
    /// The duplicates from before WallKiln removed them by itself are gone.
    #[serde(default)]
    duplicates_cleaned: bool,
    /// The map of the displays opens with the window, when there are several.
    #[serde(default = "yes")]
    displays_on_start: bool,
    /// Arrangements of the displays, by name.
    #[serde(default)]
    profiles: std::collections::BTreeMap<String, displays::Profile>,
    /// What the displays showed before one wallpaper went over all of them.
    #[serde(default)]
    before_group: Option<displays::Profile>,
    /// Favourites and the folders of the library.
    #[serde(default)]
    shelves: shelves::Shelves,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
struct GuiSettings {
    // `mute` of earlier versions did nothing; sound now starts off for everyone.
    sound: bool,
    sound_output: String,
    start_at_login: bool,
    /// Ask the catalogue's server for a newer version when the window opens.
    look_for_updates: bool,
    /// Rendered scenes: frames per second (30 or 60) and the longer side.
    render_fps: u32,
    render_size: u32,
    /// Frames a second at most of live scenes and pages with nothing of their own (`showing.rs`); 0: as above.
    #[serde(skip)]
    frame_limit: u32,
    /// HDR scenes glow as with post-processing on Ultra.
    hdr_glow: bool,
    smooth_edges: u32,
    /// How many gigabytes rendered scenes may take.
    video_cache_gb: u32,
    /// Code of the language (`i18n::LANGUAGES`); empty takes the settings file's.
    language: String,
    /// Minutes a wallpaper of the playlist stays (0: until `wallkiln next`), and whether in any order.
    playlist_minutes: u32,
    playlist_shuffle: bool,
    /// How a new wallpaper takes the place of the old one, and for how long; kept in the settings file alone.
    #[serde(skip)]
    transition: String,
    #[serde(skip)]
    transition_ms: u32,
    #[serde(skip)]
    screensaver_minutes: u32,
    /// How the playlist tells day from night; kept in the settings file alone.
    #[serde(skip)]
    daynight: crate::daynight::DayNight,
    /// The lights of the keyboard and the case follow the wallpaper, through OpenRGB.
    lights: bool,
    #[serde(skip)]
    extras: lights::Extras,
}

impl Default for GuiSettings {
    fn default() -> Self {
        Self {
            sound: false,
            sound_output: String::new(),
            start_at_login: false,
            look_for_updates: true,
            render_fps: 30,
            frame_limit: 0,
            render_size: 1920,
            hdr_glow: false,
            smooth_edges: 0,
            video_cache_gb: 2,
            language: String::new(),
            playlist_minutes: 0,
            playlist_shuffle: false,
            transition: String::new(),
            transition_ms: 1500,
            screensaver_minutes: 0,
            daynight: Default::default(),
            lights: false,
            extras: Default::default(),
        }
    }
}

// ── Library entry ─────────────────────────────────────────────────────────────

#[derive(Clone)]
pub(crate) enum WallpaperStatus {
    Works,
    Partial(Vec<String>),
    NotSupported(String),
}

impl WallpaperStatus {
    fn badge_text(&self) -> &str {
        match self {
            Self::Works => t!("works"),
            Self::Partial(_) => t!("partial"),
            Self::NotSupported(_) => t!("unsupported"),
        }
    }

    fn badge_color(&self) -> Color32 {
        match self {
            Self::Works => Color32::from_rgb(0x7c, 0xc9, 0x8a),
            Self::Partial(_) => theme::FLAME,
            Self::NotSupported(_) => theme::ERROR,
        }
    }
}

struct LibEntry {
    path: PathBuf,
    /// What it is listed as: the user's name for it, or its own without Chinese.
    title: String,
    /// The title in its project.json, by which copies are recognised.
    own_title: String,
    kind: String,
    status: WallpaperStatus,
    preview_path: Option<PathBuf>,
    texture: Option<TextureHandle>,
    /// The editor can open it.
    editable: bool,
    /// Made in the editor: each object in it can be moved there.
    layered: bool,
    /// The page from the internet it loads (`address.rs`).
    online: Option<String>,
}

/// The columns of the list view.
const COLUMNS: [&str; 2] = ["Name", "Type"];

impl LibEntry {
    /// The text of one of `COLUMNS`.
    fn column(&self, column: usize) -> &str {
        match column {
            0 => &self.title,
            _ => &self.kind,
        }
    }
}

/// A scene whose settings changed is drawn live with the new ones at once, and
/// its video is rendered when the user has stopped changing them.
#[cfg(windows)]
struct Retune {
    folder: PathBuf,
    changed: std::time::Instant,
    /// It is drawn live with its latest settings.
    tried: bool,
}

#[cfg(windows)]
impl Retune {
    /// A slider gives many values a second: the scene starts over once it rests.
    const TRY_AFTER: std::time::Duration = std::time::Duration::from_millis(300);
    const RENDER_AFTER: std::time::Duration = std::time::Duration::from_secs(3);
}

/// What the details panel was asked to do with its wallpaper.
enum Asked {
    Nothing,
    Apply,
    Edit,
    /// Open a picture in the editor, to make it move.
    Alive,
    Rename,
    /// Copy what only Steam has of it into the library.
    Keep,
}

impl LibEntry {
    /// A still picture, which "Bring to life" can open.
    fn is_picture(&self) -> bool {
        self.editable && self.kind == "image"
    }
}

// ── App ───────────────────────────────────────────────────────────────────────

pub struct WallkilnApp {
    edited: (std::sync::mpsc::Sender<Edited>, std::sync::mpsc::Receiver<Edited>), // what open editors tell
    state: GuiState,
    library: Vec<LibEntry>,
    /// Second copies of wallpapers in `library`, not listed but remembered.
    twins: Vec<PathBuf>,
    selected: Option<usize>,
    settings_open: bool,
    sound_outputs: Vec<(String, String)>, // read when Settings opens
    found: lights::Found,                 // the same
    running: Vec<String>,                 // so are the programs that run
    playback_window: playback::Window,
    /// The wallpapers of the playlist, as the settings file has them.
    playlist: Vec<PathBuf>,
    /// Those for the night.
    night_playlist: Vec<PathBuf>,
    /// The named playlists and their wallpapers.
    named_lists: Vec<(String, Vec<PathBuf>)>,
    lists_window: playlists::Window,
    add_folder_buf: String,        // text field for Add Folder
    daemon_process: Option<Child>, // child `wallkiln run` process
    applying: progress::Progress,  // of the scene that process renders, if it does
    #[cfg(windows)]
    retune: Option<Retune>, // a scene whose settings have just changed
    preparing: Option<(Child, String)>, // child `wallkiln convert` and its title
    prepared: progress::Progress,  // of the scene being prepared
    status_msg: String,            // status bar message
    screens: Vec<crate::plasma::Screen>,
    /// The screens too, but the parts instead of a divided one.
    places: Vec<crate::plasma::Screen>,
    target_screen: Option<u32>, // None = every monitor
    span: bool,                 // then one wallpaper over all of them
    filter: &'static str,       // wallpaper type shown, "all" for every one
    search: String,             // words the title or folder name must contain
    focus_search: bool,
    list_view: bool,
    sort: (usize, bool), // list view: the column (of COLUMNS) it is sorted by, and whether backwards
    columns: [f32; 2],   // list view: each column's share of the width
    picking: Option<std::sync::mpsc::Receiver<Result<String, ()>>>, // open file dialog
    importing: Option<std::sync::mpsc::Receiver<Result<Vec<PathBuf>, String>>>,
    marked: std::collections::HashSet<PathBuf>, // Ctrl+A / Ctrl+click: wallpapers to export together
    save_for: Option<Vec<(PathBuf, bool)>>,     // wallpapers to export and whether each is a scene
    exporting: Option<(Child, PathBuf, PathBuf, String)>, // `wallkiln export`, folder, ZIP and title
    export_queue: Vec<(PathBuf, bool, PathBuf)>, // still waiting: folder, scene, ZIP
    export_total: usize,
    export_failed: usize,
    export_rights: usize,
    /// How many of them have music in them.
    export_music: usize,
    exported: progress::Progress,              // of the wallpaper being exported
    confirm_remove: Option<PathBuf>,           // a library copy waiting for "move to trash?"
    confirm_remove_many: Option<Vec<PathBuf>>, // the same for several at once
    shelf: shelves::View,                      // which favourites and folder are shown
    online: online::Online,                    // dialogs of wallpapers from the internet
    drops: dropped::Drops,                     // files dragged into the window
    renaming: Option<(PathBuf, String)>,       // a wallpaper and the name being typed for it
    storage: storage::Storage,
    assistants: assistants::Assistants,
    discover: discover::Discover,
    displays: displays::Displays,
    update: update::Update,
    previews: Previews,                // pictures decoded off the drawing thread
    plugin_updated: bool,              // Plasma still runs an older copy of the plugin
    props: Option<properties::Panel>,  // settings of the selected wallpaper
    display: Option<showing::Section>, // how it is shown
    logo: Option<TextureHandle>,       // for the top bar and the empty library
    hovered: Option<usize>,            // card under the mouse in the last frame
}

/// What an editor window tells this one.
enum Edited {
    Saved(PathBuf),
    Applied(PathBuf),
    /// A scene becomes a video first.
    Rendering,
    Failed(String),
}

/// Preview pictures are decoded on a thread of their own: reading dozens of
/// them in the first frame kept the window blank for seconds.
struct Previews {
    ask: std::sync::mpsc::Sender<PathBuf>,
    done: std::sync::mpsc::Receiver<(PathBuf, Option<egui::ColorImage>)>,
}

impl Previews {
    fn start(ctx: egui::Context) -> Self {
        let (ask, asked) = std::sync::mpsc::channel::<PathBuf>();
        let (send, done) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            for path in asked {
                let image = decode_preview(&path);
                if send.send((path, image)).is_err() {
                    break;
                }
                ctx.request_repaint();
            }
        });
        Self { ask, done }
    }
}

impl WallkilnApp {
    pub fn new(cc: &eframe::CreationContext<'_>, restore: bool) -> Self {
        theme::apply(&cc.egui_ctx);
        let logo = crate::desktop::icon_rgba(crate::desktop::ICON_256).map(|(rgba, w, h)| {
            let image = egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
            cc.egui_ctx.load_texture("wallkiln-logo", image, Default::default())
        });
        add_cjk_font(&cc.egui_ctx);

        let state = load_gui_state();
        let mut app = Self {
            edited: std::sync::mpsc::channel(),
            library: Vec::new(),
            twins: Vec::new(),
            selected: None,
            settings_open: false,
            sound_outputs: Vec::new(),
            found: Default::default(),
            running: Vec::new(),
            playback_window: Default::default(),
            playlist: Vec::new(),
            night_playlist: Vec::new(),
            named_lists: Vec::new(),
            lists_window: Default::default(),
            add_folder_buf: String::new(),
            daemon_process: None,
            applying: Default::default(),
            #[cfg(windows)]
            retune: None,
            preparing: None,
            prepared: Default::default(),
            status_msg: String::new(),
            screens: crate::plasma::screens(),
            places: crate::plasma::places(),
            target_screen: None,
            span: false,
            filter: "all",
            search: String::new(),
            focus_search: false,
            list_view: false,
            sort: (0, false),
            columns: [0.75, 0.25],
            picking: None,
            importing: None,
            marked: Default::default(),
            save_for: None,
            exporting: None,
            export_queue: Vec::new(),
            export_total: 0,
            export_failed: 0,
            export_rights: 0,
            export_music: 0,
            exported: Default::default(),
            confirm_remove: None,
            confirm_remove_many: None,
            shelf: Default::default(),
            online: Default::default(),
            drops: dropped::Drops::new(cc),
            renaming: None,
            storage: Default::default(),
            assistants: Default::default(),
            discover: Default::default(),
            displays: Default::default(),
            update: Default::default(),
            previews: Previews::start(cc.egui_ctx.clone()),
            plugin_updated: crate::plasma::plugin_waits_for_restart(),
            props: None,
            display: None,
            logo,
            hovered: None,
            state: state.clone(),
        };
        app.read_lists();
        // The screen chosen last time; Screen 1 at first or when that screen is gone.
        if app.places.len() > 1 {
            let saved = state.target_screen.as_deref();
            app.span = saved == Some("span");
            app.target_screen = match saved {
                Some("all" | "span") => None,
                _ => saved
                    .and_then(|n| n.parse().ok())
                    .filter(|n| app.places.iter().any(|s| s.index == *n))
                    .or(app.places.first().map(|s| s.index)),
            };
        }

        // Rewrite the entry so that it points at this program.
        if state.settings.start_at_login {
            set_autostart(true);
        }

        app.load_library();
        if !state.duplicates_cleaned {
            app.clean_duplicates();
        }
        if state.settings.look_for_updates {
            app.update.ask(&cc.egui_ctx);
        }

        if restore {
            if let Some(path) = state.last_applied.clone() {
                app.apply_wallpaper(&path);
            }
        } else if app.screens.len() > 1 && app.state.displays_on_start {
            app.open_displays();
        }

        app
    }

    // ── Library management ────────────────────────────────────────────────────

    /// Everything the window lists: what it listed before, the library, and Steam.
    fn load_library(&mut self) {
        for p in self.state.library_paths.clone().into_iter().chain(crate::library::folders()).chain(workshop_folders()) {
            self.add_path(p);
        }
        self.drop_superseded();
        self.status_msg.clear();
    }

    /// What was put into the library, or downloaded by Steam, while another window was in front.
    fn list_new_folders(&mut self) {
        if self.importing.is_some() || self.library_moves() {
            return;
        }
        let known: std::collections::HashSet<&PathBuf> =
            self.library.iter().map(|e| &e.path).chain(&self.twins).chain(&self.state.hidden).collect();
        let found = unlisted(crate::library::folders().into_iter().chain(workshop_folders()), &known);
        let before = self.library.len();
        for path in found {
            self.add_path(path);
        }
        if self.library.len() == before {
            return;
        }
        // The list may become shorter before the selected one.
        let selected = self.selected.and_then(|i| self.library.get(i)).map(|e| e.path.clone());
        self.drop_superseded();
        // Settings being changed stay open.
        let props = self.props.take();
        self.recheck_presets();
        self.props = props;
        self.selected = selected.and_then(|path| self.library.iter().position(|e| e.path == path));
        self.sync_state();
    }

    fn add_path(&mut self, path: PathBuf) {
        if !path.exists() {
            self.status_msg = tf!("Path not found: {path}", path = path.display());
            return;
        }
        // Avoid duplicates
        if self.library.iter().any(|e| e.path == path) || self.state.hidden.contains(&path) {
            return;
        }
        // What stands in for a missing wallpaper belongs to its preset; earlier
        // versions installed it into the library.
        if crate::standin::is_one(&path) {
            return;
        }

        let (own_title, kind) = folder_info(&path);
        let title = self.listed_as(&path, &own_title);
        let status = check_status(&path);
        let preview_path = find_preview(&path);
        if let Some(p) = &preview_path {
            let _ = self.previews.ask.send(p.clone());
        }

        let editable = crate::editor::can_edit(&path);
        let layered = crate::editor::is_design(&path);
        let online = crate::address::of(&crate::library::resolve_preset(&path).0);
        self.library.push(LibEntry { path, title, own_title, kind, status, preview_path, texture: None, editable, layered, online });
    }

    fn listed_as(&self, path: &Path, own_title: &str) -> String {
        listed_as(&self.state, path, own_title)
    }

    /// Give a wallpaper another name in this window; an empty one brings back
    /// its own. The wallpaper's files stay as they are.
    fn rename(&mut self, path: &Path, name: &str) {
        let name = name.trim();
        self.state.names.remove(path);
        let Some(at) = self.library.iter().position(|e| e.path == path) else { return };
        let own = self.listed_as(path, &self.library[at].own_title);
        if !name.is_empty() && name != own {
            self.state.names.insert(path.to_path_buf(), name.to_owned());
        }
        self.library[at].title = self.listed_as(path, &self.library[at].own_title);
        save_gui_state(&self.state);
    }

    fn draw_rename(&mut self, ctx: &egui::Context) {
        let Some((path, mut name)) = self.renaming.take() else { return };
        let (mut done, mut cancel) = (false, ctx.input(|i| i.key_pressed(egui::Key::Escape)));
        egui::Window::new(t!("Rename")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(
            ctx,
            |ui| {
                let field = ui.add(egui::TextEdit::singleline(&mut name).desired_width(300.0));
                done = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if !field.has_focus() && !done {
                    field.request_focus();
                }
                ui.horizontal(|ui| {
                    done |= ui.button(t!("Rename")).clicked();
                    cancel |= ui.button(t!("Cancel")).clicked();
                });
            },
        );
        if done {
            self.rename(&path, &name);
        } else if !cancel {
            self.renaming = Some((path, name));
        }
    }

    /// Open the editor, a window of its own, for a new wallpaper or for `folder`.
    fn open_editor(&mut self, ctx: &egui::Context, folder: Option<&Path>, alive: bool) {
        let mut command = std::process::Command::new(crate::desktop::executable());
        command.arg("editor").args(folder).stdin(std::process::Stdio::null());
        if alive {
            command.arg("--alive");
        }
        match command.stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped()).spawn() {
            Ok(mut child) => {
                self.status_msg = t!("The editor opens in a window of its own.").into();
                let (send, ctx) = (self.edited.0.clone(), ctx.clone());
                std::thread::spawn(move || {
                    use std::io::{BufRead, Read};
                    let errors = child.stderr.take().map(|mut e| {
                        std::thread::spawn(move || {
                            let mut text = String::new();
                            let _ = e.read_to_string(&mut text);
                            text
                        })
                    });
                    if let Some(out) = child.stdout.take() {
                        for line in std::io::BufReader::new(out).lines().map_while(Result::ok) {
                            let told = line.strip_prefix("saved ").map(|p| Edited::Saved(p.into()));
                            let told = told.or_else(|| line.strip_prefix("applied ").map(|p| Edited::Applied(p.into())));
                            let told = told.or_else(|| line.starts_with("rendering ").then_some(Edited::Rendering));
                            if let Some(told) = told {
                                let _ = send.send(told);
                                ctx.request_repaint();
                            }
                        }
                    }
                    if !child.wait().is_ok_and(|s| s.success()) {
                        let text = errors.and_then(|e| e.join().ok()).unwrap_or_default();
                        let why = text.lines().find(|l| l.starts_with("Error: ")).unwrap_or("Error: it ended early").to_owned();
                        let _ = send.send(Edited::Failed(tf!("The editor could not go on. {why}", why = why)));
                        ctx.request_repaint();
                    }
                });
            }
            Err(e) => self.status_msg = tf!("Failed to start: {e}", e = e),
        }
    }

    /// Take in what the editors have saved.
    fn read_edited(&mut self) {
        while let Ok(told) = self.edited.1.try_recv() {
            match told {
                Edited::Saved(folder) => {
                    let title = folder_info(&folder).0;
                    self.show_imported(Ok(vec![folder]));
                    self.status_msg = tf!("{title} is saved in the library.", title = title);
                }
                Edited::Applied(folder) => {
                    log::info!("the editor applied {}", folder.display());
                    self.state.last_applied = Some(folder);
                    save_gui_state(&self.state);
                    self.status_msg = t!("Wallpaper applied.").into();
                }
                Edited::Rendering => {
                    self.status_msg =
                        t!("A video of the scene is made for the editor, which opens then. This can take some minutes.").into();
                }
                Edited::Failed(why) => self.status_msg = why,
            }
        }
    }

    /// Presets may work now that another wallpaper has come, or no longer.
    fn recheck_presets(&mut self) {
        for entry in &mut self.library {
            if crate::library::read_project(&entry.path).is_ok_and(|p| p["dependency"].is_string()) {
                entry.kind = folder_info(&entry.path).1;
                entry.status = check_status(&entry.path);
            }
        }
        self.props = None;
    }

    /// Import a file, archive or folder, off the drawing thread: converting
    /// and copying can take a while.
    fn add_entry(&mut self, path: PathBuf) {
        self.add_entries(vec![path]);
    }

    /// The same for several, as dropped into the window. What cannot be
    /// imported is named and does not hold the others up.
    fn add_entries(&mut self, paths: Vec<PathBuf>) {
        // Picked again by hand: no longer hidden.
        self.state.hidden.retain(|h| !paths.contains(h));
        if self.importing.is_some() {
            self.status_msg = t!("Still importing the previous one.").into();
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        self.importing = Some(receive);
        self.status_msg = t!("Importing…").into();
        let failures = self.drops.failures();
        std::thread::spawn(move || {
            let mut added: Vec<PathBuf> = Vec::new();
            let mut failed = Vec::new();
            for path in paths {
                let one = crate::library::root()
                    .ok_or_else(|| anyhow::anyhow!("no data directory"))
                    .and_then(|root| crate::library::import(&path, &root));
                match one {
                    Ok(folders) => added.extend(folders.into_iter().filter(|f| !added.contains(f)).collect::<Vec<_>>()),
                    Err(e) => failed.push(format!("{e:#}")),
                }
            }
            let _ = send.send(if added.is_empty() {
                Err(failed.join("; "))
            } else {
                if let Ok(mut told) = failures.lock() {
                    *told = failed;
                }
                Ok(added)
            });
        });
    }

    fn keep_from_steam(&mut self, path: &Path) {
        if self.importing.is_some() {
            self.status_msg = t!("Still importing the previous one.").into();
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        self.importing = Some(receive);
        self.status_msg = t!("Copying from Steam…").into();
        let folders = crate::library::only_in_steam(path);
        std::thread::spawn(move || {
            let kept = crate::library::root()
                .ok_or_else(|| anyhow::anyhow!("no data directory"))
                .and_then(|root| crate::library::keep(&folders, &root));
            let _ = send.send(kept.map_err(|e| format!("{e:#}")));
        });
    }

    /// Copy what Wallpaper Engine has and the library lacks, in the background.
    fn import_wallpaper_engine(&mut self) {
        if self.importing.is_some() {
            self.status_msg = t!("Still importing the previous one.").into();
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        self.importing = Some(receive);
        self.status_msg = t!("Copying wallpapers from Wallpaper Engine…").into();
        std::thread::spawn(move || {
            let report = crate::library::root()
                .ok_or_else(|| anyhow::anyhow!("no data directory"))
                .and_then(|root| crate::library::import_wallpaper_engine(&root));
            let _ = send.send(match report {
                Ok(r) if r.copied.is_empty() && r.failed.is_empty() => {
                    Err(tf!("Nothing new: all {count} Wallpaper Engine wallpapers are in the library.", count = r.already))
                }
                Ok(r) => {
                    for f in &r.failed {
                        log::warn!("not copied: {f}");
                    }
                    Ok(r.copied)
                }
                Err(e) => Err(format!("{e:#}")),
            });
        });
    }

    /// A Wallpaper Engine wallpaper that was copied into the library is listed
    /// once: as the copy.
    fn drop_superseded(&mut self) {
        // The star and the folder go over to the copy.
        for entry in &self.library {
            if let Some(copy) = crate::library::imported_copy(&entry.path).filter(|copy| *copy != entry.path) {
                self.state.shelves.carry(&entry.path, &copy);
            }
        }
        self.library.retain(|e| crate::library::imported_copy(&e.path).is_none_or(|copy| copy == e.path));
        self.drop_twins();
    }

    /// The same wallpaper from a ZIP and from Steam is listed once. No file is
    /// touched, and the other copy comes back when the listed one goes.
    fn drop_twins(&mut self) {
        let steam = crate::library::wallpaper_engine_folders();
        let copies: Vec<Copy> = self
            .library
            .iter()
            .map(|e| Copy {
                title: e.own_title.trim().to_lowercase(),
                kind: &e.kind,
                usable: !matches!(e.status, WallpaperStatus::NotSupported(_)),
                steam: steam.contains(&e.path),
            })
            .collect();
        let drop = second_copies(&copies);
        let mut at = 0;
        let twins = &mut self.twins;
        self.library.retain(|e| {
            at += 1;
            if drop.contains(&(at - 1)) {
                twins.push(e.path.clone());
                return false;
            }
            true
        });
    }

    fn show_imported(&mut self, added: Result<Vec<PathBuf>, String>) {
        let folders = match added {
            Ok(folders) => folders,
            Err(e) => {
                self.status_msg = e;
                return;
            }
        };
        for folder in &folders {
            // Importing again replaces the files, so read the entry anew.
            self.library.retain(|e| &e.path != folder);
            self.add_path(folder.clone());
        }
        self.drop_superseded();
        self.recheck_presets();
        // The new one may be listed as its other copy.
        self.selected = folders.first().and_then(|f| {
            let title = folder_info(f).0;
            self.library.iter().position(|e| &e.path == f).or_else(|| self.library.iter().position(|e| e.own_title == title))
        });
        self.sync_state();
        // Show it even if another kind only was listed.
        self.filter = "all";
        self.shelf.show_all();
        self.status_msg = match folders.len() {
            1 => t!("Imported. Double-click it to apply.").into(),
            n => tf!("Imported {n} wallpapers. Double-click one to apply.", n = n),
        };
    }

    /// Ask where to save the marked wallpapers, or else the selected one, as ZIPs.
    fn export_selected(&mut self) {
        if self.picking.is_some() || self.exporting.is_some() {
            return;
        }
        let items: Vec<(PathBuf, bool)> = if self.marked.is_empty() {
            self.selected.and_then(|i| self.library.get(i)).map(|e| (e.path.clone(), e.kind == "scene")).into_iter().collect()
        } else {
            self.library.iter().filter(|e| self.marked.contains(&e.path)).map(|e| (e.path.clone(), e.kind == "scene")).collect()
        };
        let Some((first, _)) = items.first() else { return };
        let many = items.len() > 1;
        let name = file_name(&folder_info(first).0);
        self.save_for = Some(items);
        let (send, receive) = std::sync::mpsc::channel();
        self.picking = Some(receive);
        std::thread::spawn(move || {
            let start = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
            let _ = send.send(if many {
                ask_path(t!("Export wallpapers to a folder"), Pick::Folder, &start)
            } else {
                ask_path(t!("Export wallpaper"), Pick::SaveZip, &start.join(format!("{name}.zip")))
            });
        });
    }

    /// `target` is the ZIP for one wallpaper, a folder for several.
    fn start_export(&mut self, target: PathBuf) {
        let Some(items) = self.save_for.take() else { return };
        let many = items.len() > 1;
        let mut taken = std::collections::HashSet::new();
        self.export_queue = items
            .into_iter()
            .map(|(folder, scene)| {
                let zip = if many {
                    target.join(free_zip_name(&file_name(&folder_info(&folder).0), &mut taken, &target))
                } else {
                    target.clone()
                };
                (folder, scene, zip)
            })
            .collect();
        self.export_total = self.export_queue.len();
        self.export_failed = 0;
        self.export_rights = 0;
        self.export_music = 0;
        self.next_export();
    }

    fn next_export(&mut self) {
        while !self.export_queue.is_empty() {
            let (folder, scene, zip) = self.export_queue.remove(0);
            let title = folder_info(&folder).0;
            let mut command = std::process::Command::new(crate::desktop::executable());
            command.arg("export").arg(&folder).arg(&zip);
            if scene {
                command.arg("--as-video");
            }
            let number = self.export_total - self.export_queue.len();
            match progress::Progress::spawn(command.stdout(std::process::Stdio::null())) {
                Ok((child, progress)) => {
                    self.exported = progress;
                    let of = if self.export_total > 1 {
                        tf!(" ({number} of {total})", number = number, total = self.export_total)
                    } else {
                        String::new()
                    };
                    self.status_msg = tf!(
                        "Exporting {title}{of}{first}…",
                        title = title,
                        of = of,
                        first = if scene { t!(", rendering the scene first") } else { "" }
                    );
                    self.exporting = Some((child, folder, zip, title));
                    return;
                }
                Err(e) => {
                    self.export_failed += 1;
                    self.status_msg = tf!("Failed to start: {e}", e = e);
                }
            }
        }
    }

    /// Kill the running export and drop the rest of the queue.
    fn stop_export(&mut self) {
        if let Some((mut child, _, zip, _)) = self.exporting.take() {
            let pid = child.id();
            let _ = child.kill();
            let _ = child.wait();
            // A half-written ZIP and the process's staging folder are no use to anyone.
            let _ = std::fs::remove_file(&zip);
            if let Some(data) = dirs::data_dir() {
                let _ = std::fs::remove_dir_all(data.join(format!("wallkiln/export-{pid}-0")));
            }
        }
        let left = self.export_queue.len() + 1;
        self.export_queue.clear();
        let saved = self.export_total - self.export_failed - left;
        self.status_msg = tf!("Export stopped: {saved} of {total} saved.", saved = saved, total = self.export_total);
    }

    fn finish_export(&mut self, ok: bool, folder: &Path, zip: &Path, title: &str) {
        if !ok {
            self.export_failed += 1;
        }
        if ok && crate::library::rights_note(folder).is_some() {
            self.export_rights += 1;
        }
        if ok && crate::library::has_music(folder) {
            self.export_music += 1;
        }
        if !self.export_queue.is_empty() {
            self.next_export();
            return;
        }
        let mut note = String::new();
        if self.export_rights > 0 {
            note += t!(" Made with Wallpaper Engine content: pass on only with the author's permission.");
        }
        if self.export_music > 0 {
            note += t!(" It has music in it: pass it on only if you may.");
        }
        self.status_msg = if self.export_total == 1 {
            if ok {
                tf!("Saved {file}.{note}", file = zip.display(), note = note)
            } else {
                tf!("Export of {title} failed.", title = title)
            }
        } else {
            let saved = self.export_total - self.export_failed;
            let dir = zip.parent().map(|d| d.display().to_string()).unwrap_or_default();
            let failed = if self.export_failed > 0 { tf!(", {count} failed", count = self.export_failed) } else { String::new() };
            tf!(
                "Saved {saved} of {total} to {dir}{failed}.{note}",
                saved = saved,
                total = self.export_total,
                dir = dir,
                failed = failed,
                note = note
            )
        };
    }

    /// The system file dialog, off the drawing thread.
    fn pick(&mut self, folder: bool) {
        if self.picking.is_some() {
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        self.picking = Some(receive);
        std::thread::spawn(move || {
            let start = dirs::download_dir().or_else(dirs::home_dir).unwrap_or_default();
            let _ = send.send(ask_path(t!("Import wallpaper"), if folder { Pick::Folder } else { Pick::OpenWallpaper }, &start));
        });
    }

    /// A click: select one, or with Ctrl add it to or take it out of the marked.
    fn select(&mut self, idx: usize, path: PathBuf, add: bool) {
        self.selected = Some(idx);
        if add {
            if !self.marked.remove(&path) {
                self.marked.insert(path);
            }
        } else {
            self.marked.clear();
        }
    }

    /// What was picked in the menu of a wallpaper, opened with the right button.
    fn do_picked(&mut self, ctx: &egui::Context, idx: usize, picked: Picked) {
        let Some(entry) = self.library.get(idx) else { return };
        let path = entry.path.clone();
        self.selected = Some(idx);
        match picked {
            Picked::Apply => self.apply_wallpaper(&path),
            Picked::Edit => self.open_editor(ctx, Some(&path), false),
            Picked::Alive => self.open_editor(ctx, Some(&path), true),
            Picked::Window => self.play_in_window(&path),
            Picked::Desktop(n) => self.for_desktop(n, Some(&path)),
            Picked::NoDesktop(n) => self.for_desktop(n, None),
            Picked::Rename => self.renaming = Some((path, entry.title.clone())),
            Picked::Playlist | Picked::NightPlaylist => match crate::playlist::toggle(&path, picked == Picked::NightPlaylist) {
                Ok(true) => {
                    let night = picked == Picked::NightPlaylist;
                    if night { &mut self.night_playlist } else { &mut self.playlist }.push(path);
                    let settings = &self.state.settings;
                    self.status_msg = if night {
                        t!("In the night playlist.").into()
                    } else if settings.daynight.by != crate::daynight::By::Off {
                        t!("In the day playlist.").into()
                    } else if settings.playlist_minutes == 0 {
                        t!("In the playlist. Settings say how often the wallpaper changes.").into()
                    } else {
                        t!("In the playlist.").into()
                    };
                }
                Ok(false) => {
                    if picked == Picked::NightPlaylist { &mut self.night_playlist } else { &mut self.playlist }.retain(|p| *p != path);
                    self.status_msg = t!("Not in the playlist any more.").into();
                }
                Err(e) => self.status_msg = tf!("Failed: {e}", e = format!("{e:#}")),
            },
            Picked::Named(n) => self.toggle_named(n, &path),
            Picked::Lights => self.toggle_lights(&path),
            Picked::Remove => self.remove_selected(),
        }
    }

    /// `wallkiln window`, which lasts until its window is closed.
    fn play_in_window(&mut self, path: &Path) {
        #[cfg(target_os = "linux")]
        if crate::plasma::live_module().is_none() {
            self.status_msg = t!("A window needs the live module: run live/install.sh.").into();
            return;
        }
        match std::process::Command::new(crate::desktop::executable()).arg("window").arg(path).spawn() {
            Ok(mut child) => {
                std::thread::spawn(move || child.wait());
                self.status_msg = t!("Opening a window…").into();
            }
            Err(e) => self.status_msg = tf!("Failed to start: {e}", e = e),
        }
    }

    /// `wallkiln run --desktop` with a wallpaper, or `wallkiln stop --desktop` without one.
    fn for_desktop(&mut self, number: u32, path: Option<&Path>) {
        let mut command = std::process::Command::new(crate::desktop::executable());
        match path {
            Some(path) => command.arg("run").arg(path),
            None => command.arg("stop"),
        };
        command.arg("--desktop").arg(number.to_string());
        match progress::Progress::spawn(&mut command) {
            Ok((child, progress)) => {
                self.stop_rendering();
                self.daemon_process = Some(child);
                self.applying = progress;
                self.status_msg = t!("Applying…").into();
            }
            Err(e) => self.status_msg = tf!("Failed to start: {e}", e = e),
        }
    }

    /// A copy in the library goes to the trash, after asking. A folder that
    /// lies elsewhere is only taken out of the window, and stays out. With
    /// several marked, and the selected one among them, it is all of them.
    fn remove_selected(&mut self) {
        if self.marked.len() > 1 && self.selected.and_then(|i| self.library.get(i)).is_none_or(|e| self.marked.contains(&e.path)) {
            let marked = self.library.iter().map(|e| &e.path).filter(|p| self.marked.contains(*p)).cloned().collect();
            self.confirm_remove_many = Some(marked);
            return;
        }
        let Some(entry) = self.selected.and_then(|i| self.library.get(i)) else { return };
        if in_library(&entry.path) {
            self.confirm_remove = Some(entry.path.clone());
        } else {
            let path = entry.path.clone();
            self.state.hidden.push(path.clone());
            self.drop_entry(&path);
            self.status_msg = t!("Removed from the window; the folder itself stays where it is.").into();
        }
    }

    /// The same for a wallpaper of the library that is not the selected one.
    fn remove_folder(&mut self, folder: &Path) {
        self.marked.clear();
        self.selected = self.library.iter().position(|e| e.path == folder);
        self.remove_selected();
    }

    /// A copy of the library goes to the trash, and with it what was noted of it.
    fn trash_entry(&mut self, path: &Path) -> anyhow::Result<()> {
        move_to_trash(path)?;
        self.state.shelves.forget(path);
        crate::address::forget(path);
        self.drop_entry(path);
        Ok(())
    }

    fn draw_confirm_remove_many(&mut self, ctx: &egui::Context) {
        let Some(paths) = self.confirm_remove_many.take() else { return };
        let mut answer = ctx.input(|i| i.key_pressed(egui::Key::Escape)).then_some(false);
        egui::Window::new(t!("Remove wallpapers")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(
            ctx,
            |ui| {
                ui.set_max_width(460.0);
                ui.label(tf!(
                    "Remove {count} wallpapers? WallKiln's own copies go to the trash, where you can restore them. Folders that lie elsewhere are only taken out of the window.",
                    count = paths.len()
                ));
                ui.horizontal(|ui| {
                    if ui.button(t!("Remove")).clicked() {
                        answer = Some(true);
                    }
                    if ui.button(t!("Cancel")).clicked() {
                        answer = Some(false);
                    }
                });
            },
        );
        match answer {
            None => self.confirm_remove_many = Some(paths),
            Some(false) => {}
            Some(true) => {
                let mut failed = 0;
                for path in &paths {
                    if in_library(path) {
                        if let Err(e) = self.trash_entry(path) {
                            log::warn!("{}: {e:#}", path.display());
                            failed += 1;
                        }
                    } else if self.library.iter().any(|e| e.path == *path) {
                        self.state.hidden.push(path.clone());
                        self.drop_entry(path);
                    }
                }
                self.marked.clear();
                self.status_msg = if failed == 0 {
                    tf!("{count} wallpapers removed.", count = paths.len())
                } else {
                    tf!("{failed} could not be moved to the trash.", failed = failed)
                };
            }
        }
    }

    fn drop_entry(&mut self, path: &Path) {
        self.library.retain(|e| e.path != path);
        // What it stood for may have been the only other copy.
        for twin in std::mem::take(&mut self.twins) {
            if twin.exists() {
                self.add_path(twin);
            }
        }
        self.drop_twins();
        self.selected = None;
        self.marked.remove(path);
        self.recheck_presets();
        self.sync_state();
        self.find_downloaded();
    }

    /// The settings of the selected wallpaper, on the right.
    fn draw_properties(&mut self, ctx: &egui::Context) {
        let selected = self.selected.and_then(|i| self.library.get(i)).map(|e| e.path.clone());
        if self.props.as_ref().map(|p| &p.folder) != selected.as_ref() {
            self.props = selected.as_deref().and_then(properties::Panel::load);
        }
        if self.display.as_ref().map(|d| &d.folder) != selected.as_ref() {
            let kind = self.selected.and_then(|i| self.library.get(i)).map(|e| e.kind.as_str()).unwrap_or_default();
            self.display = selected.as_deref().and_then(|folder| showing::Section::load(folder, kind));
        }
        let Some(entry) = self.selected.and_then(|i| self.library.get(i)) else { return };
        let mut action = properties::Action::None;
        let mut asked = Asked::Nothing;
        let mut redressed = false;
        let mut shelved = None;
        egui::SidePanel::right("properties").default_width(320.0).min_width(240.0).resizable(true).show(ctx, |ui| {
            asked = draw_details(ui, entry);
            shelved = shelves::details(ui, &self.state.shelves, &entry.path);
            if let Some(display) = self.display.as_mut() {
                ui.add_space(6.0);
                redressed = display.draw(ui);
            }
            if let Some(panel) = self.props.as_mut() {
                ui.add_space(10.0);
                action = panel.draw(ui);
            }
        });
        let path = entry.path.clone();
        let title = entry.title.clone();
        let picture = entry.kind == "image" && self.state.last_applied.as_ref() == Some(&path);
        if let Some(shelved) = shelved {
            self.do_shelf(&path, shelved);
            return;
        }
        if redressed {
            self.follow_display(picture.then_some(path.as_path()));
        }
        match asked {
            Asked::Nothing => {}
            Asked::Apply => return self.apply_wallpaper(&path),
            Asked::Edit => return self.open_editor(ctx, Some(&path), false),
            Asked::Alive => return self.open_editor(ctx, Some(&path), true),
            Asked::Keep => return self.keep_from_steam(&path),
            Asked::Rename => {
                self.renaming = Some((path, title));
                return;
            }
        }
        let Some(panel) = self.props.as_mut() else { return };
        let folder = panel.folder.clone();
        let is_scene = panel.is_scene();
        let shown = self.state.last_applied.as_ref() == Some(&folder);
        match action {
            properties::Action::None => {}
            // A page on the desktop takes new values at once.
            properties::Action::Changed if shown && !is_scene => {
                if let Err(e) = crate::web::properties(&folder).and_then(|p| crate::plasma::set_web_properties(&folder, &p)) {
                    self.status_msg = tf!("The page could not be given the new values: {e}", e = format!("{e:#}"));
                }
            }
            #[cfg(windows)]
            properties::Action::Changed if is_scene => {
                // A render with the settings from before is of no use any more.
                if self.retune.as_ref().is_some_and(|r| r.folder == folder) || shown {
                    self.stop_rendering();
                }
                self.retune = Some(Retune { folder, changed: std::time::Instant::now(), tried: false });
            }
            properties::Action::Changed => {}
            properties::Action::Apply => self.apply_wallpaper(&folder),
            #[cfg(windows)]
            properties::Action::Reload if shown => self.apply_wallpaper(&folder),
            #[cfg(windows)]
            properties::Action::Reload => {}
        }
    }

    /// Tell the desktop how wallpapers are shown now. A picture Plasma shows by itself is shown anew, through
    /// WallKiln's plugin, which knows how to.
    fn follow_display(&mut self, picture: Option<&Path>) {
        if let Err(e) = crate::plasma::set_showing() {
            log::warn!("the desktop keeps showing the wallpaper as before: {e:#}");
        }
        if let Some(picture) = picture {
            self.apply_wallpaper(picture);
        }
    }

    fn draw_confirm_remove(&mut self, ctx: &egui::Context) {
        let Some(path) = self.confirm_remove.clone() else { return };
        let title = self.library.iter().find(|e| e.path == path).map_or_else(String::new, |e| e.title.clone());
        egui::Window::new(t!("Remove wallpaper")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO).show(
            ctx,
            |ui| {
                ui.label(tf!(
                    "Move \"{title}\" to the trash? It is WallKiln's own copy; you can restore it from the trash.",
                    title = title
                ));
                ui.horizontal(|ui| {
                    if ui.button(t!("Move to trash")).clicked() {
                        self.confirm_remove = None;
                        match self.trash_entry(&path) {
                            Ok(()) => {
                                self.status_msg = tf!("{title} is in the trash.", title = title);
                            }
                            Err(e) => {
                                self.status_msg = tf!("Could not move {title} to the trash: {e}", title = title, e = format!("{e:#}"))
                            }
                        }
                    }
                    if ui.button(t!("Cancel")).clicked() {
                        self.confirm_remove = None;
                    }
                });
            },
        );
    }

    fn sync_state(&mut self) {
        // The twins too: some are known from this list only.
        self.state.library_paths = self.library.iter().map(|e| &e.path).chain(&self.twins).cloned().collect();
        save_gui_state(&self.state);
    }

    /// A dialog or a panel over the library is open: keys are not for the library.
    fn asking(&self) -> bool {
        self.settings_open
            || self.confirm_remove.is_some()
            || self.confirm_remove_many.is_some()
            || self.renaming.is_some()
            || self.displays.open
            || self.displays.choosing
            || self.assistants.asking()
            || self.update.asking()
            || self.storage.asking()
            || self.shelf.asking()
            || self.online.asking()
    }

    // ── Wallpaper control ─────────────────────────────────────────────────────

    fn apply_wallpaper(&mut self, path: &Path) {
        self.displays.queue.clear();
        self.start_applying(path, self.target_screen, self.span);
    }

    fn start_applying(&mut self, path: &Path, screen: Option<u32>, span: bool) {
        if self.ask_before_online(path, screen, span) {
            self.displays.queue.clear();
            return;
        }
        log::info!("apply {}{}", path.display(), screen.map(|n| format!(" on screen {n}")).unwrap_or_default());
        // Replace whatever is running: one wallpaper process at a time.
        if send_socket_cmd("stop") {
            log::info!("asked the running wallpaper process to stop");
            std::thread::sleep(std::time::Duration::from_millis(300));
        }

        self.stop_rendering();
        #[cfg(windows)]
        {
            self.retune = None;
        }

        let exe = crate::desktop::executable();
        let mut command = std::process::Command::new(&exe);
        command.arg("run").arg(path).args(screen.map(crate::place::arguments).unwrap_or_default());
        command.args(span.then_some("--span"));
        match progress::Progress::spawn(&mut command) {
            Ok((child, progress)) => {
                log::info!("started the apply process {}", child.id());
                self.daemon_process = Some(child);
                self.applying = progress;
                self.status_msg = t!("Applying…").into();
                self.state.last_applied = Some(path.to_path_buf());
                save_gui_state(&self.state);
            }
            Err(e) => {
                log::error!("cannot start the apply process: {e:#}");
                self.status_msg = tf!("Failed to start: {e}", e = e);
            }
        }
    }

    fn stop_rendering(&mut self) {
        if let Some(mut child) = self.daemon_process.take() {
            log::info!("stopping the apply process {} before it ended", child.id());
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    #[cfg(windows)]
    fn follow_settings(&mut self, ctx: &egui::Context) {
        let Some(retune) = &mut self.retune else { return };
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
        let rested = retune.changed.elapsed();
        if !retune.tried && rested >= Retune::TRY_AFTER {
            retune.tried = true;
            match crate::plasma::try_live(&retune.folder) {
                Ok(crate::win::Tried::UntilRendered) => {}
                Ok(_) => self.retune = None,
                Err(e) => {
                    self.status_msg = tf!("The scene could not be given the new values: {e}", e = format!("{e:#}"));
                    self.retune = None;
                }
            }
        } else if retune.tried && rested >= Retune::RENDER_AFTER {
            self.render_retuned();
        }
    }

    /// Render the video of a scene with its new settings; it takes the place
    /// of the live scene when it is ready.
    #[cfg(windows)]
    fn render_retuned(&mut self) {
        let Some(retune) = self.retune.take() else { return };
        self.stop_rendering();
        match progress::Progress::spawn(std::process::Command::new(crate::desktop::executable()).arg("refresh").arg(&retune.folder)) {
            Ok((child, progress)) => {
                log::info!("started the apply process {}", child.id());
                self.daemon_process = Some(child);
                self.applying = progress;
                self.status_msg = t!("Rendering with the new settings…").into();
            }
            Err(e) => self.status_msg = tf!("Failed to start: {e}", e = e),
        }
    }

    /// Stop applying, and put back what the desktop showed before WallKiln.
    fn stop_wallpaper(&mut self) {
        send_socket_cmd("stop");
        self.stop_rendering();
        #[cfg(windows)]
        {
            self.retune = None;
        }
        self.status_msg = match crate::plasma::restore_previous(self.target_screen) {
            Ok(true) => t!("Stopped: the wallpaper from before WallKiln is back.").into(),
            Ok(false) => t!("Stopped. There is no earlier wallpaper to put back: pick one in the desktop settings.").into(),
            Err(e) => tf!("Stopped, but the earlier wallpaper could not be put back: {e}", e = format!("{e:#}")),
        };
    }

    /// Render the video of the selected scene in the background, without applying it.
    fn prepare_selected(&mut self) {
        let Some(entry) = self.selected.and_then(|i| self.library.get(i)) else { return };
        match progress::Progress::spawn(std::process::Command::new(crate::desktop::executable()).arg("convert").arg(&entry.path)) {
            Ok((child, progress)) => {
                self.prepared = progress;
                self.status_msg = tf!("Preparing video of {title}…", title = entry.title);
                self.preparing = Some((child, entry.title.clone()));
            }
            Err(e) => self.status_msg = tf!("Failed to start: {e}", e = e),
        }
    }

    // ── Lazy preview loading ──────────────────────────────────────────────────

    /// Turn the pictures the preview thread has decoded into textures.
    fn load_pending_previews(&mut self, ctx: &egui::Context) {
        while let Ok((path, image)) = self.previews.done.try_recv() {
            for entry in self.library.iter_mut().filter(|e| e.preview_path.as_ref() == Some(&path)) {
                match &image {
                    Some(image) => entry.texture = Some(ctx.load_texture(path.to_string_lossy(), image.clone(), Default::default())),
                    // Do not wait for an unreadable preview.
                    None => entry.preview_path = None,
                }
            }
        }
    }

    // ── UI helpers ────────────────────────────────────────────────────────────

    fn draw_top_bar(&mut self, ui: &mut egui::Ui) {
        if self.plugin_updated {
            egui::Frame::none()
                .fill(theme::FLAME.gamma_multiply(0.12))
                .rounding(6.0)
                .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.colored_label(
                            theme::FLAME,
                            t!("WallKiln's Plasma plugin was updated. Plasma shows the new one after a restart."),
                        );
                        if ui.add(theme::primary(t!("Restart Plasma"))).clicked() {
                            self.plugin_updated = false;
                            self.status_msg = match crate::plasma::restart_plasma() {
                                Ok(()) => t!("Plasma is restarting.").into(),
                                Err(e) => tf!("Plasma could not be restarted: {e}", e = format!("{e:#}")),
                            };
                        }
                    });
                });
            ui.add_space(4.0);
        }
        ui.horizontal_wrapped(|ui| {
            ui.add_space(4.0);
            if let Some(logo) = &self.logo {
                ui.add(egui::Image::new(egui::load::SizedTexture::new(logo.id(), Vec2::splat(24.0))));
            }
            ui.label(RichText::new(t!("WallKiln")).strong().size(16.0).color(theme::text(ui)));
            ui.add_space(12.0);
            self.draw_pages(ui);
            ui.separator();

            // Add folder text field
            let re =
                ui.add(egui::TextEdit::singleline(&mut self.add_folder_buf).hint_text(t!("File or folder path…")).desired_width(220.0));
            if ui.button(t!("+ Add")).clicked() || (re.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                let path = PathBuf::from(self.add_folder_buf.trim());
                if !path.as_os_str().is_empty() {
                    self.add_folder_buf.clear();
                    self.add_entry(path);
                }
            }

            ui.menu_button(t!("Import ⏷"), |ui| {
                if ui.button(t!("File…")).clicked() {
                    ui.close_menu();
                    self.pick(false);
                }
                if ui.button(t!("Folder…")).clicked() {
                    ui.close_menu();
                    self.pick(true);
                }
                if ui.button(t!("Web address…")).on_hover_text(t!("A page from the internet as a wallpaper")).clicked() {
                    ui.close_menu();
                    self.online.ask_address();
                }
                if ui
                    .button(t!("From Wallpaper Engine"))
                    .on_hover_text(t!("Copy the Wallpaper Engine wallpapers the library does not have yet, so they stay without Steam"))
                    .clicked()
                {
                    ui.close_menu();
                    self.import_wallpaper_engine();
                }
            });

            if ui
                .button(t!("Create"))
                .on_hover_text(t!("Make your own wallpaper from pictures, text, clocks, particles and sound"))
                .clicked()
            {
                self.open_editor(ui.ctx(), None, false);
            }

            ui.separator();

            if ui.button(t!("⏹ Stop")).clicked() {
                self.stop_wallpaper();
            }

            if ui.button(t!("⚙ Settings")).clicked() {
                self.settings_open = !self.settings_open;
                if self.settings_open {
                    self.sound_outputs = crate::plasma::sound_outputs();
                    self.found = lights::Found::now();
                    self.running = crate::programs::running();
                }
            }

            self.draw_update(ui);
        });
    }

    /// Whether the entry has every word of the search in its title or folder name.
    fn found(&self, e: &LibEntry) -> bool {
        let folder = e.path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default();
        matches_search(&self.search, &e.title, &folder)
    }

    fn shown(&self) -> Vec<usize> {
        (0..self.library.len())
            .filter(|&i| self.filter == "all" || self.library[i].kind == self.filter)
            .filter(|&i| self.found(&self.library[i]))
            .filter(|&i| self.on_shelf(&self.library[i].path))
            .collect()
    }

    fn draw_filter_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.add_space(4.0);
            for (kind, label) in
                [("all", t!("All")), ("scene", t!("Scenes")), ("video", t!("Video")), ("image", t!("Images")), ("web", t!("Web"))]
            {
                let listed = |e: &&LibEntry| (kind == "all" || e.kind == kind) && self.found(e) && self.on_shelf(&e.path);
                let count = self.library.iter().filter(listed).count();
                if ui.selectable_label(self.filter == kind, format!("{label} ({count})")).clicked() {
                    self.filter = kind;
                    self.selected = None;
                    self.marked.clear();
                }
            }
            ui.separator();
            self.draw_shelf_choice(ui);
            ui.separator();
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .hint_text(t!("🔍 Search by name (Ctrl+F)"))
                    .desired_width((ui.available_width() - 140.0).clamp(80.0, 220.0)),
            );
            if std::mem::take(&mut self.focus_search) {
                field.request_focus();
            }
            if field.changed() {
                // What was picked may now be hidden.
                self.selected = None;
                self.marked.clear();
            }
            if field.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.search.clear();
            }
            if !self.search.is_empty() && ui.small_button("✖").on_hover_text(t!("Clear the search")).clicked() {
                self.search.clear();
            }
            at_right(ui, |ui| {
                if ui.selectable_label(self.list_view, t!("List")).clicked() {
                    self.list_view = true;
                }
                if ui.selectable_label(!self.list_view, t!("Tiles")).clicked() {
                    self.list_view = false;
                }
            });
        });
    }

    fn draw_library_list(&mut self, ui: &mut egui::Ui) {
        let mut shown = self.shown();
        if shown.is_empty() {
            self.draw_empty(ui);
            return;
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        list_header(ui, &mut self.columns, &mut self.sort);
        let (column, backwards) = self.sort;
        shown.sort_by_cached_key(|&i| {
            let entry = &self.library[i];
            (entry.column(column).to_lowercase(), entry.title.to_lowercase())
        });
        if backwards {
            shown.reverse();
        }
        egui::ScrollArea::vertical().id_salt("library_list").auto_shrink([false; 2]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mut apply = None;
            let mut picked_in_menu = None;
            let mut shelved = None;
            // The rows touch, so that every point of the list belongs to one.
            for (row, idx) in shown.into_iter().enumerate() {
                let entry = &self.library[idx];
                let picked = self.selected == Some(idx) || self.marked.contains(&entry.path);
                let starred = self.state.shelves.is_favourite(&entry.path);
                let response = list_row(ui, entry, &self.columns, row % 2 == 1, picked, starred);
                let response = match &entry.status {
                    WallpaperStatus::Partial(msgs) => response.on_hover_text(said(msgs)),
                    WallpaperStatus::NotSupported(msg) => response.on_hover_text(msg),
                    WallpaperStatus::Works => response,
                };
                let path = entry.path.clone();
                if response.clicked() {
                    self.select(idx, path.clone(), ui.input(|i| i.modifiers.command));
                }
                if response.secondary_clicked() {
                    self.selected = Some(idx);
                }
                let shelves = &self.state.shelves;
                let mut more = |ui: &mut egui::Ui| {
                    if let Some(asked) = shelves::menu(ui, shelves, &path) {
                        shelved = Some((path.clone(), asked));
                    }
                };
                if let Some(picked) = entry_menu(
                    &response,
                    [self.library[idx].editable, self.library[idx].is_picture()],
                    self.lists_of(idx),
                    self.has_night(),
                    self.lights_of(idx, ui),
                    &self.named_of(idx),
                    &mut more,
                ) {
                    picked_in_menu = Some((idx, picked));
                }
                if response.double_clicked() {
                    apply = Some(path);
                }
            }
            if let Some(path) = apply {
                self.apply_wallpaper(&path);
            }
            if let Some((idx, picked)) = picked_in_menu {
                self.do_picked(ui.ctx(), idx, picked);
            }
            if let Some((path, asked)) = shelved {
                self.do_shelf(&path, asked);
            }
        });
    }

    /// Which monitor, or part of one, Apply is for; nothing to choose with one.
    fn draw_screen_choice(&mut self, ui: &mut egui::Ui) {
        // One monitor can be divided on the map.
        if (self.screens.len() > 1 || crate::plasma::can_split())
            && ui.button(t!("🖥 Displays")).on_hover_text(t!("What each display shows")).clicked()
        {
            self.open_displays();
        }
        if self.places.len() > 1 {
            let current = self
                .places
                .iter()
                .find(|s| Some(s.index) == self.target_screen)
                .map_or(if self.span { t!("Across all screens").to_owned() } else { t!("All screens").to_owned() }, screen_name);
            let before = (self.target_screen, self.span);
            let mut chosen = before;
            egui::ComboBox::from_id_salt("screen").selected_text(current).show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen, (None, false), t!("All screens"));
                if self.screens.len() > 1 {
                    ui.selectable_value(&mut chosen, (None, true), t!("Across all screens"))
                        .on_hover_text(t!("One wallpaper over all screens together, each showing its part"));
                }
                for s in &self.places {
                    ui.selectable_value(&mut chosen, (Some(s.index), false), screen_name(s));
                }
            });
            if chosen != before {
                self.set_target(chosen.0, chosen.1);
            }
        }
    }

    fn draw_library_actions(&mut self, ui: &mut egui::Ui) {
        let can_act = self.selected.is_some();

        if ui.add_enabled(can_act, theme::primary(t!("▶  Apply"))).clicked() {
            if let Some(path) = self.selected.and_then(|i| self.library.get(i)).map(|e| e.path.clone()) {
                self.apply_wallpaper(&path);
            }
        }

        self.draw_screen_choice(ui);

        // Only scenes on Plasma are played from a rendered video.
        let can_prepare = self.preparing.is_none()
            && crate::plasma::is_plasma()
            && self.selected.and_then(|i| self.library.get(i)).is_some_and(|e| e.kind == "scene");
        if ui
            .add_enabled(can_prepare, egui::Button::new(t!("⟳ Prepare video")))
            .on_hover_text(t!("Render the scene now, so that Apply is instant later"))
            .clicked()
        {
            self.prepare_selected();
        }

        let can_export = self.exporting.is_none() && self.picking.is_none() && (can_act || !self.marked.is_empty());
        let label = if self.marked.len() > 1 { tf!("Export ({count})…", count = self.marked.len()) } else { t!("Export…").to_string() };
        if ui
            .add_enabled(can_export, egui::Button::new(label))
            .on_hover_text(t!("Save as a ZIP to pass on. A scene is saved as its rendered video. Ctrl+A or Ctrl+click picks several."))
            .clicked()
        {
            self.export_selected();
        }

        if (can_act || self.marked.len() > 1) && ui.button(t!("Remove")).clicked() {
            self.remove_selected();
        }
    }

    fn draw_action_bar(&mut self, ui: &mut egui::Ui) {
        // What does not fit beside the buttons goes under them.
        let beside = ui.horizontal_wrapped(|ui| {
            // These are for what is picked in the library.
            if self.discover.open {
                self.draw_screen_choice(ui);
            } else {
                self.draw_library_actions(ui);
            }
            let fits = self.width_of_progress(ui) <= ui.available_size_before_wrap().x;
            if fits {
                at_right(ui, |ui| self.draw_progress(ui));
            }
            fits
        });
        if !beside.inner {
            ui.horizontal_wrapped(|ui| self.draw_progress(ui));
        }
    }

    /// How wide `draw_progress` is on one line.
    fn width_of_progress(&self, ui: &egui::Ui) -> f32 {
        const BAR: f32 = 230.0;
        let bars = [
            self.daemon_process.is_some() && self.applying.fraction().is_some(),
            self.preparing.is_some() && self.prepared.fraction().is_some(),
        ];
        let stop =
            |text: &str| ui.painter().layout_no_wrap(text.to_owned(), egui::FontId::proportional(14.0), Color32::WHITE).size().x + 40.0;
        let message = ui.painter().layout_no_wrap(self.status_msg.clone(), egui::FontId::proportional(11.5), Color32::WHITE).size().x;
        let exporting = if self.exporting.is_some() { BAR + stop(t!("Stop")) } else { 0.0 };
        exporting + bars.iter().filter(|b| **b).count() as f32 * BAR + message + 12.0
    }

    /// How far exports and renders are, and the last message.
    fn draw_progress(&mut self, ui: &mut egui::Ui) {
        if let Some((_, _, _, title)) = &self.exporting {
            // Wallpapers done, plus the share of the current one.
            let done = self.export_total - self.export_queue.len() - 1;
            let part = self.exported.fraction().unwrap_or(0.0);
            let fraction = (done as f32 + part) / self.export_total.max(1) as f32;
            let text = if self.export_total > 1 {
                format!("{} of {} · {:.0}%", done + 1, self.export_total, fraction * 100.0)
            } else {
                format!("{:.0}%", fraction * 100.0)
            };
            ui.add(egui::ProgressBar::new(fraction).desired_width(220.0).text(text).animate(true))
                .on_hover_text(tf!("Exporting {title}", title = title));
            if ui.small_button(t!("Stop")).on_hover_text(t!("Stop exporting; what is saved stays")).clicked() {
                self.stop_export();
            }
        }
        let applying = self.daemon_process.is_some().then_some(&self.applying);
        let preparing = self.preparing.is_some().then_some(&self.prepared);
        for progress in applying.into_iter().chain(preparing) {
            if let Some(fraction) = progress.fraction() {
                ui.add(egui::ProgressBar::new(fraction).desired_width(220.0).text(progress.text()).animate(true))
                    .on_hover_text(t!("The scene is rendered once; after that it is applied at once"));
            }
        }
        if !self.status_msg.is_empty() {
            ui.label(RichText::new(&self.status_msg).size(11.5).color(theme::message_color(&self.status_msg)));
        }
    }

    fn draw_library_grid(&mut self, ui: &mut egui::Ui) {
        const MIN_CARD_W: f32 = 165.0;
        const GAP: f32 = 8.0;

        egui::ScrollArea::vertical().id_salt("library_scroll").auto_shrink([false; 2]).show(ui, |ui| {
            // As many columns as fit, then the cards share what is left, so the
            // row ends at the window's edge. A margin stays for the border strokes
            // and the scroll bar.
            let avail = ui.available_width() - 6.0;
            let (cols, card_w) = grid_columns(avail, MIN_CARD_W, GAP);
            // Room for the note on those that do not fully work, when there are any.
            let noted = self.library.iter().any(|e| !matches!(e.status, WallpaperStatus::Works));

            let shown = self.shown();
            let entries_len = shown.len();
            let mut new_selected = self.selected;
            let mut now_hovered = None;
            let mut picked_in_menu = None;
            let mut shelved = None;

            if entries_len == 0 {
                self.draw_empty(ui);
                return;
            }

            for row_start in (0..entries_len).step_by(cols) {
                ui.horizontal(|ui| {
                    // Gaps are added by hand: egui's spacing would come on top of them.
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.add_space(GAP);
                    for &idx in &shown[row_start..(row_start + cols).min(entries_len)] {
                        let entry = &self.library[idx];
                        let selected = new_selected == Some(idx) || self.marked.contains(&entry.path);

                        let hovered = self.hovered == Some(idx);
                        let card = Card {
                            texture: entry.texture.as_ref(),
                            waiting: entry.preview_path.is_some(),
                            title: &entry.title,
                            selected,
                            hovered,
                        };
                        let mut card_response = card.show(ui, card_w, if noted { 22.0 } else { 0.0 }, |ui| {
                            // Only what does not fully work is worth a word.
                            if !matches!(entry.status, WallpaperStatus::Works) {
                                theme::pill(ui, entry.status.badge_text(), entry.status.badge_color());
                            }
                        });
                        if self.library[idx].layered {
                            draw_mark(ui, card_response.rect);
                        }
                        if self.library[idx].online.is_some() {
                            draw_online_mark(ui, card_response.rect);
                        }
                        // The star: shown on a starred one and under the mouse, where a click turns it.
                        let path = self.library[idx].path.clone();
                        let starred = self.state.shelves.is_favourite(&path);
                        let over = ui.rect_contains_pointer(card_response.rect);
                        if (starred || over) && draw_star(ui, card_response.rect, &path, starred) {
                            shelved = Some((path.clone(), shelves::Asked::Favourite(!starred)));
                        }
                        if over {
                            now_hovered = Some(idx);
                        }
                        let note = match &self.library[idx].status {
                            WallpaperStatus::Partial(msgs) => Some(said(msgs)),
                            WallpaperStatus::NotSupported(msg) => Some(msg.clone()),
                            _ => None,
                        };
                        let title = &self.library[idx].title;
                        let note = match (&self.library[idx].online, note) {
                            (Some(address), Some(note)) => Some(format!("{address}\n{note}")),
                            (address, note) => address.clone().or(note),
                        };
                        card_response = card_response.on_hover_text(match note {
                            Some(note) => format!("{title}\n{note}"),
                            None => title.clone(),
                        });

                        if card_response.clicked() {
                            new_selected = Some(idx);
                            let path = self.library[idx].path.clone();
                            if ui.input(|i| i.modifiers.command) {
                                if !self.marked.remove(&path) {
                                    self.marked.insert(path);
                                }
                            } else {
                                self.marked.clear();
                            }
                        }
                        if card_response.secondary_clicked() {
                            new_selected = Some(idx);
                        }
                        let shelves = &self.state.shelves;
                        let mut more = |ui: &mut egui::Ui| {
                            if let Some(asked) = shelves::menu(ui, shelves, &path) {
                                shelved = Some((path.clone(), asked));
                            }
                        };
                        if let Some(picked) = entry_menu(
                            &card_response,
                            [self.library[idx].editable, self.library[idx].is_picture()],
                            self.lists_of(idx),
                            self.has_night(),
                            self.lights_of(idx, ui),
                            &self.named_of(idx),
                            &mut more,
                        ) {
                            picked_in_menu = Some((idx, picked));
                        }
                        if card_response.double_clicked() {
                            new_selected = Some(idx);
                            let path = self.library[idx].path.clone();
                            self.apply_wallpaper(&path);
                        }

                        ui.add_space(GAP);
                    }
                });
                ui.add_space(GAP);
            }

            self.selected = new_selected;
            if let Some((idx, picked)) = picked_in_menu {
                self.do_picked(ui.ctx(), idx, picked);
            }
            if let Some((path, asked)) = shelved {
                self.do_shelf(&path, asked);
            }
            if now_hovered != self.hovered {
                self.hovered = now_hovered;
                ui.ctx().request_repaint();
            }
        });
    }

    /// What the library shows when nothing is in it, or nothing matches.
    fn draw_empty(&mut self, ui: &mut egui::Ui) {
        ui.add_space(70.0);
        ui.vertical_centered(|ui| {
            if self.library.is_empty() {
                if let Some(logo) = &self.logo {
                    ui.add(egui::Image::new(egui::load::SizedTexture::new(logo.id(), Vec2::splat(96.0))));
                }
                ui.add_space(10.0);
                ui.label(RichText::new(t!("Your library is empty")).size(20.0).strong());
                ui.label(RichText::new(t!("Add a video, a picture, a web page or a Wallpaper Engine wallpaper.")).color(theme::MUTED));
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    // Centre the three buttons.
                    let width = 360.0;
                    ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                    if ui.add(theme::primary(t!("Import file…"))).clicked() {
                        self.pick(false);
                    }
                    if ui.button(t!("Import folder…")).clicked() {
                        self.pick(true);
                    }
                    if ui.button(t!("From Wallpaper Engine")).clicked() {
                        self.import_wallpaper_engine();
                    }
                });
            } else if !self.search.is_empty() {
                ui.label(RichText::new(t!("Nothing matches your search")).size(17.0).strong());
                ui.label(RichText::new(format!("No wallpaper has every word of \"{}\".", self.search.trim())).color(theme::MUTED));
                ui.add_space(8.0);
                if ui.button(t!("Clear the search")).clicked() {
                    self.search.clear();
                }
            } else {
                let words = if self.shelf.narrowed() { t!("No wallpapers here") } else { t!("No wallpapers of this type") };
                ui.label(RichText::new(words).size(17.0).strong());
                ui.add_space(8.0);
                if ui.button(t!("Show all")).clicked() {
                    self.filter = "all";
                    self.shelf.show_all();
                }
            }
        });
    }

    fn draw_settings(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }

        let mut open = self.settings_open;
        egui::Window::new(t!("Settings"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .min_width(320.0)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                // Apply stays in sight in a small window, too.
                let most = (ctx.screen_rect().height() - 120.0).max(120.0);
                egui::ScrollArea::vertical().id_salt("settings_scroll").max_height(most).show(ui, |ui| {
                egui::Grid::new("settings_grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label(t!("Language:"));
                    let code = crate::i18n::known(&self.state.settings.language);
                    let name = crate::i18n::LANGUAGES.iter().find(|(c, _)| *c == code).map_or(code, |(_, n)| n);
                    egui::ComboBox::from_id_salt("language_cb").selected_text(name).width(220.0).show_ui(ui, |ui| {
                        for (c, n) in crate::i18n::LANGUAGES {
                            if ui.selectable_label(c == code, n).clicked() {
                                self.state.settings.language = c.to_owned();
                                // Shown at once; Cancel takes it back.
                                crate::i18n::set(c);
                            }
                        }
                    });
                    ui.end_row();

                    ui.label(t!("Play sound:"));
                    ui.checkbox(&mut self.state.settings.sound, "");
                    ui.end_row();

                    ui.label(t!("Sound output:"));
                    let chosen = &self.state.settings.sound_output;
                    let shown = if chosen.is_empty() {
                        t!("Default").to_owned()
                    } else {
                        self.sound_outputs.iter().find(|(n, _)| n == chosen).map_or_else(|| chosen.clone(), |(_, d)| d.clone())
                    };
                    ui.add_enabled_ui(self.state.settings.sound, |ui| {
                        egui::ComboBox::from_id_salt("sound_output_cb").selected_text(shown).width(220.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut self.state.settings.sound_output, String::new(), t!("Default"));
                            for (name, description) in &self.sound_outputs {
                                ui.selectable_value(&mut self.state.settings.sound_output, name.clone(), description);
                            }
                        });
                    });
                    ui.end_row();

                    self.draw_playback_row(ui);

                    ui.label(t!("Screensaver:")).on_hover_text(t!(
                        "The wallpapers come before all windows while nobody uses the computer. The tray icon has to run"
                    ));
                    ui.horizontal_wrapped(|ui| {
                        let minutes = &mut self.state.settings.screensaver_minutes;
                        let name = |n: u32| if n == 0 { t!("Never").to_owned() } else { tf!("After {n} min", n = n) };
                        egui::ComboBox::from_id_salt("saver_cb").selected_text(name(*minutes)).show_ui(ui, |ui| {
                            for n in [0, 1, 2, 3, 5, 10, 15, 30, 60] {
                                ui.selectable_value(minutes, n, name(n));
                            }
                        });
                        #[cfg(target_os = "linux")]
                        if ui.button(t!("Show now")).clicked() {
                            match crate::plasma::saver() {
                                Ok(Some(mut child)) => {
                                    std::thread::spawn(move || child.wait());
                                }
                                Ok(None) => self.status_msg = t!("No screen shows a wallpaper of WallKiln.").to_owned(),
                                Err(e) => self.status_msg = format!("{e:#}"),
                            }
                        }
                    });
                    ui.end_row();

                    ui.label(t!("Change the wallpaper:")).on_hover_text(t!(
                        "The wallpapers of the playlist take turns while the tray icon runs. Right click a wallpaper to add it"
                    ));
                    ui.horizontal(|ui| {
                        let every = |minutes: u32| match minutes {
                            0 => t!("Never").to_owned(),
                            m if m < 60 => tf!("every {n} min", n = m),
                            m => tf!("every {n} h", n = m / 60),
                        };
                        egui::ComboBox::from_id_salt("playlist_cb").selected_text(every(self.state.settings.playlist_minutes)).show_ui(
                            ui,
                            |ui| {
                                for minutes in [0, 1, 5, 10, 15, 30, 60, 120, 360, 720, 1440] {
                                    ui.selectable_value(&mut self.state.settings.playlist_minutes, minutes, every(minutes));
                                }
                            },
                        );
                        ui.checkbox(&mut self.state.settings.playlist_shuffle, t!("Shuffle"));
                        ui.label(egui::RichText::new(tf!("{n} in the playlist", n = self.playlist.len())).weak());
                        if ui.button(t!("Playlists and schedule…")).clicked() {
                            self.lists_window.open = true;
                        }
                    });
                    ui.end_row();

                    self.draw_daynight_row(ui);

                    ui.label(t!("Transition:")).on_hover_text(t!("How a new wallpaper takes the place of the old one"));
                    ui.horizontal(|ui| {
                        use crate::transition::{KINDS, RANDOM};
                        let settings = &mut self.state.settings;
                        let name = match &settings.transition[..] {
                            "" => t!("None"),
                            RANDOM => t!("Random"),
                            kind => KINDS.iter().find(|k| k.0 == kind).map_or("", |k| crate::i18n::t(k.1)),
                        };
                        egui::ComboBox::from_id_salt("transition_cb").selected_text(name).height(320.0).show_ui(ui, |ui| {
                            ui.selectable_value(&mut settings.transition, String::new(), t!("None"));
                            ui.selectable_value(&mut settings.transition, RANDOM.to_owned(), t!("Random"));
                            for (kind, name) in KINDS {
                                ui.selectable_value(&mut settings.transition, kind.to_owned(), crate::i18n::t(name));
                            }
                        });
                        if !settings.transition.is_empty() {
                            let mut seconds = settings.transition_ms as f32 / 1000.0;
                            if ui.add(egui::Slider::new(&mut seconds, 0.3..=5.0).step_by(0.1).suffix(" s")).changed() {
                                settings.transition_ms = (seconds * 1000.0).round() as u32;
                            }
                        }
                    });
                    ui.end_row();

                    self.draw_lights_rows(ui);

                    ui.label(t!("Scene smoothness:"));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.state.settings.render_fps, 30, t!("30 fps"));
                        ui.selectable_value(&mut self.state.settings.render_fps, 60, t!("60 fps"));
                    });
                    ui.end_row();

                    ui.label(t!("Frame limit:")).on_hover_text(t!(
                        "For live scenes and web wallpapers that have none of their own"
                    ));
                    ui.add(showing::frames(&mut self.state.settings.frame_limit));
                    ui.end_row();

                    ui.label(t!("Scene size:"));
                    egui::ComboBox::from_id_salt("render_size_cb")
                        .selected_text(format!("{} px", self.state.settings.render_size))
                        .show_ui(ui, |ui| {
                            for size in [1280, 1920, 2560, 3840] {
                                ui.selectable_value(&mut self.state.settings.render_size, size, format!("{size} px"));
                            }
                        });
                    ui.end_row();

                    ui.label(t!("Scenes in Ultra quality:")).on_hover_text(t!(
                        "Wide glow in HDR scenes, soft shadows and darker corners in 3D scenes, as in Wallpaper Engine on Ultra. Needs more from the graphics card"
                    ));
                    ui.checkbox(&mut self.state.settings.hdr_glow, "");
                    ui.end_row();

                    ui.label(t!("Smooth edges in 3D scenes:")).on_hover_text(t!(
                        "MSAA: edges of 3D models are drawn with several samples a pixel. Needs more from the graphics card and more of its memory"
                    ));
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.state.settings.smooth_edges, 0, t!("Off"));
                        for samples in [2, 4, 8] {
                            ui.selectable_value(&mut self.state.settings.smooth_edges, samples, format!("{samples}×"));
                        }
                    });
                    ui.end_row();

                    self.draw_storage_rows(ui);

                    ui.label(t!("Keep rendered scenes:"))
                        .on_hover_text(t!("A scene shown again is not rendered again. The oldest go first"));
                    egui::ComboBox::from_id_salt("video_cache_cb")
                        .selected_text(tf!("up to {size} GB", size = self.state.settings.video_cache_gb))
                        .show_ui(ui, |ui| {
                            for size in [1, 2, 5, 10, 20] {
                                ui.selectable_value(&mut self.state.settings.video_cache_gb, size, tf!("up to {size} GB", size = size));
                            }
                        });
                    ui.end_row();

                    self.draw_assistants_row(ui);

                    ui.label(t!("Start at login:"));
                    let prev_login = self.state.settings.start_at_login;
                    ui.checkbox(&mut self.state.settings.start_at_login, "");
                    if self.state.settings.start_at_login != prev_login {
                        set_autostart(self.state.settings.start_at_login);
                    }
                    ui.end_row();

                    ui.label(t!("Look for updates:"))
                        .on_hover_text(t!("Looks on GitHub for a newer WallKiln when the window opens and then once an hour"));
                    ui.checkbox(&mut self.state.settings.look_for_updates, "");
                    ui.end_row();

                    ui.label(t!("Version:"));
                    ui.label(egui::RichText::new(concat!("WallKiln ", env!("WALLKILN_VERSION"))).weak())
                        .on_hover_text(t!("The same as `wallkiln --version`"));
                    ui.end_row();
                });
                });

                ui.separator();
                ui.horizontal(|ui| {
                    if ui.add(theme::primary(t!("Apply"))).clicked() {
                        // Write settings to config.toml so daemon picks them up
                        if let Some(m) = apply_settings_to_config(&self.state.settings) {
                            self.status_msg = m;
                        }
                        save_gui_state(&self.state);
                        self.settings_open = false;
                    }
                    if ui.button(t!("Cancel")).clicked() {
                        // Reload from disk to discard changes
                        crate::i18n::from_settings();
                        self.state = load_gui_state();
                        self.settings_open = false;
                    }
                });
            });
        // Closed without Apply: the language tried out goes back too.
        if !open {
            crate::i18n::from_settings();
            self.state.settings.language = crate::i18n::current().to_owned();
        }
        // The rows may have closed it as well.
        self.settings_open &= open;
    }
}

impl eframe::App for WallkilnApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Report when the apply process is done (a video wallpaper needs no process afterwards).
        if let Some(status) = self.daemon_process.as_mut().and_then(|c| c.try_wait().ok().flatten()) {
            self.daemon_process = None;
            log::info!("the apply process ended: {status}");
            self.status_msg =
                if status.success() { t!("Wallpaper applied.").into() } else { tf!("Failed to apply ({status}).", status = status) };
            self.plugin_updated = crate::plasma::plugin_waits_for_restart();
            self.apply_waiting(status.success());
        }
        if let Some(status) = self.exporting.as_mut().and_then(|(c, _, _, _)| c.try_wait().ok().flatten()) {
            if let Some((_, folder, zip, title)) = self.exporting.take() {
                self.finish_export(status.success(), &folder, &zip, &title);
            }
        }
        if self.exporting.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some(status) = self.preparing.as_mut().and_then(|(c, _)| c.try_wait().ok().flatten()) {
            if let Some((_, title)) = self.preparing.take() {
                self.status_msg = if status.success() {
                    tf!("Video of {title} is ready.", title = title)
                } else {
                    tf!("No video was made of {title} ({status}).", title = title, status = status)
                };
            }
        }
        if self.daemon_process.is_some() || self.preparing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if let Some(picked) = self.picking.as_ref().and_then(|r| r.try_recv().ok()) {
            self.picking = None;
            match picked {
                Ok(path) if !path.is_empty() && self.save_for.is_some() => self.start_export(PathBuf::from(path)),
                Ok(path) if !path.is_empty() => self.add_entry(PathBuf::from(path)),
                Ok(_) => self.save_for = None,
                Err(()) => self.status_msg = t!("No file dialog (kdialog). Type the path instead.").into(),
            }
        }
        if self.picking.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if let Some(added) = self.importing.as_ref().and_then(|r| r.try_recv().ok()) {
            self.importing = None;
            let fine = added.is_ok();
            self.show_imported(added);
            let failed = self.drops.take_failed();
            if !failed.is_empty() {
                self.status_msg = tf!("Imported, but not all: {why}", why = failed.join("; "));
            }
            if fine {
                self.clean_duplicates();
            }
        }
        self.follow_cleaning(ctx);
        self.read_edited();
        if ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true))) {
            self.list_new_folders();
        }
        if self.importing.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            self.focus_search = true;
        }
        if !ctx.wants_keyboard_input() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::A)) {
                self.marked = self.shown().into_iter().map(|i| self.library[i].path.clone()).collect();
                self.status_msg = tf!("{count} selected. Export… saves them all, Esc clears.", count = self.marked.len());
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.marked.clear();
            }
            // As the Remove button; not behind a dialog or another page.
            if !self.discover.open && !self.asking() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Delete)) {
                self.remove_selected();
            }
        }
        self.follow_drops(ctx);
        #[cfg(windows)]
        self.follow_settings(ctx);
        self.load_pending_previews(ctx);
        self.follow_download(ctx);

        if self.library_moves() {
            egui::CentralPanel::default().show(ctx, |_| {});
            self.draw_storage(ctx);
            return;
        }

        // Top toolbar
        egui::TopBottomPanel::top("top_bar").min_height(36.0).show(ctx, |ui| {
            ui.add_space(4.0);
            self.draw_top_bar(ui);
            ui.add_space(2.0);
        });

        self.draw_choosing(ctx);

        // Action bar at the bottom
        egui::TopBottomPanel::bottom("action_bar").min_height(32.0).show(ctx, |ui| {
            ui.add_space(3.0);
            self.draw_action_bar(ui);
            ui.add_space(3.0);
        });

        if self.discover.open {
            self.draw_discover(ctx);
        } else {
            self.draw_properties(ctx);

            // Central panel: library grid
            egui::CentralPanel::default().show(ctx, |ui| {
                self.draw_filter_bar(ui);
                ui.separator();
                if self.list_view {
                    self.draw_library_list(ui);
                } else {
                    self.draw_library_grid(ui);
                }
            });
        }

        // Settings modal
        self.draw_settings(ctx);
        self.draw_playback_window(ctx);
        self.draw_playlists(ctx);
        self.draw_confirm_remove(ctx);
        self.draw_confirm_remove_many(ctx);
        self.draw_shelf_dialogs(ctx);
        self.draw_online(ctx);
        self.draw_assistants(ctx);
        self.draw_rename(ctx);
        self.draw_storage(ctx);
        self.draw_confirm_update(ctx);
        self.draw_displays(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.sync_state();
        // The desktop would go on drawing the scene live, which costs more than its video.
        #[cfg(windows)]
        if self.retune.as_ref().is_some_and(|r| crate::plasma::try_live(&r.folder).is_ok_and(|t| t == crate::win::Tried::UntilRendered)) {
            self.render_retuned();
        }
        // Don't kill the daemon on GUI exit — it keeps running as background wallpaper
    }
}

/// A display in the words of the user's language.
fn screen_name(screen: &crate::plasma::Screen) -> String {
    let [_, _, w, h] = screen.rect;
    format!("{} ({w}x{h})", place_name(screen.index))
}

/// "Display 1", or "Display 1, part 2".
fn place_name(at: u32) -> String {
    let n = crate::place::screen(at) + 1;
    match crate::place::part(at) {
        Some(part) => tf!("Display {n}, part {part}", n = n, part = part),
        None => tf!("Display {n}", n = n),
    }
}

/// Put something at the right end of a row of a wrapped layout, or of the next row when it is wider than what is left.
fn at_right(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let id = ui.next_auto_id().with("at_right");
    let wide: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    if wide > ui.available_size_before_wrap().x {
        ui.end_row();
    }
    let size = Vec2::new(ui.available_size_before_wrap().x, ui.spacing().interact_size.y);
    let inner = ui.allocate_ui_with_layout(size, egui::Layout::right_to_left(egui::Align::Center), |ui| {
        add(ui);
        ui.min_rect().width()
    });
    if inner.inner != wide {
        ui.data_mut(|d| d.insert_temp(id, inner.inner));
        ui.ctx().request_repaint();
    }
}

/// Where the columns begin and end in a row, given their shares of its width.
fn column_edges(row: egui::Rect, columns: &[f32; 2]) -> [f32; 3] {
    let mut edges = [row.left(); 3];
    for i in 0..COLUMNS.len() {
        edges[i + 1] = edges[i] + row.width() * columns[i];
    }
    edges
}

/// One line of text from `left` up to `right`, cut short where it does not fit.
fn cell(ui: &egui::Ui, text: &str, left: f32, right: f32, middle: f32, color: Color32) {
    let font = egui::TextStyle::Button.resolve(ui.style());
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((right - left).max(0.0));
    let galley = ui.fonts(|f| f.layout_job(job));
    ui.painter().galley(egui::pos2(left, middle - galley.size().y / 2.0), galley, color);
}

/// The head of the list view: a click on a column sorts by it, a second one
/// turns the order round; the lines between the columns can be dragged.
fn list_header(ui: &mut egui::Ui, columns: &mut [f32; 2], sort: &mut (usize, bool)) {
    const LEAST: f32 = 0.06;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 26.0), egui::Sense::hover());
    let edges = column_edges(rect, columns);
    let line = ui.visuals().widgets.noninteractive.bg_stroke;
    for (i, name) in COLUMNS.iter().map(|c| crate::i18n::t(c)).enumerate() {
        let area = egui::Rect::from_x_y_ranges(edges[i]..=edges[i + 1], rect.y_range());
        let response = ui.interact(area, ui.id().with(("column", i)), egui::Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        if response.hovered() {
            let hover = if ui.visuals().dark_mode { theme::CARD_HOVER } else { Color32::from_gray(0xd6) };
            ui.painter().rect_filled(area, 0.0, hover);
        }
        let arrow = match *sort {
            (column, false) if column == i => "  ⏶",
            (column, true) if column == i => "  ⏷",
            _ => "",
        };
        cell(ui, &format!("{name}{arrow}"), area.left() + 8.0, area.right() - 8.0, area.center().y, ui.visuals().text_color());
        if response.clicked() {
            *sort = (i, sort.0 == i && !sort.1);
        }
    }
    for i in 0..COLUMNS.len() - 1 {
        let x = edges[i + 1];
        let grip = egui::Rect::from_x_y_ranges(x - 4.0..=x + 4.0, rect.y_range());
        let response = ui.interact(grip, ui.id().with(("column edge", i)), egui::Sense::drag());
        if response.hovered() || response.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if let Some(mouse) = response.interact_pointer_pos().filter(|_| response.dragged()) {
            let both = columns[i] + columns[i + 1];
            let left = ((mouse.x - edges[i]) / rect.width().max(1.0)).clamp(LEAST, (both - LEAST).max(LEAST));
            columns[i] = left;
            columns[i + 1] = both - left;
        }
        ui.painter().vline(x, rect.y_range(), line);
    }
    ui.painter().hline(rect.x_range(), rect.bottom(), line);
}

/// One wallpaper of the list view: the whole width of the row takes clicks.
/// Every second row is shaded (`odd`), to tell the rows apart.
fn list_row(ui: &mut egui::Ui, entry: &LibEntry, columns: &[f32; 2], odd: bool, picked: bool, starred: bool) -> egui::Response {
    const ROW_H: f32 = 52.0;
    let (rect, response) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW_H), egui::Sense::click());
    response.widget_info(|| {
        let text = format!("{}, {}", entry.title, entry.kind);
        egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, picked, text)
    });
    if !ui.is_rect_visible(rect) {
        return response;
    }
    let dark = ui.visuals().dark_mode;
    let fill = match (picked, response.hovered(), odd) {
        (true, ..) if dark => Color32::from_rgb(0x3a, 0x2c, 0x2e),
        (true, ..) => Color32::from_rgb(0xf7, 0xdc, 0xcd),
        (_, true, _) if dark => theme::CARD_HOVER,
        (_, true, _) => Color32::from_gray(0xd6),
        (_, _, true) if dark => theme::CARD,
        (_, _, true) => Color32::from_gray(0xe8),
        _ if dark => Color32::TRANSPARENT,
        _ => Color32::WHITE,
    };
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, fill);
    if picked {
        // An ember bar on the left marks the picked row.
        painter.rect_filled(egui::Rect::from_min_size(rect.min, Vec2::new(3.0, ROW_H)), 1.5, theme::EMBER);
    }
    let thumb = egui::Rect::from_min_size(rect.min + Vec2::new(10.0, 5.0), Vec2::new(74.0, ROW_H - 10.0));
    match &entry.texture {
        Some(tex) => {
            let s = tex.size();
            let uv = cover_uv(Vec2::new(s[0] as f32, s[1] as f32), thumb.size());
            egui::Image::new(egui::load::SizedTexture::new(tex.id(), thumb.size())).uv(uv).rounding(3.0).paint_at(ui, thumb);
        }
        None => {
            painter.rect_filled(thumb, 3.0, theme::DEEP);
        }
    }
    let edges = column_edges(rect, columns);
    cell(ui, entry.column(0), thumb.right() + 12.0, edges[1] - 8.0, rect.center().y, theme::text(ui));
    let place = egui::Rect::from_min_max(egui::pos2(edges[1] + 8.0, rect.center().y - 10.0), egui::pos2(edges[2], rect.center().y + 10.0));
    let mut pills =
        ui.new_child(egui::UiBuilder::new().id_salt("pills").max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
    pills.set_clip_rect(place.intersect(ui.clip_rect()));
    pills.spacing_mut().item_spacing.x = 6.0;
    theme::pill(&mut pills, &entry.kind, kind_color(&entry.kind));
    if starred {
        theme::pill(&mut pills, "★", theme::FLAME);
    }
    if entry.online.is_some() {
        theme::pill(&mut pills, t!("Online"), theme::FLAME);
    }
    if entry.layered {
        theme::pill(&mut pills, MARK, theme::EMBER);
    }
    // Only what does not fully work is worth a word.
    if !matches!(entry.status, WallpaperStatus::Works) {
        theme::pill(&mut pills, entry.status.badge_text(), entry.status.badge_color());
    }
    response
}
// ── Status checking ───────────────────────────────────────────────────────────

fn check_status(original: &Path) -> WallpaperStatus {
    // ── Wallpaper Engine folder ───────────────────────────────────────────────
    // A preset is as good as the wallpaper it is made from.
    let (base, _) = crate::library::resolve_preset(original);
    let path = base.as_path();
    let proj_path = path.join("project.json");
    if proj_path.exists() {
        let proj = match crate::library::read_project(path) {
            Ok(v) => v,
            Err(_) => return WallpaperStatus::NotSupported(t!("Cannot read project.json").into()),
        };
        let kind = crate::library::project_kind(&proj);
        if kind.is_empty() {
            if let Some(id) = proj["dependency"].as_str().filter(|d| !d.is_empty()) {
                if crate::library::preset_video(path).is_some() {
                    return WallpaperStatus::Partial(vec![tf!(
                        "a preset of Workshop wallpaper {id}, which is not here: only the preset's own video plays",
                        id = id
                    )]);
                }
                return WallpaperStatus::NotSupported(tf!(
                    "a preset of Workshop wallpaper {id}, which is not here; import that wallpaper too",
                    id = id
                ));
            }
        }

        return match kind.as_str() {
            "video" => {
                let file = proj.get("file").and_then(|v| v.as_str());
                let found = file.is_some_and(|f| crate::library::inside(path, f).is_some())
                    || find_ext(path, &["mp4", "webm", "mkv", "avi"]).is_some();
                if found {
                    WallpaperStatus::Works
                } else {
                    WallpaperStatus::NotSupported(t!("No video file found").into())
                }
            }
            "image" => {
                let file = proj.get("file").and_then(|v| v.as_str());
                let found = file.is_some_and(|f| crate::library::inside(path, f).is_some())
                    || find_ext(path, &["png", "jpg", "jpeg", "bmp"]).is_some();
                if found {
                    WallpaperStatus::Works
                } else {
                    WallpaperStatus::NotSupported(t!("No image file found").into())
                }
            }
            "scene" => {
                // A scene that came with Wallpaper Engine is not packed.
                let pkg_path = crate::compose::package_path(path);
                if !pkg_path.exists() && !pkg_path.with_extension("json").exists() {
                    return WallpaperStatus::NotSupported(t!("scene.pkg not found").into());
                }
                let gaps = crate::support::scene_gaps(path);
                if gaps.is_empty() {
                    WallpaperStatus::Works
                } else {
                    WallpaperStatus::Partial(gaps)
                }
            }
            "web" => {
                let gaps = crate::support::page_gaps(path);
                if gaps.is_empty() {
                    WallpaperStatus::Works
                } else {
                    WallpaperStatus::Partial(gaps)
                }
            }
            "application" => WallpaperStatus::NotSupported(
                t!("it is a program (.exe), and WallKiln does not run those: they can do anything on this computer").into(),
            ),
            "" => WallpaperStatus::NotSupported(t!("project.json does not say what kind of wallpaper it is").into()),
            other => WallpaperStatus::NotSupported(tf!("Unsupported WE type: {other}", other = other)),
        };
    }

    WallpaperStatus::NotSupported(t!("Not a recognized wallpaper folder").into())
}

/// What tells copies of one wallpaper apart.
struct Copy<'a> {
    title: String,
    kind: &'a str,
    usable: bool,
    /// Lies where Wallpaper Engine keeps its wallpapers.
    steam: bool,
}

/// Which entries are second copies of another: one in Steam and one elsewhere,
/// of the same title. The library's stays, unless it is only the rendered
/// video of a scene that Steam has itself, or cannot be shown.
fn second_copies(copies: &[Copy]) -> std::collections::HashSet<usize> {
    let mut drop = std::collections::HashSet::new();
    for (s, ours) in copies.iter().enumerate().filter(|(_, c)| c.steam) {
        for (l, other) in copies.iter().enumerate().filter(|(_, c)| !c.steam && c.title == ours.title) {
            let original = matches!(ours.kind, "scene" | "application") && other.kind != ours.kind;
            let steam_stays = ours.usable && (original || !other.usable);
            drop.insert(if steam_stays { l } else { s });
        }
    }
    drop
}

/// Those of `found` that the window does not know.
fn unlisted(found: impl Iterator<Item = PathBuf>, known: &std::collections::HashSet<&PathBuf>) -> Vec<PathBuf> {
    found.filter(|p| !known.contains(p)).collect()
}

/// Folders downloaded by Wallpaper Engine; empty without Steam.
/// Wallpaper Engine wallpapers that were not copied into the library: shown from
/// where Steam keeps them.
fn workshop_folders() -> Vec<PathBuf> {
    crate::library::wallpaper_engine_folders().into_iter().filter(|p| crate::library::imported_copy(p).is_none()).collect()
}

/// What a file dialog asks for.
#[derive(Clone, Copy)]
enum Pick {
    Folder,
    OpenWallpaper,
    OpenPicture,
    /// A picture, a GIF or a video for a texture of a scene.
    OpenTexture,
    OpenFile,
    SaveZip,
}

const WALLPAPER_FILES: [&str; 15] =
    ["mp4", "webm", "mkv", "mov", "avi", "gif", "png", "jpg", "jpeg", "bmp", "webp", "html", "htm", "zip", "pkg"];

/// Ask for a file or folder. An empty answer means the user cancelled;
/// `Err` that there is no dialog.
const PICTURE_FILES: [&str; 5] = ["png", "jpg", "jpeg", "bmp", "webp"];
/// What moves and can be a texture too (`film.rs`).
const MOVING_FILES: [&str; 6] = ["gif", "mp4", "webm", "mkv", "mov", "avi"];

#[cfg(target_os = "linux")]
fn ask_path(title: &str, pick: Pick, start: &Path) -> Result<String, ()> {
    let mut dialog = std::process::Command::new("kdialog");
    dialog.args(["--title", title]);
    match pick {
        Pick::Folder => dialog.arg("--getexistingdirectory").arg(start),
        Pick::SaveZip => dialog.arg("--getsavefilename").arg(start).arg("ZIP archive (*.zip)"),
        Pick::OpenWallpaper => {
            let patterns: Vec<String> = WALLPAPER_FILES.iter().map(|e| format!("*.{e}")).collect();
            dialog.arg("--getopenfilename").arg(start).arg(format!("Wallpapers ({})", patterns.join(" ")))
        }
        Pick::OpenPicture => {
            let patterns: Vec<String> = PICTURE_FILES.iter().map(|e| format!("*.{e}")).collect();
            dialog.arg("--getopenfilename").arg(start).arg(format!("Pictures ({})", patterns.join(" ")))
        }
        Pick::OpenTexture => {
            let patterns: Vec<String> = PICTURE_FILES.iter().chain(&MOVING_FILES).map(|e| format!("*.{e}")).collect();
            dialog.arg("--getopenfilename").arg(start).arg(format!("Pictures and videos ({})", patterns.join(" ")))
        }
        Pick::OpenFile => dialog.arg("--getopenfilename").arg(start),
    };
    match dialog.output() {
        Ok(out) => Ok(String::from_utf8_lossy(&out.stdout).trim().to_string()),
        Err(_) => Err(()),
    }
}

#[cfg(windows)]
fn ask_path(title: &str, pick: Pick, start: &Path) -> Result<String, ()> {
    let dialog = rfd::FileDialog::new().set_title(title);
    let chosen = match pick {
        Pick::Folder => dialog.set_directory(start).pick_folder(),
        Pick::OpenWallpaper => dialog.set_directory(start).add_filter(t!("Wallpapers"), &WALLPAPER_FILES).pick_file(),
        Pick::OpenPicture => dialog.set_directory(start).add_filter(t!("Pictures"), &PICTURE_FILES).pick_file(),
        Pick::OpenTexture => {
            let all: Vec<&str> = PICTURE_FILES.iter().chain(&MOVING_FILES).copied().collect();
            dialog.set_directory(start).add_filter(t!("Pictures"), &all).pick_file()
        }
        Pick::OpenFile => dialog.set_directory(start).pick_file(),
        Pick::SaveZip => {
            let dialog = dialog.add_filter("ZIP archive", &["zip"]);
            let dialog = match start.parent() {
                Some(dir) => dialog.set_directory(dir),
                None => dialog,
            };
            dialog.set_file_name(start.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()).save_file()
        }
    };
    Ok(chosen.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default())
}

/// Many Workshop titles are Chinese or Japanese, which the built-in fonts lack.
fn add_cjk_font(ctx: &egui::Context) {
    #[cfg(target_os = "linux")]
    const CJK: &[&str] = &["/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc"];
    #[cfg(windows)]
    const CJK: &[&str] = &["C:\\Windows\\Fonts\\msyh.ttc", "C:\\Windows\\Fonts\\YuGothM.ttc", "C:\\Windows\\Fonts\\malgun.ttf"];
    let Some(data) = CJK.iter().find_map(|f| std::fs::read(f).ok()) else { return };
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert("cjk".into(), egui::FontData::from_owned(data));
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts.families.entry(family).or_default().push("cjk".into());
    }
    ctx.set_fonts(fonts);
}

// ── Helpers ───────────────────────────────────────────────────────────────────

/// A title that is safe as a file name.
fn file_name(title: &str) -> String {
    let name: String = title.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let name = name.trim_matches('_');
    if name.is_empty() {
        "wallpaper".into()
    } else {
        name.to_string()
    }
}

fn folder_info(path: &Path) -> (String, String) {
    let fallback_name = || path.file_name().unwrap_or_default().to_string_lossy().to_string();

    if let Ok(proj) = crate::library::read_project(path) {
        let title =
            proj.get("title").and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(|s| s.to_owned()).unwrap_or_else(fallback_name);
        // A preset is shown as the kind of wallpaper it is made from.
        let base = crate::library::resolve_preset(path).0;
        let kind = if base != path {
            folder_info(&base).1
        } else {
            Some(crate::library::project_kind(&proj)).filter(|k| !k.is_empty()).unwrap_or_else(|| "unknown".into())
        };
        return (title, kind.to_lowercase());
    }
    (fallback_name(), "unknown".to_owned())
}

pub(crate) fn find_preview(folder: &Path) -> Option<PathBuf> {
    // Check project.json preview field
    if let Ok(proj) = crate::library::read_project(folder) {
        if let Some(p) = proj.get("preview").and_then(|v| v.as_str()).and_then(|name| crate::library::inside(folder, name)) {
            return Some(p);
        }
    }
    // Scan common names
    for name in &["preview.png", "preview.jpg", "preview.jpeg", "preview.gif"] {
        let p = folder.join(name);
        if p.exists() {
            return Some(p);
        }
    }
    None
}

fn decode_preview(path: &Path) -> Option<egui::ColorImage> {
    let img = image::open(path).ok()?.resize(160, 100, image::imageops::FilterType::Triangle).to_rgba8();
    let (w, h) = img.dimensions();
    Some(egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img.into_raw()))
}

/// Whether a folder is WallKiln's own copy, inside its library.
fn in_library(path: &Path) -> bool {
    crate::library::root().zip(path.canonicalize().ok()).is_some_and(|(root, p)| root.canonicalize().is_ok_and(|r| p.starts_with(r)))
}

#[cfg(target_os = "linux")]
pub(crate) fn move_to_trash(path: &Path) -> anyhow::Result<()> {
    let status = std::process::Command::new("gio").arg("trash").arg(path).status()?;
    anyhow::ensure!(status.success(), "gio trash failed ({status})");
    Ok(())
}

#[cfg(windows)]
pub(crate) fn move_to_trash(path: &Path) -> anyhow::Result<()> {
    crate::win::move_to_recycle_bin(path)
}

fn find_ext(dir: &Path, exts: &[&str]) -> Option<PathBuf> {
    std::fs::read_dir(dir).ok()?.flatten().find_map(|e| {
        let p = e.path();
        let ext = p.extension()?.to_str()?.to_lowercase();
        if exts.iter().any(|&x| x == ext) {
            Some(p)
        } else {
            None
        }
    })
}

fn kind_color(kind: &str) -> Color32 {
    match kind {
        "video" => Color32::from_rgb(80, 160, 230),
        "image" => Color32::from_rgb(80, 200, 130),
        "scene" => Color32::from_rgb(200, 150, 80),
        "web" => Color32::from_rgb(180, 100, 220),
        _ => Color32::from_gray(150),
    }
}

// ── Socket communication ──────────────────────────────────────────────────────

#[cfg(windows)]
pub(crate) fn send_socket_cmd(_cmd: &str) -> bool {
    // On Windows `run` hands the wallpaper to the tray process and ends.
    false
}

#[cfg(windows)]
pub fn start_daemon_socket() {}

#[cfg(target_os = "linux")]
pub(crate) fn send_socket_cmd(cmd: &str) -> bool {
    let xdg = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let sock = format!("{xdg}/wallkiln.sock");
    let Ok(mut stream) = std::os::unix::net::UnixStream::connect(&sock) else { return false };
    use std::io::Write;
    writeln!(stream, "{cmd}").is_ok()
}

#[cfg(target_os = "linux")]
extern "C" {
    fn _exit(status: i32) -> !;
}

#[cfg(target_os = "linux")]
/// Start a socket listener for the daemon process.
/// Call this once when `wallkiln run` starts.
/// Only handles "stop" for now — "apply" requires wallpaper hotswap support.
pub fn start_daemon_socket() {
    let xdg = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let sock = format!("{xdg}/wallkiln.sock");
    let _ = std::fs::remove_file(&sock);

    std::thread::spawn(move || {
        let Ok(listener) = std::os::unix::net::UnixListener::bind(&sock) else { return };
        for stream in listener.incoming().flatten() {
            use std::io::BufRead;
            let reader = std::io::BufReader::new(stream);
            for line in reader.lines().map_while(Result::ok) {
                match line.trim() {
                    "stop" => {
                        log::info!("Received stop command via socket");
                        // `exit` would unload the graphics driver while the main
                        // thread may still be rendering, which crashes.
                        // SAFETY: ends the process at once; nothing needs cleanup.
                        unsafe { _exit(0) }
                    }
                    cmd => {
                        log::debug!("Socket: unhandled command: {cmd}");
                    }
                }
            }
        }
    });
}

// ── Persistence ───────────────────────────────────────────────────────────────

/// The name of a wallpaper in the window: the user's, or its own.
fn listed_as(state: &GuiState, path: &Path, own_title: &str) -> String {
    match state.names.get(path) {
        Some(name) => name.clone(),
        None => words::title(own_title, path.file_name().and_then(|n| n.to_str()).unwrap_or("")),
    }
}

/// The wallpapers of the library and of Steam, as the window names them.
pub fn listed() -> Vec<crate::mcp::Listed> {
    let state = load_gui_state();
    crate::library::folders()
        .into_iter()
        .chain(workshop_folders())
        .filter(|p| !state.hidden.contains(p) && !crate::standin::is_one(p))
        .map(|folder| {
            let title = listed_as(&state, &folder, &folder_info(&folder).0);
            let id = folder.file_name().unwrap_or_default().to_string_lossy().into_owned();
            crate::mcp::Listed { folder, id, title }
        })
        .collect()
}

fn gui_state_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from("/tmp")).join("wallkiln").join("gui.json")
}

/// The name of a wallpaper as the window has it: the user's, its own, or that of its file.
pub fn title_of(wallpaper: &Path) -> String {
    if let Some(name) = load_gui_state().names.get(wallpaper) {
        return name.clone();
    }
    let title = crate::library::read_project(wallpaper).ok().and_then(|p| p["title"].as_str().map(str::to_owned));
    let file = || wallpaper.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    title.filter(|t| !t.trim().is_empty()).unwrap_or_else(file)
}

/// What was applied last: it comes back at the next login.
pub fn last_applied() -> Option<PathBuf> {
    load_gui_state().last_applied
}

fn load_gui_state() -> GuiState {
    let path = gui_state_path();
    let mut state: GuiState = std::fs::read_to_string(&path).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default();
    // The language lives in the settings file, which the editor and the tray read too.
    state.settings.language = crate::i18n::current().to_owned();
    // So do the sound and the playlist, which `wallkiln mute` and the tray change.
    if let Ok(cfg) = crate::config::Config::load(&crate::config::Config::system_path()) {
        if crate::config::Config::system_path().exists() {
            state.settings.sound = cfg.sound;
        }
        state.settings.extras = lights::Extras::of(&cfg);
        state.settings.playlist_minutes = cfg.playlist.minutes;
        state.settings.playlist_shuffle = cfg.playlist.shuffle;
        state.settings.daynight = cfg.playlist.daynight;
        state.settings.transition = cfg.transition;
        state.settings.transition_ms = cfg.transition_ms;
        state.settings.screensaver_minutes = cfg.screensaver_minutes;
        state.settings.lights = cfg.lights;
        state.settings.hdr_glow = cfg.hdr_glow;
        state.settings.smooth_edges = cfg.smooth_edges;
    }
    state.settings.frame_limit = crate::showing::Showing::shared().fps;
    state
}

/// Whether *Settings → Look for updates* is on, for the tray.
pub fn looks_for_updates() -> bool {
    load_gui_state().settings.look_for_updates
}

fn save_gui_state(state: &GuiState) {
    if !storage::may_save() {
        return;
    }
    let path = gui_state_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Ok(text) = serde_json::to_string_pretty(state) {
        let _ = std::fs::write(&path, text);
    }
}

/// Save the settings; a message for the user when something more is needed.
fn apply_settings_to_config(settings: &GuiSettings) -> Option<String> {
    let mut message = None;
    let mut shared = crate::showing::Showing::shared();
    if shared.fps != settings.frame_limit {
        shared.fps = if settings.frame_limit == 0 { 0 } else { settings.frame_limit.max(5) };
        if let Err(e) = shared.save_for_all().and_then(|()| crate::plasma::set_showing()) {
            log::warn!("the frame limit cannot be set: {e:#}");
        }
    }
    // Every output, Bluetooth too, needs Qt's PulseAudio backend in Plasma.
    #[cfg(target_os = "linux")]
    if settings.sound {
        match crate::plasma::use_pulse_backend() {
            Ok(true) => message = Some(
                t!("Sound is on. Restart Plasma once so every output (Bluetooth too) can be used: systemctl --user restart plasma-plasmashell")
                    .to_owned(),
            ),
            Ok(false) => {}
            Err(e) => log::warn!("the sound backend cannot be set: {e:#}"),
        }
    }
    let cfg_path = crate::config::Config::system_path();
    if let Ok(mut cfg) = crate::config::Config::load(&cfg_path) {
        let changed = cfg.sound != settings.sound || cfg.sound_output != settings.sound_output;
        let quality = cfg.render_fps != settings.render_fps
            || cfg.render_size != settings.render_size
            || cfg.hdr_glow != settings.hdr_glow
            || cfg.smooth_edges != settings.smooth_edges;
        cfg.render_fps = settings.render_fps;
        cfg.render_size = settings.render_size;
        cfg.hdr_glow = settings.hdr_glow;
        cfg.smooth_edges = settings.smooth_edges;
        cfg.video_cache_gb = settings.video_cache_gb;
        cfg.playlist.minutes = settings.playlist_minutes;
        cfg.playlist.shuffle = settings.playlist_shuffle;
        cfg.playlist.daynight = settings.daynight.clone();
        let lit = cfg.lights != settings.lights;
        cfg.lights = settings.lights;
        let let_go = settings.extras.lets_go(&cfg);
        settings.extras.put(&mut cfg);
        let looks = cfg.transition != settings.transition || cfg.transition_ms != settings.transition_ms;
        cfg.transition = settings.transition.clone();
        cfg.transition_ms = settings.transition_ms;
        cfg.screensaver_minutes = settings.screensaver_minutes;
        let language = crate::i18n::known(&settings.language);
        if cfg.language != language {
            cfg.language = language.to_owned();
            #[cfg(target_os = "linux")]
            if let Err(e) = crate::plasma::set_words() {
                log::warn!("the menu on the desktop keeps its language: {e:#}");
            }
        }
        if quality && message.is_none() {
            message = Some(t!("Scenes are rendered with the new smoothness and size the next time they are applied.").to_owned());
        }
        cfg.sound = settings.sound;
        cfg.sound_output = settings.sound_output.clone();
        let _ = cfg.save(&cfg_path);
        // The tray follows the wallpaper; what is not wanted any more comes back at once, also without it.
        #[cfg(target_os = "linux")]
        if let_go {
            std::thread::spawn(|| {
                if let Err(e) = crate::desktop_look::restore_unwanted() {
                    log::warn!("what the desktop had before was not put back: {e:#}");
                }
            });
        }
        #[cfg(not(target_os = "linux"))]
        let _ = let_go;
        if looks {
            if let Err(e) = crate::plasma::set_looks() {
                log::warn!("the transition cannot be changed: {e:#}");
            }
        }
        if lit {
            if let Err(e) = crate::plasma::set_lights() {
                log::warn!("the lights cannot be changed: {e:#}");
            }
        }
        // Wallpapers already shown change without another Apply.
        if changed {
            if let Err(e) = crate::plasma::set_sound(settings.sound, &settings.sound_output) {
                log::warn!("the sound cannot be changed: {e:#}");
            }
        }
    }
    message
}

#[cfg(windows)]
fn set_autostart(enable: bool) {
    crate::win::set_autostart(enable);
}

#[cfg(target_os = "linux")]
fn set_autostart(enable: bool) {
    let dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from("~/.config")).join("autostart");
    let _ = std::fs::create_dir_all(&dir);
    let desktop = dir.join("wallkiln-gui.desktop");

    if enable {
        let exe = crate::desktop::executable();
        let _ = std::fs::write(&desktop, autostart_entry(&exe));
    } else {
        let _ = std::fs::remove_file(&desktop);
    }
}

/// Plasma keeps the wallpaper of every screen by itself, so at login only the
/// tray icon is needed; elsewhere the last wallpaper has to be restored.
#[cfg(target_os = "linux")]
fn autostart_entry(exe: &Path) -> String {
    let args = if crate::plasma::is_plasma() { "tray" } else { "gui --minimized --restore" };
    format!(
        "[Desktop Entry]\nType=Application\nName=WallKiln\nIcon=wallkiln\n\
         Exec={} {args}\nHidden=false\n",
        crate::desktop::quoted(exe)
    )
}

// ── One window at a time ──────────────────────────────────────────────────────

/// Make this the only window: an older one, maybe of an older build, is asked
/// to close. Returns once this process owns the instance socket.
#[cfg(windows)]
pub(crate) fn take_over(name: &str) {
    crate::win::take_over(name);
}

/// Make this the only window: an older one, maybe of an older build, is asked
/// to close. Returns once this process owns the instance socket.
#[cfg(target_os = "linux")]
pub(crate) fn take_over(name: &str) {
    let runtime = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    take_socket(&Path::new(&runtime).join(name));
}

#[cfg(target_os = "linux")]
fn take_socket(socket: &Path) {
    use std::io::{BufRead, Write};
    use std::os::unix::net::{UnixListener, UnixStream};

    let mut listener = None;
    for _ in 0..50 {
        match UnixListener::bind(socket) {
            Ok(l) => {
                listener = Some(l);
                break;
            }
            Err(_) => match UnixStream::connect(socket) {
                Ok(mut other) => {
                    let _ = writeln!(other, "quit");
                }
                // Nobody listens: a file left behind by a closed window.
                Err(_) => {
                    let _ = std::fs::remove_file(socket);
                }
            },
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let Some(listener) = listener else {
        log::warn!("cannot tell whether another window is open");
        return;
    };
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            for line in std::io::BufReader::new(stream).lines().map_while(Result::ok) {
                if line.trim() == "quit" {
                    log::info!("a newer window replaces this one");
                    // SAFETY: the state is saved on every change.
                    unsafe { _exit(0) }
                }
            }
        }
    });
}

// ── Public entry point ────────────────────────────────────────────────────────

/// Launch the egui GUI window.
pub fn run_gui(restore: bool, minimized: bool, update: bool, playback: bool, updated: bool) -> anyhow::Result<()> {
    // Beside the user's own window, when a debug build is tried out.
    let trial = cfg!(debug_assertions) && std::env::var_os("WALLKILN_TEST_CONFIG").is_some();
    if !trial {
        take_over("wallkiln-gui.sock");
        if let Err(e) = crate::desktop::install_launcher() {
            log::warn!("no menu entry: {e:#}");
        }
        #[cfg(target_os = "linux")]
        if updated {
            crate::plasma::after_update();
        }
        // Replaces a tray icon of an older build.
        crate::desktop::spawn_tray();
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WallKiln")
            // Ties the window to wallkiln.desktop, so it can be pinned.
            .with_app_id(crate::desktop::APP_ID)
            .with_icon(std::sync::Arc::new(
                crate::desktop::icon_rgba(crate::desktop::ICON_256)
                    .map_or_else(egui::IconData::default, |(rgba, width, height)| egui::IconData { rgba, width, height }),
            ))
            .with_inner_size([1024.0, 600.0])
            .with_min_inner_size([640.0, 420.0]),
        // Otherwise the action bar may start below the edge of a small screen.
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "WallKiln",
        options,
        Box::new(move |cc| {
            if minimized {
                cc.egui_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            let mut app = WallkilnApp::new(cc, restore);
            if update {
                app.update.install_when_found(&cc.egui_ctx);
            }
            if playback {
                app.open_playback();
            }
            if updated {
                app.status_msg = tf!("WallKiln {version} is installed.", version = env!("CARGO_PKG_VERSION"));
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|e| anyhow::anyhow!("GUI error: {e}"))
}

/// The top of the right-hand panel: what the selected wallpaper is. True when
/// the user asks to apply it.
/// The picture at the top of a details panel.
fn draw_picture(ui: &mut egui::Ui, texture: Option<&TextureHandle>) {
    let width = ui.available_width();
    let size = Vec2::new(width, (width * 9.0 / 16.0).round());
    match texture {
        Some(tex) => {
            let s = tex.size();
            let uv = cover_uv(Vec2::new(s[0] as f32, s[1] as f32), size);
            let image = egui::Image::new(egui::load::SizedTexture::new(tex.id(), size)).uv(uv).maintain_aspect_ratio(false);
            ui.add(image.fit_to_exact_size(size).rounding(6.0));
        }
        None => {
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            ui.painter().rect_filled(rect, 6.0, theme::DEEP);
        }
    }
}

/// A wallpaper in a grid: its picture, its name, and perhaps a note.
/// A line of the menu of a wallpaper in the library.
#[derive(Clone, Copy, PartialEq)]
enum Picked {
    Apply,
    Edit,
    Alive,
    /// In a window of its own, for recording it.
    Window,
    /// Only for a virtual desktop, by its number from 1; or its own wallpaper taken off it.
    Desktop(u32),
    NoDesktop(u32),
    Rename,
    /// Into the playlist, or out of it.
    Playlist,
    /// The same with the one for the night.
    NightPlaylist,
    /// Whether it colours the lights.
    Lights,
    /// The same with a named one, by its number.
    Named(usize),
    Remove,
}

/// The menu the right button opens on a wallpaper, and what was picked in it.
/// `lists` says whether it is in the playlist and in the one for the night, `night` whether there is one,
/// `lights` whether it colours the lights while those follow wallpapers, `named` the further playlists.
/// `more` adds the lines of the favourites and folders.
fn entry_menu(
    response: &egui::Response,
    // To change it, and to bring it to life.
    [editable, picture]: [bool; 2],
    lists: [bool; 2],
    night: bool,
    lights: Option<bool>,
    named: &[(String, bool)],
    more: &mut dyn FnMut(&mut egui::Ui),
) -> Option<Picked> {
    let mut picked = None;
    response.context_menu(|ui| {
        let playlist = match (night, lists[0]) {
            (false, false) => t!("Add to playlist"),
            (false, true) => t!("Remove from playlist"),
            (true, false) => t!("Add to day playlist"),
            (true, true) => t!("Remove from day playlist"),
        };
        let nightly = if lists[1] { t!("Remove from night playlist") } else { t!("Add to night playlist") };
        let desktops = virtual_desktops_now(ui);
        let lines = [
            (Picked::Apply, t!("Apply"), true),
            (Picked::Edit, t!("Edit"), editable),
            (Picked::Alive, t!("Bring to life"), picture),
            (Picked::Window, t!("Play in window"), true),
            (Picked::Rename, t!("Rename"), true),
            (Picked::Playlist, playlist, true),
            (Picked::NightPlaylist, nightly, night),
            (Picked::Lights, if lights == Some(true) { t!("Keep from the lights") } else { t!("Colour the lights") }, lights.is_some()),
        ];
        for (line, text, shown) in lines {
            if shown && ui.button(text).clicked() {
                picked = Some(line);
                ui.close_menu();
            }
        }
        if desktops.len() > 1 {
            ui.menu_button(t!("Virtual desktops"), |ui| {
                for (n, name) in (1..).zip(desktops.iter()) {
                    if ui.button(tf!("Show on {name} only", name = name)).clicked() {
                        picked = Some(Picked::Desktop(n));
                        ui.close_menu();
                    }
                }
                ui.separator();
                for (n, name) in (1..).zip(desktops.iter()) {
                    if ui.button(tf!("{name}: as the screen again", name = name)).clicked() {
                        picked = Some(Picked::NoDesktop(n));
                        ui.close_menu();
                    }
                }
            });
        }
        if !named.is_empty() {
            ui.menu_button(t!("Playlists"), |ui| {
                for (n, (name, mut inside)) in named.iter().cloned().enumerate() {
                    if ui.checkbox(&mut inside, name).changed() {
                        picked = Some(Picked::Named(n));
                        ui.close_menu();
                    }
                }
            });
        }
        ui.separator();
        more(ui);
        ui.separator();
        if ui.button(t!("Remove")).clicked() {
            picked = Some(Picked::Remove);
            ui.close_menu();
        }
    });
    picked
}

/// The names of the virtual desktops of Plasma, asked for when a menu opens and then every few seconds.
fn virtual_desktops_now(ui: &egui::Ui) -> std::sync::Arc<Vec<String>> {
    type Known = (f64, std::sync::Arc<Vec<String>>);
    let (id, now) = (egui::Id::new("virtual_desktops"), ui.input(|i| i.time));
    if let Some((_, known)) = ui.data(|d| d.get_temp::<Known>(id)).filter(|k| now - k.0 < 3.0) {
        return known;
    }
    #[cfg(target_os = "linux")]
    let names = crate::plasma::virtual_desktops().map_or_else(|_| Vec::new(), |all| all.into_iter().map(|(_, name)| name).collect());
    #[cfg(not(target_os = "linux"))]
    let names = Vec::new();
    let names = std::sync::Arc::new(names);
    ui.data_mut(|d| d.insert_temp(id, (now, names.clone())));
    names
}

/// Of a wallpaper made in the editor; a name, so the same in every language.
const MARK: &str = "WallKiln";

/// The mark in the corner of a card's picture.
fn draw_mark(ui: &egui::Ui, card: egui::Rect) {
    let text = ui.painter().layout_no_wrap(MARK.to_owned(), egui::FontId::proportional(10.5), Color32::WHITE);
    let place = egui::Rect::from_min_size(card.min + Vec2::splat(12.0), text.size() + Vec2::new(12.0, 4.0));
    ui.painter().rect_filled(place, 8.0, theme::EMBER.gamma_multiply(0.9));
    ui.painter().galley(place.min + Vec2::new(6.0, 2.0), text, Color32::WHITE);
}

/// Of a page from the internet, in the same corner: such a one is never from the editor.
fn draw_online_mark(ui: &egui::Ui, card: egui::Rect) {
    let text = ui.painter().layout_no_wrap(t!("Online").to_owned(), egui::FontId::proportional(10.5), theme::DEEP);
    let place = egui::Rect::from_min_size(card.min + Vec2::splat(12.0), text.size() + Vec2::new(12.0, 4.0));
    ui.painter().rect_filled(place, 8.0, theme::FLAME);
    ui.painter().galley(place.min + Vec2::new(6.0, 2.0), text, theme::DEEP);
}

/// The star in the other corner of a card's picture; true when clicked.
fn draw_star(ui: &mut egui::Ui, card: egui::Rect, wallpaper: &Path, starred: bool) -> bool {
    let place = egui::Rect::from_min_size(egui::pos2(card.right() - 34.0, card.top() + 10.0), Vec2::splat(24.0));
    let response = ui.interact(place, ui.id().with(("star", wallpaper)), egui::Sense::click());
    let tip = if starred { t!("Remove from favourites") } else { t!("Add to favourites") };
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, starred, tip));
    let colour = if starred || response.hovered() { theme::FLAME } else { Color32::WHITE };
    ui.painter().circle_filled(place.center(), 12.0, theme::DEEP.gamma_multiply(0.8));
    let font = egui::FontId::proportional(17.0);
    ui.painter().text(place.center(), egui::Align2::CENTER_CENTER, if starred { "★" } else { "☆" }, font, colour);
    response.on_hover_text(tip).clicked()
}

struct Card<'a> {
    texture: Option<&'a TextureHandle>,
    /// The picture is still to come.
    waiting: bool,
    title: &'a str,
    selected: bool,
    hovered: bool,
}

impl Card<'_> {
    /// `below` is the height of what `note` draws under the name.
    fn show(&self, ui: &mut egui::Ui, width: f32, below: f32, note: impl FnOnce(&mut egui::Ui)) -> egui::Response {
        let preview = Vec2::new(width - 12.0, ((width - 12.0) * 9.0 / 16.0).round());
        let (fill, stroke) = match (self.selected, self.hovered) {
            (true, _) => (Color32::from_rgb(0x3a, 0x2c, 0x2e), egui::Stroke::new(2.0_f32, theme::EMBER)),
            (_, true) => (theme::CARD_HOVER, egui::Stroke::new(1.0_f32, theme::FAINT)),
            _ => (theme::CARD, egui::Stroke::new(1.0_f32, theme::LINE)),
        };
        let frame = egui::Frame::none().fill(fill).rounding(8.0).stroke(stroke).inner_margin(egui::Margin::same(6.0));
        let inner = frame.show(ui, |ui| {
            ui.vertical(|ui| {
                ui.set_width(preview.x);
                ui.set_min_height(preview.y + 32.0 + below);
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                if let Some(tex) = self.texture {
                    let s = tex.size();
                    let size = Vec2::new(s[0] as f32, s[1] as f32);
                    let image = egui::Image::new(egui::load::SizedTexture::new(tex.id(), size)).uv(cover_uv(size, preview));
                    ui.add(image.maintain_aspect_ratio(false).fit_to_exact_size(preview).rounding(5.0));
                } else {
                    let (rect, _) = ui.allocate_exact_size(preview, egui::Sense::hover());
                    ui.painter().rect_filled(rect, 5.0, theme::DEEP);
                    if self.waiting {
                        let middle = egui::Rect::from_center_size(rect.center(), Vec2::splat(18.0));
                        egui::Spinner::new().size(18.0).color(theme::FAINT).paint_at(ui, middle);
                    } else {
                        let font = egui::FontId::proportional(11.0);
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t!("No preview"), font, theme::FAINT);
                    }
                }
                ui.add_space(5.0);
                // Cut with "…" at the card's edge (wrap mode above).
                ui.add(egui::Label::new(RichText::new(self.title).strong().size(12.5).color(theme::TEXT)).selectable(false));
                note(ui);
            });
        });
        inner.response.interact(egui::Sense::click())
    }
}

fn draw_details(ui: &mut egui::Ui, entry: &LibEntry) -> Asked {
    ui.add_space(6.0);
    draw_picture(ui, entry.texture.as_ref());
    ui.add_space(6.0);
    ui.add(egui::Label::new(RichText::new(&entry.title).strong().size(15.0).color(theme::text(ui))).wrap());
    if entry.layered {
        ui.horizontal(|ui| theme::pill(ui, MARK, theme::EMBER));
    }
    if let Some(address) = &entry.online {
        ui.horizontal(|ui| theme::pill(ui, t!("Online"), theme::FLAME));
        ui.add(egui::Label::new(RichText::new(address).size(11.5).color(theme::MUTED)).wrap());
    }
    match &entry.status {
        WallpaperStatus::Works => {}
        WallpaperStatus::Partial(msgs) => {
            for m in msgs {
                ui.label(RichText::new(format!("• {}", crate::support::said(m))).size(11.5).color(theme::FLAME));
            }
        }
        WallpaperStatus::NotSupported(msg) => {
            ui.label(RichText::new(msg).size(11.5).color(theme::ERROR));
        }
    }
    ui.add_space(4.0);
    let mut asked = Asked::Nothing;
    ui.horizontal(|ui| {
        if ui.add(theme::primary(t!("▶  Apply"))).clicked() {
            asked = Asked::Apply;
        }
        if entry.editable
            && ui.button(t!("Edit")).on_hover_text(t!("Change it in the editor. What was not made there is opened as a copy")).clicked()
        {
            asked = Asked::Edit;
        }
        if entry.is_picture()
            && ui
                .button(t!("Bring to life"))
                .on_hover_text(t!("Add rain, moving clouds or water, or depth to this picture. It is saved as a new wallpaper"))
                .clicked()
        {
            asked = Asked::Alive;
        }
        ui.menu_button("…", |ui| {
            if ui.button(t!("Rename")).clicked() {
                asked = Asked::Rename;
                ui.close_menu();
            }
            let steam = !crate::library::only_in_steam(&entry.path).is_empty();
            if steam && ui.button(t!("Copy from Steam")).on_hover_text(t!("It stays in the library when Steam removes it")).clicked() {
                asked = Asked::Keep;
                ui.close_menu();
            }
            if ui.button(t!("Open folder")).clicked() {
                let _ = std::process::Command::new(if cfg!(windows) { "explorer" } else { "xdg-open" }).arg(&entry.path).spawn();
                ui.close_menu();
            }
        });
    });
    ui.separator();
    asked
}

/// The part of a picture that fills `frame` without stretching it: the middle,
/// with the sides (or top and bottom) cut off.
fn cover_uv(picture: Vec2, frame: Vec2) -> egui::Rect {
    let (pa, fa) = (picture.x / picture.y.max(1.0), frame.x / frame.y.max(1.0));
    if pa > fa {
        let w = fa / pa;
        egui::Rect::from_min_max(egui::pos2((1.0 - w) / 2.0, 0.0), egui::pos2((1.0 + w) / 2.0, 1.0))
    } else {
        let h = pa / fa;
        egui::Rect::from_min_max(egui::pos2(0.0, (1.0 - h) / 2.0), egui::pos2(1.0, (1.0 + h) / 2.0))
    }
}

/// Columns of the tile view and the width of a card, so that `cols` cards and
/// the gaps around them take exactly `avail`.
fn grid_columns(avail: f32, min_card: f32, gap: f32) -> (usize, f32) {
    let cols = (((avail - gap) / (min_card + gap)).floor() as usize).max(1);
    let card = ((avail - gap * (cols as f32 + 1.0)) / cols as f32).floor().max(80.0);
    (cols, card)
}

/// Every word of `search`, in any case, is in the title or the folder name.
fn matches_search(search: &str, title: &str, folder: &str) -> bool {
    let (title, folder) = (title.to_lowercase(), folder.to_lowercase());
    search.to_lowercase().split_whitespace().all(|w| title.contains(w) || folder.contains(w))
}

/// Why a wallpaper is partial, a line a reason, in WallKiln's language.
fn said(msgs: &[String]) -> String {
    msgs.iter().map(|m| crate::support::said(m)).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_the_window_does_not_know_are_new() {
        let [listed, twin, hidden, new] = ["a", "b", "c", "d"].map(std::path::PathBuf::from);
        let known = [&listed, &twin, &hidden].into_iter().collect();
        let found = [&listed, &new, &twin, &hidden].map(Clone::clone);
        assert_eq!(super::unlisted(found.into_iter(), &known), [new]);
    }

    // Uses Unix sockets, symlinks or the zip and unzip programs.
    #[cfg(target_os = "linux")]
    #[test]
    fn autostart_quotes_a_path_with_spaces() {
        let entry = autostart_entry(Path::new("/opt/wallkiln/wallkiln"));
        assert!(entry.contains("Exec=\"/opt/wallkiln/wallkiln\" tray") || entry.contains("\" gui --minimized --restore"), "{entry}");
    }

    #[test]
    fn tiles_never_reach_past_the_window() {
        for avail in [170.0, 400.0, 1280.0, 1897.0, 3800.0] {
            let (cols, card) = super::grid_columns(avail, 165.0, 8.0);
            assert!(cols as f32 * card + (cols as f32 + 1.0) * 8.0 <= avail + 0.01, "{avail}");
        }
    }

    #[test]
    fn a_wallpaper_from_steam_and_from_a_zip_is_listed_once() {
        let copy = |title: &str, kind: &'static str, usable, steam| Copy { title: title.into(), kind, usable, steam };
        let copies = [
            copy("rain", "web", true, false),
            copy("rain", "web", true, true),     // the same page: the library's stays
            copy("beach", "video", true, false), // only the video of the scene below
            copy("beach", "scene", true, true),
            copy("clock", "unknown", false, false), // cannot be shown
            copy("clock", "web", true, true),
            copy("ori", "video", true, true),    // in Steam only
            copy("twice", "video", true, false), // two of the user's own: both stay
            copy("twice", "video", true, false),
        ];
        let mut dropped: Vec<usize> = second_copies(&copies).into_iter().collect();
        dropped.sort();
        assert_eq!(dropped, [1, 2, 4]);
    }

    #[test]
    fn search_needs_every_word_in_any_case() {
        use super::matches_search;
        assert!(matches_search("", "Beach", "beach"));
        assert!(matches_search("aesthetic CITY", "Aesthetic City", "843532366"));
        assert!(matches_search("8435", "Aesthetic City", "843532366"));
        assert!(!matches_search("city night", "Aesthetic City", "843532366"));
        // Titles outside ASCII are matched too, in any case.
        assert!(matches_search("ÉCRAN", "Écran Dock2", "3599498791"));
    }

    #[test]
    fn a_video_with_a_byte_order_mark_is_recognised() {
        let dir = std::env::temp_dir().join(format!("wallkiln-bom-video-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("project.json"), "\u{feff}{\"title\":\"Rain\",\"type\":\"video\",\"file\":\"rain.webm\"}").unwrap();
        std::fs::write(dir.join("rain.webm"), b"v").unwrap();
        assert!(matches!(check_status(&dir), WallpaperStatus::Works));
        assert_eq!(folder_info(&dir), ("Rain".to_string(), "video".to_string()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    // Uses Unix sockets, symlinks or the zip and unzip programs.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_second_window_replaces_a_stale_socket() {
        let socket = std::env::temp_dir().join(format!("wallkiln-test-{}.sock", std::process::id()));
        drop(std::os::unix::net::UnixListener::bind(&socket).unwrap());
        take_socket(&socket);
        assert!(std::os::unix::net::UnixStream::connect(&socket).is_ok());
        let _ = std::fs::remove_file(&socket);
    }
}

/// `name.zip`, or `name-2.zip` and so on when this export or the folder already
/// has that name. The name is kept in `taken`.
fn free_zip_name(name: &str, taken: &mut std::collections::HashSet<String>, folder: &Path) -> String {
    let mut file = format!("{name}.zip");
    let mut n = 1;
    while taken.contains(&file) || folder.join(&file).exists() {
        n += 1;
        file = format!("{name}-{n}.zip");
    }
    taken.insert(file.clone());
    file
}

#[cfg(test)]
mod zip_name_tests {
    use super::free_zip_name;

    #[test]
    fn wallpapers_of_one_name_get_numbered_zips() {
        let dir = std::env::temp_dir().join(format!("wallkiln-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("rain-2.zip"), b"").unwrap();
        let mut taken = Default::default();
        let names: Vec<String> = (0..4).map(|_| free_zip_name("rain", &mut taken, &dir)).collect();
        assert_eq!(names, ["rain.zip", "rain-3.zip", "rain-4.zip", "rain-5.zip"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
