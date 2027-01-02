// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! guests.rs — which AI assistants are connected now. Each has a `wallkiln mcp` of its own, which leaves a small
//! file here and holds a lock beside it: the system lets go of the lock even when the process is killed.
//!
//! What a program says of itself proves nothing, so each assistant gets a key from the user, which its settings
//! hand over when they start WallKiln. Only its hash is kept here. It does not stop a program that can read the
//! settings of the assistant itself: nothing on the same account does.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The environment variable with the key: a command line could be read by other users of the computer.
pub const KEY: &str = "WALLKILN_KEY";

/// A key the user made for one assistant.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Key {
    /// Whom the user made it for.
    pub name: String,
    pub hash: String,
}

impl Key {
    pub fn of(name: &str, key: &str) -> Key {
        Key { name: clean(name), hash: hash(key) }
    }

    /// A new one, and the key itself, which is not kept.
    pub fn new(name: &str) -> (Key, String) {
        let key = format!("wk-{}", crate::editor::random_key());
        (Key::of(name, &key), key)
    }

    pub fn fits(&self, hash: &str) -> bool {
        !hash.is_empty() && self.hash == hash
    }
}

/// Empty for no key.
pub fn hash(key: &str) -> String {
    use sha2::Digest;
    let key = key.trim();
    if key.is_empty() {
        return String::new();
    }
    sha2::Sha256::digest(key.as_bytes()).iter().map(|b| format!("{b:02x}")).collect()
}

/// What the window shows of one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct About {
    /// Empty until it has said it.
    pub name: String,
    #[serde(default)]
    pub version: String,
    /// The hash of its key.
    #[serde(default)]
    pub key: String,
    /// The program that started it, as the system says.
    #[serde(default)]
    pub program: String,
    /// Its process, by which it is told to leave.
    #[serde(skip)]
    pub id: u32,
    /// Seconds since 1970.
    pub since: u64,
    /// The tool it used last, and when.
    pub last: Option<(String, u64)>,
}

/// One that is connected, in its own process; it goes when this is dropped.
pub struct Guest {
    about: About,
    file: PathBuf,
    lock: Option<File>,
}

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs())
}

fn folder() -> Option<PathBuf> {
    Some(dirs::data_dir()?.join("wallkiln").join("assistants"))
}

impl Guest {
    /// Without a file the assistant works as well, only unseen.
    pub fn arrive(key: &str) -> Option<Guest> {
        Guest::arrive_in(&folder()?, std::process::id(), key)
            .inspect_err(|e| log::warn!("the window will not show this assistant: {e}"))
            .ok()
    }

    fn arrive_in(folder: &Path, id: u32, key: &str) -> std::io::Result<Guest> {
        std::fs::create_dir_all(folder)?;
        let file = folder.join(format!("{id}.json"));
        let _ = std::fs::remove_file(file.with_extension("leave"));
        let lock = File::create(file.with_extension("lock"))?;
        lock.lock()?;
        let guest =
            Guest { about: About { since: now(), key: key.to_owned(), program: parent(), ..About::default() }, file, lock: Some(lock) };
        guest.write();
        Ok(guest)
    }

    /// The user may end the connection in the window: this process ends then, after `clean`.
    pub fn leave_when_told(&self, clean: impl Fn() + Send + 'static) {
        let file = self.file.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(Duration::from_millis(500));
            if file.with_extension("leave").exists() {
                log::info!("the user disconnected this assistant");
                clean();
                for left in ["json", "lock", "leave"] {
                    let _ = std::fs::remove_file(file.with_extension(left));
                }
                std::process::exit(0);
            }
        });
    }

    /// A message came: `client` is what it says of itself, if it does.
    pub fn heard(&mut self, client: &Value, tool: Option<&str>) {
        let before = self.about.clone();
        if let Some((name, version)) = name_of(client) {
            (self.about.name, self.about.version) = (name, version);
        }
        if let Some(tool) = tool {
            self.about.last = Some((clean(tool), now()));
        }
        if self.about != before {
            self.write();
        }
    }

    fn write(&self) {
        // Whole or not at all for who reads it meanwhile.
        let new = self.file.with_extension("new");
        let text = serde_json::to_string(&self.about).unwrap_or_default();
        if let Err(e) = std::fs::write(&new, text).and_then(|()| std::fs::rename(&new, &self.file)) {
            log::debug!("{}: {e}", self.file.display());
        }
    }
}

impl Drop for Guest {
    fn drop(&mut self) {
        // Windows removes no file that is open.
        self.lock = None;
        let _ = std::fs::remove_file(&self.file);
        let _ = std::fs::remove_file(self.file.with_extension("lock"));
    }
}

#[cfg(unix)]
fn parent() -> String {
    let parent = std::os::unix::process::parent_id();
    std::fs::read_link(format!("/proc/{parent}/exe")).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(windows)]
fn parent() -> String {
    let all = crate::win::process_list();
    let parent = all.iter().find(|(pid, _, _)| *pid == std::process::id()).map(|(_, parent, _)| *parent);
    all.iter().find(|(pid, _, _)| Some(*pid) == parent).map(|(_, _, name)| name.clone()).unwrap_or_default()
}

/// Names come from other programs and are shown in the window.
fn clean(name: &str) -> String {
    name.trim().chars().filter(|c| !c.is_control()).take(40).collect()
}

/// The name and the version.
fn name_of(client: &Value) -> Option<(String, String)> {
    let text = |key: &str| client[key].as_str().map(clean).filter(|t| !t.is_empty());
    let name = text("title").or_else(|| text("name"))?;
    let name = match name.as_str() {
        "claude-code" => "Claude Code",
        "claude-ai" => "Claude Desktop",
        other => other,
    };
    Some((name.to_owned(), text("version").unwrap_or_default()))
}

/// End the connection of one, by its process.
pub fn disconnect(id: u32) {
    if let Some(Err(e)) = folder().map(|f| std::fs::write(f.join(format!("{id}.leave")), "")) {
        log::warn!("the assistant was not told to leave: {e}");
    }
}

/// All that are connected now, the longest first.
pub fn connected() -> Vec<About> {
    folder().map(|f| connected_in(&f)).unwrap_or_default()
}

fn connected_in(folder: &Path) -> Vec<About> {
    let mut all = Vec::new();
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let lock = entry.path();
        if lock.extension().is_none_or(|e| e != "lock") {
            continue;
        }
        let Ok(held) = File::open(&lock) else { continue };
        let about = lock.with_extension("json");
        match held.try_lock_shared() {
            Err(TryLockError::WouldBlock) => {
                let said = std::fs::read_to_string(&about).ok().and_then(|t| serde_json::from_str(&t).ok());
                let id = about.file_stem().and_then(|s| s.to_str()?.parse().ok()).unwrap_or(0);
                all.push(About { id, ..said.unwrap_or_default() });
            }
            Ok(()) => {
                // Killed, unless it is just arriving.
                let old = entry.metadata().and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
                drop(held);
                if old.is_some_and(|age| age > Duration::from_secs(10)) {
                    let _ = std::fs::remove_file(&about);
                    let _ = std::fs::remove_file(&lock);
                    let _ = std::fs::remove_file(lock.with_extension("leave"));
                }
            }
            Err(TryLockError::Error(e)) => log::debug!("{}: {e}", lock.display()),
        }
    }
    all.sort_by(|a: &About, b| (a.since, &a.name).cmp(&(b.since, &b.name)));
    all
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn several_are_seen_until_they_go() {
        let folder = std::env::temp_dir().join(format!("wallkiln-guests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        assert!(connected_in(&folder).is_empty());
        let mut one = Guest::arrive_in(&folder, 1, "a").unwrap();
        let mut two = Guest::arrive_in(&folder, 2, "").unwrap();
        one.heard(&json!({"name": "claude-code", "version": "3.1"}), None);
        two.heard(&json!({"name": "x\n\u{7}y", "title": "Other"}), None);
        two.heard(&Value::Null, Some("status"));
        let all = connected_in(&folder);
        let mut names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
        names.sort();
        assert_eq!(names, ["Claude Code", "Other"]);
        assert_eq!(all.iter().find(|a| a.name == "Other").unwrap().last.as_ref().unwrap().0, "status");
        drop(one);
        assert_eq!(connected_in(&folder).len(), 1);
        // What a killed one leaves does not count.
        std::fs::write(folder.join("3.json"), "{}").unwrap();
        std::fs::write(folder.join("3.lock"), "").unwrap();
        assert_eq!(connected_in(&folder).len(), 1);
        drop(two);
        assert!(connected_in(&folder).is_empty());
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn keys_are_new_each_time_and_kept_as_hashes() {
        let ((one, secret), (two, _)) = (Key::new("Claude Code"), Key::new("Claude Code"));
        assert_ne!(one.hash, two.hash);
        assert!(one.fits(&hash(&secret)) && !two.fits(&hash(&secret)) && !one.fits(&hash("")));
        assert!(!serde_json::to_string(&one).unwrap().contains(&secret));
    }

    #[test]
    fn a_name_is_only_a_short_line() {
        assert_eq!(name_of(&json!({"name": "a\nb", "version": "2"})).unwrap(), ("ab".into(), "2".into()));
        assert_eq!(name_of(&json!({"name": "z".repeat(900)})).unwrap().0.len(), 40);
        assert_eq!(name_of(&json!({"name": " "})), None);
        assert_eq!(name_of(&Value::Null), None);
    }
}
