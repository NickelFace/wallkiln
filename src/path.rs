//! Curves that layers, texts and particles follow: a layer with `path`, a list of points with
//! handles (cubic Bézier curves between them).

use crate::we::{plain, vec3};
use serde_json::Value;

type Vec3 = [f32; 3];

/// Straight pieces between two points.
const PIECES: usize = 32;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    places: Vec<Vec3>,
    /// How far along the path each place is.
    far: Vec<f32>,
    pub closed: bool,
}

fn add(a: Vec3, b: Vec3, k: f32) -> Vec3 {
    std::array::from_fn(|i| a[i] + b[i] * k)
}

fn length(a: Vec3) -> f32 {
    a.iter().map(|x| x * x).sum::<f32>().sqrt()
}

impl Path {
    /// `None` when there is no path in `v` or it goes nowhere.
    pub fn of(v: &Value) -> Option<Self> {
        let v = if v["points"].is_array() { v } else { plain(v) };
        let points: Vec<&Value> = v["points"].as_array()?.iter().collect();
        let closed = plain(&v["closed"]).as_bool() == Some(true) && points.len() > 2;
        let at: Vec<Vec3> = points.iter().map(|p| vec3(&p["position"], [0.0; 3])).collect();
        let n = at.len();
        let mode = |i: usize| plain(&points[i]["mode"]).as_i64().unwrap_or(0);
        // Where the way from `a` to `b` leads, and how far.
        let leg = |a: usize, b: usize| {
            let way = add(at[b], at[a], -1.0);
            let long = length(way);
            (long > 1e-6).then(|| (way.map(|x| x / long), long))
        };
        // The way through a point between two others: that of the circle through the three.
        let round = |i: usize| -> Option<Vec3> {
            let ((before, near), (after, far)) = (leg((i + n - 1) % n, i)?, leg(i, (i + 1) % n)?);
            let way: Vec3 = std::array::from_fn(|k| before[k] * far + after[k] * near);
            Some(way.map(|x| x / length(way))).filter(|w| w.iter().all(|x| x.is_finite()))
        };
        // The handles of a point towards the next (`side` 1) or the last one (-1): automatic (mode 0), one that is
        // mirrored (1), two of their own (2), or none (3).
        let handle = |i: usize, side: f32| -> Vec3 {
            let (own, other) = if side > 0.0 { ("outgoing", "incoming") } else { ("incoming", "outgoing") };
            let written = |name: &str| vec3(&points[i][name], [0.0; 3]);
            match mode(i) {
                0 => {}
                1 if own == "incoming" && !points[i][other].is_null() => return written(other).map(|x| -x),
                1 | 2 => return written(own),
                _ => return [0.0; 3],
            }
            let to = if side > 0.0 { (i + 1) % n } else { (i + n - 1) % n };
            let Some((leg, long)) = leg(i, to) else { return [0.0; 3] };
            let inner = |i: usize| closed || i > 0 && i + 1 < n;
            let dot = |a: Vec3, b: Vec3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
            let way = match (inner(i), inner(to)) {
                (true, _) => round(i).map(|w| w.map(|x| x * side)),
                // At an end the arc of the neighbour goes on.
                (false, true) => round(to).map(|w| add(leg.map(|x| x * 2.0 * side * dot(leg, w)), w, -side)),
                _ => None,
            };
            let way = way.unwrap_or(leg);
            // As long as an arc needs it: 2/3 tan(a/2) / sin(a) of the straight way, which it leaves by the angle a.
            let bend = ((1.0 + dot(way, leg)) / 2.0).max(0.1);
            way.map(|x| x * long / (3.0 * bend))
        };
        let mut places = vec![*at.first()?];
        for i in 0..if closed { n } else { n - 1 } {
            let j = (i + 1) % n;
            let (a, d) = (at[i], at[j]);
            let (b, c) = (add(a, handle(i, 1.0), 1.0), add(d, handle(j, -1.0), 1.0));
            for s in 1..=PIECES {
                let t = s as f32 / PIECES as f32;
                let u = 1.0 - t;
                let parts = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                places.push(std::array::from_fn(|k| a[k] * parts[0] + b[k] * parts[1] + c[k] * parts[2] + d[k] * parts[3]));
            }
        }
        Self::through(places, closed)
    }

    fn through(places: Vec<Vec3>, closed: bool) -> Option<Self> {
        let mut sum = 0.0;
        let far: Vec<f32> = (0..places.len())
            .map(|i| {
                sum += if i == 0 { 0.0 } else { length(add(places[i], places[i - 1], -1.0)) };
                sum
            })
            .collect();
        (sum > 1e-4 && sum.is_finite()).then_some(Self { places, far, closed })
    }

    /// The same path seen from elsewhere.
    pub fn map(&self, f: impl Fn(Vec3) -> Vec3) -> Option<Self> {
        Self::through(self.places.iter().map(|p| f(*p)).collect(), self.closed)
    }

    pub fn length(&self) -> f32 {
        *self.far.last().unwrap_or(&0.0)
    }

    /// The place `s` along the path and which way it goes there. An open path goes on straight
    /// beyond its ends, a closed one starts over.
    pub fn at(&self, s: f32) -> (Vec3, Vec3) {
        let s = if self.closed { s.rem_euclid(self.length()) } else { s };
        let i = self.far.partition_point(|f| *f < s).clamp(1, self.places.len() - 1);
        let (a, b) = (self.places[i - 1], self.places[i]);
        let long = self.far[i] - self.far[i - 1];
        if long < 1e-6 {
            // Two points in one place: look a little further back.
            let way = (1..i).rev().map(|k| add(self.places[k], self.places[k - 1], -1.0)).find(|w| length(*w) > 1e-6);
            let way = way.unwrap_or([1.0, 0.0, 0.0]);
            return (a, way.map(|x| x / length(way)));
        }
        let way = add(b, a, -1.0).map(|x| x / long);
        (add(a, way, s - self.far[i - 1]), way)
    }

    /// The nearest place to `p` and which way the path goes there.
    pub fn nearest(&self, p: Vec3) -> (Vec3, Vec3) {
        let mut best = (f32::INFINITY, self.places[0], [1.0, 0.0, 0.0]);
        for pair in self.places.windows(2) {
            let way = add(pair[1], pair[0], -1.0);
            let long = length(way);
            if long < 1e-6 {
                continue;
            }
            let way = way.map(|x| x / long);
            let from = add(p, pair[0], -1.0);
            let on = (from[0] * way[0] + from[1] * way[1] + from[2] * way[2]).clamp(0.0, long);
            let place = add(pair[0], way, on);
            let far = length(add(p, place, -1.0));
            if far < best.0 {
                best = (far, place, way);
            }
        }
        (best.1, best.2)
    }
}

/// How a picture lies along a path (`pathdeformmode`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Lie {
    /// As long as it is, somewhere on the path.
    Fixed,
    /// From the start as far as it has come.
    Stretch,
    /// On the whole path, seen as far as it has come.
    Reveal,
    /// Each letter, or each word, straight in its place.
    Pieces,
}

/// A picture bent along a path.
#[derive(Clone, Copy, Debug)]
pub struct Bend {
    pub lie: Lie,
    pub progress: f32,
    /// How wide across the path and how long along it, in the path's units.
    pub wide: f32,
    pub long: f32,
    pub feather: f32,
    /// Whether it begins and ends its way in full view, and not just beyond the ends of the path.
    pub kept: [bool; 2],
}

/// A point of a bent picture: where it is, its place in the picture, and how much of it is gone.
pub type Corner = (Vec3, [f32; 2], f32);

impl Bend {
    /// Its corners and triangles. `pieces`: where letters or words are in the picture (left, top, right, bottom).
    /// `front`: where it looks at a place.
    pub fn mesh(&self, path: &Path, pieces: &[[f32; 4]], front: impl Fn(Vec3) -> Vec3) -> (Vec<Corner>, Vec<u32>) {
        let (mut corners, mut triangles) = (Vec::new(), Vec::new());
        let whole = path.length();
        let progress = self.progress.clamp(0.0, 1.0);
        // On a closed path it goes around once at most, on an open one what is beyond the ends is cut off.
        let full = if path.closed { self.long.min(whole) } else { self.long };
        // To the left of the way, `across` up.
        let beside = |(p, way): (Vec3, Vec3), across: f32| {
            let side = crate::swarm::cross(front(p), way);
            add(p, side, across / length(side).max(1e-6))
        };
        let mut quad = |four: [Corner; 4]| {
            let first = corners.len() as u32;
            corners.extend(four);
            triangles.extend([0, 1, 2, 2, 1, 3].map(|i| first + i));
        };
        // Where the picture begins. On a closed path the way goes on over its start, and the end of the picture leads.
        let start = if path.closed {
            progress * whole - full
        } else {
            let first = if self.kept[0] { 0.0 } else { -full };
            first + (whole - if self.kept[1] { full } else { 0.0 } - first) * progress
        };
        if self.lie == Lie::Pieces {
            for [left, top, right, bottom] in pieces {
                let (mid, half) = ((left + right) / 2.0 * full, (right - left) / 2.0 * full);
                let s = start + mid;
                // One that does not quite fit is not seen at all.
                let slack = whole * 1e-3;
                if !path.closed && (s - half < -slack || s + half > whole + slack) {
                    continue;
                }
                let (p, way) = path.at(s);
                let corner = |x: f32, v: f32| (beside((add(p, way, x), way), (0.5 - v) * self.wide), x, v);
                quad([(-half, *left, *top), (-half, *left, *bottom), (half, *right, *top), (half, *right, *bottom)].map(|(x, u, v)| {
                    let (place, _, v) = corner(x, v);
                    (place, [u, v], 0.0)
                }));
            }
            return (corners, triangles);
        }
        // Where on the path the whole picture would begin, how long it would be there, and what of it is seen.
        let (begin, long) = match self.lie {
            Lie::Stretch => (0.0, progress * whole),
            Lie::Reveal => (0.0, whole),
            _ => (start, full),
        };
        // The soft edge comes from before the start and goes beyond the end.
        let soft = self.feather.max(0.0);
        let reach = if self.lie == Lie::Reveal { progress * (whole + soft) } else { f32::INFINITY };
        let end = (begin + long).min(reach);
        let (from, to) = if path.closed { (begin, end) } else { (begin.max(0.0), end.min(whole)) };
        if to - from < 1e-3 || long < 1e-3 {
            return (corners, triangles);
        }
        let steps = (((to - from) / whole * 200.0).ceil() as usize).clamp(2, 400);
        let gone = |s: f32| {
            let t = if soft > 0.0 { ((reach - s) / soft).clamp(0.0, 1.0) } else { 1.0 };
            1.0 - t * t * (3.0 - 2.0 * t)
        };
        let edge = |i: usize| {
            let s = from + (to - from) * i as f32 / steps as f32;
            let (on, u) = (path.at(s), (s - begin) / long);
            [(beside(on, self.wide / 2.0), [u, 0.0], gone(s)), (beside(on, -self.wide / 2.0), [u, 1.0], gone(s))]
        };
        for i in 0..steps {
            let ([a, b], [c, d]) = (edge(i), edge(i + 1));
            quad([a, b, c, d]);
        }
        (corners, triangles)
    }
}

/// What particles do with a path (`movementpath`).
pub struct Travel {
    start: f32,
    end: f32,
    laps: f32,
    mode: i64,
    speed: f32,
    after: i64,
}

impl Travel {
    /// Wallpaper Engine keeps the meaning of the numbers to itself. Travel: by distance, by part of
    /// the path, over the lifetime. At the end: as the path is (around when closed, else stop),
    /// stop, start over, go back, leave the path, go away. The order is that of its editor.
    pub fn of(step: &Value) -> Self {
        let number = |k: &str, or: f32| crate::particles::num(&step[k], or);
        let mode = number("travelmode", 0.0) as i64;
        Self {
            start: number("start", 0.0),
            end: number("end", 1.0),
            laps: number("laps", 1.0),
            mode,
            speed: number("speed", if mode == 1 { 20.0 } else { 100.0 }),
            after: number("endbehavior", 0.0) as i64,
        }
    }

    /// Where on the path one is that is `age` seconds old and has lived the part `done` of its
    /// life, when it began `first` (0..1) along it. `None`: it is gone.
    pub fn at(&self, path: &Path, first: Option<f32>, age: f32, done: f32) -> Option<Vec3> {
        let whole = path.length();
        let way = self.end - self.start;
        if way.abs() < 1e-6 {
            return Some(path.at(self.start * whole).0);
        }
        let gone = match self.mode {
            1 => self.speed / 100.0 * age / way.abs(),
            2 => self.laps * done,
            _ => self.speed * age / (whole * way.abs()),
        };
        let part = first.map_or(0.0, |f| (f - self.start) / way) + gone;
        let after = if self.after == 0 {
            if path.closed {
                2
            } else {
                1
            }
        } else {
            self.after
        };
        let part = match after {
            2 => part.rem_euclid(1.0),
            3 => 1.0 - (part.rem_euclid(2.0) - 1.0).abs(),
            4 if part > 1.0 => {
                let (p, to) = path.at(self.end * whole - way.signum() * 1e-3);
                return Some(add(p, to, (part - 1.0) * way * whole));
            }
            5 if part > 1.0 => return None,
            _ => part.clamp(0.0, 1.0),
        };
        Some(path.at((self.start + way * part) * whole).0)
    }
}

/// Forces along a path and towards it (`forcepath`).
pub struct Pull {
    along: f32,
    towards: f32,
    damping: f32,
    radius: f32,
}

impl Pull {
    /// How strong they are when nothing is said is a guess.
    pub fn of(step: &Value) -> Self {
        let number = |k: &str, or: f32| crate::particles::num(&step[k], or);
        Self {
            along: number("strength", 200.0),
            towards: number("attraction", 500.0),
            damping: number("damping", 0.0),
            radius: number("radius", 0.0),
        }
    }

    pub fn push(&self, path: &Path, pos: Vec3, velocity: Vec3) -> Vec3 {
        let (place, way) = path.nearest(pos);
        let to = add(place, pos, -1.0);
        let far = length(to);
        if self.radius > 0.0 && far > self.radius {
            return [0.0; 3];
        }
        // Weaker close to the path, so that they settle on it.
        let pull = self.towards * (far / 20.0).min(1.0) / far.max(1e-3);
        std::array::from_fn(|i| way[i] * self.along + to[i] * pull - velocity[i] * self.damping)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn line() -> Path {
        Path::of(&json!({"points": [{"position": "0 0 0"}, {"position": "100 0 0"}, {"position": "200 0 0"}]})).unwrap()
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        length(add(a, b, -1.0)) < 0.05
    }

    #[test]
    fn a_path_is_gone_along_evenly() {
        let p = line();
        assert!((p.length() - 200.0).abs() < 0.01);
        assert!(near(p.at(50.0).0, [50.0, 0.0, 0.0]) && near(p.at(250.0).0, [250.0, 0.0, 0.0]));
        // Handles bend it: a quarter of a circle.
        let k = 55.228;
        let arc = json!({"points": [{"position": "0 0", "mode": 1, "outgoing": format!("{k} 0")},
            {"position": "100 100", "mode": 1, "incoming": format!("0 -{k}")}]});
        let arc = Path::of(&json!({"value": arc})).unwrap();
        assert!((arc.length() - 157.08).abs() < 0.2, "{}", arc.length());
        assert!(near(arc.at(arc.length() / 2.0).1, [0.5f32.sqrt(), 0.5f32.sqrt(), 0.0]));
        let middle = arc.at(arc.length() / 2.0).0;
        assert!(near(arc.nearest([middle[0] + 5.0, middle[1] - 5.0, 0.0]).0, middle));
        let ring =
            Path::of(&json!({"closed": true, "points": [{"position": "0 0"}, {"position": "10 0"}, {"position": "10 10"}]})).unwrap();
        assert!(near(ring.at(ring.length() + 1.0).0, ring.at(1.0).0));
        assert_eq!(Path::of(&json!({"points": [{"position": "1 1"}]})), None);
        assert_eq!(Path::of(&json!({"points": []})), None);
    }

    #[test]
    fn automatic_points_lie_on_arcs() {
        let of = |mode: i64, closed: bool, at: &[&str]| {
            let points: Vec<Value> =
                at.iter().map(|p| json!({"position": p, "mode": mode, "outgoing": "0 50", "incoming": "90 90"})).collect();
            Path::of(&json!({"closed": closed, "points": points})).unwrap()
        };
        let around = |p: &Path| (0..50).map(|i| length(p.at(p.length() * i as f32 / 50.0).0)).all(|r| (r - 100.0).abs() < 0.2);
        // Half a circle, and a whole one through points at odd distances. What handles say does not count.
        let half = of(0, false, &["-100 0", "0 100", "100 0"]);
        assert!(around(&half) && near(half.at(0.0).1.map(|x| (x * 10.0).round() / 10.0), [0.0, 1.0, 0.0]));
        assert!((half.length() - 314.16).abs() < 0.5);
        let ring = of(0, true, &["-100 0", "0 100", "60 80", "0 -100"]);
        assert!((ring.length() - 628.3).abs() < 8.0, "{}", ring.length());
        assert!((of(0, false, &["0 0", "30 40"]).length() - 50.0).abs() < 1e-3);
        // One handle mirrored, two of their own, none.
        let way = |p: &Path, s: f32| p.at(s).1.map(|x| x.round());
        let (one, two) = (of(1, false, &["0 0", "100 0"]), of(2, false, &["0 0", "100 0"]));
        assert_eq!((way(&one, 0.0), way(&one, one.length() - 0.1)), ([0.0, 1.0, 0.0], [0.0, 1.0, 0.0]));
        assert_eq!((way(&two, 0.0), way(&two, two.length() - 0.1)), ([0.0, 1.0, 0.0], [-1.0, -1.0, 0.0]));
        assert!((of(3, false, &["0 0", "100 0"]).length() - 100.0).abs() < 1e-3);
    }

    #[test]
    fn a_picture_lies_along_a_path() {
        let bend = |lie, progress| Bend { lie, progress, wide: 20.0, long: 50.0, feather: 10.0, kept: [true; 2] };
        let ends = |b: Bend, pieces: &[[f32; 4]]| {
            let (c, t) = b.mesh(&line(), pieces, |_| [0.0, 0.0, 1.0]);
            assert!(t.iter().all(|i| (*i as usize) < c.len()));
            (c.first().copied(), c.last().copied())
        };
        let (a, b) = ends(bend(Lie::Fixed, 1.0), &[]);
        assert!(near(a.unwrap().0, [150.0, 10.0, 0.0]) && near(b.unwrap().0, [200.0, -10.0, 0.0]));
        assert_eq!((a.unwrap().1, b.unwrap().1[1]), ([0.0, 0.0], 1.0));
        let (_, b) = ends(bend(Lie::Stretch, 0.5), &[]);
        assert!(near(b.unwrap().0, [100.0, -10.0, 0.0]) && (b.unwrap().1[0] - 1.0).abs() < 1e-3);
        let (_, b) = ends(bend(Lie::Reveal, 0.5), &[]);
        // The middle of the soft edge has come half the way.
        assert!((b.unwrap().1[0] - 0.525).abs() < 1e-3 && b.unwrap().2 == 1.0);
        let (c, _) = bend(Lie::Reveal, 0.5).mesh(&line(), &[], |_| [0.0, 0.0, 1.0]);
        assert!(c.iter().any(|(p, _, gone)| (p[0] - 100.0).abs() < 0.6 && (gone - 0.5).abs() < 0.1));
        assert!(bend(Lie::Reveal, 1.0).mesh(&line(), &[], |_| [0.0, 0.0, 1.0]).0.iter().all(|c| c.2 == 0.0));
        let (a, b) = ends(bend(Lie::Pieces, 0.0), &[[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 1.0, 1.0]]);
        assert!(near(a.unwrap().0, [0.0, 10.0, 0.0]) && near(b.unwrap().0, [50.0, -10.0, 0.0]));
        // A letter that is beyond the end with a part of it is gone.
        let thirds = [[0.0, 0.0, 0.3, 1.0], [0.3, 0.0, 0.6, 1.0], [0.6, 0.0, 1.0, 1.0]];
        let (c, _) = Bend { long: 300.0, ..bend(Lie::Pieces, 0.5) }.mesh(&line(), &thirds, |_| [0.0, 0.0, 1.0]);
        assert!(c.len() == 4 && near(c[0].0, [40.0, 10.0, 0.0]) && near(c[3].0, [130.0, -10.0, 0.0]));
        assert_eq!(ends(bend(Lie::Reveal, 0.0), &[]), (None, None));
        // It may come from beyond the ends, and one longer than the path shows first its start and then its end.
        let seen = |b: Bend| {
            ends(b, &[]).0.zip(ends(b, &[]).1).map(|(a, b)| [a.0[0], b.0[0], a.1[0], b.1[0]].map(|x| (x * 100.0).round() / 100.0))
        };
        assert_eq!(seen(Bend { kept: [false; 2], ..bend(Lie::Fixed, 0.0) }), None);
        assert_eq!(seen(Bend { kept: [false; 2], ..bend(Lie::Fixed, 0.1) }), Some([0.0, 25.0, 0.5, 1.0]));
        assert_eq!(seen(Bend { kept: [true, false], ..bend(Lie::Fixed, 0.5) }), Some([100.0, 150.0, 0.0, 1.0]));
        assert_eq!(seen(Bend { long: 400.0, ..bend(Lie::Fixed, 0.0) }), Some([0.0, 200.0, 0.0, 0.5]));
        assert_eq!(seen(Bend { long: 400.0, ..bend(Lie::Fixed, 1.0) }), Some([0.0, 200.0, 0.5, 1.0]));
        // On a closed path its end leads, and one that is too long goes around once.
        let ring = Path { closed: true, ..line() };
        for (long, progress, from) in [(50.0, 0.5, 50.0), (900.0, 0.5, -100.0), (50.0, 1.0, 150.0)] {
            let (c, _) = Bend { long, ..bend(Lie::Fixed, progress) }.mesh(&ring, &[], |_| [0.0, 0.0, 1.0]);
            let (start, _) = ring.at(from);
            assert!(near(c[0].0, [start[0], 10.0, 0.0]) && c[0].1[0] == 0.0 && (c[c.len() - 1].1[0] - 1.0).abs() < 1e-3);
        }
        // Seen from above it lies flat.
        let (c, _) = bend(Lie::Fixed, 0.0).mesh(&line(), &[], |_| [0.0, 1.0, 0.0]);
        assert!(near(c[0].0, [0.0, 0.0, -10.0]) && near(c[1].0, [0.0, 0.0, 10.0]));
    }

    #[test]
    fn particles_travel_and_are_pulled() {
        let p = line();
        let at = |step: Value, first, age, done| Travel::of(&step).at(&p, first, age, done).map(|p| p[0].round());
        assert_eq!(at(json!({"speed": 50}), None, 2.0, 0.0), Some(100.0));
        assert_eq!(at(json!({"speed": 50}), Some(0.5), 9.0, 0.0), Some(200.0));
        assert_eq!(at(json!({"travelmode": 2, "laps": 3, "endbehavior": 2}), None, 0.0, 0.5), Some(100.0));
        assert_eq!(at(json!({"travelmode": 1, "speed": 75, "endbehavior": 3}), None, 2.0, 0.0), Some(100.0));
        assert_eq!(at(json!({"endbehavior": 4}), None, 3.0, 0.0), Some(300.0));
        assert_eq!(at(json!({"endbehavior": 5}), None, 3.0, 0.0), None);
        let pull = Pull::of(&json!({"damping": 2, "radius": 50}));
        let push = pull.push(&p, [50.0, 30.0, -30.0], [0.0; 3]);
        assert!(push[0] > 0.0 && push[1] < 0.0 && push[2] > 0.0, "{push:?}");
        assert_eq!(pull.push(&p, [50.0, 90.0, 0.0], [0.0; 3]), [0.0; 3]);
    }
}
