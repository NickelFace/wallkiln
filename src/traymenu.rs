// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! traymenu.rs — what the tray icon offers beside opening, pausing and the next wallpaper: the playlists, the
//! wallpapers applied lately and the sound. The same on Linux and on Windows.

use crate::config::Config;
use std::path::{Path, PathBuf};

/// What the menu shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Menu {
    /// The names of the playlists, the main one (empty) first. Only itself: no choice.
    pub lists: Vec<String>,
    /// The playlist of all screens, if they have the same.
    pub all: Option<String>,
    /// With several screens: the number of each and its playlist.
    pub screens: Vec<(u32, String)>,
    /// The wallpapers applied lately, with their titles.
    pub recent: Vec<(PathBuf, String)>,
    pub sound: bool,
    pub paused: bool,
}

/// The menu as things are now; `screens` are the numbers of the screens.
pub fn read(screens: &[u32]) -> Menu {
    let config = Config::load(&Config::system_path()).unwrap_or_default();
    let recent = crate::playlist::recent().into_iter().map(|p| (p.clone(), crate::gui::title_of(&p))).collect();
    menu(&config, screens, recent)
}

fn menu(config: &Config, screens: &[u32], recent: Vec<(PathBuf, String)>) -> Menu {
    let lists: Vec<String> = std::iter::once(&config.playlist).chain(&config.playlists).map(|l| l.name.clone()).collect();
    let of: Vec<(u32, String)> = screens.iter().map(|n| (*n, config.list_of_screen(*n).to_owned())).collect();
    let all = match of.split_first() {
        Some(((_, first), rest)) => rest.iter().all(|(_, n)| n == first).then(|| first.clone()),
        None => Some(config.active_playlist.clone()),
    };
    Menu { lists, all, screens: if of.len() > 1 { of } else { Vec::new() }, recent, sound: config.sound, paused: config.paused }
}

/// The numbers of the screens, without their parts. Asks the desktop, which takes a moment.
pub fn screens() -> Vec<u32> {
    let mut all: Vec<u32> = crate::plasma::places().iter().map(|s| crate::place::screen(s.index)).collect();
    all.dedup();
    all
}

/// Take a playlist, on all screens or one. Not in the menu's thread: a scene may take a while to render.
pub fn open_list(name: String, screen: Option<u32>) {
    std::thread::spawn(move || {
        if let Err(e) = crate::playlist::open(&name, screen) {
            log::warn!("playlist: {e:#}");
        }
    });
}

/// Show a wallpaper applied before, on all screens.
pub fn apply(wallpaper: &Path) {
    let wallpaper = wallpaper.to_path_buf();
    std::thread::spawn(move || {
        let span = crate::plasma::spanned_now();
        crate::gui::send_socket_cmd("stop");
        let mut command = std::process::Command::new(crate::desktop::executable());
        command.arg("run").arg(&wallpaper).args(span.then_some("--span"));
        match command.status() {
            Ok(status) if status.success() => {}
            Ok(status) => log::warn!("{} could not be shown: {status}", wallpaper.display()),
            Err(e) => log::warn!("starting wallkiln run: {e}"),
        }
    });
}

pub fn switch_sound() {
    if let Err(e) = crate::playlist::set_muted(None) {
        log::warn!("the sound was not changed: {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Playlist;

    #[test]
    fn the_menu_tells_which_playlist_is_where() {
        let mut config = Config::default();
        config.playlists.push(Playlist { name: "Work".into(), ..Playlist::default() });
        config.sound = true;
        let m = menu(&config, &[0], Vec::new());
        assert_eq!((m.lists, m.all, m.screens, m.sound), (vec![String::new(), "Work".into()], Some(String::new()), Vec::new(), true));
        config.screen_playlists.insert("1".into(), "Work".into());
        let m = menu(&config, &[0, 1], Vec::new());
        assert_eq!((m.all, m.screens), (None, vec![(0, String::new()), (1, "Work".into())]));
        config.screen_playlists.insert("0".into(), "Work".into());
        assert_eq!(menu(&config, &[0, 1], Vec::new()).all, Some("Work".into()));
    }
}
