// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! programs.rs — what the wallpapers do while a program of the user runs:
//! pause, or give way to another wallpaper.
//!
//! The rules are in the settings file (`[[programs]]`). The tray looks at the
//! running programs every few seconds. While a rule holds, what it did is in
//! `<data>/wallkiln/program-rule.json`, with the wallpapers from before, so
//! they come back also when the tray or the computer was restarted meanwhile.

use crate::config::{Config, ProgramRule};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_secs(3);

/// The rule that holds now.
#[derive(Clone, Serialize, Deserialize)]
struct Held {
    rule: ProgramRule,
    /// What the screens showed before the wallpaper of the rule, and with it.
    #[serde(default)]
    before: Value,
    #[serde(default)]
    after: Value,
}

fn held_path() -> Option<PathBuf> {
    // A trial with its own settings keeps its own state.
    #[cfg(debug_assertions)]
    if std::env::var_os("WALLKILN_TEST_CONFIG").is_some() {
        return Some(Config::system_path().with_file_name("program-rule.json"));
    }
    Some(dirs::data_dir()?.join("wallkiln/program-rule.json"))
}

/// The state as text: the videos named in it are still needed.
pub fn held_text() -> Option<String> {
    std::fs::read_to_string(held_path()?).ok()
}

fn held() -> Option<Held> {
    serde_json::from_str(&held_text()?).ok()
}

fn write_held(held: &Held) -> Result<()> {
    let path = held_path().context("no data directory")?;
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    // Written whole and then renamed: the window and the player read it too.
    let part = path.with_extension("json.part");
    std::fs::write(&part, serde_json::to_string(held)?)?;
    Ok(std::fs::rename(&part, &path)?)
}

/// The program of the rule that holds now.
pub fn holding() -> Option<String> {
    held().map(|h| h.rule.program)
}

/// The program that the wallpapers are paused for.
pub fn pausing() -> Option<String> {
    held().filter(|h| h.rule.wallpaper.is_none()).map(|h| h.rule.program)
}

// ── Running programs ──────────────────────────────────────────────────────────

/// A program's name as rules compare it: without folder, `.exe` and capitals.
fn plain(name: &str) -> String {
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

/// For every process its names, and whether it was started as an application.
#[cfg(target_os = "linux")]
fn processes() -> Vec<(Vec<String>, bool)> {
    let own = std::process::id().to_string();
    std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().into_string().ok()?;
            if !id.bytes().all(|b| b.is_ascii_digit()) || id == own {
                return None;
            }
            let folder = e.path();
            // Empty for the kernel's own threads and for programs that have ended.
            let arguments = std::fs::read(folder.join("cmdline")).ok().filter(|a| !a.is_empty())?;
            let comm = std::fs::read_to_string(folder.join("comm")).ok()?;
            let exe = std::fs::read_link(folder.join("exe")).ok();
            // The desktop puts each application into a group of its own.
            let application = std::fs::read_to_string(folder.join("cgroup")).is_ok_and(|g| g.contains("/app.slice/app-"));
            Some((names_of(&comm, exe.as_deref().and_then(Path::to_str), &arguments), application))
        })
        .collect()
}

#[cfg(windows)]
fn processes() -> Vec<(Vec<String>, bool)> {
    crate::win::process_names().iter().map(|n| (vec![plain(n)], true)).collect()
}

/// Names of the applications that run now, to choose from.
pub fn running() -> Vec<String> {
    let whole = |names: Vec<String>| {
        let first = names.first()?;
        // Cut by the kernel: another of its names may have the rest.
        Some(names.iter().find(|n| n.len() > first.len() && n.starts_with(first.as_str())).unwrap_or(first).clone())
    };
    let names: BTreeSet<String> = processes().into_iter().filter(|(_, application)| *application).filter_map(|(n, _)| whole(n)).collect();
    names.into_iter().filter(|n| n != crate::desktop::APP_ID).collect()
}

/// The first rule whose program runs.
fn matching<'a>(rules: &'a [ProgramRule], running: &[(Vec<String>, bool)]) -> Option<&'a ProgramRule> {
    rules.iter().find(|r| {
        let wanted = plain(&r.program);
        !wanted.is_empty() && running.iter().any(|(names, _)| names.contains(&wanted))
    })
}

// ── Doing what the rule says ──────────────────────────────────────────────────

/// One change at a time; kept locked when the tray ends.
static CHANGING: Mutex<()> = Mutex::new(());

fn hold(rule: &ProgramRule) -> Result<()> {
    let mut now = Held { rule: rule.clone(), before: Value::Null, after: Value::Null };
    let Some(wallpaper) = &rule.wallpaper else {
        write_held(&now)?;
        log::info!("{} runs: the wallpapers pause", rule.program);
        return crate::plasma::set_paused(true);
    };
    now.before = crate::plasma::snapshot()?;
    now.after = now.before.clone();
    // Written first: a wallpaper that fails is not tried again every few seconds.
    write_held(&now)?;
    log::info!("{} runs: showing {}", rule.program, wallpaper.display());
    // One wallpaper process at a time, as in the window.
    crate::gui::send_socket_cmd("stop");
    let status = std::process::Command::new(crate::desktop::executable()).arg("run").arg(wallpaper).status();
    now.after = crate::plasma::snapshot()?;
    write_held(&now)?;
    anyhow::ensure!(status.context("starting wallkiln run")?.success(), "{} could not be shown", wallpaper.display());
    Ok(())
}

fn release(held: &Held) -> Result<()> {
    let path = held_path().context("no data directory")?;
    if held.rule.wallpaper.is_some() {
        // First: when Plasma does not answer yet (at login), it is tried again.
        crate::plasma::bring_back(&held.before, &held.after)?;
        std::fs::remove_file(&path)?;
        log::info!("{} has ended: the wallpapers from before are back", held.rule.program);
        return Ok(());
    }
    crate::plasma::set_paused(crate::playlist::paused())?;
    std::fs::remove_file(&path)?;
    log::info!("{} has ended: its pause is over", held.rule.program);
    Ok(())
}

/// In the tray: follow the rules. `changed` is called when a rule begins or ends to hold.
pub fn watch(changed: impl Fn()) {
    let mut missing = false;
    loop {
        if let Ok(config) = Config::load(&Config::system_path()) {
            let now = held();
            // Without rules nothing is looked at.
            let wanted = if config.programs.is_empty() { None } else { matching(&config.programs, &processes()).cloned() };
            if now.as_ref().map(|h| &h.rule) == wanted.as_ref() {
                missing = false;
            } else if now.as_ref().is_some_and(|h| config.programs.contains(&h.rule)) && wanted.is_none() && !missing {
                // Perhaps it only starts anew: seen as ended the second time.
                missing = true;
            } else {
                missing = false;
                let _one = CHANGING.lock().unwrap_or_else(|e| e.into_inner());
                let done = now.map_or(Ok(()), |h| release(&h)).and_then(|()| wanted.map_or(Ok(()), |r| hold(&r)));
                if let Err(e) = done {
                    log::warn!("the rules for programs: {e:#}");
                }
                changed();
            }
        }
        std::thread::sleep(LOOK_EVERY);
    }
}

/// The user ends the tray icon: nobody would end the rule after it.
#[cfg(target_os = "linux")]
pub fn stop() {
    // While a wallpaper is being changed the next tray icon puts it right.
    let Ok(one) = CHANGING.try_lock() else { return };
    if let Some(Err(e)) = held().map(|h| release(&h)) {
        log::warn!("the rule for a program stays: {e:#}");
    }
    std::mem::forget(one);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(program: &str) -> ProgramRule {
        ProgramRule { program: program.into(), wallpaper: None }
    }

    fn runs(names: &[&str]) -> (Vec<String>, bool) {
        (names.iter().map(|n| (*n).to_owned()).collect(), true)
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
        let rules = [rule(""), rule("Blender"), rule("C:\\Games\\witcher3.exe")];
        assert_eq!(matching(&rules, &[runs(&["bash"])]), None);
        assert_eq!(matching(&rules, &[runs(&["witcher3"])]), Some(&rules[2]));
        assert_eq!(matching(&rules, &[runs(&["witcher3"]), runs(&["python3", "blender"])]), Some(&rules[1]));
        // The whole name, not a part of it.
        assert_eq!(matching(&rules, &[runs(&["blender-launcher"])]), None);
    }

    #[test]
    fn rules_are_kept_in_the_settings_file() {
        let mut config: Config = toml::from_str("sound = true\n").unwrap();
        assert!(config.programs.is_empty());
        config.programs = vec![rule("blender"), ProgramRule { program: "steam".into(), wallpaper: Some("/library/a".into()) }];
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<Config>(&text).unwrap().programs, config.programs, "{text}");
    }
}
