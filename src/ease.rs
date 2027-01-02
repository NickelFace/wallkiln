// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! ease.rs — a wallpaper never gets in the way of work. The tray looks every two seconds at how busy the
//! computer is with everything else, and tells the wallpapers how far to step back: fewer pictures a second,
//! then very few, then none until the others are done. What draws them also gets a small share of the processor
//! from the start: that changes nothing while there is enough for all.
//!
//! On battery and in the system's power saving mode they stand still, and the tray says why.

use crate::config::Config;
use crate::playback::{Action, Busy};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;

const LOOK_EVERY: Duration = Duration::from_secs(2);
/// The level at which a wallpaper stands still.
pub const STILL: u8 = 3;

static LEVEL: AtomicU8 = AtomicU8::new(0);
static SAVING: AtomicBool = AtomicBool::new(false);

/// How far the wallpapers step back now, 0 to [`STILL`]. Only the tray knows.
#[cfg(windows)]
pub fn level() -> u8 {
    LEVEL.load(Ordering::Relaxed)
}

/// Whether the system is in its power saving mode. Only the tray knows.
#[cfg(windows)]
pub fn saving() -> bool {
    SAVING.load(Ordering::Relaxed)
}

/// Pictures a second at a level, of something drawn `usual` times a second otherwise.
pub fn frames(level: u8, usual: u32) -> u32 {
    match level {
        0 => usual,
        1 => usual.min((usual / 2).max(15)),
        _ => usual.min(10),
    }
}

/// Per cent of the processors that everything but the wallpapers takes, and of the graphics card with them:
/// no driver tells them apart.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Load {
    others: u32,
    graphics: u32,
}

impl Load {
    fn asks_for(self) -> u8 {
        match (self.others, self.graphics) {
            (97.., _) | (_, 98..) => 3,
            (85.., _) | (_, 93..) => 2,
            (65.., _) | (_, 85..) => 1,
            _ => 0,
        }
    }
}

/// Follows the load without jumping at every moment of it.
#[derive(Default)]
struct Steps {
    level: u8,
    /// Looks in a row that asked for more, and for less.
    more: u32,
    less: u32,
    /// Looks since it last went up again (was given more), and how many calm ones the next time takes.
    since: u32,
    patience: u32,
}

impl Steps {
    const CALM: u32 = 3;

    fn look(&mut self, load: Load, most: u8) -> u8 {
        let wanted = load.asks_for().min(most);
        self.since = self.since.saturating_add(1);
        self.patience = self.patience.max(Self::CALM);
        if wanted > self.level {
            self.less = 0;
            self.more += 1;
            // Standing still is for work that goes on for a while.
            let enough = if wanted == STILL && self.level == 2 { 5 } else { 2 };
            if self.more >= enough {
                self.more = 0;
                // The card is busy again as soon as the wallpapers were: they are what it cannot bear. The processors
                // are counted without them, so there it is other work.
                let own = Load { others: 0, ..load }.asks_for() > self.level;
                if own && self.since <= 15 {
                    self.patience = (self.patience * 3).min(150);
                }
                self.level = wanted.min(self.level.max(1) + 1);
            }
        } else if wanted < self.level {
            self.more = 0;
            self.less += 1;
            if self.less >= self.patience || self.level > most {
                self.less = 0;
                self.since = 0;
                self.level = if self.level > most { most } else { self.level - 1 };
            }
        } else {
            self.more = 0;
            self.less = 0;
            if self.since > 150 {
                self.patience = Self::CALM;
            }
        }
        self.level
    }
}

/// What the system says of its power.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Power {
    battery: bool,
    saver: bool,
}

/// What to say when the wallpapers stop to save energy: once for every time it begins.
fn notice(before: Power, now: Power) -> Option<(&'static str, String)> {
    let began = (now.battery || now.saver) && !(before.battery || before.saver);
    began.then(|| {
        let why = if now.battery {
            t!("The computer runs on its battery. Plug it in, and they play again.")
        } else {
            t!("The power saving mode of the system is on. Turn it off, and they play again.")
        };
        let else_how = t!("To let them play anyway, click here and clear “Stand still to save energy”.");
        (t!("The wallpapers stand still to save energy"), format!("{why} {else_how}"))
    })
}

fn tell(level: u8, saving: bool) {
    LEVEL.store(level, Ordering::Relaxed);
    SAVING.store(saving, Ordering::Relaxed);
    if let Err(e) = crate::plasma::set_ease(level, saving) {
        log::warn!("the wallpapers were not told to step back: {e:#}");
    }
}

/// In the tray: follow the load of the computer and its power.
pub fn watch() {
    let mut meter = system::Meter::new();
    let (mut steps, mut told, mut power) = (Steps::default(), (0, false), Power::default());
    let mut battery_seen = false;
    // Left by a tray that did not end in order.
    tell(0, false);
    loop {
        std::thread::sleep(LOOK_EVERY);
        let config = Config::load(&Config::system_path()).unwrap_or_default();
        let set = &config.playback;
        system::small_share(set.busy != Busy::Keep);
        let most = match set.busy {
            Busy::Keep => 0,
            Busy::Slow => 2,
            Busy::Still => STILL,
        };
        let level = if most == 0 {
            steps = Steps::default();
            0
        } else {
            meter.look().map_or(steps.level, |load| steps.look(load, most))
        };
        let now = system::power();
        if (level, now.saver) != told {
            log::info!("the wallpapers step back: level {level} of {STILL}{}", if now.saver { ", power saving mode" } else { "" });
            told = (level, now.saver);
            tell(level, now.saver);
        }
        let stands = set.on_battery(config.pause_on_battery) >= Action::Pause;
        // A notebook may lose its plug for a moment: the second look counts.
        let sure = Power { battery: now.battery && battery_seen, saver: now.saver };
        battery_seen = now.battery;
        if stands && set.tell_saving && crate::plasma::anything_shown() {
            if let Some((title, text)) = notice(power, sure) {
                if let Err(e) = crate::desktop::say(title, &text) {
                    log::warn!("no notification: {e:#}");
                } else {
                    log::info!("told that the wallpapers stand still to save energy");
                }
            }
        }
        power = if stands { sure } else { Power::default() };
    }
}

/// The tray ends: nobody would let the wallpapers play again.
#[cfg(target_os = "linux")]
pub fn stop() {
    if LEVEL.load(Ordering::Relaxed) != 0 || SAVING.load(Ordering::Relaxed) {
        tell(0, false);
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::{Load, Power};
    use std::collections::BTreeSet;
    use std::path::{Path, PathBuf};
    use std::time::Instant;

    const SLICE: &str = "wallkiln.slice";
    /// Of every other group of the user, which have 100 each.
    const SHARE: u64 = 8;

    pub struct Meter {
        graphics: crate::system::Gpus,
        last: Option<(Instant, (u64, u64), u64)>,
    }

    impl Meter {
        pub fn new() -> Self {
            Meter { graphics: crate::system::Gpus::new(), last: None }
        }

        pub fn look(&mut self) -> Option<Load> {
            let (total, idle) = crate::system::processor_ticks()?;
            let now = (Instant::now(), (total, idle), own_time().unwrap_or(0));
            let last = self.last.replace(now)?;
            let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
            let all = total.checked_sub(last.1 .0).filter(|t| *t > 0)? as f64;
            let busy = 1.0 - idle.saturating_sub(last.1 .1) as f64 / all;
            let own = now.2.saturating_sub(last.2) as f64 / 1e6 / (now.0 - last.0).as_secs_f64() / cores;
            Some(Load { others: ((busy - own).clamp(0.0, 1.0) * 100.0) as u32, graphics: self.graphics.strain() })
        }
    }

    fn slice() -> Option<PathBuf> {
        // SAFETY: cannot fail.
        let user = unsafe { libc::getuid() };
        let at = PathBuf::from(format!("/sys/fs/cgroup/user.slice/user-{user}.slice/user@{user}.service/{SLICE}"));
        at.exists().then_some(at)
    }

    /// Microseconds of the processors that the wallpapers have taken.
    fn own_time() -> Option<u64> {
        let said = std::fs::read_to_string(slice()?.join("cpu.stat")).ok()?;
        said.lines().find_map(|l| l.strip_prefix("usage_usec ")?.trim().parse().ok())
    }

    /// Another desktop of the same user, as one for tests, has a tray of its own.
    fn of_this_session(process: &Path) -> bool {
        use std::os::unix::ffi::OsStrExt;
        let Some(here) = std::env::var_os("XDG_RUNTIME_DIR") else { return true };
        let all = std::fs::read(process.join("environ")).unwrap_or_default();
        all.split(|b| *b == 0).any(|v| v.strip_prefix(b"XDG_RUNTIME_DIR=") == Some(here.as_bytes()))
    }

    /// Every process: itself, its parent, and whether it draws a wallpaper.
    fn processes() -> Vec<(u32, u32, bool)> {
        let all = std::fs::read_dir("/proc").into_iter().flatten().flatten();
        all.filter_map(|e| {
            let pid: u32 = e.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
            let (start, rest) = stat.rsplit_once(") ")?;
            let parent = rest.split(' ').nth(1)?.parse().ok()?;
            let name = start.split_once('(')?.1;
            let draws = (name == "wallkiln-web"
                || (name == "wallkiln"
                    && std::fs::read(e.path().join("cmdline")).is_ok_and(|c| c.split(|b| *b == 0).nth(1) == Some(b"live"))))
                && of_this_session(&e.path());
            Some((pid, parent, draws))
        })
        .collect()
    }

    /// Those that draw, with everything they started.
    pub(super) fn drawing(all: &[(u32, u32, bool)]) -> BTreeSet<u32> {
        let mut found: BTreeSet<u32> = all.iter().filter(|p| p.2).map(|p| p.0).collect();
        loop {
            let more: Vec<u32> = all.iter().filter(|p| found.contains(&p.1) && !found.contains(&p.0)).map(|p| p.0).collect();
            if more.is_empty() {
                return found;
            }
            found.extend(more);
        }
    }

    /// Put what draws the wallpapers into a group of its own with a small share of the processors. Plasma starts
    /// them in its own group, which shares evenly with all programs of the user together: nice values count only
    /// inside a group. Without systemd everything stays as it is.
    pub fn small_share(small: bool) {
        let inside = |pid: &u32| std::fs::read_to_string(format!("/proc/{pid}/cgroup")).is_ok_and(|c| c.contains(SLICE));
        let all = processes();
        let new: Vec<u32> = if small { drawing(&all).into_iter().filter(|p| !inside(p)).collect() } else { Vec::new() };
        let share = if small { SHARE } else { 100 };
        let other = slice().and_then(|s| std::fs::read_to_string(s.join("cpu.weight")).ok()).is_some_and(|w| w.trim() != share.to_string());
        if new.is_empty() && !other {
            return;
        }
        if let Err(e) = move_to_slice(&new, share) {
            log::debug!("no small share for the wallpapers: {e:#}");
        }
    }

    fn move_to_slice(pids: &[u32], share: u64) -> anyhow::Result<()> {
        use zbus::zvariant::Value;
        let bus = match std::env::var("WALLKILN_SYSTEMD_BUS") {
            Ok(address) => zbus::blocking::connection::Builder::address(address.as_str())?.build()?,
            Err(_) => zbus::blocking::Connection::session()?,
        };
        let manager =
            zbus::blocking::Proxy::new(&bus, "org.freedesktop.systemd1", "/org/freedesktop/systemd1", "org.freedesktop.systemd1.Manager")?;
        if !pids.is_empty() {
            let name = format!("wallkiln-drawing-{}-{}.scope", std::process::id(), pids[0]);
            let what = vec![
                ("PIDs", Value::from(pids.to_vec())),
                ("Slice", Value::from(SLICE)),
                ("Description", Value::from("WallKiln wallpapers")),
                // Gone with the last of them, also when it crashed.
                ("CollectMode", Value::from("inactive-or-failed")),
            ];
            let none: Vec<(&str, Vec<(&str, Value)>)> = Vec::new();
            let _: zbus::zvariant::OwnedObjectPath = manager.call("StartTransientUnit", &(name.as_str(), "fail", what, none))?;
        }
        let _: () = manager.call("SetUnitProperties", &(SLICE, true, vec![("CPUWeight", Value::from(share))]))?;
        Ok(())
    }

    pub fn power() -> Power {
        Power { battery: on_battery(Path::new("/sys/class/power_supply")), saver: saver().unwrap_or(false) }
    }

    /// A battery of the computer itself, and no plug with power.
    pub(super) fn on_battery(supply: &Path) -> bool {
        let all: Vec<PathBuf> = std::fs::read_dir(supply).into_iter().flatten().flatten().map(|e| e.path()).collect();
        let says = |at: &Path, file: &str, what: &str| std::fs::read_to_string(at.join(file)).is_ok_and(|s| s.trim() == what);
        let own = |at: &PathBuf| !says(at, "scope", "Device");
        let battery = all.iter().filter(|a| own(a)).any(|a| says(a, "type", "Battery") && says(a, "status", "Discharging"));
        let plug = all.iter().filter(|a| own(a)).any(|a| !says(a, "type", "Battery") && says(a, "online", "1"));
        battery && !plug
    }

    /// The power profile chosen in Plasma.
    fn saver() -> Option<bool> {
        static BUS: std::sync::OnceLock<Option<zbus::blocking::Connection>> = std::sync::OnceLock::new();
        let bus = BUS.get_or_init(|| zbus::blocking::Connection::system().ok()).as_ref()?;
        let name = "net.hadess.PowerProfiles";
        let service = zbus::blocking::Proxy::new(bus, name, "/net/hadess/PowerProfiles", name).ok()?;
        Some(service.get_property::<String>("ActiveProfile").ok()? == "power-saver")
    }
}

#[cfg(windows)]
mod system {
    use super::{Load, Power};

    pub struct Meter {
        load: crate::system::Load,
        own: Option<(std::time::Instant, u64)>,
    }

    impl Meter {
        pub fn new() -> Self {
            Meter { load: crate::system::Load::start(), own: None }
        }

        pub fn look(&mut self) -> Option<Load> {
            let value = self.load.now()?.1;
            let number = |key: &str| value[key].as_u64().unwrap_or(0) as f64;
            let now = (std::time::Instant::now(), crate::win::drawing_time());
            let last = self.own.replace(now)?;
            let cores = std::thread::available_parallelism().map_or(1, usize::from) as f64;
            // In steps of 100 ns.
            let own = now.1.saturating_sub(last.1) as f64 / 1e7 / (now.0 - last.0).as_secs_f64() / cores * 100.0;
            Some(Load { others: (number("cpu") - own).clamp(0.0, 100.0) as u32, graphics: number("gpu") as u32 })
        }
    }

    pub fn small_share(small: bool) {
        crate::win::small_share(small);
    }

    pub fn power() -> Power {
        let (battery, saver) = crate::win::power();
        Power { battery, saver }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(steps: &mut Steps, others: u32, graphics: u32, times: u32) -> u8 {
        (0..times).map(|_| steps.look(Load { others, graphics }, STILL)).last().unwrap()
    }

    #[test]
    fn a_free_computer_changes_nothing() {
        let mut steps = Steps::default();
        assert_eq!(run(&mut steps, 40, 60, 500), 0);
        // One busy moment is not work.
        assert_eq!(run(&mut steps, 100, 100, 1), 0);
        assert_eq!(run(&mut steps, 20, 20, 1), 0);
    }

    #[test]
    fn they_step_back_in_steps_and_come_back() {
        let mut steps = Steps { since: 1000, ..Steps::default() };
        assert_eq!(run(&mut steps, 70, 0, 2), 1);
        assert_eq!(run(&mut steps, 90, 0, 2), 2);
        assert_eq!(run(&mut steps, 100, 0, 4), 2);
        assert_eq!(run(&mut steps, 100, 0, 1), 3);
        assert_eq!(run(&mut steps, 100, 0, 1000), 3);
        assert_eq!(run(&mut steps, 10, 0, 3), 2);
        assert_eq!(run(&mut steps, 10, 0, 6), 0);
    }

    #[test]
    fn a_wallpaper_too_heavy_for_the_card_does_not_go_back_and_forth() {
        let mut steps = Steps { since: 1000, ..Steps::default() };
        let (mut level, mut changes) = (0, 0);
        // Ten minutes: with all its pictures it fills the card, with half of them it does not.
        for _ in 0..300 {
            let now = steps.look(Load { others: 5, graphics: if level == 0 { 88 } else { 45 } }, STILL);
            changes += u32::from(now != level);
            level = now;
        }
        assert!(changes <= 12, "{changes} changes");
    }

    #[test]
    fn other_work_that_comes_and_goes_does_not_keep_them_slow() {
        let mut steps = Steps::default();
        for _ in 0..20 {
            run(&mut steps, 100, 0, 12);
            run(&mut steps, 10, 0, 4);
        }
        assert_eq!(run(&mut steps, 10, 0, 9), 0);
    }

    #[test]
    fn the_setting_is_the_limit() {
        let mut steps = Steps::default();
        for _ in 0..50 {
            steps.look(Load { others: 100, graphics: 100 }, 2);
        }
        assert_eq!(steps.level, 2);
        assert_eq!(steps.look(Load { others: 100, graphics: 100 }, 1), 1);
    }

    #[test]
    fn fewer_pictures_but_never_more_than_usual() {
        assert_eq!([0, 1, 2].map(|l| frames(l, 60)), [60, 30, 10]);
        assert_eq!([0, 1, 2].map(|l| frames(l, 30)), [30, 15, 10]);
        assert_eq!([0, 1, 2].map(|l| frames(l, 8)), [8, 8, 8]);
    }

    #[test]
    fn saving_energy_is_told_once() {
        let (plugged, battery) = (Power::default(), Power { battery: true, saver: false });
        assert!(notice(plugged, plugged).is_none());
        assert!(notice(plugged, battery).unwrap().1.contains("Plug it in"));
        assert!(notice(battery, battery).is_none());
        // Systems often turn the saver on a little later.
        assert!(notice(battery, Power { battery: true, saver: true }).is_none());
        assert!(notice(plugged, Power { battery: false, saver: true }).unwrap().1.contains("Turn it off"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn what_draws_is_found_with_its_children() {
        let all = [(1, 0, false), (5, 1, true), (6, 5, false), (7, 6, false), (8, 1, false)];
        assert_eq!(system::drawing(&all).into_iter().collect::<Vec<_>>(), [5, 6, 7]);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_mouse_has_a_battery_too() {
        let root = std::env::temp_dir().join(format!("wallkiln-ease-{}", std::process::id()));
        let put = |name: &str, files: &[(&str, &str)]| {
            std::fs::create_dir_all(root.join(name)).unwrap();
            files.iter().for_each(|(f, s)| std::fs::write(root.join(name).join(f), s).unwrap());
        };
        put("mouse", &[("type", "Battery\n"), ("scope", "Device\n"), ("status", "Discharging\n")]);
        assert!(!system::on_battery(&root));
        put("BAT0", &[("type", "Battery\n"), ("status", "Discharging\n")]);
        put("AC", &[("type", "Mains\n"), ("online", "0\n")]);
        assert!(system::on_battery(&root));
        put("AC", &[("online", "1\n")]);
        assert!(!system::on_battery(&root));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
