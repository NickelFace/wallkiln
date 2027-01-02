// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! desktop.rs — menu entry (which makes pinning possible) and the tray icon.

#[cfg(target_os = "linux")]
use anyhow::Context;
use anyhow::Result;
#[cfg(target_os = "linux")]
use ksni::blocking::TrayMethods;
#[cfg(target_os = "linux")]
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

pub const APP_ID: &str = "wallkiln";
#[cfg(target_os = "linux")]
const ICON: &str = include_str!("../assets/wallkiln.svg");
/// The logo drawn at sizes for window and tray icons (made from the SVG).
pub const ICON_256: &[u8] = include_bytes!("../assets/png/wallkiln-256.png");
pub const ICON_32: &[u8] = include_bytes!("../assets/png/wallkiln-32.png");
pub const ICON_64: &[u8] = include_bytes!("../assets/png/wallkiln-64.png");

/// RGBA pixels, width and height of one of the PNG logos above.
pub fn icon_rgba(png: &[u8]) -> Option<(Vec<u8>, u32, u32)> {
    let image = image::load_from_memory_with_format(png, image::ImageFormat::Png).ok()?.to_rgba8();
    let (w, h) = image.dimensions();
    Some((image.into_raw(), w, h))
}

/// This program, also after it has been rebuilt while running.
pub fn executable() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("wallkiln"));
    let text = exe.to_string_lossy();
    match text.strip_suffix(" (deleted)") {
        Some(t) => PathBuf::from(t),
        None => exe,
    }
}

/// A helper program (ffmpeg, mpv) as a command that opens no console window.
/// On Windows a copy next to WallKiln comes first, then the one built into
/// WallKiln (if this build has them), then the one on PATH.
pub fn tool(name: &str) -> Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let beside = executable().with_file_name(format!("{name}.exe"));
        let program = if beside.is_file() { beside } else { crate::win::bundled(name).unwrap_or_else(|| PathBuf::from(name)) };
        let mut command = Command::new(program);
        command.creation_flags(CREATE_NO_WINDOW);
        command
    }
    #[cfg(not(windows))]
    Command::new(name)
}

#[cfg(target_os = "linux")]
/// A path as the `Exec=` key of a desktop entry wants it.
pub fn quoted(exe: &Path) -> String {
    let mut out = String::from("\"");
    for c in exe.to_string_lossy().chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                out.push_str("\\\\");
                out.push(c);
            }
            '%' => out.push_str("%%"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(target_os = "linux")]
fn write_if_changed(path: &Path, body: &str) -> Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == body) {
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    std::fs::write(path, body).with_context(|| format!("writing {}", path.display()))
}

/// Add WallKiln to the Start menu of the current user.
#[cfg(windows)]
pub fn install_launcher() -> Result<()> {
    crate::win::install_launcher()
}

/// Add WallKiln to the application menu of the current user.
#[cfg(target_os = "linux")]
pub fn install_launcher() -> Result<()> {
    let data = dirs::data_dir().context("no data directory")?;
    write_if_changed(&data.join("icons/hicolor/scalable/apps/wallkiln.svg"), ICON)?;
    let entry = format!(
        "[Desktop Entry]\nType=Application\nName=WallKiln\nComment=Live wallpapers\n\
         Exec={} gui\nIcon={APP_ID}\nStartupWMClass={APP_ID}\nCategories=Utility;\nTerminal=false\n",
        quoted(&executable())
    );
    write_if_changed(&data.join("applications/wallkiln.desktop"), &entry)
}

/// Set for a tray that the window started.
pub const TRAY_FROM_WINDOW: &str = "WALLKILN_TRAY_FROM_WINDOW";

/// Start the tray icon as its own process, so that it outlives the window.
pub fn spawn_tray() {
    let mut command = Command::new(executable());
    // Not stopped by Ctrl+C in the terminal the window was started from.
    #[cfg(target_os = "linux")]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let child = command
        .arg("tray")
        // Not at login: a version downloaded before is not installed under the window.
        .env(TRAY_FROM_WINDOW, "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
    match child {
        // Collect it when it ends, instead of leaving a zombie.
        Ok(mut c) => {
            std::thread::spawn(move || c.wait());
        }
        Err(e) => log::warn!("no tray icon: {e}"),
    }
}

pub(crate) fn open_window() {
    open_window_with(&["gui"]);
}

fn open_window_with(args: &[&str]) {
    match Command::new(executable()).args(args).spawn() {
        Ok(mut c) => {
            std::thread::spawn(move || c.wait());
        }
        Err(e) => log::warn!("cannot open the window: {e}"),
    }
}

/// Whether this tray is the first since the user logged in: started by the session, not by the window.
#[cfg(target_os = "linux")]
fn first_since_login() -> bool {
    // The folder lasts as long as the session.
    let first = std::env::var_os("XDG_RUNTIME_DIR").is_some_and(|runtime| {
        std::fs::OpenOptions::new().write(true).create_new(true).open(Path::new(&runtime).join("wallkiln-session")).is_ok()
    });
    first && std::env::var_os(TRAY_FROM_WINDOW).is_none()
}

#[cfg(target_os = "linux")]
struct Tray {
    menu: crate::traymenu::Menu,
}

/// A submenu to choose a playlist: for all screens (`None`) or for one.
#[cfg(target_os = "linux")]
fn lists_of(menu: &crate::traymenu::Menu, screen: Option<u32>, current: Option<&String>) -> Vec<ksni::MenuItem<Tray>> {
    use ksni::menu::CheckmarkItem;
    menu.lists
        .iter()
        .map(|name| {
            let (label, checked) = (crate::playlist::label(name).replace('_', "__"), current == Some(name));
            let name = name.clone();
            let activate = Box::new(move |_: &mut Tray| crate::traymenu::open_list(name.clone(), screen));
            CheckmarkItem { label, checked, activate, ..Default::default() }.into()
        })
        .collect()
}

#[cfg(target_os = "linux")]
impl ksni::Tray for Tray {
    fn id(&self) -> String {
        APP_ID.into()
    }

    fn title(&self) -> String {
        "WallKiln".into()
    }

    fn icon_name(&self) -> String {
        APP_ID.into()
    }

    // Shown when the themed icon is not installed (before the window first ran).
    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [ICON_32, ICON_64]
            .iter()
            .filter_map(|png| icon_rgba(png))
            .map(|(rgba, w, h)| ksni::Icon {
                width: w as i32,
                height: h as i32,
                // ARGB in network byte order.
                data: rgba.as_chunks::<4>().0.iter().flat_map(|&[r, g, b, a]| [a, r, g, b]).collect(),
            })
            .collect()
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        open_window();
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{CheckmarkItem, MenuItem, StandardItem, SubMenu};
        let mut items = vec![
            StandardItem { label: t!("Open WallKiln").into(), activate: Box::new(|_| open_window()), ..Default::default() }.into(),
            StandardItem {
                label: if crate::playlist::paused() { t!("Resume wallpapers") } else { t!("Pause wallpapers") }.into(),
                activate: Box::new(|_| {
                    if let Err(e) = crate::playlist::set_paused(None) {
                        log::warn!("the pause was not changed: {e:#}");
                    }
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: t!("Next wallpaper").into(),
                // Not in the menu's thread: a scene may take a while to render.
                activate: Box::new(|_| {
                    std::thread::spawn(|| {
                        if let Err(e) = crate::playlist::next(None) {
                            log::warn!("playlist: {e:#}");
                        }
                    });
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: t!("Quit tray icon").into(),
                // The wallpaper belongs to Plasma and stays.
                activate: Box::new(|_| {
                    crate::programs::stop();
                    crate::hush::stop();
                    crate::ease::stop();
                    crate::hotkeys::stop();
                    std::process::exit(0)
                }),
                ..Default::default()
            }
            .into(),
        ];
        let menu = &self.menu;
        let mut more: Vec<MenuItem<Self>> = Vec::new();
        if menu.lists.len() > 1 {
            let mut lists = lists_of(menu, None, menu.all.as_ref());
            if !menu.screens.is_empty() {
                lists.push(MenuItem::Separator);
                for (n, current) in &menu.screens {
                    let label = tf!("Display {n}", n = n + 1);
                    lists.push(SubMenu { label, submenu: lists_of(menu, Some(*n), Some(current)), ..Default::default() }.into());
                }
            }
            more.push(SubMenu { label: t!("Playlists").into(), submenu: lists, ..Default::default() }.into());
        }
        if !menu.recent.is_empty() {
            let recent = menu.recent.iter().map(|(path, title)| {
                let path = path.clone();
                let activate = Box::new(move |_: &mut Self| crate::traymenu::apply(&path));
                StandardItem { label: title.replace('_', "__"), activate, ..Default::default() }.into()
            });
            more.push(SubMenu { label: t!("Recent wallpapers").into(), submenu: recent.collect(), ..Default::default() }.into());
        }
        more.push(
            CheckmarkItem {
                label: t!("Wallpaper sound").into(),
                checked: menu.sound,
                activate: Box::new(|_| crate::traymenu::switch_sound()),
                ..Default::default()
            }
            .into(),
        );
        // Before the line above Quit.
        let at = items.len() - 2;
        items.splice(at..at, more);
        if let Some(program) = crate::programs::pausing() {
            // Why they stand still, although nobody paused them here.
            let label = tf!("Paused while {program} runs", program = program);
            items.insert(1, StandardItem { label, enabled: false, ..Default::default() }.into());
        }
        items
    }
}

/// Show the tray icon and the wallpapers until the user quits.
#[cfg(windows)]
pub fn run_tray() -> Result<()> {
    crate::gui::take_over("wallkiln-tray.sock");
    // At login a newer version downloaded before goes in first, as in Claude.
    if std::env::var_os(TRAY_FROM_WINDOW).is_none() && crate::gui::looks_for_updates() && crate::update::install_ready_at_start() {
        return Ok(());
    }
    if let Err(e) = install_launcher() {
        log::warn!("no Start menu shortcut: {e:#}");
    }
    let login = std::env::var_os(TRAY_FROM_WINDOW).is_none();
    std::thread::spawn(move || crate::playlist::watch(login));
    std::thread::spawn(|| crate::programs::watch(|| {}));
    std::thread::spawn(crate::hush::watch);
    std::thread::spawn(crate::ease::watch);
    crate::win::run_host()
}

/// Show the tray icon until the user quits it or a newer one takes over.
#[cfg(target_os = "linux")]
pub fn run_tray() -> Result<()> {
    crate::gui::take_over("wallkiln-tray.sock");
    install_launcher()?;
    // At login the panel may not be ready yet; wait for it.
    let login = first_since_login();
    let tray = Tray { menu: crate::traymenu::read(&[]) };
    let tray = tray.assume_sni_available(true).spawn().context("creating the tray icon")?;
    let shown = tray.clone();
    std::thread::spawn(move || refresh(shown));
    std::thread::spawn(watch_for_updates);
    std::thread::spawn(crate::saver::watch);
    std::thread::spawn(crate::desktop_look::watch);
    std::thread::spawn(crate::hush::watch);
    std::thread::spawn(crate::ease::watch);
    std::thread::spawn(crate::hotkeys::watch);
    std::thread::spawn(move || crate::playlist::watch(login));
    // The menu says which program the wallpapers are paused for.
    crate::programs::watch(move || {
        tray.update(|_| {});
    });
    Ok(())
}

/// Keep the menu as the settings are: they change in the window and on the command line too.
#[cfg(target_os = "linux")]
fn refresh(tray: ksni::blocking::Handle<Tray>) {
    let mut screens = Vec::new();
    let mut last = crate::traymenu::Menu::default();
    for round in 0u32.. {
        // The desktop is asked for its screens less often.
        if round % 20 == 0 {
            screens = crate::traymenu::screens();
        }
        let menu = crate::traymenu::read(&screens);
        if menu != last {
            last = menu.clone();
            if tray.update(|t| t.menu = menu).is_none() {
                return;
            }
        }
        std::thread::sleep(std::time::Duration::from_secs(3));
    }
}

/// While the tray runs: look for a newer WallKiln a minute after it starts and
/// then once an hour, and tell of each version once. *Settings → Look for
/// updates* turns this off.
#[cfg(target_os = "linux")]
fn watch_for_updates() {
    use std::time::Duration;
    // Not among everything that starts at login.
    std::thread::sleep(Duration::from_secs(60));
    loop {
        if crate::gui::looks_for_updates() {
            match crate::update::newer() {
                Ok(Some(release)) => {
                    if let Err(e) = tell_once(&release.version) {
                        log::warn!("no notification of WallKiln {}: {e:#}", release.version);
                    }
                }
                Ok(None) => {}
                Err(e) => log::info!("no news of a newer version: {e:#}"),
            }
        }
        std::thread::sleep(Duration::from_secs(60 * 60));
    }
}

/// A notification that `version` is out, unless one was shown for it before.
#[cfg(target_os = "linux")]
fn tell_once(version: &str) -> Result<()> {
    let told = crate::catalogue::cache()?.join("told-of-version.txt");
    if std::fs::read_to_string(&told).is_ok_and(|v| v.trim() == version) {
        return Ok(());
    }
    notify(version)?;
    std::fs::create_dir_all(told.parent().context("bad path")?)?;
    Ok(std::fs::write(&told, version)?)
}

/// Show the notification; a click on it opens the window, which asks whether to install it.
#[cfg(target_os = "linux")]
fn notify(version: &str) -> Result<()> {
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    const SERVICE: &str = "org.freedesktop.Notifications";
    let bus = zbus::blocking::Connection::session()?;
    let service = zbus::blocking::Proxy::new(&bus, SERVICE, "/org/freedesktop/Notifications", SERVICE)?;
    // Listening first, so that no click is missed.
    let clicks = service.receive_signal("ActionInvoked")?;
    let actions = ["default", t!("Update")];
    let hints = HashMap::from([("desktop-entry", Value::from(APP_ID))]);
    let title = tf!("WallKiln {version} is out", version = version);
    let text = t!("Click to install it.");
    let id: u32 = service.call("Notify", &("WallKiln", 0u32, APP_ID, title.as_str(), text, &actions[..], hints, -1i32))?;
    // It stays in the list of notifications, where it can be clicked much later.
    std::thread::spawn(move || {
        for click in clicks {
            if click.body().deserialize::<(u32, String)>().is_ok_and(|(clicked, _)| clicked == id) {
                open_window_with(&["gui", "--update"]);
            }
        }
    });
    Ok(())
}

/// A notification about the wallpapers; a click on it opens the settings of playback.
#[cfg(target_os = "linux")]
pub fn say(title: &str, text: &str) -> Result<()> {
    use std::collections::HashMap;
    use zbus::zvariant::Value;
    const SERVICE: &str = "org.freedesktop.Notifications";
    let bus = zbus::blocking::Connection::session()?;
    let service = zbus::blocking::Proxy::new(&bus, SERVICE, "/org/freedesktop/Notifications", SERVICE)?;
    let clicks = service.receive_signal("ActionInvoked")?;
    let actions = ["default", t!("Settings"), "settings", t!("Settings")];
    let hints = HashMap::from([("desktop-entry", Value::from(APP_ID))]);
    let id: u32 = service.call("Notify", &("WallKiln", 0u32, APP_ID, title, text, &actions[..], hints, -1i32))?;
    std::thread::spawn(move || {
        for click in clicks {
            if click.body().deserialize::<(u32, String)>().is_ok_and(|(clicked, _)| clicked == id) {
                open_window_with(&["gui", "--playback"]);
            }
        }
    });
    Ok(())
}

#[cfg(windows)]
pub fn say(title: &str, text: &str) -> Result<()> {
    crate::win::say(title, text, || open_window_with(&["gui", "--playback"]))
}
