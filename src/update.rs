// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! update.rs — learn that a newer WallKiln is out, and install it (Windows).
//!
//! Beside the catalogue (`catalogue.rs`) lie `/v1/release.json`, which names
//! the newest version, and its Setup under `/v1/releases`. The window asks for
//! the first when it opens, unless that is turned off in Settings. Setup is
//! downloaded and started only when the user says so, and only when it has the
//! size and the checksum that `release.json` gives.
//!
//! `release.json` is signed (Ed25519). The secret key is on the maintainer's
//! computer only, never on the server, so who breaks into the server still
//! cannot make anybody install something. `update-key.pub` has the public
//! keys this build trusts: several while one takes the place of another.

use anyhow::{Context, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::path::Path;

const MAX_SETUP: u64 = 1 << 30;
const TRUSTED: &str = include_str!("../update-key.pub");
const SECRET_START: &str = "wallkiln-secret-key:";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub bytes: u64,
    pub sha256: String,
    /// Over all of the above, in hexadecimal.
    #[serde(default)]
    pub signature: String,
}

impl Release {
    /// What is signed. It says what it is for, so that no signature made for
    /// another purpose fits.
    fn message(&self) -> Vec<u8> {
        format!("wallkiln release for windows x64\n{}\n{}\n{}\n", self.version, self.bytes, self.sha256.to_ascii_lowercase()).into_bytes()
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.trim();
    if text.len() != N * 2 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut out = [0; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(out)
}

/// Whether one of the keys in `trusted` (one a line, `#` begins a comment) signed it.
fn is_signed(release: &Release, trusted: &str) -> bool {
    let Some(signature) = unhex::<64>(&release.signature).map(|s| Signature::from_bytes(&s)) else { return false };
    let keys = trusted.lines().filter(|l| !l.starts_with('#')).filter_map(unhex::<32>).filter_map(|k| VerifyingKey::from_bytes(&k).ok());
    keys.into_iter().any(|key| key.verify_strict(&release.message(), &signature).is_ok())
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

fn read(text: &str, trusted: &str) -> Result<Release> {
    let release: Release = serde_json::from_str(text.trim_start_matches('\u{feff}')).context("release.json is damaged")?;
    anyhow::ensure!(parts(&release.version).is_some(), "release.json names no version");
    anyhow::ensure!((1..=MAX_SETUP).contains(&release.bytes), "release.json gives no size");
    anyhow::ensure!(release.sha256.len() == 64 && release.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "release.json gives no checksum");
    anyhow::ensure!(is_signed(&release, trusted), "release.json is not signed by WallKiln");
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
    let release = read(&std::fs::read_to_string(&file)?, TRUSTED)?;
    Ok(is_newer(&release.version, env!("CARGO_PKG_VERSION")).then_some(release))
}

/// Download Setup, check it, and start it. Setup ends this program and starts
/// the new one.
#[cfg(windows)]
pub fn install(release: &Release, got: &std::sync::atomic::AtomicU64, stop: &std::sync::atomic::AtomicBool) -> Result<()> {
    let name = setup_name(&release.version);
    let setup = crate::catalogue::cache()?.join(&name);
    anyhow::ensure!(
        crate::catalogue::get(&format!("releases/{name}"), &setup, release.bytes, got, stop)?,
        "The new version is not there yet."
    );
    let (bytes, sum) = crate::catalogue::checksum(&setup)?;
    if bytes != release.bytes || !sum.eq_ignore_ascii_case(&release.sha256) {
        let _ = std::fs::remove_file(&setup);
        anyhow::bail!("The download is damaged or was changed, so it was not started. Try again later.");
    }
    std::process::Command::new(&setup).args(["/SILENT", "/NORESTART", "/update=1"]).spawn().context("Setup could not be started")?;
    Ok(())
}

/// Make a key for signing releases: the secret one into the new file `secret`,
/// the public one into `public`. The secret one is never shown.
pub fn make_key(secret: &Path, public: &Path) -> Result<()> {
    let folder = std::path::absolute(secret)?;
    anyhow::ensure!(
        !folder.ancestors().any(|a| a.join(".git").exists()),
        "the secret key must not lie in a git repository: it would go along when that is published"
    );
    let mut seed = [0; 32];
    getrandom::getrandom(&mut seed).map_err(|e| anyhow::anyhow!("no random numbers: {e}"))?;
    let key = SigningKey::from_bytes(&seed);
    std::fs::create_dir_all(folder.parent().context("bad path")?)?;
    let mut options = std::fs::OpenOptions::new();
    // Never over a key that is there: without it nobody gets updates any more.
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&folder).with_context(|| format!("{} cannot be made, or is there already", folder.display()))?;
    std::io::Write::write_all(&mut file, format!("{SECRET_START}{}\n", hex(&seed)).as_bytes())?;
    let line = format!("{}\n", hex(key.verifying_key().as_bytes()));
    let before = std::fs::read_to_string(public).unwrap_or_default();
    std::fs::write(public, before + &line)?;
    Ok(())
}

fn read_key(file: &Path) -> Result<SigningKey> {
    let text = std::fs::read_to_string(file).with_context(|| format!("reading the key {}", file.display()))?;
    let seed = text.trim().strip_prefix(SECRET_START).and_then(unhex::<32>).context("this is no secret key of WallKiln")?;
    Ok(SigningKey::from_bytes(&seed))
}

/// Put a Setup into the folder of the catalogue, to be uploaded. Nothing is sent anywhere.
pub fn prepare(setup: &Path, catalogue: &Path, key: &Path) -> Result<Release> {
    prepare_for(setup, catalogue, key, TRUSTED)
}

fn prepare_for(setup: &Path, catalogue: &Path, key: &Path, trusted: &str) -> Result<Release> {
    let key = read_key(key)?;
    let name = setup.file_name().and_then(|n| n.to_str()).context("bad file name")?;
    let version = name.strip_prefix("WallKiln-Setup-").and_then(|n| n.strip_suffix(".exe")).filter(|v| parts(v).is_some());
    let version = version.context("the file must be named WallKiln-Setup-<version>.exe")?.to_owned();
    let (bytes, sha256) = crate::catalogue::checksum(setup)?;
    let top = catalogue.join("v1");
    let to = top.join("releases").join(setup_name(&version));
    if to.is_file() {
        // People may have the checksum of the first one already.
        anyhow::ensure!(
            crate::catalogue::checksum(&to)?.1 == sha256,
            "another Setup of version {version} is there: give the new one a new version"
        );
    }
    std::fs::create_dir_all(top.join("releases"))?;
    std::fs::copy(setup, &to)?;
    let mut release = Release { version, bytes, sha256, signature: String::new() };
    release.signature = hex(&key.sign(&release.message()).to_bytes());
    anyhow::ensure!(
        is_signed(&release, trusted),
        "the installed WallKiln does not trust this key: its public part is not in update-key.pub"
    );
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
        for (a, b) in [
            ("0.4.1", "0.4.1"),
            ("0.4.0", "0.4.1"),
            ("0.5", "0.4.1"),
            ("0.5.0.1", "0.4.1"),
            ("0.5.x", "0.4.1"),
            ("", "0.4.1"),
            ("+1.0.0", "0.4.1"),
        ] {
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
        let (secret, public) = (tmp.join("keys/update.key"), tmp.join("update-key.pub"));
        make_key(&secret, &public).unwrap();
        // It is not replaced by another one.
        assert!(make_key(&secret, &public).is_err());
        let trusted = format!("# comment\n{}", std::fs::read_to_string(&public).unwrap());
        assert_eq!(trusted.lines().count(), 2);
        let release = prepare_for(&setup, &tmp, &secret, &trusted).unwrap();
        let text = std::fs::read_to_string(tmp.join("v1/release.json")).unwrap();
        assert_eq!(read(&text, &trusted).unwrap(), release);

        // Nothing in it can be changed, nor signed by somebody else.
        for (from, to) in
            [("0.9.0", "0.9.1"), ("\"bytes\": 3", "\"bytes\": 4"), ("ba7816bf", "ca7816bf"), ("\"signature\": \"", "\"signature\": \"0")]
        {
            assert!(text.contains(from), "{from}");
            assert!(read(&text.replace(from, to), &trusted).is_err(), "{from}");
        }
        assert!(read(&text.replace(&release.signature, ""), &trusted).is_err());
        assert!(read(&text, "").is_err() && read(&text, "# only a comment").is_err());
        let (other, other_public) = (tmp.join("keys/other.key"), tmp.join("other.pub"));
        make_key(&other, &other_public).unwrap();
        assert!(read(&text, &std::fs::read_to_string(&other_public).unwrap()).is_err());
        assert!(prepare_for(&setup, &tmp, &other, &trusted).is_err());
        // A secret key does not go where it would be published.
        std::fs::create_dir_all(tmp.join("repo/.git")).unwrap();
        assert!(make_key(&tmp.join("repo/a/update.key"), &public).is_err());
        assert_eq!((release.version.as_str(), release.bytes), ("0.9.0", 3));
        std::fs::write(&setup, "abd").unwrap();
        assert!(prepare_for(&setup, &tmp, &secret, &trusted).is_err());
        std::fs::write(tmp.join("setup.exe"), "abc").unwrap();
        assert!(prepare_for(&tmp.join("setup.exe"), &tmp, &secret, &trusted).is_err());
        assert!(read(r#"{"version": "../x", "bytes": 5, "sha256": ""}"#, &trusted).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
