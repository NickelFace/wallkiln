//! What particles need to know besides themselves: each other (`boids`), the 3D models they hit
//! (`collisionmodel`), the picture they come out of (`layerimage`), and when their emitter rests.

use crate::particles::{dot, mix, num, random};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;

type Vec3 = [f32; 3];

/// Particles that keep together, fly the same way and do not come too near each other.
pub struct Flock {
    /// How far they see each other, and how near is too near.
    sees: f32,
    near: f32,
    apart: f32,
    along: f32,
    together: f32,
    fastest: f32,
}

impl Flock {
    /// What is not said is a guess, besides what Wallpaper Engine's own examples say.
    pub fn of(step: &Value) -> Self {
        let sees = num(&step["neighborthreshold"], 50.0).max(1e-3);
        Self {
            sees,
            near: num(&step["separationthreshold"], sees / 2.0),
            apart: num(&step["separationfactor"], 1.0),
            along: num(&step["alignmentfactor"], 1.0),
            together: num(&step["cohesionfactor"], 1.0),
            fastest: num(&step["maxspeed"], f32::INFINITY),
        }
    }

    /// The push on each of `all` (number, then place and velocity). In a flat scene nothing has a depth.
    pub fn pushes(&self, all: &[(i64, [f32; 6])], out: &mut HashMap<i64, Vec3>) {
        out.clear();
        let cell = |p: &[f32; 6]| [0, 1, 2].map(|k| (p[k] / self.sees).floor() as i64);
        let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
        for (i, (_, p)) in all.iter().enumerate().filter(|(_, a)| a.1[..3].iter().all(|x| x.is_finite())) {
            cells.entry(cell(p)).or_default().push(i);
        }
        for (i, (n, me)) in all.iter().enumerate() {
            let here = cell(me);
            let (mut count, mut middle, mut speed, mut away) = (0.0f32, [0.0f32; 3], [0.0f32; 3], [0.0f32; 3]);
            for n in 0..27 {
                let key = [here[0].saturating_add(n / 9 - 1), here[1].saturating_add(n / 3 % 3 - 1), here[2].saturating_add(n % 3 - 1)];
                for &j in cells.get(&key).into_iter().flatten().filter(|j| **j != i) {
                    let p = &all[j].1;
                    let d = [me[0] - p[0], me[1] - p[1], me[2] - p[2]];
                    let far = d[0].hypot(d[1]).hypot(d[2]);
                    if far > self.sees {
                        continue;
                    }
                    count += 1.0;
                    for k in 0..3 {
                        middle[k] += p[k];
                        speed[k] += p[k + 3];
                        away[k] += if far < self.near { d[k] } else { 0.0 };
                    }
                }
            }
            if count == 0.0 {
                continue;
            }
            let mut push: Vec3 = std::array::from_fn(|k| {
                (middle[k] / count - me[k]) * self.together + (speed[k] / count - me[k + 3]) * self.along + away[k] * self.apart
            });
            // One that is as fast as it may be is only turned.
            let fast = me[3].hypot(me[4]).hypot(me[5]);
            let on = push[0] * me[3] + push[1] * me[4] + push[2] * me[5];
            if fast > self.fastest && on > 0.0 {
                push = std::array::from_fn(|k| push[k] - me[k + 3] * on / (fast * fast));
            }
            out.insert(*n, push);
        }
    }
}

/// An emitter that works for a while and rests for a while (`minperiodicduration` and the others).
pub struct Pulses {
    work: (f32, f32),
    rest: (f32, f32),
    /// The most it puts out before each rest, 0 for no limit.
    pub most: u32,
    seed: u64,
    /// When it worked, as far as was asked.
    spans: RefCell<Vec<(f32, f32)>>,
}

impl Pulses {
    pub fn of(emitter: &Value, seed: u64) -> Option<Self> {
        // Without this flag the numbers are only kept by the editor.
        if emitter["flags"].as_i64().unwrap_or(0) & 4 == 0 {
            return None;
        }
        let pair = |what: &str| (num(&emitter[format!("minperiodic{what}")], 0.0), num(&emitter[format!("maxperiodic{what}")], 0.0));
        let start = num(&emitter["delay"], 0.0).max(0.0);
        let pulses = Self {
            work: pair("duration"),
            rest: pair("delay"),
            most: num(&emitter["maxtoemitperperiod"], 0.0).max(0.0) as u32,
            seed,
            spans: RefCell::default(),
        };
        let first = pulses.length(pulses.work, 0);
        pulses.spans.borrow_mut().push((start, start + first));
        Some(pulses)
    }

    fn length(&self, (least, most): (f32, f32), i: i64) -> f32 {
        // Never nothing: time has to go on.
        mix(least, most, random(self.seed, i, 910)).max(0.02)
    }

    /// The span of work `time` is in: which one, and when it began.
    pub fn at(&self, time: f32) -> Option<(usize, f32)> {
        let mut spans = self.spans.borrow_mut();
        while spans.last()?.1 < time {
            let i = spans.len() as i64;
            let start = spans.last()?.1 + self.length(self.rest, -i);
            spans.push((start, start + self.length(self.work, i)));
        }
        let i = spans.partition_point(|s| s.0 <= time).checked_sub(1)?;
        (time < spans[i].1).then_some((i, spans[i].0))
    }
}

/// The triangles of models in a system's own units, sorted into squares of the plane it moves in.
#[derive(Default)]
pub struct Shell {
    /// Three corners and where the front looks.
    triangles: Vec<([Vec3; 3], Vec3)>,
    low: [f32; 2],
    square: [f32; 2],
    squares: Vec<Vec<u32>>,
    /// How far in front of a triangle those that hit it stay.
    pub gap: f32,
}

const SIDE: usize = 32;

fn less(a: Vec3, b: Vec3) -> Vec3 {
    std::array::from_fn(|i| a[i] - b[i])
}

pub fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl Shell {
    /// `front`: about where each triangle looks, to tell its sides apart.
    pub fn new(all: impl Iterator<Item = ([Vec3; 3], Vec3)>) -> Self {
        let triangles: Vec<([Vec3; 3], Vec3)> = all
            .filter_map(|(t, front)| {
                let normal = cross(less(t[1], t[0]), less(t[2], t[0]));
                let length = dot(normal, normal).sqrt();
                let side = if dot(normal, front) < 0.0 { -1.0 } else { 1.0 };
                (length > 1e-9 && length.is_finite()).then(|| (t, normal.map(|x| x / length * side)))
            })
            .collect();
        let corners = || triangles.iter().flat_map(|t| t.0.iter());
        let low = [0, 1].map(|i| corners().map(|c| c[i]).fold(f32::INFINITY, f32::min));
        let high = [0, 1].map(|i| corners().map(|c| c[i]).fold(f32::NEG_INFINITY, f32::max));
        let square = [0, 1].map(|i| ((high[i] - low[i]) / SIDE as f32).max(1e-6));
        let mut shell = Self { triangles, low, square, squares: vec![Vec::new(); SIDE * SIDE], gap: 1e-2 };
        for i in 0..shell.triangles.len() {
            let t = shell.triangles[i].0;
            for s in shell.over(&t) {
                shell.squares[s].push(i as u32);
            }
        }
        shell
    }

    /// How wide or high all of it is.
    pub fn reach(&self) -> f32 {
        self.square[0].max(self.square[1]) * SIDE as f32
    }

    /// The squares that have some of `points` or what is between them.
    fn over(&self, points: &[Vec3]) -> Vec<usize> {
        let range = |i: usize| {
            let at = |x: f32| (x - self.low[i]) / self.square[i];
            let (a, b) = points.iter().map(|p| at(p[i])).fold((f32::INFINITY, f32::NEG_INFINITY), |(a, b), x| (a.min(x), b.max(x)));
            if a.is_finite() && b >= 0.0 && a <= SIDE as f32 {
                (a.max(0.0) as usize).min(SIDE - 1)..(b as usize).min(SIDE - 1) + 1
            } else {
                0..0
            }
        };
        let (across, down) = (range(0), range(1));
        down.flat_map(|y| across.clone().map(move |x| y * SIDE + x)).collect()
    }

    /// The first front that is met on the way from `a` to `b`: the place and where it looks.
    pub fn met(&self, a: Vec3, b: Vec3) -> Option<(Vec3, Vec3)> {
        if self.triangles.is_empty() || !a.iter().chain(&b).all(|x| x.is_finite()) {
            return None;
        }
        let way = less(b, a);
        let mut best: Option<(f32, Vec3)> = None;
        for s in self.over(&[a, b]) {
            for &i in &self.squares[s] {
                let (t, normal) = &self.triangles[i as usize];
                let into = dot(way, *normal);
                if into >= 0.0 {
                    continue;
                }
                let part = dot(less(t[0], a), *normal) / into;
                if !(0.0..=1.0).contains(&part) || best.is_some_and(|b| b.0 <= part) {
                    continue;
                }
                let p: Vec3 = std::array::from_fn(|k| a[k] + way[k] * part);
                let sides = [0, 1, 2].map(|k| dot(cross(less(t[(k + 1) % 3], t[k]), less(p, t[k])), *normal));
                if sides.iter().all(|s| *s >= 0.0) || sides.iter().all(|s| *s <= 0.0) {
                    best = Some((part, *normal));
                }
            }
        }
        best.map(|(part, normal)| (std::array::from_fn(|k| a[k] + way[k] * part), normal))
    }
}

/// Where in a picture there is something to be seen.
pub struct Spots {
    /// Places from its top left corner (0..1), how much there is up to each, and its colour.
    places: Vec<([f32; 2], f32, [u8; 3])>,
    /// Size of one of its points.
    point: [f32; 2],
    /// The picture in the system's units: its top left corner, its way across and its way down.
    pub lies: [Vec3; 3],
    tint: Vec3,
}

/// Where in a picture a particle is born, and the colour there.
pub type Spot = (Vec3, Vec3);

impl Spots {
    /// `rgba` of `w` by `h` points, the top row first. `tint`: the colour the layer itself is drawn with.
    pub fn new(rgba: &[u8], w: usize, h: usize, lies: [Vec3; 3], tint: Vec3) -> Self {
        let mut sum = 0.0;
        let seen = rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] > 8);
        let places = seen
            .map(|(i, p)| {
                sum += p[3] as f32 / 255.0;
                ([(i % w) as f32 / w as f32, (i / w) as f32 / h as f32], sum, [p[0], p[1], p[2]])
            })
            .collect();
        Self { places, point: [1.0 / w as f32, 1.0 / h as f32], lies, tint }
    }

    /// A place by three random numbers; more often where the picture is more solid.
    pub fn pick(&self, r: [f32; 3]) -> Option<Spot> {
        let want = r[0] * self.places.last()?.1;
        let i = self.places.partition_point(|p| p.1 < want).min(self.places.len() - 1);
        let [u, v] = [0, 1].map(|k| self.places[i].0[k] + r[k + 1] * self.point[k]);
        let [from, across, down] = self.lies;
        Some((
            [0, 1, 2].map(|k| from[k] + across[k] * u + down[k] * v),
            std::array::from_fn(|k| self.places[i].2[k] as f32 / 255.0 * self.tint[k]),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_flock_draws_together_and_keeps_apart() {
        let flock = Flock::of(&json!({"neighborthreshold": 50, "separationthreshold": 10, "separationfactor": 20, "cohesionfactor": 2}));
        let at = |n: i64, x: f32| (n, [x, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let mut out = HashMap::new();
        flock.pushes(&[at(1, 0.0), at(2, 40.0), at(3, 200.0)], &mut out);
        assert_eq!((out[&1], out[&2], out.get(&3)), ([80.0, 0.0, 0.0], [-80.0, 0.0, 0.0], None));
        flock.pushes(&[at(1, -1.0), at(2, 4.0)], &mut out);
        assert!(out[&1][0] < 0.0 && out[&2][0] > 0.0, "{out:?}");
        // In a 3D scene also towards the viewer and away from them.
        let deep = |n: i64, z: f32| (n, [0.0, 0.0, z, 0.0, 0.0, 0.0]);
        flock.pushes(&[deep(1, 0.0), deep(2, 40.0), deep(3, 200.0)], &mut out);
        assert_eq!((out[&1], out[&2], out.get(&3)), ([0.0, 0.0, 80.0], [0.0, 0.0, -80.0], None));
    }

    #[test]
    fn an_emitter_works_and_rests() {
        let e = json!({"flags": 4, "delay": 1, "minperiodicduration": 1, "maxperiodicduration": 1, "minperiodicdelay": 2, "maxperiodicdelay": 2});
        let p = Pulses::of(&e, 1).unwrap();
        assert_eq!([0.5, 1.5, 2.5, 4.5, 5.5].map(|t| p.at(t).map(|s| s.0)), [None, Some(0), None, Some(1), None]);
        assert_eq!(p.at(1.5).unwrap().0, 0);
        assert!(Pulses::of(&json!({"minperiodicduration": 1}), 1).is_none());
    }

    #[test]
    fn a_shell_is_met_from_its_front() {
        let t = [[-10.0, 0.0, -10.0], [10.0, 0.0, -10.0], [0.0, 0.0, 10.0]];
        let shell = Shell::new([(t, [0.0, 1.0, 0.0])].into_iter());
        let (at, normal) = shell.met([1.0, 5.0, 0.0], [1.0, -5.0, 0.0]).unwrap();
        assert_eq!((at, normal), ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]));
        assert!(shell.met([1.0, -5.0, 0.0], [1.0, 5.0, 0.0]).is_none());
        assert!(shell.met([30.0, 5.0, 0.0], [30.0, -5.0, 0.0]).is_none());
        assert!(Shell::default().met([0.0; 3], [1.0; 3]).is_none());
    }

    #[test]
    fn places_are_where_the_picture_is() {
        // Only the lower right point of four is there, and it is blue.
        let mut rgba = [0u8; 16];
        (rgba[14], rgba[15]) = (255, 255);
        let spots = Spots::new(&rgba, 2, 2, [[-10.0, 10.0, 4.0], [20.0, 0.0, 0.0], [0.0, -20.0, 8.0]], [1.0, 1.0, 0.5]);
        assert_eq!(spots.pick([0.7, 0.5, 0.5]), Some(([5.0, -5.0, 10.0], [0.0, 0.0, 0.5])));
        assert_eq!(Spots::new(&[0; 16], 2, 2, [[0.0; 3]; 3], [1.0; 3]).pick([0.5; 3]), None);
    }
}
