// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! win_plasma.rs — the calls of `plasma.rs`, for Windows.
//!
//! The rest of the program asks "Plasma" to show a picture or a video. On
//! Windows the request is written down for the tray process (`win.rs`), which
//! keeps a window behind the desktop icons on every monitor and plays the file
//! there with mpv.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// Which monitor to change; unset means all of them.
static SCREEN: OnceLock<u32> = OnceLock::new();

pub fn set_target_screen(screen: u32) {
    let _ = SCREEN.set(screen);
}

/// Windows always has a desktop to show videos on.
pub fn is_plasma() -> bool {
    true
}

/// `canonicalize` on Windows gives `\\?\C:\…`, which some programs do not read.
pub(crate) fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => PathBuf::from(format!(r"\\{rest}")),
        None => PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text)),
    }
}

fn show(file: &Path) -> Result<()> {
    let file = file.canonicalize().with_context(|| format!("no file at {}", file.display()))?;
    crate::win::set_shown(SCREEN.get().copied(), &plain(&file))?;
    crate::win::ensure_host();
    Ok(())
}

/// Show a still picture.
pub fn apply_image(image: &Path) -> Result<()> {
    show(image)
}

/// The Windows player does not pause yet.
pub fn set_pauses(_battery: bool, _lock: bool) -> Result<()> {
    Ok(())
}

/// New settings for the pages on the desktop: the tray process notices the
/// file change and hands them over.
pub fn set_web_properties(properties: &str) -> Result<()> {
    for page in crate::win::shown_files() {
        if page.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm")) {
            std::fs::write(crate::win::settings_file(&page), properties)?;
        }
    }
    Ok(())
}

/// Windows has no plugin that waits for a restart.
pub fn plugin_waits_for_restart() -> bool {
    false
}

pub fn restart_plasma() -> Result<()> {
    Ok(())
}

/// Stop WallKiln's wallpaper, so Windows' own shows again.
pub fn restore_previous(screen: Option<u32>) -> Result<bool> {
    crate::win::clear_shown(screen)
}

/// Scenes are not drawn live on Windows: they always play as videos.
pub fn live_ready() -> bool {
    false
}

pub fn web_guard_ready() -> bool {
    false
}

pub fn use_live_module() -> Result<bool> {
    Ok(false)
}

/// Play a video. A scene that reacts to sound (`_live`) plays as its video.
pub fn apply_video(video: &Path, overlay: Option<&str>, sound: Option<&str>, _live: Option<&Path>) -> Result<bool> {
    if overlay.is_some() {
        log::info!("the clock of this scene is not drawn on Windows yet");
    }
    if sound.is_some() {
        log::info!("the sounds of this scene are not played on Windows yet");
    }
    show(video)?;
    Ok(true)
}

/// Sounds are not played on Windows yet, so there is nothing to change.
pub fn set_sound(_on: bool, _output: &str) -> Result<()> {
    Ok(())
}

pub fn sound_outputs() -> Vec<(String, String)> {
    Vec::new()
}

/// Show a page (prepared by `web::prepare`) in WebView2, with its settings
/// written beside it for the tray process.
pub fn apply_web(page: &Path, properties: &str) -> Result<bool> {
    std::fs::write(crate::win::settings_file(page), properties).context("writing the settings of the page")?;
    show(page)?;
    Ok(true)
}

/// Pages hear the sound on Windows (WASAPI loopback in the tray process).
pub fn web_sound_ready() -> bool {
    true
}

/// `file:///C:/…` URL with every unusual byte percent-encoded.
pub(crate) fn file_url(path: &Path) -> String {
    let mut url = String::from("file:///");
    for &b in plain(path).to_string_lossy().replace('\\', "/").as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// One monitor, numbered from the left.
#[derive(Debug, Clone)]
pub struct Screen {
    pub index: u32,
    pub label: String,
}

pub fn screens() -> Vec<Screen> {
    crate::win::monitors()
        .iter()
        .enumerate()
        .map(|(i, m)| Screen {
            index: i as u32,
            label: format!("Screen {} ({}x{} at {},{})", i + 1, m.right - m.left, m.bottom - m.top, m.left, m.top),
        })
        .collect()
}
