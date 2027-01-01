// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! playlist.rs — wallpapers that take turns, and the commands `pause`,
//! `mute` and `next`.
//!
//! The list and the minutes are in the settings file (`[playlist]`). The tray
//! keeps the time: `watch` runs in it and calls `next` when a wallpaper has
//! stayed long enough. What was shown last and when is in
//! `<data>/wallkiln/playlist.json`, so the turn survives a restart.

use crate::config::Config;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the screens were given last, and when (seconds of the Unix clock).
#[derive(Default, Serialize, Deserialize)]
struct Turn {
    #[serde(default)]
    shown: Vec<PathBuf>,
    #[serde(default)]
    changed: u64,
    /// The part of the day they are for, when the playlist tells day from night.
    #[serde(default)]
    night: Option<bool>,
    /// What was shown last in the other part: its turn goes on there.
    #[serde(default)]
    other: Vec<PathBuf>,
}

impl Turn {
    fn begin(&mut self, night: bool) {
        if self.night == Some(!night) {
            std::mem::swap(&mut self.shown, &mut self.other);
        }
        self.night = Some(night);
    }
}

fn turn_path() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("wallkiln/playlist.json"))
}

fn read_turn() -> Turn {
    turn_path().and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_turn(turn: &Turn) {
    let Some(path) = turn_path() else { return };
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let _ = std::fs::write(path, serde_json::to_string(turn).unwrap_or_default());
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The next `count` wallpapers of `list`, one for each screen.
///
/// In order they follow the one shown last and go round. Shuffled, they are
/// drawn with `seed` from those not shown now, while there are enough.
fn pick(list: &[PathBuf], shown: &[PathBuf], count: usize, shuffle: bool, mut seed: u64) -> Vec<PathBuf> {
    if list.is_empty() {
        return Vec::new();
    }
    if !shuffle {
        let after = shown.last().and_then(|last| list.iter().position(|p| p == last)).map_or(0, |i| i + 1);
        return (0..count).map(|i| list[(after + i) % list.len()].clone()).collect();
    }
    let mut fresh: Vec<&PathBuf> = list.iter().filter(|p| !shown.contains(p)).collect();
    let mut picked = Vec::new();
    for _ in 0..count {
        if fresh.is_empty() {
            fresh = list.iter().filter(|p| !picked.contains(*p)).collect();
        }
        if fresh.is_empty() {
            fresh = list.iter().collect();
        }
        // SplitMix64: enough for the order of wallpapers.
        seed = seed.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        picked.push(fresh.swap_remove((z % fresh.len() as u64) as usize).clone());
    }
    picked
}

/// Put the wallpaper in the playlist, or in the one for the night, or take it out. Says whether it is in now.
pub fn toggle(wallpaper: &Path, night: bool) -> Result<bool> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    let list = if night { &mut config.playlist.night } else { &mut config.playlist.wallpapers };
    let was = list.len();
    list.retain(|p| p != wallpaper);
    let added = list.len() == was;
    if added {
        list.push(wallpaper.to_path_buf());
    }
    config.save(&path)?;
    Ok(added)
}

/// Show the next wallpapers of the playlist: on one screen, or a different one
/// on every screen. Returns what was shown.
pub fn next(screen: Option<u32>) -> Result<Vec<PathBuf>> {
    let config = Config::load(&Config::system_path())?;
    let night = config.playlist.at_night();
    let list = config.playlist.of(night);
    anyhow::ensure!(!list.is_empty(), "the playlist is empty: add wallpapers to it in the window (right click, Add to playlist)");
    // One wallpaper over all screens is followed by one over all of them.
    let span = screen.is_none() && crate::plasma::spanned_now();
    let screens: Vec<Option<u32>> = match screen {
        None if span => vec![None],
        // Every part of a divided screen has its turn.
        Some(n) => {
            let parts: Vec<Option<u32>> =
                crate::plasma::places().iter().map(|s| s.index).filter(|p| crate::place::screen(*p) == n).map(Some).collect();
            if parts.is_empty() {
                vec![Some(n)]
            } else {
                parts
            }
        }
        None => {
            let all = crate::plasma::places();
            if all.len() > 1 {
                all.iter().map(|s| Some(s.index)).collect()
            } else {
                vec![None]
            }
        }
    };
    let mut turn = read_turn();
    turn.begin(night);
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let picked = pick(&list, &turn.shown, screens.len(), config.playlist.shuffle, seed);
    // Written first: a wallpaper that fails is not tried again every minute.
    turn.changed = now();
    turn.shown.clone_from(&picked);
    write_turn(&turn);
    // One wallpaper process at a time, as in the window.
    crate::gui::send_socket_cmd("stop");
    for (wallpaper, screen) in picked.iter().zip(&screens) {
        let mut command = std::process::Command::new(crate::desktop::executable());
        command.arg("run").arg(wallpaper).args(screen.map(crate::place::arguments).unwrap_or_default()).args(span.then_some("--span"));
        let status = command.status().context("starting wallkiln run")?;
        anyhow::ensure!(status.success(), "{} could not be shown", wallpaper.display());
    }
    Ok(picked)
}

/// Pause the wallpapers or let them play; `None` changes it over. Says whether
/// they are paused now.
pub fn set_paused(paused: Option<bool>) -> Result<bool> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    config.paused = paused.unwrap_or(!config.paused);
    config.save(&path)?;
    // A program of the rules may still ask for the pause.
    crate::plasma::set_paused(config.paused || crate::programs::pausing().is_some())?;
    Ok(config.paused)
}

/// Whether the user paused the wallpapers.
pub fn paused() -> bool {
    Config::load(&Config::system_path()).is_ok_and(|c| c.paused)
}

/// Turn the sound of wallpapers off or on; `None` changes it over. Says
/// whether they are silent now.
pub fn set_muted(muted: Option<bool>) -> Result<bool> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    config.sound = !muted.unwrap_or(config.sound);
    config.save(&path)?;
    crate::plasma::set_sound(config.sound, &config.sound_output)?;
    Ok(!config.sound)
}

/// Turn the sound of one of the screens `all` on or off; the others stay as they are.
pub fn switch_sound_of(screen: u32, all: &[u32]) -> Result<()> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    (config.sound, config.muted_screens) = switched(config.sound, &config.muted_screens, screen, all);
    config.save(&path)?;
    crate::plasma::set_sound(config.sound, &config.sound_output)
}

/// Show the wallpaper of a screen as in a mirror, or as it is again.
pub fn turn_around(screen: u32) -> Result<()> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    let was = config.flipped_screens.len();
    config.flipped_screens.retain(|n| *n != screen);
    if config.flipped_screens.len() == was {
        config.flipped_screens.push(screen);
    }
    config.save(&path)?;
    crate::plasma::set_looks()
}

/// The parts of divided screens that were silent or mirrored in `before` and are there again (`places`) are so again.
pub fn keep_looks(before: &Config, places: &[u32]) -> Result<()> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    let add = |now: &mut Vec<u32>, before: &[u32]| {
        let back = |p: &&u32| crate::place::part(**p).is_some() && places.contains(p) && !now.contains(p);
        let back: Vec<u32> = before.iter().filter(back).copied().collect();
        now.extend(back);
    };
    add(&mut config.muted_screens, &before.muted_screens);
    add(&mut config.flipped_screens, &before.flipped_screens);
    config.save(&path)?;
    crate::plasma::set_sound(config.sound, &config.sound_output)?;
    crate::plasma::set_looks()
}

/// Whether sound is on after the switch, and which screens stay silent.
fn switched(sound: bool, muted: &[u32], screen: u32, all: &[u32]) -> (bool, Vec<u32>) {
    let silent = |n: &u32| if *n == screen { sound && !muted.contains(n) } else { !sound || muted.contains(n) };
    let muted: Vec<u32> = all.iter().copied().filter(silent).collect();
    // With all of them silent sound is off, and comes back everywhere.
    if muted.len() == all.len() {
        (false, Vec::new())
    } else {
        (true, muted)
    }
}

/// In the tray: change the wallpaper when its minutes are over. Paused
/// wallpapers stay, and so does the time they were shown.
pub fn watch() {
    loop {
        std::thread::sleep(Duration::from_secs(15));
        let Ok(config) = Config::load(&Config::system_path()) else { continue };
        let playlist = &config.playlist;
        let part = playlist.daynight.is_night();
        let nothing = playlist.wallpapers.is_empty() && playlist.night.is_empty();
        if playlist.minutes == 0 && part.is_none() || config.paused || nothing || crate::programs::holding().is_some() {
            continue;
        }
        let mut turn = read_turn();
        // The day or the night begins: its wallpapers come at once, unless both parts have the same.
        if part.is_some() && part != turn.night && playlist.of(true) != playlist.of(false) {
            log::info!("playlist: the {} begins", if part == Some(true) { "night" } else { "day" });
            show_next();
            continue;
        }
        if playlist.minutes == 0 {
            continue;
        }
        if turn.changed == 0 || turn.changed > now() {
            // Turned on just now: the first change comes after the minutes.
            turn.changed = now();
            write_turn(&turn);
            continue;
        }
        if now() - turn.changed >= u64::from(playlist.minutes) * 60 {
            show_next();
        }
    }
}

fn show_next() {
    match next(None) {
        Ok(shown) => log::info!("playlist: {}", shown.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")),
        Err(e) => log::warn!("playlist: {e:#}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn wallpapers_follow_in_order_and_go_round() {
        let list = paths(&["a", "b", "c"]);
        assert_eq!(pick(&list, &[], 1, false, 0), paths(&["a"]));
        assert_eq!(pick(&list, &paths(&["a"]), 1, false, 0), paths(&["b"]));
        assert_eq!(pick(&list, &paths(&["c"]), 1, false, 0), paths(&["a"]));
        // One taken out of the list meanwhile: the turn starts again.
        assert_eq!(pick(&list, &paths(&["gone"]), 1, false, 0), paths(&["a"]));
    }

    #[test]
    fn every_screen_gets_the_following_wallpaper() {
        let list = paths(&["a", "b", "c"]);
        assert_eq!(pick(&list, &[], 2, false, 0), paths(&["a", "b"]));
        assert_eq!(pick(&list, &paths(&["a", "b"]), 2, false, 0), paths(&["c", "a"]));
        // Fewer wallpapers than screens: they repeat.
        assert_eq!(pick(&paths(&["a"]), &[], 2, false, 0), paths(&["a", "a"]));
    }

    #[test]
    fn each_screen_has_its_own_sound() {
        assert_eq!(super::switched(false, &[], 1, &[0, 1]), (true, vec![0]));
        assert_eq!(super::switched(true, &[0], 0, &[0, 1]), (true, vec![]));
        assert_eq!(super::switched(true, &[], 0, &[0, 1]), (true, vec![0]));
        assert_eq!(super::switched(true, &[0], 1, &[0, 1]), (false, vec![]));
    }

    #[test]
    fn a_shuffled_turn_is_never_what_is_shown_now() {
        let list = paths(&["a", "b", "c", "d"]);
        for seed in 0..200 {
            let shown = paths(&["b", "c"]);
            let picked = pick(&list, &shown, 2, true, seed);
            assert_eq!(picked.len(), 2);
            assert_ne!(picked[0], picked[1]);
            assert!(picked.iter().all(|p| !shown.contains(p)), "{picked:?}");
        }
        // Nothing else to show: the one wallpaper stays.
        assert_eq!(pick(&paths(&["a"]), &paths(&["a"]), 1, true, 7), paths(&["a"]));
        assert!(pick(&[], &[], 2, true, 7).is_empty());
    }

    #[test]
    fn day_and_night_keep_their_turns() {
        let mut turn = Turn { shown: paths(&["day 2"]), ..Turn::default() };
        turn.begin(false);
        assert_eq!(turn.shown, paths(&["day 2"]));
        turn.begin(true);
        assert!(turn.shown.is_empty());
        turn.shown = paths(&["night 1"]);
        turn.begin(true);
        assert_eq!(turn.shown, paths(&["night 1"]));
        turn.begin(false);
        assert_eq!((turn.shown, turn.other), (paths(&["day 2"]), paths(&["night 1"])));
    }

    #[test]
    fn a_part_without_wallpapers_takes_the_other_ones() {
        let here = vec![std::env::temp_dir()];
        let mut list = crate::config::Playlist { wallpapers: here.clone(), night: paths(&["/not/there"]), ..Default::default() };
        // Nobody asked for a night: an old list stays one list.
        assert!(!list.at_night() && list.of(false) == here && list.of(true).is_empty());
        list.daynight.by = crate::daynight::By::Clock;
        assert_eq!(list.of(true), here);
    }

    #[test]
    fn an_old_settings_file_has_no_playlist_and_is_not_paused() {
        let config: Config = toml::from_str("sound = true\n").unwrap();
        assert!(!config.paused && config.playlist.minutes == 0 && config.playlist.wallpapers.is_empty());
        let mut config = config;
        config.playlist.minutes = 30;
        config.playlist.wallpapers = paths(&["/library/a"]);
        let again: Config = toml::from_str(&toml::to_string_pretty(&config).unwrap()).unwrap();
        assert_eq!(again.playlist.minutes, 30);
        assert_eq!(again.playlist.wallpapers, paths(&["/library/a"]));
        config.playlist.night = paths(&["/library/b"]);
        config.playlist.daynight.place = Some([-33.9, 151.2]);
        let again: Config = toml::from_str(&toml::to_string_pretty(&config).unwrap()).unwrap();
        assert_eq!((again.playlist.night, again.playlist.daynight), (config.playlist.night, config.playlist.daynight));
    }
}
