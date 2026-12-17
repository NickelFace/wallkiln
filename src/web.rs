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

const POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" \
    content=\"default-src file: data: blob: 'unsafe-inline' 'unsafe-eval'\">";
/// With PageGuard watching the disk the page may also use https and wss.
const ONLINE_POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" \
    content=\"default-src file: data: blob: https: wss: 'unsafe-inline' 'unsafe-eval'\">";

/// The policy goes first, only a doctype may stay in front of it.
fn with_policy(html: &str, online: bool) -> String {
    let policy = if online { ONLINE_POLICY } else { POLICY };
    let body = html.trim_start_matches('\u{feff}');
    let lead = body.len() - body.trim_start().len();
    let rest = &body[lead..];
    let at =
        if rest.get(..9).is_some_and(|s| s.eq_ignore_ascii_case("<!doctype")) { rest.find('>').map_or(0, |i| lead + i + 1) } else { 0 };
    format!("{}{policy}{}", &body[..at], &body[at..])
}

fn copy(from: &Path, to: &Path, depth: usize, online: bool) -> Result<()> {
    anyhow::ensure!(depth < 16, "folders nested too deeply");
    std::fs::create_dir_all(to)?;
    for entry in std::fs::read_dir(from)? {
        let entry = entry?;
        // Links are left out: they could point at any file of the user.
        let kind = entry.file_type()?;
        let (source, target) = (entry.path(), to.join(entry.file_name()));
        if kind.is_dir() {
            copy(&source, &target, depth + 1, online)?;
        } else if kind.is_file() {
            let extension = source.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
            if matches!(extension.as_str(), "html" | "htm" | "xhtml") {
                let bytes = std::fs::read(&source)?;
                std::fs::write(&target, with_policy(&String::from_utf8_lossy(&bytes), online))?;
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
    for property in properties.as_object_mut().into_iter().flat_map(|all| all.values_mut()) {
        let path = property["value"].as_str().filter(|_| property["type"] == "file").and_then(file_value);
        if let Some(path) = path {
            property["value"] = path.into();
        }
    }
    Ok(properties.to_string())
}

/// A file the user chose as pages expect it: they put `file:///` before it.
fn file_value(path: &str) -> Option<String> {
    let encoded = path.strip_prefix('/')?.bytes().map(|b| match b {
        b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'/' | b'.' | b'-' | b'_' | b'~' => (b as char).to_string(),
        b => format!("%{b:02X}"),
    });
    Some(encoded.collect())
}

/// Copy the wallpaper into `root/<folder name>` and return the page to open.
/// `online`: PageGuard is installed, so the page may reach the network.
pub fn prepare(folder: &Path, page: &str, root: &Path, online: bool) -> Result<PathBuf> {
    let folder = folder.canonicalize()?;
    let source = folder.join(page).canonicalize().with_context(|| format!("no page {page}"))?;
    let relative = source.strip_prefix(&folder).context("the page lies outside the wallpaper folder")?;
    let name = folder.file_name().context("bad wallpaper folder")?;
    let target = root.join(name);
    if target.exists() {
        std::fs::remove_dir_all(&target)?;
    }
    copy(&folder, &target, 0, online)?;
    Ok(target.join(relative))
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

    #[test]
    fn a_chosen_file_is_part_of_an_address() {
        assert_eq!(file_value("/home/me/My #1 é.png").as_deref(), Some("home/me/My%20%231%20%C3%A9.png"));
        assert_eq!(file_value("file.png"), None);
    }

    #[test]
    fn policy_comes_before_anything_that_can_load() {
        for page in ["<!DOCTYPE html>\n<html><script src=x></script>", "\u{feff}<script></script>", "Grüße"] {
            let out = with_policy(page, false);
            let at = out.find("Content-Security-Policy").unwrap();
            assert!(out.find("<script").is_none_or(|s| at < s), "{out}");
        }
        assert!(with_policy("<!doctype html><p>", false).starts_with("<!doctype html><meta"));
    }
}
