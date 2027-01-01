// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! hush.rs — silence the wallpapers while another program is heard (`[playback] mute_for_audio`). The tray
//! looks once a second. On Linux it asks `pactl` (PulseAudio or PipeWire) for the streams that play, on
//! Windows the audio sessions of the default output for their level.

use crate::config::Config;
use crate::programs::plain;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

static HUSHED: AtomicBool = AtomicBool::new(false);

/// Whether another program is heard now. Only the tray knows.
#[cfg(windows)]
pub fn on() -> bool {
    HUSHED.load(Ordering::Relaxed)
}

/// One look tells too little: a click of a notification is not music, and music has rests between its songs.
#[derive(Default)]
struct Steady {
    on: bool,
    against: u32,
}

impl Steady {
    /// Says the new state when it changes: on after two looks with sound, off after three without.
    fn look(&mut self, heard: bool) -> Option<bool> {
        if heard == self.on {
            self.against = 0;
            return None;
        }
        self.against += 1;
        if self.against < if heard { 2 } else { 3 } {
            return None;
        }
        self.on = heard;
        self.against = 0;
        Some(heard)
    }
}

/// A program that plays sound, as a process and what the sound server calls it.
struct Player {
    pid: u32,
    names: Vec<String>,
}

/// Whether any of `players` is neither WallKiln (`ours`) nor in the list of exceptions.
fn others(players: &[Player], except: &[String], ours: impl Fn(u32) -> bool) -> bool {
    let except: Vec<String> = except.iter().map(|e| plain(e)).filter(|e| !e.is_empty()).collect();
    players.iter().any(|p| !ours(p.pid) && !p.names.iter().any(|n| except.contains(n)))
}

/// The streams of `pactl -f json list sink-inputs` that are heard. A program that speaks PipeWire itself says which
/// process it is on its client (`list clients`), not on the stream. Streams without a process (loopbacks, filters)
/// and the sounds of the desktop's events do not count.
#[cfg(any(target_os = "linux", test))]
fn players_in(streams: &str, clients: &str) -> Vec<Player> {
    use serde_json::Value;
    let list = |said: &str| serde_json::from_str::<Vec<Value>>(said).unwrap_or_default();
    let clients = list(clients);
    let number = |v: &Value| v.as_u64().or_else(|| v.as_str()?.parse().ok());
    list(streams)
        .iter()
        .filter(|s| s["corked"] != true && s["mute"] != true && s["properties"]["media.role"] != "event")
        .filter_map(|s| {
            let client = number(&s["client"]).and_then(|n| clients.iter().find(|c| number(&c["index"]) == Some(n)));
            let of = |key: &str| s["properties"][key].as_str().or_else(|| client?["properties"][key].as_str());
            let pid = of("application.process.id")?.parse().ok()?;
            let names = [of("application.process.binary"), of("application.name")].into_iter().flatten().map(plain).collect();
            Some(Player { pid, names })
        })
        .collect()
}

#[cfg(target_os = "linux")]
fn players() -> Option<Vec<Player>> {
    let list = |what: &str| {
        let out = std::process::Command::new("pactl")
            .args(["-f", "json", "list", what])
            .env("LC_ALL", "C.UTF-8")
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    };
    let streams = list("sink-inputs")?;
    // Nothing plays: nothing else to ask.
    if streams.trim() == "[]" {
        return Some(Vec::new());
    }
    Some(players_in(&streams, &list("clients")?))
}

/// Whether the sound of the process `pid` is a wallpaper's: WallKiln's own processes and what they started, and
/// Plasma, which plays the videos and the sounds of scenes.
#[cfg(target_os = "linux")]
fn ours(pid: u32) -> bool {
    // The name and the parent of a process.
    let of = |pid: u32| -> Option<(String, u32)> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        let (start, rest) = stat.rsplit_once(") ")?;
        let name = start.split_once('(')?.1.to_lowercase();
        Some((name, rest.split(' ').nth(1)?.parse().ok()?))
    };
    let Some((name, parent)) = of(pid) else { return false };
    if name == "plasmashell" || (name.starts_with("qtwebengine") && of(parent).is_some_and(|(n, _)| n == "plasmashell")) {
        return true;
    }
    let mut next = Some((name, parent));
    for _ in 0..4 {
        let Some((name, parent)) = next else { break };
        if name.starts_with("wallkiln") {
            return true;
        }
        next = of(parent);
    }
    false
}

#[cfg(windows)]
fn players() -> Option<Vec<Player>> {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
    use windows::Win32::Media::Audio::{
        eConsole, eRender, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator, MMDeviceEnumerator,
    };
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    let list = crate::win::process_list();
    let read = || -> windows::core::Result<Vec<Player>> {
        let mut players = Vec::new();
        // SAFETY: COM calls on this thread, on objects that live in this block.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            for i in 0..sessions.GetCount()? {
                let session = sessions.GetSession(i)?;
                let more: IAudioSessionControl2 = session.cast()?;
                // S_OK: the sounds of Windows itself.
                if session.GetState()? != AudioSessionStateActive || more.IsSystemSoundsSession().0 == 0 {
                    continue;
                }
                let meter: IAudioMeterInformation = session.cast()?;
                if meter.GetPeakValue()? < 0.001 {
                    continue;
                }
                let pid = more.GetProcessId()?;
                let names = list.iter().filter(|(p, _, _)| *p == pid).map(|(_, _, name)| plain(name)).collect();
                players.push(Player { pid, names });
            }
        }
        Ok(players)
    };
    read().map_err(|e| log::debug!("the sounds of other programs: {e}")).ok()
}

/// mpv and the pages are started by WallKiln.
#[cfg(windows)]
fn ours(pid: u32) -> bool {
    let list = crate::win::process_list();
    let mut next = pid;
    for _ in 0..4 {
        let Some((_, parent, name)) = list.iter().find(|(p, _, _)| *p == next) else { break };
        if plain(name).starts_with("wallkiln") {
            return true;
        }
        next = *parent;
    }
    false
}

fn tell(on: bool) {
    HUSHED.store(on, Ordering::Relaxed);
    if let Err(e) = crate::plasma::set_hush(on) {
        log::warn!("the wallpapers keep their sound: {e:#}");
    }
}

/// In the tray: follow the sound of other programs.
pub fn watch() {
    let mut steady = Steady::default();
    // One left by a tray that did not end in order.
    tell(false);
    loop {
        let config = Config::load(&Config::system_path()).unwrap_or_default();
        // Without sound, or without being asked, nothing is looked at.
        let wanted = config.playback.mute_for_audio && config.sound;
        let heard = wanted && players().is_some_and(|p| others(&p, &config.playback.audio_except, ours));
        let changed = if wanted { steady.look(heard) } else { std::mem::take(&mut steady).on.then_some(false) };
        if let Some(on) = changed {
            log::info!(
                "{}",
                if on { "another program is heard: the wallpapers are silent" } else { "the wallpapers have their sound back" }
            );
            tell(on);
        }
        std::thread::sleep(Duration::from_secs(if wanted { 1 } else { 3 }));
    }
}

/// The tray ends: nobody would give the sound back.
#[cfg(target_os = "linux")]
pub fn stop() {
    if HUSHED.load(Ordering::Relaxed) {
        tell(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_streams_that_are_heard_count() {
        let said = r#"[
          {"corked":false,"mute":false,"properties":{"application.process.id":"10","application.process.binary":"firefox","application.name":"Firefox"}},
          {"corked":true,"mute":false,"properties":{"application.process.id":"11"}},
          {"corked":false,"mute":true,"properties":{"application.process.id":"12"}},
          {"corked":false,"mute":false,"properties":{"application.process.id":"13","media.role":"event"}},
          {"corked":false,"mute":false,"client":"9","properties":{"media.name":"loopback"}},
          {"corked":false,"mute":false,"client":"47","properties":{"media.name":"mpv"}}]"#;
        let clients = r#"[{"index":47,"properties":{"application.process.id":"20","application.process.binary":"mpv"}}]"#;
        let players = players_in(said, clients);
        assert_eq!(players.iter().map(|p| p.pid).collect::<Vec<_>>(), [10, 20]);
        assert!(others(&players, &[], |_| false));
        assert!(!others(&players, &[], |pid| pid == 10 || pid == 20));
        assert!(!others(&players, &["Firefox".into(), "mpv".into()], |_| false));
        assert!(others(&players, &["discord".into(), String::new()], |_| false));
        assert!(players_in("not json", "").is_empty());
    }

    #[test]
    fn a_short_sound_and_a_short_rest_change_nothing() {
        let mut steady = Steady::default();
        let looks = [true, false, true, true, false, false, true, false, false, false];
        let changes: Vec<_> = looks.iter().map(|h| steady.look(*h)).collect();
        assert_eq!(changes, [None, None, None, Some(true), None, None, None, None, None, Some(false)]);
    }
}
