// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! workshop.rs — WallKiln's own workshop: wallpapers to install, without Steam.
//!
//! They come from two places. A few original ones are built into the program;
//! each can stand in for a Wallpaper Engine wallpaper that presets in the
//! library are made from and that is not here (`stands_for` in project.json).
//! The others lie in a catalogue: any folder the user picks, also one that a
//! cloud drive or a network share keeps the same on several computers. WallKiln
//! itself makes no connection.
//!
//! In the catalogue a wallpaper is `<id>.zip`, as `library::export` writes it,
//! its picture `<id>.<png or jpg>`, and `<id>.json`, which is written last.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const FORMAT: u32 = 1;
/// A description is a few lines; anything larger is not one.
const MAX_DESCRIPTION: u64 = 64 << 10;
const MAX_ITEMS: usize = 5_000;

/// `<id>.json` in a catalogue.
#[derive(Serialize, Deserialize, Clone, Debug)]
struct Description {
    format: u32,
    title: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    about: String,
    #[serde(default)]
    preview: String,
    /// Size of the ZIP: a drive that is still syncing shows half of it.
    bytes: u64,
    #[serde(default)]
    stands_for: Vec<String>,
}

#[derive(Clone, Debug)]
enum Source {
    BuiltIn(&'static BuiltIn),
    Package { zip: PathBuf, bytes: u64, preview: Option<PathBuf> },
}

/// One wallpaper that can be installed.
#[derive(Clone, Debug)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: String,
    pub about: String,
    /// Numbers of the Workshop wallpapers it can take the place of.
    pub stands_for: Vec<String>,
    source: Source,
}

#[derive(Debug)]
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

impl Item {
    fn built_in(b: &'static BuiltIn) -> Option<Item> {
        let project: serde_json::Value = serde_json::from_slice(b.file("project.json")?).ok()?;
        Some(Item {
            id: b.id.into(),
            title: project["title"].as_str()?.into(),
            kind: crate::library::project_kind(&project),
            about: project["description"].as_str().unwrap_or("").into(),
            stands_for: crate::library::stands_for(&project),
            source: Source::BuiltIn(b),
        })
    }

    pub fn is_built_in(&self) -> bool {
        matches!(self.source, Source::BuiltIn(_))
    }

    /// The picture, as the bytes of a PNG or JPEG file.
    pub fn preview(&self) -> Option<Vec<u8>> {
        match &self.source {
            Source::BuiltIn(b) => b.file("preview.png").map(<[u8]>::to_vec),
            Source::Package { preview, .. } => std::fs::read(preview.as_ref()?).ok(),
        }
    }

    /// What the library copy has as its `source` in project.json.
    pub fn source_name(&self) -> String {
        match &self.source {
            Source::BuiltIn(b) => format!("wallkiln:{}", b.id),
            Source::Package { zip, .. } => zip.canonicalize().unwrap_or_else(|_| zip.clone()).to_string_lossy().into_owned(),
        }
    }

    /// Put it into the library; installing again replaces the former copy.
    pub fn install(&self, root: &Path) -> Result<Vec<PathBuf>> {
        match &self.source {
            Source::BuiltIn(b) => Ok(vec![crate::library::install_files(root, &self.title, &self.source_name(), b.files)?]),
            Source::Package { zip, bytes, .. } => {
                let here = std::fs::metadata(zip).with_context(|| format!("{} is not there", zip.display()))?.len();
                anyhow::ensure!(here == *bytes, "{} is not complete yet: wait until its drive has finished syncing", zip.display());
                crate::library::import(zip, root)
            }
        }
    }
}

impl BuiltIn {
    fn file(&self, name: &str) -> Option<&'static [u8]> {
        self.files.iter().find(|(n, _)| *n == name).map(|(_, bytes)| *bytes)
    }
}

pub fn built_in() -> Vec<Item> {
    BUILT_IN.iter().filter_map(Item::built_in).collect()
}

/// What can take the place of Workshop wallpaper `id`: a built-in wallpaper,
/// or else one of the catalogue.
pub fn stand_in(id: &str, catalogue: Option<&Path>) -> Option<Item> {
    let fits = |i: &Item| i.stands_for.iter().any(|s| s == id);
    built_in().into_iter().find(fits).or_else(|| list(catalogue?).ok()?.into_iter().find(fits))
}

/// The catalogue folder of the settings.
pub fn catalogue() -> Option<PathBuf> {
    let config = crate::config::Config::load(&crate::config::Config::system_path()).ok()?;
    (!config.catalogue.is_empty()).then(|| PathBuf::from(config.catalogue))
}

pub fn set_catalogue(folder: Option<&Path>) -> Result<()> {
    let path = crate::config::Config::system_path();
    let mut config = crate::config::Config::load(&path)?;
    config.catalogue = folder.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    config.save(&path)
}

/// The wallpapers in a catalogue folder, by title. Files that are no
/// description, or name something outside the folder, are passed over.
pub fn list(folder: &Path) -> Result<Vec<Item>> {
    let entries = std::fs::read_dir(folder).with_context(|| format!("cannot open the catalogue {}", folder.display()))?;
    let mut items: Vec<Item> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .take(MAX_ITEMS)
        .filter_map(|p| match read(folder, &p) {
            Ok(item) => Some(item),
            Err(e) => {
                log::warn!("{}: {e:#}", p.display());
                None
            }
        })
        .collect();
    items.sort_by_cached_key(|i| (i.title.to_lowercase(), i.id.clone()));
    Ok(items)
}

fn read(folder: &Path, file: &Path) -> Result<Item> {
    anyhow::ensure!(std::fs::metadata(file)?.len() <= MAX_DESCRIPTION, "too large for a description");
    let d: Description = serde_json::from_str(&std::fs::read_to_string(file)?)?;
    anyhow::ensure!(d.format == FORMAT, "made by another version of WallKiln");
    let id = file.file_stem().context("no name")?.to_string_lossy().into_owned();
    let zip = crate::library::inside(folder, &format!("{id}.zip")).context("its ZIP is missing")?;
    let preview = crate::library::inside(folder, &d.preview).filter(|p| is_picture(p));
    Ok(Item {
        id,
        title: d.title,
        kind: d.kind,
        about: d.about,
        stands_for: d.stands_for,
        source: Source::Package { zip, bytes: d.bytes, preview },
    })
}

fn is_picture(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "gif"].iter().any(|k| e.eq_ignore_ascii_case(k)))
}

/// Pack a wallpaper into the catalogue and return its id there.
pub fn publish(wallpaper: &Path, catalogue: &Path) -> Result<String> {
    anyhow::ensure!(catalogue.is_dir(), "the catalogue {} is not a folder", catalogue.display());
    let project = crate::library::read_project(wallpaper)?;
    let kind = crate::library::project_kind(&project);
    anyhow::ensure!(!kind.is_empty(), "a preset has no wallpaper of its own: publish the one it is made from");
    if let Some(note) = crate::library::rights_note(wallpaper) {
        anyhow::bail!("not published. {note}");
    }
    let title = project["title"].as_str().filter(|t| !t.is_empty()).unwrap_or("Wallpaper").to_owned();

    let id = free_id(&title, catalogue);
    let zip = catalogue.join(format!("{id}.zip"));
    // Written under another name first, so that nobody sees half of it.
    let part = catalogue.join(format!(".{id}.part.zip"));
    let mut made = vec![part.clone()];
    let result = (|| {
        // A scene goes as its video, like in an export.
        let as_video = crate::library::export(wallpaper, &part, kind == "scene")?;
        let bytes = std::fs::metadata(&part)?.len();
        made.push(zip.clone());
        std::fs::rename(&part, &zip)?;
        let mut preview = String::new();
        if let Some(from) = project["preview"].as_str().and_then(|n| crate::library::inside(wallpaper, n)).filter(|p| is_picture(p)) {
            let extension = from.extension().and_then(|e| e.to_str()).unwrap_or("jpg").to_ascii_lowercase();
            preview = format!("{id}.{extension}");
            made.push(catalogue.join(&preview));
            std::fs::copy(&from, catalogue.join(&preview))?;
        }
        let description = Description {
            format: FORMAT,
            title,
            kind: if as_video { "video".into() } else { kind.clone() },
            about: project["description"].as_str().unwrap_or("").chars().take(2_000).collect(),
            preview,
            bytes,
            stands_for: crate::library::stands_for(&project),
        };
        let json = catalogue.join(format!("{id}.json"));
        made.push(json.clone());
        std::fs::write(json, serde_json::to_string_pretty(&description)?)?;
        Ok(())
    })();
    if let Err(e) = result {
        // Only files this call made: the id was free.
        for file in made {
            let _ = std::fs::remove_file(file);
        }
        return Err(e);
    }
    Ok(id)
}

/// A file name made from the title that nothing in the catalogue has yet.
fn free_id(title: &str, catalogue: &Path) -> String {
    let words: String = title.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let base: String = words.split_whitespace().collect::<Vec<_>>().join("-").chars().take(60).collect();
    let base = if base.is_empty() { "wallpaper".to_owned() } else { base };
    // Nor anything built in: `wallkiln workshop install` goes by the id.
    let taken = |id: &str| BUILT_IN.iter().any(|b| b.id == id) || ["json", "zip", "png", "jpg", "jpeg", "gif"].iter().any(|e| catalogue.join(format!("{id}.{e}")).exists());
    let mut id = base.clone();
    let mut n = 1;
    while taken(&id) {
        n += 1;
        id = format!("{base}-{n}");
    }
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wallkiln-workshop-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["lib", "lib2", "cat", "own"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        dir
    }

    #[test]
    fn built_in_wallpapers_are_complete() {
        let items = built_in();
        assert_eq!(items.len(), BUILT_IN.len());
        for i in &items {
            assert!(!i.about.is_empty() && !i.stands_for.is_empty(), "{}", i.id);
            assert!(image::load_from_memory(&i.preview().unwrap()).is_ok(), "{}", i.id);
        }
    }

    #[test]
    fn a_preset_works_once_its_stand_in_is_installed() {
        let tmp = temp("preset");
        let preset = tmp.join("lib/Clock");
        std::fs::create_dir_all(&preset).unwrap();
        std::fs::write(preset.join("project.json"), r#"{"dependency":"1373816444","preset":{"schemecolor":"1 0 0"}}"#).unwrap();
        assert_eq!(crate::library::missing_dependency(&preset).as_deref(), Some("1373816444"));

        let item = stand_in("1373816444", None).unwrap();
        let folder = item.install(&tmp.join("lib")).unwrap().remove(0);
        assert_eq!(crate::library::missing_dependency(&preset), None);
        let (base, values) = crate::library::resolve_preset(&preset);
        assert_eq!(base, folder);
        assert_eq!(values["schemecolor"], "1 0 0");
        // Installing again replaces it.
        assert_eq!(item.install(&tmp.join("lib")).unwrap(), [folder.clone()]);
        assert_eq!(crate::library::read_project(&folder).unwrap()["source"], item.source_name());
        assert!(crate::library::rights_note(&folder).is_none());

        // The real wallpaper goes before its stand-in.
        let real = tmp.join("lib/zz-real");
        std::fs::create_dir_all(&real).unwrap();
        std::fs::write(real.join("project.json"), r#"{"type":"web","file":"index.html","workshopid":"1373816444"}"#).unwrap();
        assert_eq!(crate::library::resolve_preset(&preset).0, real);
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_published_wallpaper_is_installed_elsewhere() {
        let tmp = temp("publish");
        let (own, cat) = (tmp.join("own"), tmp.join("cat"));
        std::fs::write(own.join("index.html"), "<p>hello").unwrap();
        std::fs::write(own.join("p.png"), b"png").unwrap();
        let project = r#"{"title":"My Page!","type":"web","file":"index.html","preview":"p.png","source":"C:\\private"}"#;
        std::fs::write(own.join("project.json"), project).unwrap();

        assert_eq!(publish(&own, &cat).unwrap(), "my-page");
        assert_eq!(publish(&own, &cat).unwrap(), "my-page-2");
        let items = list(&cat).unwrap();
        assert_eq!(items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["my-page", "my-page-2"]);
        assert_eq!(items[0].preview().unwrap(), b"png");

        let copy = items[0].install(&tmp.join("lib2")).unwrap().remove(0);
        assert_eq!(std::fs::read_to_string(copy.join("index.html")).unwrap(), "<p>hello");
        let installed = crate::library::read_project(&copy).unwrap();
        assert_eq!(installed["source"], items[0].source_name());

        // A ZIP that is still being synced is not unpacked.
        std::fs::write(cat.join("my-page.zip"), b"PK").unwrap();
        assert!(list(&cat).unwrap()[0].install(&tmp.join("lib")).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_published_wallpaper_never_takes_a_built_in_id() {
        assert_eq!(free_id("Rolling Clock", Path::new("no such folder")), "rolling-clock-2");
    }

    #[test]
    fn workshop_content_and_presets_are_not_published() {
        let tmp = temp("rights");
        for project in [r#"{"type":"web","file":"index.html","workshopid":"1"}"#, r#"{"dependency":"1","preset":{}}"#] {
            std::fs::write(tmp.join("own/project.json"), project).unwrap();
            assert!(publish(&tmp.join("own"), &tmp.join("cat")).is_err());
        }
        assert!(std::fs::read_dir(tmp.join("cat")).unwrap().next().is_none());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn a_catalogue_names_nothing_outside_itself() {
        let tmp = temp("outside");
        let cat = tmp.join("cat");
        std::fs::write(tmp.join("secret.png"), b"x").unwrap();
        std::fs::write(cat.join("a.zip"), b"PK").unwrap();
        let text = r#"{"format":1,"title":"A","type":"web","bytes":2,"preview":"../secret.png"}"#;
        std::fs::write(cat.join("a.json"), text).unwrap();
        std::fs::write(cat.join("b.json"), text).unwrap(); // has no ZIP
        std::fs::write(cat.join("c.json"), "not json").unwrap();
        let items = list(&cat).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].preview().is_none());
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
