// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! progress.rs — how far a process that renders a scene is.
//!
//! With `WALLKILN_PROGRESS` set the renderer writes "progress 42" lines
//! (`animate::render`), the first one, 0, as it begins. A process that has
//! nothing to render writes none, and then there is nothing to show.

use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
struct Seen {
    percent: u32,
    began: Instant,
    /// When `percent` was reported: between reports the clock goes on.
    at: Instant,
}

#[derive(Clone, Default)]
pub struct Progress(Arc<Mutex<Option<Seen>>>);

impl Progress {
    /// Start `command` and follow what it reports.
    pub fn spawn(command: &mut Command) -> std::io::Result<(Child, Progress)> {
        let mut child = command.env("WALLKILN_PROGRESS", "1").stderr(Stdio::piped()).spawn()?;
        let progress = Progress::default();
        if let Some(stderr) = child.stderr.take() {
            let seen = progress.clone();
            std::thread::spawn(move || {
                use std::io::{BufRead, Write};
                for line in std::io::BufReader::new(stderr).lines().map_while(Result::ok) {
                    match line.strip_prefix("progress ").and_then(|n| n.trim().parse::<u32>().ok()) {
                        Some(n) => seen.report(n.min(100), Instant::now()),
                        // Its messages go where they went before; there may be no console.
                        None => {
                            let _ = writeln!(std::io::stderr(), "{line}");
                        }
                    }
                }
            });
        }
        Ok((child, progress))
    }

    fn report(&self, percent: u32, now: Instant) {
        if let Ok(mut seen) = self.0.lock() {
            let began = seen.map_or(now, |s| s.began);
            *seen = Some(Seen { percent, began, at: now });
        }
    }

    /// The share that is done, 0 to 1; `None` while nothing is being rendered.
    pub fn fraction(&self) -> Option<f32> {
        self.0.lock().ok()?.map(|s| s.percent as f32 / 100.0)
    }

    /// What the bar says: "42% · about 15 s left".
    pub fn text(&self) -> String {
        let Some(seen) = self.0.lock().ok().and_then(|s| *s) else { return String::new() };
        match left(seen, Instant::now()) {
            Some(left) => format!("{}% · {}", seen.percent, in_words(left)),
            None if seen.percent >= 100 => t!("Finishing…").into(),
            None => format!("{}%", seen.percent),
        }
    }
}

/// The time left, were the rest as fast as what is done. The first few percent
/// tell too little.
fn left(seen: Seen, now: Instant) -> Option<Duration> {
    if !(3..100).contains(&seen.percent) {
        return None;
    }
    let rest = (seen.at - seen.began).mul_f32((100 - seen.percent) as f32 / seen.percent as f32);
    Some(rest.saturating_sub(now.saturating_duration_since(seen.at)))
}

fn in_words(left: Duration) -> String {
    match left.as_secs() {
        0..=1 => t!("almost ready").into(),
        s @ 2..=59 => tf!("about {s} s left", s = s),
        s => tf!("about {min} min {s} s left", min = s / 60, s = format!("{:02}", s % 60)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_follows_from_the_time_taken() {
        let began = Instant::now();
        let after = |s: u64| began + Duration::from_secs(s);
        let seen = |percent, s| Seen { percent, began, at: after(s) };
        assert_eq!(left(seen(1, 1), after(1)), None);
        assert_eq!(left(seen(25, 10), after(10)), Some(Duration::from_secs(30)));
        // It goes on counting down until the next report.
        assert_eq!(left(seen(25, 10), after(14)), Some(Duration::from_secs(26)));
        assert_eq!(left(seen(25, 10), after(99)), Some(Duration::ZERO));
        assert_eq!(left(seen(100, 40), after(40)), None);
    }

    #[test]
    fn nothing_is_shown_until_something_is_rendered() {
        let p = Progress::default();
        assert!(p.fraction().is_none() && p.text().is_empty());
        p.report(0, Instant::now());
        assert_eq!((p.fraction(), p.text().as_str()), (Some(0.0), "0%"));
        p.report(100, Instant::now());
        assert_eq!(p.text(), "Finishing…");
        assert_eq!(in_words(Duration::from_secs(75)), "about 1 min 15 s left");
    }
}
