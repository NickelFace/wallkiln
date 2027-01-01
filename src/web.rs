// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! web.rs — make a copy of a web wallpaper that cannot reach the network.
//!
//! The page is somebody else's code. A content security policy written into the
//! HTML itself is enforced by the parser for every kind of request, WebSocket
//! included, so the pages are copied and the policy added to the copy. The
//! user's files are never changed.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

#[cfg(not(windows))]
const POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" \
    content=\"default-src file: data: blob: 'unsafe-inline' 'unsafe-eval'\">";
/// On Windows the page is served from a made-up host of its own (`win_web.rs`),
/// which is `'self'`, and the files the user chose for it from others made up like it;
/// every real host stays out of reach.
#[cfg(windows)]
const POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" \
    content=\"default-src 'self' https://*.wallkiln.example data: blob: 'unsafe-inline' 'unsafe-eval'\">";
/// For a page the user let use the internet: secure hosts too.
#[cfg(windows)]
const ONLINE_POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" \
    content=\"default-src 'self' https: wss: data: blob: 'unsafe-inline' 'unsafe-eval'\">";
/// With PageGuard watching the disk the page may also use https and wss.
#[cfg(not(windows))]
const ONLINE_POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" \
    content=\"default-src file: data: blob: https: wss: 'unsafe-inline' 'unsafe-eval'\">";

/// The policy goes first, only a doctype may stay in front of it.
fn with_policy(html: &str, policy: &str) -> String {
    let body = html.trim_start_matches('\u{feff}');
    let lead = body.len() - body.trim_start().len();
    let rest = &body[lead..];
    let at =
        if rest.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("<!doctype")) { rest.find('>').map_or(0, |i| lead + i + 1) } else { 0 };
    format!("{}{policy}{}", &body[..at], &body[at..])
}

fn copy(from: &Path, to: &Path, depth: usize, policy: &str) -> Result<()> {
    anyhow::ensure!(depth < 16, "folders nested too deeply");
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        // Links are left out: they could point at any file of the user.
        let kind = entry.file_type()?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if kind.is_dir() {
            copy(&source, &target, depth + 1, policy)?;
        } else if kind.is_file() {
            let extension = source.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if matches!(extension.as_str(), "html" | "htm" | "xhtml") {
                let bytes = std::fs::read(&source)?;
                std::fs::write(&target, with_policy(&String::from_utf8_lossy(&bytes), policy))?;
            } else {
                std::fs::copy(&source, &target).with_context(|| format!("copying {}", source.display()))?;
            }
        }
    }
    Ok(())
}

/// The settings of a web wallpaper with the values they have now: project.json's
/// properties with the preset's values, then those of earlier versions'
/// file, then the user's (`we::user_file`). `original` is the folder picked.
pub fn chosen(original: &Path) -> anyhow::Result<serde_json::Value> {
    let (base, preset) = crate::library::resolve_preset(original);
    let mut properties = crate::library::read_project(&base)?["general"]["properties"].take();
    for (name, mut value) in preset {
        if let Some(property) = properties.get_mut(&name).and_then(|p| p.as_object_mut()) {
            // A preset brings its files along; its values name them from its own folder.
            if property.get("type").and_then(|t| t.as_str()) == Some("file") {
                if let Some(own) = value.as_str().and_then(|v| crate::library::inside(original, v)).and_then(|p| p.canonicalize().ok()) {
                    value = own.to_string_lossy().into_owned().into();
                }
            }
            property.insert("value".into(), value);
        }
    }
    if let (Some(config), Some(id)) = (dirs::config_dir(), original.file_name()) {
        with_overrides(&mut properties, &config.join("wallkiln/web").join(format!("{}.json", id.to_string_lossy())));
    }
    if let Some(file) = crate::we::user_file(original) {
        with_overrides(&mut properties, &file);
    }
    if let Some(file) = crate::we::playlist_file_in_force(original) {
        with_overrides(&mut properties, &file);
    }
    Ok(properties)
}

/// The same as the page gets them.
pub fn properties(original: &Path) -> anyhow::Result<String> {
    let mut properties = chosen(original)?;
    for property in properties.as_object_mut().into_iter().flat_map(|all| all.values_mut()) {
        if property["type"] == "directory" {
            let video = property["fileType"].as_str().is_some_and(|t| t.eq_ignore_ascii_case("video"));
            let files = property["value"].as_str().filter(|v| !v.is_empty()).map(|folder| files_of(Path::new(folder), video));
            property[FILES] = files.unwrap_or_default().into();
            continue;
        }
        let path = property["value"].as_str().filter(|_| property["type"] == "file").and_then(file_value);
        if let Some(path) = path {
            property["value"] = path.into();
        } else if let Some(value) = property.get("value").cloned() {
            property["value"] = crate::we::switch(property, value);
        }
    }
    Ok(properties.to_string())
}

/// Under this name a folder setting carries its files to the page's shim.
const FILES: &str = "wallkilnFiles";
/// No page gets more files than this, however large the folder.
const MOST_FILES: usize = 2000;

/// The pictures (or videos) of a folder the user chose and of its folders,
/// sorted, as whole paths. Links are not followed: they could lead anywhere.
fn files_of(folder: &Path, video: bool) -> Vec<String> {
    let wanted: &[&str] = if video { &["webm", "ogv", "ogg"] } else { &["png", "apng", "jpg", "jpeg", "bmp", "gif", "svg", "webp"] };
    let mut found = Vec::new();
    let mut folders = vec![(folder.to_path_buf(), 0)];
    while let Some((folder, depth)) = folders.pop() {
        for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let Ok(kind) = entry.file_type() else { continue };
            let path = entry.path();
            if kind.is_dir() && depth < 4 {
                folders.push((path, depth + 1));
            } else if kind.is_file()
                && path.extension().and_then(|e| e.to_str()).is_some_and(|e| wanted.iter().any(|w| e.eq_ignore_ascii_case(w)))
            {
                found.push(with_slashes(&path.to_string_lossy()));
            }
        }
    }
    found.sort();
    found.truncate(MOST_FILES);
    found
}

/// `C:\\a\\b` as `C:/a/b`; elsewhere a path as it is.
fn with_slashes(path: &str) -> String {
    if cfg!(windows) {
        path.strip_prefix(r"\\?\").unwrap_or(path).replace('\\', "/")
    } else {
        path.to_owned()
    }
}

/// A whole path without what comes before its first name, or on Windows before its drive.
fn from_root(path: &str) -> Option<String> {
    let path = with_slashes(path);
    if cfg!(windows) {
        let drive = path.as_bytes();
        return (drive.len() > 3 && drive[0].is_ascii_alphabetic() && &drive[1..3] == b":/").then_some(path);
    }
    path.strip_prefix('/').map(str::to_owned)
}

/// A file the user chose as pages expect it: they put `file:///` before it.
fn file_value(path: &str) -> Option<String> {
    let path = from_root(path)?;
    let encoded = path.bytes().map(|b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' | b'~' => (b as char).to_string(),
        b => format!("%{b:02X}"),
    });
    Some(encoded.collect())
}

/// Copy the wallpaper into `root/<folder name>` and return the page to open.
/// `internet`: the page may reach secure hosts (on Windows because the user
/// let it, on Linux because PageGuard is installed).
pub fn prepare(folder: &Path, page: &str, root: &Path, internet: bool) -> Result<PathBuf> {
    let policy = if internet { ONLINE_POLICY } else { POLICY };
    let folder = folder.canonicalize()?;
    let source = folder.join(page).canonicalize().with_context(|| format!("no page {page}"))?;
    let relative = source.strip_prefix(&folder).context("the page lies outside the wallpaper folder")?;
    let name = folder.file_name().context("bad wallpaper folder")?;
    let target = root.join(name);
    // A page that is being shown keeps its folder busy on Windows, and a file
    // can stay busy a while after it: the new copy then goes beside it.
    let name = name.to_string_lossy();
    let candidates: Vec<PathBuf> = std::iter::once(target).chain((2..=COPIES).map(|n| root.join(format!("{name}{SECOND}{n}")))).collect();
    let mut first_error = None;
    let mut found = None;
    'search: for tries in [1, TRIES] {
        for c in &candidates {
            match clear(c, tries) {
                Ok(()) => {
                    found = Some(c.clone());
                    break 'search;
                }
                Err(e) => {
                    first_error.get_or_insert(e);
                }
            }
        }
    }
    let target = match (found, first_error) {
        (Some(t), _) => t,
        (None, Some(e)) => return Err(e),
        (None, None) => unreachable!("there is always a candidate"),
    };
    copy(&folder, &target, 0, policy)?;
    Ok(target.join(relative))
}

/// A preset keeps files of its own (a background video, pictures) in `files`,
/// and its values name them from there. Put them beside `page`'s copy, which
/// `prepare` made in `root`.
pub fn add_preset_files(preset: &Path, page: &Path, root: &Path, internet: bool) -> Result<()> {
    let files = preset.join("files");
    // Not through a link: it could lead to any folder of the user.
    if !std::fs::symlink_metadata(&files).is_ok_and(|m| m.file_type().is_dir()) {
        return Ok(());
    }
    let copy_name = page.strip_prefix(root)?.components().next().context("the page lies outside its copy")?;
    let target = root.join(copy_name).join("files");
    anyhow::ensure!(!target.exists(), "the wallpaper has a folder of that name itself");
    copy(&files, &target, 0, if internet { ONLINE_POLICY } else { POLICY })
}

/// Copies of a page beside the first, named `<name>~2` … `<name>~<COPIES>`,
/// used while the first is busy.
pub const SECOND: &str = "~";
const COPIES: u32 = 6;

/// `%20` and the like in a file address.
pub fn unescape(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| path.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The folder name of the first copy, for a folder that may be another copy.
pub fn first_copy(name: &str) -> &str {
    match name.rsplit_once(SECOND) {
        Some((base, n)) if n.parse::<u32>().is_ok_and(|n| (2..=COPIES).contains(&n)) => base,
        _ => name,
    }
}

/// On Windows a file lets go a little after the page that read it (or after
/// a virus scanner has looked at it): a few more tries, a quarter second apart.
const TRIES: u32 = if cfg!(windows) { 8 } else { 1 };

fn clear(target: &Path, tries: u32) -> Result<()> {
    for attempt in 1..=tries {
        if !target.exists() {
            return Ok(());
        }
        match std::fs::remove_dir_all(target) {
            Ok(()) => return Ok(()),
            Err(e) if attempt == tries => {
                return Err(e).with_context(|| format!("removing the old copy {}", target.display()));
            }
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(250)),
        }
    }
    Ok(())
}

/// Put the user's own values over the defaults of project.json. `overrides` is
/// `{"property": value, ...}`; names the wallpaper does not have are ignored.
pub fn with_overrides(properties: &mut serde_json::Value, overrides: &Path) {
    let Ok(text) = std::fs::read_to_string(overrides) else {
        return;
    };
    match serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&text) {
        Ok(values) => {
            for (name, value) in values {
                if let Some(property) = properties.get_mut(&name).and_then(|p| p.as_object_mut()) {
                    property.insert("value".into(), value);
                }
            }
        }
        Err(e) => log::warn!("ignoring {}: {e}", overrides.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chosen_folder_gives_its_pictures_and_not_other_files() {
        let root = std::env::temp_dir().join(format!("wallkiln-folder-{}", std::process::id()));
        std::fs::create_dir_all(root.join("more")).unwrap();
        for name in ["b.PNG", "a.jpg", "notes.txt", "clip.webm", "more/c.webp"] {
            std::fs::write(root.join(name), b"").unwrap();
        }
        let names =
            |video| files_of(&root, video).iter().map(|f| f[root.to_string_lossy().len() + 1..].replace('\\', "/")).collect::<Vec<_>>();
        assert_eq!(names(false), ["a.jpg", "b.PNG", "more/c.webp"]);
        assert_eq!(names(true), ["clip.webm"]);
        assert!(files_of(&root.join("missing"), false).is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    // Windows pages do not get these paths.
    #[cfg(not(windows))]
    #[test]
    fn a_preset_gives_the_page_its_own_files() {
        let root = std::env::temp_dir().join(format!("wallkiln-presetfile-{}", std::process::id()));
        let (base, preset) = (root.join("100"), root.join("200"));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(preset.join("files")).unwrap();
        std::fs::write(preset.join("files/clip.webm"), b"").unwrap();
        std::fs::write(
            base.join("project.json"),
            r#"{"type":"web","file":"index.html","general":{"properties":{"clip":{"type":"file","value":""}}}}"#,
        )
        .unwrap();
        std::fs::write(preset.join("project.json"), r#"{"dependency":"100","preset":{"clip":"files/clip.webm"}}"#).unwrap();
        let properties: serde_json::Value = serde_json::from_str(&super::properties(&preset).unwrap()).unwrap();
        let value = properties["clip"]["value"].as_str().unwrap().to_owned();
        assert!(value.ends_with("200/files/clip.webm") && !value.starts_with('/'), "{value}");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn a_chosen_file_is_part_of_an_address() {
        assert_eq!(file_value(r"C:\Me\My #1.png").as_deref(), Some("C%3A/Me/My%20%231.png"));
        assert_eq!(file_value(r"files\a.png"), None);
    }

    #[cfg(not(windows))]
    #[test]
    fn a_chosen_file_is_part_of_an_address() {
        assert_eq!(file_value("/home/me/My #1 é.png").as_deref(), Some("home/me/My%20%231%20%C3%A9.png"));
        assert_eq!(file_value("file.png"), None);
    }

    #[test]
    fn a_page_gets_a_switch_written_as_text_as_a_switch() {
        let root = std::env::temp_dir().join(format!("wallkiln-switch-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("project.json"),
            r#"{"type":"web","file":"index.html","general":{"properties":{"rings":{"type":"bool","value":"true"}}}}"#,
        )
        .unwrap();
        let properties: serde_json::Value = serde_json::from_str(&super::properties(&root).unwrap()).unwrap();
        assert_eq!(properties["rings"]["value"], serde_json::json!(true));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn policy_comes_before_anything_that_can_load() {
        for page in ["<!DOCTYPE html>\n<html><script src=x></script>", "\u{feff}<script></script>", "Grüße"] {
            let out = with_policy(page, POLICY);
            let at = out.find("Content-Security-Policy").unwrap();
            assert!(out.find("<script").is_none_or(|s| at < s), "{out}");
        }
        assert!(with_policy("<!doctype html><p>", POLICY).starts_with("<!doctype html><meta"));
    }

    #[test]
    fn the_files_of_a_preset_lie_beside_the_page() {
        let tmp = std::env::temp_dir().join(format!("wallkiln-preset-files-{}", std::process::id()));
        let (base, preset, root) = (tmp.join("Base"), tmp.join("Preset"), tmp.join("web"));
        std::fs::create_dir_all(&base).unwrap();
        std::fs::create_dir_all(preset.join("files")).unwrap();
        std::fs::write(base.join("index.html"), "<p>").unwrap();
        std::fs::write(preset.join("files/a.webm"), "v").unwrap();
        let page = prepare(&base, "index.html", &root, false).unwrap();
        add_preset_files(&preset, &page, &root, false).unwrap();
        assert_eq!(std::fs::read(page.with_file_name("files").join("a.webm")).unwrap(), b"v");
        // A preset without files adds nothing.
        add_preset_files(&base, &page, &root, false).unwrap();
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn only_the_online_policy_names_other_hosts() {
        assert!(!POLICY.replace("https://*.wallkiln.example", "").contains("https:"));
        assert!(ONLINE_POLICY.contains("https:") && !ONLINE_POLICY.contains("http: "));
    }
}
