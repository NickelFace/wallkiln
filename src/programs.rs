// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! programs.rs — what the wallpapers do while a program of the user runs, or while one of its windows is in
//! front, maximized or full screen: play on, fall silent, pause, stop, or give way to another wallpaper,
//! playlist or profile.
//!
//! The rules are in the settings file (`[[programs]]`). The tray looks at the running programs every few
//! seconds, and at the windows the desktop tells it of. The first rule that holds on a screen counts there.
//! What holds now is in `<data>/wallkiln/program-rule.json`, with the wallpapers from before, so they come back
//! also when the tray or the computer was restarted meanwhile.

use crate::config::{Config, ProgramRule, When};
use crate::playback::Action;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_secs(3);
/// With rules about windows, which come and go faster than programs.
const LOOK_AT_WINDOWS_EVERY: Duration = Duration::from_secs(1);

/// The number that stands for every screen.
pub const EVERY_SCREEN: u32 = u32::MAX;

/// The rules that hold now.
#[derive(Clone, Default, Serialize, Deserialize)]
struct Held {
    /// The rule that shows something else, and on which screen (`None` in files of older versions: on all).
    #[serde(default)]
    rule: Option<ProgramRule>,
    #[serde(default)]
    screen: Option<u32>,
    /// What the screens showed before it, and with it.
    #[serde(default)]
    before: Value,
    #[serde(default)]
    after: Value,
    /// The playlists from before a rule that opened one.
    #[serde(default)]
    lists: Value,
    /// What the other rules do, by screen, and for which program.
    #[serde(default)]
    actions: BTreeMap<u32, (Action, String)>,
}

impl Held {
    fn switch(&self) -> Option<(&ProgramRule, u32)> {
        self.rule.as_ref().filter(|r| r.switches()).map(|r| (r, self.screen.unwrap_or(EVERY_SCREEN)))
    }

    fn is_empty(&self) -> bool {
        self.switch().is_none() && self.actions.is_empty()
    }

    fn renamed_playlist(&mut self, old: &str, new: &str) {
        if let Some(name) = self.rule.as_mut().and_then(|r| r.playlist.as_mut()).filter(|n| *n == old) {
            *name = new.to_owned();
        }
        let names = |v: &mut Value| {
            if v == old {
                *v = new.into();
            }
        };
        if let Some(active) = self.lists.get_mut("active") {
            names(active);
        }
        if let Some(screens) = self.lists.get_mut("screens").and_then(Value::as_object_mut) {
            screens.values_mut().for_each(names);
        }
        let slot = |v: &mut Value| {
            if let Some(text) = v.as_str() {
                *v = crate::playlist::renamed_slot(text, old, new).into();
            }
        };
        if let Some(over) = self.lists.get_mut("over") {
            slot(over);
        }
        if let Some(left) = self.lists.get_mut("left").and_then(Value::as_object_mut) {
            left.values_mut().for_each(slot);
        }
    }
}

fn held_path() -> Option<PathBuf> {
    // A trial with its own settings keeps its own state.
    #[cfg(debug_assertions)]
    if std::env::var_os("WALLKILN_TEST_CONFIG").is_some() {
        return Some(Config::system_path().with_file_name("program-rule.json"));
    }
    Some(dirs::data_dir()?.join("wallkiln/program-rule.json"))
}

/// The state as text: the wallpapers it names must stay.
pub fn held_text() -> Option<String> {
    std::fs::read_to_string(held_path()?).ok()
}

fn held() -> Option<Held> {
    serde_json::from_str(&held_text()?).ok()
}

/// A playlist has another name: so has it in what a rule that holds keeps.
pub fn renamed_playlist(old: &str, new: &str) -> Result<()> {
    let Some(mut held) = held() else { return Ok(()) };
    held.renamed_playlist(old, new);
    write_held(&held)
}

fn write_held(held: &Held) -> Result<()> {
    let path = held_path().context("no data directory")?;
    if held.is_empty() {
        let _ = std::fs::remove_file(&path);
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    // Written whole and then renamed: the window and the player read it too.
    let part = path.with_extension("json.part");
    std::fs::write(&part, serde_json::to_string(held)?)?;
    Ok(std::fs::rename(&part, &path)?)
}

/// What the rules do to the playing, by screen ([`EVERY_SCREEN`] for all of them).
pub fn actions() -> BTreeMap<u32, Action> {
    held().map(|h| h.actions.into_iter().map(|(n, (a, _))| (n, a)).collect()).unwrap_or_default()
}

/// The program that wallpapers are paused or stopped for.
pub fn pausing() -> Option<String> {
    held()?.actions.into_values().find(|(a, _)| *a >= Action::Pause).map(|(_, program)| program)
}

/// Whether the playlists and the schedule are to wait: a rule pauses, or has chosen the wallpaper itself.
pub fn holds_playlists() -> bool {
    held().is_some_and(|h| {
        h.switch().is_some_and(|(r, _)| r.wallpaper.is_some() || r.profile.is_some())
            || h.actions.values().any(|(a, _)| *a >= Action::Pause)
    })
}

// ── Running programs and their windows ────────────────────────────────────────

/// A program's name as rules compare it: without folder, `.exe` and capitals.
pub fn plain(name: &str) -> String {
    let name = name.trim().rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_owned()
}

/// The names one process goes by. `comm` is cut by the kernel after 15 bytes.
/// The first argument has the name of a Windows program run by Wine.
#[cfg(any(target_os = "linux", test))]
fn names_of(comm: &str, exe: Option<&str>, arguments: &[u8]) -> Vec<String> {
    let first = arguments.split(|&b| b == 0).next().unwrap_or_default();
    let first = String::from_utf8_lossy(first);
    let exe = exe.map(|e| e.strip_suffix(" (deleted)").unwrap_or(e));
    let mut names: Vec<String> = [Some(comm), exe, Some(&*first)].into_iter().flatten().map(plain).filter(|n| !n.is_empty()).collect();
    names.dedup();
    names
}

/// One process: its number, its names, and whether it was started as an application.
struct Process {
    pid: u32,
    names: Vec<String>,
    application: bool,
}

#[cfg(target_os = "linux")]
fn process(pid: u32) -> Option<Process> {
    let folder = Path::new("/proc").join(pid.to_string());
    // Empty for the kernel's own threads and for programs that have ended.
    let arguments = std::fs::read(folder.join("cmdline")).ok().filter(|a| !a.is_empty())?;
    let comm = std::fs::read_to_string(folder.join("comm")).ok()?;
    let exe = std::fs::read_link(folder.join("exe")).ok();
    // The desktop puts each application into a group of its own.
    let application = std::fs::read_to_string(folder.join("cgroup")).is_ok_and(|g| g.contains("/app.slice/app-"));
    Some(Process { pid, names: names_of(&comm, exe.as_deref().and_then(Path::to_str), &arguments), application })
}

#[cfg(target_os = "linux")]
fn processes() -> Vec<Process> {
    let own = std::process::id();
    let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
    all.filter_map(|e| e.file_name().to_str()?.parse().ok()).filter(|id| *id != own).filter_map(process).collect()
}

#[cfg(windows)]
fn processes() -> Vec<Process> {
    crate::win::process_list().into_iter().map(|(pid, _, name)| Process { pid, names: vec![plain(&name)], application: true }).collect()
}

/// Names of the applications that run now, to choose from.
pub fn running() -> Vec<String> {
    let whole = |names: Vec<String>| {
        let first = names.first()?;
        // Cut by the kernel: another of its names may have the rest.
        Some(names.iter().find(|n| n.len() > first.len() && n.starts_with(first.as_str())).unwrap_or(first).clone())
    };
    let names: BTreeSet<String> = processes().into_iter().filter(|p| p.application).filter_map(|p| whole(p.names)).collect();
    names.into_iter().filter(|n| n != crate::desktop::APP_ID).collect()
}

/// A window that is in front, maximized or full screen, as the desktop tells of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Window {
    #[serde(default)]
    pub pid: u32,
    /// The application's name as the desktop has it, if it has one.
    #[serde(default)]
    pub app: String,
    #[serde(default)]
    pub focused: bool,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub fullscreen: bool,
}

impl Window {
    fn is(&self, when: When) -> bool {
        match when {
            When::Running => true,
            When::Focused => self.focused,
            When::Maximized => self.maximized,
            When::Fullscreen => self.fullscreen,
        }
    }

    /// The names a rule may call its program by.
    fn names(&self, processes: &[Process]) -> Vec<String> {
        let app = plain(&self.app);
        // Plasma says `org.kde.dolphin.desktop`.
        let app = app.strip_suffix(".desktop").unwrap_or(&app).to_owned();
        let last = app.rsplit('.').next().unwrap_or_default().to_owned();
        let own = processes.iter().filter(|p| p.pid == self.pid).flat_map(|p| p.names.iter().cloned());
        own.chain([app, last]).filter(|n| !n.is_empty()).collect()
    }
}

/// The windows of each screen.
type Windows = BTreeMap<u32, Vec<Window>>;

/// Where the plugin of Plasma tells of the windows of its screens, until the user logs out.
#[cfg(target_os = "linux")]
fn windows_folder() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join("wallkiln-windows"))
}

/// `wallkiln windows-seen`: the windows of the screen whose left top corner is `at` ("1920,0").
#[cfg(target_os = "linux")]
pub fn windows_seen(at: &str, windows: &str) -> Result<()> {
    anyhow::ensure!(corner(at).is_some(), "{at} is not a corner of a screen");
    let windows: Vec<Window> = serde_json::from_str(windows).context("bad list of windows")?;
    let folder = windows_folder().context("no folder of the session")?;
    std::fs::create_dir_all(&folder)?;
    let part = folder.join(format!(".{at}.part"));
    std::fs::write(&part, serde_json::to_string(&windows)?)?;
    Ok(std::fs::rename(part, folder.join(format!("{at}.json")))?)
}

#[cfg(target_os = "linux")]
fn corner(at: &str) -> Option<(i32, i32)> {
    let (x, y) = at.split_once(',')?;
    Some((x.parse().ok()?, y.parse().ok()?))
}

/// The screens and what the desktop last told of the windows on them.
#[cfg(target_os = "linux")]
fn windows_now(screens: &mut Screens) -> (Vec<u32>, Windows) {
    // Asking Plasma takes a moment, so not every time.
    if screens.asked.is_none_or(|t| t.elapsed() > Duration::from_secs(20)) {
        screens.all = crate::plasma::screens();
        screens.asked = Some(std::time::Instant::now());
    }
    let mut windows = Windows::new();
    for screen in &screens.all {
        let file = format!("{},{}.json", screen.rect[0], screen.rect[1]);
        let told = windows_folder().and_then(|f| std::fs::read_to_string(f.join(file)).ok());
        let told: Vec<Window> = told.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        windows.insert(screen.index, told);
    }
    (screens.all.iter().map(|s| s.index).collect(), windows)
}

#[cfg(target_os = "linux")]
#[derive(Default)]
struct Screens {
    all: Vec<crate::plasma::Screen>,
    asked: Option<std::time::Instant>,
}

/// On Windows the host of the wallpapers looks at the windows and says here what it saw.
#[cfg(windows)]
static SEEN: Mutex<Windows> = Mutex::new(BTreeMap::new());

#[cfg(windows)]
pub fn saw_windows(windows: BTreeMap<u32, Vec<Window>>) {
    *SEEN.lock().unwrap_or_else(|e| e.into_inner()) = windows;
}

#[cfg(windows)]
#[derive(Default)]
struct Screens;

#[cfg(windows)]
fn windows_now(_screens: &mut Screens) -> (Vec<u32>, Windows) {
    let windows = SEEN.lock().unwrap_or_else(|e| e.into_inner()).clone();
    (windows.keys().copied().collect(), windows)
}

// ── Which rules hold ──────────────────────────────────────────────────────────

/// What the rules ask for now.
#[derive(Debug, Default, PartialEq)]
struct Wanted {
    switch: Option<(ProgramRule, u32)>,
    actions: BTreeMap<u32, (Action, String)>,
}

/// On each of `screens` the first rule that holds there counts. Without rules about windows `screens` is
/// [`EVERY_SCREEN`] alone.
fn decide(rules: &[ProgramRule], processes: &[Process], windows: &Windows, screens: &[u32], all_screens: bool) -> Wanted {
    let holds = |rule: &ProgramRule, screen: u32| {
        let wanted = plain(&rule.program);
        if wanted.is_empty() {
            return false;
        }
        if rule.when == When::Running {
            return processes.iter().any(|p| p.names.contains(&wanted));
        }
        let here = windows.iter().filter(|(n, _)| all_screens || **n == screen);
        here.flat_map(|(_, w)| w).any(|w| w.is(rule.when) && w.names(processes).contains(&wanted))
    };
    let mut wanted = Wanted::default();
    let mut switch: Option<(usize, u32)> = None;
    for &screen in screens {
        let Some((i, rule)) = rules.iter().enumerate().find(|(_, r)| holds(r, screen)) else { continue };
        if rule.switches() {
            // One change of wallpapers at a time: the earliest rule.
            if switch.is_none_or(|(before, _)| i < before) {
                let everywhere = rule.when == When::Running || all_screens;
                switch = Some((i, if everywhere { EVERY_SCREEN } else { screen }));
            }
        } else {
            wanted.actions.insert(screen, (rule.action, rule.program.clone()));
        }
    }
    wanted.switch = switch.map(|(i, screen)| (rules[i].clone(), screen));
    wanted
}

// ── Doing what the rules say ──────────────────────────────────────────────────

/// One change at a time; kept locked when the tray ends.
static CHANGING: Mutex<()> = Mutex::new(());

fn run_self(arguments: &[std::ffi::OsString]) -> Result<()> {
    // One wallpaper process at a time, as in the window.
    crate::gui::send_socket_cmd("stop");
    let status = std::process::Command::new(crate::desktop::executable()).args(arguments).status().context("starting wallkiln")?;
    anyhow::ensure!(status.success(), "the wallpaper could not be shown");
    Ok(())
}

/// Show what the rule says instead of what is shown; `held` keeps what to bring back.
fn show_instead(held: &mut Held) -> Result<()> {
    let Some((rule, screen)) = held.switch().map(|(r, s)| (r.clone(), s)) else { return Ok(()) };
    held.before = crate::plasma::snapshot()?;
    held.after = held.before.clone();
    if rule.playlist.is_some() {
        held.lists = crate::playlist::kept()?;
    }
    // Written first: a wallpaper that fails is not tried again every few seconds.
    write_held(held)?;
    let on = (screen != EVERY_SCREEN).then_some(screen);
    let done = if let Some(name) = &rule.profile {
        log::info!("{}: the profile {name}", rule.program);
        run_self(&["profile".into(), name.into()])
    } else if let Some(name) = &rule.playlist {
        log::info!("{}: the playlist {}", rule.program, crate::playlist::label(name));
        crate::playlist::open(name, on).map(|_| ())
    } else if let Some(wallpaper) = &rule.wallpaper {
        log::info!("{}: showing {}", rule.program, wallpaper.display());
        let mut arguments: Vec<std::ffi::OsString> = vec!["run".into(), wallpaper.into()];
        arguments.extend(on.map(crate::place::arguments).unwrap_or_default().into_iter().map(Into::into));
        run_self(&arguments)
    } else {
        Ok(())
    };
    held.after = crate::plasma::snapshot()?;
    write_held(held)?;
    done
}

fn bring_back(held: &Held) -> Result<()> {
    if held.switch().is_none() || held.before.is_null() {
        return Ok(());
    }
    // The playlists first: the watch of the playlists looks at them.
    if !held.lists.is_null() {
        crate::playlist::put_back(&held.lists)?;
    }
    crate::plasma::bring_back(&held.before, &held.after)?;
    log::info!("the wallpapers from before are back");
    Ok(())
}

/// Make what holds what is wanted.
fn change(now: Held, wanted: Wanted) -> Result<()> {
    let mut next = now.clone();
    let switch_now = now.switch().map(|(r, s)| (r.clone(), s));
    if switch_now != wanted.switch {
        bring_back(&now)?;
        next = Held { actions: next.actions, ..Held::default() };
        if let Some((rule, screen)) = wanted.switch {
            next.rule = Some(rule);
            next.screen = Some(screen);
        }
    }
    if next.actions != wanted.actions {
        next.actions = wanted.actions;
        for (screen, (action, program)) in &next.actions {
            let on = if *screen == EVERY_SCREEN { "every screen".to_owned() } else { format!("screen {screen}") };
            log::info!("{program}: {} on {on}", action.word());
        }
    }
    write_held(&next)?;
    crate::plasma::set_rules(&actions())?;
    if switch_now != next.switch().map(|(r, s)| (r.clone(), s)) {
        show_instead(&mut next)?;
    }
    Ok(())
}

/// In the tray: follow the rules. `changed` is called when what holds changes.
pub fn watch(changed: impl Fn()) {
    let mut missing = false;
    let mut screens = Screens::default();
    // What the plugin of Plasma was told of `[playback]`; the file may be changed by hand.
    let mut told = None;
    // What a tray before this one, or an older version, left on the desktops.
    if let Err(e) = crate::plasma::set_paused(crate::playlist::paused()).and_then(|()| crate::plasma::set_rules(&actions())) {
        log::debug!("the rules for programs: {e:#}");
    }
    loop {
        let mut wait = LOOK_EVERY;
        if let Ok(config) = Config::load(&Config::system_path()) {
            let rules = &config.programs;
            let watches = rules.iter().any(|r| r.when != When::Running);
            let says = Some((config.playback.told(config.pause_on_battery, watches), config.pause_on_lock));
            if told != says {
                match crate::plasma::set_playback() {
                    Ok(()) => told = says,
                    Err(e) => log::debug!("the plugin was not told: {e:#}"),
                }
            }
            let now = held().unwrap_or_default();
            // Without rules nothing is looked at.
            let wanted = if rules.is_empty() {
                Wanted::default()
            } else if rules.iter().all(|r| r.when == When::Running) {
                decide(rules, &processes(), &Windows::new(), &[EVERY_SCREEN], false)
            } else {
                wait = LOOK_AT_WINDOWS_EVERY;
                let (there, windows) = windows_now(&mut screens);
                decide(rules, &processes(), &windows, &there, config.playback.all_screens)
            };
            let same = now.switch().map(|(r, s)| (r.clone(), s)) == wanted.switch && now.actions == wanted.actions;
            let known = |program: &String| rules.iter().any(|r| r.program == *program);
            let still_known =
                now.switch().is_none_or(|(r, _)| rules.contains(r)) && now.actions.values().all(|(_, program)| known(program));
            if same {
                missing = false;
            } else if wanted == Wanted::default() && still_known && !missing {
                // Perhaps it only starts anew: seen as ended the second time.
                missing = true;
            } else {
                missing = false;
                let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
                if let Err(e) = change(now, wanted) {
                    log::warn!("the rules for programs: {e:#}");
                }
                changed();
            }
        }
        std::thread::sleep(wait);
    }
}

/// The user ends the tray icon: nobody would end the rules after it.
#[cfg(target_os = "linux")]
pub fn stop() {
    // While a wallpaper is being changed the next tray icon puts it right.
    let Ok(one) = CHANGING.try_lock() else { return };
    if let Some(now) = held() {
        if let Err(e) = change(now, Wanted::default()) {
            log::warn!("the rule for a program stays: {e:#}");
        }
    }
    std::mem::forget(one);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(program: &str) -> ProgramRule {
        ProgramRule { program: program.into(), ..ProgramRule::default() }
    }

    fn runs(pid: u32, names: &[&str]) -> Process {
        Process { pid, names: names.iter().map(|n| (*n).to_owned()).collect(), application: true }
    }

    fn one(program: &str, action: Action) -> BTreeMap<u32, (Action, String)> {
        BTreeMap::from([(EVERY_SCREEN, (action, program.to_owned()))])
    }

    #[test]
    fn a_program_goes_by_its_names() {
        assert_eq!(names_of("blender\n", Some("/usr/bin/blender"), b"/usr/bin/blender\0a.blend\0"), ["blender"]);
        // The kernel cuts the name; the file has it whole.
        let long = names_of("steamwebhelper-\n", Some("/s/steamwebhelper-long (deleted)"), b"x\0");
        assert!(long.contains(&"steamwebhelper-long".to_owned()), "{long:?}");
        // A Windows game in Wine or Proton.
        let game = names_of("GameThread\n", Some("/p/wine64-preloader"), b"Z:\\games\\Witcher3.EXE\0-dx11\0");
        assert!(game.contains(&"witcher3".to_owned()), "{game:?}");
    }

    #[test]
    fn the_first_rule_whose_program_runs_holds() {
        let rules = [rule(""), rule("Blender"), ProgramRule { action: Action::Mute, ..rule("C:\\Games\\witcher3.exe") }];
        let of = |processes: &[Process]| decide(&rules, processes, &Windows::new(), &[EVERY_SCREEN], false);
        assert_eq!(of(&[runs(1, &["bash"])]), Wanted::default());
        assert_eq!(of(&[runs(1, &["witcher3"])]).actions, one(&rules[2].program, Action::Mute));
        assert_eq!(of(&[runs(1, &["witcher3"]), runs(2, &["python3", "blender"])]).actions, one("Blender", Action::Pause));
        // The whole name, not a part of it.
        assert_eq!(of(&[runs(1, &["blender-launcher"])]), Wanted::default());
    }

    #[test]
    fn a_rule_about_a_window_holds_on_its_screen() {
        let window = |pid, app: &str, focused, fullscreen| Window { pid, app: app.into(), focused, fullscreen, maximized: false };
        let windows = Windows::from([(0, vec![window(7, "org.kde.konsole.desktop", true, false)]), (1, vec![window(8, "", false, true)])]);
        let processes = [runs(7, &["konsole"]), runs(8, &["mpv"])];
        let when = |program: &str, when, action| ProgramRule { when, action, ..rule(program) };
        let rules = [when("konsole", When::Focused, Action::Keep), when("mpv", When::Fullscreen, Action::Stop)];
        let found = decide(&rules, &processes, &windows, &[0, 1], false);
        assert_eq!(found.actions, BTreeMap::from([(0, (Action::Keep, "konsole".into())), (1, (Action::Stop, "mpv".into()))]));
        // Counting for every screen, the first rule takes them all.
        let found = decide(&rules, &processes, &windows, &[0, 1], true);
        assert!(found.actions.values().all(|(a, _)| *a == Action::Keep) && found.actions.len() == 2);
        // Only in front, not merely running; and named by the desktop alone.
        assert_eq!(decide(&[when("mpv", When::Focused, Action::Mute)], &processes, &windows, &[0, 1], false), Wanted::default());
        let by_app = decide(&[when("org.kde.konsole", When::Focused, Action::Mute)], &[], &windows, &[0, 1], false);
        assert_eq!(by_app.actions.keys().collect::<Vec<_>>(), [&0]);
        let by_last = decide(&[when("Konsole", When::Focused, Action::Mute)], &[], &windows, &[0, 1], false);
        assert_eq!(by_last.actions.keys().collect::<Vec<_>>(), [&0]);
    }

    #[test]
    fn a_rule_that_shows_something_else_says_where() {
        let show = ProgramRule { when: When::Maximized, wallpaper: Some("/library/a".into()), ..rule("gimp") };
        let windows = Windows::from([(0, Vec::new()), (1, vec![Window { app: "gimp".into(), maximized: true, ..Window::default() }])]);
        let found = decide(std::slice::from_ref(&show), &[], &windows, &[0, 1], false);
        assert_eq!(found.switch, Some((show.clone(), 1)));
        assert!(found.actions.is_empty());
        assert_eq!(decide(std::slice::from_ref(&show), &[], &windows, &[0, 1], true).switch, Some((show, EVERY_SCREEN)));
        // A program that runs is on no screen.
        let run = ProgramRule { playlist: Some("Work".into()), ..rule("gimp") };
        let found = decide(std::slice::from_ref(&run), &[runs(1, &["gimp"])], &windows, &[0, 1], false);
        assert_eq!(found.switch, Some((run, EVERY_SCREEN)));
    }

    #[test]
    fn a_state_of_an_older_version_is_read() {
        let held: Held = serde_json::from_str(r#"{"rule":{"program":"a","wallpaper":"/w"},"before":[1],"after":[2]}"#).unwrap();
        assert_eq!(held.switch().map(|(r, s)| (r.program.clone(), s)), Some(("a".into(), EVERY_SCREEN)));
        // An older pause holds no wallpaper to bring back.
        let held: Held = serde_json::from_str(r#"{"rule":{"program":"a"},"before":null,"after":null}"#).unwrap();
        assert!(held.is_empty());
    }

    #[test]
    fn rules_are_kept_in_the_settings_file() {
        let mut config: Config = toml::from_str("sound = true\n[[programs]]\nprogram = \"old\"\n").unwrap();
        assert_eq!(config.programs, [rule("old")]);
        config.programs = vec![
            rule("blender"),
            ProgramRule { wallpaper: Some("/library/a".into()), ..rule("steam") },
            ProgramRule { when: When::Fullscreen, action: Action::Stop, ..rule("game") },
            ProgramRule { when: When::Focused, profile: Some("Work".into()), ..rule("code") },
        ];
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap().programs, config.programs, "{text}");
    }
}
