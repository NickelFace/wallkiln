// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! update.rs — learn that a newer WallKiln is out, and install it (Windows).
//!
//! Beside the catalogue (`catalogue.rs`) lie `/v1/release.json`, which names
//! the newest version, and its Setup under `/v1/releases`. The window asks for
//! the first when it opens, unless that is turned off in Settings. Setup is
//! downloaded and started only when the user says so, and only when it has the
//! size and the checksum that `release.json` gives.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

const MAX_SETUP: u64 = 1 << 30;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub bytes: u64,
    pub sha256: String,
}

/// `1.2.3` as numbers; anything else is no version.
fn parts(version: &str) -> Option<[u32; 3]> {
    let mut numbers = version.split('.').map(|p| p.bytes().all(|b| b.is_ascii_digit()).then(|| p.parse().ok()).flatten());
    let found = [numbers.next()??, numbers.next()??, numbers.next()??];
    numbers.next().is_none().then_some(found)
}

fn is_newer(version: &str, than: &str) -> bool {
    parts(version).zip(parts(than)).is_some_and(|(a, b)| a > b)
}

fn setup_name(version: &str) -> String {
    format!("WallKiln-Setup-{version}.exe")
}

fn read(text: &str) -> Result<Release> {
    let release: Release = serde_json::from_str(text.trim_start_matches('\u{feff}')).context("release.json is damaged")?;
    anyhow::ensure!(parts(&release.version).is_some(), "release.json names no version");
    anyhow::ensure!((1..=MAX_SETUP).contains(&release.bytes), "release.json gives no size");
    anyhow::ensure!(release.sha256.len() == 64 && release.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "release.json gives no checksum");
    Ok(release)
}

/// The newest release when it is newer than this program.
#[cfg(windows)]
pub fn newer() -> Result<Option<Release>> {
    use std::sync::atomic::{AtomicBool, AtomicU64};
    let cache = crate::catalogue::cache()?;
    // A Setup that has done its work.
    for entry in std::fs::read_dir(&cache).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("WallKiln-Setup-") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let file = cache.join("release.json");
    if !crate::catalogue::get("release.json", &file, 64 << 10, &AtomicU64::new(0), &AtomicBool::new(false))? {
        return Ok(None);
    }
    let release = read(&std::fs::read_to_string(&file)?)?;
    Ok(is_newer(&release.version, env!("CARGO_PKG_VERSION")).then_some(release))
}

/// Download Setup, check it, and start it. Setup ends this program and starts
/// the new one.
#[cfg(windows)]
pub fn install(release: &Release, got: &std::sync::atomic::AtomicU64, stop: &std::sync::atomic::AtomicBool) -> Result<()> {
    let name = setup_name(&release.version);
    let setup = crate::catalogue::cache()?.join(&name);
    anyhow::ensure!(crate::catalogue::get(&format!("releases/{name}"), &setup, release.bytes, got, stop)?, "The new version is not there yet.");
    let (bytes, sum) = crate::catalogue::checksum(&setup)?;
    if bytes != release.bytes || !sum.eq_ignore_ascii_case(&release.sha256) {
        let _ = std::fs::remove_file(&setup);
        anyhow::bail!("The download is damaged or was changed, so it was not started. Try again later.");
    }
    std::process::Command::new(&setup).args(["/SILENT", "/NORESTART", "/update=1"]).spawn().context("Setup could not be started")?;
    Ok(())
}

/// Put a Setup into the folder of the catalogue, to be uploaded. Nothing is sent anywhere.
pub fn prepare(setup: &Path, catalogue: &Path) -> Result<Release> {
    let name = setup.file_name().and_then(|n| n.to_str()).context("bad file name")?;
    let version = name.strip_prefix("WallKiln-Setup-").and_then(|n| n.strip_suffix(".exe")).filter(|v| parts(v).is_some());
    let version = version.context("the file must be named WallKiln-Setup-<version>.exe")?.to_owned();
    let (bytes, sha256) = crate::catalogue::checksum(setup)?;
    let top = catalogue.join("v1");
    let to = top.join("releases").join(setup_name(&version));
    if to.is_file() {
        // People may have the checksum of the first one already.
        anyhow::ensure!(crate::catalogue::checksum(&to)?.1 == sha256, "another Setup of version {version} is there: give the new one a new version");
    }
    std::fs::create_dir_all(top.join("releases"))?;
    std::fs::copy(setup, &to)?;
    let release = Release { version, bytes, sha256 };
    std::fs::write(top.join("release.json"), serde_json::to_string_pretty(&release)?)?;
    Ok(release)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(is_newer("0.4.10", "0.4.9"));
        assert!(is_newer("1.0.0", "0.9.9"));
        for (a, b) in [("0.4.1", "0.4.1"), ("0.4.0", "0.4.1"), ("0.5", "0.4.1"), ("0.5.0.1", "0.4.1"), ("0.5.x", "0.4.1"), ("", "0.4.1"), ("+1.0.0", "0.4.1")] {
            assert!(!is_newer(a, b), "{a} {b}");
        }
    }

    #[test]
    fn a_release_is_prepared_and_read() {
        let tmp = std::env::temp_dir().join(format!("wallkiln-release-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let setup = tmp.join("WallKiln-Setup-0.9.0.exe");
        std::fs::write(&setup, "abc").unwrap();
        let release = prepare(&setup, &tmp).unwrap();
        assert_eq!(read(&std::fs::read_to_string(tmp.join("v1/release.json")).unwrap()).unwrap(), release);
        assert_eq!((release.version.as_str(), release.bytes), ("0.9.0", 3));
        std::fs::write(&setup, "abd").unwrap();
        assert!(prepare(&setup, &tmp).is_err());
        std::fs::write(tmp.join("setup.exe"), "abc").unwrap();
        assert!(prepare(&tmp.join("setup.exe"), &tmp).is_err());
        assert!(read(r#"{"version": "../x", "bytes": 5, "sha256": ""}"#).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
