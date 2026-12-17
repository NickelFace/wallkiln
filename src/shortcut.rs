// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! shortcut.rs — what a scene's buttons open (settings of kind `usershortcut`).
//!
//! Only what the user chose in WallKiln is ever opened: the values a
//! wallpaper brings with it are somebody else's.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Values that steer the media player instead of opening something.
pub const MEDIA: [(&str, &str, &str); 3] = [
    ("media:play-pause", "Play or pause the music", "PlayPause"),
    ("media:next", "Next track", "Next"),
    ("media:previous", "Previous track", "Previous"),
];

/// An installed program.
#[derive(Clone, Debug, PartialEq)]
pub struct Program {
    pub name: String,
    pub file: PathBuf,
}

fn data_dirs() -> Vec<PathBuf> {
    let shared = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    let shared = if shared.is_empty() { "/usr/local/share:/usr/share".to_owned() } else { shared };
    dirs::data_dir().into_iter().chain(shared.split(':').filter(|d| !d.is_empty()).map(PathBuf::from)).collect()
}

/// A key of the `[Desktop Entry]` part of a `.desktop` file.
fn entry(text: &str, key: &str) -> Option<String> {
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[Desktop Entry]";
        } else if let Some(value) = line.strip_prefix(key).filter(|_| inside).and_then(|r| r.trim_start().strip_prefix('=')) {
            return Some(value.trim().to_owned());
        }
    }
    None
}

/// The programs of the application menu, by name.
pub fn programs() -> Vec<Program> {
    let mut seen = std::collections::HashSet::new();
    let mut list = Vec::new();
    for dir in data_dirs() {
        for file in std::fs::read_dir(dir.join("applications")).into_iter().flatten().flatten() {
            let path = file.path();
            // The user's own copy of an entry hides the system's.
            if path.extension().is_none_or(|e| e != "desktop") || !seen.insert(file.file_name()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            let hidden = ["NoDisplay", "Hidden"].iter().any(|k| entry(&text, k).as_deref() == Some("true"));
            if hidden || entry(&text, "Type").as_deref() != Some("Application") {
                continue;
            }
            list.extend(entry(&text, "Name").map(|name| Program { name, file: path }));
        }
    }
    list.sort_by_key(|p| p.name.to_lowercase());
    list
}

/// The picture of the program a shortcut opens, if there is one as pixels.
pub fn icon(value: &str) -> Option<PathBuf> {
    let icon = entry(&std::fs::read_to_string(Path::new(value).extension().filter(|e| *e == "desktop").map(|_| value)?).ok()?, "Icon")?;
    if Path::new(&icon).is_absolute() {
        return Some(PathBuf::from(icon)).filter(|p| p.is_file() && p.extension().is_none_or(|e| e != "svg"));
    }
    if icon.contains('/') {
        return None;
    }
    let dirs = data_dirs();
    let sizes = ["512x512", "256x256", "192x192", "128x128", "96x96", "64x64", "48x48"];
    let themed = sizes.iter().flat_map(|s| dirs.iter().map(move |d| d.join("icons/hicolor").join(s).join("apps")));
    themed.chain(dirs.iter().map(|d| d.join("pixmaps"))).map(|d| d.join(format!("{icon}.png"))).find(|p| p.is_file())
}

/// Open what the user chose: a program, a file, a folder, an address, or a
/// button of the media player.
pub fn open(value: &str) -> Result<()> {
    if let Some((_, _, what)) = MEDIA.iter().find(|m| m.0 == value) {
        return crate::media::control(what);
    }
    let run = |program: &str, arguments: &[&str]| {
        Command::new(program).args(arguments).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
    };
    let desktop = Path::new(value).extension().is_some_and(|e| e == "desktop");
    let mut child =
        if desktop { run("kioclient", &["exec", value]).or_else(|_| run("gio", &["launch", value])) } else { run("xdg-open", &[value]) }
            .with_context(|| format!("opening {value}"))?;
    // Waited for, so that no dead process stays behind.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_main_part_of_a_desktop_file_is_read() {
        let text =
            "[Desktop Entry]\nType=Application\nName = Files\nName[de]=Dateien\nIcon=files\n[Desktop Action new]\nName=New\nExec=x\n";
        assert_eq!(entry(text, "Name").as_deref(), Some("Files"));
        assert_eq!(entry(text, "Icon").as_deref(), Some("files"));
        assert_eq!(entry(text, "Exec"), None);
    }
}
