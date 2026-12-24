// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! audio.rs — what is playing, as the spectrum scene shaders read.
//!
//! Wallpaper Engine hands shaders `g_AudioSpectrum16Left`, `…32…` and `…64…`
//! (and `Right`): loudness of logarithmic frequency bands, about 0 to 1. Here
//! the sound going to the default output is captured with `parec` (from its
//! monitor) on Linux and through WASAPI loopback on Windows, cut into windows
//! of 2048 samples and turned into those bands.

use std::f32::consts::PI;
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Band counts, in the order the values are kept: for each count its left
/// bands, then its right bands.
pub const COUNTS: [usize; 3] = [16, 32, 64];
/// Number of values of a whole spectrum.
pub const VALUES: usize = 2 * (16 + 32 + 64);

const RATE: u32 = 48_000;
const WINDOW: usize = 2048;
/// New samples between two spectra: about 47 a second.
const HOP: usize = 1024;
/// Quietest level shown, in dB below full scale; louder is up to 1.
const FLOOR_DB: f32 = 60.0;
const LOWEST_HZ: f32 = 30.0;
const HIGHEST_HZ: f32 = 16_000.0;

/// The latest spectrum, kept up to date by a capture thread.
pub struct Spectrum {
    values: Arc<Mutex<Vec<f32>>>,
    capture: Option<Child>,
    /// Tells a capture thread of this process to end.
    stop: Arc<AtomicBool>,
}

impl Spectrum {
    /// Start listening; `None` when `parec` cannot be started. With
    /// `WALLKILN_FAKE_SPECTRUM` set, a made-up beat instead, for testing
    /// without playing anything.
    pub fn start() -> Option<Self> {
        if std::env::var_os("WALLKILN_FAKE_SPECTRUM").is_some() {
            return Self::fake();
        }
        #[cfg(windows)]
        return Self::loopback();
        #[cfg(not(windows))]
        return Self::parec();
    }

    #[cfg(not(windows))]
    fn parec() -> Option<Self> {
        use std::io::Read;
        use std::process::{Command, Stdio};
        let mut capture = Command::new("parec")
            .args(["--device=@DEFAULT_MONITOR@", "--format=float32le", "--channels=2", "--latency-msec=20"])
            .arg(format!("--rate={RATE}"))
            .args(["--client-name=WallKiln", "--stream-name=Wallpaper sound reaction"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| log::warn!("no sound reaction: parec: {e}"))
            .ok()?;
        let mut stream = capture.stdout.take()?;
        let values = Arc::new(Mutex::new(vec![0.0; VALUES]));
        let shared = values.clone();
        std::thread::spawn(move || {
            let mut analyser = Analyser::new();
            let mut bytes = vec![0u8; HOP * 8];
            while stream.read_exact(&mut bytes).is_ok() {
                let samples = bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]));
                let now = analyser.push(samples);
                if let Ok(mut v) = shared.lock() {
                    v.copy_from_slice(now);
                }
            }
        });
        Some(Spectrum { values, capture: Some(capture), stop: Default::default() })
    }

    /// Windows: what goes to the default output, through WASAPI loopback.
    #[cfg(windows)]
    fn loopback() -> Option<Self> {
        let values = Arc::new(Mutex::new(vec![0.0; VALUES]));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, done) = (values.clone(), stop.clone());
        std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                // Ends when the output goes away or changes; then the new default is taken.
                if let Err(e) = loopback::run(&shared, &done) {
                    log::debug!("sound capture: {e}");
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });
        Some(Spectrum { values, capture: None, stop })
    }

    /// Two beats a second, loudest in the bass, as sine tones would give.
    fn fake() -> Option<Self> {
        let values = Arc::new(Mutex::new(vec![0.0; VALUES]));
        let stop = Arc::new(AtomicBool::new(false));
        let (shared, done) = (values.clone(), stop.clone());
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let mut analyser = Analyser::new();
            let mut t = 0usize;
            while !done.load(Ordering::Relaxed) {
                let beat = (start.elapsed().as_secs_f32() * 2.0).fract();
                let loud = (1.0 - beat).powi(3);
                let samples: Vec<f32> = (t..t + HOP)
                    .flat_map(|i| {
                        let s = i as f32 / RATE as f32;
                        let v = loud * 0.8 * (2.0 * PI * 60.0 * s).sin() + 0.1 * (2.0 * PI * 2500.0 * s).sin();
                        [v, v * 0.7]
                    })
                    .collect();
                t += HOP;
                let now = analyser.push(samples.into_iter()).to_vec();
                if let Ok(mut v) = shared.lock() {
                    v.copy_from_slice(&now);
                }
                std::thread::sleep(std::time::Duration::from_secs_f32(HOP as f32 / RATE as f32));
            }
        });
        Some(Spectrum { values, capture: None, stop })
    }

    /// The bands of `count` (16, 32 or 64) for the left or right channel.
    pub fn bands(values: &[f32], count: usize, right: bool) -> &[f32] {
        let mut at = 0;
        for &c in &COUNTS {
            if c == count {
                let start = at + if right { c } else { 0 };
                return &values[start..start + c];
            }
            at += 2 * c;
        }
        &[]
    }

    pub fn now(&self) -> Vec<f32> {
        self.values.lock().map(|v| v.clone()).unwrap_or_else(|_| vec![0.0; VALUES])
    }
}

impl Drop for Spectrum {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(capture) = &mut self.capture {
            let _ = capture.kill();
            let _ = capture.wait();
        }
    }
}

/// WASAPI loopback: the mix going to the default output, as 48 kHz float stereo.
#[cfg(windows)]
mod loopback {
    use super::{Analyser, HOP, RATE};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;

    pub fn run(shared: &Arc<Mutex<Vec<f32>>>, stop: &AtomicBool) -> windows::core::Result<()> {
        // SAFETY: COM calls on objects made here, on this thread only; the
        // buffer WASAPI lends is read within its length and given back.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            // Windows converts the mix to this format itself.
            let format = WAVEFORMATEX {
                wFormatTag: 3, // WAVE_FORMAT_IEEE_FLOAT
                nChannels: 2,
                nSamplesPerSec: RATE,
                nAvgBytesPerSec: RATE * 8,
                nBlockAlign: 8,
                wBitsPerSample: 32,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                2_000_000, // 200 ms, in units of 100 ns
                0,
                &format,
                None,
            )?;
            let capture: IAudioCaptureClient = client.GetService()?;
            client.Start()?;
            let mut analyser = Analyser::new();
            let mut pending: Vec<f32> = Vec::new();
            let mut heard = Instant::now();
            let hop = Duration::from_secs_f32(HOP as f32 / RATE as f32);
            while !stop.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(10));
                while capture.GetNextPacketSize()? > 0 {
                    let mut data = std::ptr::null_mut();
                    let (mut frames, mut flags) = (0u32, 0u32);
                    capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                    let count = frames as usize * 2;
                    if flags & (AUDCLNT_BUFFERFLAGS_SILENT.0 as u32) != 0 || data.is_null() {
                        pending.extend(std::iter::repeat_n(0.0, count));
                    } else {
                        pending.extend_from_slice(std::slice::from_raw_parts(data as *const f32, count));
                    }
                    capture.ReleaseBuffer(frames)?;
                    heard = Instant::now();
                }
                // Nothing plays: Windows sends nothing, so silence is made up.
                if heard.elapsed() > hop {
                    pending.extend(std::iter::repeat_n(0.0, HOP * 2));
                    heard = Instant::now();
                }
                while pending.len() >= HOP * 2 {
                    let now = analyser.push(pending.drain(..HOP * 2));
                    if let Ok(mut v) = shared.lock() {
                        v.copy_from_slice(now);
                    }
                }
            }
            let _ = client.Stop();
            Ok(())
        }
    }
}

/// Mute or unmute what process `pid` plays on the default output, as the
/// volume mixer does. `false` when it plays nothing (yet).
#[cfg(windows)]
pub fn mute_process(pid: u32, mute: bool) -> bool {
    use windows::core::Interface;
    use windows::Win32::Media::Audio::*;
    use windows::Win32::System::Com::*;
    // SAFETY: COM calls on objects made here, on this thread only.
    unsafe {
        let found = (|| -> windows::core::Result<bool> {
            let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole)?;
            let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
            let sessions = manager.GetSessionEnumerator()?;
            let mut found = false;
            for i in 0..sessions.GetCount()? {
                let control = sessions.GetSession(i)?.cast::<IAudioSessionControl2>()?;
                if control.GetProcessId().ok() == Some(pid) {
                    control.cast::<ISimpleAudioVolume>()?.SetMute(mute, std::ptr::null())?;
                    found = true;
                }
            }
            Ok(found)
        })();
        found.unwrap_or(false)
    }
}

/// Turns interleaved stereo samples into smoothed band levels.
struct Analyser {
    history: [Vec<f32>; 2],
    hann: Vec<f32>,
    levels: Vec<f32>,
}

impl Analyser {
    fn new() -> Self {
        let hann = (0..WINDOW).map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / WINDOW as f32).cos()).collect();
        Analyser { history: [vec![0.0; WINDOW], vec![0.0; WINDOW]], hann, levels: vec![0.0; VALUES] }
    }

    fn push(&mut self, samples: impl Iterator<Item = f32>) -> &[f32] {
        let fresh: Vec<f32> = samples.collect();
        for (ch, history) in self.history.iter_mut().enumerate() {
            history.drain(..fresh.len() / 2);
            history.extend(fresh.iter().skip(ch).step_by(2));
        }
        let magnitudes = [self.magnitudes(0), self.magnitudes(1)];
        let mut at = 0;
        for &count in &COUNTS {
            for (ch, mags) in magnitudes.iter().enumerate() {
                for band in 0..count {
                    let target = band_level(mags, band, count);
                    let level = &mut self.levels[at + ch * count + band];
                    // Up at once, down gently, as a meter would.
                    *level = if target > *level { target } else { *level * 0.82 + target * 0.18 };
                }
            }
            at += 2 * count;
        }
        &self.levels
    }

    /// Amplitude of each frequency of one channel's window; a full-scale sine
    /// gives about 1 at its frequency.
    fn magnitudes(&self, ch: usize) -> Vec<f32> {
        let mut re: Vec<f32> = self.history[ch].iter().zip(&self.hann).map(|(s, w)| s * w).collect();
        let mut im = vec![0.0; WINDOW];
        fft(&mut re, &mut im);
        (0..WINDOW / 2).map(|k| re[k].hypot(im[k]) * 4.0 / WINDOW as f32).collect()
    }
}

/// Level of band `band` of `count`, spaced evenly on a log scale of
/// frequency: the loudest frequency in it, in dB above the floor, 0 to 1.
fn band_level(mags: &[f32], band: usize, count: usize) -> f32 {
    let step = (HIGHEST_HZ / LOWEST_HZ).powf(1.0 / count as f32);
    let hz_per_bin = RATE as f32 / WINDOW as f32;
    // Neighbouring bands share no frequency; a narrow low band gets one.
    let from = (LOWEST_HZ * step.powi(band as i32) / hz_per_bin).round() as usize;
    let to = ((LOWEST_HZ * step.powi(band as i32 + 1) / hz_per_bin).round() as usize).max(from + 1);
    let peak = mags[from.min(mags.len() - 1)..to.min(mags.len())].iter().copied().fold(0.0f32, f32::max);
    let db = 20.0 * peak.max(1e-9).log10();
    ((db + FLOOR_DB) / FLOOR_DB).clamp(0.0, 1.0)
}

/// In-place radix-2 FFT; the length must be a power of two.
fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let angle = -2.0 * PI / len as f32;
        for start in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (s, c) = (angle * k as f32).sin_cos();
                let (a, b) = (start + k, start + k + len / 2);
                let (tr, ti) = (re[b] * c - im[b] * s, re[b] * s + im[b] * c);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// How many values a web page gets, and `share` writes.
const PAGE_VALUES: usize = 128;

/// Layout of the file `share` writes, read by the live module's AudioSpectrum.
#[cfg(unix)]
pub mod shared {
    pub const MAGIC: u32 = u32::from_le_bytes(*b"WKS1");
    pub const MAGIC_AT: u64 = 0;
    /// Written by the reader: 0 run, 1 pause, 2 stop.
    pub const CONTROL_AT: u64 = 4;
    /// Count of spectra written, u64.
    pub const SEQ_AT: u64 = 8;
    /// 128 f32: 64 bands of the left channel, then 64 of the right (as Wallpaper Engine gives pages).
    pub const DATA_AT: u64 = 16;
}

/// The 128 values a web page gets: 64 bands left, then 64 right.
pub fn for_pages(values: &[f32]) -> Vec<f32> {
    let mut out = Vec::with_capacity(PAGE_VALUES);
    out.extend_from_slice(Spectrum::bands(values, 64, false));
    out.extend_from_slice(Spectrum::bands(values, 64, true));
    out.resize(PAGE_VALUES, 0.0);
    out
}

/// Write the spectrum of what is playing into `out` 30 times a second, until
/// told to stop or the process that started this is gone.
#[cfg(unix)]
pub fn share(out: &std::path::Path) -> anyhow::Result<()> {
    use anyhow::Context;
    use std::os::unix::fs::FileExt;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(out)
        .with_context(|| format!("creating {}", out.display()))?;
    file.set_len(shared::DATA_AT + 4 * PAGE_VALUES as u64)?;
    file.write_at(&shared::MAGIC.to_le_bytes(), shared::MAGIC_AT)?;
    let spectrum = Spectrum::start();
    let parent = std::os::unix::process::parent_id();
    let mut seq = 0u64;
    let mut word = [0u8; 4];
    loop {
        if std::os::unix::process::parent_id() != parent {
            break;
        }
        file.read_exact_at(&mut word, shared::CONTROL_AT)?;
        match u32::from_le_bytes(word) {
            2 => break,
            1 => {
                std::thread::sleep(std::time::Duration::from_millis(100));
                continue;
            }
            _ => {}
        }
        let values = spectrum.as_ref().map_or_else(|| vec![0.0; VALUES], |s| s.now());
        let bytes: Vec<u8> = for_pages(&values).iter().flat_map(|v| v.to_le_bytes()).collect();
        file.write_all_at(&bytes, shared::DATA_AT)?;
        seq += 1;
        file.write_all_at(&seq.to_le_bytes(), shared::SEQ_AT)?;
        std::thread::sleep(std::time::Duration::from_millis(33));
    }
    let _ = std::fs::remove_file(out);
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn pages_get_64_bands_of_each_channel() {
        let values: Vec<f32> = (0..super::VALUES).map(|i| i as f32).collect();
        let out = super::for_pages(&values);
        assert_eq!(out.len(), 128);
        assert_eq!(&out[..64], super::Spectrum::bands(&values, 64, false));
        assert_eq!(&out[64..], super::Spectrum::bands(&values, 64, true));
    }

    use super::*;

    #[test]
    fn a_tone_lights_its_band_on_its_side() {
        let mut a = Analyser::new();
        // 1 kHz at half scale on the left, silence on the right.
        let tone: Vec<f32> = (0..WINDOW).flat_map(|i| [0.5 * (2.0 * PI * 1000.0 * i as f32 / RATE as f32).sin(), 0.0]).collect();
        let levels = a.push(tone.into_iter()).to_vec();
        let left = Spectrum::bands(&levels, 16, false);
        let right = Spectrum::bands(&levels, 16, true);
        let loudest = (0..16).max_by(|&x, &y| left[x].total_cmp(&left[y])).unwrap();
        let step = (HIGHEST_HZ / LOWEST_HZ).powf(1.0 / 16.0);
        let expected = ((1000.0f32 / LOWEST_HZ).ln() / step.ln()) as usize;
        assert_eq!(loudest, expected);
        // Half scale is 6 dB down: about 0.9 of the way up.
        assert!((left[loudest] - 0.9).abs() < 0.05, "{}", left[loudest]);
        assert!(right.iter().all(|&v| v == 0.0));
    }
}
