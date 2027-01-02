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

/// What the wallpapers do while the computer is busy with other work (`ease.rs`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Busy {
    /// They play on as they are.
    Keep,
    /// Fewer pictures a second.
    Slow,
    /// Fewer, and none at all while the work takes everything.
    #[default]
    Still,
}

fn yes() -> bool {
    true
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
    /// Say so when they stand still to save energy.
    #[serde(default = "yes")]
    pub tell_saving: bool,
    /// While other programs need the computer.
    pub busy: Busy,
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
            tell_saving: true,
            busy: Busy::Still,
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

/// Whether windows hide a place together, all as left, top, right and bottom. The gaps between tiled windows do
/// not count (Cover.js has the same for Plasma).
#[cfg(any(windows, test))]
pub fn covered(place: [i32; 4], windows: &[[i32; 4]]) -> bool {
    let cut = windows.iter().map(|w| [place[0].max(w[0]), place[1].max(w[1]), place[2].min(w[2]), place[3].min(w[3])]);
    let cut: Vec<[i32; 4]> = cut.filter(|w| w[2] > w[0] && w[3] > w[1]).collect();
    // Cut at every edge, each piece is hidden whole or not at all.
    let edges = |a: usize, b: usize| cut.iter().flat_map(|w| [w[a], w[b]]).collect::<std::collections::BTreeSet<i32>>();
    let (xs, ys): (Vec<i32>, Vec<i32>) = (edges(0, 2).into_iter().collect(), edges(1, 3).into_iter().collect());
    let area = |w: i32, h: i32| i64::from(w) * i64::from(h);
    let mut hidden = 0;
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            if cut.iter().any(|w| w[0] <= x[0] && w[2] >= x[1] && w[1] <= y[0] && w[3] >= y[1]) {
                hidden += area(x[1] - x[0], y[1] - y[0]);
            }
        }
    }
    let all = area(place[2] - place[0], place[3] - place[1]);
    all > 0 && hidden * 100 >= all * 97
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
    /// The power saving mode of the system is on.
    pub saving: bool,
    /// The computer is so busy that they stand still.
    pub busy: bool,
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
            .max(on(self.user_paused || self.locked || self.busy, Action::Pause))
            .max(on(self.battery || self.saving, set.on_battery(pause_on_battery)))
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
        assert_eq!(of(Now { saving: true, ..Now::default() }), Action::Pause);
        assert_eq!(of(Now { busy: true, ..Now::default() }), Action::Pause);
    }

    #[test]
    fn windows_hide_a_screen_together() {
        let screen = [0, 0, 1000, 500];
        assert!(!covered(screen, &[]));
        assert!(!covered(screen, &[[0, 0, 500, 500]]));
        assert!(covered(screen, &[[0, 0, 500, 500], [505, 0, 1200, 500]]));
        // One over the other, and both beside it.
        assert!(!covered(screen, &[[0, 0, 600, 500], [100, 0, 700, 500]]));
        assert!(!covered(screen, &[[1000, 0, 2000, 500], [-900, 0, 0, 500]]));
        // Four, each in a corner, and one over the cross between them.
        let corners = [[0, 0, 400, 200], [600, 0, 1000, 200], [0, 300, 400, 500], [600, 300, 1000, 500]];
        assert!(!covered(screen, &corners));
        assert!(covered(screen, &[&corners[..], &[[400, 0, 600, 500], [0, 200, 1000, 300]]].concat()));
        assert!(!covered([0, 0, 0, 0], &[screen]));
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
