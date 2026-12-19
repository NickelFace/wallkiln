// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! video_cache.rs — the rendered videos of scenes, each made once.
//!
//! A video is named by what is in it: `<content>-<settings>-v<version>.mp4`.
//! So copies of a wallpaper share their videos wherever they lie, and the
//! videos for other settings stay: going back to them renders nothing. When
//! all of them take more than the limit from the settings, those not shown
//! for the longest time are deleted.

use anyhow::{Context, Result};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub fn dir() -> Result<PathBuf> {
    let dir = dirs::data_dir().context("no data directory")?.join("wallkiln/videos");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// FNV-1a over eight bytes at a time: the same on every build, unlike the
/// standard library's hasher, and quick enough for large packages.
struct Hash(u64);

impl Hash {
    fn new() -> Self {
        Hash(0xcbf2_9ce4_8422_2325)
    }

    fn add(&mut self, bytes: &[u8]) {
        for part in bytes.chunks(8) {
            let mut word = [0; 8];
            word[..part.len()].copy_from_slice(part);
            self.0 = (self.0 ^ u64::from_le_bytes(word)).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23);
        }
        self.0 = (self.0 ^ bytes.len() as u64).wrapping_mul(0x0000_0100_0000_01b3);
    }

    fn add_file(&mut self, path: &Path) -> Result<()> {
        let mut file = std::fs::File::open(path).with_context(|| format!("reading {}", path.display()))?;
        let mut buffer = vec![0; 1 << 20];
        loop {
            // Filled whole, so that the result does not depend on how much one read gives.
            let mut full = 0;
            while full < buffer.len() {
                match file.read(&mut buffer[full..])? {
                    0 => break,
                    n => full += n,
                }
            }
            self.add(&buffer[..full]);
            if full < buffer.len() {
                return Ok(());
            }
        }
    }

    /// Names and sizes of the files in a folder, without what does not change the picture.
    fn add_listing(&mut self, folder: &Path) {
        fn list(folder: &Path, under: &str, found: &mut Vec<(String, u64)>) {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let name = format!("{under}{}", entry.file_name().to_string_lossy());
                let Ok(meta) = entry.metadata() else { continue };
                if meta.is_dir() {
                    list(&entry.path(), &format!("{name}/"), found);
                } else if name != "project.json" && !name.starts_with("preview.") {
                    found.push((name, meta.len()));
                }
            }
        }
        let mut found = Vec::new();
        list(folder, "", &mut found);
        found.sort();
        for (name, size) in found {
            self.add(name.as_bytes());
            self.add(&size.to_le_bytes());
        }
    }
}

/// A name for what a scene consists of. `original` is the folder the user
/// picked, `base` the one the scene is in: another one for a preset, which may
/// bring files of its own. `package` is the scene's `.pkg`, which need not exist.
pub fn content_id(original: &Path, base: &Path, package: &Path) -> Result<String> {
    let mut hash = Hash::new();
    if package.exists() {
        hash.add_file(package)?;
    } else {
        // An unpacked scene: its description, and what lies beside it.
        hash.add_file(&package.with_extension("json"))?;
        hash.add_listing(base);
    }
    if original != base {
        hash.add_listing(original);
    }
    Ok(format!("{:016x}", hash.0))
}

/// Note that a video was used now: the others are deleted before it.
pub fn touch(video: &Path) {
    if let Ok(file) = std::fs::OpenOptions::new().append(true).open(video) {
        let _ = file.set_modified(SystemTime::now());
    }
}

/// The video under the name earlier versions gave it, taken over as it is.
/// The old name stays until it is the oldest: a screen may be playing it.
pub fn take_over(old: &Path, new: &Path) -> bool {
    old.is_file() && (std::fs::hard_link(old, new).is_ok() || std::fs::copy(old, new).is_ok())
}

struct Video {
    path: PathBuf,
    size: u64,
    used: SystemTime,
}

fn videos(dir: &Path) -> Vec<Video> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let meta = e.metadata().ok()?;
            (name.ends_with(".mp4") && !name.ends_with(".part.mp4")).then(|| Video {
                path: e.path(),
                size: meta.len(),
                used: meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            })
        })
        .collect()
}

/// Whether `shown` (the text that says what the screens show) mentions the
/// video, or the page that plays it.
fn in_use(video: &Path, shown: &str) -> bool {
    video.file_stem().is_some_and(|s| shown.contains(&*s.to_string_lossy()))
}

fn delete(video: &Path) -> bool {
    let gone = std::fs::remove_file(video).is_ok();
    if gone {
        // The page that played it (`win_plasma::scene_page`).
        let _ = std::fs::remove_file(video.with_extension("html"));
    }
    gone
}

/// Delete the videos not used for the longest time until the rest fits into
/// `limit` bytes. `keep` and what is shown stay, however large.
pub fn trim(dir: &Path, limit: u64, keep: &Path, shown: &str) {
    let mut all = videos(dir);
    all.sort_by_key(|v| v.used);
    let mut total: u64 = all.iter().map(|v| v.size).sum();
    for v in &all {
        if total <= limit {
            break;
        }
        if v.path != keep && !in_use(&v.path, shown) && delete(&v.path) {
            total -= v.size;
        }
    }
}

/// How many videos there are and their bytes; with `shown`, delete those it
/// does not mention and tell the same of them.
pub fn clean(dir: &Path, shown: Option<&str>) -> (usize, u64) {
    let counted = videos(dir).into_iter().filter(|v| shown.is_none_or(|s| !in_use(&v.path, s) && delete(&v.path)));
    counted.fold((0, 0), |(n, bytes), v| (n + 1, bytes + v.size))
}

/// Unfinished videos of renders that were cancelled a while ago.
pub fn remove_leftovers(dir: &Path) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let old = entry.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() > 600));
        if old && entry.file_name().to_string_lossy().ends_with(".part.mp4") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wallkiln-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn copies_of_a_scene_share_their_videos() {
        let root = folder("copies");
        let make = |name: &str, scene: &[u8]| {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("scene.pkg"), scene).unwrap();
            dir
        };
        let id = |d: &Path| content_id(d, d, &d.join("scene.pkg")).unwrap();
        let (steam, zip, other) = (make("123", b"one scene"), make("One Scene", b"one scene"), make("x", b"one scenf"));
        assert_eq!(id(&steam), id(&zip));
        assert_ne!(id(&steam), id(&other));
        // A preset with a picture of its own is another scene.
        let preset = make("preset", b"");
        std::fs::write(preset.join("own.png"), b"1").unwrap();
        assert_ne!(content_id(&preset, &steam, &steam.join("scene.pkg")).unwrap(), id(&steam));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn an_unpacked_scene_is_known_by_its_files() {
        let dir = folder("unpacked");
        std::fs::write(dir.join("scene.json"), "{}").unwrap();
        let id = || content_id(&dir, &dir, &dir.join("scene.pkg")).unwrap();
        let first = id();
        std::fs::write(dir.join("project.json"), "{}").unwrap();
        std::fs::write(dir.join("preview.jpg"), "x").unwrap();
        assert_eq!(id(), first);
        std::fs::write(dir.join("a.tex"), "x").unwrap();
        assert_ne!(id(), first);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_oldest_videos_go_first_and_shown_ones_stay() {
        let dir = folder("trim");
        for (i, name) in ["shown", "oldest", "older", "new"].iter().enumerate() {
            let file = std::fs::File::create(dir.join(format!("{name}.mp4"))).unwrap();
            file.set_len(100).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(1000 - i as u64 * 100)).unwrap();
        }
        std::fs::write(dir.join("oldest.html"), "page").unwrap();
        std::fs::write(dir.join("font.otf"), "kept").unwrap();
        let there = |n: &str| dir.join(n).exists();
        let shown = r#"{"page": "C:\\videos\\shown.html"}"#;
        trim(&dir, 300, &dir.join("new.mp4"), shown);
        assert!(there("shown.mp4") && !there("oldest.mp4") && !there("oldest.html") && there("older.mp4") && there("new.mp4"));
        // Using a video makes it the newest.
        touch(&dir.join("older.mp4"));
        trim(&dir, 200, Path::new("none"), shown);
        assert!(there("shown.mp4") && there("older.mp4") && !there("new.mp4"));
        assert_eq!(clean(&dir, None), (2, 200));
        assert_eq!(clean(&dir, Some(shown)), (1, 100));
        assert!(there("shown.mp4") && there("font.otf"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
