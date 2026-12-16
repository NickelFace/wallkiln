// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! plasma.rs — video wallpapers through our own Plasma wallpaper plugin.
//!
//! A layer-shell surface covers the desktop icons. A Plasma wallpaper plugin
//! is drawn underneath them, and Plasma keeps it running after we exit.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

const PLUGIN: &str = "org.wallkiln.video";

const FILES: [(&str, &str); 11] = [
    ("contents/ui/LiveView.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/LiveView.qml")),
    ("contents/ui/SoundDevice.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/SoundDevice.qml")),
    ("contents/ui/SoundPlayer.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/SoundPlayer.qml")),
    ("contents/ui/CrashGuard.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/CrashGuard.qml")),
    ("contents/ui/WebView.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WebView.qml")),
    ("contents/ui/ClockOverlay.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/ClockOverlay.qml")),
    ("contents/ui/WindowWatcher.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/WindowWatcher.qml")),
    ("metadata.json", include_str!("../plasma/org.wallkiln.video/metadata.json")),
    ("contents/config/main.xml", include_str!("../plasma/org.wallkiln.video/contents/config/main.xml")),
    ("contents/ui/main.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/main.qml")),
    ("contents/ui/VideoView.qml", include_str!("../plasma/org.wallkiln.video/contents/ui/VideoView.qml")),
];

/// Copy the plugin into the user's data directory (also updates it).
fn install() -> Result<()> {
    let root = dirs::data_dir()
        .context("no data directory")?
        .join("plasma/wallpapers")
        .join(PLUGIN);
    for (name, body) in FILES {
        let path = root.join(name);
        std::fs::create_dir_all(path.parent().context("bad path")?)?;
        std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))?;
    }
    Ok(())
}

/// `file://` URL with every unusual byte percent-encoded.
pub(crate) fn file_url(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let mut url = String::from("file://");
    for &b in path.as_os_str().as_bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    url
}

/// Which Plasma screen to change; unset means all of them.
static SCREEN: OnceLock<u32> = OnceLock::new();

pub fn set_target_screen(screen: u32) {
    let _ = SCREEN.set(screen);
}

pub fn is_plasma() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_default().contains("KDE")
}

fn evaluate(script: &str) -> Result<String> {
    let out = Command::new("qdbus6")
        .args(["org.kde.plasmashell", "/PlasmaShell", "org.kde.PlasmaShell.evaluateScript", script])
        .output()
        .context("running qdbus6")?;
    anyhow::ensure!(
        out.status.success(),
        "Plasma refused the request: {}",
        String::from_utf8_lossy(&out.stderr).trim()
    );
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The script that switches desktops to `plugin` and gives it one file.
/// The plugin is always set: writing only the file would leave a video
/// playing over a newly chosen picture. The URL is percent-encoded, so it
/// cannot break out of the string.
fn wallpaper_script(plugin: &str, key: &str, url: &str, screen: Option<u32>) -> String {
    let wanted = match screen {
        Some(n) => format!("d.screen == {n}"),
        None => "d.screen >= 0".into(),
    };
    format!(
        "for (const d of desktops()) {{ if (!({wanted})) continue; \
           d.wallpaperPlugin = '{plugin}'; \
           d.currentConfigGroup = ['Wallpaper', '{plugin}', 'General']; \
           d.writeConfig('{key}', '{url}'); }}"
    )
}

fn set_wallpaper(plugin: &str, key: &str, file: &Path) -> Result<()> {
    evaluate(&wallpaper_script(plugin, key, &file_url(file), SCREEN.get().copied()))?;
    Ok(())
}

/// Show a still picture.
pub fn apply_image(image: &Path) -> Result<()> {
    set_wallpaper("org.kde.image", "Image", image)
}

/// Volume of every sound the plugin plays and the output to play it on.
fn sound_settings() -> (&'static str, String) {
    let cfg = crate::config::Config::load(&crate::config::Config::system_path()).unwrap_or_default();
    (if cfg.sound { "1" } else { "0" }, output_description(&cfg.sound_output))
}

/// The plugin finds an output by its description: Qt hands QML the name in
/// a form it cannot read. Empty (the default output) when it is not there.
fn output_description(name: &str) -> String {
    if name.is_empty() {
        return String::new();
    }
    sound_outputs().into_iter().find(|(n, _)| n == name).map(|(_, d)| d).unwrap_or_default()
}

/// Outputs to play sound on, as PipeWire name and description.
pub fn sound_outputs() -> Vec<(String, String)> {
    let Ok(out) = Command::new("pactl").args(["-f", "json", "list", "sinks"]).output() else { return Vec::new() };
    let sinks: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
    sinks
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let name = s["name"].as_str()?.to_owned();
            let description = s["description"].as_str().unwrap_or(&name).to_owned();
            Some((name, description))
        })
        .collect()
}

/// Where the org.wallkiln.live QML module is put (`live/install.sh`).
pub fn live_module_root() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join(".local/lib/qt6/qml"))
}

/// Whether scenes can be drawn live in Plasma: the QML module is installed.
pub fn live_ready() -> bool {
    is_plasma() && live_module_root().is_some_and(|r| r.join("org/wallkiln/live/qmldir").is_file())
}

/// Let plasmashell find the org.wallkiln.live module. `true` when Plasma
/// must restart for it.
pub fn use_live_module() -> Result<bool> {
    let root = live_module_root().context("no home directory")?;
    let path = dirs::config_dir()
        .context("no config directory")?
        .join("systemd/user/plasma-plasmashell.service.d/wallkiln-live.conf");
    let setting = format!("QML_IMPORT_PATH={}", root.display());
    let body = format!(
        "# Written by WallKiln: Plasma finds the module that shows scenes reacting to\n\
         # sound here. Delete this file to undo.\n\
         [Service]\nEnvironment={setting}\n"
    );
    if std::fs::read_to_string(&path).ok().as_deref() != Some(body.as_str()) {
        std::fs::create_dir_all(path.parent().context("bad path")?)?;
        std::fs::write(&path, &body).with_context(|| format!("writing {}", path.display()))?;
        let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
    }
    let running = Command::new("pgrep").args(["-x", "plasmashell"]).output().ok().and_then(|o| {
        let pid = String::from_utf8_lossy(&o.stdout).lines().next()?.trim().to_owned();
        std::fs::read(format!("/proc/{pid}/environ")).ok()
    });
    Ok(!running.is_some_and(|env| env.split(|&b| b == 0).any(|v| v == setting.as_bytes())))
}

/// Play a video, with the sounds of its scene (`sound::tracks`). With `live`
/// (a scene folder) the plugin draws that scene live instead, keeping the
/// video for when it cannot. Returns `false` when this is not a Plasma session.
pub fn apply_video(video: &Path, overlay: Option<&str>, sound: Option<&str>, live: Option<&Path>) -> Result<bool> {
    if !is_plasma() {
        return Ok(false);
    }
    let video = video.canonicalize().with_context(|| format!("no video at {}", video.display()))?;
    install()?;
    let (volume, output) = sound_settings();
    let live_scene = live.map(|f| f.canonicalize()).transpose()?.map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let program = if live.is_some() { std::env::current_exe()?.to_string_lossy().into_owned() } else { String::new() };
    // Every key is written, so nothing of the previous wallpaper stays on top.
    show(&[
        ("VideoUrl", &file_url(&video)),
        ("LiveScene", &live_scene),
        ("LiveProgram", &program),
        ("Overlay", overlay.unwrap_or("")),
        ("Sound", sound.unwrap_or("")),
        ("Volume", volume),
        ("SoundOutput", &output),
        ("WebUrl", ""),
    ])?;
    Ok(true)
}

/// Show a web page with the user properties of its project.
pub fn apply_web(page: &Path, properties: &str) -> Result<bool> {
    if !is_plasma() {
        return Ok(false);
    }
    let page = page.canonicalize().with_context(|| format!("no page at {}", page.display()))?;
    install()?;
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_millis()
        .to_string();
    show(&[
        ("VideoUrl", ""),
        ("LiveScene", ""),
        ("Overlay", ""),
        ("Sound", ""),
        ("WebProperties", properties),
        ("WebStamp", &stamp),
        ("WebUrl", &file_url(&page)),
    ])?;
    Ok(true)
}

/// Qt plays sound in Plasma through PipeWire directly: it offers only sound
/// cards (no Bluetooth) and ties the stream to one of them, so the sound
/// applet cannot move it. Its PulseAudio backend has neither problem. This
/// sets it for plasmashell alone; `true` when Plasma must restart for it.
pub fn use_pulse_backend() -> Result<bool> {
    let path = dirs::config_dir()
        .context("no config directory")?
        .join("systemd/user/plasma-plasmashell.service.d/wallkiln-audio.conf");
    let body = "# Written by WallKiln: Qt plays wallpaper sound through PulseAudio, so every\n\
                # output (Bluetooth too) can be chosen. Delete this file to undo.\n\
                [Service]\nEnvironment=QT_AUDIO_BACKEND=pulseaudio\n";
    if std::fs::read_to_string(&path).is_ok_and(|b| b == body) {
        return Ok(false);
    }
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    std::fs::write(&path, body).with_context(|| format!("writing {}", path.display()))?;
    let _ = Command::new("systemctl").args(["--user", "daemon-reload"]).status();
    // Already running that way (set by hand before): nothing to restart.
    let running = Command::new("pgrep").args(["-x", "plasmashell"]).output().ok().and_then(|o| {
        let pid = String::from_utf8_lossy(&o.stdout).lines().next()?.trim().to_owned();
        std::fs::read(format!("/proc/{pid}/environ")).ok()
    });
    Ok(!running.is_some_and(|env| env.split(|&b| b == 0).any(|v| v == b"QT_AUDIO_BACKEND=pulseaudio")))
}

/// Turn sound on or off and choose its output on every desktop that shows
/// our plugin, at once.
pub fn set_sound(on: bool, output: &str) -> Result<()> {
    if !is_plasma() {
        return Ok(());
    }
    let volume = if on { "1" } else { "0" };
    // A JSON string is also a safe JavaScript string literal.
    let output = serde_json::to_string(&output_description(output))?;
    evaluate(&format!(
        "for (const d of desktops()) {{ if (d.wallpaperPlugin != '{PLUGIN}') continue; \
           d.currentConfigGroup = ['Wallpaper', '{PLUGIN}', 'General']; \
           d.writeConfig('SoundOutput', {output}); \
           d.writeConfig('Volume', '{volume}'); }}"
    ))?;
    Ok(())
}

/// Switch to our plugin and write its settings.
fn show(values: &[(&str, &str)]) -> Result<()> {
    let (first, rest) = values.split_first().context("nothing to show")?;
    let screen = SCREEN.get().copied();
    let mut script = wallpaper_script(PLUGIN, first.0, "", screen);
    script.truncate(script.len() - " }".len());
    for (key, value) in std::iter::once(first).chain(rest) {
        // A JSON string is also a safe JavaScript string literal.
        let value = serde_json::to_string(value)?;
        script.push_str(&format!(" d.writeConfig('{key}', {value});"));
    }
    script.push_str(" }");
    evaluate(&script)?;
    Ok(())
}

/// One monitor as Plasma numbers it.
#[derive(Debug, Clone)]
pub struct Screen {
    pub index: u32,
    pub label: String,
}

fn parse_screens(output: &str) -> Vec<Screen> {
    let mut screens: Vec<Screen> = output
        .lines()
        .filter_map(|line| {
            let v: Vec<i64> = line.split_whitespace().filter_map(|n| n.parse().ok()).collect();
            let [index, x, y, w, h] = v[..] else { return None };
            Some(Screen {
                index: u32::try_from(index).ok()?,
                label: format!("Screen {} ({w}x{h} at {x},{y})", index + 1),
            })
        })
        .collect();
    screens.sort_by_key(|s| s.index);
    screens.dedup_by_key(|s| s.index);
    screens
}

/// Monitors of the running Plasma session (read-only query).
pub fn screens() -> Vec<Screen> {
    if !is_plasma() {
        return Vec::new();
    }
    let script = "for (const d of desktops()) { if (d.screen < 0) continue; \
        const g = screenGeometry(d.screen); \
        print(d.screen + ' ' + g.x + ' ' + g.y + ' ' + g.width + ' ' + g.height + '\\n'); }";
    evaluate(script).map(|o| parse_screens(&o)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_sets_plugin_and_screen() {
        let s = wallpaper_script("org.kde.image", "Image", "file:///a.png", Some(1));
        assert!(s.contains("d.wallpaperPlugin = 'org.kde.image'"));
        assert!(s.contains("d.screen == 1"));
    }

    #[test]
    fn screens_are_sorted_and_unique() {
        let s = parse_screens("1 1920 0 1920 1080\n0 0 0 1920 1080\n0 0 0 1920 1080\n");
        assert_eq!(s.iter().map(|s| s.index).collect::<Vec<_>>(), [0, 1]);
    }

    #[test]
    fn url_escapes_quotes_and_spaces() {
        assert_eq!(file_url(Path::new("/a b/it's#1.mp4")), "file:///a%20b/it%27s%231.mp4");
    }
}
