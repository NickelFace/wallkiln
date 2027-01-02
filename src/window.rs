// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! window.rs — a wallpaper in a window of its own, for recording it (Wallpaper Engine's "Play in window").
//! The desktop is not touched. On Plasma `wallkiln-play` shows it with the parts of the plugin (`Window.qml`);
//! on Windows it is drawn into a plain window by what draws it on the desktop (`win.rs`).

use crate::library;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

/// The size of the window without `--size`, in points of the display.
pub const USUAL: (u32, u32) = (1280, 720);

/// `1920x1080`, in pixels of the display.
pub fn size(text: &str) -> Result<(u32, u32), String> {
    let read = || {
        let (w, h) = text.trim().split_once(['x', 'X', '×'])?;
        let side = |s: &str| s.trim().parse().ok().filter(|n| (64..=8192).contains(n));
        Some((side(w)?, side(h)?))
    };
    read().ok_or_else(|| format!("{text} is not a size like 1920x1080 (each side 64 to 8192)"))
}

/// What there is to show.
pub enum Shown {
    /// A video, with the clock drawn over it (`clock::of_video`).
    Video {
        file: PathBuf,
        clock: Option<String>,
    },
    Picture(PathBuf),
    /// A scene, drawn live from this folder.
    Scene(PathBuf),
    /// A web page as prepared for showing, with its properties.
    Page {
        page: PathBuf,
        properties: String,
        /// WebView2 is told itself whether the page may use the internet.
        #[cfg(windows)]
        internet: bool,
    },
}

/// What the wallpaper the user picked (`original`: a folder, or a video file) is made of.
fn read(original: &Path, allow_internet: bool) -> Result<Shown> {
    if original.is_file() {
        return Ok(Shown::Video { file: original.canonicalize()?, clock: None });
    }
    let (folder, _) = library::resolve_preset(original);
    let project = library::read_project(&folder)?;
    let file = project["file"].as_str();
    let inside = |f: &str| library::inside(&folder, f);
    let video = |file: PathBuf| {
        let clock = crate::clock::of_video(&folder, &project);
        Shown::Video { file, clock }
    };
    match library::project_kind(&project).as_str() {
        "video" => {
            let named = file.and_then(inside);
            let found = || {
                let videos = |p: &PathBuf| p.extension().is_some_and(|e| ["mp4", "webm", "mkv"].iter().any(|v| e.eq_ignore_ascii_case(v)));
                std::fs::read_dir(&folder).ok()?.flatten().map(|e| e.path()).find(videos)
            };
            named.or_else(found).map(video).context("no video in this wallpaper's folder")
        }
        "scene" => Ok(Shown::Scene(original.canonicalize()?)),
        "web" => {
            let (page, properties, _internet) = crate::web_page(original, &folder, file, allow_internet)?;
            Ok(Shown::Page {
                page,
                properties,
                #[cfg(windows)]
                internet: _internet,
            })
        }
        "image" => {
            let picture = file.and_then(inside).context("the picture is missing or lies outside the wallpaper folder")?;
            Ok(Shown::Picture(picture.canonicalize()?))
        }
        "" => library::preset_video(&folder).map(video).context("the wallpaper this preset is made from is not here"),
        other => anyhow::bail!("'{other}' wallpapers cannot be shown"),
    }
}

/// Open the window and wait until it is closed.
pub fn open(original: &Path, size: Option<(u32, u32)>, allow_internet: bool) -> Result<()> {
    let shown = read(original, allow_internet)?;
    let title = crate::gui::title_of(&original.canonicalize().unwrap_or_else(|_| original.to_path_buf()));
    crate::plasma::window(original, &shown, &title, size)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_size_is_width_by_height() {
        assert_eq!(super::size("1920x1080"), Ok((1920, 1080)));
        assert_eq!(super::size(" 720 X 1280 "), Ok((720, 1280)));
        for bad in ["", "1920", "0x0", "32x900", "9000x100", "axb"] {
            assert!(super::size(bad).is_err(), "{bad}");
        }
    }
}
