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
    webview2_loader();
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

/// Web wallpapers on Windows use WebView2, whose loader the MinGW build would
/// import directly: wallkiln.exe would not even start without
/// WebView2Loader.dll beside it. So win_web.rs looks its functions up by name in
/// a copy of the loader that comes with webview2-com-sys: it goes inside the exe
/// and is unpacked before the first page. Should anything else call the loader,
/// the import is delay-loaded where dlltool can do that.
fn webview2_loader() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let out = std::path::PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let dll = out.join("WebView2Loader.dll");
    match find_loader() {
        Some(found) => {
            let _ = std::fs::copy(found, &dll);
        }
        None => {
            println!("cargo:warning=WebView2Loader.dll not found: web wallpapers will not open");
            let _ = std::fs::write(&dll, b"");
        }
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("gnu") {
        return;
    }
    let def = out.join("WebView2Loader.def");
    let names = [
        "CompareBrowserVersions",
        "CreateCoreWebView2Environment",
        "CreateCoreWebView2EnvironmentWithOptions",
        "GetAvailableCoreWebView2BrowserVersionString",
        "GetAvailableCoreWebView2BrowserVersionStringWithOptions",
    ];
    let _ = std::fs::write(&def, format!("LIBRARY WebView2Loader.dll\nEXPORTS\n{}\n", names.join("\n")));
    // `-lWebView2Loader.dll` finds this before the crate's import library.
    let lib = out.join("libWebView2Loader.dll.a");
    let dlltool = if cfg!(windows) { "dlltool" } else { "x86_64-w64-mingw32-dlltool" };
    let made = Command::new(dlltool)
        .args(["--input-def"])
        .arg(&def)
        .args(["--dllname", "WebView2Loader.dll", "--output-delaylib"])
        .arg(&lib)
        .status();
    match made {
        Ok(s) if s.success() => {
            println!("cargo:rustc-link-search=native={}", out.display());
            println!("cargo:rustc-link-lib=delayimp");
        }
        // LLVM's dlltool cannot do it, and nothing here needs it.
        _ => {}
    }
}

/// The x64 loader in the downloaded webview2-com-sys sources.
fn find_loader() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("CARGO_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| std::path::Path::new(&h).join(".cargo")))?;
    let mut found: Vec<std::path::PathBuf> = std::fs::read_dir(home.join("registry/src"))
        .ok()?
        .flatten()
        .flat_map(|index| std::fs::read_dir(index.path()).into_iter().flatten().flatten())
        .filter(|c| c.file_name().to_string_lossy().starts_with("webview2-com-sys-"))
        .map(|c| c.path().join("x64/WebView2Loader.dll"))
        .filter(|p| p.is_file())
        .collect();
    found.sort();
    found.pop()
}
