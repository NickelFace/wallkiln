// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! jukebox.rs: the sounds of a scene that is drawn live, on Windows.
//!
//! Every sound layer has an mpv without a window, told over a pipe what to play. In Plasma `SoundPlayer.qml`
//! does this, with the same rules, except for spatialised sounds of 3D scenes: those this plays there too,
//! as it can make one channel louder than the other. A thread of its own waits for the answers, so the
//! picture never does. An mpv starts when its layer first sounds: scenes have dozens that rarely do.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// What plays one file at a time.
trait Deck {
    fn load(&mut self, file: usize);
    fn pause(&mut self, paused: bool);
    fn stop(&mut self);
    /// Whether the file has come to its end.
    fn over(&mut self) -> bool;
    /// It will not sound again before it is told to.
    fn release(&mut self) {}
    /// How loud the left and the right channel are, each 0..1 of the layer's own volume.
    fn mix(&mut self, _left: f32, _right: f32) {}
    /// How loud the wallpaper as a whole is to be, 0..1.
    fn level(&mut self, _level: f64) {}
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Plays,
    Paused,
    /// Between two sounds.
    Waits(Instant),
    Finished,
}

struct Track<D> {
    layer: Option<i64>,
    files: usize,
    mode: String,
    pause: [f64; 2],
    current: usize,
    state: State,
    /// The whole scene stands still; a sound that waits begins its wait again.
    rests: bool,
    deck: D,
    dice: u64,
}

impl<D: Deck> Track<D> {
    fn new(said: &Value, deck: D, now: Instant, dice: u64) -> Self {
        let number = |k: &str| said[k].as_f64().unwrap_or(0.0).max(0.0);
        let mut track = Track {
            layer: said["id"].as_i64(),
            files: said["files"].as_array().map_or(0, Vec::len),
            mode: said["mode"].as_str().unwrap_or("loop").to_owned(),
            pause: [number("mintime"), number("maxtime").max(number("mintime"))],
            current: 0,
            state: State::Finished,
            rests: false,
            deck,
            dice: dice | 1,
        };
        track.current = track.first();
        if said["silent"] == true && said["held"] != true {
            track.wait(now);
        } else if said["held"] != true {
            track.play();
        }
        track
    }

    fn roll(&mut self) -> u64 {
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 7;
        self.dice ^= self.dice << 17;
        self.dice
    }

    fn pick(&mut self) -> usize {
        (self.roll() >> 16) as usize % self.files.max(1)
    }

    fn first(&mut self) -> usize {
        if self.mode == "random" {
            self.pick()
        } else {
            0
        }
    }

    fn play(&mut self) {
        self.state = State::Plays;
        self.deck.load(self.current);
        self.deck.pause(self.rests);
    }

    fn wait(&mut self, now: Instant) {
        let [least, most] = self.pause;
        let part = (self.roll() >> 16) as f64 / (1u64 << 48) as f64;
        self.state = State::Waits(now + Duration::from_secs_f64((least + part * (most - least)).min(86_400.0)));
    }

    /// A script plays, pauses or stops it.
    fn command(&mut self, what: &str) {
        match what {
            "play" if self.state == State::Paused => {
                self.state = State::Plays;
                self.deck.pause(self.rests);
            }
            // From its start, also while it still sounds.
            "play" => {
                self.current = self.first();
                self.play();
            }
            "pause" if self.state == State::Plays => {
                self.state = State::Paused;
                self.deck.pause(true);
            }
            "pause" if self.state == State::Paused => {}
            _ => {
                self.state = State::Finished;
                self.deck.stop();
                self.deck.release();
            }
        }
    }

    fn rest(&mut self, rests: bool, now: Instant) {
        if self.rests == rests {
            return;
        }
        self.rests = rests;
        match self.state {
            State::Plays => self.deck.pause(rests),
            State::Waits(_) if !rests => self.wait(now),
            _ => {}
        }
    }

    fn step(&mut self, now: Instant) {
        if self.rests {
            return;
        }
        match self.state {
            State::Waits(until) if now >= until => {
                self.current = self.pick();
                self.play();
            }
            State::Plays if self.deck.over() => match &self.mode[..] {
                "loop" => {
                    self.current = (self.current + 1) % self.files.max(1);
                    self.play();
                }
                "random" => self.wait(now),
                _ => {
                    self.state = State::Finished;
                    self.deck.release();
                }
            },
            _ => {}
        }
    }
}

#[cfg(windows)]
type Pipe = std::fs::File;
#[cfg(not(windows))]
type Pipe = std::os::unix::net::UnixStream;

struct Mpv {
    child: Child,
    pipe: Option<Pipe>,
    address: String,
    files: Vec<PathBuf>,
    /// What has come over the pipe after the last whole line.
    rest: Vec<u8>,
    /// The layer's own volume, and what the place of the sound makes of each channel.
    volume: f64,
    mix: [f32; 2],
    level: f64,
    /// Whether it has the filter that weighs the channels.
    placed: bool,
    /// Since when a file should play: right after it was given, mpv still says that it has none.
    loaded: Instant,
    seen: bool,
}

impl Mpv {
    fn start(said: &Value, output: &str, files: Vec<PathBuf>, mix: [f32; 2], level: f64) -> Result<Mpv> {
        static STARTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let number = STARTED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let name = format!("wallkiln-sound-{}-{number}", std::process::id());
        let address =
            if cfg!(windows) { format!(r"\\.\pipe\{name}") } else { std::env::temp_dir().join(name).to_string_lossy().into_owned() };
        let volume = said["volume"].as_f64().unwrap_or(1.0).clamp(0.0, 1.0);
        let placed = said["spatial"] == true;
        let mut command = crate::desktop::tool("mpv");
        command
            .arg(format!("--input-ipc-server={address}"))
            .arg(format!("--volume={:.1}", steps(volume * level, mix)))
            .args(["--no-config", "--idle=yes", "--no-video", "--force-window=no", "--terminal=no", "--stop-screensaver=no"])
            .args(["--audio-client-name=WallKiln", "--gapless-audio=yes"]);
        // One file in a loop is played without a gap.
        if files.len() == 1 && said["mode"].as_str().unwrap_or("loop") == "loop" {
            command.arg("--loop-file=inf");
        }
        if placed {
            // A mono file stays as loud on both sides; `aformat` would make it 3 dB weaker.
            let both = "pan=stereo|FL=FL+FC|FR=FR+FC";
            command.arg(format!("--af=@place:lavfi=[{both},stereotools=balance_out={:.3}]", balance(mix)));
        }
        if !output.is_empty() {
            command.arg(format!("--audio-device={output}"));
        }
        let child = command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("cannot start mpv for the sounds of the scene")?;
        let mut mpv =
            Mpv { child, pipe: None, address, files, rest: Vec::new(), volume, mix, level, placed, loaded: Instant::now(), seen: false };
        for _ in 0..100 {
            if let Ok(pipe) = mpv.open() {
                mpv.pipe = Some(pipe);
                return Ok(mpv);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        anyhow::bail!("mpv does not answer")
    }

    #[cfg(windows)]
    fn open(&self) -> std::io::Result<Pipe> {
        std::fs::OpenOptions::new().read(true).write(true).open(&self.address)
    }

    #[cfg(not(windows))]
    fn open(&self) -> std::io::Result<Pipe> {
        Pipe::connect(&self.address)
    }

    /// Give a command and wait for its answer; events in between are passed over.
    fn ask(&mut self, command: Value) -> Option<Value> {
        let pipe = self.pipe.as_mut()?;
        let answer = (|| -> Result<Value> {
            pipe.write_all(format!("{}\n", json!({"command": command, "request_id": 7})).as_bytes())?;
            loop {
                while let Some(end) = self.rest.iter().position(|b| *b == b'\n') {
                    let line: Vec<u8> = self.rest.drain(..=end).collect();
                    let said: Value = serde_json::from_slice(&line).unwrap_or_default();
                    if said["request_id"] == 7 && said.get("event").is_none() {
                        return Ok(said);
                    }
                }
                let mut some = [0u8; 4096];
                let n = pipe.read(&mut some)?;
                anyhow::ensure!(n > 0, "mpv ended");
                self.rest.extend_from_slice(&some[..n]);
            }
        })();
        match answer {
            Ok(said) => Some(said),
            Err(e) => {
                log::warn!("a sound of the scene stopped: {e:#}");
                self.pipe = None;
                None
            }
        }
    }
}

/// mpv's volume for a sound of this volume with these channels. The steps of mpv's are cubic, those of
/// a scene are not.
fn steps(volume: f64, [left, right]: [f32; 2]) -> f64 {
    (volume * f64::from(left.max(right).clamp(0.0, 1.0))).cbrt() * 100.0
}

/// `balance_out` of ffmpeg's `stereotools`, which makes the other channel weaker: -1 only left, 1 only right.
fn balance([left, right]: [f32; 2]) -> f32 {
    let loud = left.max(right);
    if loud > 0.0 {
        ((right - left) / loud).clamp(-1.0, 1.0)
    } else {
        0.0
    }
}

impl Deck for Mpv {
    fn level(&mut self, level: f64) {
        self.level = level;
        self.ask(json!(["set_property", "volume", steps(self.volume * level, self.mix)]));
    }

    fn mix(&mut self, left: f32, right: f32) {
        let mix = [left, right];
        // Only what can be heard is told: mpv answers every time.
        if !self.placed || mix.iter().zip(self.mix).all(|(a, b)| (a - b).abs() < 0.01) {
            return;
        }
        self.mix = mix;
        self.ask(json!(["set_property", "volume", steps(self.volume * self.level, mix)]));
        self.ask(json!(["af-command", "place", "balance_out", format!("{:.3}", balance(mix))]));
    }

    fn load(&mut self, file: usize) {
        let Some(path) = self.files.get(file).map(|p| p.to_string_lossy().into_owned()) else { return };
        self.ask(json!(["loadfile", path]));
        (self.loaded, self.seen) = (Instant::now(), false);
    }

    fn pause(&mut self, paused: bool) {
        self.ask(json!(["set_property", "pause", paused]));
    }

    fn stop(&mut self) {
        self.ask(json!(["stop"]));
    }

    fn over(&mut self) -> bool {
        let Some(said) = self.ask(json!(["get_property", "idle-active"])) else { return false };
        let idle = said["data"] == true;
        self.seen |= !idle;
        idle && (self.seen || self.loaded.elapsed() > Duration::from_secs(3))
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        #[cfg(not(windows))]
        let _ = std::fs::remove_file(&self.address);
    }
}

/// An mpv that starts when there is something to play.
struct Later {
    said: Value,
    output: String,
    files: Vec<PathBuf>,
    mix: [f32; 2],
    level: f64,
    mpv: Option<Mpv>,
    /// It could not be started, which is not tried again.
    failed: bool,
    // Every program started here ends with this one, however that ends.
    #[cfg(windows)]
    family: Option<crate::win::Family>,
}

impl Later {
    fn new(said: &Value, output: &str) -> Later {
        let files = said["files"].as_array().into_iter().flatten().filter_map(|f| file_path(f.as_str()?)).collect();
        Later {
            said: said.clone(),
            output: output.to_owned(),
            files,
            mix: [1.0; 2],
            level: 1.0,
            mpv: None,
            failed: false,
            #[cfg(windows)]
            family: None,
        }
    }
}

impl Deck for Later {
    fn load(&mut self, file: usize) {
        if self.mpv.is_none() && !self.failed {
            match Mpv::start(&self.said, &self.output, self.files.clone(), self.mix, self.level) {
                Ok(mpv) => {
                    #[cfg(windows)]
                    {
                        self.family = Some(crate::win::Family::of(&mpv.child));
                    }
                    self.mpv = Some(mpv);
                }
                Err(e) => {
                    log::warn!("{e:#}");
                    self.failed = true;
                }
            }
        }
        if let Some(m) = &mut self.mpv {
            m.load(file);
        }
    }

    fn pause(&mut self, paused: bool) {
        if let Some(m) = &mut self.mpv {
            m.pause(paused);
        }
    }

    fn stop(&mut self) {
        if let Some(m) = &mut self.mpv {
            m.stop();
        }
    }

    fn over(&mut self) -> bool {
        self.mpv.as_mut().is_some_and(Deck::over)
    }

    fn release(&mut self) {
        self.mpv = None;
        #[cfg(windows)]
        {
            self.family = None;
        }
    }

    fn level(&mut self, level: f64) {
        self.level = level;
        if let Some(m) = &mut self.mpv {
            m.level(level);
        }
    }

    fn mix(&mut self, left: f32, right: f32) {
        self.mix = [left, right];
        if let Some(m) = &mut self.mpv {
            m.mix(left, right);
        }
    }
}

enum Order {
    Layer(i64, String),
    Rest(bool),
    Level(f64),
    /// Layers and how loud their left and right channels are.
    Heard(Vec<(i64, [f32; 2])>),
}

/// All sounds of a scene. They end when it is dropped.
pub struct Jukebox(Sender<Order>);

impl Jukebox {
    /// `tracks` is the description by `sound::tracks`. `output` is one of mpv's devices, or empty.
    pub fn start(tracks: &str, output: &str) -> Option<Jukebox> {
        let tracks: Vec<Value> = serde_json::from_str(tracks).ok()?;
        let (send, orders) = std::sync::mpsc::channel();
        let output = output.to_owned();
        std::thread::spawn(move || play(&tracks, &output, &orders));
        Some(Jukebox(send))
    }

    /// A script of the scene plays, pauses or stops the sound of a layer.
    pub fn command(&self, layer: i64, what: &str) {
        let _ = self.0.send(Order::Layer(layer, what.to_owned()));
    }

    pub fn rest(&self, rests: bool) {
        let _ = self.0.send(Order::Rest(rests));
    }

    /// How loud the wallpaper as a whole is to be, 0 to 1.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn level(&self, level: f64) {
        let _ = self.0.send(Order::Level(level.clamp(0.0, 1.0)));
    }

    /// Where spatialised sounds are heard from now.
    pub fn heard(&self, all: Vec<(i64, [f32; 2])>) {
        let _ = self.0.send(Order::Heard(all));
    }
}

fn play(tracks: &[Value], output: &str, orders: &Receiver<Order>) {
    let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    // What is heard is told soon after the start; a sound that begins at once waits for it.
    let mut first = Vec::new();
    if tracks.iter().any(|t| t["spatial"] == true) {
        match orders.recv_timeout(Duration::from_millis(500)) {
            Ok(order) => first.push(order),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
    let heard = first.iter().find_map(|o| if let Order::Heard(all) = o { Some(all.clone()) } else { None }).unwrap_or_default();
    let mut all: Vec<Track<Later>> = tracks
        .iter()
        .enumerate()
        .map(|(i, said)| {
            let mut deck = Later::new(said, output);
            if let Some((_, [left, right])) = heard.iter().find(|h| said["id"].as_i64() == Some(h.0)) {
                deck.mix(*left, *right);
            }
            Track::new(said, deck, Instant::now(), seed.wrapping_add(i as u64 * 7919))
        })
        .collect();
    let every = Duration::from_millis(100);
    let mut looked = Instant::now();
    loop {
        match orders.recv_timeout(every) {
            Ok(Order::Layer(layer, what)) => all.iter_mut().filter(|t| t.layer == Some(layer)).for_each(|t| t.command(&what)),
            Ok(Order::Rest(rests)) => all.iter_mut().for_each(|t| t.rest(rests, Instant::now())),
            Ok(Order::Level(level)) => all.iter_mut().for_each(|t| t.deck.level(level)),
            Ok(Order::Heard(heard)) => {
                for (layer, [left, right]) in heard {
                    all.iter_mut().filter(|t| t.layer == Some(layer)).for_each(|t| t.deck.mix(left, right));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        // Places come with every picture; mpv is not to be asked that often.
        if looked.elapsed() >= every {
            looked = Instant::now();
            all.iter_mut().for_each(|t| t.step(looked));
        }
    }
}

/// The path behind an address made by `file_url`.
pub fn file_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix(if cfg!(windows) { "file:///" } else { "file://" })?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            out.push(u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?, 16).ok()?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = String::from_utf8(out).ok()?;
    Some(PathBuf::from(if cfg!(windows) { path.replace('/', "\\") } else { path }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Tape {
        done: Vec<String>,
        ended: bool,
    }

    impl Deck for Tape {
        fn load(&mut self, file: usize) {
            self.ended = false;
            self.done.push(format!("load {file}"));
        }
        fn pause(&mut self, paused: bool) {
            self.done.push(format!("pause {paused}"));
        }
        fn stop(&mut self) {
            self.done.push("stop".into());
        }
        fn over(&mut self) -> bool {
            self.ended
        }
    }

    fn track(said: Value, now: Instant) -> Track<Tape> {
        Track::new(&said, Tape::default(), now, 5)
    }

    fn done(t: &mut Track<Tape>) -> String {
        std::mem::take(&mut t.deck.done).join(", ")
    }

    #[test]
    fn files_of_a_loop_follow_each_other() {
        let now = Instant::now();
        let mut t = track(json!({"id": 3, "files": ["a", "b"], "mode": "loop"}), now);
        assert_eq!(done(&mut t), "load 0, pause false");
        t.step(now);
        assert_eq!(done(&mut t), "");
        for next in ["load 1, pause false", "load 0, pause false"] {
            t.deck.ended = true;
            t.step(now);
            assert_eq!(done(&mut t), next);
        }
        t.rest(true, now);
        t.deck.ended = true;
        t.step(now);
        assert_eq!(done(&mut t), "pause true");
    }

    #[test]
    fn a_random_one_waits_between_sounds() {
        let now = Instant::now();
        let mut t = track(json!({"files": ["a", "b", "c"], "mode": "random", "mintime": 2.0, "maxtime": 4.0, "silent": true}), now);
        t.step(now + Duration::from_millis(1900));
        assert_eq!(done(&mut t), "");
        t.step(now + Duration::from_secs(4));
        assert!(done(&mut t).starts_with("load "));
        t.deck.ended = true;
        t.step(now);
        assert!(matches!(t.state, State::Waits(until) if until >= now + Duration::from_secs(2)));
    }

    #[test]
    fn scripts_play_pause_and_stop_a_sound() {
        let now = Instant::now();
        let mut t = track(json!({"files": ["a"], "mode": "single", "silent": true, "held": true}), now);
        assert_eq!((done(&mut t), t.state), (String::new(), State::Finished));
        for (what, does) in
            [("play", "load 0, pause false"), ("pause", "pause true"), ("play", "pause false"), ("play", "load 0, pause false")]
        {
            t.command(what);
            assert_eq!(done(&mut t), does);
        }
        t.deck.ended = true;
        t.step(now);
        assert_eq!(t.state, State::Finished);
        t.command("stop");
        assert_eq!(done(&mut t), "stop");
    }

    /// With the real mpv, where there is one.
    #[test]
    fn mpv_says_when_a_sound_is_over() {
        let folder = std::env::temp_dir().join(format!("wallkiln jukebox {}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join("half a second.wav");
        let samples = 4000u32;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + samples * 2).to_le_bytes());
        wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        [8000u32, 16000].iter().for_each(|v| wav.extend(v.to_le_bytes()));
        wav.extend(b"\x02\0\x10\0data");
        wav.extend((samples * 2).to_le_bytes());
        wav.resize(wav.len() + samples as usize * 2, 0);
        std::fs::write(&file, wav).unwrap();
        let said = json!({"mode": "single", "volume": 0.5});
        if let Ok(mut mpv) = Mpv::start(&said, "null", vec![file], [1.0; 2], 1.0) {
            mpv.load(0);
            assert!(!mpv.over());
            mpv.pause(true);
            std::thread::sleep(Duration::from_millis(1200));
            assert!(!mpv.over(), "it is paused");
            mpv.pause(false);
            std::thread::sleep(Duration::from_millis(1500));
            assert!(mpv.over());
            mpv.load(0);
            assert!(!mpv.over(), "it plays again");
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
