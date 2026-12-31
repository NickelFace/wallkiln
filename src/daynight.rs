// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! daynight.rs: whether it is day or night, for a playlist that has wallpapers for each.
//!
//! It goes by two times of the day, by the sun, or by whether the system is dark. Nothing asks the network where the
//! user is: the place is what the settings say, or the city of the time zone.

use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum By {
    /// One playlist, day and night.
    #[default]
    Off,
    Clock,
    Sun,
    Theme,
}

/// How day and night are told apart (`[playlist.daynight]` in the settings file).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DayNight {
    pub by: By,
    /// When the day begins and when the night does, as `07:00`.
    #[serde(with = "clock")]
    pub day: u32,
    #[serde(with = "clock")]
    pub night: u32,
    /// Latitude and longitude in degrees, more than 0 in the north and in the east.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub place: Option<[f64; 2]>,
}

impl Default for DayNight {
    fn default() -> Self {
        Self { by: By::Off, day: 7 * 60, night: 19 * 60, place: None }
    }
}

/// Minutes after midnight, written as people do.
pub mod clock {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn text(minutes: u32) -> String {
        format!("{:02}:{:02}", minutes / 60 % 24, minutes % 60)
    }

    pub fn parse(text: &str) -> Option<u32> {
        let (h, m) = text.trim().split_once(':').unwrap_or((text.trim(), "0"));
        let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
        (h < 24 && m < 60).then_some(h * 60 + m)
    }

    pub fn serialize<S: Serializer>(minutes: &u32, to: S) -> Result<S::Ok, S::Error> {
        to.serialize_str(&text(*minutes))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
        let said = String::deserialize(from)?;
        parse(&said).ok_or_else(|| serde::de::Error::custom(format!("\"{said}\" is not a time such as 07:00")))
    }
}

impl DayNight {
    /// Whether it is night now; `None` when day and night are not told apart, or the system does not say.
    pub fn is_night(&self) -> Option<bool> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let minute = || ((now + crate::journal::offset_seconds()).rem_euclid(86_400) / 60) as u32;
        match self.by {
            By::Off => None,
            By::Clock => Some(by_clock(self.day, self.night, minute())),
            // Without a place the clock is better than nothing.
            By::Sun => Some(match self.place.or_else(place_of_time_zone) {
                Some(place) => !sun_is_up(place, now),
                None => by_clock(self.day, self.night, minute()),
            }),
            By::Theme => system_is_dark(),
        }
    }
}

fn by_clock(day: u32, night: u32, now: u32) -> bool {
    if day <= night {
        now < day || now >= night
    } else {
        // The day goes on after midnight.
        now >= night && now < day
    }
}

/// Whether the upper edge of the sun is over the horizon, `now` in seconds of the Unix clock. Good to a minute or two
/// (the low precision formulas of the Astronomical Almanac).
fn sun_is_up([latitude, longitude]: [f64; 2], now: i64) -> bool {
    // Days since noon of 1 January 2000.
    let d = (now - 946_728_000) as f64 / 86_400.0;
    let mean = (280.460 + 0.985_647_4 * d).to_radians();
    let anomaly = (357.528 + 0.985_600_3 * d).to_radians();
    let ecliptic = mean + (1.915 * anomaly.sin() + 0.020 * (2.0 * anomaly).sin()).to_radians();
    let tilt = (23.439 - 0.000_000_4 * d).to_radians();
    let ascension = (tilt.cos() * ecliptic.sin()).atan2(ecliptic.cos());
    let declination = (tilt.sin() * ecliptic.sin()).asin();
    let sidereal = (280.460_618 + 360.985_647_366 * d + longitude).to_radians();
    let hour = sidereal - ascension;
    let latitude = latitude.to_radians();
    let height = (latitude.sin() * declination.sin() + latitude.cos() * declination.cos() * hour.cos()).asin();
    // Half of the sun, and how far the air lifts it.
    height.to_degrees() > -0.833
}

/// Where the city of the computer's time zone is.
#[cfg(target_os = "linux")]
pub fn place_of_time_zone() -> Option<[f64; 2]> {
    let link = std::fs::canonicalize("/etc/localtime").ok()?;
    let zone = std::env::var("TZ").ok().filter(|z| z.contains('/')).unwrap_or_else(|| {
        let path = link.to_string_lossy().into_owned();
        path.split_once("/zoneinfo/").map(|(_, z)| z.to_owned()).unwrap_or_default()
    });
    let table = std::fs::read_to_string("/usr/share/zoneinfo/zone.tab").ok()?;
    place_in(&table, &zone)
}

/// Windows has no table of its zones' cities.
#[cfg(not(target_os = "linux"))]
pub fn place_of_time_zone() -> Option<[f64; 2]> {
    None
}

/// The place of a zone in `zone.tab`: country, `-3352+15113` or with seconds, zone.
#[cfg(any(target_os = "linux", test))]
fn place_in(table: &str, zone: &str) -> Option<[f64; 2]> {
    let line = table.lines().filter(|l| !l.starts_with('#')).find(|l| l.split('\t').nth(2) == Some(zone))?;
    let place = line.split('\t').nth(1)?;
    let middle = 1 + place.get(1..)?.find(['+', '-'])?;
    let degrees = |text: &str, whole: usize| -> Option<f64> {
        let sign = if text.starts_with('-') { -1.0 } else { 1.0 };
        let digits = text.get(1..)?;
        let part = |from: usize, to: usize| digits.get(from..to).map_or(Some(0.0), |p| p.parse::<f64>().ok());
        Some(sign * (part(0, whole)? + part(whole, whole + 2)? / 60.0 + part(whole + 2, whole + 4)? / 3600.0))
    };
    Some([degrees(&place[..middle], 2)?, degrees(&place[middle..], 3)?])
}

/// Whether the user chose dark colours for the system.
#[cfg(target_os = "linux")]
fn system_is_dark() -> Option<bool> {
    let ask = || -> zbus::Result<u32> {
        let bus = zbus::blocking::Connection::session()?;
        let name = "org.freedesktop.portal.Desktop";
        let portal = zbus::blocking::Proxy::new(&bus, name, "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings")?;
        let value: zbus::zvariant::OwnedValue = portal.call("ReadOne", &("org.freedesktop.appearance", "color-scheme"))?;
        Ok(u32::try_from(value)?)
    };
    match ask() {
        // 1 is dark, 2 light, 0 no wish, which is light too.
        Ok(scheme) => Some(scheme == 1),
        Err(e) => {
            log::debug!("the system does not say whether it is dark: {e}");
            None
        }
    }
}

#[cfg(windows)]
fn system_is_dark() -> Option<bool> {
    crate::win::apps_are_light().map(|light| !light)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_tells_day_from_night() {
        let night = |now| by_clock(7 * 60, 19 * 60, now);
        assert!(night(0) && night(419) && !night(420) && !night(1139) && night(1140));
        // Somebody who works at night: the day from 20:00 to 4:00.
        let night = |now| by_clock(20 * 60, 4 * 60, now);
        assert!(!night(0) && night(240) && night(720) && !night(1200));
    }

    #[test]
    fn the_sun_rises_where_it_should() {
        // Sydney, 1 January 2027: the sun rises at 5:48 and sets at 20:09, 11 hours before UTC.
        let sydney = [-33.87, 151.22];
        let midnight = 1_798_761_600 - 11 * 3600;
        let up = |h: i64, m: i64| sun_is_up(sydney, midnight + h * 3600 + m * 60);
        assert!(!up(5, 42) && up(5, 54) && up(13, 0) && up(20, 3) && !up(20, 15));
        // In Tromsø it does not rise at all then.
        assert!((0..24).all(|h| !sun_is_up([69.65, 18.96], midnight + h * 3600)));
    }

    #[test]
    fn the_city_of_a_time_zone_has_a_place() {
        let table = "# comment\nAU\t-3352+15113\tAustralia/Sydney\tNew South Wales\nUS\t+404251-0740023\tAmerica/New_York\n";
        let near = |zone, [a, b]: [f64; 2]| {
            let [x, y] = place_in(table, zone).unwrap();
            assert!((x - a).abs() < 0.01 && (y - b).abs() < 0.01, "{x} {y}");
        };
        near("Australia/Sydney", [-33.87, 151.22]);
        near("America/New_York", [40.71, -74.01]);
        assert_eq!(place_in(table, "Etc/UTC"), None);
    }

    #[test]
    fn times_are_written_as_people_do() {
        let it: DayNight = toml::from_str("by = \"clock\"\nday = \"6:30\"\n").unwrap();
        assert_eq!((it.by, it.day, it.night), (By::Clock, 390, 1140));
        let text = toml::to_string(&it).unwrap();
        assert!(text.contains("day = \"06:30\""), "{text}");
        assert!(toml::from_str::<DayNight>("day = \"25:00\"").is_err());
    }
}
