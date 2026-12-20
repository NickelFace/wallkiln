// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! standin.rs — WallKiln's own wallpapers that take the place of missing ones.
//!
//! A Wallpaper Engine preset has no files of its own: it names the Workshop
//! wallpaper it is made from. When that wallpaper is not on this computer, one
//! of the few original ones built into the program is used in its place
//! (`stands_for` in its project.json). They are no wallpapers of the library:
//! they are unpacked into a folder of their own and belong to the preset.

use std::path::{Path, PathBuf};

/// How `source` in project.json begins for a copy that earlier versions
/// installed into the library; the window no longer lists those.
pub const SOURCE: &str = "wallkiln:";

/// Whether `folder` is a copy of one, as earlier versions put them into the library.
pub fn is_one(folder: &std::path::Path) -> bool {
    crate::library::read_project(folder).is_ok_and(|p| p["source"].as_str().is_some_and(|s| s.starts_with(SOURCE)))
}

struct BuiltIn {
    id: &'static str,
    files: &'static [(&'static str, &'static [u8])],
}

static BUILT_IN: [BuiltIn; 2] = [
    BuiltIn {
        id: "rolling-clock",
        files: &[
            ("project.json", include_bytes!("../workshop/rolling-clock/project.json")),
            ("index.html", include_bytes!("../workshop/rolling-clock/index.html")),
            ("preview.png", include_bytes!("../workshop/rolling-clock/preview.png")),
        ],
    },
    BuiltIn {
        id: "sound-rings",
        files: &[
            ("project.json", include_bytes!("../workshop/sound-rings/project.json")),
            ("index.html", include_bytes!("../workshop/sound-rings/index.html")),
            ("preview.png", include_bytes!("../workshop/sound-rings/preview.png")),
        ],
    },
];

impl BuiltIn {
    fn file(&self, name: &str) -> Option<&'static [u8]> {
        self.files.iter().find(|(n, _)| *n == name).map(|(_, bytes)| *bytes)
    }

    fn project(&self) -> Option<serde_json::Value> {
        serde_json::from_slice(self.file("project.json")?).ok()
    }

    fn stands_for(&self, id: &str) -> bool {
        self.project().is_some_and(|p| crate::library::stands_for(&p).iter().any(|s| s == id))
    }
}

fn dir() -> Option<PathBuf> {
    // Tests must not write into the user's folders.
    if cfg!(test) {
        return Some(std::env::temp_dir().join(format!("wallkiln-stand-ins-{}", std::process::id())));
    }
    Some(dirs::data_local_dir()?.join("wallkiln/stand-ins"))
}

/// The folder of the built-in wallpaper that takes the place of Workshop
/// wallpaper `id`, unpacked when it is not there or comes from another version.
pub fn folder(id: &str) -> Option<PathBuf> {
    let built_in = BUILT_IN.iter().find(|b| b.stands_for(id))?;
    let folder = dir()?.join(built_in.id);
    match unpack(built_in, &folder) {
        Ok(()) => Some(folder),
        Err(e) => {
            log::warn!("cannot unpack {} into {}: {e}", built_in.id, folder.display());
            None
        }
    }
}

fn unpack(built_in: &BuiltIn, folder: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(folder)?;
    for (name, bytes) in built_in.files {
        let file = folder.join(name);
        // Asked often (every look at a preset): written only when it differs.
        let same = std::fs::metadata(&file).is_ok_and(|m| m.len() == bytes.len() as u64) && std::fs::read(&file).is_ok_and(|b| b == *bytes);
        if !same {
            std::fs::write(&file, bytes)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_wallpapers_are_complete() {
        for b in &BUILT_IN {
            let project = b.project().unwrap();
            assert!(project["title"].as_str().is_some_and(|t| !t.is_empty()), "{}", b.id);
            assert!(!crate::library::stands_for(&project).is_empty(), "{}", b.id);
            assert_eq!(crate::library::project_kind(&project), "web", "{}", b.id);
            assert!(image::load_from_memory(b.file("preview.png").unwrap()).is_ok(), "{}", b.id);
        }
    }

    #[test]
    fn a_preset_uses_what_is_built_in_without_installing_it() {
        let tmp = std::env::temp_dir().join(format!("wallkiln-stand-in-preset-{}", std::process::id()));
        let preset = tmp.join("Clock");
        std::fs::create_dir_all(&preset).unwrap();
        std::fs::write(preset.join("project.json"), r#"{"dependency":"1373816444","preset":{"schemecolor":"1 0 0"}}"#).unwrap();

        let (base, values) = crate::library::resolve_preset(&preset);
        assert_eq!(base, folder("1373816444").unwrap());
        assert!(base.join("index.html").is_file());
        assert_eq!(values["schemecolor"], "1 0 0");
        assert_eq!(crate::library::missing_dependency(&preset), None);
        // Nothing was put beside the preset, where the library would list it.
        assert_eq!(std::fs::read_dir(&tmp).unwrap().count(), 1);

        // The real wallpaper goes before what stands in for it.
        let real = tmp.join("zz-real");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("project.json"), r#"{"type":"web","file":"index.html","workshopid":"1373816444"}"#).unwrap();
        assert_eq!(crate::library::resolve_preset(&preset).0, real);

        // A wallpaper nothing stands in for stays missing.
        std::fs::write(preset.join("project.json"), r#"{"dependency":"42","preset":{}}"#).unwrap();
        assert_eq!(crate::library::missing_dependency(&preset).as_deref(), Some("42"));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_changed_file_is_written_again() {
        let folder = folder("1081733658").unwrap();
        std::fs::write(folder.join("index.html"), "old").unwrap();
        let again = super::folder("1081733658").unwrap();
        assert_eq!(std::fs::read(again.join("index.html")).unwrap(), BUILT_IN[1].file("index.html").unwrap());
    }
}
