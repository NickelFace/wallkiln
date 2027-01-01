// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! particles.rs — sprite particles as a pure function of time.
//!
//! Particle number `n` is born at `n / rate`; everything about it follows from
//! `n` and its age, so any moment can be drawn without simulating the past.
//! Forces that depend on where a particle is (turbulence, control points)
//! have no closed form: such paths are stepped from birth and remembered.

use crate::path::{Path, Pull, Travel};
use crate::remap::{Inherit, Remap, Rule, State};
use crate::swarm::{Flock, Pulses, Shell, Spot, Spots};
use crate::we::numbers;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::f32::consts::TAU;
use std::rc::Rc;

/// One sprite, in the particle system's own coordinates (y points up).
pub struct Sprite {
    /// The last number is 0 in a flat scene.
    pub pos: [f32; 3],
    /// Width and height of the quad.
    pub size: [f32; 2],
    pub angle: f32,
    /// Where its height points, for one that lies along its way.
    pub along: Option<[f32; 3]>,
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

    /// Take `what` from the particle this one belongs to. An opacity it is born with goes on to fade as its own.
    fn inherit(&mut self, what: Inherit, birth: bool, from: &Sprite) {
        match what {
            Inherit::Look(color, opacity, multiply) => {
                for i in 0..3 {
                    if color {
                        self.color[i] = if multiply { self.color[i] * from.color[i] } else { from.color[i] };
                    }
                }
                if opacity {
                    self.color[3] = if multiply || birth { self.color[3] * from.color[3] } else { from.color[3] };
                }
            }
            Inherit::Size(multiply) => {
                let by = if multiply { from.size[0] } else { from.size[0] / self.size[0].max(1e-6) };
                self.size = self.size.map(|s| s * by);
            }
            Inherit::Rotation(add) => self.angle = if add { self.angle + from.angle } else { from.angle },
        }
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

/// Numbers of the particles a script puts out, above those of a burst.
const EMITTED: i64 = 1 << 41;

/// What a script tells a system to do.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Order {
    /// Go on after a pause; after a stop, start over.
    Play,
    /// Put out nothing new.
    Pause,
    /// The same, and drop what is there.
    Stop,
    /// Put out this many at once, whether it runs or not.
    Emit(u32),
}

/// What scripts did to a system so far, in the system's time.
struct Orders {
    /// From when to when nothing new came out; the last may still go on.
    quiet: Vec<(f32, f32)>,
    /// Particles born before are gone.
    cleared: f32,
    /// First number, how many, and when.
    emitted: Vec<(i64, u32, f32)>,
    next: i64,
    last: f32,
}

impl Default for Orders {
    fn default() -> Self {
        Self { quiet: Vec::new(), cleared: f32::NEG_INFINITY, emitted: Vec::new(), next: EMITTED, last: 0.0 }
    }
}

impl Orders {
    fn paused(&self) -> bool {
        self.quiet.last().is_some_and(|q| q.1 == f32::INFINITY)
    }

    /// The time of a live scene starts over now and then: what is on goes on, the rest is over.
    fn at(&mut self, time: f32) {
        if time < self.last - 1.0 {
            let paused = self.paused();
            *self = Self { next: self.next, ..Self::default() };
            if paused {
                self.quiet.push((f32::NEG_INFINITY, f32::INFINITY));
            }
        }
        self.last = time;
    }
}

/// How sprites are turned in a 3D scene (`orientation` of their renderer).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Facing {
    Viewer,
    /// Flat on a plane that looks along this axis of the system.
    Fixed([f32; 3]),
    /// Standing along this axis, and as far as that allows towards the viewer.
    Upright([f32; 3]),
}

impl Facing {
    fn of(renderer: &Value) -> Self {
        let given = vec3(&renderer["axis"], 0.0);
        let none = given == [0.0; 3];
        match renderer["orientation"].as_str() {
            Some("fixed") => Self::Fixed(axis(&renderer["axis"])),
            Some("upright") => Self::Upright(if none { [0.0, 1.0, 0.0] } else { axis(&renderer["axis"]) }),
            _ => Self::Viewer,
        }
    }
}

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
    origin: [f32; 3],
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
    mask: [bool; 3],
}

/// A pull towards (negative `scale`: a push away from) a control point.
struct Attract {
    at: [f32; 3],
    /// The point is the mouse: `at` is then only an offset from it.
    mouse: bool,
    scale: f32,
    threshold: f32,
}

/// A push around an axis through a control point (`vortex`), clockwise for one who looks against
/// the axis. It blends from the inner speed to the outer one between the two distances.
struct Vortex {
    centre: Point,
    axis: [f32; 3],
    /// The distance is from the axis, not from the point.
    endless: bool,
    distance: (f32, f32),
    speed: (f32, f32),
    /// A pull to the axis (`vortex_v2`).
    pull: f32,
    ring: Option<Ring>,
}

/// A vortex that turns only in a ring, and pulls in what comes near it from outside.
struct Ring {
    radius: f32,
    width: f32,
    reach: f32,
    force: f32,
}

impl Vortex {
    fn push(&self, pos: [f32; 3], mouse: Option<[f32; 3]>) -> [f32; 3] {
        let Some(centre) = self.centre.now(mouse) else { return [0.0; 3] };
        let mut r: [f32; 3] = std::array::from_fn(|i| pos[i] - centre[i]);
        if self.endless {
            let along = dot(r, self.axis);
            r = std::array::from_fn(|i| r[i] - self.axis[i] * along);
        }
        let way = cross(r, self.axis);
        let length = dot(way, way).sqrt();
        if length < 1e-3 {
            return [0.0; 3];
        }
        let far = dot(r, r).sqrt();
        let (inner, outer) = self.distance;
        let mut pull = self.pull;
        let speed = if let Some(ring) = &self.ring {
            let (inside, outside) = (ring.radius - ring.width / 2.0, ring.radius + ring.width / 2.0);
            if far < inside || far > outside + ring.reach {
                0.0
            } else if far <= outside {
                mix(self.speed.0, self.speed.1, (far - inside) / ring.width.max(1e-3))
            } else {
                let away = (far - outside) / ring.reach.max(1e-3);
                pull += ring.force * away;
                self.speed.1 * (1.0 - away)
            }
        } else if far <= inner {
            self.speed.0
        } else if far >= outer {
            self.speed.1
        } else {
            mix(self.speed.0, self.speed.1, (far - inner) / (outer - inner))
        };
        std::array::from_fn(|i| way[i] / length * speed - r[i] / far * pull)
    }
}

/// A control point as the steps of a system see it.
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub at: [f32; 3],
    /// It is the mouse: `at` is then only an offset from it.
    pub mouse: bool,
}

impl Point {
    /// Number `id` of `def`. The scene's `object` may put it elsewhere (`controlpoint1` and so on
    /// of its override), and says where the system stands, for points placed in the scene.
    pub fn of(def: &Value, id: i64, object: &Value) -> Self {
        let point = def["controlpoint"].as_array().into_iter().flatten().find(|c| c["id"].as_i64().unwrap_or(0) == id);
        let Some(c) = point else { return Self::default() };
        let flags = c["flags"].as_i64().unwrap_or(0);
        let own = &object["instanceoverride"][format!("controlpoint{id}")];
        let offset = vec3(if own.is_null() { &c["offset"] } else { own }, 0.0);
        if flags & 1 != 0 {
            Self { at: [0.0; 3], mouse: true }
        } else if flags & 2 != 0 {
            let (origin, scale) = (vec3(&object["origin"], 0.0), vec3(&object["scale"], 1.0));
            let [x, y, z]: [f32; 3] = std::array::from_fn(|i| offset[i] - origin[i]);
            let (sin, cos) = (-vec3(&object["angles"], 0.0)[2]).sin_cos();
            let turned = [x * cos - y * sin, x * sin + y * cos, z];
            Self { at: std::array::from_fn(|i| if scale[i] == 0.0 { 0.0 } else { turned[i] / scale[i] }), mouse: false }
        } else {
            Self { at: offset, mouse: false }
        }
    }

    /// `None` for the mouse while it is not known.
    pub fn now(&self, mouse: Option<[f32; 3]>) -> Option<[f32; 3]> {
        if !self.mouse {
            return Some(self.at);
        }
        mouse.map(|m| std::array::from_fn(|i| m[i] + self.at[i]))
    }
}

/// Places given to particles in turn (`mapsequence…`).
struct Sequence {
    kind: Turn,
    count: f32,
    bounds: [f32; 2],
    /// There and back again, instead of starting over.
    mirror: bool,
}

enum Turn {
    /// On a circle around a point, as far from it as the emitter puts them.
    Around { centre: Point, axis: [f32; 3], speed: [[f32; 3]; 2] },
    /// On the line between two points.
    Between(Point, Point),
}

impl Sequence {
    fn all(def: &Value, object: &Value) -> Vec<Self> {
        let of = |i: &Value| {
            let point = |k: &str, or: f32| Point::of(def, num(&i[k], or) as i64, object);
            let kind = match i["name"].as_str()? {
                "mapsequencearoundcontrolpoint" => Turn::Around {
                    centre: point("controlpoint", 0.0),
                    axis: axis(&i["axis"]),
                    speed: [vec3(&i["speedmin"], 0.0), vec3(&i["speedmax"], 0.0)],
                },
                "mapsequencebetweencontrolpoints" => Turn::Between(point("controlpointstart", 0.0), point("controlpointend", 1.0)),
                _ => return None,
            };
            let bounds = match numbers(&i["bounds"])[..] {
                [a, b, ..] => [a, b],
                _ => [0.0, 1.0],
            };
            Some(Self { kind, count: num(&i["count"], 10.0).max(1.0), bounds, mirror: i["limitbehavior"] == "mirror" })
        };
        def["initializer"].as_array().into_iter().flatten().filter_map(of).collect()
    }

    /// Where in the bounds particle `n` is. A count such as 3.02 makes a circle turn slowly.
    fn part(&self, n: i64) -> f32 {
        let n = if n >= EMITTED {
            n - EMITTED
        } else if n >= BURST {
            n - BURST
        } else {
            n
        } as f64;
        // The two ends of a circle are one place; on a line both get a particle.
        let steps = match self.kind {
            Turn::Around { .. } => self.count as f64,
            Turn::Between(..) => (self.count as f64 - 1.0).max(1.0),
        };
        let t = if self.mirror {
            let t = (n / steps).rem_euclid(2.0);
            if t > 1.0 {
                2.0 - t
            } else {
                t
            }
        } else {
            n.rem_euclid(self.count as f64) / steps
        };
        mix(self.bounds[0], self.bounds[1], (t as f32).min(1.0))
    }
}

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// An axis of length 1; towards the viewer when none is given.
pub fn axis(v: &Value) -> [f32; 3] {
    let a = vec3(v, 0.0);
    let length = dot(a, a).sqrt();
    if length < 1e-6 {
        [0.0, 0.0, 1.0]
    } else {
        a.map(|x| x / length)
    }
}

/// Forces that need a stepped path.
struct Field {
    gravity: [f32; 3],
    drag: f32,
    turbulence: Option<Turbulence>,
    attract: Vec<Attract>,
    vortices: Vec<Vortex>,
    rules: Vec<Rule>,
    flock: Option<Flock>,
    /// Forces of a path.
    pulls: Vec<Pull>,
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
    /// The most that may be alive at once.
    most: usize,
    orders: Box<RefCell<Orders>>,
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
    /// It stands in a 3D scene: its particles also have a place in depth.
    pub deep: bool,
    facing: Facing,
    /// One random frame per particle instead of playing them over its life.
    random_frame: bool,
    sequence: f32,
    /// The two colours a particle shader mixes by the particle's red channel
    /// (`USERCOLORBLEND`), instead of using the particle's own colour.
    pub blend: Option<([f32; 3], [f32; 3])>,
    field: Option<Field>,
    sequences: Vec<Sequence>,
    /// Steps that turn one value into another: at birth, and all the time (looks only; the rest is in `field`).
    remaps: (Vec<Remap>, Vec<Remap>),
    /// What it takes from the particle it belongs to, as it is born and all the time.
    inherits: Vec<(bool, Inherit)>,
    /// Left, bottom, right and top of the scene in the system's own units, once known.
    bounds: Cell<Option<[f32; 4]>>,
    /// Stepped paths by particle number: position and velocity every `STEP`.
    paths: RefCell<HashMap<i64, Vec<[f32; 6]>>>,
    /// The mouse in the system's own units, while a live scene knows it.
    mouse: Cell<Option<[f32; 3]>>,
    /// What the others do to each particle of a flock, and up to which step of the system's time.
    pushed: RefCell<HashMap<i64, [f32; 3]>>,
    flown: Cell<Option<i64>>,
    /// When the emitter works and rests, if it does.
    pulses: Option<Pulses>,
    /// Models in the way.
    shell: RefCell<Rc<Shell>>,
    /// The picture its particles come out of.
    spots: RefCell<Option<Spots>>,
    /// The path they come out of or follow, in its own units, and how they go along it.
    path: RefCell<Option<Path>>,
    /// Which way the plane of that path looks.
    plane: Cell<[f32; 3]>,
    travel: Option<Travel>,
    /// The emitter sits under the mouse (live scenes only).
    follows_mouse: bool,
    /// Its particles take the colour of the picture where they come out.
    copies: bool,
    /// Where the mouse was when each particle of such an emitter was born, or its place in the picture.
    starts: RefCell<HashMap<i64, Spot>>,
    /// Where on a path particles came out, and which way it went there.
    left: RefCell<HashMap<i64, [[f32; 3]; 2]>>,
}

pub fn num(v: &Value, or: f32) -> f32 {
    numbers(v).first().copied().unwrap_or(or)
}

/// Three numbers; one number stands for all three.
pub fn vec3(v: &Value, or: f32) -> [f32; 3] {
    crate::we::vec3(v, [or; 3])
}

/// What moves particles: only the first such step counts.
fn first_movement(def: &Value) -> Option<&Value> {
    def["operator"].as_array()?.iter().find(|o| o["name"] == "movement" || o["name"] == "movementpath")
}

fn named<'a>(def: &'a Value, group: &str, name: &str) -> Option<&'a Value> {
    def[group].as_array()?.iter().find(|x| x["name"] == name)
}

pub fn mix(a: f32, b: f32, t: f32) -> f32 {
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
pub fn random(seed: u64, n: i64, k: u64) -> f32 {
    let mut x = seed ^ (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k.wrapping_mul(0xD1B5_4A32_D192_ED03);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// Gradient noise in three dimensions (Perlin's improved noise), about -1..1.
pub fn noise(p: [f64; 3]) -> f64 {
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
    fn new(def: &Value, seed: u64, live: bool, object: &Value) -> Option<Self> {
        let op = |name: &str| named(def, "operator", name);
        let turbulence = op("turbulence").map(|t| {
            let mask = vec3(&t["mask"], 1.0);
            // One speed and phase for the whole system.
            Turbulence {
                speed: mix(num(&t["speedmin"], 500.0), num(&t["speedmax"], 1000.0), random(seed, -1, 900)),
                phase: mix(num(&t["phasemin"], 0.0), num(&t["phasemax"], 0.0), random(seed, -1, 901)),
                timescale: num(&t["timescale"], 20.0),
                scale: num(&t["scale"], 0.01),
                mask: mask.map(|m| m != 0.0),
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
                    at: std::array::from_fn(|i| offset[i] + origin[i]),
                    mouse,
                    scale: num(&o["scale"], 512.0),
                    threshold: num(&o["threshold"], 512.0),
                })
            })
            .collect();
        let vortices: Vec<Vortex> = def["operator"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|o| o["name"] == "vortex" || o["name"] == "vortex_v2")
            .map(|o| {
                let mut centre = Point::of(def, num(&o["controlpoint"], 0.0) as i64, object);
                let offset = vec3(&o["offset"], 0.0);
                centre.at = std::array::from_fn(|i| centre.at[i] + offset[i]);
                let flags = if o["name"] == "vortex_v2" { o["flags"].as_i64().unwrap_or(0) } else { 0 };
                Vortex {
                    centre,
                    // How strong they are when nothing is said is a guess.
                    pull: if flags & 2 != 0 { num(&o["centerforce"], 0.0) } else { 0.0 },
                    ring: (flags & 4 != 0).then(|| Ring {
                        radius: num(&o["ringradius"], 300.0),
                        width: num(&o["ringwidth"], 50.0),
                        reach: num(&o["ringpulldistance"], 50.0),
                        force: num(&o["ringpullforce"], 10.0),
                    }),
                    axis: axis(&o["axis"]),
                    endless: o["flags"].as_i64().unwrap_or(0) & 1 != 0,
                    distance: (num(&o["distanceinner"], 500.0), num(&o["distanceouter"], 650.0)),
                    speed: (num(&o["speedinner"], 2500.0), num(&o["speedouter"], 0.0)),
                }
            })
            .filter(|v| live || !v.centre.mouse)
            .collect();
        let rules = Rule::all(def, object, seed, live);
        let flock = op("boids").map(Flock::of);
        let pulls: Vec<Pull> =
            def["operator"].as_array().into_iter().flatten().filter(|o| o["name"] == "forcepath").map(Pull::of).collect();
        if turbulence.is_none() && attract.is_empty() && vortices.is_empty() && rules.is_empty() && flock.is_none() && pulls.is_empty() {
            return None;
        }
        let movement = first_movement(def);
        Some(Field {
            gravity: movement.map_or([0.0; 3], |m| vec3(&m["gravity"], 0.0)),
            drag: movement.map_or(0.0, |m| num(&m["drag"], 0.0)),
            turbulence,
            attract,
            vortices,
            rules,
            flock,
            pulls,
        })
    }

    /// Acceleration at `pos` and system time `time`, besides gravity and drag. `deep`: in a 3D scene.
    fn push(&self, pos: [f32; 3], time: f32, mouse: Option<[f32; 3]>, deep: bool) -> [f32; 3] {
        let mut a = [0.0f32; 3];
        let depth = |z: f32| if deep { z } else { 0.0 };
        if let Some(t) = &self.turbulence {
            let k = (t.scale * 2.0) as f64;
            let p = [(pos[0] + t.phase + t.timescale * time) as f64 * k, pos[1] as f64 * k, depth(pos[2]) as f64 * k];
            let c = curl(p);
            let length = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt();
            if length > 1e-9 {
                for i in 0..if deep { 3 } else { 2 } {
                    if t.mask[i] {
                        a[i] += (c[i] / length) as f32 * t.speed;
                    }
                }
            }
        }
        for c in &self.attract {
            let at = match (c.mouse, mouse) {
                (false, _) => c.at,
                (true, Some(m)) => std::array::from_fn(|i| m[i] + c.at[i]),
                (true, None) => continue,
            };
            let d = [at[0] - pos[0], at[1] - pos[1], depth(at[2] - pos[2])];
            let distance = d[0].hypot(d[1]).hypot(d[2]);
            if distance < c.threshold && distance > 1e-3 {
                a = std::array::from_fn(|i| a[i] + d[i] / distance * c.scale);
            }
        }
        for v in &self.vortices {
            let push = v.push(pos, mouse);
            a = std::array::from_fn(|i| a[i] + push[i]);
        }
        a
    }
}

impl System {
    /// Run `child` as `spawn` says, `origin` away from this system's origin.
    pub fn attach(&mut self, child: System, spawn: Spawn, origin: [f32; 3], probability: f32) {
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
        let pulses = Pulses::of(&def["emitter"][0], seed);
        if !pulses.as_ref().is_some_and(|p| p.most > 0 && p.most as f32 <= most) {
            rate = rate.min(most / longest);
        }
        let burst = (num(&def["emitter"][0]["instantaneous"], 0.0).max(0.0) * count).min(most) as u32;
        let color = if o["colorn"].is_null() {
            (!o["color"].is_null()).then(|| vec3(&o["color"], 255.0).map(|c| c / 255.0))
        } else {
            Some(vec3(&o["colorn"], 1.0))
        };
        let steps = |group: &str, name: &'static str| def[group].as_array().into_iter().flatten().filter(move |s| s["name"] == name);
        let remaps = |group: &str, name: &'static str| -> Vec<Remap> {
            steps(group, name).filter_map(|s| Remap::of(s, &def, object, seed)).collect()
        };
        Some(Self {
            shape,
            aspect: 1.0,
            children: Vec::new(),
            seed,
            rate,
            burst,
            most: most as usize,
            orders: Box::default(),
            life,
            size_scale: num(&o["size"], 1.0),
            speed_scale: num(&o["speed"], 1.0),
            life_scale,
            alpha_scale: num(&o["alpha"], 1.0),
            time_scale: num(&o["rate"], 1.0).max(0.0),
            color,
            frames: 1,
            deep: false,
            facing: Facing::of(r),
            random_frame: def["animationmode"] == "randomframe",
            sequence: num(&def["sequencemultiplier"], 1.0),
            blend: None,
            field: Field::new(&def, seed, live, object),
            sequences: Sequence::all(&def, object),
            remaps: (remaps("initializer", "remapinitialvalue"), remaps("operator", "remapvalue")),
            inherits: [("initializer", true, "inheritinitialvaluefromevent"), ("operator", false, "inheritvaluefromevent")]
                .into_iter()
                .flat_map(|(group, birth, name)| steps(group, name).filter_map(Inherit::of).map(move |i| (birth, i)).collect::<Vec<_>>())
                .collect(),
            bounds: Cell::new(None),
            paths: RefCell::new(HashMap::new()),
            mouse: Cell::new(None),
            pushed: RefCell::default(),
            flown: Cell::new(None),
            pulses,
            shell: RefCell::default(),
            spots: RefCell::new(None),
            path: RefCell::new(None),
            plane: Cell::new([0.0, 0.0, 1.0]),
            travel: first_movement(&def).filter(|m| m["name"] == "movementpath").map(Travel::of),
            follows_mouse: live && def["emitter"][0]["flags"].as_i64().unwrap_or(0) & 2 != 0,
            // Which flag says so is written nowhere: a guess is that it is one of those that other
            // emitters do not have.
            copies: copies_color(&def["emitter"][0]),
            starts: RefCell::new(HashMap::new()),
            left: RefCell::default(),
            def,
        })
    }

    /// Tell the system (and those attached to it) where the mouse is, in its own units.
    pub fn set_mouse(&self, at: Option<[f32; 3]>) {
        self.mouse.set(at);
        for c in &self.children {
            c.system.set_mouse(at.map(|m| std::array::from_fn(|i| m[i] - c.origin[i])));
        }
    }

    /// Tell the system where the edges of the scene are, in its own units.
    pub fn set_bounds(&self, [left, bottom, right, top]: [f32; 4]) {
        self.bounds.set(Some([left, bottom, right, top]));
        for c in &self.children {
            let [x, y, _] = c.origin;
            c.system.set_bounds([left - x, bottom - y, right - x, top - y]);
        }
    }

    /// Whether its particles come out of a picture (`layerimage`), and whether they hit models.
    pub fn needs(&self) -> (bool, bool) {
        let hits = |s: &System| {
            let steps = s.def["operator"].as_array().into_iter().flatten();
            steps.filter_map(|o| o["name"].as_str()).any(|n| n.starts_with("collisionmodel"))
        };
        let beside = self.children.iter().filter(|c| c.spawn == Spawn::Static);
        (self.def["emitter"][0]["name"] == "layerimage", hits(self) || beside.into_iter().any(|c| hits(&c.system)))
    }

    /// The picture the particles come out of.
    pub fn set_spots(&self, spots: Spots) {
        *self.spots.borrow_mut() = Some(spots);
    }

    /// Whether its particles, or those of a system beside it, have to do with a path.
    pub fn needs_path(&self) -> bool {
        self.travel.is_some()
            || self.def["emitter"][0]["name"] == "layerpath"
            || self.field.as_ref().is_some_and(|f| !f.pulls.is_empty())
            || self.children.iter().any(|c| c.spawn == Spawn::Static && c.system.needs_path())
    }

    /// `plane`: which way its plane looks, in the system's own units.
    pub fn set_path(&self, path: Option<Path>, plane: [f32; 3]) {
        for c in self.children.iter().filter(|c| c.spawn == Spawn::Static) {
            let own = |p: [f32; 3]| std::array::from_fn(|i| p[i] - c.origin[i]);
            c.system.set_path(path.as_ref().and_then(|p| p.map(own)), plane);
        }
        self.plane.set(plane);
        *self.path.borrow_mut() = path;
    }

    /// Where on the path (0..1) an emitter on one puts out a particle.
    fn on_path(&self, n: i64) -> Option<f32> {
        let e = &self.def["emitter"][0];
        if e["name"] != "layerpath" {
            return None;
        }
        let (start, end) = (num(&e["start"], 0.0), num(&e["end"], 1.0));
        let in_turn = e["sequential"] == true || num(&e["distribution"], 0.0) != 0.0;
        let part = if in_turn {
            let count = num(&e["sequencecount"], 10.0).max(1.0);
            (self.turn(n).1 as f32).rem_euclid(count) / (count - 1.0).max(1.0)
        } else {
            self.random(n, 11)
        };
        Some(mix(start, end, part))
    }

    /// How the sprites with this `picture` are turned in a 3D scene.
    pub fn facing(&self, picture: usize) -> Facing {
        picture.checked_sub(1).and_then(|i| self.children.get(i)).map_or(self.facing, |c| c.system.facing)
    }

    /// Models in the way of particles. Children that stand elsewhere than this system do not meet them.
    pub fn set_shell(&self, shell: Rc<Shell>) {
        for c in self.children.iter().filter(|c| c.spawn == Spawn::Static && c.origin == [0.0; 3]) {
            c.system.set_shell(shell.clone());
        }
        *self.shell.borrow_mut() = shell;
    }

    /// Let a flock fly on up to `time`: every step of one depends on where the others are.
    fn fly(&self, time: f32) {
        let Some(flock) = self.field.as_ref().and_then(|f| f.flock.as_ref()) else { return };
        let now = (time / STEP).floor() as i64;
        // It gets going for as long as two lives, at most ten seconds.
        let warm = ((self.longest() * 2.0).min(10.0) / STEP) as i64;
        let from = match self.flown.get() {
            Some(last) if last <= now && now - last <= warm => last,
            _ => {
                self.paths.borrow_mut().clear();
                self.pushed.borrow_mut().clear();
                now - warm
            }
        };
        for tick in from + 1..=now {
            let alive = self.alive(tick as f32 * STEP);
            let all: Vec<(i64, [f32; 6])> = {
                let paths = self.paths.borrow();
                let state = |&(n, age, _): &(i64, f32, f32)| {
                    let path = paths.get(&n)?;
                    let mut state = path[((age / STEP) as usize).min(path.len() - 1)];
                    if !self.deep {
                        (state[2], state[5]) = (0.0, 0.0);
                    }
                    Some((n, state))
                };
                alive.iter().filter_map(state).collect()
            };
            flock.pushes(&all, &mut self.pushed.borrow_mut());
            for (n, age, _) in alive {
                self.position(n, age);
            }
        }
        self.flown.set(Some(now));
    }

    /// The span of work a particle was put out in, and its place among those of that span.
    fn turn(&self, n: i64) -> (usize, i64) {
        match self.pulses.as_ref().filter(|_| n < BURST).and_then(|p| p.at(self.birth(n))) {
            Some((span, start)) => (span, n - (start * self.rate).ceil() as i64),
            None => (0, n),
        }
    }

    /// Do what a script says at `time`.
    pub fn order(&self, order: Order, time: f32) {
        self.obey(order, time * self.time_scale);
    }

    fn obey(&self, order: Order, time: f32) {
        self.orders.borrow_mut().at(time);
        if let Order::Emit(count) = order {
            self.emit(count, time);
            return;
        }
        // Those that stand beside this system stop and go with it.
        for c in self.children.iter().filter(|c| c.spawn == Spawn::Static) {
            c.system.obey(order, time);
        }
        let mut orders = self.orders.borrow_mut();
        let paused = orders.paused();
        match order {
            Order::Play if paused => {
                orders.quiet.last_mut().unwrap().1 = time;
                // After a stop it begins again, with what it puts out at the start.
                if orders.cleared == orders.quiet.last().unwrap().0 && self.burst > 0 {
                    drop(orders);
                    self.emit(self.burst, time);
                }
            }
            Order::Pause | Order::Stop => {
                if order == Order::Stop {
                    orders.cleared = time;
                    orders.emitted.clear();
                    if paused {
                        orders.quiet.last_mut().unwrap().0 = time;
                    }
                }
                if !paused {
                    orders.quiet.push((time, f32::INFINITY));
                }
            }
            _ => {}
        }
    }

    fn emit(&self, count: u32, time: f32) {
        let room = self.most.saturating_sub(self.alive(time).len());
        let count = count.min(room as u32);
        let mut orders = self.orders.borrow_mut();
        if count > 0 {
            let first = orders.next;
            orders.emitted.push((first, count, time));
            orders.next += count as i64;
        }
    }

    /// A repeatable random number in 0..1 for property `k` of particle `n`.
    fn random(&self, n: i64, k: u64) -> f32 {
        random(self.seed, n, k)
    }

    /// When particle `n` is born.
    fn birth(&self, n: i64) -> f32 {
        if n >= EMITTED {
            let orders = self.orders.borrow();
            orders.emitted.iter().find(|e| (e.0..e.0 + e.1 as i64).contains(&n)).map_or(0.0, |e| e.2)
        } else if n >= BURST {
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
        if let Some(p) = &self.pulses {
            list.retain(|&(n, b, _)| n >= BURST || p.at(b).is_some() && (p.most == 0 || self.turn(n).1 < p.most as i64));
        }
        let orders = self.orders.borrow();
        list.retain(|p| p.1 >= orders.cleared && !orders.quiet.iter().any(|q| p.1 >= q.0 && p.1 < q.1));
        for &(first, count, at) in orders.emitted.iter().filter(|e| e.2 >= from && e.2 <= to) {
            list.extend((first..first + count as i64).map(|n| (n, at, self.lifetime(n))));
        }
        list.sort_by(|a, b| a.1.total_cmp(&b.1));
        list
    }

    /// Drop the stepped paths of all particles not born from `from` to `to`
    /// (the numbers `born` would look at).
    fn forget(&self, from: f32, to: f32) {
        let burst = self.burst > 0 && from <= 0.0 && to >= 0.0;
        let mut orders = self.orders.borrow_mut();
        orders.emitted.retain(|e| e.2 >= from);
        orders.quiet.retain(|q| q.1 >= from);
        let emitted = |n: i64| orders.emitted.iter().any(|e| (e.0..e.0 + e.1 as i64).contains(&n));
        let range = (from * self.rate).floor() as i64..=(to * self.rate).floor() as i64;
        let keep = |n: &i64| {
            if *n >= EMITTED {
                emitted(*n)
            } else if *n >= BURST {
                burst
            } else {
                self.rate > 0.0 && range.contains(n)
            }
        };
        self.paths.borrow_mut().retain(|n, _| keep(n));
        self.starts.borrow_mut().retain(|n, _| keep(n));
        self.left.borrow_mut().retain(|n, _| keep(n));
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
        self.orders.borrow_mut().at(time);
        self.fly(time);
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
                    let [dx, dy, dz] = [0, 1, 2].map(|i| (now[i] - before[i]) / 0.01);
                    p.size[1] *= (dx.hypot(dy).hypot(dz) * factor).min(longest);
                    p.angle = dy.atan2(dx) - TAU / 4.0;
                    p.along = Some([dx, dy, dz]);
                    out.push(p.halved());
                }
                Shape::Tail { seconds } => {
                    let step = seconds.min(age) / SEGMENTS as f32;
                    let points: Vec<[f32; 3]> = (0..=SEGMENTS).map(|i| self.position(n, age - step * i as f32)).collect();
                    ribbon(&points, p.size[0], p.color, self.least(), out);
                }
                Shape::Rope => {}
            }
        }
        if matches!(self.shape, Shape::Rope) {
            // Every particle gives the rope its own width and colour where it is.
            // Those put out after a rest make a rope of their own.
            for rope in alive.chunk_by(|a, b| self.turn(a.0).0 == self.turn(b.0).0).rev() {
                let knots: Vec<Sprite> = rope.iter().rev().map(|&(n, age, life)| self.sprite(n, age, age / life)).collect();
                let count = knots.len().saturating_sub(1) as f32;
                for (i, pair) in knots.windows(2).enumerate() {
                    let (a, b) = (&pair[0], &pair[1]);
                    let color = std::array::from_fn(|c| (a.color[c] + b.color[c]) / 2.0);
                    out.extend(segment(a.pos, b.pos, (a.size[0] + b.size[0]) / 2.0, color, [i as f32 / count, 1.0 / count], self.least()));
                }
            }
        }
        let mut near = Vec::new();
        for (i, c) in self.children.iter().enumerate() {
            let child = &c.system;
            // Particles of a child instance that started `t` ago at `at`.
            // `of`: the particle it belongs to, its age now (at most its life) and its life.
            let mut put = |list: Vec<(i64, f32, f32)>, at: [f32; 3], of: Option<(i64, f32, f32)>| {
                for (m, child_age, child_life) in list {
                    let mut p = child.sprite(m, child_age, child_age / child_life);
                    for (birth, what) in &child.inherits {
                        let Some((n, age, life)) = of else { continue };
                        let then = if *birth && c.spawn != Spawn::Death { child.birth(m).min(age) } else { age };
                        p.inherit(*what, *birth, &self.sprite(n, then, then / life));
                    }
                    p.pos = std::array::from_fn(|i| p.pos[i] + at[i] + c.origin[i]);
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
                    child.fly(time);
                    child.forget(time - child.longest(), time);
                    put(child.alive(time), [0.0; 3], None);
                }
                Spawn::Follow => {
                    for &(n, age, life) in alive.iter().filter(|a| chance(a.0)) {
                        put(fresh(child.alive(age)), self.position(n, age), Some((n, age, life)));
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
                        put(list, self.position(n, since.min(life)), Some((n, since.min(life), life)));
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
                        put(list, self.position(n, life), Some((n, life, life)));
                    }
                }
            }
        }
        out.append(&mut near);
        // Those that a collision took away have no place.
        out.retain(|p| p.pos.iter().all(|x| x.is_finite()));
    }

    /// The shortest part of a ribbon that is drawn. 3D scenes are measured in much larger units.
    fn least(&self) -> f32 {
        if self.deep {
            1e-6
        } else {
            0.01
        }
    }

    fn position(&self, n: i64, age: f32) -> [f32; 3] {
        let init = |name: &str| named(&self.def, "initializer", name);
        let op = |name: &str| named(&self.def, "operator", name);
        let r = |k: u64| self.random(n, k);

        // Where it starts.
        let emitter = &self.def["emitter"][0];
        let mut pos = vec3(&emitter["origin"], 0.0);
        if self.follows_mouse {
            let here = self.mouse.get().unwrap_or([0.0; 3]);
            let (at, _) = *self.starts.borrow_mut().entry(n).or_insert((here, [1.0; 3]));
            pos = std::array::from_fn(|i| pos[i] + at[i]);
        }
        // Direction of the push away from the emitter.
        let mut away = [(r(10) * TAU).cos(), (r(10) * TAU).sin(), 0.0];
        let mut far = 0.0;
        // In a 3D scene they fly off to all sides.
        let round = || {
            let z = r(15) * 2.0 - 1.0;
            let flat = (1.0 - z * z).max(0.0).sqrt();
            [(r(10) * TAU).cos() * flat, (r(10) * TAU).sin() * flat, z]
        };
        if self.deep && (emitter["name"] == "layerimage" || emitter["name"] == "layerpath") {
            away = round();
        }
        if emitter["name"] == "layerimage" {
            let mut starts = self.starts.borrow_mut();
            let place = starts.get(&n).copied().or_else(|| self.spots.borrow().as_ref()?.pick([r(11), r(13), r(14)]));
            // Nothing comes out of a picture that is empty or not there.
            let Some((at, color)) = place else { return [f32::NAN; 3] };
            starts.insert(n, (at, color));
            pos = std::array::from_fn(|i| pos[i] + at[i]);
        } else if emitter["name"] == "layerpath" {
            let path = self.path.borrow();
            let (Some(path), Some(part)) = (path.as_ref(), self.on_path(n)) else { return [f32::NAN; 3] };
            let (at, way) = path.at(part * path.length());
            // The path may move on without those that came out of it; those that travel along stay on it.
            let mut left = self.left.borrow_mut();
            let [at, way] = if self.travel.is_some() { [at, way] } else { *left.entry(n).or_insert([at, way]) };
            let (lo, hi) = (vec3(&emitter["offsetmin"], 0.0), vec3(&emitter["offsetmax"], 0.0));
            // Along the path, beside it, and in depth.
            let off: [f32; 3] = std::array::from_fn(|i| mix(lo[i], hi[i], r(13 + i as u64)));
            if self.deep {
                let side = cross(self.plane.get(), way);
                let side = if dot(side, side) < 1e-9 { cross([0.0, 1.0, 0.0], way) } else { side };
                let side = side.map(|x| x / dot(side, side).sqrt().max(1e-6));
                let front = cross(way, side);
                pos = std::array::from_fn(|i| pos[i] + at[i] + way[i] * off[0] + side[i] * off[1] + front[i] * off[2]);
            } else {
                pos[0] += at[0] + way[0] * off[0] - way[1] * off[1];
                pos[1] += at[1] + way[1] * off[0] + way[0] * off[1];
                pos[2] += at[2] + off[2];
            }
        } else if emitter["name"] == "boxrandom" {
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
            // In a 3D scene they fill a ball, otherwise a disc.
            let part = if self.deep { r(11).cbrt() } else { r(11).sqrt() };
            far = mix(num(&emitter["distancemin"], 0.0), num(&emitter["distancemax"], 256.0), part);
            if self.deep {
                away = round();
            }
            let mut dir: [f32; 3] = std::array::from_fn(|i| away[i] * mask[i]);
            for i in 0..3 {
                if sign[i] != 0.0 {
                    dir[i] = dir[i].abs() * sign[i].signum();
                }
            }
            pos = std::array::from_fn(|i| pos[i] + dir[i] * far);
            // The push goes the way the particle was placed.
            let length = dir[0].hypot(dir[1]).hypot(dir[2]);
            if length > 1e-6 {
                away = dir.map(|d| d / length);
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
        for s in &self.sequences {
            let part = s.part(self.turn(n).1);
            match &s.kind {
                Turn::Around { centre, axis, speed } => {
                    let Some(c) = centre.now(self.mouse.get()) else { continue };
                    // To the right where the circle allows it, then against the clock.
                    let side = if axis[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
                    let up = cross(*axis, side);
                    let length = dot(up, up).sqrt();
                    let up = up.map(|x| x / length);
                    let right = cross(up, *axis);
                    let (sin, cos) = (part * TAU).sin_cos();
                    let out: [f32; 3] = std::array::from_fn(|i| right[i] * cos + up[i] * sin);
                    let along: [f32; 3] = std::array::from_fn(|i| up[i] * cos - right[i] * sin);
                    let from: [f32; 3] = std::array::from_fn(|i| pos[i] - c[i]);
                    let radius = if emitter["name"] == "boxrandom" { dot(from, from).sqrt() } else { far };
                    pos = std::array::from_fn(|i| c[i] + out[i] * radius);
                    away = [out[0], out[1], if self.deep { out[2] } else { 0.0 }];
                    let push: [f32; 3] = std::array::from_fn(|i| mix(speed[0][i], speed[1][i], r(50 + i as u64)));
                    velocity = std::array::from_fn(|i| velocity[i] + along[i] * push[0] + out[i] * push[1] + axis[i] * push[2]);
                }
                Turn::Between(a, b) => {
                    let (Some(a), Some(b)) = (a.now(self.mouse.get()), b.now(self.mouse.get())) else { continue };
                    // Around the line they lie as the emitter puts them.
                    pos = std::array::from_fn(|i| pos[i] + a[i] + (b[i] - a[i]) * part);
                }
            }
        }
        velocity = std::array::from_fn(|i| velocity[i] + away[i] * outward);
        if let Some(o) = init("positionoffsetrandom") {
            // Its scale and time scale are a guess when nothing is said.
            let (scale, time) = (num(&o["scale"], 0.01), self.birth(n) * num(&o["timescale"], 1.0));
            let distance = num(&o["distance"], 100.0);
            let from = pos;
            for (i, p) in pos.iter_mut().enumerate().take(if self.deep { 3 } else { 2 }) {
                let at = |many: f64| {
                    [
                        (from[0] * scale + time) as f64 * many,
                        (from[1] * scale) as f64 * many + 0.5,
                        i as f64 * 57.3 + self.seed as f64 % 997.0,
                    ]
                };
                *p += ((noise(at(1.0)) + noise(at(2.0)) / 2.0 + noise(at(4.0)) / 4.0) * 1.1) as f32 * distance;
            }
        }
        for r in self.remaps.0.iter().filter(|r| r.output.moves()) {
            let life = self.lifetime(n);
            let mut s = State { n, time: self.birth(n), life, pos, velocity, mouse: self.mouse.get(), ..State::default() };
            r.apply(&mut s);
            velocity = s.velocity;
        }
        if let Some(field) = &self.field {
            pos = self.stepped(n, age.max(0.0), field, pos, velocity.map(|v| v * self.speed_scale));
        } else {
            let (gravity, drag) = first_movement(&self.def).map_or(([0.0; 3], 0.0), |m| (vec3(&m["gravity"], 0.0), num(&m["drag"], 0.0)));
            // Time travelled, shortened by drag.
            let travelled = if drag > 0.001 { (1.0 - (-drag * age).exp()) / drag } else { age };
            for i in 0..3 {
                pos[i] += (velocity[i] * travelled + 0.5 * gravity[i] * age * age) * self.speed_scale;
            }
        }
        if let (Some(travel), Some(path)) = (&self.travel, self.path.borrow().as_ref()) {
            // What moved it so far is how far it is beside the path.
            let first = self.on_path(n);
            let from = first.map_or([0.0; 3], |f| path.at(f * path.length()).0);
            let Some(to) = travel.at(path, first, age, age / self.lifetime(n).max(1e-3)) else { return [f32::NAN; 3] };
            for i in 0..if self.deep { 3 } else { 2 } {
                pos[i] += to[i] - from[i];
            }
        }
        if let Some(o) = op("oscillateposition") {
            let mask = vec3(&o["mask"], 1.0);
            let amount = mix(num(&o["scalemin"], 0.0), num(&o["scalemax"], 1.0), r(30));
            let speed = mix(num(&o["frequencymin"], 0.0), num(&o["frequencymax"], 1.0), r(31));
            for i in 0..3 {
                let phase = r(32 + i as u64) * TAU;
                pos[i] += mask[i] * amount * ((age * speed + phase).sin() - phase.sin());
            }
        }

        [pos[0], pos[1], if self.deep { pos[2] } else { 0.0 }]
    }

    /// Where particle `n` is at `age` on a path stepped through `field` from
    /// `start` with `velocity`. Drag acts as in the closed form of `movement`.
    fn stepped(&self, n: i64, age: f32, field: &Field, start: [f32; 3], velocity: [f32; 3]) -> [f32; 3] {
        let born = self.birth(n);
        let mut paths = self.paths.borrow_mut();
        let path = paths.entry(n).or_insert_with(|| vec![[start[0], start[1], start[2], velocity[0], velocity[1], velocity[2]]]);
        let want = (age / STEP).floor() as usize + 1;
        let gravity = field.gravity.map(|g| g * self.speed_scale);
        let life = self.lifetime(n);
        let fade = (-field.drag * STEP).exp();
        while path.len() <= want {
            let [mut x, mut y, mut z, mut vx, mut vy, mut vz] = *path.last().unwrap();
            let since = (path.len() - 1) as f32 * STEP;
            let mut state = State {
                n,
                time: born + since,
                done: since / life.max(1e-3),
                life,
                pos: [x, y, z],
                velocity: [vx, vy, vz],
                mouse: self.mouse.get(),
                ..State::default()
            };
            if !field.rules.is_empty() {
                for rule in &field.rules {
                    rule.steer(&mut state, STEP);
                }
                [x, y, z] = state.pos;
                [vx, vy, vz] = state.velocity;
            }
            let push = field.push([x, y, z], born + since, self.mouse.get(), self.deep);
            let mut push = push;
            if let Some(path) = self.path.borrow().as_ref().filter(|_| !field.pulls.is_empty()) {
                for p in &field.pulls {
                    let more = p.push(path, [x, y, z], [vx, vy, vz]);
                    for i in 0..if self.deep { 3 } else { 2 } {
                        push[i] += more[i];
                    }
                }
            }
            let others = self.pushed.borrow().get(&n).copied().unwrap_or([0.0; 3]);
            let down = if self.deep { gravity[2] } else { 0.0 };
            let a = [gravity[0] + push[0] + others[0], gravity[1] + push[1] + others[1], down + push[2] + others[2]];
            // Exact for a constant push over the step, so strong drag stays stable.
            let next = |v: f32, a: f32| if field.drag > 0.001 { v * fade + a * (1.0 - fade) / field.drag } else { v + a * STEP };
            let (nx, ny, nz) = (next(vx, a[0]), next(vy, a[1]), next(vz, a[2]));
            let mut next = [x + (vx + nx) * 0.5 * STEP, y + (vy + ny) * 0.5 * STEP, z + (vz + nz) * 0.5 * STEP, nx, ny, nz];
            if !field.rules.is_empty() {
                (state.pos, state.velocity) = ([next[0], next[1], next[2]], [nx, ny, nz]);
                for rule in &field.rules {
                    rule.hold(&mut state, [x, y, z], STEP, self.bounds.get(), &self.shell.borrow());
                }
                let ([x, y, z], [vx, vy, vz]) = (state.pos, state.velocity);
                next = [x, y, z, vx, vy, vz];
            }
            path.push(next);
        }
        let i = ((age / STEP).floor() as usize).min(path.len() - 2);
        let t = (age / STEP - i as f32).clamp(0.0, 1.0);
        let (a, b) = (path[i], path[i + 1]);
        std::array::from_fn(|i| mix(a[i], b[i], t))
    }

    /// The colour from a list or a range of hues; the last such step counts.
    fn picked_color(&self, n: i64) -> Option<[f32; 3]> {
        let steps = self.def["initializer"].as_array()?;
        let step = steps.iter().rfind(|s| matches!(s["name"].as_str(), Some("hsvcolorrandom" | "colorlist" | "colorrandom")))?;
        let r = |k: u64| self.random(n, k);
        match step["name"].as_str()? {
            "colorlist" => {
                let colors = step["colors"].as_array().filter(|c| !c.is_empty())?;
                Some(vec3(&colors[((r(70) * colors.len() as f32) as usize).min(colors.len() - 1)], 1.0))
            }
            "hsvcolorrandom" => {
                let steps = num(&step["huesteps"], 0.0);
                let part = if steps >= 1.0 { (r(70) * steps).floor() / steps } else { r(70) };
                let hue = mix(num(&step["huemin"], 0.0), num(&step["huemax"], 1.0), part);
                let saturation = mix(num(&step["saturationmin"], 0.0), num(&step["saturationmax"], 1.0), r(71));
                let value = mix(num(&step["valuemin"], 0.0), num(&step["valuemax"], 1.0), r(72));
                Some(std::array::from_fn(|i| {
                    let pure = (((hue + [1.0, 2.0 / 3.0, 1.0 / 3.0][i]).fract() * 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
                    value * mix(1.0, pure, saturation)
                }))
            }
            _ => None,
        }
    }

    fn sprite(&self, n: i64, age: f32, done: f32) -> Sprite {
        let init = |name: &str| named(&self.def, "initializer", name);
        let op = |name: &str| named(&self.def, "operator", name);
        let r = |k: u64| self.random(n, k);
        let pos = self.position(n, age);

        // How it looks.
        let mut size = init("sizerandom").map_or(20.0, |s| mix(num(&s["min"], 0.0), num(&s["max"], 20.0), r(1))) * self.size_scale;
        let mut alpha = init("alpharandom").map_or(1.0, |a| mix(num(&a["min"], 0.0), num(&a["max"], 1.0), r(2)));
        let mut color = init("colorrandom").map_or([1.0; 3], |c| {
            let (lo, hi) = (vec3(&c["min"], 255.0), vec3(&c["max"], 255.0));
            let t = r(3);
            std::array::from_fn(|i| mix(lo[i], hi[i], t) / 255.0)
        });
        if let Some(c) = self.picked_color(n) {
            color = c;
        }
        // Whether the picture's colour takes the place of the system's own or tints it is a guess.
        if let Some((_, c)) = self.starts.borrow().get(&n).filter(|_| self.copies) {
            color = std::array::from_fn(|i| color[i] * c[i]);
        }
        let life = self.lifetime(n);
        let mut turned = 0.0;
        if !self.remaps.0.is_empty() {
            let pos = self.position(n, 0.0);
            let (time, mouse) = (self.birth(n), self.mouse.get());
            let mut s = State { n, time, life, pos, size, alpha, color, mouse, ..State::default() };
            for step in self.remaps.0.iter().filter(|s| !s.output.moves()) {
                step.apply(&mut s);
            }
            (size, alpha, color, turned) = (s.size, s.alpha, s.color, s.angle);
        }
        if let Some(s) = op("sizechange") {
            let (from, to) = (num(&s["starttime"], 0.0), num(&s["endtime"], 1.0));
            let t = ((done - from) / (to - from).max(0.001)).clamp(0.0, 1.0);
            size *= mix(num(&s["startvalue"], 1.0), num(&s["endvalue"], 0.0), t);
        }
        if let Some(o) = op("oscillatesize") {
            let speed = mix(num(&o["frequencymin"], 0.0), num(&o["frequencymax"], 10.0), r(60));
            let phase = mix(num(&o["phasemin"], 0.0), num(&o["phasemax"], TAU), r(61));
            size *= mix(num(&o["scalemin"], 0.8), num(&o["scalemax"], 1.2), 0.5 + 0.5 * (age * speed + phase).cos());
        }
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
        // Every rotation initializer adds its own turn; z is the turn on screen.
        let mut angle = turned;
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
        if !self.remaps.1.is_empty() {
            let before = self.position(n, (age - 0.01).max(0.0));
            let after = self.position(n, (age - 0.01).max(0.0) + 0.01);
            let velocity = std::array::from_fn(|i| (after[i] - before[i]) / 0.01);
            let (time, mouse) = (self.birth(n) + age, self.mouse.get());
            let mut s = State { n, time, done, life, pos, velocity, size, alpha, color, angle, mouse };
            for step in self.remaps.1.iter().filter(|s| !s.output.moves()) {
                step.apply(&mut s);
            }
            (size, alpha, color, angle) = (s.size, s.alpha, s.color, s.angle);
        }
        if let Some((one, two)) = self.blend {
            let t = color[0];
            color = std::array::from_fn(|i| mix(one[i], two[i], t));
            alpha *= 0.5;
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
            along: None,
            color: [color[0], color[1], color[2], (alpha * self.alpha_scale).clamp(0.0, 1.0)],
        }
    }
}

/// Whether a picture emitter gives its particles the colours of the picture.
pub fn copies_color(emitter: &Value) -> bool {
    emitter["name"] == "layerimage" && emitter["flags"].as_i64().unwrap_or(0) & !6 != 0
}

/// Quads joining `points`; the picture runs along the whole ribbon.
fn ribbon(points: &[[f32; 3]], width: f32, color: [f32; 4], least: f32, out: &mut Vec<Sprite>) {
    let count = points.len().saturating_sub(1);
    for (i, pair) in points.windows(2).enumerate() {
        let fade = 1.0 - i as f32 / count as f32;
        let color = [color[0], color[1], color[2], color[3] * fade];
        out.extend(segment(pair[0], pair[1], width, color, [i as f32 / count as f32, 1.0 / count as f32], least));
    }
}

/// The quad from `a` to `b`, if they are `least` apart; `v` is the part of the picture's height it shows.
fn segment(a: [f32; 3], b: [f32; 3], width: f32, color: [f32; 4], v: [f32; 2], least: f32) -> Option<Sprite> {
    let [dx, dy, dz] = [0, 1, 2].map(|i| a[i] - b[i]);
    let length = dx.hypot(dy).hypot(dz);
    (length >= least).then(|| Sprite {
        pos: std::array::from_fn(|i| (a[i] + b[i]) / 2.0),
        size: [width, length],
        angle: dy.atan2(dx) - TAU / 4.0,
        along: Some([dx, dy, dz]),
        color,
        v,
        picture: 0,
        frame: 0,
    })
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

    fn falling(ops: Value) -> System {
        let mut all = vec![json!({"name": "movement", "gravity": "0 -500 0"})];
        all.extend(ops.as_array().cloned().unwrap());
        one(json!(all), json!([]))
    }

    #[test]
    fn particles_hit_planes_spheres_and_the_edges_of_the_scene() {
        let plane = |more: Value| {
            let mut step = json!({"name": "collisionplane", "distance": -100});
            step.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            falling(json!([step]))
        };
        let lowest = |s: &System| (0..180).map(|i| s.position(0, i as f32 / 60.0)[1]).fold(0.0, f32::min);
        let bounce = plane(json!({"bouncefactor": 0.5}));
        assert!((lowest(&bounce) + 100.0).abs() < 1.0);
        // It reaches the plane after 0.63 s and is up to a quarter of the height again half as long after.
        let up = (45..75).map(|i| bounce.position(0, i as f32 / 60.0)[1]).fold(-100.0, f32::max);
        assert!((up + 75.0).abs() < 4.0, "{up}");
        assert!((plane(json!({"collisionbehavior": "stop"})).position(0, 2.0)[1] + 100.0).abs() < 1.0);
        let mut out = Vec::new();
        plane(json!({"collisionbehavior": "delete"})).sprites(2.0, &mut out);
        assert!(out.is_empty());

        // Slightly right of the middle of the ball it slides down that side.
        let ball = falling(json!([{"name": "collisionsphere", "origin": "-5 -100 0", "radius": 50, "collisionbehavior": "slide"}]));
        let far = |[x, y, _]: [f32; 3]| (x + 5.0).hypot(y + 100.0);
        assert!((0..120).all(|i| far(ball.position(0, i as f32 / 60.0)) > 49.0));
        assert!(ball.position(0, 3.0)[0] > 40.0 && ball.position(0, 3.0)[1] < -200.0);

        let box_ = falling(json!([{"name": "collisionbounds"}]));
        box_.set_bounds([-50.0, -80.0, 50.0, 50.0]);
        assert!(lowest(&box_) > -81.0);
    }

    #[test]
    fn distances_and_speeds_are_kept() {
        let push = json!([{"name": "velocityrandom", "min": "300 0 0", "max": "300 0 0"}]);
        let capped = one(json!([{"name": "capvelocity", "maxspeed": 100}]), push.clone());
        assert!((capped.position(0, 1.0)[0] - 100.0).abs() < 1.0);
        let slowed = one(
            json!([{"name": "reducemovementnearcontrolpoint", "distanceinner": 50, "distanceouter": 60, "reductioninner": 1000}]),
            push.clone(),
        );
        assert!(slowed.position(0, 1.0)[0] < 5.0);
        let held = one(json!([{"name": "maintaindistancetocontrolpoint", "distance": 70}]), push.clone());
        assert!((held.position(0, 1.0)[0] - 70.0).abs() < 0.1);
        let mut def = one(json!([{"name": "maintaindistancebetweencontrolpoints"}]), push).def;
        def["controlpoint"] = json!([{"id": 0}, {"id": 1, "offset": "50 0 0"}]);
        assert!((System::new(def, &json!({}), 3, false).unwrap().position(0, 1.0)[0] - 50.0).abs() < 0.1);
    }

    #[test]
    fn a_vortex_may_keep_the_distance() {
        let mut def = one(json!([{"name": "vortex_v2", "flags": 3}]), json!([])).def;
        def["emitter"][0]["origin"] = json!("100 0 0");
        let s = System::new(def, &json!({}), 3, false).unwrap();
        let places: Vec<_> = (0..180).map(|i| s.position(0, i as f32 / 60.0)).collect();
        // Clockwise, and as far away after three seconds as at the start.
        assert!(places[10][1] < -5.0, "{:?}", places[10]);
        assert!(places.iter().all(|p| (p[0].hypot(p[1]) - 100.0).abs() < 1.0));
    }

    #[test]
    fn a_value_is_turned_into_another() {
        let red = json!([{"name": "remapvalue", "input": "distancetocontrolpoint", "inputrangemin": 100, "inputrangemax": 200,
            "operation": "remap", "output": "color", "outputrangemin": "1 0 0", "outputrangemax": "0 0 1"}]);
        let s = one(red, json!([{"name": "velocityrandom", "min": "150 0 0", "max": "150 0 0"}]));
        assert_eq!(s.sprite(0, 0.5, 0.05).color, [1.0, 0.0, 0.0, 1.0]);
        let half = s.sprite(0, 1.0, 0.1).color;
        assert!((half[0] - 0.5).abs() < 0.01 && (half[2] - 0.5).abs() < 0.01, "{half:?}");
        assert_eq!(s.sprite(0, 2.0, 0.2).color, [0.0, 0.0, 1.0, 1.0]);

        let speed = json!([{"name": "remapvalue", "operation": "remap", "output": "velocity", "outputrangemin": "0 -10 0",
            "outputrangemax": "0 -10 0"}]);
        assert!((one(speed, json!([])).position(0, 2.0)[1] + 20.0).abs() < 0.2);
        let small = json!([{"name": "remapinitialvalue", "input": "maxlifetime", "inputrangemax": 20}]);
        assert!((one(json!([]), small).sprite(0, 1.0, 0.1).size[0] - 10.0).abs() < 1e-3);
        assert!(!crate::remap::carried_out(&json!({"name": "remapvalue", "input": "timeofday"})));
    }

    #[test]
    fn colours_come_from_lists_and_hues() {
        let list = json!([{"name": "colorrandom"}, {"name": "colorlist", "colors": ["0 0.5 1", "1 0 0"]}]);
        let s = one(json!([]), list);
        let seen: Vec<_> = (0..40).map(|n| s.sprite(n, 1.0, 0.1).color).collect();
        assert!(seen.contains(&[0.0, 0.5, 1.0, 1.0]) && seen.contains(&[1.0, 0.0, 0.0, 1.0]));
        let green = json!([{"name": "hsvcolorrandom", "huemin": 0.3333333, "huemax": 0.3333333, "saturationmin": 1, "valuemin": 1}]);
        let [r, g, b, _] = one(json!([]), green).sprite(0, 1.0, 0.1).color;
        assert!(r < 0.01 && g > 0.99 && b < 0.01, "{r} {g} {b}");
    }

    #[test]
    fn a_child_takes_the_colour_of_its_particle() {
        let mut parent = one(json!([]), json!([{"name": "colorrandom", "min": "255 0 0", "max": "255 0 0"}]));
        parent.attach(one(json!([{"name": "inheritvaluefromevent"}]), json!([])), Spawn::Follow, [0.0, 0.0, 0.0], 1.0);
        let mut out = Vec::new();
        parent.sprites(1.0, &mut out);
        let child = out.iter().find(|p| p.picture == 1).unwrap();
        assert_eq!(child.color, [1.0, 0.0, 0.0, 1.0]);
    }

    #[test]
    fn a_script_runs_a_system() {
        let system = |rate: f32, burst: u32| {
            let def = json!({"maxcount": 50, "emitter": [{"rate": rate, "instantaneous": burst}], "renderer": [{"name": "sprite"}],
                "initializer": [{"name": "lifetimerandom", "min": 1, "max": 1}], "operator": []});
            System::new(def, &json!({}), 3, false).unwrap()
        };
        let count = |s: &System, time: f32| {
            let mut out = Vec::new();
            s.sprites(time, &mut out);
            out.len()
        };
        // Nothing comes by itself; what is told comes at once, no more than fit, and is gone after its life.
        let s = system(0.0, 0);
        assert_eq!(count(&s, 2.0), 0);
        s.order(Order::Emit(20), 2.0);
        assert_eq!((count(&s, 2.0), count(&s, 2.9)), (20, 20));
        s.order(Order::Emit(100), 2.9);
        assert_eq!((count(&s, 2.95), count(&s, 3.1), count(&s, 4.0)), (50, 30, 0));
        assert!(s.orders.borrow().emitted.is_empty());
        // A pause lets those that are there live on; a stop does not.
        let s = system(10.0, 0);
        let all = count(&s, 5.05);
        s.order(Order::Pause, 5.05);
        assert!((9..=11).contains(&all) && (4..=6).contains(&count(&s, 5.55)) && count(&s, 6.2) == 0, "{all}");
        s.order(Order::Play, 7.0);
        assert!((4..=6).contains(&count(&s, 7.55)));
        s.order(Order::Stop, 7.6);
        assert_eq!(count(&s, 7.6), 0);
        s.order(Order::Emit(3), 7.7);
        assert_eq!(count(&s, 7.8), 3);
        // The scene's time starts over: it stays stopped.
        assert_eq!(count(&s, 0.5), 0);
        s.order(Order::Play, 0.6);
        assert!((3..=6).contains(&count(&s, 1.1)));
        // Started again after a stop, it puts out its burst again.
        let s = system(0.0, 8);
        assert_eq!((count(&s, 0.5), count(&s, 1.5)), (8, 0));
        s.order(Order::Stop, 2.0);
        s.order(Order::Play, 3.0);
        assert_eq!(count(&s, 3.5), 8);
    }

    #[test]
    fn a_vortex_turns_particles_around_its_axis() {
        let place = |v: Value| {
            let init = json!([{"name": "mapsequencearoundcontrolpoint", "axis": v["axis"], "count": 1}]);
            let mut s = one(json!([v]), init);
            s.def["emitter"][0] = json!({"name": "sphererandom", "distancemin": 32, "distancemax": 32});
            s.position(0, 0.1)
        };
        // From the right of the centre and with the clock, so down: half of 200 units/s² for 0.1 s.
        let flat = place(json!({"name": "vortex", "distanceinner": 0, "distanceouter": 32, "speedinner": 0, "speedouter": 200}));
        assert!((flat[0] - 32.0).abs() < 0.1 && (flat[1] + 1.0).abs() < 0.1, "{flat:?}");
        // Around an upright axis it goes into the picture: neither up nor down.
        let upright =
            place(json!({"name": "vortex", "axis": "0 1 0", "flags": 1, "distanceinner": 0, "distanceouter": 0, "speedouter": 200}));
        assert!((upright[0] - 32.0).abs() < 0.1 && upright[1].abs() < 1e-4, "{upright:?}");
    }

    #[test]
    fn particles_take_places_in_turn() {
        let near = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).abs() < 0.01 && (a[1] - b[1]).abs() < 0.01;
        let place = |init: Value, n: i64| {
            let mut s = one(json!([]), json!([init]));
            s.def["emitter"][0] = json!({"name": "sphererandom", "distancemin": 10, "distancemax": 10});
            s.position(n, 0.0)
        };
        let circle = |n| place(json!({"name": "mapsequencearoundcontrolpoint", "count": 4}), n);
        assert!(
            near(circle(0), [10.0, 0.0, 0.0])
                && near(circle(1), [0.0, 10.0, 0.0])
                && near(circle(6), [-10.0, 0.0, 0.0])
                && near(circle(-1), circle(3))
        );
        let line = |more: Value, n: i64| {
            let mut i = json!({"name": "mapsequencebetweencontrolpoints", "count": 5});
            i.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let def = json!({"maxcount": 1, "emitter": [{"rate": 1, "distancemax": 0}], "renderer": [{"name": "sprite"}], "operator": [],
                "initializer": [i], "controlpoint": [{"id": 1, "flags": 2, "offset": "140 0 0"}]});
            // The second point stands in the scene, 40 units right of where the system does.
            System::new(def, &json!({"origin": "100 0 0"}), 3, false).unwrap().position(n, 0.0)[0]
        };
        let row: Vec<f32> = (0..7).map(|n| line(json!({}), n)).collect();
        assert_eq!(row, [0.0, 10.0, 20.0, 30.0, 40.0, 0.0, 10.0]);
        let back: Vec<f32> = (0..7).map(|n| line(json!({"limitbehavior": "mirror"}), n)).collect();
        assert_eq!(back, [0.0, 10.0, 20.0, 30.0, 40.0, 30.0, 20.0]);
    }

    #[test]
    fn a_rope_reaches_the_point_its_scene_sets_and_shows_while_particles_fade_in() {
        let def = json!({"maxcount": 64, "emitter": [{"rate": 100, "distancemax": 0}], "renderer": [{"name": "rope"}],
            "initializer": [{"name": "lifetimerandom", "min": 0.2, "max": 0.2}, {"name": "mapsequencebetweencontrolpoints", "count": 10}],
            "operator": [{"name": "alphafade"}], "controlpoint": [{"id": 1, "flags": 2, "offset": "512 512 0"}]});
        let object = json!({"origin": "20 20 0", "scale": "0.5 0.5 1", "instanceoverride": {"controlpoint1": "120 20 0"}});
        let mut out = Vec::new();
        System::new(def, &object, 3, false).unwrap().sprites(1.0, &mut out);
        let right = out.iter().map(|s| s.pos[0] + s.size[1] / 2.0).fold(0.0, f32::max);
        // 100 units of the scene are 200 of a system drawn at half its size.
        assert!((right - 200.0).abs() < 0.1, "{right}");
        assert!(out.iter().any(|s| s.color[3] > 0.8));
    }

    #[test]
    fn size_swings_between_its_scales() {
        let s = one(json!([{"name": "oscillatesize", "frequencymin": 6.2831855, "frequencymax": 6.2831855, "phasemax": 0}]), json!([]));
        assert!((s.sprite(0, 1.0, 0.1).size[0] - 24.0).abs() < 1e-3);
        assert!((s.sprite(0, 1.5, 0.15).size[0] - 16.0).abs() < 1e-3);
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
        s2.set_mouse(Some([100.0, 0.0, 0.0]));
        let x = s2.position(0, 1.0)[0];
        assert!((x - 50.0).abs() < 1.0, "{x}");
    }

    #[test]
    fn an_emitter_under_the_mouse_leaves_its_particles_where_they_were_born() {
        let def = json!({"maxcount": 50, "emitter": [{"rate": 10, "distancemax": 0, "flags": 2}], "renderer": [{"name": "sprite"}],
            "initializer": [{"name": "lifetimerandom", "min": 5, "max": 5}], "operator": []});
        let mut s = System::new(def.clone(), &json!({}), 3, true).unwrap();
        s.deep = true;
        s.set_mouse(Some([100.0, 0.0, 0.0]));
        let mut out = Vec::new();
        s.sprites(1.0, &mut out);
        s.set_mouse(Some([-100.0, 0.0, 30.0]));
        s.sprites(2.0, &mut out);
        // As deep as the mouse is.
        assert!(out.iter().all(|p| p.pos[2] == if p.pos[0] > 0.0 { 0.0 } else { 30.0 }));
        let (old, new): (Vec<_>, Vec<_>) = out.iter().map(|p| p.pos[0]).partition(|x| *x > 0.0);
        assert!(old.len() >= 9 && new.len() >= 9 && old.iter().all(|x| (x - 100.0).abs() < 0.1), "{old:?} {new:?}");
        // A video keeps it at its origin.
        let video = System::new(def, &json!({}), 3, false).unwrap();
        video.set_mouse(Some([100.0, 0.0, 0.0]));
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
        on_death.attach(burst(4, 1.0), Spawn::Death, [0.0, 0.0, 0.0], 1.0);
        // Particle 3 was born at 3 and died at 3.5, 50 units to the right.
        on_death.sprites(3.7, &mut out);
        let bursts: Vec<_> = out.iter().filter(|p| p.picture == 1).collect();
        assert!(bursts.len() >= 4 && bursts.iter().any(|p| (p.pos[0] - 50.0).abs() < 0.01), "{}", bursts.len());

        let mut on_birth = parent();
        on_birth.attach(burst(4, 2.0), Spawn::Birth, [10.0, 0.0, 0.0], 1.0);
        // Particle 3 lives on at 3.2 and its sparks move with it (20 units + offset).
        on_birth.sprites(3.2, &mut out);
        assert!(out.iter().any(|p| p.picture == 1 && (p.pos[0] - 30.0).abs() < 0.01));

        let mut beside = parent();
        beside.attach(parent(), Spawn::Static, [0.0, 500.0, 0.0], 1.0);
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
        parent.attach(swirl(50.0, 0), Spawn::Static, [0.0, 100.0, 0.0], 1.0);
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
        events.attach(swirl(10.0, 3), Spawn::Birth, [0.0, 0.0, 0.0], 1.0);
        events.attach(swirl(0.0, 6), Spawn::Death, [0.0, 0.0, 0.0], 1.0);
        events.attach(swirl(10.0, 2), Spawn::Follow, [0.0, 0.0, 0.0], 1.0);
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

    #[test]
    fn a_flock_stays_together_the_same_way_every_time() {
        let of = |steps: Value| {
            let def = json!({"renderer": [{"name": "sprite"}], "maxcount": 60,
                "emitter": [{"name": "sphererandom", "rate": 20, "distancemax": 60, "speedmin": 40, "speedmax": 80}],
                "initializer": [{"name": "lifetimerandom", "min": 2, "max": 2}], "operator": steps});
            System::new(def, &Value::Null, 7, false).unwrap()
        };
        let spread = |s: &System| {
            let mut out = Vec::new();
            s.sprites(5.0, &mut out);
            let count = out.len() as f32;
            let middle = [0, 1].map(|i| out.iter().map(|p| p.pos[i]).sum::<f32>() / count);
            out.iter().map(|p| (p.pos[0] - middle[0]).hypot(p.pos[1] - middle[1])).sum::<f32>() / count
        };
        let flock = json!([{"name": "movement"}, {"name": "boids", "neighborthreshold": 80, "cohesionfactor": 8, "separationfactor": 0}]);
        let (alone, together) = (spread(&of(json!([{"name": "movement"}]))), spread(&of(flock.clone())));
        assert!(together < alone * 0.8, "{together} {alone}");
        assert_eq!(together, spread(&of(flock)));
    }

    #[test]
    fn particles_come_in_portions() {
        let def = json!({"renderer": [{"name": "sprite"}], "maxcount": 32, "initializer": [{"name": "lifetimerandom", "min": 0.5, "max": 0.5}],
            "emitter": [{"name": "sphererandom", "rate": 100, "flags": 4, "maxtoemitperperiod": 8, "minperiodicduration": 1,
                "maxperiodicduration": 1, "minperiodicdelay": 1, "maxperiodicdelay": 1}]});
        let s = System::new(def, &Value::Null, 7, false).unwrap();
        assert_eq!([0.3, 0.9, 1.5, 2.3, 2.9].map(|t| s.alive(t).len()), [8, 0, 0, 8, 0]);
        assert_eq!(s.alive(2.3).iter().map(|a| s.turn(a.0)).collect::<Vec<_>>(), (0..8).map(|i| (1, i)).collect::<Vec<_>>());
    }

    #[test]
    fn particles_hit_a_model() {
        let ball = falling(json!([{"name": "collisionmodel", "collisionbehavior": "stop"}]));
        let t = [[-1000.0, -100.0, -500.0], [1000.0, -100.0, -500.0], [0.0, -100.0, 500.0]];
        ball.set_shell(Rc::new(Shell::new([(t, [0.0, 1.0, 0.0])].into_iter())));
        assert!((ball.position(0, 2.0)[1] + 100.0).abs() < 1.0, "{:?}", ball.position(0, 2.0));
    }

    #[test]
    fn particles_take_the_colour_of_their_picture() {
        let born = |flags: i64| {
            let emitter = json!({"name": "layerimage", "rate": 5, "flags": flags});
            let paint = json!({"name": "colorrandom", "min": "255 127.5 255", "max": "255 127.5 255"});
            let s = System::new(json!({"emitter": [emitter], "initializer": [paint]}), &json!({}), 3, false).unwrap();
            s.set_spots(Spots::new(&[255, 255, 0, 255], 1, 1, [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], [1.0; 3]));
            s.sprite(0, 0.1, 0.1).color
        };
        assert_eq!(born(8), [1.0, 0.5, 0.0, 1.0]);
        // A rest between portions is another flag.
        assert_eq!(born(4), [1.0, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn in_a_3d_scene_particles_have_depth() {
        let def = json!({
            "emitter": [{"name": "sphererandom", "rate": 50, "distancemin": 1, "distancemax": 1, "speedmin": 1, "speedmax": 1}],
            "operator": [{"name": "movement", "gravity": "0 0 -2"}],
        });
        let mut s = System::new(def, &json!({}), 3, false).unwrap();
        assert!((0..50).all(|n| s.position(n, 1.0)[2] == 0.0));
        s.deep = true;
        let far = |p: [f32; 3]| dot(p, p).sqrt();
        assert!((0..50).all(|n| (far(s.position(n, 0.0)) - 1.0).abs() < 1e-3));
        assert!((0..50).any(|n| s.position(n, 0.0)[2] > 0.5) && (0..50).any(|n| s.position(n, 0.0)[2] < -0.5));
        // Pushed outwards by 1 and back by half of 2.
        let [a, b] = [0.0, 1.0].map(|age| s.position(7, age));
        assert!((b[2] - (a[2] * 2.0 - 1.0)).abs() < 1e-3, "{a:?} {b:?}");
    }

    #[test]
    fn in_a_3d_scene_paths_and_pictures_have_depth() {
        let of = |def: Value| {
            let mut s = System::new(def, &json!({}), 3, false).unwrap();
            s.deep = true;
            s
        };
        // A path straight away from the viewer, in a plane that looks up.
        let path = || Path::of(&json!({"points": [{"position": "0 0 0"}, {"position": "0 0 -10"}]}));
        let life = json!([{"name": "lifetimerandom", "min": 4, "max": 4}]);
        let aside = json!({"name": "layerpath", "offsetmin": "0 1 2", "offsetmax": "0 1 2"});
        let out = of(json!({"emitter": [aside], "initializer": life}));
        out.set_path(path(), [0.0, 1.0, 0.0]);
        for n in 0..20 {
            let [x, y, z] = out.position(n, 0.0);
            assert!((x + 1.0).abs() < 1e-4 && (y - 2.0).abs() < 1e-4 && (-10.0..=0.0).contains(&z), "{x} {y} {z}");
        }
        let along = json!({"emitter": [{"name": "layerpath", "end": 0}], "initializer": life,
            "operator": [{"name": "movementpath", "travelmode": 2}]});
        let along = of(along);
        along.set_path(path(), [0.0, 1.0, 0.0]);
        assert!((along.position(1, 2.0)[2] + 5.0).abs() < 1e-3, "{:?}", along.position(1, 2.0));
        let drawn = of(json!({"emitter": [{"name": "sphererandom", "distancemax": 0, "origin": "0 0 5"}], "initializer": life,
            "operator": [{"name": "movement"}, {"name": "forcepath", "strength": 0, "attraction": 20}]}));
        drawn.set_path(path(), [0.0, 1.0, 0.0]);
        assert!(drawn.position(0, 0.5)[2] < 4.9);
        let picture = of(json!({"emitter": [{"name": "layerimage"}], "initializer": life}));
        picture.set_spots(Spots::new(&[255; 4], 1, 1, [[0.0, 0.0, 3.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]], [1.0; 3]));
        assert!((0..20).all(|n| (3.0..=4.0).contains(&picture.position(n, 0.0)[2])));
    }

    #[test]
    fn sprites_may_be_tied_to_an_axis() {
        let facing = |r: Value| System::new(json!({"renderer": [r]}), &json!({}), 3, false).unwrap().facing(0);
        assert_eq!(facing(json!({"name": "sprite", "axis": "0 2 0"})), Facing::Viewer);
        assert_eq!(facing(json!({"name": "sprite", "orientation": "fixed", "axis": "0 2 0"})), Facing::Fixed([0.0, 1.0, 0.0]));
        assert_eq!(facing(json!({"name": "sprite", "orientation": "fixed"})), Facing::Fixed([0.0, 0.0, 1.0]));
        assert_eq!(facing(json!({"name": "sprite", "orientation": "upright"})), Facing::Upright([0.0, 1.0, 0.0]));
    }

    #[test]
    fn in_a_3d_scene_particles_hit_what_is_behind() {
        let def = json!({
            "emitter": [{"name": "sphererandom", "distancemax": 0}],
            "operator": [{"name": "movement", "gravity": "0 0 -2"}, {"name": "collisionmodelstatic", "collisionbehavior": "stop"}],
            "initializer": [{"name": "lifetimerandom", "min": 5, "max": 5}],
        });
        let mut s = System::new(def, &json!({}), 3, false).unwrap();
        s.deep = true;
        let wall = [[-9.0, -9.0, -1.0], [9.0, -9.0, -1.0], [0.0, 9.0, -1.0]];
        s.set_shell(Rc::new(Shell::new([(wall, [0.0, 0.0, 1.0])].into_iter())));
        assert!((s.position(0, 4.0)[2] + 1.0).abs() < 0.02, "{:?}", s.position(0, 4.0));
    }
}
