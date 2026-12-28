// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! system.rs — how busy the computer is, for web wallpapers that show it.
//!
//! A page has no way to ask for it, and needs none: WallKiln reads /proc and
//! the graphics driver itself and hands the page nothing but these numbers.

use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

const EVERY: Duration = Duration::from_secs(2);
/// The first numbers come sooner: a load is a difference between two moments.
const FIRST: Duration = Duration::from_millis(500);

/// Write the numbers for the live module, a line of JSON every time, until
/// nobody reads them.
pub fn tell() -> anyhow::Result<()> {
    let mut out = std::io::stdout().lock();
    let mut gpus = Gpus::new();
    let mut last = ticks(&std::fs::read_to_string("/proc/stat")?);
    let mut wait = FIRST;
    loop {
        std::thread::sleep(wait);
        wait = EVERY;
        let now = ticks(&std::fs::read_to_string("/proc/stat")?);
        let memory = memory(&std::fs::read_to_string("/proc/meminfo")?);
        let value = numbers(&last, &now, memory, gpus.load());
        last = now;
        let line = json!({"event": "system", "value": value});
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            return Ok(());
        }
    }
}

/// A processor's name with all of its ticks so far and the idle ones.
type Ticks = Vec<(String, u64, u64)>;

/// The `cpu` lines of /proc/stat: the first is all processors together.
fn ticks(stat: &str) -> Ticks {
    stat.lines()
        .filter(|l| l.starts_with("cpu"))
        .filter_map(|l| {
            let mut words = l.split_whitespace();
            let name = words.next()?.to_owned();
            // user nice system idle iowait irq softirq steal; guests are in user already.
            let t: Vec<u64> = words.take(8).map_while(|w| w.parse().ok()).collect();
            (t.len() >= 5).then(|| (name, t.iter().sum(), t[3] + t[4]))
        })
        .collect()
}

/// Per cent busy between two moments. The kernel's idle count may step back.
fn busy(old: &(String, u64, u64), new: &(String, u64, u64)) -> Option<u64> {
    let total = new.1.checked_sub(old.1).filter(|t| *t > 0)?;
    let idle = new.2.saturating_sub(old.2).min(total);
    Some(((total - idle) as f64 * 100.0 / total as f64).round() as u64)
}

/// Bytes in use and bytes there are, from /proc/meminfo.
fn memory(info: &str) -> Option<(u64, u64)> {
    let field = |name: &str| {
        let line = info.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?;
        line.split_whitespace().next()?.parse::<u64>().ok().map(|kib| kib * 1024)
    };
    let total = field("MemTotal")?;
    Some((total.saturating_sub(field("MemAvailable")?), total))
}

/// What the page gets. A number that is not known is null.
fn numbers(old: &Ticks, new: &Ticks, memory: Option<(u64, u64)>, gpu: Option<u32>) -> Value {
    let load = |n: &(String, u64, u64)| old.iter().find(|o| o.0 == n.0).and_then(|o| busy(o, n));
    json!({
        "cpu": new.iter().find(|n| n.0 == "cpu").and_then(load),
        "cores": new.iter().filter(|n| n.0 != "cpu").map(load).collect::<Vec<_>>(),
        "memory": memory.map(|(used, total)| json!({"used": used, "total": total})),
        "gpu": gpu,
    })
}

/// The graphics cards that draw a screen. Any other, such as the second card
/// of a laptop, may be asleep, and asking would keep it awake.
fn cards(drm: &Path) -> Vec<PathBuf> {
    let Ok(all) = std::fs::read_dir(drm) else { return Vec::new() };
    let mut cards: Vec<PathBuf> = all
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (card, _connector) = name.split_once('-')?;
            let on = std::fs::read_to_string(e.path().join("status")).is_ok_and(|s| s.trim() == "connected");
            (on && card.starts_with("card")).then(|| drm.join(card).join("device"))
        })
        .collect();
    cards.sort();
    cards.dedup();
    cards
}

struct Gpus {
    nvidia: Option<Nvml>,
    /// NVIDIA's library was looked for; it is not looked for twice.
    tried: bool,
}

impl Gpus {
    fn new() -> Self {
        Gpus { nvidia: None, tried: false }
    }

    /// Per cent of the busiest card, or None where the driver does not say (Intel).
    fn load(&mut self) -> Option<u32> {
        cards(Path::new("/sys/class/drm")).iter().filter_map(|c| self.one(c)).max()
    }

    fn one(&mut self, card: &Path) -> Option<u32> {
        if let Ok(text) = std::fs::read_to_string(card.join("gpu_busy_percent")) {
            return text.trim().parse().ok().filter(|p| *p <= 100);
        }
        if std::fs::read_to_string(card.join("vendor")).ok()?.trim() != "0x10de" {
            return None;
        }
        if !self.tried {
            self.tried = true;
            self.nvidia = Nvml::open();
        }
        let address = card.canonicalize().ok()?;
        self.nvidia.as_ref()?.load(address.file_name()?.to_str()?)
    }
}

type Init = unsafe extern "C" fn() -> libc::c_int;
type ByAddress = unsafe extern "C" fn(*const libc::c_char, *mut *mut libc::c_void) -> libc::c_int;
/// Fills in two numbers: per cent of the card and of its memory bus.
type Utilization = unsafe extern "C" fn(*mut libc::c_void, *mut [libc::c_uint; 2]) -> libc::c_int;

/// NVIDIA's own library, which comes with the driver.
struct Nvml {
    by_address: ByAddress,
    utilization: Utilization,
}

impl Nvml {
    fn open() -> Option<Self> {
        // SAFETY: the names and signatures are those of nvml.h. The library is
        // never closed, so the functions stay valid while the program runs.
        unsafe {
            let library = libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), libc::RTLD_NOW);
            if library.is_null() {
                return None;
            }
            let find = |name: &std::ffi::CStr| Some(libc::dlsym(library, name.as_ptr())).filter(|f| !f.is_null());
            let init = std::mem::transmute::<*mut libc::c_void, Init>(find(c"nvmlInit_v2")?);
            let nvml = Nvml {
                by_address: std::mem::transmute::<*mut libc::c_void, ByAddress>(find(c"nvmlDeviceGetHandleByPciBusId_v2")?),
                utilization: std::mem::transmute::<*mut libc::c_void, Utilization>(find(c"nvmlDeviceGetUtilizationRates")?),
            };
            (init() == 0).then_some(nvml)
        }
    }

    fn load(&self, address: &str) -> Option<u32> {
        let address = std::ffi::CString::new(address).ok()?;
        let mut device = std::ptr::null_mut();
        let mut rates = [0; 2];
        // SAFETY: both pointers are to live variables of the type nvml.h asks for,
        // and the device is used only when the library has filled it in.
        let told = unsafe { (self.by_address)(address.as_ptr(), &mut device) == 0 && (self.utilization)(device, &mut rates) == 0 };
        told.then_some(rates[0]).filter(|p| *p <= 100)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_is_the_busy_part_of_the_time_between() {
        let old = ticks("cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0 0 0\nintr 5 6\n");
        let new = ticks("cpu  150 0 100 930 20 0 0 0 0 0\ncpu0 100 0 50 440 10 0 0 0 0 0\ncpu1 50 0 50 490 10 0 0 0 0 0\nintr 5 6\n");
        let v = numbers(&old, &new, Some((1, 4)), None);
        assert_eq!(v, json!({"cpu": 25, "cores": [50, 0], "memory": {"used": 1, "total": 4}, "gpu": null}));
        // A processor that was just switched on, and one without any time passed.
        assert_eq!(numbers(&old[..2].to_vec(), &old, None, Some(7)), json!({"cpu": null, "cores": [null, null], "memory": null, "gpu": 7}));
    }

    #[test]
    fn memory_in_use_leaves_out_what_can_be_freed() {
        assert_eq!(memory("MemTotal:  1000 kB\nMemFree:  10 kB\nMemAvailable:  600 kB\n"), Some((400 * 1024, 1000 * 1024)));
        assert_eq!(memory("MemTotal: 1000 kB\n"), None);
    }

    #[test]
    fn only_cards_with_a_screen_are_asked() {
        let drm = std::env::temp_dir().join(format!("wallkiln-drm-{}", std::process::id()));
        for (connector, status) in [("card0-eDP-1", "connected"), ("card0-DP-1", "connected"), ("card1-DP-2", "disconnected")] {
            std::fs::create_dir_all(drm.join(connector)).unwrap();
            std::fs::write(drm.join(connector).join("status"), format!("{status}\n")).unwrap();
        }
        let found = cards(&drm);
        std::fs::remove_dir_all(&drm).unwrap();
        assert_eq!(found, [drm.join("card0/device")]);
    }
}
