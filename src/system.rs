// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! system.rs — how busy the computer is, for web wallpapers that show it.
//!
//! A page has no way to ask for it, and needs none: WallKiln reads /proc and
//! the graphics driver itself and hands the page nothing but these numbers.

use crate::load::{pace, processors, Battery, Counts, Disk, Network, Numbers, Share, EVERY, FIRST};
use serde_json::json;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Write the numbers for the live module, a line of JSON every time, until
/// nobody reads them.
pub fn tell() -> anyhow::Result<()> {
    let mut out = std::io::stdout().lock();
    let mut gpus = Gpus::new();
    let warm = processor_sensors(Path::new("/sys/class/hwmon"));
    let home = dirs::home_dir().unwrap_or_else(|| "/".into());
    let mut last = Growing::read()?;
    let mut wait = FIRST;
    loop {
        std::thread::sleep(wait);
        wait = EVERY;
        let now = Growing::read()?;
        let time = now.at - last.at;
        let cards = gpus.now();
        let mut value = Numbers {
            cpu_frequency: frequency(Path::new("/sys/devices/system/cpu")),
            cpu_temperature: warm.iter().filter_map(|s| degrees(s)).max(),
            memory: memory(&std::fs::read_to_string("/proc/meminfo")?),
            gpu: cards.iter().filter_map(|c| c.load).max(),
            gpu_memory: cards.iter().filter_map(|c| c.memory).max_by_key(|m| m.total),
            gpu_temperature: cards.iter().filter_map(|c| c.temperature).max(),
            network: pace(&last.network, &now.network, time).map(|(received, sent)| Network { received, sent }),
            disk: pace(&last.disks, &now.disks, time).map(|(read, written)| Disk { read, written }),
            storage: storage(&home),
            battery: battery(Path::new("/sys/class/power_supply")),
            uptime: std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split('.').next()?.parse().ok()),
            ..Default::default()
        };
        processors(&mut value, &last.ticks, &now.ticks);
        last = now;
        let line = json!({"event": "system", "value": value});
        if writeln!(out, "{line}").and_then(|()| out.flush()).is_err() {
            return Ok(());
        }
    }
}

/// The counts that only grow, at one moment.
struct Growing {
    at: Instant,
    ticks: Counts,
    network: Counts,
    disks: Counts,
}

impl Growing {
    fn read() -> std::io::Result<Self> {
        Ok(Growing {
            at: Instant::now(),
            ticks: ticks(&std::fs::read_to_string("/proc/stat")?),
            network: network(Path::new("/sys/class/net")),
            disks: disks(Path::new("/sys/block")),
        })
    }
}

/// The number in a file of the kernel.
fn number<T: std::str::FromStr>(file: &Path) -> Option<T> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}

/// What lies in a folder of /sys.
fn entries(folder: &Path) -> impl Iterator<Item = (String, PathBuf)> {
    let all = std::fs::read_dir(folder).into_iter().flatten().flatten();
    all.filter_map(|e| Some((e.file_name().into_string().ok()?, e.path())))
}

/// Bytes received and sent by every real network card. What goes through a VPN
/// or a bridge goes through a card as well, and would count twice.
fn network(net: &Path) -> Counts {
    entries(net)
        .filter(|(_, at)| at.join("device").exists())
        .filter_map(|(name, at)| Some((name, number(&at.join("statistics/rx_bytes"))?, number(&at.join("statistics/tx_bytes"))?)))
        .collect()
}

/// Bytes read from and written to every real drive; encrypted and loop
/// devices lie on top of one.
fn disks(block: &Path) -> Counts {
    entries(block)
        .filter(|(_, at)| at.join("device").exists())
        .filter_map(|(name, at)| {
            let stat = std::fs::read_to_string(at.join("stat")).ok()?;
            let field = |n: usize| stat.split_whitespace().nth(n)?.parse::<u64>().ok();
            // Sectors of 512 bytes, whatever the drive's own are.
            Some((name, field(2)? * 512, field(6)? * 512))
        })
        .collect()
}

/// What the cores run at on average, in MHz.
fn frequency(cpu: &Path) -> Option<u64> {
    let all: Vec<u64> = entries(cpu).filter_map(|(_, at)| number(&at.join("cpufreq/scaling_cur_freq"))).collect();
    (!all.is_empty()).then(|| all.iter().sum::<u64>() / all.len() as u64 / 1000)
}

/// The files with the temperature of the processors, one for each.
fn processor_sensors(hwmon: &Path) -> Vec<PathBuf> {
    const OF_PROCESSORS: [&str; 4] = ["coretemp", "k10temp", "zenpower", "cpu_thermal"];
    entries(hwmon)
        .filter(|(_, at)| std::fs::read_to_string(at.join("name")).is_ok_and(|n| OF_PROCESSORS.contains(&n.trim())))
        .map(|(_, at)| at.join("temp1_input"))
        .collect()
}

/// Degrees Celsius from a file that has thousandths of them.
fn degrees(file: &Path) -> Option<u32> {
    let thousandths: i64 = number(file)?;
    u32::try_from((thousandths + 500) / 1000).ok().filter(|t| *t > 0)
}

/// How full the drive with this folder is.
fn storage(folder: &Path) -> Option<Share> {
    use std::os::unix::ffi::OsStrExt;
    let folder = std::ffi::CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: the path ends in a zero, and the numbers go to a live variable of the right type.
    let found = unsafe {
        let mut found: libc::statvfs = std::mem::zeroed();
        (libc::statvfs(folder.as_ptr(), &mut found) == 0).then_some(found)?
    };
    let total = found.f_blocks as u64 * found.f_frsize as u64;
    // What is free for the user, as file managers show it.
    let free = found.f_bavail as u64 * found.f_frsize as u64;
    (total > 0).then(|| Share { used: total.saturating_sub(free), total })
}

/// The computer's own battery, not that of a mouse. Two count as one, half each.
fn battery(supply: &Path) -> Option<Battery> {
    let word = |at: &Path, file: &str| std::fs::read_to_string(at.join(file)).unwrap_or_default().trim().to_owned();
    let all: Vec<(u32, bool)> = entries(supply)
        .filter(|(_, at)| word(at, "type") == "Battery" && word(at, "scope") != "Device")
        .filter_map(|(_, at)| Some((number(&at.join("capacity"))?, word(&at, "status") == "Charging")))
        .collect();
    let level = all.iter().map(|b| b.0).sum::<u32>().checked_div(all.len() as u32)?;
    Some(Battery { level: level.min(100), charging: all.iter().any(|b| b.1) })
}

/// The `cpu` lines of /proc/stat: the first is all processors together.
fn ticks(stat: &str) -> Counts {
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

/// Bytes in use and bytes there are, from /proc/meminfo.
fn memory(info: &str) -> Option<Share> {
    let field = |name: &str| {
        let line = info.lines().find_map(|l| l.strip_prefix(name)?.strip_prefix(':'))?;
        line.split_whitespace().next()?.parse::<u64>().ok().map(|kib| kib * 1024)
    };
    let total = field("MemTotal")?;
    Some(Share { used: total.saturating_sub(field("MemAvailable")?), total })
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

pub(crate) struct Gpus {
    nvidia: Option<Nvml>,
    /// NVIDIA's library was looked for; it is not looked for twice.
    tried: bool,
}

impl Gpus {
    pub(crate) fn new() -> Self {
        Gpus { nvidia: None, tried: false }
    }

    /// Per cent of what the busiest card can do: one that is busy at a low clock has strength left.
    pub(crate) fn strain(&mut self) -> u32 {
        self.now().iter().filter_map(|c| Some(c.load? * c.clock.unwrap_or(100) / 100)).max().unwrap_or(0)
    }

    fn now(&mut self) -> Vec<Card> {
        cards(Path::new("/sys/class/drm")).iter().map(|c| self.one(c)).collect()
    }

    fn one(&mut self, card: &Path) -> Card {
        if std::fs::read_to_string(card.join("vendor")).is_ok_and(|v| v.trim() == "0x10de") {
            return self.nvidia(card).unwrap_or_default();
        }
        let memory = || Some(Share { used: number(&card.join("mem_info_vram_used"))?, total: number(&card.join("mem_info_vram_total"))? });
        Card {
            load: number(&card.join("gpu_busy_percent")).filter(|p| *p <= 100),
            memory: memory().filter(|m| m.total > 0),
            temperature: entries(&card.join("hwmon")).find_map(|(_, at)| degrees(&at.join("temp1_input"))),
            clock: None,
        }
    }

    fn nvidia(&mut self, card: &Path) -> Option<Card> {
        if !self.tried {
            self.tried = true;
            self.nvidia = Nvml::open();
        }
        let address = card.canonicalize().ok()?;
        self.nvidia.as_ref()?.now(address.file_name()?.to_str()?)
    }
}

/// What a graphics card tells; what its driver leaves out is None.
#[derive(Default)]
struct Card {
    load: Option<u32>,
    memory: Option<Share>,
    temperature: Option<u32>,
    /// Its clock, per cent of the highest.
    clock: Option<u32>,
}

/// All ticks of the processors since the start, and the idle ones.
pub(crate) fn processor_ticks() -> Option<(u64, u64)> {
    let all = ticks(&std::fs::read_to_string("/proc/stat").ok()?);
    all.iter().find(|t| t.0 == "cpu").map(|t| (t.1, t.2))
}

type Init = unsafe extern "C" fn() -> libc::c_int;
type ByAddress = unsafe extern "C" fn(*const libc::c_char, *mut *mut libc::c_void) -> libc::c_int;
/// Fills in two numbers: per cent of the card and of its memory bus.
type Utilization = unsafe extern "C" fn(*mut libc::c_void, *mut [libc::c_uint; 2]) -> libc::c_int;
/// Fills in three numbers: bytes there are, free and in use.
type MemoryInfo = unsafe extern "C" fn(*mut libc::c_void, *mut [libc::c_ulonglong; 3]) -> libc::c_int;
/// The same without what the driver keeps for itself, as `nvidia-smi` shows it. Takes
/// `MEMORY_V2`, fills in after it: bytes there are, kept, free and in use.
type MemoryInfo2 = unsafe extern "C" fn(*mut libc::c_void, *mut [libc::c_ulonglong; 5]) -> libc::c_int;
/// The size of that structure and its version, as nvml.h puts them together.
const MEMORY_V2: libc::c_ulonglong = 40 | 2 << 24;
/// Degrees Celsius of a sensor; 0 is the chip.
type Temperature = unsafe extern "C" fn(*mut libc::c_void, libc::c_int, *mut libc::c_uint) -> libc::c_int;

/// A clock in MHz; 0 is the one of the graphics.
type Clock = unsafe extern "C" fn(*mut libc::c_void, libc::c_int, *mut libc::c_uint) -> libc::c_int;

/// NVIDIA's own library, which comes with the driver.
struct Nvml {
    by_address: ByAddress,
    utilization: Utilization,
    memory: MemoryInfo,
    /// Drivers before 510 do not have it.
    memory2: Option<MemoryInfo2>,
    temperature: Temperature,
    clock: Clock,
    highest: Clock,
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
                memory: std::mem::transmute::<*mut libc::c_void, MemoryInfo>(find(c"nvmlDeviceGetMemoryInfo")?),
                memory2: find(c"nvmlDeviceGetMemoryInfo_v2").map(|f| std::mem::transmute::<*mut libc::c_void, MemoryInfo2>(f)),
                temperature: std::mem::transmute::<*mut libc::c_void, Temperature>(find(c"nvmlDeviceGetTemperature")?),
                clock: std::mem::transmute::<*mut libc::c_void, Clock>(find(c"nvmlDeviceGetClockInfo")?),
                highest: std::mem::transmute::<*mut libc::c_void, Clock>(find(c"nvmlDeviceGetMaxClockInfo")?),
            };
            (init() == 0).then_some(nvml)
        }
    }

    fn now(&self, address: &str) -> Option<Card> {
        let address = std::ffi::CString::new(address).ok()?;
        let mut device = std::ptr::null_mut();
        let (mut rates, mut memory, mut memory2, mut warm) = ([0; 2], [0; 3], [MEMORY_V2, 0, 0, 0, 0], 0);
        let (mut clock, mut highest) = (0, 0);
        // SAFETY: every pointer is to a live variable of the type nvml.h asks for,
        // and the device is used only when the library has filled it in.
        unsafe {
            if (self.by_address)(address.as_ptr(), &mut device) != 0 {
                return None;
            }
            Some(Card {
                load: ((self.utilization)(device, &mut rates) == 0).then_some(rates[0]).filter(|p| *p <= 100),
                memory: if self.memory2.is_some_and(|f| f(device, &mut memory2) == 0) {
                    Some(Share { used: memory2[4], total: memory2[1] })
                } else {
                    ((self.memory)(device, &mut memory) == 0).then_some(Share { used: memory[2], total: memory[0] })
                },
                temperature: ((self.temperature)(device, 0, &mut warm) == 0).then_some(warm),
                clock: ((self.clock)(device, 0, &mut clock) == 0 && (self.highest)(device, 0, &mut highest) == 0 && highest > 0)
                    .then(|| (clock * 100 / highest).min(100)),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn load_is_the_busy_part_of_the_time_between() {
        let old = ticks("cpu  100 0 100 800 0 0 0 0 0 0\ncpu0 50 0 50 400 0 0 0 0 0 0\ncpu1 50 0 50 400 0 0 0 0 0 0\nintr 5 6\n");
        let new = ticks("cpu  150 0 100 930 20 0 0 0 0 0\ncpu0 100 0 50 440 10 0 0 0 0 0\ncpu1 50 0 50 490 10 0 0 0 0 0\nintr 5 6\n");
        let mut n = Numbers::default();
        processors(&mut n, &old, &new);
        assert_eq!((n.cpu, n.cores), (Some(25), vec![Some(50), Some(0)]));
        // A processor that was just switched on, and one without any time passed.
        let mut n = Numbers::default();
        processors(&mut n, &old[..2].to_vec(), &old);
        assert_eq!((n.cpu, n.cores), (None, vec![None, None]));
    }

    #[test]
    fn memory_in_use_leaves_out_what_can_be_freed() {
        assert_eq!(
            memory("MemTotal:  1000 kB\nMemFree:  10 kB\nMemAvailable:  600 kB\n"),
            Some(Share { used: 400 * 1024, total: 1000 * 1024 })
        );
        assert_eq!(memory("MemTotal: 1000 kB\n"), None);
    }

    /// A folder like those of /sys, with these files in it.
    fn sys(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("wallkiln-{name}-{}", std::process::id()));
        for (file, text) in files {
            let file = folder.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, format!("{text}\n")).unwrap();
        }
        folder
    }

    #[test]
    fn only_real_cards_and_drives_count() {
        let net = sys(
            "net",
            &[
                ("eth0/device/id", ""),
                ("eth0/statistics/rx_bytes", "700"),
                ("eth0/statistics/tx_bytes", "80"),
                ("wg0/statistics/rx_bytes", "600"),
                ("wg0/statistics/tx_bytes", "70"),
            ],
        );
        let block = sys("block", &[("sda/device/id", ""), ("sda/stat", "5 0 10 1 6 0 4 1 0 0 0"), ("dm-0/stat", "5 0 10 1 6 0 4 1 0 0 0")]);
        let found = (network(&net), disks(&block));
        std::fs::remove_dir_all(&net).unwrap();
        std::fs::remove_dir_all(&block).unwrap();
        assert_eq!(found, (vec![("eth0".to_owned(), 700, 80)], vec![("sda".to_owned(), 5120, 2048)]));
    }

    #[test]
    fn the_battery_is_the_computers_own() {
        let supply = sys(
            "supply",
            &[
                ("AC/type", "Mains"),
                ("BAT0/type", "Battery"),
                ("BAT0/capacity", "81"),
                ("BAT0/status", "Charging"),
                ("mouse/type", "Battery"),
                ("mouse/scope", "Device"),
                ("mouse/capacity", "5"),
            ],
        );
        let found = battery(&supply);
        std::fs::remove_dir_all(&supply).unwrap();
        assert_eq!(found, Some(Battery { level: 81, charging: true }));
        assert_eq!(battery(&supply), None);
    }

    #[test]
    fn the_processor_is_found_among_the_sensors() {
        let hwmon = sys("hwmon", &[("hwmon0/name", "nct6798"), ("hwmon1/name", "k10temp"), ("hwmon1/temp1_input", "51375")]);
        let warm: Vec<_> = processor_sensors(&hwmon).iter().map(|s| degrees(s)).collect();
        std::fs::remove_dir_all(&hwmon).unwrap();
        assert_eq!(warm, [Some(51)]);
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
