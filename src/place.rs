// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! place.rs: where a wallpaper goes, a whole monitor or a part of a divided one, in one number.
//!
//! A whole monitor is its number, as ever. Part 1 of monitor 0 is 100, part 2 is 200; those of monitor 1 are 101
//! and 201. So settings, profiles and the queue keep one kind of number, and the old ones still mean the same.

/// A monitor is divided into no more than this.
pub const MOST: u32 = 4;
const STEP: u32 = 100;

/// `part` counts from 1; 0 is the whole monitor.
pub fn of(screen: u32, part: u32) -> u32 {
    screen + part * STEP
}

pub fn screen(place: u32) -> u32 {
    place % STEP
}

/// From 1; `None` for a whole monitor.
pub fn part(place: u32) -> Option<u32> {
    Some(place / STEP).filter(|p| *p > 0)
}

/// For `wallkiln run`.
pub fn arguments(place: u32) -> Vec<String> {
    let mut all = vec![format!("--screen={}", screen(place))];
    all.extend(part(place).map(|p| format!("--part={p}")));
    all
}

/// Columns and rows of equal parts. 1 x 1 is a monitor that is not divided.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Grid {
    pub columns: u32,
    pub rows: u32,
}

impl Grid {
    pub const WHOLE: Grid = Grid { columns: 1, rows: 1 };

    pub fn parts(self) -> u32 {
        self.columns * self.rows
    }

    /// As the plugin keeps it: "2x1", and nothing for a whole monitor.
    pub fn key(self) -> String {
        if self == Self::WHOLE {
            String::new()
        } else {
            format!("{}x{}", self.columns, self.rows)
        }
    }

    /// What is no grid leaves the monitor whole.
    pub fn read(key: &str) -> Grid {
        let grid = key.split_once('x').and_then(|(c, r)| Some(Grid { columns: c.parse().ok()?, rows: r.parse().ok()? }));
        grid.filter(|g| (1..=MOST).contains(&g.columns) && (1..=MOST).contains(&g.rows) && g.parts() <= MOST).unwrap_or(Self::WHOLE)
    }

    /// The parts of a monitor of this place and size, row by row. Parts.js cuts it the same way.
    pub fn cut(self, [x, y, w, h]: [i32; 4]) -> Vec<[i32; 4]> {
        let at = |whole: i32, i: u32, n: u32| (whole as f64 * i as f64 / n as f64).round() as i32;
        let part = |r: u32, c: u32| {
            let (left, top) = (at(w, c, self.columns), at(h, r, self.rows));
            [x + left, y + top, at(w, c + 1, self.columns) - left, at(h, r + 1, self.rows) - top]
        };
        (0..self.rows).flat_map(|r| (0..self.columns).map(move |c| (r, c))).map(|(r, c)| part(r, c)).collect()
    }

    /// The ways to divide a monitor of this size, the whole one first. Three go along the longer side.
    pub fn choices(wide: bool) -> [Grid; 5] {
        let three = if wide { (3, 1) } else { (1, 3) };
        [(1, 1), (2, 1), (1, 2), three, (2, 2)].map(|(columns, rows)| Grid { columns, rows })
    }
}

/// Which of the old parts each of `count` new ones takes over. They stay where they are, but a wallpaper whose
/// part goes away takes an empty one.
pub fn moved(full: &[bool], count: usize) -> Vec<Option<usize>> {
    let mut new: Vec<Option<usize>> = (0..count).map(|i| (i < full.len() && full[i]).then_some(i)).collect();
    for lost in (count..full.len()).filter(|i| full[*i]) {
        if let Some(free) = new.iter_mut().find(|n| n.is_none()) {
            *free = Some(lost);
        }
    }
    new
}

/// The screens of a setting (silent, mirrored) after the parts of `screen` moved as in `moved`.
pub fn follow(list: &[u32], screen: u32, was: usize, new: &[Option<usize>]) -> Vec<u32> {
    let number = |i: usize, count: usize| of(screen, if count > 1 { i as u32 + 1 } else { 0 });
    let mut all: Vec<u32> = list.iter().copied().filter(|p| self::screen(*p) != screen).collect();
    let kept = new.iter().enumerate().filter(|(_, from)| from.is_some_and(|f| list.contains(&number(f, was))));
    all.extend(kept.map(|(i, _)| number(i, new.len())));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_says_the_screen_and_the_part() {
        assert_eq!((screen(1), part(1)), (1, None));
        assert_eq!((screen(of(1, 2)), part(of(1, 2))), (1, Some(2)));
        assert_eq!(arguments(0), ["--screen=0"]);
        assert_eq!(arguments(of(1, 2)), ["--screen=1", "--part=2"]);
    }

    #[test]
    fn a_grid_is_kept_as_text() {
        for grid in Grid::choices(true).into_iter().chain(Grid::choices(false)) {
            assert_eq!(Grid::read(&grid.key()), grid);
        }
        for wrong in ["", "x", "0x2", "3x2", "4294967295x2", "two"] {
            assert_eq!(Grid::read(wrong), Grid::WHOLE, "{wrong}");
        }
    }

    #[test]
    fn parts_cover_the_monitor_without_gaps() {
        assert_eq!(Grid::read("2x1").cut([1920, 0, 1920, 1080]), [[1920, 0, 960, 1080], [2880, 0, 960, 1080]]);
        for key in ["", "2x1", "1x2", "3x1", "1x3", "2x2"] {
            let parts = Grid::read(key).cut([-5, 7, 1367, 769]);
            assert_eq!(parts.len(), Grid::read(key).parts() as usize);
            assert_eq!(parts.iter().map(|p| p[2] * p[3]).sum::<i32>(), 1367 * 769, "{key}");
        }
    }

    #[test]
    fn wallpapers_stay_or_take_an_empty_part() {
        assert_eq!(moved(&[true], 2), [Some(0), None]);
        assert_eq!(moved(&[true, true, false, true], 2), [Some(0), Some(1)]);
        assert_eq!(moved(&[false, true], 1), [Some(1)]);
        assert_eq!(moved(&[true, false, true], 2), [Some(0), Some(2)]);
        assert_eq!(moved(&[false, false], 1), [None]);
    }

    #[test]
    fn a_silent_screen_stays_silent_when_it_is_divided() {
        // The first part keeps its wallpaper and its silence; the other monitor is not touched.
        assert_eq!(follow(&[0, 1], 0, 1, &moved(&[true], 2)), [1, of(0, 1)]);
        assert_eq!(follow(&[1, of(0, 2)], 0, 2, &moved(&[false, true], 1)), [1, 0]);
        assert!(follow(&[of(0, 2)], 0, 2, &moved(&[true, true], 1)).is_empty());
    }
}
