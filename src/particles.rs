// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! particles.rs — sprite particles as a pure function of time.
//!
//! Particle number `n` is born at `n / rate`; everything about it follows from
//! `n` and its age, so any moment can be drawn without simulating the past.
//! Forces that depend on where a particle is (turbulence, control points)
//! have no closed form: such paths are stepped from birth and remembered.

use crate::we::numbers;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f32::consts::TAU;

/// One sprite, in the particle system's own coordinates (y points up).
pub struct Sprite {
    pub pos: [f32; 2],
    /// Width and height of the quad.
    pub size: [f32; 2],
    pub angle: f32,
    pub color: [f32; 4],
    /// Part of the picture's height shown: start and length.
    pub v: [f32; 2],
    /// Whose picture to use: 0 for the system itself, `i + 1` for follower `i`.
    pub picture: usize,
    /// Frame of a sprite sheet picture.
    pub frame: usize,
}

impl Sprite {
    /// `size` of a sprite particle is twice its width on screen: the
    /// Wallpaper Engine KDE renderer hands half of it to the particle shader,
    /// which spans the quad over that number.
    fn halved(mut self) -> Self {
        self.size = [self.size[0] / 2.0, self.size[1] / 2.0];
        self
    }
}

#[derive(Clone, Copy)]
enum Shape {
    Sprite,
    /// A sprite stretched along its velocity.
    Streak {
        factor: f32,
        longest: f32,
    },
    /// A ribbon along the path a particle took during the last `seconds`.
    Tail {
        seconds: f32,
    },
    /// A ribbon through all particles, oldest to newest.
    Rope,
}

const SEGMENTS: u32 = 16;

/// Numbers of the particles an emitter puts out at once (`instantaneous`),
/// all born at time 0; far above those born one by one.
const BURST: i64 = 1 << 40;

/// When a child system runs (the `type` of a child in Wallpaper Engine).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spawn {
    /// On its own, next to the parent system (no type).
    Static,
    /// Around each living particle, gone when it dies (`eventfollow`).
    Follow,
    /// From each particle's birth, moving with it; what it put out lives on
    /// after the particle dies (`eventspawn`).
    Birth,
    /// Once, where a particle dies (`eventdeath`).
    Death,
}

impl Spawn {
    pub fn from_type(kind: Option<&str>) -> Option<Self> {
        match kind.unwrap_or("static") {
            "static" => Some(Spawn::Static),
            "eventfollow" => Some(Spawn::Follow),
            "eventspawn" => Some(Spawn::Birth),
            "eventdeath" => Some(Spawn::Death),
            _ => None,
        }
    }
}

struct Child {
    system: System,
    spawn: Spawn,
    /// Offset from the parent system's origin.
    origin: [f32; 2],
    /// Chance that a particle gets its own child.
    probability: f32,
}

/// Step of a path through a force field, in seconds of the system's time.
const STEP: f32 = 1.0 / 60.0;

/// A push along a curl-noise field (`turbulence`): the field drifts along x
/// with time, so particles swirl instead of following fixed lines.
struct Turbulence {
    speed: f32,
    phase: f32,
    timescale: f32,
    scale: f32,
    mask: [bool; 2],
}

/// A pull towards (negative `scale`: a push away from) a control point.
struct Attract {
    at: [f32; 2],
    /// The point is the mouse: `at` is then only an offset from it.
    mouse: bool,
    scale: f32,
    threshold: f32,
}

/// Forces that need a stepped path.
struct Field {
    gravity: [f32; 2],
    drag: f32,
    turbulence: Option<Turbulence>,
    attract: Vec<Attract>,
}

pub struct System {
    def: Value,
    shape: Shape,
    /// Picture height divided by width.
    pub aspect: f32,
    /// Systems that run beside or because of this one.
    children: Vec<Child>,
    seed: u64,
    rate: f32,
    /// Particles put out at once when the system starts.
    burst: u32,
    life: (f32, f32),
    size_scale: f32,
    speed_scale: f32,
    life_scale: f32,
    alpha_scale: f32,
    /// The scene's `rate` override: how fast the whole system runs.
    time_scale: f32,
    color: Option<[f32; 3]>,
    /// Frames in the picture's sprite sheet; set by whoever loads the picture.
    pub frames: usize,
    /// One random frame per particle instead of playing them over its life.
    random_frame: bool,
    sequence: f32,
    /// The two colours a particle shader mixes by the particle's red channel
    /// (`USERCOLORBLEND`), instead of using the particle's own colour.
    pub blend: Option<([f32; 3], [f32; 3])>,
    field: Option<Field>,
    /// Stepped paths by particle number: position and velocity every `STEP`.
    paths: RefCell<HashMap<i64, Vec<[f32; 4]>>>,
    /// The mouse in the system's own units, while a live scene knows it.
    mouse: Cell<Option<[f32; 2]>>,
    /// The emitter sits under the mouse (live scenes only).
    follows_mouse: bool,
    /// Where the mouse was when each particle of such an emitter was born.
    starts: RefCell<HashMap<i64, [f32; 2]>>,
}

fn num(v: &Value, or: f32) -> f32 {
    numbers(v).first().copied().unwrap_or(or)
}

/// Three numbers; one number stands for all three.
fn vec3(v: &Value, or: f32) -> [f32; 3] {
    crate::we::vec3(v, [or; 3])
}

fn named<'a>(def: &'a Value, group: &str, name: &str) -> Option<&'a Value> {
    def[group].as_array()?.iter().find(|x| x["name"] == name)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// `startvalue` before `starttime`, `endvalue` after `endtime`, a straight
/// line between (`alphachange`, `colorchange`, as Wallpaper Engine does).
fn change(done: f32, from: f32, to: f32, start: f32, end: f32) -> f32 {
    if done <= from {
        start
    } else if done > to {
        end
    } else {
        mix(start, end, (done - from) / (to - from))
    }
}

/// A repeatable random number in 0..1 for property `k` of particle `n`.
fn random(seed: u64, n: i64, k: u64) -> f32 {
    let mut x = seed ^ (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k.wrapping_mul(0xD1B5_4A32_D192_ED03);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// Gradient noise in three dimensions (Perlin's improved noise), about -1..1.
fn noise(p: [f64; 3]) -> f64 {
    fn fade(t: f64) -> f64 {
        t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    }
    fn grad(c: [i64; 3], d: [f64; 3]) -> f64 {
        let mut h = (c[0].wrapping_mul(73_856_093) ^ c[1].wrapping_mul(19_349_663) ^ c[2].wrapping_mul(83_492_791)) as u64;
        h = (h ^ (h >> 16)).wrapping_mul(0x45D9_F3B3_7197_344D);
        h ^= h >> 29;
        // The twelve edges of a cube.
        let (u, v) = match h % 12 {
            0..=3 => (d[0], d[1]),
            4..=7 => (d[0], d[2]),
            _ => (d[1], d[2]),
        };
        (if h & 1 == 0 { u } else { -u }) + (if h & 2 == 0 { v } else { -v })
    }
    let base = p.map(|x| x.floor());
    let d = [p[0] - base[0], p[1] - base[1], p[2] - base[2]];
    let c = base.map(|x| x as i64);
    let corner = |i: i64, j: i64, k: i64| grad([c[0] + i, c[1] + j, c[2] + k], [d[0] - i as f64, d[1] - j as f64, d[2] - k as f64]);
    let (u, v, w) = (fade(d[0]), fade(d[1]), fade(d[2]));
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    lerp(
        lerp(lerp(corner(0, 0, 0), corner(1, 0, 0), u), lerp(corner(0, 1, 0), corner(1, 1, 0), u), v),
        lerp(lerp(corner(0, 0, 1), corner(1, 0, 1), u), lerp(corner(0, 1, 1), corner(1, 1, 1), u), v),
        w,
    )
}

/// Curl of a vector noise field: swirls without sources or sinks.
fn curl(p: [f64; 3]) -> [f64; 3] {
    let field = |p: [f64; 3]| [noise(p), noise([p[0] + 89.2, p[1] + 33.1, p[2] + 57.3]), noise([p[0] + 100.3, p[1] + 120.1, p[2] + 142.2])];
    let e = 1e-4;
    let at = |dx: f64, dy: f64, dz: f64| field([p[0] + dx, p[1] + dy, p[2] + dz]);
    let (x0, x1, y0, y1, z0, z1) =
        (at(-e, 0.0, 0.0), at(e, 0.0, 0.0), at(0.0, -e, 0.0), at(0.0, e, 0.0), at(0.0, 0.0, -e), at(0.0, 0.0, e));
    [(y1[2] - y0[2] - z1[1] + z0[1]) / (2.0 * e), (z1[0] - z0[0] - x1[2] + x0[2]) / (2.0 * e), (x1[1] - x0[1] - y1[0] + y0[0]) / (2.0 * e)]
}

impl Field {
    /// The forces of `def` that need stepping; `None` when there are none.
    /// Control points held by the mouse pull only in a live scene (`live`).
    fn new(def: &Value, seed: u64, live: bool) -> Option<Self> {
        let op = |name: &str| named(def, "operator", name);
        let turbulence = op("turbulence").map(|t| {
            let mask = vec3(&t["mask"], 1.0);
            // One speed and phase for the whole system.
            Turbulence {
                speed: mix(num(&t["speedmin"], 500.0), num(&t["speedmax"], 1000.0), random(seed, -1, 900)),
                phase: mix(num(&t["phasemin"], 0.0), num(&t["phasemax"], 0.0), random(seed, -1, 901)),
                timescale: num(&t["timescale"], 20.0),
                scale: num(&t["scale"], 0.01),
                mask: [mask[0] != 0.0, mask[1] != 0.0],
            }
        });
        // A control point tied to the mouse is not there in a video.
        let points = def["controlpoint"].as_array();
        let attract: Vec<Attract> = def["operator"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|o| o["name"] == "controlpointattract" && num(&o["scale"], 512.0) != 0.0)
            .filter_map(|o| {
                let id = num(&o["controlpoint"], 0.0) as i64;
                let point = points.into_iter().flatten().find(|c| c["id"].as_i64().unwrap_or(0) == id);
                let mouse = point.is_some_and(|c| c["flags"].as_i64().unwrap_or(0) & 1 != 0);
                if mouse && !live {
                    return None;
                }
                let offset = if mouse { [0.0; 3] } else { point.map_or([0.0; 3], |c| vec3(&c["offset"], 0.0)) };
                let origin = vec3(&o["origin"], 0.0);
                Some(Attract {
                    at: [offset[0] + origin[0], offset[1] + origin[1]],
                    mouse,
                    scale: num(&o["scale"], 512.0),
                    threshold: num(&o["threshold"], 512.0),
                })
            })
            .collect();
        if turbulence.is_none() && attract.is_empty() {
            return None;
        }
        let movement = op("movement");
        Some(Field {
            gravity: movement.map_or([0.0; 2], |m| {
                let g = vec3(&m["gravity"], 0.0);
                [g[0], g[1]]
            }),
            drag: movement.map_or(0.0, |m| num(&m["drag"], 0.0)),
            turbulence,
            attract,
        })
    }

    /// Acceleration at `pos` and system time `time`, besides gravity and drag.
    fn push(&self, pos: [f32; 2], time: f32, mouse: Option<[f32; 2]>) -> [f32; 2] {
        let mut a = [0.0f32; 2];
        if let Some(t) = &self.turbulence {
            let k = (t.scale * 2.0) as f64;
            let p = [(pos[0] + t.phase + t.timescale * time) as f64 * k, pos[1] as f64 * k, 0.0];
            let c = curl(p);
            let length = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            if length > 1e-9 {
                for i in 0..2 {
                    if t.mask[i] {
                        a[i] += (c[i] / length) as f32 * t.speed;
                    }
                }
            }
        }
        for c in &self.attract {
            let at = match (c.mouse, mouse) {
                (false, _) => c.at,
                (true, Some(m)) => [m[0] + c.at[0], m[1] + c.at[1]],
                (true, None) => continue,
            };
            let d = [at[0] - pos[0], at[1] - pos[1]];
            let distance = d[0].hypot(d[1]);
            if distance < c.threshold && distance > 1e-3 {
                a[0] += d[0] / distance * c.scale;
                a[1] += d[1] / distance * c.scale;
            }
        }
        a
    }
}

impl System {
    /// Draw `child` around every particle of this system.
    #[cfg(test)]
    pub fn follow(&mut self, child: System) {
        self.attach(child, Spawn::Follow, [0.0, 0.0], 1.0);
    }

    /// Run `child` as `spawn` says, `origin` away from this system's origin.
    pub fn attach(&mut self, child: System, spawn: Spawn, origin: [f32; 2], probability: f32) {
        self.children.push(Child { system: child, spawn, origin, probability });
    }

    /// `None` for renderers that are not known. `live`: the scene is drawn
    /// live and knows the mouse.
    pub fn new(def: Value, object: &Value, seed: u64, live: bool) -> Option<Self> {
        let r = &def["renderer"][0];
        let shape = match r["name"].as_str().unwrap_or("sprite") {
            "sprite" => Shape::Sprite,
            "spritetrail" => Shape::Streak { factor: num(&r["length"], 0.05), longest: num(&r["maxlength"], 10.0) },
            "ropetrail" => Shape::Tail { seconds: num(&r["length"], 0.5) },
            "rope" => Shape::Rope,
            _ => return None,
        };
        let o = &object["instanceoverride"];
        let life = named(&def, "initializer", "lifetimerandom").map_or((1.0, 1.0), |l| (num(&l["min"], 0.0), num(&l["max"], 1.0)));
        let life_scale = num(&o["lifetime"], 1.0);
        let count = num(&o["count"], 1.0);
        // The scene's `count` scales how many are born a second.
        let mut rate = num(&def["emitter"][0]["rate"], 5.0) * count;
        let longest = (life.0.max(life.1) * life_scale).max(0.01);
        // Never more alive at once than the system allows.
        let most = num(&def["maxcount"], 100.0).clamp(1.0, 4000.0);
        rate = rate.min(most / longest);
        let burst = (num(&def["emitter"][0]["instantaneous"], 0.0).max(0.0) * count).min(most) as u32;
        let color = if o["colorn"].is_null() {
            (!o["color"].is_null()).then(|| vec3(&o["color"], 255.0).map(|c| c / 255.0))
        } else {
            Some(vec3(&o["colorn"], 1.0))
        };
        Some(Self {
            shape,
            aspect: 1.0,
            children: Vec::new(),
            seed,
            rate,
            burst,
            life,
            size_scale: num(&o["size"], 1.0),
            speed_scale: num(&o["speed"], 1.0),
            life_scale,
            alpha_scale: num(&o["alpha"], 1.0),
            time_scale: num(&o["rate"], 1.0).max(0.0),
            color,
            frames: 1,
            random_frame: def["animationmode"] == "randomframe",
            sequence: num(&def["sequencemultiplier"], 1.0),
            blend: None,
            field: Field::new(&def, seed, live),
            paths: RefCell::new(HashMap::new()),
            mouse: Cell::new(None),
            follows_mouse: live && def["emitter"][0]["flags"].as_i64().unwrap_or(0) & 2 != 0,
            starts: RefCell::new(HashMap::new()),
            def,
        })
    }

    /// Tell the system (and those attached to it) where the mouse is, in its own units.
    pub fn set_mouse(&self, at: Option<[f32; 2]>) {
        self.mouse.set(at);
        for c in &self.children {
            c.system.set_mouse(at.map(|m| [m[0] - c.origin[0], m[1] - c.origin[1]]));
        }
    }

    /// A repeatable random number in 0..1 for property `k` of particle `n`.
    fn random(&self, n: i64, k: u64) -> f32 {
        random(self.seed, n, k)
    }

    /// When particle `n` is born.
    fn birth(&self, n: i64) -> f32 {
        if n >= BURST {
            0.0
        } else {
            n as f32 / self.rate
        }
    }

    fn lifetime(&self, n: i64) -> f32 {
        mix(self.life.0, self.life.1, self.random(n, 0)) * self.life_scale
    }

    fn longest(&self) -> f32 {
        self.life.0.max(self.life.1) * self.life_scale
    }

    /// Particles born from `from` to `to` as (number, birth, lifetime), in
    /// order of birth.
    fn born(&self, from: f32, to: f32) -> Vec<(i64, f32, f32)> {
        let mut list = Vec::new();
        if self.burst > 0 && from <= 0.0 && to >= 0.0 {
            list.extend((0..self.burst as i64).map(|i| (BURST + i, 0.0, self.lifetime(BURST + i))));
        }
        if self.rate > 0.0 {
            let first = (from * self.rate).floor() as i64;
            let last = (to * self.rate).floor() as i64;
            list.extend((first..=last).map(|n| (n, self.birth(n), self.lifetime(n))).filter(|&(_, b, _)| b >= from && b <= to));
        }
        list.sort_by(|a, b| a.1.total_cmp(&b.1));
        list
    }

    /// Drop the stepped paths of all particles not born from `from` to `to`
    /// (the numbers `born` would look at).
    fn forget(&self, from: f32, to: f32) {
        let burst = self.burst > 0 && from <= 0.0 && to >= 0.0;
        let range = (from * self.rate).floor() as i64..=(to * self.rate).floor() as i64;
        let keep = |n: &i64| if *n >= BURST { burst } else { self.rate > 0.0 && range.contains(n) };
        self.paths.borrow_mut().retain(|n, _| keep(n));
        self.starts.borrow_mut().retain(|n, _| keep(n));
    }

    /// Particles alive at `time` as (number, age, lifetime), oldest first.
    fn alive(&self, time: f32) -> Vec<(i64, f32, f32)> {
        self.born(time - self.longest(), time)
            .into_iter()
            .map(|(n, born, life)| (n, time - born, life))
            .filter(|&(_, age, life)| age >= 0.0 && age < life)
            .collect()
    }

    pub fn sprites(&self, time: f32, out: &mut Vec<Sprite>) {
        out.clear();
        let time = time * self.time_scale;
        let alive = self.alive(time);
        // Paths of particles that died are not needed again, unless a child
        // still starts where such a particle was (eventspawn, eventdeath).
        let after =
            self.children.iter().filter(|c| matches!(c.spawn, Spawn::Birth | Spawn::Death)).map(|c| c.system.longest()).fold(0.0, f32::max);
        self.forget(time - self.longest() - after, time);
        for &(n, age, life) in &alive {
            let mut p = self.sprite(n, age, age / life);
            match self.shape {
                Shape::Sprite => out.push(p.halved()),
                Shape::Streak { factor, longest } => {
                    let (now, before) = (self.position(n, age), self.position(n, age - 0.01));
                    let (dx, dy) = ((now[0] - before[0]) / 0.01, (now[1] - before[1]) / 0.01);
                    p.size[1] *= (dx.hypot(dy) * factor).min(longest);
                    p.angle = dy.atan2(dx) - TAU / 4.0;
                    out.push(p.halved());
                }
                Shape::Tail { seconds } => {
                    let step = seconds.min(age) / SEGMENTS as f32;
                    let points: Vec<[f32; 2]> = (0..=SEGMENTS).map(|i| self.position(n, age - step * i as f32)).collect();
                    ribbon(&points, p.size[0], p.color, out);
                }
                Shape::Rope => {}
            }
        }
        if matches!(self.shape, Shape::Rope) {
            let points: Vec<[f32; 2]> = alive.iter().rev().map(|&(n, age, _)| self.position(n, age)).collect();
            if let Some(&(n, age, life)) = alive.last() {
                let p = self.sprite(n, age, age / life);
                ribbon(&points, p.size[0], p.color, out);
            }
        }
        let mut near = Vec::new();
        for (i, c) in self.children.iter().enumerate() {
            let child = &c.system;
            // Particles of a child instance that started `t` ago at `at`.
            let mut put = |list: Vec<(i64, f32, f32)>, at: [f32; 2]| {
                for (m, child_age, child_life) in list {
                    let mut p = child.sprite(m, child_age, child_age / child_life);
                    p.pos = [p.pos[0] + at[0] + c.origin[0], p.pos[1] + at[1] + c.origin[1]];
                    p.picture = i + 1;
                    near.push(p.halved());
                }
            };
            // Instances with a particle of their own start with it: nothing of
            // theirs was born before (no warmed-up past).
            let fresh = |list: Vec<(i64, f32, f32)>| list.into_iter().filter(|c| c.0 >= 0).collect::<Vec<_>>();
            let chance = |n: i64| c.probability >= 1.0 || self.random(n, 7000 + i as u64) < c.probability;
            match c.spawn {
                Spawn::Static => {
                    // Its `sprites` is never called, so its paths are dropped
                    // here. Instances of the other kinds share paths by number
                    // and only ever use the first few numbers, so they keep them.
                    child.forget(time - child.longest(), time);
                    put(child.alive(time), [0.0, 0.0]);
                }
                Spawn::Follow => {
                    for &(n, age, _) in alive.iter().filter(|a| chance(a.0)) {
                        put(fresh(child.alive(age)), self.position(n, age));
                    }
                }
                Spawn::Birth => {
                    for (n, born, life) in self.born(time - self.longest() - child.longest(), time) {
                        let since = time - born;
                        if !chance(n) {
                            continue;
                        }
                        // It puts out particles only while its particle lives.
                        let list = fresh(child.alive(since)).into_iter().filter(|&(m, _, _)| child.birth(m) <= life).collect();
                        put(list, self.position(n, since.min(life)));
                    }
                }
                Spawn::Death => {
                    for (n, born, life) in self.born(time - self.longest() - child.longest(), time) {
                        let since = time - born - life;
                        if since < 0.0 || !chance(n) {
                            continue;
                        }
                        // It lives for one moment: only what it puts out at once.
                        let list = fresh(child.alive(since)).into_iter().filter(|&(m, _, _)| child.birth(m) <= 0.0).collect();
                        put(list, self.position(n, life));
                    }
                }
            }
        }
        out.append(&mut near);
    }

    fn position(&self, n: i64, age: f32) -> [f32; 2] {
        let init = |name: &str| named(&self.def, "initializer", name);
        let op = |name: &str| named(&self.def, "operator", name);
        let r = |k: u64| self.random(n, k);

        // Where it starts.
        let emitter = &self.def["emitter"][0];
        let mut pos = vec3(&emitter["origin"], 0.0);
        if self.follows_mouse {
            let here = self.mouse.get().unwrap_or([0.0; 2]);
            let at = *self.starts.borrow_mut().entry(n).or_insert(here);
            pos[0] += at[0];
            pos[1] += at[1];
        }
        // Direction of the push away from the emitter.
        let mut away = [(r(10) * TAU).cos(), (r(10) * TAU).sin()];
        if emitter["name"] == "boxrandom" {
            // Without a distance the emitter spreads 256 units each way.
            let (lo, hi) = (vec3(&emitter["distancemin"], 0.0), vec3(&emitter["distancemax"], 256.0));
            for (i, p) in pos.iter_mut().enumerate() {
                let sign = if r(10 + i as u64) < 0.5 { -1.0 } else { 1.0 };
                *p += sign * mix(lo[i], hi[i], r(13 + i as u64));
            }
        } else {
            let mask = vec3(&emitter["directions"], 1.0);
            // `sign` keeps a particle on one side of an axis (1 or -1; 0 both).
            let sign = vec3(&emitter["sign"], 0.0);
            let far = mix(num(&emitter["distancemin"], 0.0), num(&emitter["distancemax"], 256.0), r(11).sqrt());
            let mut dir = [away[0] * mask[0], away[1] * mask[1]];
            for i in 0..2 {
                if sign[i] != 0.0 {
                    dir[i] = dir[i].abs() * sign[i].signum();
                }
            }
            pos[0] += dir[0] * far;
            pos[1] += dir[1] * far;
            // The push goes the way the particle was placed.
            let length = dir[0].hypot(dir[1]);
            if length > 1e-6 {
                away = [dir[0] / length, dir[1] / length];
            }
        }
        // Speed away from (or towards) the emitter.
        let outward = mix(num(&emitter["speedmin"], 0.0), num(&emitter["speedmax"], 0.0), r(12));

        // How it moves.
        let mut velocity = [0.0f32; 3];
        if let Some(v) = init("velocityrandom") {
            let (lo, hi) = (vec3(&v["min"], 0.0), vec3(&v["max"], 0.0));
            velocity = std::array::from_fn(|i| mix(lo[i], hi[i], r(20 + i as u64)));
        }
        if let Some(v) = init("turbulentvelocityrandom") {
            // A push inside a cone around `forward` turned by `offset`;
            // `scale` 1 opens the cone to half a turn, 0 closes it.
            let speed = mix(num(&v["speedmin"], 100.0), num(&v["speedmax"], 250.0), r(23));
            let forward = vec3(&v["forward"], 0.0);
            let forward = if forward[0] == 0.0 && forward[1] == 0.0 { [0.0, 1.0] } else { [forward[0], forward[1]] };
            let open = (num(&v["scale"], 1.0) / 2.0).clamp(0.0, 1.0);
            let part = r(24);
            let off = if part > open { part * open } else { part } * std::f32::consts::PI;
            let side = if r(25) < 0.5 { -1.0 } else { 1.0 };
            let a = forward[1].atan2(forward[0]) + num(&v["offset"], 0.0) + side * off;
            velocity[0] += a.cos() * speed;
            velocity[1] += a.sin() * speed;
        }
        velocity[0] += away[0] * outward;
        velocity[1] += away[1] * outward;
        if let Some(field) = &self.field {
            let at =
                self.stepped(n, age.max(0.0), field, [pos[0], pos[1]], [velocity[0] * self.speed_scale, velocity[1] * self.speed_scale]);
            pos[0] = at[0];
            pos[1] = at[1];
        } else {
            let (gravity, drag) = op("movement").map_or(([0.0; 3], 0.0), |m| (vec3(&m["gravity"], 0.0), num(&m["drag"], 0.0)));
            // Time travelled, shortened by drag.
            let travelled = if drag > 0.001 { (1.0 - (-drag * age).exp()) / drag } else { age };
            for i in 0..2 {
                pos[i] += (velocity[i] * travelled + 0.5 * gravity[i] * age * age) * self.speed_scale;
            }
        }
        if let Some(o) = op("oscillateposition") {
            let mask = vec3(&o["mask"], 1.0);
            let amount = mix(num(&o["scalemin"], 0.0), num(&o["scalemax"], 1.0), r(30));
            let speed = mix(num(&o["frequencymin"], 0.0), num(&o["frequencymax"], 1.0), r(31));
            for i in 0..2 {
                let phase = r(32 + i as u64) * TAU;
                pos[i] += mask[i] * amount * ((age * speed + phase).sin() - phase.sin());
            }
        }

        [pos[0], pos[1]]
    }

    /// Where particle `n` is at `age` on a path stepped through `field` from
    /// `start` with `velocity`. Drag acts as in the closed form of `movement`.
    fn stepped(&self, n: i64, age: f32, field: &Field, start: [f32; 2], velocity: [f32; 2]) -> [f32; 2] {
        let born = self.birth(n);
        let mut paths = self.paths.borrow_mut();
        let path = paths.entry(n).or_insert_with(|| vec![[start[0], start[1], velocity[0], velocity[1]]]);
        let want = (age / STEP).floor() as usize + 1;
        let gravity = field.gravity.map(|g| g * self.speed_scale);
        let fade = (-field.drag * STEP).exp();
        while path.len() <= want {
            let [x, y, vx, vy] = *path.last().unwrap();
            let push = field.push([x, y], born + (path.len() - 1) as f32 * STEP, self.mouse.get());
            let a = [gravity[0] + push[0], gravity[1] + push[1]];
            // Exact for a constant push over the step, so strong drag stays stable.
            let next = |v: f32, a: f32| if field.drag > 0.001 { v * fade + a * (1.0 - fade) / field.drag } else { v + a * STEP };
            let (nx, ny) = (next(vx, a[0]), next(vy, a[1]));
            path.push([x + (vx + nx) * 0.5 * STEP, y + (vy + ny) * 0.5 * STEP, nx, ny]);
        }
        let i = ((age / STEP).floor() as usize).min(path.len() - 2);
        let t = (age / STEP - i as f32).clamp(0.0, 1.0);
        let (a, b) = (path[i], path[i + 1]);
        [mix(a[0], b[0], t), mix(a[1], b[1], t)]
    }

    fn sprite(&self, n: i64, age: f32, done: f32) -> Sprite {
        let init = |name: &str| named(&self.def, "initializer", name);
        let op = |name: &str| named(&self.def, "operator", name);
        let r = |k: u64| self.random(n, k);
        let pos = self.position(n, age);

        // How it looks.
        let mut size = init("sizerandom").map_or(20.0, |s| mix(num(&s["min"], 0.0), num(&s["max"], 20.0), r(1))) * self.size_scale;
        if let Some(s) = op("sizechange") {
            let (from, to) = (num(&s["starttime"], 0.0), num(&s["endtime"], 1.0));
            let t = ((done - from) / (to - from).max(0.001)).clamp(0.0, 1.0);
            size *= mix(num(&s["startvalue"], 1.0), num(&s["endvalue"], 0.0), t);
        }
        let mut alpha = init("alpharandom").map_or(1.0, |a| mix(num(&a["min"], 0.0), num(&a["max"], 1.0), r(2)));
        if let Some(f) = op("alphafade") {
            let fade_in = num(&f["fadeintime"], 0.5);
            let fade_out = num(&f["fadeouttime"], 0.5);
            if done < fade_in {
                alpha *= done / fade_in;
            }
            // Fading out starts at that part of the life and lasts to its end.
            if done > fade_out {
                alpha *= (1.0 - done) / (1.0 - fade_out).max(0.001);
            }
        }
        if let Some(o) = op("oscillatealpha") {
            let speed = mix(num(&o["frequencymin"], 0.0), num(&o["frequencymax"], 10.0), r(40));
            let (lo, hi) = (num(&o["scalemin"], 0.0), num(&o["scalemax"], 1.0));
            alpha *= mix(lo, hi, 0.5 + 0.5 * (age * speed + r(41) * TAU).sin());
        }
        if let Some(c) = op("alphachange") {
            alpha *= change(done, num(&c["starttime"], 0.0), num(&c["endtime"], 1.0), num(&c["startvalue"], 1.0), num(&c["endvalue"], 0.0));
        }
        let mut color = init("colorrandom").map_or([1.0; 3], |c| {
            let (lo, hi) = (vec3(&c["min"], 255.0), vec3(&c["max"], 255.0));
            let t = r(3);
            std::array::from_fn(|i| mix(lo[i], hi[i], t) / 255.0)
        });
        // The scene's colour override tints the system's own colours.
        if let Some(tint) = self.color {
            color = std::array::from_fn(|i| color[i] * tint[i]);
        }
        // Over its life the colour is multiplied by one that changes.
        if let Some(c) = op("colorchange") {
            let (from, to) = (num(&c["starttime"], 0.0), num(&c["endtime"], 1.0));
            let (start, end) = (vec3(&c["startvalue"], 0.0), vec3(&c["endvalue"], 0.0));
            color = std::array::from_fn(|i| color[i] * change(done, from, to, start[i], end[i]));
        }
        if let Some((one, two)) = self.blend {
            let t = color[0];
            color = std::array::from_fn(|i| mix(one[i], two[i], t));
            alpha *= 0.5;
        }
        // Every rotation initializer adds its own turn; z is the turn on screen.
        let mut angle = 0.0;
        for (i, rot) in self.def["initializer"].as_array().into_iter().flatten().filter(|x| x["name"] == "rotationrandom").enumerate() {
            let z = |v: &Value, or: f32| numbers(v).last().copied().unwrap_or(or);
            angle += mix(z(&rot["min"], 0.0), z(&rot["max"], TAU), r(4 + 100 * i as u64));
        }
        // A particle only spins under `angularmovement`; its force turns it
        // faster and faster, its drag slows it down as in `movement`.
        if let Some(m) = op("angularmovement") {
            let spin = init("angularvelocityrandom").map_or(0.0, |a| {
                let lo = numbers(&a["min"]).last().copied().unwrap_or(-5.0);
                let hi = numbers(&a["max"]).last().copied().unwrap_or(5.0);
                mix(lo, hi, r(5))
            });
            let force = numbers(&m["force"]).get(2).copied().unwrap_or(0.0);
            let drag = num(&m["drag"], 0.0);
            angle += if drag > 0.001 {
                let end = force / drag;
                end * age + (spin - end) * (1.0 - (-drag * age).exp()) / drag
            } else {
                spin * age + 0.5 * force * age * age
            };
        }
        let frames = self.frames.max(1);
        let frame =
            if self.random_frame { (r(6) * frames as f32) as usize } else { ((done * self.sequence).fract() * frames as f32) as usize };
        Sprite {
            pos,
            size: [size, size * self.aspect],
            v: [0.0, 1.0],
            picture: 0,
            frame: frame.min(frames - 1),
            angle,
            color: [color[0], color[1], color[2], (alpha * self.alpha_scale).clamp(0.0, 1.0)],
        }
    }
}

/// Quads joining `points`; the picture runs along the whole ribbon.
fn ribbon(points: &[[f32; 2]], width: f32, color: [f32; 4], out: &mut Vec<Sprite>) {
    let count = points.len().saturating_sub(1);
    for (i, pair) in points.windows(2).enumerate() {
        let (dx, dy) = (pair[0][0] - pair[1][0], pair[0][1] - pair[1][1]);
        let length = dx.hypot(dy);
        if length < 0.01 {
            continue;
        }
        let fade = 1.0 - i as f32 / count as f32;
        out.push(Sprite {
            pos: [(pair[0][0] + pair[1][0]) / 2.0, (pair[0][1] + pair[1][1]) / 2.0],
            size: [width, length],
            angle: dy.atan2(dx) - TAU / 4.0,
            color: [color[0], color[1], color[2], color[3] * fade],
            v: [i as f32 / count as f32, 1.0 / count as f32],
            picture: 0,
            frame: 0,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_tail_follows_the_path_of_a_moving_particle() {
        let def = json!({"maxcount": 1, "emitter": [{"rate": 1}], "renderer": [{"name": "ropetrail", "length": 0.5}],
            "initializer": [{"name": "lifetimerandom", "min": 9, "max": 9}, {"name": "velocityrandom", "min": "100 0 0", "max": "100 0 0"}],
            "operator": []});
        let mut out = Vec::new();
        System::new(def, &json!({}), 1, false).unwrap().sprites(2.0, &mut out);
        assert_eq!(out.len(), SEGMENTS as usize);
        // 100 units a second for half a second, pointing to the right.
        let total: f32 = out.iter().map(|s| s.size[1]).sum();
        assert!((total - 50.0).abs() < 0.1, "{total}");
        assert!((out[0].angle + TAU / 4.0).abs() < 0.001);
    }

    #[test]
    fn same_time_gives_same_particles_within_the_limit() {
        let def = json!({"maxcount": 10, "emitter": [{"rate": 100}],
            "initializer": [{"name": "lifetimerandom", "min": 2, "max": 2}], "operator": [], "renderer": [{"name": "sprite"}]});
        let system = System::new(def, &json!({}), 7, false).unwrap();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        system.sprites(5.0, &mut a);
        system.sprites(5.0, &mut b);
        assert!(!a.is_empty() && a.len() <= 11);
        assert_eq!(a.iter().map(|s| s.pos).collect::<Vec<_>>(), b.iter().map(|s| s.pos).collect::<Vec<_>>());
    }

    fn one(ops: Value, init: Value) -> System {
        let mut initializer =
            vec![json!({"name": "lifetimerandom", "min": 10, "max": 10}), json!({"name": "sizerandom", "min": 20, "max": 20})];
        initializer.extend(init.as_array().cloned().unwrap_or_default());
        let def = json!({"maxcount": 1, "emitter": [{"rate": 0.1, "distancemax": 0}], "renderer": [{"name": "sprite"}],
            "initializer": initializer, "operator": ops});
        System::new(def, &json!({}), 3, false).unwrap()
    }

    #[test]
    fn colour_and_alpha_change_over_life() {
        let s = one(
            json!([{"name": "colorchange", "startvalue": "1 1 1", "endvalue": "1 0 0", "starttime": 0.2, "endtime": 0.8},
            {"name": "alphachange", "starttime": 0.5}]),
            json!([]),
        );
        let early = s.sprite(0, 1.0, 0.1);
        assert_eq!(early.color, [1.0, 1.0, 1.0, 1.0]);
        let middle = s.sprite(0, 5.0, 0.5);
        assert!((middle.color[1] - 0.5).abs() < 1e-5 && (middle.color[3] - 1.0).abs() < 1e-5);
        let late = s.sprite(0, 9.0, 0.9);
        assert!(late.color[1].abs() < 1e-5 && (late.color[3] - 0.2).abs() < 1e-5, "{:?}", late.color);
    }

    #[test]
    fn spin_needs_angular_movement() {
        let spin = json!([{"name": "angularvelocityrandom", "min": "0 0 2", "max": "0 0 2"}]);
        assert_eq!(one(json!([]), spin.clone()).sprite(0, 1.0, 0.1).angle, 0.0);
        let free = one(json!([{"name": "angularmovement"}]), spin.clone()).sprite(0, 1.0, 0.1).angle;
        assert!((free - 2.0).abs() < 1e-5);
        // A force against the spin stops it and turns it back.
        let pushed = one(json!([{"name": "angularmovement", "force": "0 0 -4"}]), spin).sprite(0, 1.0, 0.1).angle;
        assert!(pushed.abs() < 1e-5, "{pushed}");
    }

    #[test]
    fn a_control_point_pulls_unless_the_mouse_holds_it() {
        let pull = json!([{"name": "controlpointattract", "controlpoint": 0, "origin": "100 0 0", "scale": 100, "threshold": 512}]);
        let s = one(pull.clone(), json!([]));
        // From rest, 100 units/s² for one second: about 50 units.
        let x = s.position(0, 1.0)[0];
        assert!((x - 50.0).abs() < 1.0, "{x}");
        let mut def = s.def.clone();
        def["controlpoint"] = json!([{"id": 0, "flags": 1}]);
        assert!(System::new(def, &json!({}), 3, false).unwrap().field.is_none());
    }

    #[test]
    fn turbulence_moves_particles_the_same_way_every_time() {
        let ops = json!([{"name": "movement", "drag": 2}, {"name": "turbulence", "speedmin": 500, "speedmax": 500, "scale": 0.005}]);
        let (a, b) = (one(ops.clone(), json!([])), one(ops, json!([])));
        let late = a.position(0, 3.0);
        assert!(late[0].hypot(late[1]) > 10.0, "{late:?}");
        // Stepping in one go or in pieces gives the same path.
        b.position(0, 1.0);
        assert_eq!(b.position(0, 3.0), late);
    }

    #[test]
    fn in_a_live_scene_the_mouse_holds_the_control_point() {
        let mut def = one(json!([]), json!([])).def.clone();
        def["operator"] = json!([{"name": "controlpointattract", "controlpoint": 1, "origin": "0 0 0", "scale": 100, "threshold": 512}]);
        def["controlpoint"] = json!([{"id": 1, "flags": 1}]);
        let s = System::new(def, &json!({}), 3, true).unwrap();
        // Without a mouse it does not pull; with one, towards it.
        assert!(s.position(0, 1.0)[0].abs() < 0.01);
        let s2 = System::new(s.def.clone(), &json!({}), 3, true).unwrap();
        s2.set_mouse(Some([100.0, 0.0]));
        let x = s2.position(0, 1.0)[0];
        assert!((x - 50.0).abs() < 1.0, "{x}");
    }

    #[test]
    fn an_emitter_under_the_mouse_leaves_its_particles_where_they_were_born() {
        let def = json!({"maxcount": 50, "emitter": [{"rate": 10, "distancemax": 0, "flags": 2}], "renderer": [{"name": "sprite"}],
            "initializer": [{"name": "lifetimerandom", "min": 5, "max": 5}], "operator": []});
        let s = System::new(def.clone(), &json!({}), 3, true).unwrap();
        s.set_mouse(Some([100.0, 0.0]));
        let mut out = Vec::new();
        s.sprites(1.0, &mut out);
        s.set_mouse(Some([-100.0, 0.0]));
        s.sprites(2.0, &mut out);
        let (old, new): (Vec<_>, Vec<_>) = out.iter().map(|p| p.pos[0]).partition(|x| *x > 0.0);
        assert!(old.len() >= 9 && new.len() >= 9 && old.iter().all(|x| (x - 100.0).abs() < 0.1), "{old:?} {new:?}");
        // A video keeps it at its origin.
        let video = System::new(def, &json!({}), 3, false).unwrap();
        video.set_mouse(Some([100.0, 0.0]));
        video.sprites(1.0, &mut out);
        assert!(out.iter().all(|p| p.pos[0].abs() < 0.01));
    }

    fn burst(count: u32, life: f32) -> System {
        let def = json!({"maxcount": 500, "emitter": [{"rate": 0, "instantaneous": count, "distancemax": 0}], "renderer": [{"name": "sprite"}],
            "initializer": [{"name": "lifetimerandom", "min": life, "max": life}], "operator": []});
        System::new(def, &json!({}), 5, false).unwrap()
    }

    #[test]
    fn an_instantaneous_emitter_puts_out_everything_at_once() {
        let s = burst(30, 1.0);
        let mut out = Vec::new();
        s.sprites(0.5, &mut out);
        assert_eq!(out.len(), 30);
        s.sprites(1.5, &mut out);
        assert!(out.is_empty());
    }

    #[test]
    fn children_start_at_birth_and_death_of_particles() {
        // One particle a second, living half a second, moving right at 100/s.
        let parent = || {
            let def = json!({"maxcount": 10, "emitter": [{"rate": 1, "distancemax": 0}], "renderer": [{"name": "sprite"}],
                "initializer": [{"name": "lifetimerandom", "min": 0.5, "max": 0.5}, {"name": "velocityrandom", "min": "100 0 0", "max": "100 0 0"}],
                "operator": []});
            System::new(def, &json!({}), 9, false).unwrap()
        };
        let mut out = Vec::new();

        let mut on_death = parent();
        on_death.attach(burst(4, 1.0), Spawn::Death, [0.0, 0.0], 1.0);
        // Particle 3 was born at 3 and died at 3.5, 50 units to the right.
        on_death.sprites(3.7, &mut out);
        let bursts: Vec<_> = out.iter().filter(|p| p.picture == 1).collect();
        assert!(bursts.len() >= 4 && bursts.iter().any(|p| (p.pos[0] - 50.0).abs() < 0.01), "{}", bursts.len());

        let mut on_birth = parent();
        on_birth.attach(burst(4, 2.0), Spawn::Birth, [10.0, 0.0], 1.0);
        // Particle 3 lives on at 3.2 and its sparks move with it (20 units + offset).
        on_birth.sprites(3.2, &mut out);
        assert!(out.iter().any(|p| p.picture == 1 && (p.pos[0] - 30.0).abs() < 0.01));

        let mut beside = parent();
        beside.attach(parent(), Spawn::Static, [0.0, 500.0], 1.0);
        beside.sprites(3.2, &mut out);
        assert!(out.iter().any(|p| p.picture == 1 && p.pos[1] == 500.0));
    }

    #[test]
    fn sign_and_directions_aim_the_push() {
        let def = json!({"maxcount": 100, "emitter": [{"rate": 0, "instantaneous": 100, "distancemin": 16, "distancemax": 32,
            "directions": "0.1 1 0", "sign": "0 1 0", "speedmin": 1000, "speedmax": 1000}], "renderer": [{"name": "sprite"}],
            "initializer": [{"name": "lifetimerandom", "min": 5, "max": 5}], "operator": []});
        let s = System::new(def, &json!({}), 2, false).unwrap();
        let mut out = Vec::new();
        s.sprites(0.5, &mut out);
        // All above the emitter, mostly straight up.
        assert!(out.iter().all(|p| p.pos[1] >= 0.0));
        let (x, y): (f32, f32) = out.iter().fold((0.0, 0.0), |(x, y), p| (x + p.pos[0].abs(), y + p.pos[1]));
        assert!(y > 2.0 * x, "{x} {y}");
    }

    /// Rate `rate`, `burst` at once, two-second lives and turbulence.
    fn swirl(rate: f32, burst: u32) -> System {
        let def = json!({"maxcount": 1000, "emitter": [{"rate": rate, "instantaneous": burst, "distancemax": 50}], "renderer": [{"name": "sprite"}],
            "initializer": [{"name": "lifetimerandom", "min": 2, "max": 2}, {"name": "velocityrandom", "min": "-20 -20 0", "max": "20 20 0"}],
            "operator": [{"name": "movement", "drag": 1}, {"name": "turbulence", "speedmin": 300, "speedmax": 600, "scale": 0.005}]});
        System::new(def, &json!({}), 11, false).unwrap()
    }

    /// Every position drawn, as one number.
    fn hash(out: &[Sprite]) -> u64 {
        out.iter()
            .flat_map(|p| [p.pos[0].to_bits(), p.pos[1].to_bits(), p.picture as u32])
            .fold(0xcbf2_9ce4_8422_2325, |h, x| (h ^ x as u64).wrapping_mul(0x100_0000_01b3))
    }

    // The hashes below were taken before paths of children were dropped:
    // dropping a path only means stepping it again, to the same positions.

    #[test]
    fn a_static_child_keeps_only_paths_of_living_particles() {
        let mut parent = swirl(50.0, 0);
        parent.attach(swirl(50.0, 0), Spawn::Static, [0.0, 100.0], 1.0);
        let mut out = Vec::new();
        let mut most = 0;
        // Five minutes at 30 frames a second, as the live renderer draws them.
        for f in 0..=9000u32 {
            parent.sprites(f as f32 / 30.0, &mut out);
            most = most.max(parent.children[0].system.paths.borrow().len());
            let want = match f {
                300 => 0xd18f_df5d_c2b9_a3ae,
                1800 => 0xa7ce_721e_b199_7598,
                9000 => 0x2e62_2033_8405_047c,
                _ => continue,
            };
            assert_eq!((out.len(), hash(&out)), (200, want), "frame {f}");
        }
        assert!(parent.paths.borrow().len() <= 102 && most <= 102, "{} {most}", parent.paths.borrow().len());
    }

    #[test]
    fn children_of_particles_move_as_before() {
        let mut events = swirl(5.0, 0);
        events.attach(swirl(10.0, 3), Spawn::Birth, [0.0, 0.0], 1.0);
        events.attach(swirl(0.0, 6), Spawn::Death, [0.0, 0.0], 1.0);
        events.attach(swirl(10.0, 2), Spawn::Follow, [0.0, 0.0], 1.0);
        let want = [
            (446, 0xa14b_5444_b490_aec8),
            (430, 0x95d8_83c4_ab67_4559),
            (440, 0x689f_4336_c021_0841),
            (440, 0x5c0b_783e_264b_1675),
            (430, 0x7725_395c_532e_d6a5),
            (440, 0x5fe3_2b1c_8eaf_a8a6),
        ];
        let mut out = Vec::new();
        for f in 0..=600u32 {
            events.sprites(f as f32 / 30.0, &mut out);
            if f % 100 == 3 {
                assert_eq!((out.len(), hash(&out)), want[f as usize / 100], "frame {f}");
            }
        }
    }

    #[test]
    fn a_burst_does_not_drop_paths_of_other_particles() {
        let s = swirl(1.0, 20);
        let want = [(22, 0xee87_9848_35d9_6cfc), (22, 0xee03_77c3_ffdb_2d47), (2, 0xd017_875d_a9ff_845a)];
        let mut out = Vec::new();
        for f in 0..=90u32 {
            s.sprites(f as f32 / 30.0, &mut out);
            if f % 30 == 28 {
                assert_eq!((out.len(), hash(&out)), want[f as usize / 30], "frame {f}");
            }
        }
        // At 1.5 s the oldest living particles are the burst; particle 0,
        // born with them, keeps its path into the next frame.
        s.sprites(1.5, &mut out);
        s.forget(1.5 + 1.0 / 30.0 - 2.0, 1.5 + 1.0 / 30.0);
        assert!(s.paths.borrow().contains_key(&0) && s.paths.borrow().contains_key(&BURST));
    }
}
