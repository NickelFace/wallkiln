// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! hotkeys.rs — keys that work in every program (`[[hotkeys]]`): pause, sound, the next wallpaper, a wallpaper,
//! a playlist, a profile. The tray takes them: on Plasma from KGlobalAccel, which also lists them in System
//! Settings → Shortcuts, where keys can be chosen; on Windows with `RegisterHotKey`. Each does what a command of
//! `wallkiln` does.

use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Hotkey {
    /// One of [`ACTIONS`].
    pub action: String,
    /// The folder of the wallpaper, or the name of the playlist (empty: the main one) or of the profile.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    /// As `Ctrl+Alt+P`. Empty on Plasma: as chosen in System Settings.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub keys: String,
}

/// What a key can do; the first [`ALWAYS`] need no target.
pub const ACTIONS: [&str; 6] = ["pause", "mute", "next", "wallpaper", "playlist", "profile"];
pub const ALWAYS: usize = 3;

impl Hotkey {
    /// The name of an action in the window's language.
    pub fn name_of(action: &str) -> &'static str {
        match action {
            "pause" => t!("Pause or play"),
            "mute" => t!("Sound on or off"),
            "next" => t!("Next wallpaper"),
            "wallpaper" => t!("Show a wallpaper"),
            "playlist" => t!("Take a playlist"),
            _ => t!("Take a profile"),
        }
    }

    /// The arguments of `wallkiln` that do the same; also what can be given to a shortcut of the system.
    pub fn arguments(&self) -> Option<Vec<String>> {
        let target = || (!self.target.is_empty()).then(|| self.target.clone());
        let all = match self.action.as_str() {
            "pause" => vec!["pause".into(), "--toggle".into()],
            "mute" => vec!["mute".into(), "--toggle".into()],
            "next" => vec!["next".into()],
            "wallpaper" => vec!["run".into(), target()?],
            "playlist" => vec!["playlist".into(), target().unwrap_or_else(|| "main".into())],
            "profile" => vec!["profile".into(), target()?],
            _ => return None,
        };
        Some(all)
    }

    /// Its line for a shell.
    pub fn command(&self) -> Option<String> {
        let quoted = |a: &String| {
            let plain = !a.is_empty() && a.chars().all(|c| c.is_alphanumeric() || "-_./".contains(c));
            if plain {
                a.clone()
            } else {
                format!("'{}'", a.replace('\'', r"'\''"))
            }
        };
        Some(format!("wallkiln {}", self.arguments()?.iter().map(quoted).collect::<Vec<_>>().join(" ")))
    }

    /// Tells one from another in the system's lists.
    fn id(&self) -> String {
        if self.target.is_empty() {
            self.action.clone()
        } else {
            format!("{}:{}", self.action, self.target)
        }
    }

    #[cfg(target_os = "linux")]
    fn label(&self) -> String {
        let name = Self::name_of(&self.action);
        if self.target.is_empty() {
            return name.to_owned();
        }
        let target = if self.action == "wallpaper" { crate::gui::title_of(Path::new(&self.target)) } else { self.target.clone() };
        format!("{name}: {target}")
    }

    fn run(&self) {
        // A wallpaper goes over all monitors if the one before did.
        if self.action == "wallpaper" {
            if !self.target.is_empty() {
                crate::traymenu::apply(Path::new(&self.target));
            }
            return;
        }
        let Some(arguments) = self.arguments() else { return };
        // Not in the caller's thread: a scene may take a while to render.
        std::thread::spawn(move || match std::process::Command::new(crate::desktop::executable()).args(&arguments).status() {
            Ok(status) if status.success() => {}
            Ok(status) => log::warn!("wallkiln {}: {status}", arguments.join(" ")),
            Err(e) => log::warn!("starting wallkiln: {e}"),
        });
    }
}

// ── Keys ──────────────────────────────────────────────────────────────────────

/// A key with what is held with it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Chord {
    ctrl: bool,
    alt: bool,
    shift: bool,
    meta: bool,
    /// The number Qt has for the key, and Windows' own.
    qt: u32,
    vk: u32,
}

/// The names keys are written with, and their numbers.
const NAMED: [(&str, u32, u32); 11] = [
    ("space", 0x20, 0x20),
    ("insert", 0x0100_0006, 0x2D),
    ("home", 0x0100_0010, 0x24),
    ("end", 0x0100_0011, 0x23),
    ("left", 0x0100_0012, 0x25),
    ("up", 0x0100_0013, 0x26),
    ("right", 0x0100_0014, 0x27),
    ("down", 0x0100_0015, 0x28),
    ("pageup", 0x0100_0016, 0x21),
    ("pagedown", 0x0100_0017, 0x22),
    ("pause", 0x0100_0008, 0x13),
];

impl Chord {
    /// `Ctrl+Alt+P`, `Meta+F5`. A letter or a digit needs Ctrl, Alt or Meta, or it could not be typed any more.
    pub fn read(text: &str) -> Option<Chord> {
        let mut chord = Chord { ctrl: false, alt: false, shift: false, meta: false, qt: 0, vk: 0 };
        for part in text.split('+').map(|p| p.trim().to_lowercase()) {
            let held = match part.as_str() {
                "ctrl" | "control" => &mut chord.ctrl,
                "alt" => &mut chord.alt,
                "shift" => &mut chord.shift,
                "meta" | "win" | "super" => &mut chord.meta,
                key => {
                    // One key only.
                    if chord.qt != 0 {
                        return None;
                    }
                    let mut letters = key.chars();
                    let one = letters.next().filter(|c| c.is_ascii_alphanumeric() && letters.next().is_none());
                    let function = key.strip_prefix('f').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=12).contains(n));
                    (chord.qt, chord.vk) = if let Some(c) = one {
                        let code = u32::from(c.to_ascii_uppercase());
                        (code, code)
                    } else if let Some(n) = function {
                        (0x0100_0030 + n - 1, 0x70 + n - 1)
                    } else {
                        let named = NAMED.iter().find(|(name, _, _)| *name == key)?;
                        (named.1, named.2)
                    };
                    continue;
                }
            };
            *held = true;
        }
        let function = (0x0100_0030..0x0100_003C).contains(&chord.qt);
        (chord.qt != 0 && (function || chord.ctrl || chord.alt || chord.meta)).then_some(chord)
    }

    /// As Qt holds a key with its modifiers in one number.
    #[cfg(any(target_os = "linux", test))]
    fn for_qt(self) -> i32 {
        let flags = [(self.shift, 0x0200_0000u32), (self.ctrl, 0x0400_0000), (self.alt, 0x0800_0000), (self.meta, 0x1000_0000)];
        flags.iter().filter(|f| f.0).fold(self.qt, |all, f| all | f.1) as i32
    }

    /// The modifiers and the key of `RegisterHotKey`.
    #[cfg(any(windows, test))]
    fn for_windows(self) -> (u32, u32) {
        let flags = [(self.alt, 1), (self.ctrl, 2), (self.shift, 4), (self.meta, 8)];
        (flags.iter().filter(|f| f.0).fold(0, |all, f| all | f.1), self.vk)
    }
}

/// The keys chosen in System Settings for a playlist stay with it under its new name.
pub fn renamed_playlist(old: &str, new: &str) {
    #[cfg(target_os = "linux")]
    if let Err(e) = linux::renamed_playlist(old, new) {
        log::debug!("the shortcut of the playlist was not moved: {e}");
    }
    #[cfg(not(target_os = "linux"))]
    let _ = (old, new);
}

/// What the tray takes: the actions without a target always, so that they can be chosen in the system's
/// settings, and what the settings name. Of two lines for the same thing the first counts.
fn wanted(set: &[Hotkey]) -> Vec<Hotkey> {
    let mut all: Vec<Hotkey> = Vec::new();
    let always = ACTIONS[..ALWAYS].iter().map(|a| Hotkey { action: (*a).to_owned(), ..Hotkey::default() });
    for key in set.iter().filter(|k| k.arguments().is_some()).cloned().chain(always) {
        if !all.iter().any(|k| k.id() == key.id()) {
            all.push(key);
        }
    }
    all
}

// ── Plasma: KGlobalAccel ──────────────────────────────────────────────────────

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use zbus::blocking::{Connection, Proxy};

    const SERVICE: &str = "org.kde.kglobalaccel";
    const COMPONENT: &str = "wallkiln";
    // Flags of `setShortcutKeys`: the program is there; take these keys, whatever was kept.
    const PRESENT: u32 = 2;
    const OURS: u32 = 4;

    /// What was told last.
    static TOLD: std::sync::Mutex<Vec<Hotkey>> = std::sync::Mutex::new(Vec::new());

    fn action_id(key: &Hotkey) -> [String; 4] {
        [COMPONENT.into(), key.id(), "WallKiln".into(), key.label()]
    }

    fn accel(bus: &Connection) -> zbus::Result<Proxy<'static>> {
        Proxy::new(bus, SERVICE, "/kglobalaccel", "org.kde.KGlobalAccel")
    }

    fn register(bus: &Connection, key: &Hotkey, had_keys: bool) -> zbus::Result<()> {
        let accel = accel(bus)?;
        let id = action_id(key);
        accel.call_method("doRegister", &(&id[..],))?;
        let chord = Chord::read(&key.keys);
        if chord.is_none() && !key.keys.is_empty() {
            log::warn!("{}: {} is no key that can be taken", key.id(), key.keys);
        }
        // A `QKeySequence` is four keys pressed one after the other.
        let keys: Vec<(Vec<i32>,)> = chord.map(|c| (vec![c.for_qt(), 0, 0, 0],)).into_iter().collect();
        // Without keys of our own those of System Settings stay; ones taken out of the window go.
        let flags = if chord.is_some() || had_keys { PRESENT | OURS } else { PRESENT };
        let got: Vec<(Vec<i32>,)> = accel.call("setShortcutKeys", &(&id[..], &keys, flags))?;
        if chord.is_some_and(|c| !got.iter().any(|k| k.0.first() == Some(&c.for_qt()))) {
            log::warn!("{}: {} is taken by another program", key.id(), key.keys);
        }
        Ok(())
    }

    /// System Settings keeps its keys by the id, which has the name of the playlist in it.
    pub fn renamed_playlist(old: &str, new: &str) -> zbus::Result<()> {
        let key = |name: &str| Hotkey { action: "playlist".to_owned(), target: name.to_owned(), keys: String::new() };
        let (old, new) = (key(old), key(new));
        // Never the user's shortcuts while something is tried out.
        #[cfg(debug_assertions)]
        if std::env::var_os("WALLKILN_TEST_CONFIG").is_some() {
            return Ok(());
        }
        let bus = Connection::session()?;
        let accel = accel(&bus)?;
        let keys: Vec<(Vec<i32>,)> = accel.call("shortcutKeys", &(&action_id(&old)[..],))?;
        if keys.iter().all(|k| k.0.iter().all(|&code| code == 0)) {
            return Ok(());
        }
        let _: bool = accel.call("unregister", &(COMPONENT, old.id()))?;
        let id = action_id(&new);
        accel.call_method("doRegister", &(&id[..],))?;
        let _: Vec<(Vec<i32>,)> = accel.call("setShortcutKeys", &(&id[..], &keys, PRESENT | OURS))?;
        // Free for the tray, which takes it when it reads the new name.
        accel.call_method("setInactive", &(&id[..],))?;
        Ok(())
    }

    fn tell(bus: &Connection, set: &[Hotkey]) -> zbus::Result<()> {
        let mut told = TOLD.lock().unwrap_or_else(|e| e.into_inner());
        let now = wanted(set);
        if *told == now {
            return Ok(());
        }
        for old in told.iter().filter(|o| !now.iter().any(|n| n.id() == o.id())) {
            let _: bool = accel(bus)?.call("unregister", &(COMPONENT, old.id()))?;
        }
        for key in &now {
            let before = told.iter().find(|o| o.id() == key.id());
            if before != Some(key) {
                register(bus, key, before.is_some_and(|b| !b.keys.is_empty()))?;
            }
        }
        *told = now;
        Ok(())
    }

    /// Run what the pressed key stands for, as the signals come.
    fn listen(bus: Connection) -> zbus::Result<()> {
        let component: zbus::zvariant::OwnedObjectPath = accel(&bus)?.call("getComponent", &(COMPONENT,))?;
        let component = Proxy::new(&bus, SERVICE, component, "org.kde.kglobalaccel.Component")?;
        for signal in component.receive_signal("globalShortcutPressed")? {
            let (_, action, _): (String, String, i64) = signal.body().deserialize()?;
            let told = TOLD.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|k| k.id() == action).cloned();
            if let Some(key) = told {
                log::info!("shortcut: {}", key.id());
                key.run();
            }
        }
        Ok(())
    }

    /// In the tray: keep the system's list as the settings are.
    pub fn watch() {
        let bus = match Connection::session() {
            Ok(bus) => bus,
            Err(e) => return log::warn!("no shortcuts: {e}"),
        };
        let mut listening = false;
        let mut said = false;
        loop {
            let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
            match tell(&bus, &config.hotkeys) {
                Ok(()) if !listening => {
                    listening = true;
                    let bus = bus.clone();
                    std::thread::spawn(move || {
                        if let Err(e) = listen(bus) {
                            log::warn!("no shortcuts: {e}");
                        }
                    });
                }
                Ok(()) => {}
                // A desktop without KGlobalAccel: said once.
                Err(e) if !said => {
                    said = true;
                    log::warn!("no shortcuts: {e}");
                }
                Err(_) => {}
            }
            std::thread::sleep(std::time::Duration::from_secs(3));
        }
    }

    /// The tray ends: its keys are free for other programs until the next one.
    pub fn stop() {
        let Ok(bus) = Connection::session() else { return };
        let Ok(accel) = accel(&bus) else { return };
        for key in TOLD.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            let _ = accel.call_method("setInactive", &(&action_id(key)[..],));
        }
    }
}

#[cfg(target_os = "linux")]
pub use linux::{stop, watch};

// ── Windows ───────────────────────────────────────────────────────────────────

/// The keys registered for the thread of the tray, whose message loop gets `WM_HOTKEY`.
#[cfg(windows)]
#[derive(Default)]
pub struct Registered {
    keys: Vec<Hotkey>,
    of: Vec<Hotkey>,
}

#[cfg(windows)]
impl Registered {
    pub fn refresh(&mut self, set: &[Hotkey]) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT};
        if self.of == set {
            return;
        }
        // SAFETY: keys of this thread, by our own numbers.
        unsafe {
            for n in 0..self.keys.len() {
                UnregisterHotKey(std::ptr::null_mut(), n as i32);
            }
            self.keys = wanted(set).into_iter().filter(|k| !k.keys.is_empty()).collect();
            for (n, key) in self.keys.iter().enumerate() {
                let Some((held, vk)) = Chord::read(&key.keys).map(Chord::for_windows) else {
                    log::warn!("{}: {} is no key that can be taken", key.id(), key.keys);
                    continue;
                };
                if RegisterHotKey(std::ptr::null_mut(), n as i32, held | MOD_NOREPEAT, vk) == 0 {
                    log::warn!("{}: {} is taken by another program", key.id(), key.keys);
                }
            }
        }
        self.of = set.to_vec();
    }

    /// `WM_HOTKEY` came with this number.
    pub fn pressed(&self, n: usize) {
        if let Some(key) = self.keys.get(n) {
            log::info!("shortcut: {}", key.id());
            key.run();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(action: &str, target: &str, keys: &str) -> Hotkey {
        Hotkey { action: action.into(), target: target.into(), keys: keys.into() }
    }

    #[test]
    fn keys_are_read_as_they_are_written() {
        let chord = Chord::read("Ctrl+Alt+P").unwrap();
        assert_eq!(chord.for_qt(), 0x0400_0000 | 0x0800_0000 | 0x50);
        assert_eq!(chord.for_windows(), (3, 0x50));
        assert_eq!(Chord::read("meta + shift + f5").unwrap().for_windows(), (12, 0x74));
        assert_eq!(Chord::read("F12").unwrap().for_qt(), 0x0100_003B);
        assert_eq!(Chord::read("Win+Right").unwrap().for_windows(), (8, 0x27));
        for bad in ["", "p", "Shift+P", "Ctrl", "Ctrl+P+Q", "Ctrl+F13", "Ctrl+nothing", "Home"] {
            assert_eq!(Chord::read(bad), None, "{bad}");
        }
    }

    #[test]
    fn each_action_is_a_command() {
        assert_eq!(key("pause", "", "").command().as_deref(), Some("wallkiln pause --toggle"));
        assert_eq!(key("playlist", "", "").command().as_deref(), Some("wallkiln playlist main"));
        assert_eq!(key("wallpaper", "/a b/it's", "").command().as_deref(), Some(r"wallkiln run '/a b/it'\''s'"));
        assert_eq!(key("wallpaper", "", "").command(), None);
        assert_eq!(key("fly", "", "").command(), None);
    }

    #[test]
    fn the_plain_actions_are_always_there() {
        let all = wanted(&[key("mute", "", "Ctrl+Alt+M"), key("profile", "Work", ""), key("profile", "", "")]);
        assert_eq!(all.iter().map(Hotkey::id).collect::<Vec<_>>(), ["mute", "profile:Work", "pause", "next"]);
        assert_eq!(all[0].keys, "Ctrl+Alt+M");
    }

    #[test]
    fn keys_are_kept_in_the_settings_file() {
        let hotkeys = vec![key("next", "", "Ctrl+Alt+N"), key("playlist", "Work", "")];
        let config = crate::config::Config { hotkeys, ..Default::default() };
        let text = toml::to_string_pretty(&config).unwrap();
        assert_eq!(toml::from_str::<crate::config::Config>(&text).unwrap().hotkeys, config.hotkeys, "{text}");
    }
}
