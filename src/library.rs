// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! library.rs — turn a file, archive or folder of the user into wallpapers.
//!
//! What is imported is copied into small wallpaper folders under the library,
//! so the original may be moved or deleted. A folder that already has its
//! `project.json` is a wallpaper as it is and stays where it lies.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
#[cfg(target_os = "linux")]
use std::process::Command;

pub const VIDEOS: [&str; 5] = ["mp4", "webm", "mkv", "mov", "avi"];
pub const IMAGES: [&str; 5] = ["png", "jpg", "jpeg", "bmp", "webp"];
const PAGES: [&str; 2] = ["html", "htm"];

/// Limits for archives and copied folders.
const MAX_BYTES: u64 = 4 << 30;
const MAX_FILES: usize = 20_000;

pub fn default_root() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("wallkiln").join("library"))
}

/// The folder from the settings, read once: it is asked for each wallpaper.
static ROOT: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);

/// Where everything imported is kept.
pub fn root() -> Option<PathBuf> {
    // Tests must not depend on the settings of this computer.
    if cfg!(test) {
        return default_root();
    }
    let mut known = ROOT.lock().ok()?;
    if known.is_none() {
        let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
        let written = config.library.or_else(default_root)?;
        // Until the folder is there it has no spelling of its own: ask again next time.
        let Some(spelt) = spelt(&written) else { return Some(written) };
        *known = Some(spelt);
    }
    known.clone()
}

/// A folder spelt as the system spells it, if it is there. A library named in
/// the settings by a short name (`C:\PROGRA~1\...`), through a link or with
/// `..` would else be one folder under two names: wallpapers in it are found
/// by their full names and compared with it.
fn spelt(folder: &Path) -> Option<PathBuf> {
    let real = folder.canonicalize().ok()?;
    #[cfg(windows)]
    let real = crate::plasma::plain(&real);
    Some(real)
}

/// The library has moved: read its place again.
pub fn forget_root() {
    if let Ok(mut known) = ROOT.lock() {
        *known = None;
    }
}

/// The `project.json` of a wallpaper folder. Some are saved with a byte order
/// mark, which the JSON reader does not accept.
pub fn read_project(folder: &Path) -> Result<serde_json::Value> {
    let path = folder.join("project.json");
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).with_context(|| format!("parsing {}", path.display()))
}

/// A file that `project.json` names, if it exists inside `folder`. Absolute
/// names, `..` and links that lead out of the folder give `None`.
pub fn inside(folder: &Path, name: &str) -> Option<PathBuf> {
    let relative = Path::new(name);
    use std::path::Component::{CurDir, Normal};
    let names = relative.components().all(|c| matches!(c, Normal(_) | CurDir));
    if !names || !relative.components().any(|c| matches!(c, Normal(_))) {
        return None;
    }
    let path = folder.join(relative);
    path.canonicalize().ok()?.starts_with(folder.canonicalize().ok()?).then_some(path)
}

fn extension(path: &Path) -> String {
    path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

fn importable(path: &Path) -> bool {
    let e = extension(path);
    let e = e.as_str();
    path.is_file() && (VIDEOS.contains(&e) || IMAGES.contains(&e) || PAGES.contains(&e) || matches!(e, "gif" | "zip" | "pkg"))
}

/// Folders of everything imported so far.
pub fn folders() -> Vec<PathBuf> {
    root().map(|r| folders_of(&r)).unwrap_or_default()
}

/// The wallpapers in the library `root`.
pub fn folders_of(root: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for dir in [root.join(WE_FOLDER), root.to_path_buf()] {
        let mut here: Vec<PathBuf> =
            std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("project.json").is_file()).collect();
        // Unfinished imports (".name.part") are not wallpapers yet.
        here.retain(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')));
        here.sort();
        found.extend(here);
    }
    found
}

/// Where copies of Wallpaper Engine wallpapers go, under their own folder names
/// (a preset finds the wallpaper it is made from by that name).
pub const WE_FOLDER: &str = "wallpaper-engine";

/// Every Steam library on this computer: the main one and those it lists.
fn steam_libraries() -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = Vec::new();
    #[cfg(target_os = "linux")]
    let homes = vec![dirs::data_dir().map(|d| d.join("Steam")), dirs::home_dir().map(|h| h.join(".steam/steam"))];
    #[cfg(windows)]
    let homes = vec![
        crate::win::steam_path(),
        std::env::var_os("ProgramFiles(x86)").map(|p| PathBuf::from(p).join("Steam")),
        std::env::var_os("ProgramFiles").map(|p| PathBuf::from(p).join("Steam")),
    ];
    for steam in homes.into_iter().flatten() {
        let listed = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        let others = listed.lines().filter_map(|l| {
            let mut parts = l.split('"').filter(|p| !p.trim().is_empty());
            if parts.next()? != "path" {
                return None;
            }
            Some(PathBuf::from(parts.next()?.replace("\\\\", "\\")))
        });
        for library in std::iter::once(steam.clone()).chain(others) {
            let apps = library.join("steamapps");
            let real = apps.canonicalize().unwrap_or(apps);
            if real.is_dir() && !found.contains(&real) {
                found.push(real);
            }
        }
    }
    found
}

/// The shared files (shader headers and so on) of an installed Wallpaper Engine.
pub fn wallpaper_engine_assets() -> Option<PathBuf> {
    steam_libraries().into_iter().map(|apps| apps.join("common/wallpaper_engine/assets")).find(|p| p.is_dir())
}

/// Wallpaper folders of Wallpaper Engine: from the Workshop, the ones it comes
/// with and the user's own.
pub fn wallpaper_engine_folders() -> Vec<PathBuf> {
    let mut found = Vec::new();
    for apps in steam_libraries() {
        for place in
            ["workshop/content/431960", "common/wallpaper_engine/projects/defaultprojects", "common/wallpaper_engine/projects/myprojects"]
        {
            let mut here: Vec<PathBuf> = std::fs::read_dir(apps.join(place))
                .into_iter()
                .flatten()
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.join("project.json").is_file())
                .collect();
            here.sort();
            found.extend(here);
        }
    }
    found
}

/// The copy of a Wallpaper Engine wallpaper in the library, if it was imported.
pub fn imported_copy(folder: &Path) -> Option<PathBuf> {
    let copy = root()?.join(WE_FOLDER).join(folder.file_name()?);
    copy.join("project.json").is_file().then_some(copy)
}

/// What importing from Wallpaper Engine did.
pub struct WeImport {
    pub copied: Vec<PathBuf>,
    pub already: usize,
    pub failed: Vec<String>,
}

/// Copy every Wallpaper Engine wallpaper that the library does not have yet, so
/// that it stays when Steam or Wallpaper Engine is removed.
pub fn import_wallpaper_engine(root: &Path) -> Result<WeImport> {
    let target = root.join(WE_FOLDER);
    std::fs::create_dir_all(&target)?;
    let mut report = WeImport { copied: Vec::new(), already: 0, failed: Vec::new() };
    let sources = wallpaper_engine_folders();
    anyhow::ensure!(!sources.is_empty(), "no Wallpaper Engine wallpapers found in the Steam libraries");
    for source in sources {
        let Some(name) = source.file_name() else { continue };
        let copy = target.join(name);
        if copy.join("project.json").is_file() {
            report.already += 1;
            continue;
        }
        match copy_from_steam(&source, &target) {
            Ok(copy) => report.copied.push(copy),
            Err(e) => report.failed.push(format!("{}: {e:#}", source.display())),
        }
    }
    Ok(report)
}

/// Copy one wallpaper of Wallpaper Engine into `target`, under its own folder name.
fn copy_from_steam(source: &Path, target: &Path) -> Result<PathBuf> {
    let name = source.file_name().context("bad wallpaper folder")?;
    let copy = target.join(name);
    // Copy beside it first, so that a cancelled copy never looks finished.
    let part = target.join(format!(".{}.part", name.to_string_lossy()));
    let _ = std::fs::remove_dir_all(&part);
    let copied = copy_tree(source, &part, &mut (0, 0), 0).and_then(|_| {
        let mut project = read_project(&part)?;
        if let Some(o) = project.as_object_mut() {
            o.insert("source".into(), source.to_string_lossy().into());
        }
        std::fs::write(part.join("project.json"), serde_json::to_string_pretty(&project)?)?;
        std::fs::rename(&part, &copy)?;
        Ok(())
    });
    if copied.is_err() {
        let _ = std::fs::remove_dir_all(&part);
    }
    copied.map(|_| copy)
}

/// What of a wallpaper only Steam has: itself, and for a preset the wallpaper
/// it is made from.
pub fn only_in_steam(folder: &Path) -> Vec<PathBuf> {
    let base = resolve_preset(folder).0;
    let steam = steam_libraries();
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    let mut found: Vec<PathBuf> = Vec::new();
    for p in [folder.to_path_buf(), base] {
        if steam.iter().any(|s| real(&p).starts_with(s)) && imported_copy(&p).is_none() && !found.contains(&p) {
            found.push(p);
        }
    }
    found
}

/// Copy those into the library, so that they stay when Steam removes them.
pub fn keep(folders: &[PathBuf], root: &Path) -> Result<Vec<PathBuf>> {
    let target = root.join(WE_FOLDER);
    std::fs::create_dir_all(&target)?;
    folders.iter().map(|f| copy_from_steam(f, &target)).collect()
}

/// Import anything supported and return the wallpaper folders it gave. What
/// the library has already, from wherever it came, is not put there again.
pub fn import(path: &Path, root: &Path) -> Result<Vec<PathBuf>> {
    let before = folders_of(root);
    let mut found: Vec<PathBuf> = Vec::new();
    for folder in import_all(path, root)? {
        let folder = if before.contains(&folder) { folder } else { once(folder, &before)? };
        if !found.contains(&folder) {
            found.push(folder);
        }
    }
    Ok(found)
}

/// The new wallpaper `folder`, or the one of `others` that is the same: then
/// the new one is removed.
pub fn once(folder: PathBuf, others: &[PathBuf]) -> Result<PathBuf> {
    let Some(same) = others.iter().find(|o| **o != folder && crate::storage::same_wallpaper(o, &folder)) else { return Ok(folder) };
    std::fs::remove_dir_all(&folder)?;
    Ok(same.clone())
}

fn import_all(path: &Path, root: &Path) -> Result<Vec<PathBuf>> {
    let path = path.canonicalize().with_context(|| format!("not found: {}", path.display()))?;
    if path.is_dir() {
        return folder(&path, root);
    }
    let e = extension(&path);
    let name = stem(&path);
    match e.as_str() {
        e if VIDEOS.contains(&e) => Ok(vec![single(&path, root, "video")?]),
        e if IMAGES.contains(&e) => Ok(vec![single(&path, root, "image")?]),
        "gif" => Ok(vec![gif(&path, root)?]),
        "html" | "htm" => {
            // Only the page: its neighbours may be any files of the user.
            let slot = slot(root, &name, &path)?;
            std::fs::copy(&path, slot.part.join("index.html"))?;
            describe(&slot.part, &name, "web", "index.html", None, &path)?;
            Ok(vec![slot.commit()?])
        }
        "zip" => archive(&path, root),
        "pkg" => scene(&path, root),
        _ => anyhow::bail!("cannot import {}: use a video, picture, GIF, HTML page, ZIP, scene.pkg or a folder", path.display()),
    }
}

/// A wallpaper, a web page with its files, or a collection of both and media.
fn folder(path: &Path, root: &Path) -> Result<Vec<PathBuf>> {
    if path.join("project.json").is_file() {
        return Ok(vec![adopt(path, root)?]);
    }
    if path.join("index.html").is_file() {
        let name = stem(path);
        let slot = slot(root, &name, path)?;
        copy_tree(path, &slot.part, &mut (0, 0), 0)?;
        describe(&slot.part, &name, "web", "index.html", None, path)?;
        return Ok(vec![slot.commit()?]);
    }
    let mut found = Vec::new();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(path)?.flatten().map(|e| e.path()).collect();
    entries.sort();
    // One level only, so that naming a home folder does not copy all of it.
    for entry in entries {
        if entry.is_dir() && entry.join("project.json").is_file() {
            match adopt(&entry, root) {
                Ok(copy) => found.push(copy),
                Err(e) => log::warn!("{}: {e:#}", entry.display()),
            }
        } else if importable(&entry) {
            match import_all(&entry, root) {
                Ok(more) => found.extend(more),
                Err(e) => log::warn!("{}: {e:#}", entry.display()),
            }
        }
    }
    anyhow::ensure!(!found.is_empty(), "no wallpapers in {}", path.display());
    Ok(found)
}

/// Copy a folder with all in it; links are left out.
pub fn copy_folder(from: &Path, to: &Path) -> Result<()> {
    copy_tree(from, to, &mut (0, 0), 0)
}

/// Whether `path` is in the library already.
pub fn in_library(path: &Path, root: &Path) -> bool {
    match (path.canonicalize(), root.canonicalize()) {
        (Ok(path), Ok(root)) => path.starts_with(root),
        _ => false,
    }
}

/// A wallpaper folder from somewhere else, copied into the library under its
/// title. One made in the editor keeps where it came from, so adding it again
/// takes the place of the copy and the editor still changes it.
fn adopt(path: &Path, root: &Path) -> Result<PathBuf> {
    if in_library(path, root) {
        // Without Windows' `\\?\`, so that it is the same folder as the library lists.
        #[cfg(windows)]
        return Ok(crate::plasma::plain(path));
        #[cfg(not(windows))]
        return Ok(path.to_path_buf());
    }
    let mut project = read_project(path)?;
    anyhow::ensure!(project.is_object(), "bad project.json in {}", path.display());
    let made_here = project["source"].as_str().is_some_and(|s| s.starts_with(crate::editor::SOURCE));
    if !made_here {
        project["source"] = path.to_string_lossy().as_ref().into();
    }
    let source = project["source"].as_str().unwrap_or_default().to_owned();
    let title: String = project["title"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(60)
        .map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' })
        .collect();
    let name = if title.trim().is_empty() { stem(path) } else { title.trim().to_owned() };
    let slot = slot(root, &name, Path::new(&source))?;
    copy_tree(path, &slot.part, &mut (0, 0), 0)?;
    std::fs::write(slot.part.join("project.json"), serde_json::to_string_pretty(&project)?)?;
    slot.commit()
}

fn stem(path: &Path) -> String {
    let name = if path.is_dir() { path.file_name() } else { path.file_stem() };
    let name = name.map(|n| n.to_string_lossy().trim_start_matches('.').to_string()).unwrap_or_default();
    if name.is_empty() {
        "wallpaper".into()
    } else {
        name
    }
}

/// Where an import is made: `part`, beside its library folder, becomes that
/// folder on `commit`. Until then a former import of the same source stays as
/// it was, and dropping the slot removes `part`.
struct Slot {
    folder: PathBuf,
    part: PathBuf,
}

impl Slot {
    /// Put the new import in place of the old one.
    fn commit(self) -> Result<PathBuf> {
        let old = self.part.with_extension("old");
        let _ = std::fs::remove_dir_all(&old);
        let replacing = self.folder.exists();
        if replacing {
            patiently(|| std::fs::rename(&self.folder, &old))?;
        }
        if let Err(e) = patiently(|| std::fs::rename(&self.part, &self.folder)) {
            if replacing {
                let _ = std::fs::rename(&old, &self.folder);
            }
            return Err(e.into());
        }
        let _ = std::fs::remove_dir_all(&old);
        Ok(self.folder.clone())
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.part);
    }
}

/// Windows denies access to a folder for a moment while another program looks into it or its removal is not
/// through yet: try again for about a second.
fn patiently(act: impl Fn() -> std::io::Result<()>) -> std::io::Result<()> {
    for _ in 0..40 {
        match act() {
            Err(e) if cfg!(windows) && e.kind() == std::io::ErrorKind::PermissionDenied => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            done => return done,
        }
    }
    act()
}

/// The library folder for `source`: the one it was imported into before, or a
/// new one with a free name.
fn slot(root: &Path, name: &str, source: &Path) -> Result<Slot> {
    let mut number = 1;
    loop {
        let name = if number == 1 { name.to_string() } else { format!("{name}-{number}") };
        let folder = root.join(&name);
        let part = root.join(format!(".{name}.part"));
        let old = read_project(&folder).ok();
        let same = old.is_some_and(|p| {
            p["source"].as_str() == Some(&source.to_string_lossy())
                // Entries made before the source was recorded.
                || (p["source"].is_null() && source.is_file() && p["file"].as_str().is_some_and(|f| {
                    source.file_name().is_some_and(|n| n == f)
                        && folder.join(f).metadata().ok().map(|m| m.len()) == source.metadata().ok().map(|m| m.len())
                }))
        });
        // A name whose part is there is being imported now (a file of an
        // archive that is being unpacked) or was left by a crash.
        if same {
            let _ = std::fs::remove_dir_all(&part);
            std::fs::create_dir_all(&part)?;
            return Ok(Slot { folder, part });
        }
        if !folder.exists() {
            std::fs::create_dir_all(root)?;
            // Another WallKiln may want the same name at this moment: only one of them makes the folder.
            match patiently(|| std::fs::create_dir(&part)) {
                // It may have finished between the two looks.
                Ok(()) if folder.exists() => drop(std::fs::remove_dir(&part)),
                Ok(()) => return Ok(Slot { folder, part }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e.into()),
            }
        }
        number += 1;
    }
}

/// Write a wallpaper made in the editor: `fill` puts its files into a folder
/// that takes the place of `folder`, or of a new one named `name`, once it is
/// complete.
pub fn write_wallpaper(
    root: &Path,
    folder: Option<&Path>,
    name: &str,
    source: &str,
    fill: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    let slot = match folder {
        Some(folder) => {
            let own = folder.file_name().context("bad wallpaper folder")?.to_string_lossy().into_owned();
            let part = folder.with_file_name(format!(".{own}.part"));
            let _ = std::fs::remove_dir_all(&part);
            std::fs::create_dir_all(&part)?;
            Slot { folder: folder.to_path_buf(), part }
        }
        None => slot(root, if name.is_empty() { "wallpaper" } else { name }, Path::new(source))?,
    };
    fill(&slot.part)?;
    slot.commit()
}

fn describe(folder: &Path, title: &str, kind: &str, file: &str, preview: Option<&str>, source: &Path) -> Result<()> {
    let mut project = serde_json::json!({
        "title": title,
        "type": kind,
        "file": file,
        "source": source.to_string_lossy(),
    });
    if let Some(preview) = preview {
        project["preview"] = preview.into();
    }
    std::fs::write(folder.join("project.json"), serde_json::to_string_pretty(&project)?)?;
    Ok(())
}

/// A small picture for the grid. Without ffmpeg the entry only lacks it.
fn preview(folder: &Path, file: &str, seek: &str) -> Option<&'static str> {
    let made = crate::desktop::tool("ffmpeg")
        .args(["-loglevel", "error", "-y", "-ss", seek, "-i"])
        .arg(folder.join(file))
        .args(["-frames:v", "1", "-vf", "scale=480:-2"])
        .arg(folder.join("preview.jpg"))
        .status()
        .is_ok_and(|s| s.success())
        && folder.join("preview.jpg").is_file();
    made.then_some("preview.jpg")
}

/// A video or a picture: one file and its description.
fn single(path: &Path, root: &Path, kind: &str) -> Result<PathBuf> {
    let title = stem(path);
    let file = path.file_name().context("no file name")?.to_string_lossy().to_string();
    // The preview must not overwrite the wallpaper itself.
    let file_in_library = if file == "preview.jpg" { "wallpaper.jpg".to_string() } else { file };
    let slot = slot(root, &title, path)?;
    std::fs::copy(path, slot.part.join(&file_in_library)).with_context(|| format!("copying {}", path.display()))?;
    let seek = if kind == "video" { "1" } else { "0" };
    let picture = preview(&slot.part, &file_in_library, seek).or_else(|| preview(&slot.part, &file_in_library, "0"));
    describe(&slot.part, &title, kind, &file_in_library, picture, path)?;
    slot.commit()
}

/// A GIF becomes a video: far cheaper to play, and it pauses like one.
fn gif(path: &Path, root: &Path) -> Result<PathBuf> {
    let title = stem(path);
    let slot = slot(root, &title, path)?;
    let converted = crate::desktop::tool("ffmpeg")
        .args(["-loglevel", "error", "-y", "-i"])
        .arg(path)
        .args(["-an", "-movflags", "+faststart", "-pix_fmt", "yuv420p"])
        .args(["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"])
        .arg(slot.part.join("video.mp4"))
        .status();
    if !converted.is_ok_and(|s| s.success()) {
        anyhow::bail!("ffmpeg could not convert {}", path.display());
    }
    let picture = preview(&slot.part, "video.mp4", "0");
    describe(&slot.part, &title, "video", "video.mp4", picture, path)?;
    slot.commit()
}

/// A scene package without the folder it came in.
fn scene(path: &Path, root: &Path) -> Result<Vec<PathBuf>> {
    let parent = path.parent().context("no parent folder")?;
    if parent.join("project.json").is_file() {
        return Ok(vec![parent.to_path_buf()]);
    }
    anyhow::ensure!(crate::pkg::is_valid_pkg(path), "not a scene package: {}", path.display());
    let title = stem(path);
    let slot = slot(root, &title, path)?;
    std::fs::copy(path, slot.part.join("scene.pkg"))?;
    // The scene reader finds the package by the stem of "file".
    describe(&slot.part, &title, "scene", "scene.json", None, path)?;
    Ok(vec![slot.commit()?])
}

/// Why a wallpaper may not be passed on freely, if it came from somewhere else.
pub fn rights_note(folder: &Path) -> Option<&'static str> {
    let project = read_project(folder).ok()?;
    let from_workshop = !project["workshopid"].is_null()
        || !project["workshopurl"].is_null()
        // A picture or video from there, changed in the editor.
        || project["made_from_workshop"] == true
        || folder.to_string_lossy().contains("workshop/content")
        || project["source"].as_str().is_some_and(|s| s.contains("workshop/content") || s.contains("wallpaper_engine"));
    from_workshop.then_some("Made with Wallpaper Engine content: pass it on only with the author's permission.")
}

/// Whether a wallpaper made in the editor plays music files of its own: others
/// may have rights in them.
pub fn has_music(folder: &Path) -> bool {
    let design = std::fs::read_to_string(crate::editor::home(folder).join("design.js")).unwrap_or_default();
    let design =
        design.find('{').and_then(|i| serde_json::Deserializer::from_str(&design[i..]).into_iter::<serde_json::Value>().next()?.ok());
    design.is_some_and(|d| d["layers"].as_array().into_iter().flatten().any(|l| l["type"] == "music"))
}

/// Pack a wallpaper into a ZIP that WallKiln imports again. Your own paths are
/// left out. A scene may go as its rendered video: `Ok(true)` then, `Ok(false)`
/// when it was packed as it is (nothing in it moves).
pub fn export(folder: &Path, out: &Path, scene_as_video: bool) -> Result<bool> {
    let folder = folder.canonicalize().with_context(|| format!("not found: {}", folder.display()))?;
    let mut project = read_project(&folder)?;
    anyhow::ensure!(project.is_object(), "bad project.json");
    let kind = project_kind(&project);
    let out = if extension(out) == "zip" { out.to_path_buf() } else { out.with_extension("zip") };

    // Several exports may run in one process: each has a folder of its own.
    static STARTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let turn = STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let stage = dirs::data_dir().context("no data directory")?.join(format!("wallkiln/export-{}-{turn}", std::process::id()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage)?;
    let result = (|| {
        let mut as_video = false;
        if kind == "scene" && scene_as_video {
            if let Some(video) = crate::animate::prepare(&folder)? {
                std::fs::copy(&video, stage.join("video.mp4"))?;
                let preview = copy_preview(&folder, &stage, project["preview"].as_str())?;
                let mut baked = serde_json::json!({
                    "title": project["title"], "type": "video", "file": "video.mp4",
                });
                if let Some(preview) = preview {
                    baked["preview"] = preview.into();
                }
                // A video cannot tell the time: the clock goes along to be drawn over it.
                match crate::clock::portable(&folder, &stage) {
                    Ok(Some(clock)) => baked["clock"] = clock,
                    Ok(None) => {}
                    Err(e) => log::warn!("the clock is left out of the export: {e:#}"),
                }
                project = baked;
                as_video = true;
            }
        }
        if !as_video {
            copy_tree(&folder, &stage, &mut (0, 0), 0)?;
        }
        project.as_object_mut().context("bad project.json")?.remove("source");
        std::fs::write(stage.join("project.json"), serde_json::to_string_pretty(&project)?)?;

        let _ = std::fs::remove_file(&out);
        let out = if out.is_absolute() { out.clone() } else { std::env::current_dir()?.join(&out) };
        zip_folder(&stage, &out)?;
        Ok(as_video)
    })();
    let _ = std::fs::remove_dir_all(&stage);
    result
}

/// Copy the preview that `project.json` names into the export stage and give
/// its name there. One that lies outside the wallpaper folder is left out.
fn copy_preview(folder: &Path, stage: &Path, name: Option<&str>) -> Result<Option<String>> {
    let Some(name) = name.filter(|n| inside(folder, n).is_some_and(|p| p.is_file())) else { return Ok(None) };
    let target = stage.join(name);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::copy(folder.join(name), target)?;
    Ok(Some(name.to_string()))
}

/// Number of files and their unpacked size.
#[cfg(target_os = "linux")]
fn zip_size(path: &Path) -> Result<(usize, u64)> {
    let listing = Command::new("unzip").arg("-Zt").arg(path).output().context("running unzip")?;
    anyhow::ensure!(listing.status.success(), "not a readable ZIP: {}", path.display());
    // "12 files, 3456 bytes uncompressed, ..."
    let text = String::from_utf8_lossy(&listing.stdout);
    let words: Vec<&str> = text.split_whitespace().collect();
    let files: usize = words.first().and_then(|n| n.parse().ok()).context("unknown unzip answer")?;
    let bytes: u64 = words.get(2).and_then(|n| n.parse().ok()).context("unknown unzip answer")?;
    Ok((files, bytes))
}

#[cfg(target_os = "linux")]
fn unzip(path: &Path, into: &Path) -> Result<()> {
    let status = Command::new("unzip").args(["-q", "-o"]).arg(path).arg("-d").arg(into).status()?;
    anyhow::ensure!(status.success(), "could not unpack {}", path.display());
    Ok(())
}

#[cfg(target_os = "linux")]
fn zip_folder(folder: &Path, out: &Path) -> Result<()> {
    let status = Command::new("zip").args(["-q", "-r"]).arg(out).arg(".").current_dir(folder).status().context("running zip")?;
    anyhow::ensure!(status.success(), "zip failed");
    Ok(())
}

// Windows has no zip and unzip programs, so the archive is read here.
#[cfg(windows)]
fn zip_size(path: &Path) -> Result<(usize, u64)> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?).with_context(|| format!("not a readable ZIP: {}", path.display()))?;
    let mut bytes = 0;
    for i in 0..zip.len() {
        bytes += zip.by_index_raw(i)?.size();
    }
    Ok((zip.len(), bytes))
}

#[cfg(windows)]
fn unzip(path: &Path, into: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)?;
    // Entries whose names would leave the folder are refused by `extract`.
    zip.extract(into).with_context(|| format!("could not unpack {}", path.display()))
}

#[cfg(windows)]
fn zip_folder(folder: &Path, out: &Path) -> Result<()> {
    fn add(zip: &mut zip::ZipWriter<std::fs::File>, root: &Path, dir: &Path) -> Result<()> {
        let options = zip::write::SimpleFileOptions::default().large_file(true);
        for entry in std::fs::read_dir(dir)?.flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
            let kind = entry.file_type()?;
            if kind.is_dir() {
                zip.add_directory(name, options)?;
                add(zip, root, &path)?;
            } else if kind.is_file() {
                zip.start_file(name, options)?;
                std::io::copy(&mut std::fs::File::open(&path)?, zip)?;
            }
        }
        Ok(())
    }
    let mut zip = zip::ZipWriter::new(std::fs::File::create(out)?);
    add(&mut zip, folder, folder)?;
    zip.finish()?;
    Ok(())
}

fn archive(path: &Path, root: &Path) -> Result<Vec<PathBuf>> {
    let (files, bytes) = zip_size(path)?;
    anyhow::ensure!(files <= MAX_FILES && bytes <= MAX_BYTES, "the archive is too large");

    let name = stem(path);
    let slot = slot(root, &name, path)?;
    let folder = slot.part.clone();
    let unpacked = folder.join("unpacked");
    let result = (|| {
        std::fs::create_dir_all(&unpacked)?;
        unzip(path, &unpacked)?;

        // Archives often hold one folder with everything inside.
        let mut inner = unpacked.clone();
        for _ in 0..4 {
            let entries: Vec<_> = std::fs::read_dir(&inner)?.flatten().collect();
            match entries.as_slice() {
                [only] if only.file_type()?.is_dir() => inner = only.path(),
                _ => break,
            }
        }

        if inner.join("project.json").is_file() || inner.join("index.html").is_file() {
            // copy_tree leaves links behind.
            copy_tree(&inner, &folder, &mut (0, 0), 0)?;
            if inner.join("project.json").is_file() {
                let mut project = read_project(&folder)?;
                anyhow::ensure!(project.is_object(), "bad project.json");
                project["source"] = path.to_string_lossy().as_ref().into();
                std::fs::write(folder.join("project.json"), serde_json::to_string_pretty(&project)?)?;
            } else {
                describe(&folder, &name, "web", "index.html", None, path)?;
            }
            return Ok(vec![slot.folder.clone()]);
        }

        // Loose media: each file becomes its own wallpaper.
        let mut found = Vec::new();
        for entry in std::fs::read_dir(&inner)? {
            let entry = entry?;
            let file = entry.path();
            if entry.file_type()?.is_file() && importable(&file) && extension(&file) != "zip" {
                found.extend(import_all(&file, root)?);
            }
        }
        anyhow::ensure!(!found.is_empty(), "no wallpapers in the archive");
        Ok(found)
    })();
    let _ = std::fs::remove_dir_all(&unpacked);
    match result {
        Ok(found) if folder.join("project.json").is_file() => {
            slot.commit()?;
            Ok(found)
        }
        Ok(found) => {
            // Loose media became wallpapers of their own: a former import of
            // the archive as one wallpaper is gone, as before.
            let _ = std::fs::remove_dir_all(&slot.folder);
            Ok(found)
        }
        // Dropping the slot removes what was unpacked; the old copy stays.
        Err(e) => Err(e),
    }
}

/// Unpack a wallpaper whose files are at the top of the archive into `to`.
pub fn unpack(zip: &Path, to: &Path) -> Result<()> {
    let (files, bytes) = zip_size(zip)?;
    anyhow::ensure!(files <= MAX_FILES && bytes <= MAX_BYTES, "the archive is too large");
    let unpacked = to.join("unpacked");
    std::fs::create_dir_all(&unpacked)?;
    // copy_tree leaves links behind.
    let done = unzip(zip, &unpacked).and_then(|_| copy_tree(&unpacked, to, &mut (0, 0), 0));
    let _ = std::fs::remove_dir_all(&unpacked);
    done
}

/// Copy plain files and folders. Links are left out: they could point at any
/// file of the user.
fn copy_tree(from: &Path, to: &Path, total: &mut (usize, u64), depth: usize) -> Result<()> {
    anyhow::ensure!(depth < 16, "folders nested too deeply");
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if kind.is_dir() {
            copy_tree(&source, &target, total, depth + 1)?;
        } else if kind.is_file() {
            total.0 += 1;
            total.1 += entry.metadata()?.len();
            anyhow::ensure!(total.0 <= MAX_FILES && total.1 <= MAX_BYTES, "the folder is too large");
            std::fs::copy(&source, &target).with_context(|| format!("copying {}", source.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_at_once_get_a_folder_each() {
        let root = std::env::temp_dir().join(format!("wallkiln-slots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let made: Vec<PathBuf> = std::thread::scope(|all| {
            let root = &root;
            let save = |i: usize| {
                write_wallpaper(root, None, "Same", &format!("s{i}"), |to| {
                    Ok(std::fs::write(to.join("project.json"), format!("{{\"source\":\"s{i}\"}}"))?)
                })
            };
            let running: Vec<_> = (0..24).map(|i| all.spawn(move || save(i).unwrap())).collect();
            running.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let different: std::collections::BTreeSet<&PathBuf> = made.iter().collect();
        assert_eq!(different.len(), 24);
        for (i, folder) in made.iter().enumerate() {
            assert!(std::fs::read_to_string(folder.join("project.json")).unwrap().contains(&format!("\"s{i}\"")));
        }
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn temp(tag: &str) -> PathBuf {
        let tmp = std::env::temp_dir().join(format!("wallkiln-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("in")).unwrap();
        // Spelt as the system spells it: Windows may give the temporary folder a short name (RUNNER~1).
        let tmp = tmp.canonicalize().unwrap();
        #[cfg(windows)]
        let tmp = crate::plasma::plain(&tmp);
        tmp
    }

    #[test]
    fn a_library_named_in_a_roundabout_way_gets_one_spelling() {
        let tmp = temp("spelt");
        let real = spelt(&tmp).unwrap();
        assert_eq!(spelt(&tmp.join("in").join("..")).unwrap(), real);
        assert_eq!(spelt(&tmp.join("in/../in")).unwrap(), real.join("in"));
        assert!(!real.to_string_lossy().starts_with(r"\\?\"), "a plain path, as the library lists them");
        assert_eq!(spelt(&tmp.join("not there")), None, "asked again once it is there");
        // Windows' short names, where this disk has them.
        #[cfg(windows)]
        if let (Ok(long), true) = (std::env::var("ProgramFiles"), Path::new(r"C:\PROGRA~1").is_dir()) {
            if long.eq_ignore_ascii_case(r"C:\Program Files") {
                assert_eq!(spelt(Path::new(r"C:\PROGRA~1")).unwrap(), PathBuf::from(r"C:\Program Files"));
            }
        }
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn a_wallpaper_folder_from_elsewhere_is_copied_into_the_library() {
        let tmp = temp("adopt");
        let (mine, lib) = (tmp.join("in/meadow"), tmp.join("lib"));
        std::fs::create_dir_all(mine.join("assets")).unwrap();
        std::fs::write(mine.join("assets/a.png"), b"a").unwrap();
        std::fs::write(
            mine.join("project.json"),
            r#"{"title": "Apple: Meadow", "type": "web", "file": "w.html", "source": "wallkiln-editor:abc"}"#,
        )
        .unwrap();
        let copy = import(&mine, &lib).unwrap().remove(0);
        assert_eq!(copy, lib.join("Apple_ Meadow"));
        assert!(copy.join("assets/a.png").is_file() && mine.join("project.json").is_file());
        assert_eq!(read_project(&copy).unwrap()["source"], "wallkiln-editor:abc", "the editor still knows it");
        // Added again: the same one, and one in the library stays where it is.
        assert_eq!(import(&mine, &lib).unwrap(), vec![copy.clone()]);
        assert_eq!(import(&copy, &lib).unwrap(), vec![copy.clone()]);

        // Of somebody else: where it came from is remembered, as for an archive.
        let other = tmp.join("in/other");
        std::fs::create_dir_all(&other).unwrap();
        std::fs::write(other.join("project.json"), r#"{"title": "", "type": "video", "file": "v.mp4"}"#).unwrap();
        let theirs = import(&other, &lib).unwrap().remove(0);
        assert_eq!(theirs, lib.join("other"));
        assert_eq!(read_project(&theirs).unwrap()["source"], other.canonicalize().unwrap().to_string_lossy().as_ref());
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn the_same_file_is_one_wallpaper_and_a_namesake_is_another() {
        let tmp = temp("video");
        std::fs::create_dir_all(tmp.join("other")).unwrap();
        std::fs::write(tmp.join("in/rain.mp4"), b"one").unwrap();
        std::fs::write(tmp.join("other/rain.mp4"), b"two").unwrap();
        let first = import(&tmp.join("in/rain.mp4"), &tmp.join("lib")).unwrap();
        assert_eq!(import(&tmp.join("in/rain.mp4"), &tmp.join("lib")).unwrap(), first);
        assert_ne!(import(&tmp.join("other/rain.mp4"), &tmp.join("lib")).unwrap(), first);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn a_wallpaper_from_two_places_is_in_the_library_once() {
        let tmp = temp("twice");
        for (at, title, page, sound) in
            [("a", "Lake", "<p>", true), ("b", "My lake", "<p>", true), ("c", "Lake", "<b>", true), ("d", "Lake", "<p>", false)]
        {
            let folder = tmp.join(at);
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(folder.join("w.html"), page).unwrap();
            let project = serde_json::json!({"title": title, "type": "web", "file": "w.html", "general": {"properties": {"sound": {"value": sound}}}});
            std::fs::write(folder.join("project.json"), project.to_string()).unwrap();
        }
        let lib = tmp.join("lib");
        let first = import(&tmp.join("a"), &lib).unwrap();
        assert_eq!(import(&tmp.join("b"), &lib).unwrap(), first, "the same files under another title");
        assert_eq!(folders_of(&lib), first);
        // Other files, and other settings, are another wallpaper.
        assert_ne!(import(&tmp.join("c"), &lib).unwrap(), first);
        assert_ne!(import(&tmp.join("d"), &lib).unwrap(), first);
        assert_eq!(folders_of(&lib).len(), 3);
        std::fs::remove_dir_all(tmp).unwrap();
    }

    // Uses Unix sockets, symlinks or the zip and unzip programs.
    #[cfg(target_os = "linux")]
    #[test]
    fn an_exported_wallpaper_comes_back_without_your_path() {
        let tmp = temp("export");
        std::fs::write(tmp.join("in/index.html"), b"<p>").unwrap();
        std::fs::write(tmp.join("in/a.js"), b"1").unwrap();
        let first = import(&tmp.join("in"), &tmp.join("lib")).unwrap().remove(0);
        assert!(std::fs::read_to_string(first.join("project.json")).unwrap().contains("source"));

        let zip = tmp.join("out/in.zip");
        std::fs::create_dir_all(zip.parent().unwrap()).unwrap();
        assert!(!export(&first, &zip, true).unwrap());
        let listing = Command::new("unzip").arg("-p").arg(&zip).arg("project.json").output().unwrap();
        assert!(!String::from_utf8_lossy(&listing.stdout).contains("source"));

        let again = import(&zip, &tmp.join("lib2")).unwrap().remove(0);
        assert!(again.join("a.js").is_file() && again.join("index.html").is_file());
        assert!(rights_note(&again).is_none());
        let _ = std::fs::remove_dir_all(tmp);
    }

    // Uses Unix sockets, symlinks or the zip and unzip programs.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_page_comes_alone_and_a_site_folder_without_links() {
        let tmp = temp("web");
        std::fs::write(tmp.join("secret.txt"), b"x").unwrap();
        std::fs::write(tmp.join("in/index.html"), b"<p>").unwrap();
        std::fs::write(tmp.join("in/a.js"), b"1").unwrap();
        std::os::unix::fs::symlink(tmp.join("secret.txt"), tmp.join("in/link")).unwrap();

        let page = import(&tmp.join("in/index.html"), &tmp.join("lib")).unwrap();
        assert!(!page[0].join("a.js").exists());
        let site = import(&tmp.join("in"), &tmp.join("lib")).unwrap();
        assert!(site[0].join("a.js").is_file() && !site[0].join("link").exists());
        assert!(import(&tmp.join("secret.txt"), &tmp.join("lib")).is_err());
        let _ = std::fs::remove_dir_all(tmp);
    }

    // Uses Unix sockets, symlinks or the zip and unzip programs.
    #[cfg(target_os = "linux")]
    #[test]
    fn only_files_inside_the_wallpaper_are_named() {
        let tmp = temp("inside");
        std::fs::create_dir_all(tmp.join("in/sub")).unwrap();
        std::fs::write(tmp.join("in/sub/a.jpg"), b"a").unwrap();
        std::fs::write(tmp.join("secret.txt"), b"x").unwrap();
        std::os::unix::fs::symlink(tmp.join("secret.txt"), tmp.join("in/link")).unwrap();
        let folder = tmp.join("in");
        assert_eq!(inside(&folder, "sub/a.jpg"), Some(folder.join("sub/a.jpg")));
        assert_eq!(inside(&folder, "./sub/a.jpg"), Some(folder.join("./sub/a.jpg")));
        for name in ["../secret.txt", "sub/../../secret.txt", "link", "missing.jpg", "", "."] {
            assert_eq!(inside(&folder, name), None, "{name}");
        }
        assert_eq!(inside(&folder, &tmp.join("secret.txt").to_string_lossy()), None);
        assert_eq!(inside(&folder, &folder.join("sub/a.jpg").to_string_lossy()), None);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn an_export_never_copies_a_preview_from_outside() {
        let tmp = temp("preview");
        let (folder, stage) = (tmp.join("in"), tmp.join("stage"));
        std::fs::create_dir_all(&stage).unwrap();
        let outside = tmp.join("outside.jpg");
        std::fs::write(&outside, b"not yours").unwrap();
        for name in [outside.to_string_lossy().to_string(), "../outside.jpg".into()] {
            assert_eq!(copy_preview(&folder, &stage, Some(&name)).unwrap(), None, "{name}");
            assert_eq!(std::fs::read(&outside).unwrap(), b"not yours");
        }
        assert!(std::fs::read_dir(&stage).unwrap().next().is_none());

        std::fs::create_dir_all(folder.join("shots")).unwrap();
        std::fs::write(folder.join("shots/p.jpg"), b"p").unwrap();
        assert_eq!(copy_preview(&folder, &stage, Some("shots/p.jpg")).unwrap().as_deref(), Some("shots/p.jpg"));
        assert_eq!(std::fs::read(stage.join("shots/p.jpg")).unwrap(), b"p");
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn a_project_with_a_byte_order_mark_is_read() {
        let tmp = temp("bom");
        std::fs::write(tmp.join("in/project.json"), "\u{feff}{\"type\":\"video\",\"file\":\"v.mp4\"}").unwrap();
        let project = read_project(&tmp.join("in")).unwrap();
        assert_eq!(project_kind(&project), "video");
        assert_eq!(project["file"], "v.mp4");
        let _ = std::fs::remove_dir_all(tmp);
    }

    // Uses Unix sockets, symlinks or the zip and unzip programs.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_broken_archive_keeps_the_former_import() {
        let tmp = temp("reimport");
        std::fs::write(tmp.join("in/index.html"), b"<p>").unwrap();
        std::fs::write(tmp.join("in/data.txt"), "A".repeat(4096)).unwrap();
        let zip = tmp.join("site.zip");
        let made = Command::new("zip").args(["-q", "-0", "-r"]).arg(&zip).arg(".").current_dir(tmp.join("in")).status().unwrap();
        assert!(made.success());
        let lib = tmp.join("lib");
        let first = import(&zip, &lib).unwrap().remove(0);
        assert!(first.join("data.txt").is_file());

        // Same archive, damaged contents: the listing still reads, unpacking fails.
        let mut bytes = std::fs::read(&zip).unwrap();
        let at = bytes.windows(64).position(|w| w.iter().all(|&b| b == b'A')).unwrap();
        bytes[at..at + 64].fill(b'B');
        std::fs::write(&zip, bytes).unwrap();
        assert!(import(&zip, &lib).is_err());

        assert_eq!(std::fs::read_to_string(first.join("data.txt")).unwrap(), "A".repeat(4096));
        assert!(first.join("index.html").is_file() && first.join("project.json").is_file());
        let names: Vec<_> = std::fs::read_dir(&lib).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(names, [first.file_name().unwrap()], "no unfinished import is left");
        let _ = std::fs::remove_dir_all(tmp);
    }
}

/// The kind of a Wallpaper Engine wallpaper: its `type`, or, when that is
/// missing (some that come with Wallpaper Engine), what its `file` is.
pub fn project_kind(project: &serde_json::Value) -> String {
    if let Some(kind) = project["type"].as_str().filter(|t| !t.is_empty()) {
        return kind.to_ascii_lowercase();
    }
    let file = project["file"].as_str().unwrap_or("");
    match extension(Path::new(file)).as_str() {
        "json" => "scene",
        "html" | "htm" => "web",
        "mp4" | "webm" | "mkv" | "avi" | "mov" => "video",
        "png" | "jpg" | "jpeg" | "gif" | "bmp" => "image",
        "exe" => "application",
        _ => "",
    }
    .to_owned()
}

/// A Wallpaper Engine preset has no files of its own: it names the wallpaper it
/// is made from (`dependency`, a sibling Workshop folder) and changes some of its
/// settings (`preset`). Gives that wallpaper's folder and the changed values;
/// an ordinary wallpaper gives itself and no values.
pub fn resolve_preset(folder: &Path) -> (PathBuf, serde_json::Map<String, serde_json::Value>) {
    let Some(project) = read_project(folder).ok() else { return (folder.to_path_buf(), Default::default()) };
    let has_type = !project_kind(&project).is_empty();
    let dependency = project["dependency"].as_str().filter(|d| !d.is_empty() && !d.contains(['/', '\\', '.']));
    let base = match (has_type, dependency, folder.parent()) {
        (false, Some(id), Some(parent)) => {
            if parent.join(id).join("project.json").is_file() {
                Some(parent.join(id))
            } else {
                // In the library folders are named after titles, not numbers.
                // The wallpaper itself goes before one that takes its place.
                workshop_sibling(parent, id, is_workshop_item)
                    .or_else(|| downloaded(id))
                    .or_else(|| crate::standin::folder(id))
                    .or_else(|| workshop_sibling(parent, id, takes_place_of))
                    .or_else(|| installed_stand_in(id))
            }
        }
        _ => None,
    };
    match base {
        Some(base) => (base, project["preset"].as_object().cloned().unwrap_or_default()),
        None => (folder.to_path_buf(), Default::default()),
    }
}

/// Workshop wallpaper `id` for a preset that lies apart from it: copied from
/// Wallpaper Engine, or where Steam keeps it.
fn downloaded(id: &str) -> Option<PathBuf> {
    // Tests must not depend on what this computer has in Steam.
    if cfg!(test) {
        return None;
    }
    let root = root()?;
    let steam = steam_libraries().into_iter().map(|apps| apps.join("workshop/content/431960").join(id));
    std::iter::once(root.join(WE_FOLDER).join(id))
        .chain(steam)
        .find(|p| read_project(p).is_ok_and(|project| !project_kind(&project).is_empty()))
}

/// One in the library's own folder, for a preset that lies elsewhere.
fn installed_stand_in(id: &str) -> Option<PathBuf> {
    // Nor on what is in the user's library.
    if cfg!(test) {
        return None;
    }
    workshop_sibling(&root()?, id, takes_place_of)
}

fn takes_place_of(project: &serde_json::Value, id: &str) -> bool {
    stands_for(project).iter().any(|s| s == id)
}

fn is_workshop_item(project: &serde_json::Value, id: &str) -> bool {
    let workshop = &project["workshopid"];
    workshop.as_str() == Some(id) || workshop.as_u64().is_some_and(|n| n.to_string() == id)
}

/// Numbers of the Workshop wallpapers that a wallpaper made for WallKiln can
/// take the place of, for presets whose own one is missing.
pub fn stands_for(project: &serde_json::Value) -> Vec<String> {
    project["stands_for"].as_array().into_iter().flatten().filter_map(|v| v.as_str()).map(str::to_owned).collect()
}

/// The number of the Workshop wallpaper a preset is made from, when neither
/// that nor anything in its place is here.
#[cfg(test)]
pub fn missing_dependency(folder: &Path) -> Option<String> {
    let project = read_project(folder).ok()?;
    let id = project["dependency"].as_str().filter(|d| !d.is_empty())?;
    (project_kind(&project).is_empty() && resolve_preset(folder).0 == folder).then(|| id.to_owned())
}

/// The folder among those in `parent` whose project.json `fits` Workshop item `id`.
fn workshop_sibling(parent: &Path, id: &str, fits: impl Fn(&serde_json::Value, &str) -> bool) -> Option<PathBuf> {
    std::fs::read_dir(parent)
        .ok()?
        .flatten()
        .map(|e| e.path())
        // Unfinished imports (".name.part") are not wallpapers yet.
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .find(|p| read_project(p).is_ok_and(|project| fits(&project, id) && !project_kind(&project).is_empty()))
}

/// A video that a preset brought itself (Wallpaper Engine keeps a user's own
/// background video in it), for when the wallpaper it is made from is missing.
pub fn preset_video(folder: &Path) -> Option<PathBuf> {
    let is_video = |p: &Path| p.is_file() && matches!(extension(p).as_str(), "mp4" | "webm" | "mkv" | "avi" | "mov");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(std::fs::read_dir(&path).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| is_video(p)));
        } else if is_video(&path) {
            found.push(path);
        }
    }
    // The biggest one is the background, not a short clip.
    found.into_iter().max_by_key(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0))
}

#[cfg(test)]
mod preset_tests {
    use super::resolve_preset;

    #[test]
    fn a_preset_leads_to_the_wallpaper_it_is_made_from() {
        let root = std::env::temp_dir().join(format!("wallkiln-preset-{}", std::process::id()));
        let (base, preset) = (root.join("100"), root.join("200"));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(&preset).unwrap();
        std::fs::write(base.join("project.json"), r#"{"type":"web","file":"index.html"}"#).unwrap();
        std::fs::write(preset.join("project.json"), r#"{"dependency":"100","preset":{"schemecolor":"1 0 0"}}"#).unwrap();
        let (folder, values) = resolve_preset(&preset);
        assert_eq!(folder, base);
        assert_eq!(values["schemecolor"], "1 0 0");
        // A wallpaper with a type of its own is never redirected.
        assert_eq!(resolve_preset(&base).0, base);
        std::fs::remove_dir_all(&root).unwrap();
    }
}
