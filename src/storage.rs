// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! storage.rs — move the library to another folder, and clear away what
//! WallKiln made and needs no more.
//!
//! A move copies every wallpaper, compares each copy with the original byte
//! by byte, points WallKiln's own files at the copies, and only then puts the
//! originals into the trash. Stopped at any point it loses nothing, and the
//! next try goes on where it was: what is already there and the same is kept.

use anyhow::{Context, Result};
use serde_json::Value;
use std::io::Read;
use std::path::{Path, PathBuf};

/// The folder made inside a chosen one that holds other things.
pub const NAME: &str = "WallKiln Library";

/// Where versions before 0.2 of the Windows port kept what was imported.
fn legacy() -> Option<PathBuf> {
    if cfg!(windows) {
        Some(dirs::data_local_dir()?.join("wallkiln").join("library"))
    } else {
        None
    }
}

/// The library folder to use when the user chose `chosen`: itself when it is
/// empty or a library already, else a folder of our own in it.
pub fn target(chosen: &Path) -> PathBuf {
    let chosen = plain(&chosen.canonicalize().unwrap_or_else(|_| chosen.to_path_buf()));
    let empty = std::fs::read_dir(&chosen).map_or(true, |mut d| d.next().is_none());
    if empty || chosen.file_name().is_some_and(|n| n == NAME) || crate::library::root().is_some_and(|r| same(&r, &chosen)) {
        chosen
    } else {
        chosen.join(NAME)
    }
}

fn plain(path: &Path) -> PathBuf {
    #[cfg(windows)]
    return crate::plasma::plain(path);
    #[cfg(not(windows))]
    path.to_path_buf()
}

fn same(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// The libraries to empty into `to`.
fn sources(to: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    for root in [crate::library::root(), crate::library::default_root(), legacy()].into_iter().flatten() {
        if root.is_dir() && !same(&root, to) && !found.iter().any(|f| same(f, &root)) {
            found.push(root);
        }
    }
    found
}

/// One wallpaper to move.
struct Item {
    from: PathBuf,
    /// The folder of the new library it goes into.
    into: PathBuf,
    files: Vec<(PathBuf, u64)>,
}

impl Item {
    fn bytes(&self) -> u64 {
        self.files.iter().map(|f| f.1).sum()
    }
}

/// Plain files under `folder`, by their place in it. Links are left out, as
/// everywhere in the library: they could point at any file of the user.
fn files(folder: &Path) -> Result<Vec<(PathBuf, u64)>> {
    fn list(top: &Path, under: &Path, depth: usize, found: &mut Vec<(PathBuf, u64)>) -> Result<()> {
        anyhow::ensure!(depth < 32, "folders nested too deeply in {}", top.display());
        for entry in std::fs::read_dir(top.join(under)).with_context(|| format!("reading {}", top.join(under).display()))? {
            let entry = entry?;
            let (kind, name) = (entry.file_type()?, under.join(entry.file_name()));
            if kind.is_dir() {
                list(top, &name, depth + 1, found)?;
            } else if kind.is_file() {
                found.push((name, entry.metadata()?.len()));
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    list(folder, Path::new(""), 0, &mut found)?;
    found.sort();
    Ok(found)
}

/// The wallpapers in the library `root`, and the stand-ins that earlier
/// versions put there, which are part of WallKiln now.
fn items(root: &Path, to: &Path) -> Result<(Vec<Item>, Vec<PathBuf>)> {
    let (mut found, mut stand_ins) = (Vec::new(), Vec::new());
    for (dir, into) in [(root.to_path_buf(), to.to_path_buf()), (root.join(crate::library::WE_FOLDER), to.join(crate::library::WE_FOLDER))]
    {
        let mut here: Vec<PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
        here.retain(|p| p.join("project.json").is_file() && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')));
        here.sort();
        for from in here {
            if crate::standin::is_one(&from) {
                stand_ins.push(from);
            } else {
                found.push(Item { files: files(&from)?, from, into: into.clone() });
            }
        }
    }
    Ok((found, stand_ins))
}

/// How many wallpapers a move to `to` takes along, and their bytes.
pub fn size(to: &Path) -> (usize, u64) {
    let all = sources(to).iter().filter_map(|s| items(s, to).ok()).flat_map(|i| i.0).map(|i| i.bytes()).collect::<Vec<_>>();
    (all.len(), all.iter().sum())
}

fn same_file(a: &Path, b: &Path, read: &mut dyn FnMut(u64)) -> Result<bool> {
    let open = |p: &Path| std::fs::File::open(p).with_context(|| format!("reading {}", p.display()));
    let (mut a, mut b) = (open(a)?, open(b)?);
    let (mut x, mut y) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
    loop {
        let n = a.read(&mut x)?;
        if n == 0 {
            return Ok(b.read(&mut y)? == 0);
        }
        if b.read_exact(&mut y[..n]).is_err() || x[..n] != y[..n] {
            return Ok(false);
        }
        read(n as u64);
    }
}

/// Whether `copy` holds exactly the files of the item.
fn same_files(item: &Item, copy: &Path, read: &mut dyn FnMut(u64)) -> Result<bool> {
    if files(copy)? != item.files {
        return Ok(false);
    }
    for (name, _) in &item.files {
        if !same_file(&item.from.join(name), &copy.join(name), read)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether two folders hold one wallpaper: the same files and settings. Where
/// each came from, its title and its description may differ.
pub fn same_wallpaper(a: &Path, b: &Path) -> bool {
    let (Ok(x), Ok(y)) = (crate::library::read_project(a), crate::library::read_project(b)) else { return false };
    // A preset has no file of its own: what it is lies in project.json only.
    let own_file = x["file"].as_str().is_some_and(|f| a.join(f).is_file());
    if !own_file || ["file", "type", "preset", "dependency", "general"].iter().any(|k| x[k] != y[k]) {
        return false;
    }
    let content = |folder: &Path| files(folder).map(|f| f.into_iter().filter(|(n, _)| n != Path::new("project.json")).collect::<Vec<_>>());
    let (Ok(one), Ok(other)) = (content(a), content(b)) else { return false };
    one == other && one.iter().all(|(name, _)| same_file(&a.join(name), &b.join(name), &mut |_| {}).unwrap_or(false))
}

/// Copy a wallpaper into the new library and check the copy; gives its folder.
fn bring(item: &Item, done: &mut dyn FnMut(u64)) -> Result<PathBuf> {
    let name = item.from.file_name().context("bad wallpaper folder")?.to_string_lossy().into_owned();
    std::fs::create_dir_all(&item.into)?;
    let mut number = 1;
    let folder = loop {
        let folder = item.into.join(if number == 1 { name.clone() } else { format!("{name}-{number}") });
        if !folder.exists() {
            break folder;
        }
        // Brought by an earlier try; another wallpaper of that name stays what it is.
        if same_files(item, &folder, &mut |_| {})? {
            done(item.bytes() * 2);
            return Ok(folder);
        }
        number += 1;
    };
    let part = folder.with_file_name(format!(".{}.part", folder.file_name().unwrap_or_default().to_string_lossy()));
    let _ = std::fs::remove_dir_all(&part);
    let copied = (|| {
        std::fs::create_dir_all(&part)?;
        for (name, bytes) in &item.files {
            let to = part.join(name);
            std::fs::create_dir_all(to.parent().context("bad path")?)?;
            std::fs::copy(item.from.join(name), &to).with_context(|| format!("copying {}", item.from.join(name).display()))?;
            done(*bytes);
        }
        anyhow::ensure!(same_files(item, &part, done)?, "the copy of {} is not the same as the original", item.from.display());
        std::fs::rename(&part, &folder)?;
        Ok(())
    })();
    if copied.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    copied.map(|_| folder)
}

/// What is left of `path` below `folder`, however either is written.
fn below(path: &str, folder: &Path) -> Option<PathBuf> {
    let (path, folder) = (plain(Path::new(path)), plain(folder));
    let mut parts = path.components();
    for f in folder.components() {
        let (p, f) = (parts.next()?, f.as_os_str());
        let equal = if cfg!(windows) { p.as_os_str().eq_ignore_ascii_case(f) } else { p.as_os_str() == f };
        if !equal {
            return None;
        }
    }
    Some(parts.as_path().to_path_buf())
}

fn new_place(path: &str, moved: &[(PathBuf, PathBuf)]) -> Option<String> {
    moved.iter().find_map(|(from, to)| {
        let rest = below(path, from)?;
        // Joining nothing would leave a separator at the end.
        let place = if rest.as_os_str().is_empty() { to.clone() } else { to.join(rest) };
        Some(place.to_string_lossy().into_owned())
    })
}

/// Point every path in `value`, names of entries included, at the new place.
fn repoint(value: &mut Value, moved: &[(PathBuf, PathBuf)]) {
    match value {
        Value::String(s) => {
            if let Some(new) = new_place(s, moved) {
                *s = new;
            }
        }
        Value::Array(a) => a.iter_mut().for_each(|v| repoint(v, moved)),
        Value::Object(o) => {
            for (name, mut v) in std::mem::take(o) {
                repoint(&mut v, moved);
                o.insert(new_place(&name, moved).unwrap_or(name), v);
            }
        }
        _ => {}
    }
}

fn repoint_file(file: &Path, moved: &[(PathBuf, PathBuf)]) -> Result<()> {
    let Ok(text) = std::fs::read_to_string(file) else { return Ok(()) };
    let mut value: Value = serde_json::from_str(&text).with_context(|| format!("parsing {}", file.display()))?;
    let before = value.clone();
    repoint(&mut value, moved);
    if value != before {
        let part = file.with_extension("json.part");
        std::fs::write(&part, serde_json::to_string_pretty(&value)?)?;
        std::fs::rename(&part, file)?;
    }
    Ok(())
}

/// The settings with every wallpaper named in them at its new place: the
/// playlists and what single wallpapers have of their own there, the
/// timetable, the program rules, the shortcuts and the lights.
fn repoint_config(config: &crate::config::Config, moved: &[(PathBuf, PathBuf)]) -> Result<crate::config::Config> {
    let mut value = serde_json::to_value(config)?;
    repoint(&mut value, moved);
    Ok(serde_json::from_value(value)?)
}

/// Where each wallpaper was, and where it went.
type Moved = Vec<(PathBuf, PathBuf)>;

/// Copy all of `sources` to `to`. Gives where each wallpaper went, and the stand-ins found.
fn copy_all(sources: &[PathBuf], to: &Path, progress: &mut dyn FnMut(u32)) -> Result<(Moved, Vec<PathBuf>)> {
    let (mut all, mut stand_ins) = (Vec::new(), Vec::new());
    for source in sources {
        anyhow::ensure!(
            below(&to.to_string_lossy(), source).is_none() && below(&source.to_string_lossy(), to).is_none(),
            "one library cannot lie inside the other: {} and {}",
            source.display(),
            to.display()
        );
        let (more, made) = items(source, to)?;
        all.extend(more);
        stand_ins.extend(made);
    }
    // Each byte is copied, then compared.
    let total = all.iter().map(Item::bytes).sum::<u64>().max(1) * 2;
    let mut done = 0;
    let mut moved = Vec::new();
    for item in &all {
        let folder = bring(item, &mut |n| {
            done += n;
            progress((done * 100 / total).min(99) as u32);
        })?;
        moved.push((item.from.clone(), folder));
    }
    Ok((moved, stand_ins))
}

/// Make `to` the library and bring all wallpapers there. Gives how many.
pub fn move_library(to: &Path) -> Result<usize> {
    let mut shown = None;
    let mut progress = |percent: u32| {
        if std::env::var_os("WALLKILN_PROGRESS").is_some() && shown != Some(percent) {
            shown = Some(percent);
            // The window may be closed meanwhile.
            let _ = std::io::Write::write_fmt(&mut std::io::stderr(), format_args!("progress {percent}\n"));
        }
    };
    progress(0);
    std::fs::create_dir_all(to).with_context(|| format!("making {}", to.display()))?;
    let to = plain(&to.canonicalize()?);
    let sources = sources(&to);
    let (moved, stand_ins) = copy_all(&sources, &to, &mut progress)?;

    // From here on both places are complete, so it does not matter which one is used.
    let path = crate::config::Config::system_path();
    let mut config = repoint_config(&crate::config::Config::load(&path)?, &moved)?;
    config.library = Some(to.clone());
    config.save(&path)?;
    crate::library::forget_root();
    let own = dirs::config_dir().context("no config directory")?.join("wallkiln");
    for file in ["gui.json", "shown.json", "internet.json", "urls.json"] {
        repoint_file(&own.join(file), &moved)?;
    }
    // Whose turn it is in the playlists, and what was applied lately (playlist.rs).
    let data = dirs::data_dir().context("no data directory")?.join("wallkiln");
    for file in ["playlist.json", "recent.json"] {
        repoint_file(&data.join(file), &moved)?;
    }
    // Settings go by the name of the folder; a namesake got another one.
    for (from, to) in &moved {
        if let (Some(old), Some(new)) = (crate::we::user_file(from), crate::we::user_file(to)) {
            if old != new && old.is_file() && !new.exists() {
                std::fs::copy(&old, &new)?;
            }
        }
    }

    // The tray needs a moment to close what it shows from the old place.
    if cfg!(windows) {
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
    for old in moved.iter().map(|m| &m.0).chain(&stand_ins) {
        if let Err(e) = crate::gui::move_to_trash(old) {
            log::warn!("{} stays where it is: {e:#}", old.display());
        }
    }
    for source in &sources {
        // Only when nothing is left in them.
        let _ = std::fs::remove_dir(source.join(crate::library::WE_FOLDER));
        let _ = std::fs::remove_dir(source);
    }
    progress(100);
    Ok(moved.len())
}

/// Bytes a folder takes.
pub fn bytes(folder: &Path) -> u64 {
    files(folder).map_or(0, |f| f.iter().map(|f| f.1).sum())
}

/// Whether `copy` has files that `other` lacks or has in another size. The
/// description and the preview do not count: importing writes them anew.
pub fn has_more(copy: &Path, other: &Path) -> bool {
    let own = |folder: &Path| -> Vec<(PathBuf, u64)> {
        let mut all = files(folder).unwrap_or_default();
        all.retain(|(name, _)| name != Path::new("project.json") && !name.to_string_lossy().starts_with("preview."));
        all
    };
    let there = own(other);
    own(copy).iter().any(|f| !there.contains(f))
}

/// Delete what can be made again and is not needed now: copies of pages that
/// no screen shows (`web::prepare` makes one at each Apply), and what exports
/// that were stopped left behind. To be called while nothing is shown.
#[cfg(windows)]
pub fn clear_leftovers(shown: &str) {
    let Some(data) = dirs::data_dir().map(|d| d.join("wallkiln")) else { return };
    clear_pages(&data.join("web"), shown);
    if let Some(old) = dirs::data_local_dir() {
        clear_pages(&old.join("wallkiln").join("web"), shown);
    }
    for entry in std::fs::read_dir(&data).into_iter().flatten().flatten() {
        let number =
            entry.file_name().to_string_lossy().strip_prefix("export-").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit() || b == b'-'));
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 86_400));
        if number && old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(windows)]
fn clear_pages(dir: &Path, shown: &str) {
    // Compared as paths: one name may begin like another, or be written differently.
    let Ok(shown) = serde_json::from_str::<Value>(shown) else { return };
    fn mentions(v: &Value, folder: &Path) -> bool {
        match v {
            Value::String(s) => below(s, folder).is_some(),
            Value::Array(a) => a.iter().any(|v| mentions(v, folder)),
            Value::Object(o) => o.values().any(|v| mentions(v, folder)),
            _ => false,
        }
    }
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        // One made just now may be about to be shown.
        let new = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().map_or(true, |e| e.as_secs() < 300));
        if !new && entry.file_type().is_ok_and(|t| t.is_dir()) && !mentions(&shown, &entry.path()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wallkiln-storage-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn wallpaper(folder: &Path, content: &str) {
        std::fs::create_dir_all(folder.join("files")).unwrap();
        std::fs::write(folder.join("project.json"), r#"{"title": "T", "type": "video"}"#).unwrap();
        std::fs::write(folder.join("files/video.mp4"), content).unwrap();
    }

    #[test]
    fn the_settings_follow_the_library_when_it_moves() {
        use crate::config::{Config, Item, Playlist, ProgramRule, Slot};
        let (old, new) = (PathBuf::from("/old/library/Rain"), PathBuf::from("/new/Rain"));
        let other = PathBuf::from("/elsewhere/Snow");
        let list = |name: &str| Playlist {
            name: name.into(),
            wallpapers: vec![old.clone(), other.clone()],
            night: vec![old.join("files/a.mp4")],
            items: [(old.to_string_lossy().into_owned(), Item { minutes: 7, ..Default::default() })].into(),
            ..Default::default()
        };
        let config = Config {
            playlist: list(""),
            playlists: vec![list("work")],
            schedule: vec![Slot { from: 480, to: 600, wallpaper: Some(old.clone()), ..Default::default() }],
            programs: vec![ProgramRule { program: "game".into(), wallpaper: Some(old.clone()), ..Default::default() }],
            hotkeys: vec![crate::hotkeys::Hotkey {
                action: "wallpaper".into(),
                target: old.to_string_lossy().into_owned(),
                keys: String::new(),
            }],
            lights_off: vec![old.clone()],
            ..Default::default()
        };
        let moved = repoint_config(&config, &[(old, new.clone())]).unwrap();
        for list in [&moved.playlist, &moved.playlists[0]] {
            assert_eq!(list.wallpapers, [new.clone(), other.clone()]);
            assert_eq!(list.night, [new.join("files/a.mp4")]);
            assert_eq!(list.items[new.to_string_lossy().as_ref()].minutes, 7);
        }
        assert_eq!((moved.schedule[0].from, moved.schedule[0].to), (480, 600));
        assert_eq!(moved.schedule[0].wallpaper.as_ref(), Some(&new));
        assert_eq!(moved.programs[0].wallpaper.as_ref(), Some(&new));
        assert_eq!(moved.hotkeys[0].target, new.to_string_lossy());
        assert_eq!(moved.lights_off, [new]);
    }

    #[test]
    fn two_libraries_become_one_and_a_second_try_changes_nothing() {
        let root = temp("merge");
        let (a, b, to) = (root.join("a"), root.join("b"), root.join("to"));
        wallpaper(&a.join("Rain"), "rain");
        wallpaper(&a.join("wallpaper-engine/123"), "steam");
        wallpaper(&b.join("Rain"), "another rain");
        wallpaper(&b.join("天空"), "sky");
        std::fs::create_dir_all(a.join(".Half.part")).unwrap();
        let mut last = 0;
        let (moved, _) = copy_all(&[a.clone(), b.clone()], &to, &mut |p| last = p).unwrap();
        assert_eq!(last, 99);
        assert_eq!(moved.len(), 4);
        let read = |n: &str| std::fs::read_to_string(to.join(n).join("files/video.mp4")).unwrap();
        assert_eq!((read("Rain"), read("Rain-2"), read("天空")), ("rain".into(), "another rain".into(), "sky".into()));
        assert_eq!(read("wallpaper-engine/123"), "steam");
        // The originals are still there, and nothing is copied twice.
        assert!(a.join("Rain/files/video.mp4").is_file());
        assert_eq!(copy_all(&[a, b], &to, &mut |_| {}).unwrap().0, moved);
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 4);
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_damaged_copy_is_not_taken_for_the_wallpaper() {
        let root = temp("damaged");
        wallpaper(&root.join("a/Rain"), "rain");
        wallpaper(&root.join("to/Rain"), "rxin");
        let (moved, _) = copy_all(&[root.join("a")], &root.join("to"), &mut |_| {}).unwrap();
        assert_eq!(moved[0].1, root.join("to/Rain-2"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_copy_with_files_of_its_own_is_noticed() {
        let root = temp("more");
        wallpaper(&root.join("a"), "rain");
        wallpaper(&root.join("b"), "rain");
        std::fs::write(root.join("a/preview.jpg"), "x").unwrap();
        assert!(!has_more(&root.join("a"), &root.join("b")));
        std::fs::write(root.join("a/files/own.png"), "x").unwrap();
        assert!(has_more(&root.join("a"), &root.join("b")));
        assert!(!has_more(&root.join("b"), &root.join("a")));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_library_does_not_move_into_itself() {
        let root = temp("inside");
        wallpaper(&root.join("a/Rain"), "rain");
        assert!(copy_all(&[root.join("a")], &root.join("a/new"), &mut |_| {}).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn paths_follow_the_wallpapers_however_they_are_written() {
        let moved = [(PathBuf::from(r"C:\old\library\Rain"), PathBuf::from(r"D:\new\Rain"))];
        let mut v = serde_json::json!({
            "library_paths": [r"\\?\C:\old\library\Rain", r"C:\old/library\rain\files\a.mp4", r"C:\old\library\Rain 2", "Rain"],
            "names": {r"C:\old\library\Rain": "My rain"}, "n": 1,
        });
        repoint(&mut v, &moved);
        assert_eq!(
            v,
            serde_json::json!({
                "library_paths": [r"D:\new\Rain", r"D:\new\Rain\files\a.mp4", r"C:\old\library\Rain 2", "Rain"],
                "names": {r"D:\new\Rain": "My rain"}, "n": 1,
            })
        );
    }
}
