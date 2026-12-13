// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! desktop.rs — menu entry (which makes pinning possible) and the tray icon.

use anyhow::{Context, Result};
use ksni::blocking::TrayMethods;
use std::path::{Path, PathBuf};
use std::process::Command;

pub const APP_ID: &str = "wallkiln";
const ICON: &str = include_str!("../assets/wallkiln.svg");

/// This program, also after it has been rebuilt while running.
pub fn executable() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("wallkiln"));
    let text = exe.to_string_lossy();
    match text.strip_suffix(" (deleted)") {
        Some(t) => PathBuf::from(t),
        None => exe,
    }
}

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

fn write_if_changed(path: &Path, body: &str) -> Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|old| old == body) {
        return Ok(());
    }
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    std::fs::write(path, body).with_context(|| format!("writing {}", path.display()))
}

/// Add WallKiln to the application menu of the current user.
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

/// Start the tray icon as its own process, so that it outlives the window.
pub fn spawn_tray() {
    use std::os::unix::process::CommandExt;
    let child = Command::new(executable())
        .arg("tray")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        // Not stopped by Ctrl+C in the terminal the window was started from.
        .process_group(0)
        .spawn();
    match child {
        // Collect it when it ends, instead of leaving a zombie.
        Ok(mut c) => {
            std::thread::spawn(move || c.wait());
        }
        Err(e) => log::warn!("no tray icon: {e}"),
    }
}

fn open_window() {
    match Command::new(executable()).arg("gui").spawn() {
        Ok(mut c) => {
            std::thread::spawn(move || c.wait());
        }
        Err(e) => log::warn!("cannot open the window: {e}"),
    }
}

struct Tray;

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

    fn activate(&mut self, _x: i32, _y: i32) {
        open_window();
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::{MenuItem, StandardItem};
        vec![
            StandardItem {
                label: "Open WallKiln".into(),
                activate: Box::new(|_| open_window()),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Quit tray icon".into(),
                // The wallpaper belongs to Plasma and stays.
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Show the tray icon until the user quits it or a newer one takes over.
pub fn run_tray() -> Result<()> {
    crate::gui::take_over("wallkiln-tray.sock");
    install_launcher()?;
    // At login the panel may not be ready yet; wait for it.
    let _handle = Tray.assume_sni_available(true).spawn().context("creating the tray icon")?;
    loop {
        std::thread::park();
    }
}
