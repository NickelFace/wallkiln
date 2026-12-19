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
/// which is `'self'`; every other host stays out of reach.
#[cfg(windows)]
const POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" \
    content=\"default-src 'self' data: blob: 'unsafe-inline' 'unsafe-eval'\">";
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

/// The settings of a web wallpaper as the page gets them: project.json's
/// properties with the preset's values, then those of earlier versions'
/// file, then the user's (`we::user_file`). `original` is the folder picked.
pub fn properties(original: &Path) -> anyhow::Result<String> {
    let (base, preset) = crate::library::resolve_preset(original);
    let mut properties = crate::library::read_project(&base)?["general"]["properties"].take();
    for (name, value) in preset {
        if let Some(property) = properties.get_mut(&name).and_then(|p| p.as_object_mut()) {
            property.insert("value".into(), value);
        }
    }
    if let (Some(config), Some(id)) = (dirs::config_dir(), original.file_name()) {
        with_overrides(&mut properties, &config.join("wallkiln/web").join(format!("{}.json", id.to_string_lossy())));
    }
    if let Some(file) = crate::we::user_file(original) {
        with_overrides(&mut properties, &file);
    }
    real_switches(&mut properties);
    Ok(properties.to_string())
}

/// Some project.json files write a switch as text (`"value": "true"`).
/// Wallpaper Engine gives the page a real `true`, and pages compare with `===`.
fn real_switches(properties: &mut serde_json::Value) {
    for property in properties.as_object_mut().into_iter().flat_map(|p| p.values_mut()) {
        if property["type"].as_str().is_some_and(|t| t.eq_ignore_ascii_case("bool")) {
            if let Some(value) = property.get_mut("value") {
                real_switch(value);
            }
        }
    }
}

/// Make `"true"` and `"false"` the values they name; anything else stays.
pub fn real_switch(value: &mut serde_json::Value) {
    match value.as_str().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("true") => *value = true.into(),
        Some("false") => *value = false.into(),
        _ => {}
    }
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
    fn policy_comes_before_anything_that_can_load() {
        for page in ["<!DOCTYPE html>\n<html><script src=x></script>", "\u{feff}<script></script>", "Grüße"] {
            let out = with_policy(page, POLICY);
            let at = out.find("Content-Security-Policy").unwrap();
            assert!(out.find("<script").is_none_or(|s| at < s), "{out}");
        }
        assert!(with_policy("<!doctype html><p>", POLICY).starts_with("<!doctype html><meta"));
    }

    #[test]
    fn switches_written_as_text_become_real_ones() {
        let mut p = serde_json::json!({
            "rings": {"type": "bool", "value": "true"},
            "cycle": {"type": "bool", "value": "false"},
            "plain": {"type": "bool", "value": true},
            "empty": {"type": "bool"},
            "title": {"type": "textinput", "value": "true"},
            "height": {"type": "slider", "value": "150"},
        });
        real_switches(&mut p);
        assert_eq!(p["rings"]["value"], true);
        assert_eq!(p["cycle"]["value"], false);
        assert_eq!(p["plain"]["value"], true);
        assert!(p["empty"].get("value").is_none());
        assert_eq!(p["title"]["value"], "true");
        assert_eq!(p["height"]["value"], "150");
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
        assert!(!POLICY.contains("https:"));
        assert!(ONLINE_POLICY.contains("https:") && !ONLINE_POLICY.contains("http: "));
    }
}
