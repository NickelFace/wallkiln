// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! update_linux.rs — put a newer WallKiln in the place of this one on Linux.
//!
//! The .deb of a release is downloaded and compared with what `release.json`
//! signs (`update.rs`). What happens then depends on how this copy came here:
//! installed as a package, apt installs the new one and the system asks for the
//! administrator's password; a copy of the user's own in `~/.local` gets its
//! files replaced without one, and the files before are kept. Any other copy,
//! such as one of the AUR or a build tried out, only opens the page of the release.

use super::{Package, Release, REPOSITORY};
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64};

const LIVE: &str = "lib/qt6/qml/org/wallkiln/live";

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Way {
    /// apt, which needs the administrator.
    Apt,
    /// The files in `~/.local`.
    Home,
    /// The page of the release.
    Page,
}

/// How this copy gets the version `release`.
pub fn way(release: &Release) -> Way {
    if release.deb.is_none() || release.deb_url.is_empty() {
        return Way::Page;
    }
    let owned = || {
        Command::new("dpkg-query").args(["-W", "-f", "${db:Status-Status}", "wallkiln"]).output().is_ok_and(|o| o.stdout == b"installed")
    };
    way_for(&crate::desktop::executable(), dirs::home_dir().as_deref(), crate::doctor::on_path, owned)
}

fn way_for(program: &Path, home: Option<&Path>, on_path: impl Fn(&str) -> bool, owned: impl Fn() -> bool) -> Way {
    if program == Path::new("/usr/bin/wallkiln") {
        return if on_path("pkexec") && on_path("apt-get") && owned() { Way::Apt } else { Way::Page };
    }
    let ours = home.is_some_and(|h| program == h.join(".local/bin/wallkiln"));
    if ours && on_path("dpkg-deb") {
        Way::Home
    } else {
        Way::Page
    }
}

/// Open the page of a release on GitHub, with its notes and its packages.
pub fn open_page(version: &str) -> Result<()> {
    let page = format!("https://github.com/{REPOSITORY}/releases/tag/v{version}");
    let mut child = Command::new("xdg-open").arg(page).spawn().context("opening the browser")?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Download the package of `release`, check it, install it and start the new
/// version, whose window takes the place of this one.
pub fn install(release: &Release, got: &AtomicU64, stop: &AtomicBool) -> Result<()> {
    let package = release.deb.as_ref().context("this release has no package")?;
    let folder = crate::catalogue::cache()?.join("package");
    let _ = std::fs::remove_dir_all(&folder);
    let done = (|| {
        let deb = folder.join("wallkiln.deb");
        anyhow::ensure!(
            crate::catalogue::fetch(&release.deb_url, &deb, package.bytes, got, stop, true)?,
            "The new version is not there yet."
        );
        check(&deb, package)?;
        match way(release) {
            Way::Apt => install_package(&deb, package),
            Way::Home => {
                let home = dirs::home_dir().context("no home directory")?;
                let kept = dirs::data_dir().context("no data directory")?.join("wallkiln/previous-version");
                install_home(&deb, &folder.join("new"), &home.join(".local"), &kept, &release.version)
            }
            Way::Page => anyhow::bail!("this copy of WallKiln cannot update itself"),
        }
    })();
    let _ = std::fs::remove_dir_all(&folder);
    done?;
    log::info!("WallKiln {} is installed", release.version);
    start_new()
}

fn check(deb: &Path, package: &Package) -> Result<()> {
    let (bytes, sum) = crate::catalogue::checksum(deb)?;
    anyhow::ensure!(
        bytes == package.bytes && sum.eq_ignore_ascii_case(&package.sha256),
        "The download is damaged or was changed, so it was not started. Try again later."
    );
    Ok(())
}

/// Run as root: the package is copied to where only root writes and compared
/// there once more, so what was checked is what gets installed.
const AS_ROOT: &str = r#"set -e
umask 022
d=$(mktemp -d /var/tmp/wallkiln-update.XXXXXX)
trap 'rm -rf "$d"' EXIT
cp -- "$1" "$d/wallkiln.deb"
echo "$2  $d/wallkiln.deb" | sha256sum --check --status
chmod 755 "$d"
DEBIAN_FRONTEND=noninteractive apt-get -o DPkg::Lock::Timeout=60 install -y "$d/wallkiln.deb" >&2"#;

fn install_package(deb: &Path, package: &Package) -> Result<()> {
    let out = Command::new("pkexec")
        .args(["/bin/sh", "-c", AS_ROOT, "wallkiln-update"])
        .arg(deb)
        .arg(package.sha256.to_ascii_lowercase())
        .stdin(Stdio::null())
        .output()
        .context("pkexec could not be started")?;
    match out.status.code() {
        Some(0) => Ok(()),
        // The password was not given, or this user may not.
        Some(126 | 127) => anyhow::bail!("{}", t!("The update was not allowed, so nothing was changed.")),
        _ => {
            let said = String::from_utf8_lossy(&out.stderr);
            log::warn!("apt: {}", said.trim());
            anyhow::bail!("apt could not install it: {}", said.trim().lines().last().unwrap_or("no reason given"))
        }
    }
}

/// Replace the copy under `local` (`~/.local`) by the one in `deb`, unpacked
/// into `new`. The files before go to `kept`; they come back if something fails.
fn install_home(deb: &Path, new: &Path, local: &Path, kept: &Path, version: &str) -> Result<()> {
    std::fs::create_dir_all(new)?;
    let out = Command::new("dpkg-deb").arg("-x").arg(deb).arg(new).output().context("dpkg-deb could not be started")?;
    anyhow::ensure!(out.status.success(), "the package cannot be unpacked: {}", String::from_utf8_lossy(&out.stderr).trim());
    let mut files = vec![(new.join("usr/bin/wallkiln"), PathBuf::from("bin/wallkiln"))];
    // The part inside Plasma, when it is here too and not a package's.
    if local.join(LIVE).join("qmldir").is_file() {
        let live = std::fs::read_dir(new.join("usr/lib"))?
            .flatten()
            .map(|d| d.path().join("qt6/qml/org/wallkiln/live"))
            .find(|d| d.is_dir())
            .context("the package lacks the module for Plasma")?;
        for entry in std::fs::read_dir(&live)? {
            let entry = entry?;
            files.push((entry.path(), Path::new(LIVE).join(entry.file_name())));
        }
    }
    // It must run here before it replaces what does: a package is built for one
    // release of the system, and another may have an older Qt.
    let said = Command::new(&files[0].0).arg("--version").output().context("the new version does not start on this system")?;
    let said = String::from_utf8_lossy(&said.stdout).into_owned();
    anyhow::ensure!(said.split_whitespace().nth(1) == Some(version), "the new version does not start on this system");
    let mut fitting = Vec::new();
    for (from, name) in files {
        match missing(&from)? {
            None => fitting.push((from, name)),
            // Programs beside the module need QtWebEngine, which not everybody has.
            Some(what) if name.starts_with(LIVE) && name.extension().is_none() && !local.join(&name).exists() => {
                log::info!("{} is left out: {what}", name.display());
            }
            Some(what) => anyhow::bail!("the new version does not fit this system: {what}"),
        }
    }
    replace(&fitting, local, kept)
}

/// The library, or the version of one, that a program or a library lacks here.
fn missing(file: &Path) -> Result<Option<String>> {
    if !std::fs::read(file)?.starts_with(b"\x7fELF") {
        return Ok(None);
    }
    let out = Command::new("ldd").arg(file).output().context("ldd could not be started")?;
    let all = [out.stdout, out.stderr].concat();
    Ok(String::from_utf8_lossy(&all).lines().find(|l| l.contains("not found")).map(|l| l.trim().to_owned()))
}

/// Put each file in its place under `local`, all of them or none.
fn replace(files: &[(PathBuf, PathBuf)], local: &Path, kept: &Path) -> Result<()> {
    let _ = std::fs::remove_dir_all(kept);
    for (_, name) in files {
        let old = local.join(name);
        if old.exists() {
            put(&old, &kept.join(name)).context("the version before could not be kept")?;
        }
    }
    let done = files.iter().try_for_each(|(from, name)| put(from, &local.join(name)));
    if done.is_err() {
        for (_, name) in files {
            let old = kept.join(name);
            let back = if old.exists() { put(&old, &local.join(name)) } else { std::fs::remove_file(local.join(name)).map_err(Into::into) };
            if let Err(e) = back {
                log::warn!("{} did not come back: {e:#}", name.display());
            }
        }
    }
    done
}

/// A new file in the place of the old one, not over it: that one may be running.
fn put(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to.parent().context("bad path")?)?;
    let mut part = to.as_os_str().to_owned();
    part.push(".new");
    let part = PathBuf::from(part);
    std::fs::copy(from, &part).with_context(|| format!("writing {}", part.display()))?;
    std::fs::rename(&part, to).with_context(|| format!("replacing {}", to.display()))
}

/// The window of the new version. It ends this one and the tray.
fn start_new() -> Result<()> {
    let mut command = Command::new(crate::desktop::executable());
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = command
        .args(["gui", "--updated"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("the new version is installed; open WallKiln again")?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_copy_is_updated_its_own_way() {
        let home = Some(Path::new("/home/a"));
        let way = |program: &str, tools: bool, owned: bool| way_for(Path::new(program), home, |_| tools, || owned);
        assert_eq!(way("/usr/bin/wallkiln", true, true), Way::Apt);
        // From another package manager, or without a way to ask for the password.
        assert_eq!(way("/usr/bin/wallkiln", true, false), Way::Page);
        assert_eq!(way("/usr/bin/wallkiln", false, true), Way::Page);
        assert_eq!(way("/home/a/.local/bin/wallkiln", true, true), Way::Home);
        assert_eq!(way("/home/a/.local/bin/wallkiln", false, true), Way::Page);
        assert_eq!(way("/home/a/src/wallkiln/target/debug/wallkiln", true, true), Way::Page);
        assert_eq!(way_for(Path::new("/home/a/.local/bin/wallkiln"), None, |_| true, || true), Way::Page);
    }

    #[test]
    fn files_are_replaced_all_or_none() {
        let tmp = std::env::temp_dir().join(format!("wallkiln-replace-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (new, local, kept) = (tmp.join("new"), tmp.join("local"), tmp.join("kept"));
        for (file, text) in [("new/a", "a2"), ("new/b", "b2"), ("local/bin/a", "a1"), ("kept/old", "x")] {
            std::fs::create_dir_all(tmp.join(file).parent().unwrap()).unwrap();
            std::fs::write(tmp.join(file), text).unwrap();
        }
        let read = |p: PathBuf| std::fs::read_to_string(p).ok();
        let files = |b: &str| vec![(new.join("a"), PathBuf::from("bin/a")), (new.join(b), PathBuf::from("lib/b"))];
        // The second file cannot be read: the first one comes back.
        assert!(replace(&files("missing"), &local, &kept).is_err());
        assert_eq!((read(local.join("bin/a")), read(local.join("lib/b"))), (Some("a1".into()), None));

        replace(&files("b"), &local, &kept).unwrap();
        assert_eq!((read(local.join("bin/a")), read(local.join("lib/b"))), (Some("a2".into()), Some("b2".into())));
        assert_eq!((read(kept.join("bin/a")), kept.join("lib/b").exists(), kept.join("old").exists()), (Some("a1".into()), false, false));
        std::fs::remove_dir_all(&tmp).unwrap();
    }
}
