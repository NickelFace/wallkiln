// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! config.rs — User configuration for WallKiln.
//!
//! The config file lives at  ~/.config/wallkiln/config.toml
//! and is written by the Qt/QML picker or by hand.
//!
//! # Example config.toml
//! ```toml
//! fps = 60
//! pause_on_fullscreen = true
//! ```

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

// ── Top-level config ─────────────────────────────────────────────────────────

/// Full wallpaper-engine configuration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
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
}

fn default_fps() -> u32 {
    60
}
fn default_true() -> bool {
    true
}

impl Default for Config {
    fn default() -> Self {
        Self { fps: default_fps(), pause_on_fullscreen: true, sound: false, sound_output: String::new() }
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
        let base = dirs::config_dir().unwrap_or_else(|| PathBuf::from("/tmp"));
        base.join("wallkiln").join("config.toml")
    }
}
