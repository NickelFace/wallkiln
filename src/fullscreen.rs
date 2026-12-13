// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! fullscreen.rs — Detect when any window on the system is fullscreen.
//!
//! When a user plays a game or watches a video in fullscreen, the wallpaper
//! should pause to avoid wasting GPU resources.
//!
//! # Detection strategy
//!
//! On KDE Plasma 6 we query KWin's D-Bus interface:
//!   bus:  org.kde.KWin
//!   path: /KWin
//!   iface: org.kde.KWin
//!   method: queryWindowInfo  (returns current-window state)
//!
//! Alternatively we iterate the window list via the KDE Plasma window model.
//! For safety we also keep a simple 1-second poll timer so we never block.
//!
//! If the D-Bus call fails (e.g. not on KDE), we return `false` — the
//! wallpaper keeps running and the user loses no functionality.

use std::time::{Duration, Instant};

// How often we re-check KWin (seconds)
const POLL_SECS: u64 = 1;

/// Tracks fullscreen state and caches the result to avoid hammering D-Bus.
pub struct FullscreenDetector {
    last_check: Option<Instant>,
    cached:     bool,
}

impl Default for FullscreenDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl FullscreenDetector {
    pub fn new() -> Self {
        Self { last_check: None, cached: false }
    }

    /// Return true if at least one window is currently fullscreen.
    ///
    /// Uses a 1-second cache so the render loop can call this every frame
    /// without worrying about D-Bus overhead.
    pub fn any_fullscreen(&mut self) -> bool {
        let now = Instant::now();
        let needs_refresh = self.last_check
            .map(|t| now.duration_since(t) >= Duration::from_secs(POLL_SECS))
            .unwrap_or(true);

        if needs_refresh {
            self.cached = self.query_kwin();
            self.last_check = Some(now);
        }

        self.cached
    }

    /// Ask KWin via D-Bus whether any window is fullscreen.
    ///
    /// Returns `false` on any error — this keeps the wallpaper running even
    /// on compositors that don't expose this interface.
    fn query_kwin(&self) -> bool {
        // We use the dbus crate's blocking API (this runs in the main thread,
        // poll interval is 1 s so blocking for a few ms is acceptable).
        //
        // KWin exposes window information through its scripting API.
        // The simplest signal we can read without a persistent script is
        // the `clientList()` method on the `org.kde.KWin` interface:
        //
        //   dbus-send --session \
        //     --dest=org.kde.KWin /KWin \
        //     org.kde.KWin.clientList
        //
        // Each client ID can then be queried for `fullScreen` property.
        // Here we implement a lightweight version using `dbus-send` as a
        // subprocess so we don't need libdbus headers at build time.
        //
        // TODO: replace with native dbus crate once libdbus-dev is confirmed
        //       available; for now subprocess is reliable and readable.
        self.query_via_subprocess()
    }

    fn query_via_subprocess(&self) -> bool {
        // Ask KWin for the list of window IDs
        let ids_out = std::process::Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply",
                "--dest=org.kde.KWin",
                "/KWin",
                "org.kde.KWin.clientList",
            ])
            .output();

        let ids_out = match ids_out {
            Ok(o) => o,
            Err(_) => return false, // dbus-send not available
        };

        if !ids_out.status.success() {
            return false;
        }

        let ids_str = String::from_utf8_lossy(&ids_out.stdout);

        // Parse window IDs from the reply (array of uint32)
        // Reply looks like: array [ uint32 12  uint32 34  ... ]
        let window_ids: Vec<u64> = ids_str
            .split_whitespace()
            .filter(|s| s.chars().all(|c| c.is_ascii_digit()))
            .filter_map(|s| s.parse::<u64>().ok())
            .collect();

        // For each window, check the fullscreen property
        for wid in &window_ids {
            if self.window_is_fullscreen(*wid) {
                log::debug!("Window {wid} is fullscreen — pausing wallpaper");
                return true;
            }
        }

        false
    }

    fn window_is_fullscreen(&self, wid: u64) -> bool {
        let path = format!("/KWin/Window/{wid}");
        let out = std::process::Command::new("dbus-send")
            .args([
                "--session",
                "--print-reply",
                "--dest=org.kde.KWin",
                &path,
                "org.freedesktop.DBus.Properties.Get",
                "string:org.kde.kwin.Window",
                "string:fullScreen",
            ])
            .output();

        match out {
            Ok(o) if o.status.success() => {
                let s = String::from_utf8_lossy(&o.stdout);
                s.contains("true")
            }
            _ => false,
        }
    }
}
