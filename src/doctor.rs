// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! doctor.rs — what WallKiln needs on this computer, and what is missing.

use std::process::{Command, Stdio};

struct Check {
    ok: bool,
    what: &'static str,
    /// What to do when it is missing.
    hint: &'static str,
    /// Without it WallKiln does not work; otherwise only a part is missing.
    required: bool,
}

/// What `command` printed, when it ran and succeeded.
fn output(mut command: Command) -> Option<String> {
    let out = command.stdin(Stdio::null()).stderr(Stdio::null()).output().ok().filter(|o| o.status.success())?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(target_os = "linux")]
pub fn on_path(name: &str) -> bool {
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(name).is_file()))
}

#[cfg(target_os = "linux")]
fn checks() -> Vec<Check> {
    let qml = crate::plasma::system_qml_dirs();
    let module = |path: &str| qml.iter().any(|d| d.join(path).join("qmldir").is_file());
    let ffmpeg = on_path("ffmpeg");
    let x264 = ffmpeg && {
        let mut c = crate::desktop::tool("ffmpeg");
        c.args(["-hide_banner", "-encoders"]);
        output(c).is_some_and(|s| s.contains("libx264"))
    };
    let tool = |name, what, hint, required| Check { ok: on_path(name), what, hint, required };
    vec![
        Check {
            ok: crate::plasma::is_plasma(),
            what: "a KDE Plasma 6 session",
            hint: "WallKiln shows wallpapers only in KDE Plasma 6; run this from a Plasma session.",
            required: true,
        },
        tool("ffmpeg", "ffmpeg: renders scenes, imports GIFs", "Install ffmpeg (Kubuntu: ffmpeg).", true),
        Check {
            ok: x264,
            what: "ffmpeg with the libx264 encoder",
            hint: "Scenes are encoded with libx264; install an ffmpeg built with it.",
            required: true,
        },
        tool("qdbus6", "qdbus6: tells Plasma which wallpaper to show", "Install qdbus6 (Kubuntu: qdbus-qt6).", true),
        Check {
            ok: module("QtMultimedia"),
            what: "QtMultimedia QML module: plays videos and sounds",
            hint: "Install it (Kubuntu: qml6-module-qtmultimedia).",
            required: true,
        },
        Check {
            ok: module("org/kde/plasma/plasma5support"),
            what: "Plasma 5 support QML module: pauses on battery and on the lock screen",
            hint: "Install it (Kubuntu: qml6-module-org-kde-plasma-plasma5support); without it the plugin does not load.",
            required: true,
        },
        Check {
            ok: module("org/kde/taskmanager"),
            what: "KDE task manager QML module: pauses under full-screen windows",
            hint: "Install plasma-workspace.",
            required: true,
        },
        Check {
            ok: module("QtWebEngine"),
            what: "QtWebEngine QML module: web wallpapers",
            hint: "Install it (Kubuntu: qml6-module-qtwebengine) to show web wallpapers.",
            required: false,
        },
        Check {
            ok: crate::plasma::live_module().is_some(),
            what: "org.wallkiln.live module: scenes that react to sound or the mouse, sound for web pages",
            hint: "Such scenes play as videos. Build it with live/install.sh, or install the WallKiln package.",
            required: false,
        },
        tool("pactl", "pactl: lists sound outputs", "Install pulseaudio-utils (works with PipeWire too).", false),
        tool("parec", "parec: hears what plays, for scenes and pages that react to sound", "Install pulseaudio-utils.", false),
        tool("zip", "zip: exports wallpapers", "Install zip.", false),
        tool("unzip", "unzip: imports ZIP archives", "Install unzip.", false),
        tool("kdialog", "kdialog: file dialogs of the window", "Install kdialog.", false),
        tool("gio", "gio: Remove sends library copies to the trash", "Install gio (Kubuntu: libglib2.0-bin).", false),
    ]
}

#[cfg(windows)]
fn checks() -> Vec<Check> {
    let runs = |name: &str| {
        let mut c = crate::desktop::tool(name);
        c.arg("-version");
        output(c).is_some()
    };
    let mut mpv = crate::desktop::tool("mpv");
    mpv.arg("--version");
    vec![
        Check {
            ok: output(mpv).is_some(),
            what: "mpv: plays the wallpapers",
            hint: "Put mpv.exe next to wallkiln.exe or on PATH.",
            required: true,
        },
        Check {
            ok: runs("ffmpeg"),
            what: "ffmpeg: renders scenes, imports GIFs",
            hint: "Put ffmpeg.exe next to wallkiln.exe or on PATH.",
            required: true,
        },
        Check {
            ok: crate::win_web::available(),
            what: "Microsoft Edge WebView2 runtime: web wallpapers, clocks and sounds of scenes",
            hint: "Install the WebView2 runtime from Microsoft (Windows 11 has it; most Windows 10 do too).",
            required: false,
        },
    ]
}

/// Print every check; `false` when something WallKiln needs is missing.
pub fn run() -> bool {
    println!("WallKiln {}", env!("WALLKILN_VERSION"));
    println!();
    let mut fine = true;
    for c in checks() {
        let mark = if c.ok {
            "✓"
        } else if c.required {
            "✗"
        } else {
            "–"
        };
        println!("  {mark}  {}", c.what);
        if !c.ok {
            println!("       {}", c.hint);
            fine &= !c.required;
        }
    }
    println!();
    println!("{}", if fine { "WallKiln has what it needs." } else { "Something WallKiln needs is missing (✗)." });
    fine
}
