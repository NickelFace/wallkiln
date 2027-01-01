// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! saver.rs: the wallpapers over all windows while nobody uses the computer (Plasma on Wayland).
//!
//! The compositor says when nobody has touched anything for the time in the settings, and it waits while a
//! program keeps the screen on, as players do. Then `Saver.qml` opens in a process of its own, which ends by
//! itself at the first key, click or move of the mouse. On Windows the tray does all this (`win.rs`).

use crate::config::Config;
use anyhow::{Context, Result};
use std::process::Child;
use std::time::Duration;
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_registry::WlRegistry, wl_seat::WlSeat};
use wayland_client::{delegate_noop, Connection, Dispatch, QueueHandle};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notification_v1::{Event, ExtIdleNotificationV1};
use wayland_protocols::ext::idle_notify::v1::client::ext_idle_notifier_v1::ExtIdleNotifierV1;

#[derive(Default)]
struct Rest {
    idle: bool,
}

impl Dispatch<ExtIdleNotificationV1, ()> for Rest {
    fn event(rest: &mut Self, _: &ExtIdleNotificationV1, event: Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            Event::Idled => rest.idle = true,
            Event::Resumed => rest.idle = false,
            _ => {}
        }
    }
}

impl Dispatch<WlRegistry, GlobalListContents> for Rest {
    fn event(
        _: &mut Self,
        _: &WlRegistry,
        _: wayland_client::protocol::wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Rest: ignore WlSeat);
delegate_noop!(Rest: ExtIdleNotifierV1);

fn settings() -> Config {
    Config::load(&Config::system_path()).unwrap_or_default()
}

/// While the tray runs: show the wallpapers whenever the computer has rested long enough.
pub fn watch() {
    loop {
        let minutes = settings().screensaver_minutes;
        if minutes > 0 {
            if let Err(e) = watch_for(minutes) {
                log::warn!("the wallpapers cannot be the screensaver: {e:#}");
                std::thread::sleep(Duration::from_secs(300));
            }
        }
        std::thread::sleep(Duration::from_secs(5));
    }
}

/// Until the setting changes.
fn watch_for(minutes: u32) -> Result<()> {
    let wayland = Connection::connect_to_env().context("no Wayland session")?;
    let (globals, mut queue) = registry_queue_init::<Rest>(&wayland)?;
    let handle = queue.handle();
    let seat: WlSeat = globals.bind(&handle, 1..=1, ()).context("no mouse and keyboard")?;
    let notifier: ExtIdleNotifierV1 = globals.bind(&handle, 1..=1, ()).context("the compositor does not tell of idle times")?;
    let _notification = notifier.get_idle_notification(minutes.saturating_mul(60_000), &seat, &handle, ());
    let (mut rest, mut shown) = (Rest::default(), None::<Child>);
    let mut was = false;
    for second in 1u64.. {
        queue.roundtrip(&mut rest)?;
        if rest.idle && !was && may_show() {
            match crate::plasma::saver() {
                Ok(child) => shown = child,
                Err(e) => log::warn!("the wallpapers did not come to the front: {e:#}"),
            }
        }
        was = rest.idle;
        if let Some(child) = &mut shown {
            if !rest.idle {
                let _ = child.kill();
            }
            if !matches!(child.try_wait(), Ok(None)) {
                shown = None;
            }
        }
        if second.is_multiple_of(3) && settings().screensaver_minutes != minutes {
            break;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    if let Some(mut child) = shown {
        let _ = child.kill();
        let _ = child.wait();
    }
    Ok(())
}

/// Not while the wallpapers are paused, and not on battery when they pause there.
fn may_show() -> bool {
    let config = settings();
    let battery = config.playback.on_battery(config.pause_on_battery) >= crate::playback::Action::Pause;
    !config.paused && crate::programs::pausing().is_none() && !(battery && on_battery())
}

fn on_battery() -> bool {
    let supplies = std::fs::read_dir("/sys/class/power_supply").into_iter().flatten().flatten();
    let read = |p: std::path::PathBuf| std::fs::read_to_string(p).unwrap_or_default().trim().to_owned();
    let mains: Vec<bool> =
        supplies.filter(|s| read(s.path().join("type")) == "Mains").map(|s| read(s.path().join("online")) == "1").collect();
    !mains.is_empty() && !mains.contains(&true)
}
