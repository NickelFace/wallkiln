// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! config.rs — User configuration for WallKiln.
//!
//! The config file lives at  ~/.config/wallkiln/config.toml
//! and is written by the Qt/QML picker or by hand.
//!
//! # Example config.toml
//! ```toml
//! sound = true
//! ```

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ── Top-level config ─────────────────────────────────────────────────────────

/// Full wallpaper-engine configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// The folder of the library, when the user chose another one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library: Option<PathBuf>,

    /// Where Discover finds its wallpapers, when it is another place.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub catalogue: Option<String>,

    /// Play scene sounds and the sound track of videos. Off unless the user
    /// turns it on: a wallpaper that starts playing music surprises.
    #[serde(default)]
    pub sound: bool,

    /// Screens that stay silent while sound is on, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub muted_screens: Vec<u32>,

    /// PipeWire name of the output to play sound on; empty for the default one.
    #[serde(default)]
    pub sound_output: String,

    /// Frames per second of rendered scenes: 30 or 60.
    #[serde(default = "default_fps")]
    pub render_fps: u32,
    /// Give HDR scenes the wide glow Wallpaper Engine gives them with post-processing on Ultra.
    #[serde(default)]
    pub hdr_glow: bool,

    /// The longer side of rendered scenes, in pixels.
    #[serde(default = "default_size")]
    pub render_size: u32,

    /// Rendered scenes may take this many gigabytes; then the oldest go.
    #[serde(default = "default_cache")]
    pub video_cache_gb: u32,

    /// AI assistants may use WallKiln (`wallkiln mcp`). Off until the user says so.
    #[serde(default)]
    pub ai: bool,

    /// Folders they may take files from, and export to.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ai_folders: Vec<PathBuf>,

    /// Pause wallpapers while the computer runs on battery.
    #[serde(default = "yes")]
    pub pause_on_battery: bool,

    /// Pause wallpapers while the screen is locked.
    #[serde(default = "yes")]
    pub pause_on_lock: bool,

    /// How a new wallpaper takes the place of the old one (`transition::KINDS`, or "random"); empty: at once.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub transition: String,

    /// How long that lasts, in milliseconds.
    #[serde(default = "default_transition_ms")]
    pub transition_ms: u32,

    /// Minutes without the mouse and the keyboard after which the wallpapers come before all windows; 0: never.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub screensaver_minutes: u32,

    /// Screens that show their wallpaper as in a mirror, by number.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flipped_screens: Vec<u32>,

    /// Language of the window, the tray and the editor (`i18n::LANGUAGES`).
    #[serde(default = "default_language")]
    pub language: String,

    /// The lights of the keyboard and the case follow web wallpapers that
    /// ask for it, through OpenRGB. Off until the user says so.
    #[serde(default)]
    pub lights: bool,

    // ── Lights from scenes and videos (led.rs) ─────────────────────────────
    /// The screen whose scene or video colours the lights, by number.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub lights_screen: u32,
    /// How bright the lights are, in percent.
    #[serde(default = "default_brightness")]
    pub lights_brightness: u32,
    /// Stronger, brighter colours on the lights.
    #[serde(default)]
    pub lights_boost: bool,
    /// Wallpapers that leave the lights alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lights_off: Vec<PathBuf>,

    // ── Album covers (media.rs) ────────────────────────────────────────────
    /// Fetch the cover a player names by an https address.
    #[serde(default = "yes")]
    pub covers_online: bool,

    // ── Sound reaction (audio.rs) ──────────────────────────────────────────
    /// The device wallpapers listen to (a PulseAudio source; on Windows an
    /// endpoint id). Empty: what goes to the default output.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub audio_device: String,
    /// Bands quieter than this, in percent of the scale, count as silence.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub audio_threshold: u32,

    /// The user paused every wallpaper (`wallkiln pause`, the tray).
    #[serde(default)]
    pub paused: bool,

    /// Wallpapers that follow each other by the clock. After the values: it is a table.
    #[serde(default)]
    pub playlist: Playlist,

    /// What happens while a program runs; the first whose program runs counts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub programs: Vec<ProgramRule>,
}

/// While `program` runs the wallpapers pause, or `wallpaper` is shown instead.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProgramRule {
    /// The name of its file, with or without `.exe`.
    pub program: String,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wallpaper: Option<PathBuf>,
}

/// The wallpapers that take turns, and how often.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Playlist {
    /// Minutes one wallpaper stays; 0 changes them only on `wallkiln next`.
    #[serde(default)]
    pub minutes: u32,

    /// In any order instead of the order of the list.
    #[serde(default)]
    pub shuffle: bool,

    /// Folders of wallpapers, or videos.
    #[serde(default)]
    pub wallpapers: Vec<PathBuf>,

    /// Those for the night; `wallpapers` are for the day then.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub night: Vec<PathBuf>,

    /// How day and night are told apart. After the lists: it is a table.
    #[serde(default)]
    pub daynight: crate::daynight::DayNight,
}

impl Playlist {
    /// Whether the wallpapers for the night are the ones to take now.
    pub fn at_night(&self) -> bool {
        self.daynight.is_night() == Some(true)
    }

    /// The wallpapers of that part of the day which are still there. A part without any takes those of the other.
    pub fn of(&self, night: bool) -> Vec<PathBuf> {
        let there = |list: &[PathBuf]| -> Vec<PathBuf> { list.iter().filter(|p| p.exists()).cloned().collect() };
        let (first, second) = if night { (&self.night, &self.wallpapers) } else { (&self.wallpapers, &self.night) };
        let list = there(first);
        if list.is_empty() && self.daynight.by != crate::daynight::By::Off {
            there(second)
        } else {
            list
        }
    }
}

fn default_language() -> String {
    crate::i18n::DEFAULT.to_owned()
}

fn default_brightness() -> u32 {
    100
}
fn default_fps() -> u32 {
    30
}
fn default_size() -> u32 {
    1920
}
fn default_cache() -> u32 {
    2
}
fn is_zero(n: &u32) -> bool {
    *n == 0
}
fn default_transition_ms() -> u32 {
    1500
}
fn yes() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            library: None,
            catalogue: None,
            sound: false,
            muted_screens: Vec::new(),
            sound_output: String::new(),
            render_fps: default_fps(),
            hdr_glow: false,
            render_size: default_size(),
            video_cache_gb: default_cache(),
            ai: false,
            ai_folders: Vec::new(),
            pause_on_battery: true,
            pause_on_lock: true,
            transition: String::new(),
            transition_ms: default_transition_ms(),
            screensaver_minutes: 0,
            flipped_screens: Vec::new(),
            language: default_language(),
            lights: false,
            lights_screen: 0,
            lights_brightness: default_brightness(),
            lights_boost: false,
            lights_off: Vec::new(),
            covers_online: true,
            audio_device: String::new(),
            audio_threshold: 0,
            paused: false,
            playlist: Playlist::default(),
            programs: Vec::new(),
        }
    }
}

impl Config {
    // ── Persistence ──────────────────────────────────────────────────────────

    /// Load config from a TOML file, returning the default if the file is absent.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            log::info!("Config file not found at {}, using defaults.", path.display());
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path).with_context(|| format!("reading config from {}", path.display()))?;
        let config: Self = toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        Ok(config)
    }

    /// Save config to a TOML file, creating parent directories if needed.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).with_context(|| format!("creating directory {}", dir.display()))?;
        }
        let text = toml::to_string_pretty(self).context("serializing config")?;
        std::fs::write(path, text).with_context(|| format!("writing config to {}", path.display()))?;
        Ok(())
    }

    // ── Paths ─────────────────────────────────────────────────────────────────

    /// Returns  ~/.config/wallkiln/config.toml
    pub fn system_path() -> PathBuf {
        // Trying things out must not change the user's settings.
        #[cfg(debug_assertions)]
        if let Some(path) = std::env::var_os("WALLKILN_TEST_CONFIG") {
            return path.into();
        }
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("wallkiln").join("config.toml")
    }
}
