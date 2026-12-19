// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! win_shortcut.rs — what a scene's buttons open on Windows (see `shortcut.rs`).
//!
//! Only what the user chose in WallKiln is ever opened: the values a
//! wallpaper brings with it are somebody else's.

use anyhow::{Context, Result};
use std::path::PathBuf;

/// Values that steer the media player instead of opening something.
pub const MEDIA: [(&str, &str, &str); 3] = [
    ("media:play-pause", "Play or pause the music", "PlayPause"),
    ("media:next", "Next track", "Next"),
    ("media:previous", "Previous track", "Previous"),
];

/// An installed program.
pub struct Program {
    pub name: String,
    pub file: PathBuf,
}

/// The shortcuts of the Start menu, by name.
pub fn programs() -> Vec<Program> {
    let menus = ["APPDATA", "ProgramData"].iter().filter_map(std::env::var_os);
    let mut waiting: Vec<(PathBuf, u32)> = menus.map(|d| (PathBuf::from(d).join("Microsoft/Windows/Start Menu/Programs"), 0)).collect();
    let mut list = Vec::new();
    while let Some((dir, depth)) = waiting.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth < 3 {
                    waiting.push((path, depth + 1));
                }
            } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
                let name = path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                list.push(Program { name, file: path });
            }
        }
    }
    list.sort_by_key(|p| p.name.to_lowercase());
    list
}

/// Open what the user chose: a program, a file, a folder, or a button of the
/// media player. Explorer opens it as a double click would.
pub fn open(value: &str) -> Result<()> {
    if let Some((_, _, what)) = MEDIA.iter().find(|m| m.0 == value) {
        return crate::media::control(what);
    }
    std::process::Command::new("explorer").arg(value).spawn().with_context(|| format!("opening {value}"))?;
    Ok(())
}
