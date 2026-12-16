// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Puts the commit WallKiln was built from into `--version`.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn main() {
    let mut version = env!("CARGO_PKG_VERSION").to_owned();
    // A package build may pass the commit itself (no .git in a source tarball).
    let hash = std::env::var("WALLKILN_COMMIT").ok().filter(|h| !h.is_empty()).or_else(|| git(&["rev-parse", "--short=9", "HEAD"]));
    if let Some(hash) = hash {
        let dirty = git(&["status", "--porcelain", "--untracked-files=no"]).is_some_and(|s| !s.is_empty());
        version.push_str(&format!(" ({hash}{})", if dirty { ", modified" } else { "" }));
    }
    println!("cargo:rustc-env=WALLKILN_VERSION={version}");
    println!("cargo:rerun-if-env-changed=WALLKILN_COMMIT");
    windows_icon();
    for path in [".git/HEAD", ".git/logs/HEAD", ".git/index"] {
        println!("cargo:rerun-if-changed={path}");
    }
}

/// Give wallkiln.exe the logo as its icon (Explorer, taskbar), built with
/// MinGW's windres; without it the exe simply has no icon.
fn windows_icon() {
    println!("cargo:rerun-if-changed=assets/wallkiln.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let icon = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/wallkiln.ico");
    let rc = out.join("wallkiln.rc");
    let obj = out.join("wallkiln-icon.o");
    let _ = std::fs::write(&rc, format!("1 ICON \"{}\"\n", icon.display().to_string().replace('\\', "/")));
    let windres = if cfg!(windows) { "windres" } else { "x86_64-w64-mingw32-windres" };
    match Command::new(windres).arg(&rc).arg("-O").arg("coff").arg("-o").arg(&obj).status() {
        Ok(s) if s.success() => println!("cargo:rustc-link-arg-bins={}", obj.display()),
        _ => println!("cargo:warning=windres failed: wallkiln.exe gets no icon"),
    }
}
