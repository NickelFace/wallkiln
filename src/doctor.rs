// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! doctor.rs — what WallKiln needs on this computer, and what is missing.
//! `setup.rs` installs the packages that the checks here name.

use std::process::{Command, Stdio};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Group {
    /// Without it WallKiln does not work.
    Required,
    /// A part of WallKiln is missing without it.
    Recommended,
    /// Only wallpapers that are programs for Windows need it.
    #[cfg(target_os = "linux")]
    Programs,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Required => "needed to work",
            Group::Recommended => "recommended",
            #[cfg(target_os = "linux")]
            Group::Programs => "for wallpapers that are Windows programs",
        }
    }
}

pub struct Check {
    pub ok: bool,
    pub what: &'static str,
    /// What to do when it is missing.
    pub hint: &'static str,
    pub group: Group,
    /// The packages that bring it, on Debian and Ubuntu; none when no package does.
    pub apt: &'static [&'static str],
    /// The same on Arch.
    pub pacman: &'static [&'static str],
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
pub fn checks() -> Vec<Check> {
    use Group::*;
    let qml = crate::plasma::system_qml_dirs();
    let module = |path: &str| qml.iter().any(|d| d.join(path).join("qmldir").is_file());
    let ffmpeg = on_path("ffmpeg");
    let x264 = ffmpeg && {
        let mut c = crate::desktop::tool("ffmpeg");
        c.args(["-hide_banner", "-encoders"]);
        output(c).is_some_and(|s| s.contains("libx264"))
    };
    let check = |ok, what, hint, group, apt, pacman| Check { ok, what, hint, group, apt, pacman };
    vec![
        check(
            crate::plasma::is_plasma(),
            "a KDE Plasma 6 session",
            "WallKiln shows wallpapers only in KDE Plasma 6; run this from a Plasma session.",
            Required,
            &[],
            &[],
        ),
        check(ffmpeg, "ffmpeg: renders scenes, imports GIFs", "Install ffmpeg (Kubuntu: ffmpeg).", Required, &["ffmpeg"], &["ffmpeg"]),
        check(
            // The ffmpeg of Debian, Ubuntu and Arch has it.
            x264,
            "ffmpeg with the libx264 encoder",
            "Scenes are encoded with libx264; install an ffmpeg built with it.",
            Required,
            &["ffmpeg"],
            &["ffmpeg"],
        ),
        check(
            on_path("qdbus6"),
            "qdbus6: tells Plasma which wallpaper to show",
            "Install qdbus6 (Kubuntu: qdbus-qt6).",
            Required,
            &["qdbus-qt6"],
            &["qt6-tools"],
        ),
        check(
            module("QtMultimedia"),
            "QtMultimedia QML module: plays videos and sounds",
            "Install it (Kubuntu: qml6-module-qtmultimedia).",
            Required,
            &["qml6-module-qtmultimedia"],
            &["qt6-multimedia"],
        ),
        check(
            module("org/kde/plasma/plasma5support"),
            "Plasma 5 support QML module: pauses on battery and on the lock screen",
            "Install it (Kubuntu: qml6-module-org-kde-plasma-plasma5support); without it the plugin does not load.",
            Required,
            &["qml6-module-org-kde-plasma-plasma5support"],
            &["plasma5support"],
        ),
        check(
            module("org/kde/taskmanager"),
            "KDE task manager QML module: pauses under full-screen windows",
            "Install plasma-workspace.",
            Required,
            &["plasma-workspace"],
            &["plasma-workspace"],
        ),
        check(
            module("QtWebEngine"),
            "QtWebEngine QML module: web wallpapers",
            "Install it (Kubuntu: qml6-module-qtwebengine) to show web wallpapers.",
            Recommended,
            &["qml6-module-qtwebengine"],
            &["qt6-webengine"],
        ),
        check(
            crate::plasma::live_module().is_some(),
            "org.wallkiln.live module: scenes that react to sound or the mouse, sound for web pages",
            "Such scenes play as videos. Build it with live/install.sh, or install the WallKiln package.",
            Recommended,
            &[],
            &[],
        ),
        check(on_path("curl"), "curl: downloads from Discover", "Install curl.", Recommended, &["curl"], &["curl"]),
        check(
            on_path("pactl"),
            "pactl: lists sound outputs",
            "Install pulseaudio-utils (works with PipeWire too).",
            Recommended,
            &["pulseaudio-utils"],
            &["libpulse"],
        ),
        check(
            on_path("parec"),
            "parec: hears what plays, for scenes and pages that react to sound",
            "Install pulseaudio-utils.",
            Recommended,
            &["pulseaudio-utils"],
            &["libpulse"],
        ),
        check(on_path("zip"), "zip: exports wallpapers", "Install zip.", Recommended, &["zip"], &["zip"]),
        check(on_path("unzip"), "unzip: imports ZIP archives", "Install unzip.", Recommended, &["unzip"], &["unzip"]),
        check(on_path("kdialog"), "kdialog: file dialogs of the window", "Install kdialog.", Recommended, &["kdialog"], &["kdialog"]),
        check(
            on_path("gio"),
            "gio: Remove sends library copies to the trash",
            "Install gio (Kubuntu: libglib2.0-bin).",
            Recommended,
            &["libglib2.0-bin"],
            &["glib2"],
        ),
        check(on_path("wine"), "wine: runs wallpapers that are Windows programs", "Install wine.", Programs, &["wine"], &["wine"]),
        check(
            on_path("Xvfb"),
            "Xvfb: the hidden screen such programs draw on",
            "Install xvfb.",
            Programs,
            &["xvfb"],
            &["xorg-server-xvfb"],
        ),
    ]
}

#[cfg(windows)]
pub fn checks() -> Vec<Check> {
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
            group: Group::Required,
            apt: &[],
            pacman: &[],
        },
        Check {
            ok: runs("ffmpeg"),
            what: "ffmpeg: renders scenes, imports GIFs",
            hint: "Put ffmpeg.exe next to wallkiln.exe or on PATH.",
            group: Group::Required,
            apt: &[],
            pacman: &[],
        },
        Check {
            ok: crate::win_web::available(),
            what: "Microsoft Edge WebView2 runtime: web wallpapers, clocks and sounds of scenes",
            hint: "Install the WebView2 runtime from Microsoft (Windows 11 has it; most Windows 10 do too).",
            group: Group::Recommended,
            apt: &[],
            pacman: &[],
        },
    ]
}

/// Print every check; `false` when something WallKiln needs is missing.
pub fn run() -> bool {
    println!("WallKiln {}", env!("WALLKILN_VERSION"));
    println!();
    let mut fine = true;
    let mut installable = false;
    for c in checks() {
        let mark = if c.ok {
            "✓"
        } else if c.group == Group::Required {
            "✗"
        } else {
            "–"
        };
        println!("  {mark}  {}", c.what);
        if !c.ok {
            println!("       {}", c.hint);
            fine &= c.group != Group::Required;
            installable |= !c.apt.is_empty();
        }
    }
    println!();
    println!("{}", if fine { "WallKiln has what it needs." } else { "Something WallKiln needs is missing (✗)." });
    if cfg!(target_os = "linux") && installable {
        println!("To install what is missing: wallkiln setup");
    }
    fine
}
