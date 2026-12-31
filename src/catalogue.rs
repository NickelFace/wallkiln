// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! catalogue.rs — wallpapers to download, and getting them ready for that.
//!
//! The catalogue is a few plain files on a web server:
//!
//! ```text
//! /v1/catalogue.json                        what there is (`Item`)
//! /v1/previews/<id>-<version>.jpg
//! /v1/wallpapers/<id>-<version>.zip
//! ```
//!
//! A file never changes: a new version of a wallpaper has new names. What was
//! downloaded is compared with the checksum in the list before it is opened,
//! programs are refused, and only then it goes into the library. Nothing about
//! the user is sent. The list is read when Discover is opened.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sha2::Digest;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Used unless `catalogue` in config.toml names another one.
const ADDRESS: &str = "https://wallkiln.maks.top";
/// How `source` in project.json begins for a wallpaper from here.
const SOURCE: &str = "wallkiln-catalogue:";
const FORMAT: u32 = 1;
const MAX_LIST: u64 = 4 << 20;
const MAX_PREVIEW: u64 = 4 << 20;
const MAX_WALLPAPER: u64 = 2 << 30;
const KINDS: [&str; 4] = ["web", "video", "image", "scene"];
/// Files that Windows would run. No wallpaper of the catalogue needs one.
const PROGRAMS: [&str; 18] =
    ["exe", "dll", "com", "scr", "bat", "cmd", "ps1", "vbs", "vbe", "wsf", "hta", "msi", "msix", "lnk", "url", "reg", "cpl", "jar"];

/// One wallpaper of the catalogue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Small letters, digits and dashes: part of the file names.
    pub id: String,
    pub version: u32,
    pub title: String,
    pub author: String,
    pub license: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "type")]
    pub kind: String,
    /// Size and SHA-256 of the ZIP.
    pub bytes: u64,
    pub sha256: String,
}

#[derive(Serialize, Deserialize)]
struct List {
    format: u32,
    wallpapers: Vec<serde_json::Value>,
}

impl Item {
    fn check(&self) -> Result<()> {
        anyhow::ensure!(is_id(&self.id), "bad id");
        anyhow::ensure!(self.version > 0, "no version");
        anyhow::ensure!(
            !self.title.trim().is_empty() && !self.author.trim().is_empty() && !self.license.trim().is_empty(),
            "no title, author or license"
        );
        anyhow::ensure!(KINDS.contains(&self.kind.as_str()), "unknown type {}", self.kind);
        anyhow::ensure!((1..=MAX_WALLPAPER).contains(&self.bytes), "bad size");
        anyhow::ensure!(self.sha256.len() == 64 && self.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "bad checksum");
        Ok(())
    }

    /// The name of its files, without the extension.
    pub fn name(&self) -> String {
        format!("{}-{}", self.id, self.version)
    }
}

fn is_id(id: &str) -> bool {
    (1..=80).contains(&id.len()) && !id.starts_with('-') && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

// ── Getting files ─────────────────────────────────────────────────────────────

fn address() -> Result<String> {
    let config = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    let address = config.catalogue.filter(|a| !a.trim().is_empty()).unwrap_or_else(|| ADDRESS.into());
    let address = address.trim().trim_end_matches('/').to_owned();
    anyhow::ensure!(is_safe(&address), "the address of the catalogue must begin with https://");
    Ok(address)
}

/// Encrypted, or on this computer, for trying a catalogue out.
fn is_safe(address: &str) -> bool {
    let rest = address.strip_prefix("http://").map(|r| r.split(['/', ':']).next().unwrap_or(""));
    address.starts_with("https://") || rest.is_some_and(|host| host == "127.0.0.1" || host == "localhost")
}

/// curl, which Windows 10 has and the .deb recommends.
fn curl() -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // By its full path: a file of that name elsewhere is not it.
        let system = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from);
        let mut command = Command::new(system.join("System32").join("curl.exe"));
        command.creation_flags(0x0800_0000); // no console window
        command
    }
    #[cfg(not(windows))]
    Command::new("curl")
}

/// What to tell when curl ends with `code`.
fn trouble(code: Option<i32>) -> &'static str {
    match code {
        Some(5..=7) => "The catalogue cannot be reached. Is this computer online?",
        Some(28) => "The catalogue did not answer in time.",
        Some(35 | 51 | 53 | 54 | 58 | 59 | 60 | 66 | 77 | 80 | 82 | 83) => "No secure connection to the catalogue could be made.",
        _ => "The catalogue could not be read.",
    }
}

/// Get `path` from the catalogue into the file `to`; `false` when it is not
/// there. `got` counts the bytes; `stop` ends it.
pub fn get(path: &str, to: &Path, most: u64, got: &AtomicU64, stop: &AtomicBool) -> Result<bool> {
    fetch(&format!("{}/v1/{path}", address()?), to, most, got, stop, false)
}

/// Get `url` into the file `to`, as `get` does. With `follow`, redirects are
/// followed, over https only: GitHub hands its files out from another host.
pub fn fetch(url: &str, to: &Path, most: u64, got: &AtomicU64, stop: &AtomicBool, follow: bool) -> Result<bool> {
    let part = to.with_extension("part");
    std::fs::create_dir_all(to.parent().context("bad path")?)?;
    let _ = std::fs::remove_file(&part);
    let mut command = curl();
    // No settings of the user.
    command.args(["--disable", "--silent", "--connect-timeout", "15"]);
    if follow {
        command.args(["--location", "--max-redirs", "5", "--proto", "=https", "--proto-redir", "=https"]);
    } else {
        // No redirects to elsewhere.
        command.args(["--max-redirs", "0", "--proto", "=https,http"]);
    }
    let mut child = command
        .args(["--speed-limit", "100", "--speed-time", "30", "--user-agent", "WallKiln", "--write-out", "%{http_code}"])
        .arg("--max-filesize")
        .arg(most.to_string())
        .arg("--output")
        .arg(&part)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("curl could not be started")?;
    let status = loop {
        let size = std::fs::metadata(&part).map_or(0, |m| m.len());
        got.store(size, Ordering::Relaxed);
        if stop.load(Ordering::Relaxed) || size > most {
            let _ = child.kill();
            let _ = child.wait();
            let _ = std::fs::remove_file(&part);
            anyhow::bail!("{}", if size > most { "The file is larger than it should be." } else { "Cancelled." });
        }
        match child.try_wait()? {
            Some(status) => break status,
            None => std::thread::sleep(std::time::Duration::from_millis(100)),
        }
    };
    let mut code = String::new();
    if let Some(mut out) = child.stdout.take() {
        out.read_to_string(&mut code)?;
    }
    let fine = status.success() && code.trim() == "200";
    if !fine {
        let _ = std::fs::remove_file(&part);
        anyhow::ensure!(status.success(), "{}", trouble(status.code()));
        if code.trim() == "404" {
            return Ok(false);
        }
        anyhow::bail!("The catalogue answered with an error ({}).", code.trim());
    }
    // An empty answer makes no file.
    if !part.exists() {
        std::fs::write(&part, b"")?;
    }
    std::fs::rename(&part, to)?;
    Ok(true)
}

/// Where downloads and previews lie; everything there can be fetched again.
pub fn cache() -> Result<PathBuf> {
    Ok(dirs::cache_dir().context("no cache directory")?.join("wallkiln").join("catalogue"))
}

/// What the catalogue has; nothing while it has no list yet.
pub fn list() -> Result<Vec<Item>> {
    let file = cache()?.join("catalogue.json");
    if !get("catalogue.json", &file, MAX_LIST, &AtomicU64::new(0), &AtomicBool::new(false))? {
        return Ok(Vec::new());
    }
    read_list(&std::fs::read_to_string(&file).context("The catalogue is damaged.")?)
}

fn read_list(text: &str) -> Result<Vec<Item>> {
    let list: List = serde_json::from_str(text.trim_start_matches('\u{feff}')).context("The catalogue is damaged.")?;
    anyhow::ensure!(list.format == FORMAT, "The catalogue needs a newer WallKiln.");
    let mut items: Vec<Item> = Vec::new();
    for value in list.wallpapers {
        // One bad entry does not hide the others.
        let item = serde_json::from_value::<Item>(value).map_err(anyhow::Error::from).and_then(|i| i.check().map(|_| i));
        match item {
            Ok(item) if items.iter().all(|i| i.id != item.id) => items.push(item),
            Ok(item) => log::warn!("the catalogue has {} twice", item.id),
            Err(e) => log::warn!("an entry of the catalogue is left out: {e:#}"),
        }
    }
    Ok(items)
}

/// The picture of a wallpaper, kept for the next time.
pub fn preview(item: &Item) -> Result<PathBuf> {
    let name = format!("{}.jpg", item.name());
    let file = cache()?.join("previews").join(&name);
    if !file.is_file() {
        let there = get(&format!("previews/{name}"), &file, MAX_PREVIEW, &AtomicU64::new(0), &AtomicBool::new(false))?;
        anyhow::ensure!(there, "{} has no preview", item.id);
    }
    Ok(file)
}

/// Download a wallpaper, check it, and put it into the library; its folder.
pub fn download(item: &Item, root: &Path, got: &AtomicU64, stop: &AtomicBool) -> Result<PathBuf> {
    item.check()?;
    let name = format!("{}.zip", item.name());
    let zip = cache()?.join(&name);
    anyhow::ensure!(get(&format!("wallpapers/{name}"), &zip, item.bytes, got, stop)?, "This wallpaper is not in the catalogue any more.");
    let result = check_file(&zip, item).and_then(|_| install(&zip, item, root));
    let _ = std::fs::remove_file(&zip);
    result
}

fn check_file(zip: &Path, item: &Item) -> Result<()> {
    let (bytes, sum) = checksum(zip)?;
    anyhow::ensure!(
        bytes == item.bytes && sum.eq_ignore_ascii_case(&item.sha256),
        "The download is damaged or was changed, so it was not opened. Try again later."
    );
    Ok(())
}

pub fn checksum(file: &Path) -> Result<(u64, String)> {
    let mut file = std::fs::File::open(file)?;
    let mut hash = sha2::Sha256::new();
    let bytes = std::io::copy(&mut file, &mut hash)?;
    Ok((bytes, hash.finalize().iter().map(|b| format!("{b:02x}")).collect()))
}

fn install(zip: &Path, item: &Item, root: &Path) -> Result<PathBuf> {
    let name: String = item.title.chars().take(60).map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { '_' }).collect();
    let source = format!("{SOURCE}{}", item.id);
    let others = crate::library::folders_of(root);
    // Another version takes the place of the one that is there, whatever its folder is called.
    let old = others.iter().find(|f| origin(f).is_some_and(|(id, _)| id == item.id));
    let made = crate::library::write_wallpaper(root, old.map(|p| p.as_path()), name.trim(), &source, |to| {
        crate::library::unpack(zip, to)?;
        check_wallpaper(to)?;
        let mut project = crate::library::read_project(to)?;
        project["source"] = source.as_str().into();
        project["catalogue"] = serde_json::json!({"id": item.id, "version": item.version, "author": item.author, "license": item.license});
        std::fs::write(to.join("project.json"), serde_json::to_string_pretty(&project)?)?;
        Ok(())
    })?;
    if old.is_some() {
        return Ok(made);
    }
    // It may be there already, added from a folder or a ZIP.
    let mark = crate::library::read_project(&made)?["catalogue"].take();
    let kept = crate::library::once(made, &others)?;
    set_origin(&kept, mark)?;
    Ok(kept)
}

/// Let `kept` count as downloaded when `copy`, the same wallpaper, was.
pub fn take_origin(kept: &Path, copy: &Path) -> Result<()> {
    if origin(kept).is_none() && origin(copy).is_some() {
        set_origin(kept, crate::library::read_project(copy)?["catalogue"].take())?;
    }
    Ok(())
}

fn set_origin(folder: &Path, mark: serde_json::Value) -> Result<()> {
    let mut project = crate::library::read_project(folder)?;
    if project["catalogue"] != mark {
        project["catalogue"] = mark;
        let part = folder.join(".project.json.part");
        std::fs::write(&part, serde_json::to_string_pretty(&project)?)?;
        std::fs::rename(&part, folder.join("project.json"))?;
    }
    Ok(())
}

/// Only wallpapers of known kinds, and no programs among their files.
fn check_wallpaper(folder: &Path) -> Result<String> {
    let project = crate::library::read_project(folder).context("it has no project.json")?;
    let kind = crate::library::project_kind(&project);
    anyhow::ensure!(KINDS.contains(&kind.as_str()), "wallpapers of the type \"{kind}\" are not in the catalogue");
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(next)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                folders.push(entry.path());
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            // Windows does not see dots and spaces at the end of a name.
            let extension = name.trim_end_matches(['.', ' ']).rsplit_once('.').map_or("", |(_, e)| e);
            anyhow::ensure!(!PROGRAMS.contains(&extension), "it holds a program: {name}");
        }
    }
    Ok(kind)
}

/// Which version of which wallpaper of the catalogue a folder holds.
pub fn origin(folder: &Path) -> Option<(String, u32)> {
    let project = crate::library::read_project(folder).ok()?;
    let from = &project["catalogue"];
    Some((from["id"].as_str()?.to_owned(), from["version"].as_u64()?.try_into().ok()?))
}

// ── Getting a wallpaper ready for the catalogue ───────────────────────────────

/// What the list says about a wallpaper besides what is found in it.
pub struct About {
    pub author: String,
    pub license: String,
    /// Made from the title when absent.
    pub id: Option<String>,
    /// The author of a wallpaper that was not made in the editor allows it.
    pub permitted: bool,
}

/// Put a wallpaper into `catalogue`, a folder laid out like the server:
/// its `v1` is to be uploaded as it is. Nothing is sent anywhere.
pub fn prepare(folder: &Path, catalogue: &Path, about: &About) -> Result<Item> {
    let project = crate::library::read_project(folder)?;
    if let Some(note) = crate::library::rights_note(folder) {
        anyhow::bail!("{note} It cannot go into the catalogue.");
    }
    let own = folder.join("design.js").is_file() && project["source"].as_str().is_some_and(|s| s.starts_with(crate::editor::SOURCE));
    anyhow::ensure!(
        own || about.permitted,
        "it was not made in the editor here: add --permitted when its author allows it to be passed on"
    );
    let kind = check_wallpaper(folder)?;
    let title = project["title"].as_str().map(str::trim).filter(|t| !t.is_empty()).context("it has no title")?.to_owned();
    let id = about.id.clone().unwrap_or_else(|| make_id(&title));
    // A copy from a ZIP may have lost every sign of where it came from.
    anyhow::ensure!(own || !in_steam(&title), "Steam has a wallpaper of this title: what comes from there cannot go into the catalogue");
    anyhow::ensure!(is_id(&id), "give it a name with --id: small letters a-z, digits and dashes");

    let top = catalogue.join("v1");
    let file = top.join("catalogue.json");
    let mut items = if file.is_file() { read_list(&std::fs::read_to_string(&file)?)? } else { Vec::new() };
    let version = items.iter().find(|i| i.id == id).map_or(1, |i| i.version + 1);
    let mut item = Item {
        id,
        version,
        title,
        author: about.author.trim().into(),
        license: about.license.trim().into(),
        description: project["description"].as_str().unwrap_or("").trim().into(),
        kind,
        bytes: 1,
        sha256: "0".repeat(64),
    };
    item.check()?;

    let picture = project["preview"].as_str().and_then(|p| crate::library::inside(folder, p)).context("it has no preview picture")?;
    let picture = image::open(&picture).context("its preview cannot be read")?;
    for dir in ["previews", "wallpapers"] {
        std::fs::create_dir_all(top.join(dir))?;
    }
    picture.thumbnail(640, 360).to_rgb8().save(top.join("previews").join(format!("{}.jpg", item.name())))?;
    let zip = top.join("wallpapers").join(format!("{}.zip", item.name()));
    crate::library::export(folder, &zip, false)?;
    (item.bytes, item.sha256) = checksum(&zip)?;
    item.check()?;

    items.retain(|i| i.id != item.id);
    items.insert(0, item.clone());
    let list = List { format: FORMAT, wallpapers: items.iter().map(serde_json::to_value).collect::<Result<_, _>>()? };
    std::fs::write(&file, serde_json::to_string_pretty(&list)?)?;
    Ok(item)
}

/// Whether Wallpaper Engine's wallpapers on this computer include one of this title.
fn in_steam(title: &str) -> bool {
    // Tests must not depend on what this computer has in Steam.
    !cfg!(test)
        && crate::library::wallpaper_engine_folders().iter().any(|f| {
            crate::library::read_project(f)
                .is_ok_and(|p| p["title"].as_str().is_some_and(|t| t.trim().to_lowercase() == title.to_lowercase()))
        })
}

fn make_id(title: &str) -> String {
    let dashed: String = title.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    dashed.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-").chars().take(60).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wallkiln-catalogue-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn made_here(folder: &Path, title: &str) {
        std::fs::create_dir_all(folder.join("assets")).unwrap();
        std::fs::write(folder.join("design.js"), "const WALLKILN_DESIGN = {};").unwrap();
        std::fs::write(folder.join("wallpaper-1.html"), "<p>").unwrap();
        image::RgbImage::new(64, 36).save(folder.join("preview.jpg")).unwrap();
        let project = serde_json::json!({"title": title, "type": "web", "file": "wallpaper-1.html", "preview": "preview.jpg", "source": "wallkiln-editor:1"});
        std::fs::write(folder.join("project.json"), project.to_string()).unwrap();
    }

    fn about() -> About {
        About { author: "Ann".into(), license: "CC BY 4.0".into(), id: None, permitted: false }
    }

    #[test]
    fn a_wallpaper_goes_into_the_catalogue_and_out_of_it() {
        let tmp = temp("round");
        let (from, server, library) = (tmp.join("from"), tmp.join("server"), tmp.join("library"));
        made_here(&from, "Evening: Clock!");
        let first = prepare(&from, &server, &about()).unwrap();
        assert_eq!((first.name().as_str(), first.kind.as_str()), ("evening-clock-1", "web"));
        let second = prepare(&from, &server, &about()).unwrap();
        assert_eq!(second.version, 2);
        let items = read_list(&std::fs::read_to_string(server.join("v1/catalogue.json")).unwrap()).unwrap();
        assert_eq!(items, std::slice::from_ref(&second));

        let zip = server.join("v1/wallpapers/evening-clock-2.zip");
        check_file(&zip, &second).unwrap();
        let folder = install(&zip, &second, &library).unwrap();
        assert_eq!(origin(&folder), Some(("evening-clock".into(), 2)));
        assert!(folder.join("design.js").is_file());
        // A later version takes its place.
        let third = Item { version: 3, title: "Night clock".into(), ..second.clone() };
        assert_eq!(std::fs::read_dir(&library).unwrap().count(), 1);
        let again = install(&zip, &third, &library).unwrap();
        assert_eq!(origin(&again), Some(("evening-clock".into(), 3)));

        // One byte more, and it is not opened.
        let mut bytes = std::fs::read(&zip).unwrap();
        bytes[10] ^= 1;
        std::fs::write(&zip, bytes).unwrap();
        assert!(check_file(&zip, &second).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_download_of_what_is_there_already_makes_no_second_copy() {
        let tmp = temp("once");
        let (server, library) = (tmp.join("server"), tmp.join("library"));
        let own = library.join("Lake");
        made_here(&own, "Lake");
        let first = prepare(&own, &server, &about()).unwrap();
        let zip = |i: &Item| server.join(format!("v1/wallpapers/{}.zip", i.name()));
        assert_eq!(install(&zip(&first), &first, &library).unwrap(), own);
        assert_eq!(origin(&own), Some(("lake".into(), 1)));
        assert_eq!(crate::library::read_project(&own).unwrap()["source"], "wallkiln-editor:1", "the editor still knows it");
        assert_eq!(std::fs::read_dir(&library).unwrap().count(), 1);

        // A new version, with another title too, takes the place of that copy.
        let next = tmp.join("next");
        made_here(&next, "Deep lake");
        std::fs::write(next.join("wallpaper-1.html"), "<b>").unwrap();
        let second = prepare(&next, &server, &About { id: Some("lake".into()), ..about() }).unwrap();
        assert_eq!(install(&zip(&second), &second, &library).unwrap(), own);
        assert_eq!(origin(&own), Some(("lake".into(), 2)));
        assert_eq!(std::fs::read_dir(&library).unwrap().count(), 1);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn what_may_not_be_passed_on_stays_out() {
        let tmp = temp("refuse");
        let from = tmp.join("from");
        made_here(&from, "A");
        std::fs::write(from.join("assets/setup.EXE. "), "x").or_else(|_| std::fs::write(from.join("assets/setup.EXE"), "x")).unwrap();
        assert!(prepare(&from, &tmp.join("s"), &about()).unwrap_err().to_string().contains("program"));
        let workshop = tmp.join("w");
        made_here(&workshop, "B");
        let mut project = crate::library::read_project(&workshop).unwrap();
        project["workshopid"] = "5".into();
        std::fs::write(workshop.join("project.json"), project.to_string()).unwrap();
        assert!(prepare(&workshop, &tmp.join("s"), &About { permitted: true, ..about() }).is_err());
        let foreign = tmp.join("f");
        made_here(&foreign, "C");
        let mut project = crate::library::read_project(&foreign).unwrap();
        project["source"] = "C:\\x.zip".into();
        std::fs::write(foreign.join("project.json"), project.to_string()).unwrap();
        assert!(prepare(&foreign, &tmp.join("s"), &about()).is_err());
        assert!(prepare(&foreign, &tmp.join("s"), &About { permitted: true, ..about() }).is_ok());
        assert!(!tmp.join("s/v1/wallpapers/a-1.zip").exists());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn bad_entries_are_left_out_and_newer_lists_refused() {
        let good = serde_json::json!({"id": "a", "version": 1, "title": "A", "author": "B", "license": "C", "type": "web", "bytes": 5, "sha256": "a".repeat(64)});
        let with = |key: &str, value: serde_json::Value| {
            let mut v = good.clone();
            v[key] = value;
            v
        };
        let list = serde_json::json!({"format": 1, "wallpapers": [
            good, with("id", "../x".into()), with("id", "B".into()), with("type", "application".into()), with("bytes", (3u64 << 30).into()),
            with("sha256", "zz".into()), with("version", 0.into()), with("author", " ".into()), 5, with("id", "b".into()), good,
        ]});
        let ids: Vec<String> = read_list(&list.to_string()).unwrap().into_iter().map(|i| i.id).collect();
        assert_eq!(ids, ["a", "b"]);
        assert!(read_list(r#"{"format": 2, "wallpapers": []}"#).is_err());
        assert!(read_list("<html>").is_err());
    }

    #[test]
    fn only_encrypted_or_local_addresses_are_used() {
        for good in ["https://a.example", "http://127.0.0.1:8000", "http://localhost"] {
            assert!(is_safe(good), "{good}");
        }
        for bad in ["http://a.example", "http://127.0.0.1.evil.example", "http://localhost.evil.example/", "ftp://a", "file:///c:/x", ""] {
            assert!(!is_safe(bad), "{bad}");
        }
    }

    #[test]
    fn checksums_are_sha_256() {
        let tmp = temp("sum");
        std::fs::write(tmp.join("f"), "abc").unwrap();
        assert_eq!(checksum(&tmp.join("f")).unwrap(), (3, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into()));
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
