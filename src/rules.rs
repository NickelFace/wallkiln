// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! How to play a wallpaper that takes the mouse. The desktop shows this text
//! when asked (right click on the desktop, "How to Play").

use std::path::Path;

/// How the mouse reaches every live wallpaper, whatever it is.
const CONTROLS: &str = "Use the mouse on an empty part of the desktop: the wallpaper sees it move and \
                        sees the left button. Icons and windows keep their clicks.\n\n\
                        Right click on the desktop for Play (the game over the whole screen, \
                        with its own menu), Restart (back to the first screen), How to Play \
                        and Turn Off (it plays as a plain picture or video until turned on again).";

/// Rules written for wallpapers whose authors left none, by folder name.
const KNOWN: [(&str, &str); 2] = [
    (
        "sheep",
        "Sheep\n\n\
         Sheep graze in a meadow by a lake.\n\
         - Drag a sheep with the left button to carry it.\n\
         - Drop it in the lake and it is gone.\n\
         - Click the well in the middle of the meadow: it lights up blue and a new sheep comes out.",
    ),
    (
        "dino_run",
        "Dino Run\n\n\
         A dinosaur runs after the mouse.\n\
         - Move the mouse and it follows.\n\
         - Click on the dinosaur to make it jump.\n\
         - Run into coins to collect them: the score counts up.",
    ),
];

/// What the wallpaper in `folder` is and how to play it: its own `rules.txt`
/// when it has one, else what WallKiln knows of it, else its title.
pub fn about(folder: &Path) -> Option<String> {
    let own = std::fs::read_to_string(folder.join("rules.txt")).ok().map(|t| t.trim().to_owned()).filter(|t| !t.is_empty());
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let known = KNOWN.iter().find(|(n, _)| *n == name).map(|(_, t)| (*t).to_owned());
    let title = || {
        let project = std::fs::read_to_string(folder.join("project.json")).ok()?;
        let title = serde_json::from_str::<serde_json::Value>(&project).ok()?.get("title")?.as_str()?.trim().to_owned();
        (!title.is_empty()).then_some(title)
    };
    own.or(known).or_else(title)
}

/// The text the desktop shows: [`about`], then the controls every live
/// wallpaper shares.
pub fn for_folder(folder: &Path) -> String {
    match about(folder) {
        Some(about) => format!("{about}\n\n{CONTROLS}"),
        None => CONTROLS.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_come_from_the_folder_first() {
        let dir = std::env::temp_dir().join(format!("wallkiln-rules-{}", std::process::id()));
        let sheep = dir.join("sheep");
        std::fs::create_dir_all(&sheep).unwrap();
        assert!(for_folder(&sheep).starts_with("Sheep\n"));
        std::fs::write(sheep.join("rules.txt"), "Mine\n").unwrap();
        assert!(for_folder(&sheep).starts_with("Mine\n\n"));
        let other = dir.join("other");
        std::fs::create_dir_all(&other).unwrap();
        assert_eq!(for_folder(&other), CONTROLS);
        std::fs::write(other.join("project.json"), r#"{"title":"Tiles"}"#).unwrap();
        assert!(for_folder(&other).starts_with("Tiles\n\n"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
