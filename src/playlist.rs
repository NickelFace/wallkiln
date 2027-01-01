// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! playlist.rs — wallpapers that take turns, and the commands `pause`,
//! `mute` and `next`.
//!
//! The lists are in the settings file: `[playlist]`, further named ones in
//! `[[playlists]]`, which of them each screen takes, and `[[schedule]]` for
//! hours of the week. The tray keeps the time: `watch` runs in it and changes
//! the wallpaper when it has stayed long enough. What was shown last and when
//! is in `<data>/wallkiln/playlist.json`, so the turns survive a restart.
//! The wallpapers applied lately are in `<data>/wallkiln/recent.json`.

use crate::config::{Config, Playlist, Slot};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Set for the `wallkiln run` a playlist starts: the values it keeps for a wallpaper stay for that one only.
pub const FROM_PLAYLIST: &str = "WALLKILN_FROM_PLAYLIST";
/// The turn of the wallpaper of the schedule, which is in no list.
const SCHEDULED: &str = "@schedule";
const RECENT: usize = 8;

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

/// The turns of all lists: `main` that of `[playlist]`, as the file had it before there were others.
#[derive(Default, Serialize, Deserialize)]
struct State {
    #[serde(flatten)]
    main: Turn,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    lists: BTreeMap<String, Turn>,
    /// The part of the schedule that runs, as its settings, on the screens `at` does not name.
    #[serde(default)]
    slot: Option<String>,
    /// The part the user left by opening a playlist, on the screens `left` does not name.
    #[serde(default)]
    over: Option<String>,
    /// The same by screen number; an empty text: none there.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    at: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    left: BTreeMap<String, String>,
}

impl State {
    fn rename(&mut self, old: &str, new: &str) {
        if let Some(turn) = self.lists.remove(old) {
            self.lists.insert(new.to_owned(), turn);
        }
        let all = [&mut self.slot, &mut self.over].into_iter().flatten();
        for slot in all.chain(self.at.values_mut()).chain(self.left.values_mut()) {
            *slot = renamed_slot(slot, old, new);
        }
    }

    /// The part of the schedule noted for a screen; empty: none.
    fn slot_of(&self, screen: u32) -> &str {
        self.at.get(&screen.to_string()).or(self.slot.as_ref()).map_or("", String::as_str)
    }

    /// The part the user left on a screen; empty: none.
    fn over_of(&self, screen: u32) -> &str {
        self.left.get(&screen.to_string()).or(self.over.as_ref()).map_or("", String::as_str)
    }

    /// Note what the schedule says for each of `screens`. With `leaving`, the user left that part there.
    fn note(&mut self, config: &Config, screens: &[u32], now: (u32, u32), leaving: bool) {
        for &n in screens {
            let key = running(config, n, now).map(|(_, key)| key).unwrap_or_default();
            self.left.insert(n.to_string(), if leaving { key.clone() } else { String::new() });
            self.at.insert(n.to_string(), key);
        }
    }

    /// Whether no part of the schedule is noted anywhere.
    fn no_slot(&self) -> bool {
        self.slot.is_none() && self.at.values().all(String::is_empty)
    }

    fn turn(&mut self, key: &str) -> &mut Turn {
        if key.is_empty() {
            &mut self.main
        } else {
            self.lists.entry(key.to_owned()).or_default()
        }
    }
}

fn data_file(name: &str) -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("wallkiln").join(name))
}

fn read_json<T: Default + serde::de::DeserializeOwned>(name: &str) -> T {
    data_file(name).and_then(|p| std::fs::read_to_string(p).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_json<T: Serialize>(name: &str, value: &T) {
    let Some(path) = data_file(name) else { return };
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(Path::new(".")));
    let _ = std::fs::write(path, serde_json::to_string(value).unwrap_or_default());
}

fn read_state() -> State {
    read_json("playlist.json")
}

fn write_state(state: &State) {
    write_json("playlist.json", state);
}

/// The wallpapers applied lately that are still there, the last one first.
pub fn recent() -> Vec<PathBuf> {
    read_json::<Vec<PathBuf>>("recent.json").into_iter().filter(|p| p.exists()).collect()
}

/// Note a wallpaper that was applied.
pub fn remember(wallpaper: &Path) {
    let wallpaper = wallpaper.canonicalize().unwrap_or_else(|_| wallpaper.to_path_buf());
    let mut list: Vec<PathBuf> = read_json("recent.json");
    list.retain(|p| *p != wallpaper);
    list.insert(0, wallpaper);
    list.truncate(RECENT);
    write_json("recent.json", &list);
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

/// The screens that take turns from one list.
#[derive(Debug, Clone)]
struct Group {
    /// The name of the list, under which its turn is kept.
    key: String,
    list: Playlist,
    screens: Vec<Option<u32>>,
}

/// Which screens (`places`: the screens and parts of divided ones) take what, `slot` saying which part of the
/// schedule is in force on a screen.
fn groups<'a>(config: &Config, places: &[u32], slot: impl Fn(u32) -> Option<&'a Slot>) -> Vec<Group> {
    // One screen is shown to without naming it.
    let all: Vec<Option<u32>> = if places.len() > 1 { places.iter().map(|p| Some(*p)).collect() } else { vec![None] };
    let mut out: Vec<Group> = Vec::new();
    for screen in all {
        let number = crate::place::screen(screen.or(places.first().copied()).unwrap_or(0));
        let (key, list) = match slot(number) {
            Some(Slot { wallpaper: Some(wallpaper), screen: own, .. }) => {
                let key = own.map_or_else(|| SCHEDULED.to_owned(), |n| format!("{SCHEDULED}{n}"));
                (key, Playlist { wallpapers: vec![wallpaper.clone()], ..Playlist::default() })
            }
            Some(slot) => (slot.playlist.clone(), config.list(&slot.playlist).cloned().unwrap_or_default()),
            None => {
                let name = config.list_of_screen(number).to_owned();
                let list = config.list(&name).cloned().unwrap_or_default();
                (name, list)
            }
        };
        match out.iter_mut().find(|g| g.key == key) {
            Some(group) => group.screens.push(screen),
            None => out.push(Group { key, list, screens: vec![screen] }),
        }
    }
    out
}

/// Of `groups`, that of the screen `screen`, with its parts only.
fn of_screen(groups: Vec<Group>, places: &[u32], screen: u32) -> Group {
    let mut parts: Vec<Option<u32>> = places.iter().filter(|p| crate::place::screen(**p) == screen).map(|p| Some(*p)).collect();
    if parts.is_empty() {
        parts.push(Some(screen));
    }
    let has = |g: &Group| g.screens.iter().any(|s| s.is_none_or(|s| crate::place::screen(s) == screen));
    let mut group = groups.iter().find(|g| has(g)).or(groups.first()).cloned().expect("there is always a group");
    group.screens = parts;
    group
}

fn places() -> Vec<u32> {
    crate::plasma::places().iter().map(|s| s.index).collect()
}

/// Whether the part of the schedule holds now: `weekday` from Monday (0), `minute` of the day.
fn holds(slot: &Slot, weekday: u32, minute: u32) -> bool {
    const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let on = |day: u32| slot.days.is_empty() || slot.days.iter().any(|d| d.eq_ignore_ascii_case(DAYS[day as usize % 7]));
    if slot.from == slot.to {
        on(weekday)
    } else if slot.from < slot.to {
        on(weekday) && (slot.from..slot.to).contains(&minute)
    } else {
        // Over midnight: the night belongs to the day it began on.
        on(weekday) && minute >= slot.from || on(weekday + 6) && minute < slot.to
    }
}

/// The weekday from Monday (0) and the minute of the day, here and now.
fn clock_now() -> (u32, u32) {
    let local = now() as i64 + crate::journal::offset_seconds();
    // 1 January 1970 was a Thursday.
    ((local.div_euclid(86_400) + 3).rem_euclid(7) as u32, (local.rem_euclid(86_400) / 60) as u32)
}

/// The part of the schedule that holds on `screen`, and what tells it from the others.
fn running(config: &Config, screen: u32, (weekday, minute): (u32, u32)) -> Option<(&Slot, String)> {
    let here = |s: &&Slot| s.screen.is_none_or(|n| n == screen) && holds(s, weekday, minute);
    let slot = config.schedule.iter().find(here)?;
    Some((slot, serde_json::to_string(slot).unwrap_or_default()))
}

/// The part of the schedule to obey on a screen: none when the user left it there.
fn obeyed<'a>(config: &'a Config, state: &State, screen: u32) -> Option<&'a Slot> {
    running(config, screen, clock_now()).filter(|(_, key)| state.over_of(screen) != key).map(|(slot, _)| slot)
}

/// The numbers of the screens of `places`, without their parts.
fn numbers(places: &[u32]) -> Vec<u32> {
    let mut all: Vec<u32> = places.iter().map(|p| crate::place::screen(*p)).collect();
    all.sort_unstable();
    all.dedup();
    if all.is_empty() {
        all.push(0);
    }
    all
}

/// The wallpapers for a turn. `starting`: the list was just opened, so it begins as it wants to.
fn choose(list: &Playlist, wallpapers: &[PathBuf], shown: &[PathBuf], count: usize, starting: bool, seed: u64) -> Vec<PathBuf> {
    let Some((first, rest)) = wallpapers.split_first() else { return Vec::new() };
    let after_first = |others: &[PathBuf], shown: &[PathBuf]| {
        let mut picked = vec![first.clone()];
        picked.extend(pick(others, shown, count.saturating_sub(1), list.shuffle, seed));
        picked
    };
    if list.intro && !rest.is_empty() {
        if starting {
            after_first(rest, &[])
        } else {
            pick(rest, shown, count, list.shuffle, seed)
        }
    } else if starting && list.from_first {
        if list.shuffle {
            after_first(wallpapers, std::slice::from_ref(first))
        } else {
            pick(wallpapers, &[], count, false, seed)
        }
    } else {
        pick(wallpapers, shown, count, list.shuffle, seed)
    }
}

/// Give the screens of `group` their next wallpapers.
fn show(group: &Group, starting: bool, span: bool) -> Result<Vec<PathBuf>> {
    let night = group.list.at_night();
    let wallpapers = group.list.of(night);
    if wallpapers.is_empty() {
        return Ok(Vec::new());
    }
    let screens: &[Option<u32>] = if span { &[None] } else { &group.screens };
    let mut state = read_state();
    let turn = state.turn(&group.key);
    turn.begin(night);
    let seed = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
    let picked = choose(&group.list, &wallpapers, &turn.shown, screens.len(), starting, seed);
    // Written first: a wallpaper that fails is not tried again every minute.
    turn.changed = now();
    turn.shown.clone_from(&picked);
    write_state(&state);
    // One wallpaper process at a time, as in the window.
    crate::gui::send_socket_cmd("stop");
    for (wallpaper, screen) in picked.iter().zip(screens) {
        let preset = group.list.items.get(wallpaper.to_string_lossy().as_ref()).map(|i| &i.preset).filter(|p| !p.is_empty());
        crate::we::set_playlist_values(wallpaper, preset);
        let mut command = std::process::Command::new(crate::desktop::executable());
        command.arg("run").arg(wallpaper).args(screen.map(crate::place::arguments).unwrap_or_default()).args(span.then_some("--span"));
        let status = command.env(FROM_PLAYLIST, "1").status().context("starting wallkiln run")?;
        anyhow::ensure!(status.success(), "{} could not be shown", wallpaper.display());
    }
    // A video is timed from when it plays, not from when its scene began to render.
    let mut state = read_state();
    state.turn(&group.key).changed = now();
    write_state(&state);
    Ok(picked)
}

/// Show the next wallpapers of the playlists: on one screen, or a different one
/// on every screen. Returns what was shown.
pub fn next(screen: Option<u32>) -> Result<Vec<PathBuf>> {
    let config = Config::load(&Config::system_path())?;
    let places = places();
    let state = read_state();
    let mut all = groups(&config, &places, |n| obeyed(&config, &state, n));
    // One wallpaper over all screens is followed by one over all of them.
    let span = screen.is_none() && all.len() == 1 && crate::plasma::spanned_now();
    if let Some(n) = screen {
        all = vec![of_screen(all, &places, n)];
    }
    let empty = all.iter().all(|g| g.list.of(g.list.at_night()).is_empty());
    anyhow::ensure!(!empty, "the playlist is empty: add wallpapers to it in the window (right click, Add to playlist)");
    let mut shown = Vec::new();
    for group in &all {
        shown.extend(show(group, false, span)?);
    }
    Ok(shown)
}

/// The name of a playlist as people see it.
pub fn label(name: &str) -> String {
    if name.is_empty() {
        t!("Main playlist").to_owned()
    } else {
        name.to_owned()
    }
}

/// The name in the settings of what the user typed.
fn found<'a>(config: &'a Config, asked: &str) -> Option<&'a str> {
    let named = config.playlists.iter().map(|l| l.name.as_str()).find(|n| *n == asked);
    let main = ["", "default", "main"].contains(&asked) || asked == t!("Main playlist");
    named.or_else(|| main.then_some(""))
}

/// Take the playlist `asked` on every screen, or on one, and show it at once.
pub fn open(asked: &str, screen: Option<u32>) -> Result<Vec<PathBuf>> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    let name = found(&config, asked).with_context(|| format!("there is no playlist named {asked}"))?.to_owned();
    let list = config.list(&name).context("no such playlist")?;
    anyhow::ensure!(!list.of(list.at_night()).is_empty(), "the playlist {} is empty", label(&name));
    match screen {
        None => {
            config.active_playlist.clone_from(&name);
            config.screen_playlists.clear();
        }
        Some(n) => {
            config.screen_playlists.insert(n.to_string(), name.clone());
        }
    }
    config.save(&path)?;
    // What the user asks for goes before the schedule, until its next part.
    let places = places();
    let mut state = read_state();
    let on = screen.map_or_else(|| numbers(&places), |n| vec![n]);
    state.note(&config, &on, clock_now(), true);
    write_state(&state);
    let mut all = groups(&config, &places, |_| None);
    let span = screen.is_none() && all.len() == 1 && crate::plasma::spanned_now();
    if let Some(n) = screen {
        all = vec![of_screen(all, &places, n)];
    }
    let mut shown = Vec::new();
    for group in &all {
        shown.extend(show(group, true, span)?);
    }
    Ok(shown)
}

/// Give a playlist another name. All that names it follows: the screens, the schedule, the rules for programs,
/// the shortcuts, its turn and what a rule that holds now has to bring back.
pub fn rename(old: &str, new: &str) -> Result<()> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    let chosen = config.hotkeys.iter().any(|k| k.action == "playlist" && k.target == old && !k.keys.is_empty());
    anyhow::ensure!(config.rename_list(old, new), "the playlist {old} cannot be called {new}");
    // Keys chosen in System Settings are kept there by the name: they are moved first, before the tray sees it.
    if !chosen {
        crate::hotkeys::renamed_playlist(old, new);
    }
    config.save(&path)?;
    let mut state = read_state();
    state.rename(old, new);
    write_state(&state);
    crate::programs::renamed_playlist(old, new)
}

/// A part of the schedule as `State` keeps it, with the playlist under its new name.
pub(crate) fn renamed_slot(text: &str, old: &str, new: &str) -> String {
    match serde_json::from_str::<Slot>(text) {
        Ok(mut slot) if slot.wallpaper.is_none() && slot.playlist == old => {
            slot.playlist = new.to_owned();
            serde_json::to_string(&slot).unwrap_or_default()
        }
        _ => text.to_owned(),
    }
}

/// Put the wallpaper in the named playlist, or take it out. Says whether it is in now.
pub fn toggle_in(name: &str, wallpaper: &Path) -> Result<bool> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    let list = config.list_mut(name).context("no such playlist")?;
    let was = list.wallpapers.len();
    list.wallpapers.retain(|p| p != wallpaper);
    let added = list.wallpapers.len() == was;
    if added {
        list.wallpapers.push(wallpaper.to_path_buf());
    }
    config.save(&path)?;
    Ok(added)
}

/// Pause the wallpapers or let them play; `None` changes it over. Says whether
/// they are paused now.
pub fn set_paused(paused: Option<bool>) -> Result<bool> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    config.paused = paused.unwrap_or(!config.paused);
    config.save(&path)?;
    crate::plasma::set_paused(config.paused)?;
    Ok(config.paused)
}

/// Whether the user paused the wallpapers.
pub fn paused() -> bool {
    Config::load(&Config::system_path()).is_ok_and(|c| c.paused)
}

/// Which playlists the screens take, and whether the user's choice goes before the schedule: kept by a rule
/// for a program that opens another.
pub fn kept() -> Result<serde_json::Value> {
    let config = Config::load(&Config::system_path())?;
    let state = read_state();
    Ok(serde_json::json!({
        "active": config.active_playlist, "screens": config.screen_playlists, "over": state.over, "left": state.left,
    }))
}

/// Take back what [`kept`] said.
pub fn put_back(kept: &serde_json::Value) -> Result<()> {
    let path = Config::system_path();
    let mut config = Config::load(&path)?;
    config.active_playlist = serde_json::from_value(kept["active"].clone())?;
    config.screen_playlists = serde_json::from_value(kept["screens"].clone())?;
    config.save(&path)?;
    let mut state = read_state();
    state.over = serde_json::from_value(kept["over"].clone()).unwrap_or_default();
    state.left = serde_json::from_value(kept["left"].clone()).unwrap_or_default();
    write_state(&state);
    Ok(())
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

/// The video a wallpaper is, if it is one.
fn video_of(wallpaper: &Path) -> Option<PathBuf> {
    if wallpaper.is_file() {
        return Some(wallpaper.to_path_buf());
    }
    let (folder, _) = crate::library::resolve_preset(wallpaper);
    let project = crate::library::read_project(&folder).ok()?;
    if crate::library::project_kind(&project) != "video" {
        return None;
    }
    crate::library::inside(&folder, project["file"].as_str()?)
}

/// The seconds in what FFmpeg says of a file: `Duration: 00:01:02.50, …`.
fn duration_in(said: &str) -> Option<f64> {
    let text = said.split_once("Duration: ")?.1.split(',').next()?;
    let mut parts = text.split(':').map(|p| p.trim().parse::<f64>().ok());
    let seconds = parts.next()?? * 3600.0 + parts.next()?? * 60.0 + parts.next()??;
    (seconds > 0.0).then_some(seconds)
}

/// How long the video of a wallpaper is.
fn video_seconds(wallpaper: &Path) -> Option<f64> {
    let video = video_of(wallpaper)?;
    let said = crate::desktop::tool("ffmpeg").args(["-hide_banner", "-nostdin", "-i"]).arg(&video).output();
    let said = String::from_utf8_lossy(&said.map_err(|e| log::warn!("the length of {}: {e}", video.display())).ok()?.stderr).into_owned();
    duration_in(&said)
}

/// How long it plays once at the speed the user gave it; not a change every second for a tiny loop.
fn play_seconds(wallpaper: &Path, length: f64) -> u64 {
    ((length / crate::showing::Showing::of(wallpaper).rate).round() as u64).max(5)
}

/// How many seconds the wallpapers `shown` stay; `None`: until asked to change.
fn stays(list: &Playlist, shown: &[PathBuf], mut length: impl FnMut(&Path) -> Option<u64>) -> Option<u64> {
    let own = |p: &PathBuf| list.items.get(p.to_string_lossy().as_ref()).map(|i| i.minutes).filter(|m| *m > 0);
    let usual = Some(u64::from(list.minutes) * 60).filter(|s| *s > 0);
    let each = shown.iter().filter_map(|p| match own(p) {
        Some(minutes) => Some(u64::from(minutes) * 60),
        None if list.video_end => length(p).or(usual),
        None => usual,
    });
    // Screens on one list change together: when the first wallpaper is over, but no video is cut off.
    if list.video_end {
        each.max().or(usual)
    } else {
        each.min().or(usual)
    }
}

/// Show what the screens `only` take now, beginning the lists that `begin` names.
fn show_all(config: &Config, places: &[u32], only: &[u32], begin: impl Fn(&Playlist) -> Option<bool>) {
    let state = read_state();
    for mut group in groups(config, places, |n| obeyed(config, &state, n)) {
        let first = places.first().copied().unwrap_or(0);
        group.screens.retain(|s| only.contains(&crate::place::screen(s.unwrap_or(first))));
        if group.screens.is_empty() {
            continue;
        }
        let Some(starting) = begin(&group.list) else { continue };
        told(show(&group, starting, false));
    }
}

/// Into the journal.
fn told(shown: Result<Vec<PathBuf>>) {
    match shown {
        Ok(shown) if shown.is_empty() => {}
        Ok(shown) => log::info!("playlist: {}", shown.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")),
        Err(e) => log::warn!("playlist: {e:#}"),
    }
}

/// One look at the clock, with the screens as they are. Returns how long until the next one.
fn tick(config: &Config, places: &[u32], lengths: &mut HashMap<PathBuf, Option<f64>>) -> Duration {
    let mut wait = Duration::from_secs(15);
    let mut state = read_state();
    let time = clock_now();
    let turned: Vec<u32> = numbers(places)
        .into_iter()
        .filter(|&n| state.slot_of(n) != running(config, n, time).map(|(_, key)| key).unwrap_or_default())
        .collect();
    if !turned.is_empty() {
        // A part of the schedule begins or ends there.
        state.note(config, &turned, time, false);
        write_state(&state);
        show_all(config, places, &turned, |list| Some(list.from_first || list.intro));
        return wait;
    }
    for group in groups(config, places, |n| obeyed(config, &state, n)) {
        let list = &group.list;
        if list.of(list.at_night()).is_empty() {
            continue;
        }
        // A list opened meanwhile may have a short video: look again soon.
        if list.video_end {
            wait = wait.min(Duration::from_secs(5));
        }
        let part = list.daynight.is_night();
        let mut state = read_state();
        let turn = state.turn(&group.key);
        // The day or the night begins: its wallpapers come at once, unless both parts have the same.
        let begins = part.is_some() && part != turn.night && list.of(true) != list.of(false);
        if !begins {
            let length = |p: &Path| {
                let length = *lengths.entry(p.to_path_buf()).or_insert_with(|| video_seconds(p));
                length.map(|l| play_seconds(p, l))
            };
            let Some(stays) = stays(list, &turn.shown, length) else { continue };
            if turn.changed == 0 || turn.changed > now() {
                // Turned on just now: the first change comes after its time.
                turn.changed = now();
                write_state(&state);
                continue;
            }
            let had = now() - turn.changed;
            if had < stays {
                wait = wait.min(Duration::from_secs(stays - had));
                continue;
            }
        }
        told(show(&group, false, group.screens.len() > 1 && crate::plasma::spanned_now()));
        wait = Duration::from_secs(1);
    }
    wait
}

/// A video does not go on while paused, so its time stands still too.
fn hold(config: &Config, places: &[u32], passed: u64) {
    let mut state = read_state();
    let all = groups(config, places, |n| obeyed(config, &state, n));
    let keys: Vec<String> = all.into_iter().filter(|g| g.list.video_end).map(|g| g.key).collect();
    if keys.is_empty() {
        return;
    }
    for key in keys {
        let turn = state.turn(&key);
        if turn.changed > 0 {
            turn.changed = (turn.changed + passed).min(now());
        }
    }
    write_state(&state);
}

/// In the tray: change the wallpaper when its time is over, and at the hours of
/// the schedule. Paused wallpapers stay, and so does the time they were shown.
/// `login`: this tray is the first since the user logged in.
pub fn watch(login: bool) {
    let mut lengths = HashMap::new();
    if login {
        // The desktop and, on Windows, the host of the wallpapers come up first.
        std::thread::sleep(Duration::from_secs(5));
        if let Ok(config) = Config::load(&Config::system_path()) {
            // What was chosen over the schedule before does not last over a login.
            let mut state = read_state();
            state.over = None;
            state.left.clear();
            write_state(&state);
            let wants = |list: &Playlist| list.at_login || list.intro || list.from_first;
            let places = places();
            show_all(&config, &places, &numbers(&places), |list| wants(list).then_some(true));
        }
    }
    let mut wait = Duration::from_secs(5);
    let mut last = Instant::now();
    // The desktop is asked for its screens at most twice a minute.
    let mut screens: Option<(Instant, Vec<u32>)> = None;
    loop {
        std::thread::sleep(wait);
        let passed = last.elapsed().as_secs_f64().round() as u64;
        last = Instant::now();
        wait = Duration::from_secs(15);
        let Ok(config) = Config::load(&Config::system_path()) else { continue };
        let lists = std::iter::once(&config.playlist).chain(&config.playlists);
        let nothing = config.schedule.is_empty() && lists.clone().all(|l| l.wallpapers.is_empty() && l.night.is_empty());
        // A part of the schedule that was taken away is still noted as ended.
        if nothing && read_state().no_slot() {
            continue;
        }
        if screens.as_ref().is_none_or(|(asked, _)| asked.elapsed() > Duration::from_secs(30)) {
            screens = Some((Instant::now(), places()));
        }
        let places = screens.as_ref().map(|(_, s)| s.as_slice()).unwrap_or_default();
        if config.paused || crate::programs::holds_playlists() {
            if lists.clone().any(|l| l.video_end) {
                hold(&config, places, passed);
            }
            continue;
        }
        wait = tick(&config, places, &mut lengths);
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

    fn of(names: &[&str]) -> Playlist {
        Playlist { wallpapers: paths(names), ..Playlist::default() }
    }

    #[test]
    fn a_playlist_begins_as_it_wants_to() {
        let mut list = of(&["intro", "a", "b"]);
        let all = list.wallpapers.clone();
        assert_eq!(choose(&list, &all, &paths(&["a"]), 1, true, 0), paths(&["b"]));
        list.from_first = true;
        assert_eq!(choose(&list, &all, &paths(&["a"]), 2, true, 0), paths(&["intro", "a"]));
        assert_eq!(choose(&list, &all, &paths(&["a"]), 1, false, 0), paths(&["b"]));
        list.intro = true;
        assert_eq!(choose(&list, &all, &paths(&["b"]), 1, true, 0), paths(&["intro"]));
        // The first one is not shown again.
        assert_eq!(choose(&list, &all, &paths(&["intro"]), 1, false, 0), paths(&["a"]));
        assert_eq!(choose(&list, &all, &paths(&["b"]), 1, false, 0), paths(&["a"]));
        list.shuffle = true;
        for seed in 0..50 {
            assert_ne!(choose(&list, &all, &paths(&["a"]), 1, false, seed), paths(&["intro"]));
            assert_eq!(choose(&list, &all, &[], 2, true, seed)[0], PathBuf::from("intro"));
        }
        // With one wallpaper there is nothing to leave out.
        assert_eq!(choose(&list, &paths(&["intro"]), &[], 1, false, 0), paths(&["intro"]));
    }

    #[test]
    fn a_wallpaper_may_stay_its_own_time_or_until_its_video_ends() {
        let mut list = of(&["a", "b"]);
        list.minutes = 30;
        let video = |p: &Path| (p == Path::new("a")).then_some(42);
        assert_eq!(stays(&list, &paths(&["a"]), video), Some(1800));
        list.video_end = true;
        assert_eq!(stays(&list, &paths(&["a"]), video), Some(42));
        // Not a video: the minutes of the list.
        assert_eq!(stays(&list, &paths(&["b"]), video), Some(1800));
        // Two screens: the longest of them is waited for.
        let videos = |p: &Path| Some(if p == Path::new("a") { 42 } else { 60 });
        assert_eq!(stays(&list, &paths(&["a", "b"]), videos), Some(60));
        list.items.insert("a".into(), crate::config::Item { minutes: 2, ..Default::default() });
        assert_eq!(stays(&list, &paths(&["a"]), video), Some(120));
        list.minutes = 0;
        assert_eq!(stays(&list, &paths(&["b"]), video), None);
        assert_eq!(stays(&list, &[], video), None);
    }

    #[test]
    fn ffmpeg_says_how_long_a_video_is() {
        assert_eq!(duration_in("  Duration: 00:01:02.50, start: 0.000000, bitrate: 1 kb/s"), Some(62.5));
        assert_eq!(duration_in("  Duration: N/A, bitrate: N/A"), None);
        assert_eq!(duration_in("nothing"), None);
    }

    fn slot(days: &[&str], from: u32, to: u32) -> Slot {
        Slot { days: days.iter().map(|d| (*d).to_owned()).collect(), from: from * 60, to: to * 60, ..Slot::default() }
    }

    #[test]
    fn the_schedule_goes_by_day_and_hour() {
        let work = slot(&["mon", "tue"], 9, 17);
        assert!(holds(&work, 0, 9 * 60) && holds(&work, 1, 17 * 60 - 1));
        assert!(!holds(&work, 0, 17 * 60) && !holds(&work, 2, 10 * 60));
        // Friday night lasts into Saturday, and no other morning.
        let night = slot(&["fri"], 22, 6);
        assert!(holds(&night, 4, 23 * 60) && holds(&night, 5, 5 * 60));
        assert!(!holds(&night, 4, 5 * 60) && !holds(&night, 5, 23 * 60));
        let sunday = slot(&["sun"], 22, 6);
        assert!(holds(&sunday, 0, 60));
        let weekend = slot(&["sat", "sun"], 0, 0);
        assert!(holds(&weekend, 5, 12 * 60) && !holds(&weekend, 0, 12 * 60));
        assert!(holds(&slot(&[], 0, 0), 3, 1));
    }

    fn two_lists() -> Config {
        let mut config = Config { playlist: of(&["a"]), ..Config::default() };
        config.playlists = vec![Playlist { name: "Work".into(), ..of(&["w"]) }];
        config
    }

    #[test]
    fn every_screen_takes_its_playlist() {
        let mut config = two_lists();
        let told = |config: &Config, places: &[u32], slot: Option<&Slot>| -> Vec<(String, Vec<Option<u32>>)> {
            groups(config, places, |_| slot).into_iter().map(|g| (g.key, g.screens)).collect()
        };
        assert_eq!(told(&config, &[0, 1], None), [(String::new(), vec![Some(0), Some(1)])]);
        assert_eq!(told(&config, &[0], None), [(String::new(), vec![None])]);
        config.screen_playlists.insert("1".into(), "Work".into());
        assert_eq!(told(&config, &[0, 1], None), [(String::new(), vec![Some(0)]), ("Work".into(), vec![Some(1)])]);
        // The one screen left is screen 2.
        assert_eq!(told(&config, &[1], None), [("Work".into(), vec![None])]);
        let one = of_screen(groups(&config, &[0, 1], |_| None), &[0, 1], 1);
        assert_eq!((one.key.as_str(), one.screens), ("Work", vec![Some(1)]));
        // The schedule goes before both.
        let mut hours = slot(&[], 0, 0);
        hours.wallpaper = Some("s".into());
        assert_eq!(told(&config, &[0, 1], Some(&hours)), [(SCHEDULED.into(), vec![Some(0), Some(1)])]);
        config.active_playlist = "Work".into();
        assert_eq!(told(&config, &[0], None), [("Work".into(), vec![None])]);
        // A list that is gone gives the main one.
        config.remove_list("Work");
        assert_eq!(told(&config, &[0, 1], None), [(String::new(), vec![Some(0), Some(1)])]);
        assert!(config.screen_playlists.is_empty() && config.active_playlist.is_empty());
    }

    #[test]
    fn a_line_of_the_schedule_may_be_for_one_screen() {
        let mut config = two_lists();
        let mut second = Slot { screen: Some(1), playlist: "Work".into(), ..slot(&[], 8, 12) };
        let mut every = slot(&[], 10, 14);
        every.wallpaper = Some("s".into());
        config.schedule = vec![second.clone(), every.clone()];
        let on = |screen, hour: u32| running(&config, screen, (0, hour * 60)).map(|(s, _)| s.clone());
        assert_eq!((on(0, 9), on(1, 9)), (None, Some(second.clone())));
        // The first line that fits counts, on each screen by itself.
        assert_eq!((on(0, 11), on(1, 11), on(1, 13)), (Some(every.clone()), Some(second.clone()), Some(every.clone())));

        let mut state = State::default();
        state.note(&config, &[0, 1], (0, 11 * 60), false);
        assert!(!state.no_slot() && state.over_of(1).is_empty());
        assert_eq!(state.slot_of(1), serde_json::to_string(&second).unwrap());
        // Leaving it on one screen leaves the other one alone.
        state.note(&config, &[1], (0, 11 * 60), true);
        assert_eq!((state.over_of(1), state.over_of(0)), (state.slot_of(1), ""));
        // A file of an older version noted one part for every screen.
        let old: State = serde_json::from_str(r#"{"shown":[],"changed":0,"slot":"x","over":"x"}"#).unwrap();
        assert_eq!((old.slot_of(1), old.over_of(0)), ("x", "x"));

        let keys = |slot: &dyn Fn(u32) -> bool| -> Vec<(String, Vec<Option<u32>>)> {
            let lines = |n| if slot(n) { Some(&second) } else { None };
            groups(&config, &[0, 1], lines).into_iter().map(|g| (g.key, g.screens)).collect()
        };
        assert_eq!(keys(&|n| n == 1), [(String::new(), vec![Some(0)]), ("Work".into(), vec![Some(1)])]);
        // Two lines with a wallpaper each keep their turns apart.
        (second.playlist, second.wallpaper) = (String::new(), Some("t".into()));
        every.screen = Some(0);
        let lines = |n| Some(if n == 1 { &second } else { &every });
        let told: Vec<String> = groups(&config, &[0, 1], lines).into_iter().map(|g| g.key).collect();
        assert_eq!(told, [format!("{SCHEDULED}0"), format!("{SCHEDULED}1")]);
    }

    #[test]
    fn a_renamed_playlist_keeps_all_that_points_to_it() {
        let mut config = two_lists();
        config.active_playlist = "Work".into();
        config.screen_playlists.insert("1".into(), "Work".into());
        config.schedule = vec![Slot { playlist: "Work".into(), ..slot(&[], 8, 9) }];
        config.programs = vec![crate::config::ProgramRule { program: "p".into(), playlist: Some("Work".into()), ..Default::default() }];
        let key = |action: &str| crate::hotkeys::Hotkey { action: action.into(), target: "Work".into(), ..Default::default() };
        config.hotkeys = vec![key("playlist"), key("profile")];
        assert!(!config.rename_list("Work", "") && !config.rename_list("", "x") && !config.rename_list("gone", "x"));
        let kept = serde_json::to_string(&config.schedule[0]).unwrap();
        assert!(config.rename_list("Work", "Job"));
        assert_eq!((config.list_of_screen(0), config.list_of_screen(1)), ("Job", "Job"));
        assert_eq!((config.schedule[0].playlist.as_str(), config.programs[0].playlist.as_deref()), ("Job", Some("Job")));
        assert_eq!((config.hotkeys[0].target.as_str(), config.hotkeys[1].target.as_str()), ("Job", "Work"));
        let mut state = State { slot: Some(kept.clone()), over: Some(kept), ..State::default() };
        state.turn("Work").changed = 7;
        state.rename("Work", "Job");
        assert_eq!((state.turn("Job").changed, state.lists.contains_key("Work")), (7, false));
        assert_eq!(state.slot, Some(serde_json::to_string(&config.schedule[0]).unwrap()));
        assert_eq!(state.over, state.slot);
    }

    #[test]
    fn playlists_and_the_schedule_are_kept_in_the_settings_file() {
        let mut config = two_lists();
        config.active_playlist = "Work".into();
        config.screen_playlists.insert("1".into(), String::new());
        config.playlists[0].intro = true;
        config.playlists[0].items.insert(
            "w".into(),
            crate::config::Item {
                minutes: 5,
                preset: serde_json::json!({"color": "1 0 0", "rain": true, "size": 2.5}).as_object().unwrap().clone(),
            },
        );
        config.schedule = vec![slot(&["mon"], 8, 12)];
        config.schedule[0].wallpaper = Some("/library/a".into());
        config.programs = vec![crate::config::ProgramRule { program: "game".into(), ..Default::default() }];
        let text = toml::to_string_pretty(&config).unwrap();
        let again: Config = toml::from_str(&text).unwrap();
        assert_eq!((again.active_playlist, again.screen_playlists), (config.active_playlist, config.screen_playlists), "{text}");
        assert_eq!(again.playlists[0].items, config.playlists[0].items);
        assert_eq!((again.playlists[0].intro, &again.playlists[0].name), (true, &"Work".to_owned()));
        assert_eq!(again.schedule, config.schedule);
        assert_eq!(again.programs, config.programs);
        // The main playlist is written as before.
        assert!(text.contains("[playlist]") && !text.contains("from_first"), "{text}");
    }

    #[test]
    fn the_turns_of_an_older_version_are_read() {
        let mut state: State = serde_json::from_str(r#"{"shown":["a"],"changed":5,"night":null,"other":[]}"#).unwrap();
        assert_eq!((state.main.changed, state.turn("").shown.clone()), (5, paths(&["a"])));
        state.turn("Work").changed = 7;
        let again: State = serde_json::from_str(&serde_json::to_string(&state).unwrap()).unwrap();
        assert_eq!((again.main.changed, again.lists["Work"].changed), (5, 7));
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
