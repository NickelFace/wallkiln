// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! playback.rs — what the wallpapers do under other windows, on battery, while the displays sleep and while
//! another program is heard (`[playback]` of the settings). The rules for programs are in `programs.rs`.

use serde::{Deserialize, Serialize};

/// What is done with a wallpaper. The later one is the stronger: of several that hold, the strongest counts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    /// It plays on.
    #[default]
    Keep,
    /// It plays on without sound.
    Mute,
    /// It stands still on its last picture.
    Pause,
    /// What plays it ends and its memory is free; its last picture stays.
    Stop,
}

impl Action {
    /// The word of the settings file.
    pub fn word(self) -> &'static str {
        match self {
            Action::Keep => "keep",
            Action::Mute => "mute",
            Action::Pause => "pause",
            Action::Stop => "stop",
        }
    }
}

fn pause() -> Action {
    Action::Pause
}
fn fade() -> u32 {
    500
}

/// `[playback]`. What is not written is as WallKiln did before these could be chosen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playback {
    /// Another window has the keyboard.
    pub focused: Action,
    /// A maximized window, or a full-screen one, covers the screen.
    #[serde(default = "pause")]
    pub maximized: Action,
    #[serde(default = "pause")]
    pub fullscreen: Action,
    /// On battery. Not written: as `pause_on_battery` says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub battery: Option<Action>,
    /// The displays are switched off to save power. `Keep` unless chosen: noticing it has not been tried live.
    pub asleep: Action,
    /// A window counts for every screen, not only for the one it is on.
    pub all_screens: bool,
    /// Silent while another program plays sound.
    pub mute_for_audio: bool,
    /// Programs whose sound does not count.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub audio_except: Vec<String>,
    /// How long the sound takes to fade out and in, in milliseconds; 0: at once.
    #[serde(default = "fade")]
    pub fade_ms: u32,
}

impl Default for Playback {
    fn default() -> Self {
        Self {
            focused: Action::Keep,
            maximized: Action::Pause,
            fullscreen: Action::Pause,
            battery: None,
            asleep: Action::Keep,
            all_screens: false,
            mute_for_audio: false,
            audio_except: Vec::new(),
            fade_ms: fade(),
        }
    }
}

impl Playback {
    pub fn is_usual(&self) -> bool {
        *self == Self::default()
    }

    pub fn on_battery(&self, pause_on_battery: bool) -> Action {
        self.battery.unwrap_or(if pause_on_battery { Action::Pause } else { Action::Keep })
    }

    /// For the plugin of Plasma, which looks at the windows, the battery and the displays itself. `watch`: a rule
    /// for a program wants to be told of the windows.
    pub fn told(&self, pause_on_battery: bool, watch: bool) -> String {
        serde_json::json!({
            "focused": self.focused.word(),
            "maximized": self.maximized.word(),
            "fullscreen": self.fullscreen.word(),
            "battery": self.on_battery(pause_on_battery).word(),
            "asleep": self.asleep.word(),
            "all": self.all_screens,
            "fade": self.fade_ms,
            "watch": watch,
        })
        .to_string()
    }
}

/// What one screen's windows are like. Plasma's plugin looks at them itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[cfg(any(windows, test))]
pub struct Covering {
    pub focused: bool,
    pub maximized: bool,
    pub fullscreen: bool,
}

/// What a screen's wallpaper does now. `rule` is what a rule for a program says for this screen: it takes the
/// place of what the windows would say, so a rule may also keep a wallpaper playing under its program's window.
#[derive(Clone, Copy, Default)]
#[cfg(any(windows, test))]
pub struct Now {
    pub windows: Covering,
    pub rule: Option<Action>,
    pub user_paused: bool,
    pub battery: bool,
    pub locked: bool,
    pub asleep: bool,
    pub others_heard: bool,
}

#[cfg(any(windows, test))]
impl Now {
    pub fn action(&self, set: &Playback, pause_on_battery: bool) -> Action {
        let on = |yes: bool, action: Action| if yes { action } else { Action::Keep };
        let windows = self.rule.unwrap_or_else(|| {
            on(self.windows.focused, set.focused)
                .max(on(self.windows.maximized, set.maximized))
                .max(on(self.windows.fullscreen, set.fullscreen))
        });
        windows
            .max(on(self.user_paused || self.locked, Action::Pause))
            .max(on(self.battery, set.on_battery(pause_on_battery)))
            .max(on(self.asleep, set.asleep))
            .max(on(self.others_heard, Action::Mute))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_behave_as_before() {
        let config: crate::config::Config = toml::from_str("sound = true\npause_on_battery = false\n").unwrap();
        let set = &config.playback;
        assert!(set.is_usual());
        assert_eq!((set.maximized, set.fullscreen, set.focused), (Action::Pause, Action::Pause, Action::Keep));
        assert_eq!(set.on_battery(config.pause_on_battery), Action::Keep);
        assert_eq!(set.on_battery(true), Action::Pause);
        // Switched off displays change nothing until the user says so.
        assert_eq!(set.asleep, Action::Keep);
        // And nothing of it is written into a file that had nothing.
        assert!(!toml::to_string_pretty(&config).unwrap().contains("playback"));
    }

    #[test]
    fn a_table_written_in_part_keeps_the_rest_usual() {
        let config: crate::config::Config = toml::from_str("[playback]\nfocused = \"mute\"\nbattery = \"stop\"\n").unwrap();
        assert_eq!(config.playback.focused, Action::Mute);
        assert_eq!(config.playback.maximized, Action::Pause);
        assert_eq!(config.playback.fade_ms, 500);
        assert_eq!(config.playback.on_battery(false), Action::Stop);
    }

    #[test]
    fn the_strongest_condition_counts() {
        let set = Playback { focused: Action::Mute, fullscreen: Action::Stop, ..Playback::default() };
        let of = |now: Now| now.action(&set, true);
        assert_eq!(of(Now::default()), Action::Keep);
        let focused = Covering { focused: true, ..Covering::default() };
        assert_eq!(of(Now { windows: focused, ..Now::default() }), Action::Mute);
        assert_eq!(of(Now { windows: focused, battery: true, ..Now::default() }), Action::Pause);
        let full = Covering { fullscreen: true, focused: true, ..Covering::default() };
        assert_eq!(of(Now { windows: full, user_paused: true, ..Now::default() }), Action::Stop);
        // A rule takes the place of what the windows say, not of the rest.
        assert_eq!(of(Now { windows: full, rule: Some(Action::Keep), ..Now::default() }), Action::Keep);
        assert_eq!(of(Now { windows: full, rule: Some(Action::Keep), locked: true, ..Now::default() }), Action::Pause);
        assert_eq!(of(Now { others_heard: true, ..Now::default() }), Action::Mute);
    }

    #[test]
    fn the_plugin_is_told_in_words() {
        let told: serde_json::Value = serde_json::from_str(&Playback::default().told(false, true)).unwrap();
        assert_eq!(told["battery"], "keep");
        assert_eq!(told["maximized"], "pause");
        assert_eq!(told["asleep"], "keep");
        assert_eq!(told["watch"], true);
    }
}
