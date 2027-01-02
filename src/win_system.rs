// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! win_system.rs — how busy the computer is on Windows, for web wallpapers that show it.
//!
//! The processors, the memory and the network are asked of Windows itself, the
//! graphics card and the drives of the performance counters Task Manager reads.

use crate::load::{pace, processors, Battery, Counts, Disk, Network, Numbers, Share, EVERY, FIRST};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Write;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows_sys::Wdk::System::SystemInformation::{NtQuerySystemInformation, SystemProcessorPerformanceInformation};
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION;

/// Numbers and when they were read, which tells a page's last ones from new ones.
type Reading = Option<(Instant, Value)>;

/// Reads the load from a thread of its own, until dropped: the counters of the
/// graphics card can take longer than a picture may wait.
pub struct Load {
    now: Arc<Mutex<Reading>>,
    /// Dropped with this, which wakes the thread and ends it.
    _stop: Sender<()>,
}

impl Load {
    pub fn start() -> Self {
        let now = Arc::new(Mutex::new(None));
        let shared = now.clone();
        let (_stop, stopped) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            follow(&stopped, |value| {
                if let Ok(mut now) = shared.lock() {
                    *now = Some((Instant::now(), value));
                }
                true
            })
        });
        Load { now, _stop }
    }

    pub fn now(&self) -> Reading {
        self.now.lock().ok()?.clone()
    }
}

/// Write the numbers, a line of JSON every time, until nobody reads them.
pub fn tell() -> anyhow::Result<()> {
    let mut out = std::io::stdout().lock();
    let (_stop, stopped) = std::sync::mpsc::channel();
    follow(&stopped, |value| {
        let line = json!({"event": "system", "value": value});
        writeln!(out, "{line}").and_then(|()| out.flush()).is_ok()
    });
    Ok(())
}

/// Hand over the numbers until `hear` says no or the other end of `stopped` is gone.
fn follow(stopped: &Receiver<()>, mut hear: impl FnMut(Value) -> bool) {
    let counters = Counters::open();
    let card = Card::largest();
    let home = dirs::home_dir().unwrap_or_else(|| "C:\\".into());
    let read = || (Instant::now(), ticks(), network());
    let mut last = read();
    let mut wait = FIRST;
    while let Err(RecvTimeoutError::Timeout) = stopped.recv_timeout(wait) {
        wait = EVERY;
        let now = read();
        let mut value = Numbers {
            memory: memory(),
            gpu_temperature: card.as_ref().and_then(Card::temperature),
            network: pace(&last.2, &now.2, now.0 - last.0).map(|(received, sent)| Network { received, sent }),
            storage: storage(&home),
            battery: battery(),
            // SAFETY: takes nothing and cannot fail.
            uptime: Some(unsafe { GetTickCount64() } / 1000),
            ..Default::default()
        };
        processors(&mut value, &last.1, &now.1);
        if let Some(c) = &counters {
            c.fill_in(&mut value, card.as_ref());
        }
        last = now;
        if !hear(json!(value)) {
            return;
        }
    }
}

/// All processors together, then each. With more than 64 of them Windows
/// tells only of the group this program runs in.
fn ticks() -> Counts {
    const MOST: usize = 64;
    // SAFETY: the structure is plain numbers, for which zero is a value.
    let mut found: [SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION; MOST] = unsafe { std::mem::zeroed() };
    let mut size = 0;
    // SAFETY: Windows writes at most the length it is given and says how much it wrote.
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            found.as_mut_ptr().cast(),
            std::mem::size_of_val(&found) as u32,
            &mut size,
        )
    };
    if status < 0 {
        return Vec::new();
    }
    let count = size as usize / std::mem::size_of::<SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION>();
    // The time in the kernel has the idle time in it.
    let times = found[..count.min(MOST)].iter().map(|p| ((p.KernelTime + p.UserTime) as u64, p.IdleTime as u64));
    together(times)
}

/// Name the processors as Linux does, with their sum in front.
fn together(times: impl Iterator<Item = (u64, u64)>) -> Counts {
    let mut all: Counts = vec![("cpu".into(), 0, 0)];
    for (i, (total, idle)) in times.enumerate() {
        all[0].1 += total;
        all[0].2 += idle;
        all.push((format!("cpu{i}"), total, idle));
    }
    all
}

fn memory() -> Option<Share> {
    // SAFETY: plain numbers; Windows wants the length filled in and writes no more than that.
    unsafe {
        let mut status: MEMORYSTATUSEX = std::mem::zeroed();
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (GlobalMemoryStatusEx(&mut status) != 0)
            .then(|| Share { used: status.ullTotalPhys.saturating_sub(status.ullAvailPhys), total: status.ullTotalPhys })
    }
}

/// Bytes received and sent by every real network card. What goes through a VPN
/// goes through a card as well, and Windows' filters repeat the card they lie on.
fn network() -> Counts {
    use windows_sys::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2};
    const HARDWARE: u8 = 1;
    const FILTER: u8 = 2;
    let mut table = std::ptr::null_mut();
    // SAFETY: Windows makes the table, which has as many rows as it says and is
    // given back once they are read.
    unsafe {
        if GetIfTable2(&mut table) != 0 || table.is_null() {
            return Vec::new();
        }
        let first = std::ptr::addr_of!((*table).Table).cast::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_IF_ROW2>();
        let rows = std::slice::from_raw_parts(first, (*table).NumEntries as usize);
        let cards = rows.iter().filter(|r| r.InterfaceAndOperStatusFlags._bitfield & (HARDWARE | FILTER) == HARDWARE);
        let found = cards.map(|r| (r.InterfaceIndex.to_string(), r.InOctets, r.OutOctets)).collect();
        FreeMibTable(table.cast());
        found
    }
}

/// How full the drive with this folder is.
fn storage(folder: &std::path::Path) -> Option<Share> {
    use std::os::windows::ffi::OsStrExt;
    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total) = (0, 0);
    // SAFETY: the path ends in a zero, and the numbers go to live variables.
    let told = unsafe {
        windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(folder.as_ptr(), &mut free, &mut total, std::ptr::null_mut()) != 0
    };
    (told && total > 0).then(|| Share { used: total.saturating_sub(free), total })
}

fn battery() -> Option<Battery> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: plain numbers, which Windows fills in.
    let status = unsafe {
        let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
        (GetSystemPowerStatus(&mut status) != 0).then_some(status)?
    };
    battery_of(status.BatteryFlag, status.BatteryLifePercent)
}

fn battery_of(flags: u8, level: u8) -> Option<Battery> {
    const CHARGING: u8 = 8;
    const NONE: u8 = 128;
    const UNKNOWN: u8 = 255;
    let there = flags != UNKNOWN && flags & NONE == 0 && level <= 100;
    there.then_some(Battery { level: level.into(), charging: flags & CHARGING != 0 })
}

/// The graphics card with the most memory of its own.
struct Card {
    luid: windows_sys::Win32::Foundation::LUID,
    memory: u64,
    /// What it may take of the computer's memory; 0 for a card that works with its own.
    shared: u64,
}

/// A card that is part of the processor has next to no memory of its own, and keeps
/// its pictures in the computer's: 128 MB with Intel, where nothing is ever in use.
fn lent(own: u64, shared: u64) -> u64 {
    const LITTLE: u64 = 512 << 20;
    if own < LITTLE {
        shared
    } else {
        0
    }
}

impl Card {
    fn largest() -> Option<Self> {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
        // SAFETY: COM calls on objects that live as long as they are used.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            (0..)
                .map_while(|i| factory.EnumAdapters1(i).ok())
                .filter_map(|a| a.GetDesc1().ok())
                .filter(|d| d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 == 0)
                .map(|d| Card {
                    luid: windows_sys::Win32::Foundation::LUID { LowPart: d.AdapterLuid.LowPart, HighPart: d.AdapterLuid.HighPart },
                    memory: d.DedicatedVideoMemory as u64,
                    shared: lent(d.DedicatedVideoMemory as u64, d.SharedSystemMemory as u64),
                })
                .max_by_key(|c| c.memory)
        }
    }

    /// The card as the names of the counters have it.
    fn name(&self) -> String {
        format!("luid_0x{:08X}_0x{:08X}", self.luid.HighPart, self.luid.LowPart)
    }

    /// Degrees Celsius, from where Task Manager has them (Windows 10 2004 and
    /// newer). Cards that are part of the processor say nothing.
    fn temperature(&self) -> Option<u32> {
        use windows_sys::Wdk::Graphics::Direct3D::*;
        // SAFETY: plain structures; Windows writes the answer into `data`, whose
        // length it is told, and the card opened here is closed again.
        unsafe {
            let mut open = D3DKMT_OPENADAPTERFROMLUID { AdapterLuid: self.luid, hAdapter: 0 };
            if D3DKMTOpenAdapterFromLuid(&mut open) != 0 {
                return None;
            }
            let mut data: D3DKMT_ADAPTER_PERFDATA = std::mem::zeroed();
            let mut query = D3DKMT_QUERYADAPTERINFO {
                hAdapter: open.hAdapter,
                Type: KMTQAITYPE_ADAPTERPERFDATA,
                pPrivateDriverData: std::ptr::addr_of_mut!(data).cast(),
                PrivateDriverDataSize: std::mem::size_of::<D3DKMT_ADAPTER_PERFDATA>() as u32,
            };
            let told = D3DKMTQueryAdapterInfo(&mut query) == 0;
            D3DKMTCloseAdapter(&D3DKMT_CLOSEADAPTER { hAdapter: open.hAdapter });
            // In tenths of a degree.
            (told && data.Temperature > 0).then(|| (data.Temperature + 5) / 10)
        }
    }
}

/// From pdhmsg.h, for what windows-sys leaves out: a load over 100 stays as it is.
const PDH_FMT_NOCAP100: PDH_FMT = 0x8000;

/// Performance counters of Windows, all read at the same moment.
struct Counters {
    query: isize,
    /// How busy each part of each card is, for every program (Windows 10 1709 and newer).
    gpu: Option<isize>,
    /// Bytes in use of each card's own memory, and of the computer's.
    gpu_memory: Option<isize>,
    gpu_shared: Option<isize>,
    read: Option<isize>,
    written: Option<isize>,
    /// What the processor is made for, in MHz, and what per cent of that it runs at.
    frequency: Option<isize>,
    performance: Option<isize>,
}

impl Counters {
    fn open() -> Option<Self> {
        let mut query = 0;
        // SAFETY: the handle goes to a live variable; `drop` closes it.
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != 0 {
            return None;
        }
        let mut all = Counters {
            query,
            gpu: None,
            gpu_memory: None,
            gpu_shared: None,
            read: None,
            written: None,
            frequency: None,
            performance: None,
        };
        all.gpu = all.add(r"\GPU Engine(*)\Utilization Percentage");
        all.gpu_memory = all.add(r"\GPU Adapter Memory(*)\Dedicated Usage");
        all.gpu_shared = all.add(r"\GPU Adapter Memory(*)\Shared Usage");
        all.read = all.add(r"\PhysicalDisk(_Total)\Disk Read Bytes/sec");
        all.written = all.add(r"\PhysicalDisk(_Total)\Disk Write Bytes/sec");
        all.frequency = all.add(r"\Processor Information(_Total)\Processor Frequency");
        all.performance = all.add(r"\Processor Information(_Total)\% Processor Performance");
        // Some are a difference between two moments: this is the first.
        all.collect();
        Some(all)
    }

    fn add(&self, path: &str) -> Option<isize> {
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let mut counter = 0;
        // SAFETY: an open query, a path that ends in a zero, a live variable for the handle.
        let status = unsafe { PdhAddEnglishCounterW(self.query, wide.as_ptr(), 0, &mut counter) };
        if status != 0 {
            log::info!("Windows has no counter {path} ({status:#x})");
        }
        (status == 0).then_some(counter)
    }

    fn collect(&self) -> bool {
        // SAFETY: an open query.
        unsafe { PdhCollectQueryData(self.query) == 0 }
    }

    fn fill_in(&self, numbers: &mut Numbers, card: Option<&Card>) {
        if !self.collect() {
            return;
        }
        numbers.gpu = self.gpu.and_then(|c| busiest(self.each(c).into_iter()));
        numbers.gpu_memory = card.and_then(|card| {
            let mut used = self.each(self.gpu_memory?);
            if card.shared > 0 {
                used.extend(self.each(self.gpu_shared?));
            }
            memory_of(&card.name(), card.memory + card.shared, &used)
        });
        let one = |c: Option<isize>| c.and_then(|c| self.one(c));
        if let (Some(read), Some(written)) = (one(self.read), one(self.written)) {
            numbers.disk = Some(Disk { read: read as u64, written: written as u64 });
        }
        if let (Some(mhz), Some(part)) = (one(self.frequency), one(self.performance)) {
            numbers.cpu_frequency = Some((mhz * part / 100.0).round() as u64).filter(|f| *f > 0);
        }
    }

    fn one(&self, counter: isize) -> Option<f64> {
        // SAFETY: a counter of this query; the value is plain numbers, read as the kind asked for.
        unsafe {
            let mut value: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
            let told = PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE | PDH_FMT_NOCAP100, std::ptr::null_mut(), &mut value) == 0;
            (told && valid(value.CStatus)).then_some(value.Anonymous.doubleValue)
        }
    }

    /// All that a counter with `(*)` in its path stands for, with their names.
    fn each(&self, counter: isize) -> Vec<(String, f64)> {
        let format = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100;
        let (mut size, mut count) = (0, 0);
        // SAFETY: the first call only asks for the size. The buffer of the second is
        // that long and aligned for the items at its start, whose names point into it.
        unsafe {
            if PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, std::ptr::null_mut()) != PDH_MORE_DATA {
                return Vec::new();
            }
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(counter, format, &mut size, &mut count, items) != 0 {
                return Vec::new();
            }
            let items = std::slice::from_raw_parts(items, count as usize).iter();
            let named = items.filter(|i| valid(i.FmtValue.CStatus)).map(|i| {
                let length = (0..).take_while(|n| *i.szName.add(*n) != 0).count();
                (String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, length)), i.FmtValue.Anonymous.doubleValue)
            });
            named.collect()
        }
    }
}

fn valid(status: u32) -> bool {
    matches!(status, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA)
}

impl Drop for Counters {
    fn drop(&mut self) {
        // SAFETY: opened in `open` and closed only here.
        unsafe { PdhCloseQuery(self.query) };
    }
}

/// The memory of the card with this name, out of the counters of all cards.
fn memory_of(name: &str, total: u64, counters: &[(String, f64)]) -> Option<Share> {
    let of_card = |n: &str| n.get(..name.len()).is_some_and(|start| start.eq_ignore_ascii_case(name));
    let mine: Vec<f64> = counters.iter().filter(|(n, _)| of_card(n)).map(|(_, used)| *used).collect();
    (total > 0 && !mine.is_empty()).then(|| Share { used: (mine.iter().sum::<f64>() as u64).min(total), total })
}

/// Every program has a counter of its own for every part of a card, such as
/// `pid_840_luid_0x00000000_0x0000C2F5_phys_0_eng_0_engtype_3D`: the programs
/// add up, the parts work side by side.
fn busiest(counters: impl Iterator<Item = (String, f64)>) -> Option<u32> {
    let mut parts: HashMap<String, f64> = HashMap::new();
    for (name, load) in counters {
        let part = name.find("luid_").map_or(name.as_str(), |at| &name[at..]);
        *parts.entry(part.to_owned()).or_default() += load;
    }
    parts.into_values().reduce(f64::max).map(|most| most.round().clamp(0.0, 100.0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn programs_add_up_and_the_busiest_part_counts() {
        let counter = |name: &str, load| (name.to_owned(), load);
        let all = [
            counter("pid_1_luid_0x0_0xA_phys_0_eng_0_engtype_3D", 20.0),
            counter("pid_22_luid_0x0_0xA_phys_0_eng_0_engtype_3D", 15.4),
            counter("pid_1_luid_0x0_0xA_phys_0_eng_1_engtype_VideoDecode", 30.0),
            counter("pid_1_luid_0x0_0xB_phys_0_eng_0_engtype_3D", 5.0),
        ];
        assert_eq!(busiest(all.into_iter()), Some(35));
        assert_eq!(busiest([counter("pid_1_luid_0x0_0xA_phys_0_eng_0_engtype_3D", 130.0)].into_iter()), Some(100));
        assert_eq!(busiest(std::iter::empty()), None);
    }

    #[test]
    fn processors_come_with_their_sum_in_front() {
        let all = together([(100, 40), (100, 60)].into_iter());
        assert_eq!(all, [("cpu".into(), 200, 100), ("cpu0".into(), 100, 40), ("cpu1".into(), 100, 60)]);
    }

    #[test]
    fn memory_is_that_of_the_card() {
        let all = [("luid_0x00000000_0x0000C2F5_phys_0".to_owned(), 300.0), ("luid_0x00000000_0x0000AAAA_phys_0".to_owned(), 7.0)];
        assert_eq!(memory_of("luid_0x00000000_0x0000c2f5", 1000, &all), Some(Share { used: 300, total: 1000 }));
        assert_eq!(memory_of("luid_0x00000000_0x00000001", 1000, &all), None);
    }

    #[test]
    fn a_card_in_the_processor_uses_the_computers_memory() {
        const MB: u64 = 1 << 20;
        assert_eq!(lent(128 * MB, 8000 * MB), 8000 * MB);
        assert_eq!(lent(8000 * MB, 16000 * MB), 0);
        // Both counters have the same names, and add up.
        let both = [("luid_0x00000000_0x0000C2F5_phys_0".to_owned(), 0.0), ("luid_0x00000000_0x0000C2F5_phys_0".to_owned(), 300.0)];
        assert_eq!(memory_of("luid_0x00000000_0x0000c2f5", 1000, &both), Some(Share { used: 300, total: 1000 }));
    }

    #[test]
    fn a_computer_without_a_battery_has_none() {
        assert_eq!(battery_of(128, 255), None);
        assert_eq!(battery_of(255, 255), None);
        assert_eq!(battery_of(8, 60), Some(Battery { level: 60, charging: true }));
        assert_eq!(battery_of(1, 90), Some(Battery { level: 90, charging: false }));
    }

    /// A computer that runs tests may have no graphics card, but it has
    /// processors and drives. Wine does not know these counters.
    #[test]
    fn counters_of_windows_are_read() {
        let mut counters = Counters::open().unwrap();
        counters.gpu = counters.add(r"\Processor(*)\% Processor Time");
        assert!(counters.collect());
        std::thread::sleep(FIRST);
        let mut n = Numbers::default();
        counters.fill_in(&mut n, None);
        assert!(n.gpu.is_some_and(|most| most <= 100), "{n:?}");
        assert!(n.disk.is_some() && n.cpu_frequency.is_some(), "{n:?}");
    }

    #[test]
    fn windows_tells_of_processors_and_memory() {
        assert!(ticks().len() > 1);
        let memory = memory().unwrap();
        assert!(memory.used > 0 && memory.used <= memory.total);
        let home = storage(&std::env::temp_dir()).unwrap();
        assert!(home.used <= home.total);
    }
}
