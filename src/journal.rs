//! The journal: what every WallKiln process did, in one file, so that a
//! wallpaper that does not show can be traced afterwards.
//!
//! The window, the tray and each `wallkiln run` it starts are separate
//! processes, and the window takes the output of the ones it starts. So each
//! process also appends its lines to `wallkiln.log` in the folder that
//! `wallkiln log` names, marked with its id and its command. The file is
//! started afresh as `wallkiln.log.1` once it passes `LIMIT`.
//!
//! `WALLKILN_LOG` (or `RUST_LOG`) sets how much is written, as for env_logger:
//! `WALLKILN_LOG=debug` for everything.

use std::io::Write;
use std::path::PathBuf;

/// Past this the journal is started afresh, keeping one older file.
const LIMIT: u64 = 2 * 1024 * 1024;

/// The folder of the journal.
pub fn folder() -> PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("wallkiln").join("logs")
}

/// The journal file.
pub fn file() -> PathBuf {
    folder().join("wallkiln.log")
}

/// Lines to stderr as before, and to the journal.
struct Both {
    file: Option<std::fs::File>,
}

impl Write for Both {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let _ = std::io::stderr().write_all(buf);
        if let Some(f) = &mut self.file {
            // One record is one write: lines of processes writing at once do not mix.
            let _ = f.write_all(buf);
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        let _ = std::io::stderr().flush();
        if let Some(f) = &mut self.file {
            let _ = f.flush();
        }
        Ok(())
    }
}

fn open() -> Option<std::fs::File> {
    let path = file();
    std::fs::create_dir_all(path.parent()?).ok()?;
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > LIMIT) {
        let _ = std::fs::rename(&path, path.with_extension("log.1"));
    }
    std::fs::OpenOptions::new().create(true).append(true).open(path).ok()
}

/// The command this process runs, for the journal: `gui`, `tray`, `run`…
fn role() -> String {
    let args: Vec<String> = std::env::args().skip(1).collect();
    args.iter().find(|a| !a.starts_with('-')).cloned().unwrap_or_else(|| "gui".into())
}

/// Start the journal. Call once, first thing.
pub fn init() {
    let env = env_logger::Env::default().filter_or("WALLKILN_LOG", std::env::var("RUST_LOG").unwrap_or_else(|_| "wallkiln=info".into()));
    let (pid, role) = (std::process::id(), role());
    // Reading the journal is not worth a line in it.
    let file = if role == "log" { None } else { open() };
    let written = file.is_some();
    env_logger::Builder::from_env(env)
        .format(move |out, record| {
            writeln!(
                out,
                "{} {pid:>6} {role:<6} {:<5} {}: {}",
                chrono_like_now(),
                record.level(),
                record.target(),
                record.args()
            )
        })
        .target(env_logger::Target::Pipe(Box::new(Both { file })))
        .init();
    if written {
        let args: Vec<String> = std::env::args().skip(1).collect();
        log::info!("start: wallkiln {} {}", env!("CARGO_PKG_VERSION"), args.join(" "));
    }
}

/// Local time as `2026-12-24 22:13:11.123`, without another crate.
fn chrono_like_now() -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    let (secs, millis) = (now.as_secs() as i64 + offset_seconds(), now.subsec_millis());
    let (days, rest) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    let (y, m, d) = civil(days);
    format!("{y:04}-{m:02}-{d:02} {:02}:{:02}:{:02}.{millis:03}", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// Days since 1970-01-01 as a date (Howard Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// How far local time is from UTC, in seconds.
#[cfg(windows)]
fn offset_seconds() -> i64 {
    use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tz: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    let id = unsafe { GetTimeZoneInformation(&mut tz) };
    let bias = tz.Bias + if id == 2 /* TIME_ZONE_ID_DAYLIGHT */ { tz.DaylightBias } else { tz.StandardBias };
    -i64::from(bias) * 60
}

#[cfg(not(windows))]
fn offset_seconds() -> i64 {
    // `date +%z` gives +hhmm; the journal is still useful in UTC without it.
    std::process::Command::new("date")
        .arg("+%z")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|z| {
            let z = z.trim();
            let sign = if z.starts_with('-') { -1 } else { 1 };
            let digits = z.trim_start_matches(['+', '-']);
            let (h, m) = (digits.get(..2)?.parse::<i64>().ok()?, digits.get(2..4)?.parse::<i64>().ok()?);
            Some(sign * (h * 3600 + m * 60))
        })
        .unwrap_or(0)
}

/// The last `lines` lines of the journal, the older file first if needed.
pub fn tail(lines: usize) -> String {
    let older = std::fs::read_to_string(file().with_extension("log.1")).unwrap_or_default();
    let now = std::fs::read_to_string(file()).unwrap_or_default();
    let all: Vec<&str> = older.lines().chain(now.lines()).collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_become_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_811), (2026, 12, 24));
        assert_eq!(civil(-1), (1969, 12, 31));
    }
}
