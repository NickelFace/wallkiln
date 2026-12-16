// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! config.rs — User configuration for WallKiln.
//!
//! The config file lives at  ~/.config/wallkiln/config.toml
//! and is written by the Qt/QML picker or by hand.
//!
//! # Example config.toml
//! ```toml
//! [wallpaper]
//! type = "scene"
//! scene = "gradient"
//!
//! fps = 60
//! pause_on_fullscreen = true
//! ```

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ── Wallpaper type ────────────────────────────────────────────────────────────

/// What to display as the wallpaper.
///
/// • `Scene` – a procedural animated scene rendered by the GPU (no files needed).
/// • `Video` – a video file played back through mpv.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum WallpaperKind {
    /// Procedural GPU scene.
    Scene {
        /// Built-in scene name.  Currently supported: "gradient", "nebula".
        scene: String,
    },
    /// A Wallpaper Engine scene folder, composed into a still picture.
    Folder {
        path: PathBuf,
    },
    /// A video file (mp4, webm, …).
    Video {
        /// Absolute path to the video file.
        path: PathBuf,
    },
}

impl Default for WallpaperKind {
    fn default() -> Self {
        WallpaperKind::Scene {
            scene: "gradient".to_string(),
        }
    }
}

// ── Monitor override ─────────────────────────────────────────────────────────

/// Optional per-monitor wallpaper override.
/// If the list is empty the same wallpaper is shown on every monitor.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MonitorConfig {
    /// Wayland output name, e.g. "HDMI-A-1" or "eDP-1".
    pub output: String,
    /// Wallpaper for this specific monitor.
    pub wallpaper: WallpaperKind,
}

// ── Top-level config ─────────────────────────────────────────────────────────

/// Full wallpaper-engine configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Default wallpaper (used when no per-monitor override exists).
    #[serde(default)]
    pub wallpaper: WallpaperKind,

    /// Target frame-rate in Hz.
    #[serde(default = "default_fps")]
    pub fps: u32,

    /// Pause rendering when any window is fullscreen.
    /// Saves GPU power during gaming / video playback.
    #[serde(default = "default_true")]
    pub pause_on_fullscreen: bool,

    /// Play scene sounds and the sound track of videos. Off unless the user
    /// turns it on: a wallpaper that starts playing music surprises.
    #[serde(default)]
    pub sound: bool,

    /// PipeWire name of the output to play sound on; empty for the default one.
    #[serde(default)]
    pub sound_output: String,

    /// Per-monitor overrides (may be empty).
    #[serde(default)]
    pub monitors: Vec<MonitorConfig>,
}

fn default_fps() -> u32 {
    60
}
fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self {
            wallpaper: WallpaperKind::default(),
            fps: default_fps(),
            pause_on_fullscreen: true,
            sound: false,
            sound_output: String::new(),
            monitors: Vec::new(),
        }
    }
}

impl Config {
    // ── Persistence ──────────────────────────────────────────────────────────

    /// Load config from a TOML file, returning the default if the file is absent.
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            log::info!(
                "Config file not found at {}, using defaults.",
                path.display()
            );
            return Ok(Self::default());
        }
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config from {}", path.display()))?;
        let config: Self =
            toml::from_str(&text).with_context(|| format!("parsing {}", path.display()))?;
        Ok(config)
    }

    /// Save config to a TOML file, creating parent directories if needed.
    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("creating directory {}", dir.display()))?;
        }
        let text = toml::to_string_pretty(self).context("serializing config")?;
        std::fs::write(path, text)
            .with_context(|| format!("writing config to {}", path.display()))?;
        Ok(())
    }

    // ── Paths ─────────────────────────────────────────────────────────────────

    /// Returns  ~/.config/wallkiln/config.toml
    pub fn system_path() -> PathBuf {
        let base = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("wallkiln").join("config.toml")
    }

    /// Return the wallpaper for a specific Wayland output name,
    /// falling back to the default if no per-monitor entry matches.
    pub fn wallpaper_for(&self, output_name: &str) -> &WallpaperKind {
        self.monitors
            .iter()
            .find(|m| m.output == output_name)
            .map(|m| &m.wallpaper)
            .unwrap_or(&self.wallpaper)
    }

    /// Shorthand: returns the name of the default scene (or "" for video).
    pub fn scene(&self) -> &str {
        match &self.wallpaper {
            WallpaperKind::Scene { scene } => scene.as_str(),
            WallpaperKind::Video { .. } | WallpaperKind::Folder { .. } => "",
        }
    }
}
