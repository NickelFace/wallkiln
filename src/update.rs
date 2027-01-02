// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! update.rs — learn that a newer WallKiln is out, and install it.
//!
//! The releases of WallKiln on GitHub carry its Setup and, once the maintainer
//! signed it, `release.json`, which names that version, its size and checksum.
//! The window looks there when it opens and then once an hour, and so does the
//! tray, which tells of a new version with a notification of Windows (`win.rs`),
//! unless that is turned off in Settings. A release without `release.json` is not offered.
//! Setup is downloaded and started only when the user says so, and only when it
//! has the size and the checksum that `release.json` gives. On Linux the same
//! goes for the .deb, which `release.json` names too (`update_linux.rs`).
//!
//! `release.json` is signed (Ed25519). The secret key is on the maintainer's
//! computer only, never on GitHub or a server, so who gets into the repository
//! or its builds still cannot make anybody install something. `update-key.pub`
//! has the public keys this build trusts: several while one takes the place of
//! another. WallKiln 0.10.2 and older look for `release.json` beside the
//! catalogue (`catalogue.rs`) instead.

use anyhow::{Context, Result};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[cfg(target_os = "linux")]
#[path = "update_linux.rs"]
mod linux;
#[cfg(target_os = "linux")]
pub use linux::{install, open_page, way, Way};

const MAX_SETUP: u64 = 1 << 30;
const TRUSTED: &str = include_str!("../update-key.pub");
const SECRET_START: &str = "wallkiln-secret-key:";
/// Where the releases are, `owner/name` on GitHub.
const REPOSITORY: &str = "NickelFace/wallkiln";
/// The list of releases GitHub gives; it has the notes of each.
const MAX_LIST: u64 = 4 << 20;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub bytes: u64,
    pub sha256: String,
    /// Over all of the above, in hexadecimal.
    #[serde(default)]
    pub signature: String,
    /// The package for Linux, signed by itself: a WallKiln that does not know of it
    /// checks the above as before.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deb: Option<Package>,
    /// Where its Setup is downloaded from. Not signed: the checksum is.
    #[serde(skip)]
    pub setup_url: String,
    /// The same of its package; empty when there is none for this computer.
    #[serde(skip)]
    pub deb_url: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Package {
    pub name: String,
    pub bytes: u64,
    pub sha256: String,
    pub signature: String,
}

/// A release as GitHub lists it.
#[derive(Deserialize)]
struct Listed {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
}

struct Picked {
    version: String,
    /// The address of its `release.json`.
    signed: String,
    setup: Asset,
    debs: Vec<Asset>,
}

/// Of the releases in `list` (GitHub's answer), the one with the highest
/// version that has a Setup and `release.json`.
fn pick(list: &str) -> Result<Option<Picked>> {
    let listed: Vec<Listed> = serde_json::from_str(list).context("GitHub's list of releases is damaged")?;
    let ours = format!("https://github.com/{REPOSITORY}/releases/download/");
    let mut best: Option<Picked> = None;
    for release in listed.into_iter().filter(|r| !r.draft) {
        let version = release.tag_name.trim_start_matches('v').to_owned();
        if parts(&version).is_none() || best.as_ref().is_some_and(|b| !is_newer(&version, &b.version)) {
            continue;
        }
        let (mut signed, mut setup, mut debs) = (None, None, Vec::new());
        for asset in release.assets.into_iter().filter(|a| a.browser_download_url.starts_with(&ours)) {
            if asset.name == "release.json" {
                signed = Some(asset.browser_download_url);
            } else if asset.name == setup_name(&version) {
                setup = Some(asset);
            } else if asset.name.ends_with(".deb") {
                debs.push(asset);
            }
        }
        if let (Some(signed), Some(setup)) = (signed, setup) {
            best = Some(Picked { version, signed, setup, debs });
        }
    }
    Ok(best)
}

/// `release.json` of a release must be about that release and its Setup.
fn matches(release: &Release, version: &str, setup: &Asset) -> Result<()> {
    anyhow::ensure!(release.version == version, "release.json of {version} names version {}", release.version);
    anyhow::ensure!(release.bytes == setup.size, "the Setup of {version} is not the one release.json names");
    Ok(())
}

impl Release {
    /// What is signed. It says what it is for, so that no signature made for
    /// another purpose fits.
    fn message(&self) -> Vec<u8> {
        format!("wallkiln release for windows x64\n{}\n{}\n{}\n", self.version, self.bytes, self.sha256.to_ascii_lowercase()).into_bytes()
    }

    /// How much an update downloads here.
    pub fn download_bytes(&self) -> u64 {
        match &self.deb {
            Some(deb) if cfg!(target_os = "linux") => deb.bytes,
            _ => self.bytes,
        }
    }
}

impl Package {
    /// What is signed: also the version, so that no older package can be offered as a newer one.
    fn message(&self, version: &str) -> Vec<u8> {
        format!("wallkiln package for linux\n{version}\n{}\n{}\n{}\n", self.name, self.bytes, self.sha256.to_ascii_lowercase()).into_bytes()
    }

    fn check(&self, version: &str, trusted: &str) -> Result<()> {
        anyhow::ensure!(is_deb_of(&self.name, version), "release.json names a package of another version");
        anyhow::ensure!((1..=MAX_SETUP).contains(&self.bytes), "release.json gives no size of the package");
        anyhow::ensure!(is_checksum(&self.sha256), "release.json gives no checksum of the package");
        anyhow::ensure!(
            is_signed(&self.message(version), &self.signature, trusted),
            "the package in release.json is not signed by WallKiln"
        );
        Ok(())
    }
}

/// `wallkiln_<version>_<arch>.deb`, maybe with `+git<commit>` after the version.
fn is_deb_of(name: &str, version: &str) -> bool {
    let rest = name.strip_prefix("wallkiln_").and_then(|n| n.strip_prefix(version)).and_then(|n| n.strip_suffix(".deb"));
    rest.is_some_and(|r| r.starts_with(['_', '+']) && r.bytes().all(|b| b.is_ascii_alphanumeric() || b"_+".contains(&b)))
}

/// The end of the name of a package for this computer.
fn deb_end() -> &'static str {
    match std::env::consts::ARCH {
        "x86_64" => "_amd64.deb",
        "aarch64" => "_arm64.deb",
        _ => "_unknown",
    }
}

fn is_checksum(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())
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
fn is_signed(message: &[u8], signature: &str, trusted: &str) -> bool {
    let Some(signature) = unhex::<64>(signature).map(|s| Signature::from_bytes(&s)) else { return false };
    let keys = trusted.lines().filter(|l| !l.starts_with('#')).filter_map(unhex::<32>).filter_map(|k| VerifyingKey::from_bytes(&k).ok());
    keys.into_iter().any(|key| key.verify_strict(message, &signature).is_ok())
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
    anyhow::ensure!(is_checksum(&release.sha256), "release.json gives no checksum");
    anyhow::ensure!(is_signed(&release.message(), &release.signature, trusted), "release.json is not signed by WallKiln");
    if let Some(deb) = &release.deb {
        deb.check(&release.version, trusted)?;
    }
    Ok(release)
}

/// Take away the Setups that have done their work. Only the window, which
/// downloads them, does this.
#[cfg(windows)]
pub fn clear_setups() {
    let Ok(cache) = crate::catalogue::cache() else { return };
    for entry in std::fs::read_dir(&cache).into_iter().flatten().flatten() {
        if entry.file_name().to_string_lossy().starts_with("WallKiln-Setup-") {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The newest release when it is newer than this program. The window and the
/// tray may ask at once: each keeps its files apart.
pub fn newer() -> Result<Option<Release>> {
    use std::sync::atomic::{AtomicBool, AtomicU64};
    let folder = crate::catalogue::cache()?.join(format!("update-{}", std::process::id()));
    let found = (|| {
        let get = |url: &str, to: &Path, most| crate::catalogue::fetch(url, to, most, &AtomicU64::new(0), &AtomicBool::new(false), true);
        let list = folder.join("releases.json");
        // Pre-releases too: which one is offered, the signature decides.
        anyhow::ensure!(
            get(&format!("https://api.github.com/repos/{REPOSITORY}/releases?per_page=20"), &list, MAX_LIST)?,
            "GitHub does not know {REPOSITORY}"
        );
        let Some(Picked { version, signed, setup, debs }) = pick(&std::fs::read_to_string(&list)?)? else { return Ok(None) };
        if !is_newer(&version, env!("CARGO_PKG_VERSION")) {
            return Ok(None);
        }
        let file = folder.join("release.json");
        anyhow::ensure!(get(&signed, &file, 64 << 10)?, "release.json of {version} is not there");
        let mut release = read(&std::fs::read_to_string(&file)?, TRUSTED)?;
        matches(&release, &version, &setup)?;
        release.setup_url = setup.browser_download_url;
        if let Some(deb) = release.deb.as_ref().filter(|d| d.name.ends_with(deb_end())) {
            release.deb_url =
                debs.into_iter().find(|a| a.name == deb.name && a.size == deb.bytes).map_or(String::new(), |a| a.browser_download_url);
        }
        Ok(Some(release))
    })();
    let _ = std::fs::remove_dir_all(&folder);
    found
}

/// Download Setup, check it, and start it. Setup ends this program and starts
/// the new one.
#[cfg(windows)]
pub fn install(release: &Release, got: &std::sync::atomic::AtomicU64, stop: &std::sync::atomic::AtomicBool) -> Result<()> {
    let name = setup_name(&release.version);
    let setup = crate::catalogue::cache()?.join(&name);
    anyhow::ensure!(
        crate::catalogue::fetch(&release.setup_url, &setup, release.bytes, got, stop, true)?,
        "The new version is not there yet."
    );
    let (bytes, sum) = crate::catalogue::checksum(&setup)?;
    if bytes != release.bytes || !sum.eq_ignore_ascii_case(&release.sha256) {
        let _ = std::fs::remove_file(&setup);
        anyhow::bail!("The download is damaged or was changed, so it was not started. Try again later.");
    }
    start(&setup, Then::Window)
}

/// What Setup starts when it has installed the new version.
#[cfg(windows)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Then {
    /// The window, quietly but with Setup's progress shown: the user asked for it.
    Window,
    /// Only the tray, with no window of Setup at all: at login.
    Tray,
}

/// Start a checked Setup. It ends WallKiln, installs and starts it again.
#[cfg(windows)]
pub fn start(setup: &Path, then: Then) -> Result<()> {
    let (quiet, update) = match then {
        Then::Window => ("/SILENT", "/update=1"),
        Then::Tray => ("/VERYSILENT", "/update=tray"),
    };
    std::process::Command::new(setup)
        .args([quiet, "/SUPPRESSMSGBOXES", "/NORESTART", update])
        .spawn()
        .context("Setup could not be started")?;
    Ok(())
}

/// Start the Setup that is ready now. The tray puts a newer version in the place
/// of the one before, so a path from an earlier look may lead nowhere. False when
/// none is ready.
#[cfg(windows)]
pub fn start_ready(then: Then) -> Result<bool> {
    let Some((release, setup)) = ready() else { return Ok(false) };
    start(&setup, then)?;
    log::info!("installing WallKiln {}, downloaded before", release.version);
    Ok(true)
}

/// Where the tray keeps a newer version it downloaded by itself.
#[cfg(windows)]
fn ready_folder() -> Result<std::path::PathBuf> {
    Ok(crate::catalogue::cache()?.join("ready"))
}

/// A newer version downloaded before and ready to install: its release and its
/// Setup. Its signature, version, size and checksum are checked each time; what
/// fails, or is not newer than this program any more, is taken away.
#[cfg(windows)]
pub fn ready() -> Option<(Release, std::path::PathBuf)> {
    ready_in(&ready_folder().ok()?, TRUSTED, env!("CARGO_PKG_VERSION"))
}

#[cfg(any(windows, test))]
fn ready_in(folder: &Path, trusted: &str, running: &str) -> Option<(Release, std::path::PathBuf)> {
    let found = (|| -> Result<Option<(Release, std::path::PathBuf)>> {
        // Written last, once the Setup beside it was checked.
        let Ok(text) = std::fs::read_to_string(folder.join("release.json")) else { return Ok(None) };
        let release = read(&text, trusted)?;
        anyhow::ensure!(is_newer(&release.version, running), "WallKiln {} is installed", release.version);
        let setup = folder.join(setup_name(&release.version));
        let (bytes, sum) = crate::catalogue::checksum(&setup)?;
        anyhow::ensure!(
            bytes == release.bytes && sum.eq_ignore_ascii_case(&release.sha256),
            "the Setup of {} was changed",
            release.version
        );
        Ok(Some((release, setup)))
    })();
    found.unwrap_or_else(|e| {
        log::info!("the version downloaded before is not used: {e:#}");
        let _ = std::fs::remove_dir_all(folder);
        None
    })
}

/// Download the Setup of `release` in the background and keep it, checked, for
/// `ready`. Only the tray does this, one download at a time.
#[cfg(windows)]
pub fn download(release: &Release) -> Result<std::path::PathBuf> {
    use std::sync::atomic::{AtomicBool, AtomicU64};
    if let Some((_, setup)) = ready().filter(|(r, _)| r.version == release.version) {
        return Ok(setup);
    }
    let folder = ready_folder()?;
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder)?;
    let setup = folder.join(setup_name(&release.version));
    let got = crate::catalogue::fetch(&release.setup_url, &setup, release.bytes, &AtomicU64::new(0), &AtomicBool::new(false), true);
    let checked = got.and_then(|there| {
        anyhow::ensure!(there, "the Setup of {} is not there yet", release.version);
        let (bytes, sum) = crate::catalogue::checksum(&setup)?;
        anyhow::ensure!(
            bytes == release.bytes && sum.eq_ignore_ascii_case(&release.sha256),
            "the download of {} is damaged",
            release.version
        );
        std::fs::write(folder.join("release.json"), serde_json::to_string_pretty(release)?)?;
        Ok(())
    });
    if let Err(e) = checked {
        let _ = std::fs::remove_dir_all(&folder);
        return Err(e);
    }
    Ok(setup)
}

/// Install a version that is ready when the tray starts at login, before any
/// wallpaper is shown, as Claude does. Once for each version: if its Setup
/// failed, the tray starts as usual and the Update button stays. True when
/// Setup was started and the tray should end.
#[cfg(windows)]
pub fn install_ready_at_start() -> bool {
    let Some((release, setup)) = ready() else { return false };
    let Ok(folder) = ready_folder() else { return false };
    let tried = folder.join("tried");
    if std::fs::read_to_string(&tried).is_ok_and(|v| v.trim() == release.version) {
        return false;
    }
    let _ = std::fs::write(&tried, &release.version);
    match start(&setup, Then::Tray) {
        Ok(()) => {
            log::info!("installing WallKiln {}, downloaded before", release.version);
            true
        }
        Err(e) => {
            log::warn!("WallKiln {} was not installed: {e:#}", release.version);
            false
        }
    }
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

/// Put a Setup into the folder of the catalogue, to be uploaded, and sign it and
/// the package for Linux. Nothing is sent anywhere.
pub fn prepare(setup: &Path, deb: Option<&Path>, catalogue: &Path, key: &Path) -> Result<Release> {
    prepare_for(setup, deb, catalogue, key, TRUSTED)
}

fn prepare_for(setup: &Path, deb: Option<&Path>, catalogue: &Path, key: &Path, trusted: &str) -> Result<Release> {
    let key = read_key(key)?;
    let name = setup.file_name().and_then(|n| n.to_str()).context("bad file name")?;
    let version = name.strip_prefix("WallKiln-Setup-").and_then(|n| n.strip_suffix(".exe")).filter(|v| parts(v).is_some());
    let version = version.context("the file must be named WallKiln-Setup-<version>.exe")?.to_owned();
    let (bytes, sha256) = crate::catalogue::checksum(setup)?;
    let deb = deb.map(|file| -> Result<Package> {
        let name = file.file_name().and_then(|n| n.to_str()).context("bad file name")?.to_owned();
        anyhow::ensure!(
            is_deb_of(&name, &version),
            "the package must be named wallkiln_{version}_<arch>.deb, or with +git<commit> after the version"
        );
        let (bytes, sha256) = crate::catalogue::checksum(file)?;
        let mut package = Package { name, bytes, sha256, signature: String::new() };
        package.signature = hex(&key.sign(&package.message(&version)).to_bytes());
        Ok(package)
    });
    let deb = deb.transpose()?;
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
    let mut release = Release { version, bytes, sha256, signature: String::new(), deb, setup_url: String::new(), deb_url: String::new() };
    release.signature = hex(&key.sign(&release.message()).to_bytes());
    anyhow::ensure!(
        is_signed(&release.message(), &release.signature, trusted),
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
        let release = prepare_for(&setup, None, &tmp, &secret, &trusted).unwrap();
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
        assert!(prepare_for(&setup, None, &tmp, &other, &trusted).is_err());
        // A secret key does not go where it would be published.
        std::fs::create_dir_all(tmp.join("repo/.git")).unwrap();
        assert!(make_key(&tmp.join("repo/a/update.key"), &public).is_err());
        assert_eq!((release.version.as_str(), release.bytes), ("0.9.0", 3));
        std::fs::write(&setup, "abd").unwrap();
        assert!(prepare_for(&setup, None, &tmp, &secret, &trusted).is_err());
        std::fs::write(tmp.join("setup.exe"), "abc").unwrap();
        assert!(prepare_for(&tmp.join("setup.exe"), None, &tmp, &secret, &trusted).is_err());
        assert!(read(r#"{"version": "../x", "bytes": 5, "sha256": ""}"#, &trusted).is_err());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn the_package_for_linux_is_signed_too() {
        let tmp = std::env::temp_dir().join(format!("wallkiln-deb-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let (setup, deb) = (tmp.join("WallKiln-Setup-0.15.0.exe"), tmp.join("wallkiln_0.15.0+gitabc_amd64.deb"));
        std::fs::write(&setup, "abc").unwrap();
        std::fs::write(&deb, "defg").unwrap();
        let (secret, public) = (tmp.join("keys/update.key"), tmp.join("update-key.pub"));
        make_key(&secret, &public).unwrap();
        let trusted = std::fs::read_to_string(&public).unwrap();
        let release = prepare_for(&setup, Some(&deb), &tmp, &secret, &trusted).unwrap();
        let text = std::fs::read_to_string(tmp.join("v1/release.json")).unwrap();
        assert_eq!(read(&text, &trusted).unwrap(), release);
        let package = release.deb.clone().unwrap();
        assert_eq!((package.name.as_str(), package.bytes), ("wallkiln_0.15.0+gitabc_amd64.deb", 4));

        // Nothing about it can be changed, and it fits no other version.
        for changed in [
            Package { bytes: 5, ..package.clone() },
            Package { name: "wallkiln_0.15.0+gitabd_amd64.deb".into(), ..package.clone() },
            Package { sha256: "0".repeat(64), ..package.clone() },
            Package { signature: release.signature.clone(), ..package.clone() },
        ] {
            let text = serde_json::to_string(&Release { deb: Some(changed), ..release.clone() }).unwrap();
            assert!(read(&text, &trusted).is_err(), "{text}");
        }
        assert!(package.check("0.15.1", &trusted).is_err());
        // Without it the rest is as it was: what a WallKiln before this one reads.
        let plain = Release { deb: None, ..release.clone() };
        assert_eq!(prepare_for(&setup, None, &tmp, &secret, &trusted).unwrap(), plain);
        assert!(!std::fs::read_to_string(tmp.join("v1/release.json")).unwrap().contains("\"deb\""));

        for bad in
            ["wallkiln_0.15.1_amd64.deb", "wallkiln_0.15.01_amd64.deb", "wallkiln_0.15.0_../a.deb", "wallkiln_0.15.0.deb", "0.15.0.deb"]
        {
            assert!(!is_deb_of(bad, "0.15.0"), "{bad}");
        }
        assert!(is_deb_of("wallkiln_0.15.0_arm64.deb", "0.15.0"));
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    fn listed(tag: &str, draft: bool, assets: &[(&str, u64)]) -> serde_json::Value {
        let assets: Vec<_> = assets
            .iter()
            .map(|(name, size)| {
                let url = if name.starts_with("elsewhere/") {
                    format!("https://example.com/{name}")
                } else {
                    format!("https://github.com/{REPOSITORY}/releases/download/{tag}/{name}")
                };
                serde_json::json!({"name": name.trim_start_matches("elsewhere/"), "size": size, "browser_download_url": url})
            })
            .collect();
        serde_json::json!({"tag_name": tag, "draft": draft, "prerelease": true, "assets": assets})
    }

    #[test]
    fn a_version_downloaded_before_is_checked_again() {
        let tmp = std::env::temp_dir().join(format!("wallkiln-ready-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let ready = tmp.join("ready");
        std::fs::create_dir_all(&ready).unwrap();
        let setup = ready.join("WallKiln-Setup-0.11.0.exe");
        std::fs::write(&setup, "abc").unwrap();
        let (secret, public) = (tmp.join("keys/update.key"), tmp.join("update-key.pub"));
        make_key(&secret, &public).unwrap();
        let trusted = std::fs::read_to_string(&public).unwrap();
        // As download leaves it: the Setup, and release.json beside it.
        let release = prepare_for(&setup, None, &tmp.join("catalogue"), &secret, &trusted).unwrap();
        let put = || std::fs::write(ready.join("release.json"), serde_json::to_string_pretty(&release).unwrap()).unwrap();
        put();
        assert_eq!(ready_in(&ready, &trusted, "0.10.3").map(|(r, s)| (r.version, s)), Some(("0.11.0".into(), setup.clone())));

        // Installed already: it goes.
        assert!(ready_in(&ready, &trusted, "0.11.0").is_none());
        assert!(!ready.exists());
        // Changed after it was checked: it goes.
        std::fs::create_dir_all(&ready).unwrap();
        std::fs::write(&setup, "abd").unwrap();
        put();
        assert!(ready_in(&ready, &trusted, "0.10.3").is_none());
        assert!(!ready.exists());
        // Signed by another key: it goes.
        std::fs::create_dir_all(&ready).unwrap();
        std::fs::write(&setup, "abc").unwrap();
        put();
        assert!(ready_in(&ready, "", "0.10.3").is_none());
        assert!(!ready.exists());
        // Still downloading, release.json not there yet: it stays.
        std::fs::create_dir_all(&ready).unwrap();
        std::fs::write(ready.join("WallKiln-Setup-0.11.0.part"), "a").unwrap();
        assert!(ready_in(&ready, &trusted, "0.10.3").is_none());
        assert!(ready.join("WallKiln-Setup-0.11.0.part").exists());
        std::fs::remove_dir_all(&tmp).unwrap();
    }

    #[test]
    fn the_highest_signed_release_on_github_is_picked() {
        let list = serde_json::json!([
            // Newer, but nobody signed it yet.
            listed("v0.11.0", false, &[("WallKiln-Setup-0.11.0.exe", 9), ("SHA256SUMS", 1)]),
            // Signed, but a draft.
            listed("v0.10.9", true, &[("WallKiln-Setup-0.10.9.exe", 9), ("release.json", 1)]),
            // Its files are not on GitHub.
            listed("v0.10.8", false, &[("elsewhere/WallKiln-Setup-0.10.8.exe", 9), ("elsewhere/release.json", 1)]),
            // A Setup of another version.
            listed("v0.10.7", false, &[("WallKiln-Setup-0.10.6.exe", 9), ("release.json", 1)]),
            listed("v0.10.3", false, &[("WallKiln-Setup-0.10.3.exe", 7), ("release.json", 1)]),
            listed("v0.10.10", false, &[("WallKiln-Setup-0.10.10.exe", 8), ("release.json", 1), ("wallkiln_0.10.10+gitabc_amd64.deb", 5)]),
            listed("latest", false, &[("release.json", 1)]),
        ])
        .to_string();
        let Picked { version, signed, setup, debs } = pick(&list).unwrap().unwrap();
        assert_eq!(debs.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["wallkiln_0.10.10+gitabc_amd64.deb"]);
        assert_eq!(version, "0.10.10");
        assert_eq!(signed, format!("https://github.com/{REPOSITORY}/releases/download/v0.10.10/release.json"));
        assert_eq!((setup.name.as_str(), setup.size), ("WallKiln-Setup-0.10.10.exe", 8));

        let mut release = Release {
            version: "0.10.10".into(),
            bytes: 8,
            sha256: String::new(),
            signature: String::new(),
            deb: None,
            setup_url: String::new(),
            deb_url: String::new(),
        };
        assert!(matches(&release, &version, &setup).is_ok());
        release.bytes = 9;
        assert!(matches(&release, &version, &setup).is_err(), "another Setup");
        release.bytes = 8;
        // A signed release.json of an older version put into a newer release.
        release.version = "0.10.3".into();
        assert!(matches(&release, &version, &setup).is_err());

        assert!(pick("[]").unwrap().is_none());
        assert!(pick(&serde_json::json!([listed("v0.11.0", false, &[("WallKiln-Setup-0.11.0.exe", 9)])]).to_string()).unwrap().is_none());
        assert!(pick("{\"message\": \"API rate limit exceeded\"}").is_err());
    }
}
