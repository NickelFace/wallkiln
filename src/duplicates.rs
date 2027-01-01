// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! duplicates.rs — each wallpaper is in the library once.
//!
//! After an import or a download, and once after the update that brought this,
//! the whole library is looked through. Of the wallpapers that are the same
//! (`storage::same_wallpaper`) one stays and the others go to the trash. What
//! is in use is never removed, and while it is not known what the screens
//! show, nothing is. Copies of what Steam has are left to Settings → Duplicates.

use anyhow::Result;
use std::path::{Path, PathBuf};

/// A copy that is one too many, and the one that stays.
#[derive(Clone, Debug, PartialEq)]
pub struct Second {
    pub path: PathBuf,
    pub kept: PathBuf,
}

/// Those of `folders` that are on a screen, in the playlist or were applied
/// last, and whether the screens could be asked.
pub fn in_use(folders: &[PathBuf]) -> (Vec<PathBuf>, bool) {
    let screens = crate::plasma::shown_anywhere();
    let config = crate::config::Config::load(&crate::config::Config::system_path());
    let known = screens.is_some() && config.is_ok();
    let mut screens = screens.unwrap_or_default();
    // What comes back when a program of the rules ends.
    screens.extend(crate::programs::held_text().map(|t| crate::editor::decode(&t)));
    let config = config.unwrap_or_default();
    let mut named = config.playlist.wallpapers;
    named.extend(config.playlist.night);
    named.extend(config.playlists.into_iter().flat_map(|l| l.wallpapers));
    named.extend(config.schedule.into_iter().filter_map(|s| s.wallpaper));
    named.extend(config.programs.into_iter().filter_map(|r| r.wallpaper));
    named.extend(crate::gui::last_applied());
    let used = folders.iter().filter(|f| {
        let id = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let listed = crate::mcp::Listed { folder: f.to_path_buf(), id, title: String::new() };
        named.contains(f) || screens.iter().any(|s| listed.is_shown_by(s))
    });
    (used.cloned().collect(), known)
}

/// Whether a second copy of this wallpaper may be one too many, and the work of
/// the editor it is.
fn candidate(folder: &Path) -> Option<Option<String>> {
    let project = crate::library::read_project(folder).ok()?;
    // Presets find what they are made from by the name of its folder.
    if !project["workshopid"].is_null() || folder.parent().is_some_and(|p| p.ends_with(crate::library::WE_FOLDER)) {
        return None;
    }
    Some(project["source"].as_str().filter(|s| s.starts_with(crate::editor::SOURCE)).map(str::to_owned))
}

/// All second copies among `folders` but those in use. What is in use stays
/// first, then what has settings of the user.
pub fn find(folders: &[PathBuf], used: &[PathBuf]) -> Vec<Second> {
    let mut all: Vec<_> = folders.iter().filter_map(|f| Some((f, candidate(f)?))).collect();
    all.sort_by_key(|(f, _)| (!used.contains(f), !crate::we::user_file(f).is_some_and(|s| s.is_file()), f.to_path_buf()));
    all.dedup_by(|a, b| a.0 == b.0);
    let mut kept: Vec<(&PathBuf, Option<String>)> = Vec::new();
    let mut found = Vec::new();
    for (folder, work) in all {
        // Two works of the editor are two, also while they still look the same.
        let same = |k: &&(&PathBuf, Option<String>)| {
            (k.1.is_none() || work.is_none() || k.1 == work) && crate::storage::same_wallpaper(k.0, folder)
        };
        match kept.iter().find(same) {
            Some(_) if used.contains(folder) => {}
            Some(k) => found.push(Second { path: folder.clone(), kept: k.0.clone() }),
            None => kept.push((folder, work)),
        }
    }
    found
}

/// Put the second copies in the library to the trash; `None` when it is not
/// known what is in use, so that nothing was done.
pub fn clean(root: &Path) -> Option<Vec<Second>> {
    clean_with(&crate::library::folders_of(root), in_use, crate::gui::move_to_trash)
}

fn clean_with(
    folders: &[PathBuf],
    in_use: impl Fn(&[PathBuf]) -> (Vec<PathBuf>, bool),
    trash: impl Fn(&Path) -> Result<()>,
) -> Option<Vec<Second>> {
    let (used, true) = in_use(folders) else { return None };
    let mut found = find(folders, &used);
    if found.is_empty() {
        return Some(found);
    }
    // Comparing takes a while: something may have been applied meanwhile.
    let (used, true) = in_use(folders) else { return None };
    found.retain(|s| {
        if used.contains(&s.path) || !s.kept.join("project.json").is_file() {
            return false;
        }
        let done = crate::catalogue::take_origin(&s.kept, &s.path).and_then(|_| trash(&s.path));
        match &done {
            Ok(()) => log::info!("{} is the same as {}: put into the trash", s.path.display(), s.kept.display()),
            Err(e) => log::warn!("{} stays: {e:#}", s.path.display()),
        }
        done.is_ok()
    });
    Some(found)
}

/// `folder`, or the copy that stayed when it was removed.
pub fn now_at(folder: PathBuf, removed: &[Second]) -> PathBuf {
    removed.iter().find(|s| s.path == folder).map_or(folder, |s| s.kept.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A library with wallpapers: folder, page, and what else project.json says.
    fn library(name: &str, wallpapers: &[(&str, &str, serde_json::Value)]) -> (PathBuf, Vec<PathBuf>) {
        let root = std::env::temp_dir().join(format!("wallkiln-duplicates-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (folder, page, more) in wallpapers {
            let folder = root.join(folder);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("w.html"), page).unwrap();
            let mut project = serde_json::json!({"title": "A", "type": "web", "file": "w.html"});
            project.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            std::fs::write(folder.join("project.json"), project.to_string()).unwrap();
        }
        let folders = wallpapers.iter().map(|w| root.join(w.0)).collect();
        (root, folders)
    }

    #[test]
    fn second_copies_go_and_what_is_in_use_stays() {
        let none = serde_json::json!({});
        let mark = serde_json::json!({"catalogue": {"id": "a", "version": 3}});
        let (root, all) = library("go", &[("A", "a", mark), ("A-2", "a", none.clone()), ("A-3", "a", none.clone()), ("B", "b", none)]);
        let delete = |p: &Path| Ok(std::fs::remove_dir_all(p)?);
        // Not known what the screens show: nothing happens.
        assert_eq!(clean_with(&all, |_| (vec![], false), delete), None);
        assert!(all.iter().all(|f| f.is_dir()));

        // Two are in use: both stay, the third goes and leaves its mark.
        let used = vec![all[1].clone(), all[2].clone()];
        let removed = clean_with(&all, |_| (used.clone(), true), delete).unwrap();
        assert_eq!(removed, [Second { path: all[0].clone(), kept: all[1].clone() }]);
        assert_eq!(crate::catalogue::origin(&all[1]), Some(("a".into(), 3)));
        assert_eq!(now_at(all[0].clone(), &removed), all[1]);
        assert_eq!(now_at(all[3].clone(), &removed), all[3]);
        assert!(!all[0].exists() && all[1..].iter().all(|f| f.is_dir()));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_was_applied_while_comparing_stays() {
        let none = serde_json::json!({});
        let (root, all) = library("late", &[("A", "a", none.clone()), ("A-2", "a", none)]);
        let asked = std::cell::Cell::new(0);
        let late = |_: &[PathBuf]| {
            asked.set(asked.get() + 1);
            (if asked.get() > 1 { vec![all[1].clone()] } else { vec![] }, true)
        };
        assert_eq!(clean_with(&all, late, |_| panic!("it is in use")), Some(vec![]));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn works_of_the_editor_and_workshop_wallpapers_are_no_second_copies() {
        let work = |key: &str| serde_json::json!({"source": format!("{}{key}", crate::editor::SOURCE)});
        let steam = serde_json::json!({"workshopid": "5"});
        let (root, all) = library("keep", &[("A", "a", work("1")), ("A-2", "a", work("2")), ("5", "s", steam.clone()), ("S", "s", steam)]);
        assert_eq!(find(&all, &[]), []);
        std::fs::remove_dir_all(root).unwrap();
    }
}
