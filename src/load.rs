// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! load.rs — what a web wallpaper is told about how busy the computer is.
//!
//! Where the counts come from is in system.rs (Linux) and win_system.rs
//! (Windows); a page gets the same numbers from both.

use serde::Serialize;
use std::time::Duration;

pub const EVERY: Duration = Duration::from_secs(1);
/// The first numbers come sooner: a load is a difference between two moments.
pub const FIRST: Duration = Duration::from_millis(500);

/// What the page gets. A number that is not known is null.
#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Numbers {
    /// Per cent, as everything that is busy.
    pub cpu: Option<u64>,
    pub cores: Vec<Option<u64>>,
    /// Of all cores on average, in MHz.
    pub cpu_frequency: Option<u64>,
    /// In degrees Celsius. Windows tells it to no program without a driver of its own.
    pub cpu_temperature: Option<u32>,
    pub memory: Option<Share>,
    pub gpu: Option<u32>,
    pub gpu_memory: Option<Share>,
    pub gpu_temperature: Option<u32>,
    pub network: Option<Network>,
    pub disk: Option<Disk>,
    /// The drive with the user's own folder.
    pub storage: Option<Share>,
    pub battery: Option<Battery>,
    /// Seconds since the computer was started.
    pub uptime: Option<u64>,
}

/// Bytes in use and bytes there are.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
pub struct Share {
    pub used: u64,
    pub total: u64,
}

/// Bytes in a second, of all network cards together.
#[derive(Serialize, Debug, PartialEq)]
pub struct Network {
    pub received: u64,
    pub sent: u64,
}

/// Bytes in a second, of all drives together.
#[derive(Serialize, Debug, PartialEq)]
pub struct Disk {
    pub read: u64,
    pub written: u64,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Battery {
    /// Per cent.
    pub level: u32,
    pub charging: bool,
}

/// Names with two counts that only grow: a processor with all of its ticks and
/// the idle ones, a network card with bytes received and sent.
pub type Counts = Vec<(String, u64, u64)>;

/// Fill in how busy the processors were between two moments. The first of the
/// counts, `cpu`, is all of them together.
pub fn processors(numbers: &mut Numbers, old: &Counts, new: &Counts) {
    let load = |n: &(String, u64, u64)| old.iter().find(|o| o.0 == n.0).and_then(|o| busy(o, n));
    numbers.cpu = new.iter().find(|n| n.0 == "cpu").and_then(load);
    numbers.cores = new.iter().filter(|n| n.0 != "cpu").map(load).collect();
}

/// Per cent busy between two moments. The kernel's idle count may step back.
fn busy(old: &(String, u64, u64), new: &(String, u64, u64)) -> Option<u64> {
    let total = new.1.checked_sub(old.1).filter(|t| *t > 0)?;
    let idle = new.2.saturating_sub(old.2).min(total);
    Some(((total - idle) as f64 * 100.0 / total as f64).round() as u64)
}

/// How much both counts grew in a second, all names together. A name that was
/// not there before, such as a network card just plugged in, waits for the next time.
pub fn pace(old: &Counts, new: &Counts, time: Duration) -> Option<(u64, u64)> {
    if new.is_empty() || time.is_zero() {
        return None;
    }
    let (mut first, mut second) = (0, 0);
    for n in new {
        if let Some(o) = old.iter().find(|o| o.0 == n.0) {
            first += n.1.saturating_sub(o.1);
            second += n.2.saturating_sub(o.2);
        }
    }
    let a_second = |bytes: u64| (bytes as f64 / time.as_secs_f64()).round() as u64;
    Some((a_second(first), a_second(second)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pace_is_of_what_was_there_before() {
        let old = vec![("a".to_owned(), 100, 10), ("b".to_owned(), 500, 500)];
        // `b` began to count anew, `c` has just come.
        let new = vec![("a".to_owned(), 300, 50), ("b".to_owned(), 0, 0), ("c".to_owned(), 9000, 9000)];
        assert_eq!(pace(&old, &new, Duration::from_secs(2)), Some((100, 20)));
        assert_eq!(pace(&old, &Vec::new(), Duration::from_secs(2)), None);
    }

    #[test]
    fn a_page_gets_names_of_javascript_and_null_for_the_unknown() {
        let numbers = Numbers { gpu_memory: Some(Share { used: 1, total: 2 }), ..Default::default() };
        let v = serde_json::to_value(numbers).unwrap();
        assert_eq!(v["gpuMemory"], serde_json::json!({"used": 1, "total": 2}));
        assert!(v.as_object().unwrap().contains_key("cpuTemperature") && v["cpuTemperature"].is_null());
    }
}
