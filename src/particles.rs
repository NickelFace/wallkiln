// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! particles.rs — sprite particles as a pure function of time.
//!
//! Particle number `n` is born at `n / rate`; everything about it follows from
//! `n` and its age, so any moment can be drawn without simulating the past.
//! Forces that depend on where a particle is (turbulence, control points)
//! have no closed form: such paths are stepped from birth and remembered.

use crate::path::{Path, Pull, Travel};
use crate::remap::{Inherit, Remap, Rule, State, Weight};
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
    /// For a piece of a ribbon: the cosine and sine of the turn of its width at its top end, then at its bottom end,
    /// so that it meets its neighbours. A plain rectangle has `FLAT`.
    pub bend: [f32; 4],
}

/// `bend` of what is a plain rectangle.
pub const FLAT: [f32; 4] = [1.0, 0.0, 1.0, 0.0];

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
    /// A ribbon along the path a particle took during the last `seconds`, in `parts` pieces.
    Tail {
        seconds: f32,
        parts: u32,
        /// It fades towards both ends; so does its width.
        fade: (bool, bool),
    },
    /// A ribbon through all particles, oldest to newest.
    Rope(RopeLook),
}

/// The settings of the `rope` renderer.
#[derive(Clone, Copy)]
struct RopeLook {
    /// Pieces put between two particles, on a curve.
    subdivision: u32,
    /// How often the picture runs along it.
    scale: f32,
    /// The picture stays on the particles and moves with them.
    scrolling: bool,
    /// The picture moves evenly, not in steps as particles are born.
    smoothing: bool,
}

/// The `segments` of a trail are at least this far apart in time, measured in Wallpaper Engine.
const TRAIL_STEP: f32 = 1.0 / 16.0;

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
    /// Change one of the values a scene may set of a system (`instance` of its layer).
    Set(Setting, [f32; 3]),
}

/// What of a system scripts may change while it runs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Setting {
    /// A factor on how long particles live.
    Lifetime,
    /// A colour all particles are tinted with, 0..1.
    Color,
    /// Where a control point is, in the system's own units.
    Point(usize),
    /// How a control point is turned, in radians.
    Angle(usize),
    /// Factors on the size and the opacity of its particles, and on how fast its time goes.
    Size,
    Alpha,
    Rate,
}

/// The time of a system: `from` at the moment `since` of the scene, and `rate` times as fast after it.
#[derive(Clone, Copy)]
struct Pace {
    since: f32,
    from: f32,
    rate: f32,
}

impl Pace {
    fn at(&self, time: f32) -> f32 {
        self.from + (time - self.since) * self.rate
    }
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
    /// The places of the parent's particles are the child's control points, from this number on.
    points: Option<usize>,
    system: System,
    spawn: Spawn,
    /// Offset from the parent system's origin.
    origin: [f32; 3],
    /// Chance that a particle gets its own child.
    probability: f32,
}

/// Step of a path through a force field, in seconds of the system's time.
const STEP: f32 = 1.0 / 60.0;
/// More particles than this are never alive at once, whatever their system allows: in a scene drawn once into a video, and
/// in one drawn live. 36,000 that fly through a field take 160 ms a frame and 380 MB, 4,000 about 18 ms.
const MOST: [f32; 2] = [40_000.0, 4000.0];

/// A push along a curl-noise field (`turbulence`): the field drifts along x
/// with time, so particles swirl instead of following fixed lines.
struct Turbulence {
    speed: f32,
    phase: f32,
    timescale: f32,
    scale: f32,
    mask: [bool; 3],
    weight: Weight,
}

/// A pull towards (negative `scale`: a push away from) a control point.
struct Attract {
    at: Point,
    scale: f32,
    threshold: f32,
    weight: Weight,
    /// Pushes up what is near (`lift`), and leaves alone what falls faster than this. What the two settings of
    /// Wallpaper Engine's snow preset do exactly is a guess from their names.
    lift: f32,
    most_down: f32,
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
    fn push(&self, pos: [f32; 3], held: &Held) -> [f32; 3] {
        let Some(centre) = self.centre.now(held) else { return [0.0; 3] };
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

/// Where a system stands in a flat scene, in the scene's units (y up).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Place {
    pub at: [f32; 2],
    pub angle: f32,
    pub scale: [f32; 2],
    /// The scene's camera.
    pub camera: [f32; 3],
    /// Where its layer stands in the scene.
    pub origin: [f32; 3],
}

impl Place {
    /// A way in the system's units as one in the scene's.
    fn out(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.angle.sin_cos();
        let (x, y) = (x * self.scale[0], y * self.scale[1]);
        [x * cos - y * sin, x * sin + y * cos]
    }

    /// The other way around.
    fn back(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        let (sin, cos) = self.angle.sin_cos();
        let unit = |v: f32, s: f32| if s.abs() < 1e-6 { 0.0 } else { v / s };
        [unit(x * cos + y * sin, self.scale[0]), unit(-x * sin + y * cos, self.scale[1])]
    }

    fn world(&self, local: [f32; 2]) -> [f32; 2] {
        let way = self.out(local);
        [self.at[0] + way[0], self.at[1] + way[1]]
    }

    fn local(&self, world: [f32; 2]) -> [f32; 2] {
        self.back([world[0] - self.at[0], world[1] - self.at[1]])
    }
}

/// What the scene holds of a system at this moment.
#[derive(Clone, Copy, Default)]
pub struct Held {
    /// The mouse in the system's own units.
    pub mouse: Option<[f32; 3]>,
    /// Control points put somewhere by the parent's particles.
    pub set: [Option<[f32; 3]>; 8],
    pub place: Option<Place>,
    /// The part of the day that is over.
    pub day: f32,
}

impl Held {
    /// How far `pos` of the system is from the camera; 0 where that is not known.
    pub fn camera_distance(&self, pos: [f32; 3]) -> f32 {
        self.place.map_or(0.0, |p| {
            let [x, y] = p.world([pos[0], pos[1]]);
            (x - p.camera[0]).hypot(y - p.camera[1]).hypot(pos[2] - p.camera[2])
        })
    }
}

/// A control point as the steps of a system see it.
#[derive(Clone, Copy, Default)]
pub struct Point {
    pub at: [f32; 3],
    /// It is the mouse: `at` is then only an offset from it.
    pub mouse: bool,
    id: usize,
}

impl Point {
    /// Number `id` of `def`: the place in the list counts, not the `id` written there. The scene's `object` may
    /// put it elsewhere (`controlpoint1` and so on of its override), and says where the system stands, for points
    /// placed in the scene.
    pub fn of(def: &Value, id: i64, object: &Value) -> Self {
        let id = id.clamp(0, 7) as usize;
        let Some(c) = def["controlpoint"].get(id) else { return Self { id, ..Self::default() } };
        let flags = c["flags"].as_i64().unwrap_or(0);
        let own = &object["instanceoverride"][format!("controlpoint{id}")];
        let offset = vec3(if own.is_null() { &c["offset"] } else { own }, 0.0);
        if flags & 1 != 0 || c["locktopointer"] == true {
            Self { at: [0.0; 3], mouse: true, id }
        } else if flags & 2 != 0 {
            let (origin, scale) = (vec3(&object["origin"], 0.0), vec3(&object["scale"], 1.0));
            let [x, y, z]: [f32; 3] = std::array::from_fn(|i| offset[i] - origin[i]);
            let (sin, cos) = (-vec3(&object["angles"], 0.0)[2]).sin_cos();
            let turned = [x * cos - y * sin, x * sin + y * cos, z];
            Self { at: std::array::from_fn(|i| if scale[i] == 0.0 { 0.0 } else { turned[i] / scale[i] }), mouse: false, id }
        } else {
            Self { at: offset, mouse: false, id }
        }
    }

    /// `None` for the mouse while it is not known.
    pub fn now(&self, held: &Held) -> Option<[f32; 3]> {
        if let Some(p) = held.set[self.id] {
            return Some(p);
        }
        if !self.mouse {
            return Some(self.at);
        }
        held.mouse.map(|m| std::array::from_fn(|i| m[i] + self.at[i]))
    }
}

/// Which control point an emitter sits on.
fn mouth(def: &Value, object: &Value) -> Point {
    Point::of(def, num(&def["emitter"][0]["controlpoint"], 0.0) as i64, object)
}

/// Whether the emitter of a system is moved by the mouse.
pub fn follows_mouse(def: &Value) -> bool {
    mouth(def, &Value::Null).mouse
}

/// Places given to particles in turn (`mapsequence…`).
struct Sequence {
    kind: Turn,
    count: f32,
    bounds: [f32; 2],
    /// There and back again, instead of starting over.
    mirror: bool,
    /// On a line only: how far it bulges and which way, as a part of its length (bit 8 of `flags`).
    arc: [f32; 3],
    /// On a line only: how much smaller particles are at its ends (bit 4 of `flags`).
    taper: f32,
}

/// Bits of `flags` of `mapsequencebetweencontrolpoints`, from Wallpaper Engine's frames.
const TAPERED: i64 = 4;
const ARCED: i64 = 8;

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
            let flags = i["flags"].as_i64().unwrap_or(0);
            let line = matches!(kind, Turn::Between(..));
            let way = if i["arcdirection"].is_null() { [0.0, 1.0, 0.0] } else { vec3(&i["arcdirection"], 0.0) };
            let amount = if line && flags & ARCED != 0 { num(&i["arcamount"], 0.0) } else { 0.0 };
            let taper = if line && flags & TAPERED != 0 { num(&i["sizereductionamount"], 1.0) } else { 0.0 };
            let (count, mirror) = (num(&i["count"], 10.0).max(1.0), i["limitbehavior"] == "mirror");
            Some(Self { kind, count, bounds, mirror, arc: way.map(|w| w * amount), taper })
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
    drag: f32,
    /// Gravity makes nothing fall faster than this (`gravityspeedlimit`).
    limit: Option<f32>,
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
    size_scale: Cell<f32>,
    speed_scale: f32,
    life_scale: Cell<f32>,
    alpha_scale: Cell<f32>,
    /// The scene's `rate` override: how fast the whole system runs.
    pace: Cell<Pace>,
    color: Cell<Option<[f32; 3]>>,
    /// What it takes the place of.
    middle: Option<[f32; 3]>,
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
    /// The mouse, the control points and the place of the system, as the scene has them now.
    held: Cell<Held>,
    /// Gravity of its movement with the scene's speed override, in its own units.
    gravity: [f32; 3],
    /// The point the emitter sits on.
    mouth: Point,
    /// The parent's particles move the point the emitter sits on.
    fed: bool,
    /// A turn of what comes out, from the scene's `controlpointangle` of that point.
    tilt: Cell<Option<f32>>,
    /// The turn the scene itself gives.
    own_tilt: f32,
    /// What was so when each particle was born: where the emitter's point was, and how things moved.
    homes: RefCell<HashMap<i64, Home>>,
    /// When the place was told last, and how fast the system and the mouse move.
    seen: Cell<Option<Seen>>,
    speeds: Cell<([f32; 2], [f32; 3])>,
    /// Particles stay in the scene when the system moves (bit 1 of the top `flags`).
    in_world: bool,
    /// Particles of a flat scene nearer or farther than its plane (bit 4).
    pub perspective: bool,
    /// Particles come out with the sound (`audioprocessingmode`).
    hears: Option<Hears>,
    /// Exponent of the random lifetime.
    life_bend: f32,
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
    /// Its particles take the colour of the picture where they come out.
    copies: bool,
    /// The place in the picture each particle came out of.
    starts: RefCell<HashMap<i64, Spot>>,
    /// Where on a path particles came out, and which way it went there.
    left: RefCell<HashMap<i64, [[f32; 3]; 2]>>,
}

/// When a system was told its place, where that was and where the mouse.
type Seen = (f32, [f32; 2], Option<[f32; 3]>);

/// What was so when a particle was born.
#[derive(Clone, Copy)]
struct Home {
    /// How a script had turned that point.
    tilt: f32,
    /// Where the emitter's control point was.
    point: [f32; 3],
    place: Option<Place>,
    /// Speed of the system in the scene and of the mouse in its own units.
    speeds: ([f32; 2], [f32; 3]),
}

/// An emitter that follows the sound, as the shaders of Wallpaper Engine's effects do.
struct Hears {
    /// 1 the left channel, 2 the right, 3 both.
    mode: i64,
    bounds: [f32; 2],
    exponent: f32,
    from: usize,
    to: usize,
    /// Particles a second at the loudest.
    rate: f32,
    /// The time last heard, and the part of a particle left over.
    left: Cell<(f32, f32)>,
    spectrum: RefCell<Vec<f32>>,
}

impl Hears {
    fn of(emitter: &Value, rate: f32) -> Option<Self> {
        let mode = num(&emitter["audioprocessingmode"], 0.0) as i64;
        // What is left out is a guess, from the strings of Wallpaper Engine and its shaders.
        let bounds = match numbers(&emitter["audioprocessingbounds"])[..] {
            [a, b, ..] => [a, b],
            _ => [0.8, 1.0],
        };
        let band = |k: &str, or: f32| num(&emitter[k], or).clamp(0.0, 15.0) as usize;
        let from = band("audioprocessingfrequencystart", 0.0);
        (1..=3).contains(&mode).then(|| Self {
            mode,
            bounds,
            exponent: num(&emitter["audioprocessingexponent"], 1.0),
            from,
            to: band("audioprocessingfrequencyend", 1.0).max(from),
            rate,
            left: Cell::new((0.0, 0.0)),
            spectrum: RefCell::default(),
        })
    }

    /// How strong the chosen part of the sound is, 0..1.
    fn response(&self) -> f32 {
        let spectrum = self.spectrum.borrow();
        if spectrum.is_empty() {
            return 0.0;
        }
        let sides: &[bool] = match self.mode {
            1 => &[false],
            2 => &[true],
            _ => &[false, true],
        };
        let mean = sides
            .iter()
            .map(|&right| crate::audio::Spectrum::bands(&spectrum, 16, right)[self.from..=self.to].iter().sum::<f32>())
            .sum::<f32>()
            / (sides.len() * (self.to - self.from + 1)) as f32;
        let [low, high] = self.bounds;
        let t = ((mean - low) / (high - low).max(1e-4)).clamp(0.0, 1.0);
        (t * t * (3.0 - 2.0 * t)).powf(self.exponent).clamp(0.0, 1.0)
    }

    /// How many particles are due at `time`.
    fn due(&self, time: f32) -> u32 {
        let (last, over) = self.left.get();
        // A jump in time, such as the start over of a live scene, counts for nothing.
        let step = time - last;
        let step = if (0.0..0.5).contains(&step) { step } else { 0.0 };
        let sum = over + self.rate * self.response() * step;
        self.left.set((time, sum.fract()));
        sum as u32
    }
}

/// A random number of a step, bent by its `exponent`.
fn spread(r: f32, step: &Value) -> f32 {
    match num(&step["exponent"], 1.0) {
        1.0 => r,
        e => r.powf(e.max(0.0)),
    }
}

/// Which of a step's `disabledinstanceoverrides` switch off the scene's size override (in `sizechange`) and its speed
/// override (on the gravity of `movement`), measured in Wallpaper Engine.
const NO_SIZE: i64 = 1;
const NO_SPEED: i64 = 8;

fn switched_off(step: &Value, which: i64) -> bool {
    step["disabledinstanceoverrides"].as_i64().unwrap_or(0) & which != 0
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
                weight: Weight::of(t),
                speed: mix(num(&t["speedmin"], 500.0), num(&t["speedmax"], 1000.0), random(seed, -1, 900)),
                phase: mix(num(&t["phasemin"], 0.0), num(&t["phasemax"], 0.0), random(seed, -1, 901)),
                timescale: num(&t["timescale"], 20.0),
                scale: num(&t["scale"], 0.01),
                mask: mask.map(|m| m != 0.0),
            }
        });
        // A control point tied to the mouse is not there in a video.
        let attract: Vec<Attract> = def["operator"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|o| o["name"] == "controlpointattract" && num(&o["scale"], 512.0) != 0.0)
            .filter_map(|o| {
                let mut at = Point::of(def, num(&o["controlpoint"], 0.0) as i64, object);
                if at.mouse && !live {
                    return None;
                }
                let origin = vec3(&o["origin"], 0.0);
                at.at = std::array::from_fn(|i| at.at[i] + origin[i]);
                Some(Attract {
                    at,
                    scale: num(&o["scale"], 512.0),
                    threshold: num(&o["threshold"], 512.0),
                    weight: Weight::of(o),
                    lift: num(&o["lift"], 0.0),
                    most_down: num(&o["maxdownwardspeed"], f32::INFINITY),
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
        let movement = first_movement(def);
        let limit = movement.and_then(|m| numbers(&m["gravityspeedlimit"]).first().copied());
        if turbulence.is_none()
            && attract.is_empty()
            && vortices.is_empty()
            && rules.is_empty()
            && flock.is_none()
            && pulls.is_empty()
            && limit.is_none()
        {
            return None;
        }
        Some(Field { limit, drag: movement.map_or(0.0, |m| num(&m["drag"], 0.0)), turbulence, attract, vortices, rules, flock, pulls })
    }

    /// Acceleration at `pos` and system time `time`, besides gravity and drag. `deep`: in a 3D scene.
    fn push(&self, pos: [f32; 3], velocity: [f32; 3], time: f32, done: f32, held: &Held, deep: bool) -> [f32; 3] {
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
                        a[i] += (c[i] / length) as f32 * t.speed * t.weight.at(done);
                    }
                }
            }
        }
        for c in &self.attract {
            let Some(at) = c.at.now(held) else { continue };
            let d = [at[0] - pos[0], at[1] - pos[1], depth(at[2] - pos[2])];
            let distance = d[0].hypot(d[1]).hypot(d[2]);
            if distance < c.threshold && distance > 1e-3 && -velocity[1] <= c.most_down {
                let weight = c.weight.at(done);
                a = std::array::from_fn(|i| a[i] + d[i] / distance * c.scale * weight);
                a[1] += c.lift * weight;
            }
        }
        for v in &self.vortices {
            let push = v.push(pos, held);
            a = std::array::from_fn(|i| a[i] + push[i]);
        }
        a
    }
}

impl System {
    /// Run `child` as `spawn` says, `origin` away from this system's origin.
    pub fn attach(&mut self, child: System, spawn: Spawn, origin: [f32; 3], probability: f32) {
        self.children.push(Child { system: child, spawn, origin, probability, points: None });
    }

    /// The link of a child in the parent's file: with bit 1 of its `flags` the places of the parent's particles are
    /// the control points of the child attached last, from `controlpointstartindex` on.
    pub fn link(&mut self, link: &Value) {
        if let Some(c) = self.children.last_mut().filter(|_| link["flags"].as_i64().unwrap_or(0) & 1 != 0) {
            let start = num(&link["controlpointstartindex"], 0.0).max(0.0) as usize;
            c.points = Some(start);
            // What it put out while the parent had no particle there stays where it was too.
            c.system.fed = c.system.mouth.id >= start;
        }
    }

    /// `None` for renderers that are not known. `live`: the scene is drawn
    /// live and knows the mouse.
    pub fn new(def: Value, object: &Value, seed: u64, live: bool) -> Option<Self> {
        let r = &def["renderer"][0];
        let shape = match r["name"].as_str().unwrap_or("sprite") {
            "sprite" => Shape::Sprite,
            "spritetrail" => Shape::Streak { factor: num(&r["length"], 0.05), longest: num(&r["maxlength"], 10.0) },
            "ropetrail" => {
                let given = num(&r["segments"], 0.0).clamp(0.0, 64.0);
                // Fading is only there for a picture that moves along, as in Wallpaper Engine's shader.
                let moves = r["uvscrolling"] == true;
                Shape::Tail {
                    seconds: num(&r["length"], 0.5).max(given * TRAIL_STEP),
                    parts: (given as u32).max(SEGMENTS),
                    fade: (moves && r["fadealpha"] == true, moves && r["fadesize"] == true),
                }
            }
            "rope" => Shape::Rope(RopeLook {
                subdivision: num(&r["subdivision"], 3.0).clamp(0.0, 16.0) as u32,
                scale: num(&r["uvscale"], 1.0).max(1e-3),
                scrolling: r["uvscrolling"] == true,
                smoothing: r["uvsmoothing"] != false,
            }),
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
        let most = num(&def["maxcount"], 100.0).clamp(1.0, MOST[live as usize]);
        let pulses = Pulses::of(&def["emitter"][0], seed);
        // An emitter that follows the sound puts out what it hears, as long as there is room.
        let hears = Hears::of(&def["emitter"][0], rate);
        if !pulses.as_ref().is_some_and(|p| p.most > 0 && p.most as f32 <= most) {
            rate = rate.min(most / longest);
        }
        if hears.is_some() {
            rate = 0.0;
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
        let speed_scale = num(&o["speed"], 1.0);
        let mouth = mouth(&def, object);
        // A video has no mouse: what would sit under it stays where its file says.
        let mouth = Point { mouse: mouth.mouse && live, ..mouth };
        let gravity = first_movement(&def).map_or([0.0; 3], |m| {
            let scale = if switched_off(m, NO_SPEED) { 1.0 } else { speed_scale };
            vec3(&m["gravity"], 0.0).map(|g| g * scale)
        });
        let flags = def["flags"].as_i64().unwrap_or(0);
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
            size_scale: Cell::new(num(&o["size"], 1.0)),
            speed_scale,
            life_scale: Cell::new(life_scale),
            life_bend: named(&def, "initializer", "lifetimerandom").map_or(1.0, |l| num(&l["exponent"], 1.0).max(0.0)),
            held: Cell::new(Held::default()),
            gravity,
            mouth,
            fed: false,
            own_tilt: vec3(&o[format!("controlpointangle{}", mouth.id)], 0.0)[2],
            tilt: Cell::new(None),
            homes: RefCell::default(),
            seen: Cell::new(None),
            speeds: Cell::default(),
            in_world: flags & 1 != 0,
            perspective: flags & 4 != 0,
            hears,
            alpha_scale: Cell::new(num(&o["alpha"], 1.0)),
            pace: Cell::new(Pace { since: 0.0, from: 0.0, rate: num(&o["rate"], 1.0).max(0.0) }),
            color: Cell::new(color),
            // Older files have a `color` instead, which nothing was seen with.
            middle: if o["colorn"].is_null() && !o["color"].is_null() { None } else { middle_color(&def) },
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
            pushed: RefCell::default(),
            flown: Cell::new(None),
            pulses,
            shell: RefCell::default(),
            spots: RefCell::new(None),
            path: RefCell::new(None),
            plane: Cell::new([0.0, 0.0, 1.0]),
            travel: first_movement(&def).filter(|m| m["name"] == "movementpath").map(Travel::of),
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
        self.held.set(Held { mouse: at, ..self.held.get() });
        for c in &self.children {
            c.system.set_mouse(at.map(|m| std::array::from_fn(|i| m[i] - c.origin[i])));
        }
    }

    /// Tell the system (and those attached to it) where it stands at `time`, and what part of the day is over.
    /// Call it after `set_mouse`.
    pub fn set_place(&self, place: Option<Place>, time: f32, day: f32) {
        let held = Held { place, day, ..self.held.get() };
        self.held.set(held);
        let at = place.map_or([0.0; 2], |p| p.at);
        let (system, mouse) = match self.seen.get() {
            Some((then, was, mouse)) if time > then && time - then < 0.5 => {
                let dt = time - then;
                let mouse = mouse.zip(held.mouse).map_or([0.0; 3], |(a, b)| std::array::from_fn(|i| (b[i] - a[i]) / dt));
                (std::array::from_fn(|i| (at[i] - was[i]) / dt), mouse)
            }
            // Told twice of the same moment: as before.
            Some((then, ..)) if time == then => return,
            _ => ([0.0; 2], [0.0; 3]),
        };
        self.speeds.set((system, mouse));
        self.seen.set(Some((time, at, held.mouse)));
        for c in &self.children {
            let place = place.map(|p| Place { at: p.world([c.origin[0], c.origin[1]]), ..p });
            c.system.set_place(place, time, day);
        }
    }

    /// Tell the system (and those attached to it) what is playing.
    pub fn set_audio(&self, spectrum: &[f32]) {
        if let Some(h) = &self.hears {
            let mut heard = h.spectrum.borrow_mut();
            heard.clear();
            heard.extend_from_slice(spectrum);
        }
        for c in &self.children {
            c.system.set_audio(spectrum);
        }
    }

    /// Put out what the sound asks for up to `time`, in the system's time.
    fn listen(&self, time: f32) {
        if let Some(h) = &self.hears {
            let count = h.due(time);
            if count > 0 && !self.orders.borrow().paused() {
                self.emit(count, time);
            }
        }
    }

    /// What was so when particle `n` was born, as far as it was seen then.
    fn home(&self, n: i64) -> Home {
        *self.homes.borrow_mut().entry(n).or_insert_with(|| {
            let held = self.held.get();
            let tilt = self.tilt.get().unwrap_or(self.own_tilt);
            Home { tilt, point: self.mouth.now(&held).unwrap_or(self.mouth.at), place: held.place, speeds: self.speeds.get() }
        })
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
        if let Order::Set(Setting::Rate, [rate, ..]) = order {
            // What was before stays as it went by.
            self.pace.set(Pace { since: time, from: self.pace.get().at(time), rate: rate.clamp(0.0, 1000.0) });
            return;
        }
        self.obey(order, self.pace.get().at(time));
    }

    /// What a script sets counts for this system, not for its children.
    fn set(&self, setting: Setting, value: [f32; 3]) {
        match setting {
            Setting::Lifetime => self.life_scale.set(value[0].clamp(0.0, 1000.0)),
            Setting::Color => self.color.set(Some(value)),
            // Children were made with the same factors.
            Setting::Size | Setting::Alpha => {
                let factor = if setting == Setting::Size { &self.size_scale } else { &self.alpha_scale };
                factor.set(value[0].max(0.0));
                self.children.iter().for_each(|c| c.system.set(setting, value));
            }
            Setting::Point(n) if n < 8 => {
                let mut held = self.held.get();
                held.set[n] = Some(value);
                self.held.set(held);
            }
            Setting::Angle(n) if n == self.mouth.id => self.tilt.set(Some(value[2])),
            _ => {}
        }
    }

    fn obey(&self, order: Order, time: f32) {
        if let Order::Set(setting, value) = order {
            self.set(setting, value);
            return;
        }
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
        let r = self.random(n, 0);
        let r = if self.life_bend == 1.0 { r } else { r.powf(self.life_bend) };
        mix(self.life.0, self.life.1, r) * self.life_scale.get()
    }

    fn longest(&self) -> f32 {
        self.life.0.max(self.life.1) * self.life_scale.get()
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
        self.homes.borrow_mut().retain(|n, _| keep(n));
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
        let time = self.pace.get().at(time);
        self.orders.borrow_mut().at(time);
        self.listen(time);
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
                Shape::Tail { seconds, parts, fade } => {
                    let step = seconds.min(age) / parts as f32;
                    let points: Vec<[f32; 3]> = (0..=parts).map(|i| self.position(n, age - step * i as f32)).collect();
                    ribbon(&points, p.size[0], p.color, fade, self.least(), out);
                }
                Shape::Rope(_) => {}
            }
        }
        if let Shape::Rope(look) = self.shape {
            // Every particle gives the rope its own width and colour where it is.
            // Those put out after a rest make a rope of their own.
            for rope in alive.chunk_by(|a, b| self.turn(a.0).0 == self.turn(b.0).0).rev() {
                self.rope(rope, &look, time, out);
            }
        }
        let mut near = Vec::new();
        for (i, c) in self.children.iter().enumerate() {
            let child = &c.system;
            if let Some(start) = c.points {
                let mut held = child.held.get();
                held.set = [None; 8];
                for (slot, &(n, age, _)) in held.set.iter_mut().skip(start).zip(&alive) {
                    let at = self.position(n, age);
                    *slot = Some(std::array::from_fn(|i| at[i] - c.origin[i]));
                }
                child.held.set(held);
            }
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
                    child.listen(time);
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

    /// One rope through `alive`, which runs from oldest to newest, as Wallpaper Engine draws it: a curve through the
    /// particles (`genericropeparticle.geom`), and the picture along it as its frames show.
    fn rope(&self, alive: &[(i64, f32, f32)], look: &RopeLook, time: f32, out: &mut Vec<Sprite>) {
        let knots: Vec<Sprite> = alive.iter().rev().map(|&(n, age, life)| self.sprite(n, age, age / life)).collect();
        if knots.len() < 2 {
            return;
        }
        let count = knots.len() - 1;
        // How many pieces between two particles the picture takes to run once.
        let many = if look.scrolling {
            (self.rate * (self.life.0 + self.life.1) / 2.0 * self.life_scale.get() - 1.0) / look.scale - 1.0
        } else {
            knots.len() as f32 / look.scale - 1.0
        };
        let many = if many.abs() < 0.5 { 0.5f32.copysign(many) } else { many };
        // What is left of the way to the next birth: the picture moves on evenly instead of in steps.
        let newest = alive[alive.len() - 1].0;
        let waits = if look.smoothing && self.rate > 0.0 && (0..BURST).contains(&newest) {
            1.0 - ((time - self.birth(newest)) * self.rate).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let along = |i: usize| {
            if look.scrolling {
                let n = alive[alive.len() - 1 - i].0;
                // The first particle starts one picture on: a picture that is not repeated tells.
                1.0 - (n.rem_euclid(1 << 16) as f32) / many
            } else {
                1.0 - ((count - i) as f32 + waits) / many
            }
        };
        let minus = |a: [f32; 3], b: [f32; 3]| -> [f32; 3] { std::array::from_fn(|i| a[i] - b[i]) };
        let unit = |v: [f32; 3]| {
            let long = dot(v, v).sqrt();
            if long < 1e-6 {
                v
            } else {
                v.map(|x| x / long)
            }
        };
        for i in 0..count {
            let (a, b) = (&knots[i], &knots[i + 1]);
            let before = knots[i.saturating_sub(1)].pos;
            let after = knots[(i + 2).min(count)].pos;
            // Handles of the curve, and the ways it goes at both ends, towards the newer.
            let (first, last) = (minus(before, b.pos), minus(a.pos, after));
            let handles: [[f32; 3]; 2] =
                [std::array::from_fn(|k| a.pos[k] - first[k] * 0.15), std::array::from_fn(|k| b.pos[k] + last[k] * 0.15)];
            let (first, last) = (unit(first), unit(last));
            let parts = look.subdivision as usize + 1;
            let point = |j: usize| {
                let x = j as f32 / parts as f32;
                let s = x * x * (3.0 - 2.0 * x);
                let t = 1.0 - s;
                let weights = [t * t * t, 3.0 * s * t * t, 3.0 * s * s * t, s * s * s];
                let pos: [f32; 3] = std::array::from_fn(|k| {
                    weights[0] * a.pos[k] + weights[1] * handles[0][k] + weights[2] * handles[1][k] + weights[3] * b.pos[k]
                });
                (pos, unit(std::array::from_fn(|k| mix(first[k], last[k], s))), s)
            };
            let (v0, v1) = (along(i), along(i + 1));
            let mut from = point(0);
            for j in 1..=parts {
                let to = point(j);
                let middle = (from.2 + to.2) / 2.0;
                let color = std::array::from_fn(|c| mix(a.color[c], b.color[c], middle));
                let width = mix(a.size[0], b.size[0], middle);
                let v = [mix(v0, v1, from.2), mix(v0, v1, to.2) - mix(v0, v1, from.2)];
                if let Some(mut piece) = segment(from.0, to.0, width, color, v, self.least()) {
                    let d = minus(from.0, to.0);
                    let turn = |way: [f32; 3]| {
                        let (cos, sin) = (d[0] * way[0] + d[1] * way[1], d[0] * way[1] - d[1] * way[0]);
                        // A rope that doubles back is not squeezed to nothing.
                        let angle = sin.atan2(cos).clamp(-1.2, 1.2);
                        [angle.cos(), angle.sin()]
                    };
                    let ([c0, s0], [c1, s1]) = (turn(from.1), turn(to.1));
                    piece.bend = [c0, s0, c1, s1];
                    out.push(piece);
                }
                from = to;
            }
        }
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
        let held = self.held.get();
        // The emitter sits on its control point; particles placed between two points go where those are.
        let between = self.sequences.iter().any(|s| matches!(s.kind, Turn::Between(..)));
        if !between && emitter["name"] != "layerimage" && emitter["name"] != "layerpath" {
            // One that moves leaves its particles where it was.
            let moves = self.mouth.mouse || self.fed || held.set[self.mouth.id].is_some();
            let point = if moves { self.home(n).point } else { self.mouth.at };
            pos = std::array::from_fn(|i| pos[i] + point[i]);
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
                    let Some(c) = centre.now(&held) else { continue };
                    // From the top where the circle allows it, then with the clock, as Wallpaper Engine goes.
                    let side = if axis[0].abs() > 0.9 { [0.0, 1.0, 0.0] } else { [1.0, 0.0, 0.0] };
                    let up = cross(*axis, side);
                    let length = dot(up, up).sqrt();
                    let up = up.map(|x| x / length);
                    let right = cross(up, *axis);
                    let (sin, cos) = (part * TAU).sin_cos();
                    let out: [f32; 3] = std::array::from_fn(|i| up[i] * cos + right[i] * sin);
                    let along: [f32; 3] = std::array::from_fn(|i| right[i] * cos - up[i] * sin);
                    let from: [f32; 3] = std::array::from_fn(|i| pos[i] - c[i]);
                    let radius = if emitter["name"] == "boxrandom" { dot(from, from).sqrt() } else { far };
                    pos = std::array::from_fn(|i| c[i] + out[i] * radius);
                    away = [out[0], out[1], if self.deep { out[2] } else { 0.0 }];
                    let push: [f32; 3] = std::array::from_fn(|i| mix(speed[0][i], speed[1][i], r(50 + i as u64)));
                    velocity = std::array::from_fn(|i| velocity[i] + along[i] * push[0] + out[i] * push[1] + axis[i] * push[2]);
                }
                Turn::Between(a, b) => {
                    let (Some(a), Some(b)) = (a.now(&held), b.now(&held)) else { continue };
                    // Around the line they lie as the emitter puts them.
                    let long = (b[0] - a[0]).hypot(b[1] - a[1]).hypot(b[2] - a[2]);
                    let bulge = long * 4.0 * part * (1.0 - part);
                    pos = std::array::from_fn(|i| pos[i] + a[i] + (b[i] - a[i]) * part + s.arc[i] * bulge);
                }
            }
        }
        velocity = std::array::from_fn(|i| velocity[i] + away[i] * outward);
        // One that a script turns leaves what it put out before as it was.
        let tilt = if self.tilt.get().is_some() { self.home(n).tilt } else { self.own_tilt };
        if tilt != 0.0 {
            let (sin, cos) = tilt.sin_cos();
            velocity = [velocity[0] * cos - velocity[1] * sin, velocity[0] * sin + velocity[1] * cos, velocity[2]];
        }
        if let Some(v) = init("inheritcontrolpointvelocity") {
            let point = Point::of(&self.def, num(&v["controlpoint"], 0.0) as i64, &Value::Null);
            let (system, mouse) = self.home(n).speeds;
            let moves = if point.mouse {
                mouse
            } else {
                let [x, y] = self.home(n).place.map_or([0.0; 2], |p| p.back(system));
                [x, y, 0.0]
            };
            let part = mix(num(&v["min"], 0.0), num(&v["max"], 1.0), r(26)) / self.speed_scale.max(1e-3);
            velocity = std::array::from_fn(|i| velocity[i] + moves[i] * part);
        }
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
            let mut s = State { n, time: self.birth(n), life, pos, velocity, held, ..State::default() };
            r.apply(&mut s);
            velocity = s.velocity;
        }
        // Gravity pulls down in the scene, also for particles left there by a turned system.
        let mut gravity = self.gravity;
        if let Some(place) = self.in_world.then(|| self.home(n).place).flatten() {
            if place.angle != 0.0 {
                let (sin, cos) = (-place.angle).sin_cos();
                gravity = [gravity[0] * cos - gravity[1] * sin, gravity[0] * sin + gravity[1] * cos, gravity[2]];
            }
        }
        // Until when it moved, for what only sways while it does.
        let mut stopped = age;
        let velocity = velocity.map(|v| v * self.speed_scale);
        if let Some(field) = &self.field {
            let path = self.stepped(n, age.max(0.0), field, pos, velocity, gravity);
            pos = path;
            if let Some(at) = self.paths.borrow().get(&n).and_then(|p| p.iter().skip(1).position(|s| s[3..] == [0.0; 3])) {
                stopped = stopped.min(at as f32 * STEP);
            }
        } else {
            let drag = first_movement(&self.def).map_or(0.0, |m| num(&m["drag"], 0.0));
            // Time travelled, shortened by drag.
            let travelled = if drag > 0.001 { (1.0 - (-drag * age).exp()) / drag } else { age };
            for i in 0..3 {
                pos[i] += velocity[i] * travelled + 0.5 * gravity[i] * age * age;
            }
            if velocity == [0.0; 3] && gravity == [0.0; 3] {
                stopped = 0.0;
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
            let weight = Weight::of(o).at(age / self.lifetime(n).max(1e-3));
            let at = if o["onlywhenmoving"] == true { stopped } else { age };
            for i in 0..3 {
                let phase = r(32 + i as u64) * TAU;
                pos[i] += mask[i] * amount * weight * ((at * speed + phase).sin() - phase.sin());
            }
        }
        // Left in the scene where the system was when it was born.
        if self.in_world {
            if let (Some(born), Some(now)) = (self.home(n).place, held.place) {
                if born != now {
                    [pos[0], pos[1]] = now.local(born.world([pos[0], pos[1]]));
                }
            }
        }

        [pos[0], pos[1], if self.deep || self.perspective { pos[2] } else { 0.0 }]
    }

    /// Where particle `n` is at `age` on a path stepped through `field` from
    /// `start` with `velocity`. Drag acts as in the closed form of `movement`.
    fn stepped(&self, n: i64, age: f32, field: &Field, start: [f32; 3], velocity: [f32; 3], gravity: [f32; 3]) -> [f32; 3] {
        let born = self.birth(n);
        // Its size as it starts, for rules that read it and collisions that keep it off by its radius.
        let size = if field.rules.is_empty() { 0.0 } else { self.first_size(n) * 4.0 };
        let mut paths = self.paths.borrow_mut();
        let path = paths.entry(n).or_insert_with(|| vec![[start[0], start[1], start[2], velocity[0], velocity[1], velocity[2]]]);
        let want = (age / STEP).floor() as usize + 1;
        let held = self.held.get();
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
                size,
                held,
                ..State::default()
            };
            if !field.rules.is_empty() {
                for rule in &field.rules {
                    rule.steer(&mut state, STEP);
                }
                [x, y, z] = state.pos;
                [vx, vy, vz] = state.velocity;
            }
            let mut push = field.push([x, y, z], [vx, vy, vz], born + since, state.done, &held, self.deep);
            if let Some(path) = self.path.borrow().as_ref().filter(|_| !field.pulls.is_empty()) {
                for p in &field.pulls {
                    let more = p.push(path, [x, y, z], [vx, vy, vz]);
                    for i in 0..if self.deep { 3 } else { 2 } {
                        push[i] += more[i];
                    }
                }
            }
            let others = self.pushed.borrow().get(&n).copied().unwrap_or([0.0; 3]);
            let mut fall = [gravity[0], gravity[1], if self.deep { gravity[2] } else { 0.0 }];
            if let Some(most) = field.limit {
                // Gravity speeds it up to the limit, and does not slow what is faster already.
                let pull = dot(fall, fall).sqrt();
                if pull > 0.0 {
                    let along = dot([vx, vy, vz], fall) / pull;
                    let part = ((most - along) / (pull * STEP)).clamp(0.0, 1.0);
                    fall = fall.map(|g| g * part);
                }
            }
            let a = [fall[0] + push[0] + others[0], fall[1] + push[1] + others[1], fall[2] + push[2] + others[2]];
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

    /// The size `sizerandom` gives it, and half its width on screen.
    fn first_size(&self, n: i64) -> f32 {
        let size = named(&self.def, "initializer", "sizerandom")
            .map_or(20.0, |s| mix(num(&s["min"], 0.0), num(&s["max"], 20.0), spread(self.random(n, 1), s)));
        size * self.size_scale.get() / 4.0
    }

    fn sprite(&self, n: i64, age: f32, done: f32) -> Sprite {
        let init = |name: &str| named(&self.def, "initializer", name);
        let op = |name: &str| named(&self.def, "operator", name);
        let r = |k: u64| self.random(n, k);
        let pos = self.position(n, age);

        // How it looks.
        let mut size = self.first_size(n) * 4.0;
        let mut alpha = init("alpharandom").map_or(1.0, |a| mix(num(&a["min"], 0.0), num(&a["max"], 1.0), spread(r(2), a)));
        let chosen = self.color.get().zip(self.middle.filter(|_| !self.copies));
        let own = |c: [f32; 3]| chosen.map_or(c, |(new, middle)| recolored(c, middle, new));
        let mut color = init("colorrandom").map_or([1.0; 3], |c| {
            let (lo, hi) = (vec3(&c["min"], 255.0), vec3(&c["max"], 255.0));
            let (lo, hi) = (own(lo.map(|v| v / 255.0)), own(hi.map(|v| v / 255.0)));
            let t = spread(r(3), c);
            std::array::from_fn(|i| mix(lo[i], hi[i], t))
        });
        if let Some(c) = self.picked_color(n) {
            color = own(c);
        }
        // Whether the picture's colour takes the place of the system's own or tints it is a guess.
        if let Some((_, c)) = self.starts.borrow().get(&n).filter(|_| self.copies) {
            color = std::array::from_fn(|i| color[i] * c[i]);
        }
        let life = self.lifetime(n);
        let held = self.held.get();
        // How fast it turns: only under `angularmovement`.
        let spin = op("angularmovement").and(init("angularvelocityrandom")).map_or(0.0, |a| {
            let lo = numbers(&a["min"]).last().copied().unwrap_or(-5.0);
            let hi = numbers(&a["max"]).last().copied().unwrap_or(5.0);
            mix(lo, hi, r(5))
        });
        let mut turned = 0.0;
        if !self.remaps.0.is_empty() {
            let pos = self.position(n, 0.0);
            let time = self.birth(n);
            let mut s = State { n, time, life, pos, size, alpha, color, spin, held, ..State::default() };
            for step in self.remaps.0.iter().filter(|s| !s.output.moves()) {
                step.apply(&mut s);
            }
            (size, alpha, color, turned) = (s.size, s.alpha, s.color, s.angle);
        }
        if let Some(s) = op("sizechange") {
            let (from, to) = (num(&s["starttime"], 0.0), num(&s["endtime"], 1.0));
            let t = ((done - from) / (to - from).max(0.001)).clamp(0.0, 1.0);
            size *= mix(num(&s["startvalue"], 1.0), num(&s["endvalue"], 0.0), t);
            // Wallpaper Engine takes the scene's size override a second time here.
            if !switched_off(s, NO_SIZE) {
                size *= self.size_scale.get();
            }
        }
        for s in self.sequences.iter().filter(|s| s.taper != 0.0) {
            let part = s.part(self.turn(n).1).clamp(0.0, 1.0);
            size *= 1.0 - s.taper * (1.0 - 4.0 * part * (1.0 - part));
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
            alpha *= mix(1.0, mix(lo, hi, 0.5 + 0.5 * (age * speed + r(41) * TAU).sin()), Weight::of(o).at(done));
        }
        if let Some(c) = op("alphachange") {
            alpha *= change(done, num(&c["starttime"], 0.0), num(&c["endtime"], 1.0), num(&c["startvalue"], 1.0), num(&c["endvalue"], 0.0));
        }
        if let Some(tint) = self.color.get().filter(|_| chosen.is_none()) {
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
            let time = self.birth(n) + age;
            let mut s = State { n, time, done, life, pos, velocity, size, alpha, color, angle, spin, held };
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
            color: [color[0], color[1], color[2], (alpha * self.alpha_scale.get()).clamp(0.0, 1.0)],
            bend: FLAT,
        }
    }
}

/// Hue, saturation and value, 0..1.
fn to_hsv([r, g, b]: [f32; 3]) -> [f32; 3] {
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let wide = most - least;
    if wide <= 0.0 {
        return [0.0, 0.0, most];
    }
    let hue = if most == r {
        (g - b) / wide
    } else if most == g {
        2.0 + (b - r) / wide
    } else {
        4.0 + (r - g) / wide
    };
    [(hue / 6.0).rem_euclid(1.0), wide / most, most]
}

fn from_hsv([hue, saturation, value]: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| {
        let pure = (((hue + [1.0, 2.0 / 3.0, 1.0 / 3.0][i]).rem_euclid(1.0) * 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
        value * mix(1.0, pure, saturation)
    })
}

/// The middle of the colours a system gives its particles, as hue, saturation and value.
pub fn middle_color(def: &Value) -> Option<[f32; 3]> {
    let steps = def["initializer"].as_array()?;
    let step = steps.iter().rfind(|s| matches!(s["name"].as_str(), Some("hsvcolorrandom" | "colorlist" | "colorrandom")))?;
    let mean = |all: &[[f32; 3]]| to_hsv(std::array::from_fn(|i| all.iter().map(|c| c[i]).sum::<f32>() / all.len().max(1) as f32));
    Some(match step["name"].as_str()? {
        "colorrandom" => mean(&["min", "max"].map(|k| vec3(&step[k], 255.0).map(|c| c / 255.0))),
        "colorlist" => mean(&step["colors"].as_array()?.iter().map(|c| vec3(c, 1.0)).collect::<Vec<_>>()),
        _ => ["hue", "saturation", "value"].map(|k| (num(&step[format!("{k}min")], 0.0) + num(&step[format!("{k}max")], 1.0)) / 2.0),
    })
}

/// The colour override of a layer (`colorn`) takes the place of the middle of the system's colours in hue and saturation,
/// and the others keep as far from it as they were. Its value does not: that one is multiplied, so dark particles stay dark.
/// Particles lie between the two colours after that. So it is in frames of Wallpaper Engine: with red and yellowish white
/// the colours end where these do, brown light with white is a grey of 0.4, not white, and grey smoke with a dark grey is
/// nearly black. For the newer ways to choose a colour it is a guess.
fn recolored(color: [f32; 3], middle: [f32; 3], chosen: [f32; 3]) -> [f32; 3] {
    let (mut own, new) = (to_hsv(color), to_hsv(chosen));
    if own[1] == 0.0 {
        // Greys have no hue of their own. That they take the chosen one is a guess: no others are seen in a preview.
        own[0] = middle[0];
    }
    let [hue, saturation] = std::array::from_fn(|i| own[i] + new[i] - middle[i]);
    from_hsv([hue, saturation.clamp(0.0, 1.0), (own[2] * new[2]).clamp(0.0, 1.0)])
}

/// Whether a picture emitter gives its particles the colours of the picture.
pub fn copies_color(emitter: &Value) -> bool {
    emitter["name"] == "layerimage" && emitter["flags"].as_i64().unwrap_or(0) & !6 != 0
}

/// Quads joining `points`, which start at the head; the picture runs along the whole ribbon. `fade`: its opacity,
/// and its width, go down towards both ends.
fn ribbon(points: &[[f32; 3]], width: f32, color: [f32; 4], fade: (bool, bool), least: f32, out: &mut Vec<Sprite>) {
    let count = points.len().saturating_sub(1);
    for (i, pair) in points.windows(2).enumerate() {
        let thin = ((i as f32 + 0.5) / count as f32 * std::f32::consts::PI).sin();
        let color = [color[0], color[1], color[2], color[3] * if fade.0 { thin } else { 1.0 }];
        let width = width * if fade.1 { thin } else { 1.0 };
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
        bend: FLAT,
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
        assert!(crate::remap::carried_out(&json!({"name": "remapvalue", "input": "timeofday"})));
        assert!(!crate::remap::carried_out(&json!({"name": "remapvalue", "input": "nothing of the kind"})));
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
    fn the_chosen_colour_takes_the_place_of_the_middle() {
        let close = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.01);
        for c in [[0.2, 0.5, 0.9], [1.0, 0.0, 0.0], [0.3, 0.3, 0.3], [0.9, 0.1, 0.8]] {
            assert!(close(from_hsv(to_hsv(c)), c), "{c:?}");
        }
        let color = |min: &str, max: &str, chosen: [f32; 3], own: [f32; 3]| {
            recolored(own, middle_color(&json!({"initializer": [{"name": "colorrandom", "min": min, "max": max}]})).unwrap(), chosen)
        };
        // White, or one colour, simply becomes the other.
        assert!(close(color("255 255 255", "255 255 255", [0.2, 0.5, 0.9], [1.0; 3]), [0.2, 0.5, 0.9]));
        assert!(close(color("0 0 255", "0 0 255", [1.0, 0.5, 0.0], [0.0, 0.0, 1.0]), [1.0, 0.5, 0.0]));
        // Brown light loses its colour with white, and is no brighter than it was.
        let [r, g, b] = color("110 92 20", "170 110 40", [1.0; 3], [140.0 / 255.0, 101.0 / 255.0, 30.0 / 255.0]);
        assert!(r - b < 0.05 && g <= r && (r - 140.0 / 255.0).abs() < 0.01, "{r} {g} {b}");
        // Grey smoke with a dark grey is darker than both.
        let [r, _, b] = color("146 146 146", "114 114 114", [0.22, 0.21, 0.21], [0.5; 3]);
        assert!(r < 0.12 && b < 0.12, "{r} {b}");
        // From light blue to white, with pink: no blue is left.
        let [r, _, b] = color("102 204 255", "255 255 255", [0.95, 0.62, 0.72], [0.4, 0.8, 1.0]);
        assert!(r > 0.9 && b < 0.65, "{r} {b}");
        let [r, g, b] = color("102 204 255", "255 255 255", [0.8, 0.15, 0.33], [1.0; 3]);
        assert!(r > b && b > g, "{r} {g} {b}");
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
            let init = json!([{"name": "mapsequencearoundcontrolpoint", "axis": v["axis"], "count": 4}]);
            let mut s = one(json!([v]), init);
            s.def["emitter"][0] = json!({"name": "sphererandom", "distancemin": 32, "distancemax": 32});
            // The second of four on a circle stands to the right of the centre.
            s.position(1, 0.1)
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
            near(circle(0), [0.0, 10.0, 0.0])
                && near(circle(1), [10.0, 0.0, 0.0])
                && near(circle(6), [0.0, -10.0, 0.0])
                && near(circle(-1), circle(3))
        );
        let line = |more: Value, n: i64| {
            let mut i = json!({"name": "mapsequencebetweencontrolpoints", "count": 5});
            i.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            let def = json!({"maxcount": 1, "emitter": [{"rate": 1, "distancemax": 0}], "renderer": [{"name": "sprite"}], "operator": [],
                "initializer": [i], "controlpoint": [{}, {"flags": 2, "offset": "140 0 0"}]});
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
        let def = json!({"maxcount": 64, "emitter": [{"rate": 100, "distancemax": 0}], "renderer": [{"name": "rope", "subdivision": 0}],
            "initializer": [{"name": "lifetimerandom", "min": 0.2, "max": 0.2}, {"name": "mapsequencebetweencontrolpoints", "count": 10}],
            "operator": [{"name": "alphafade"}], "controlpoint": [{}, {"flags": 2, "offset": "512 512 0"}]});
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
        let def = json!({"maxcount": 50, "emitter": [{"rate": 10, "distancemax": 0}], "renderer": [{"name": "sprite"}], "controlpoint": [{"flags": 1}],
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

    /// A system of one particle a second that stands still unless `def` says otherwise.
    fn still(def: Value, object: Value) -> System {
        let mut whole = json!({"emitter": [{"rate": 1, "distancemax": 0}], "renderer": [{"name": "sprite"}],
            "initializer": [{"name": "lifetimerandom", "min": 10, "max": 10}, {"name": "sizerandom", "min": 40, "max": 40}]});
        for (key, value) in def.as_object().unwrap() {
            whole[key] = value.clone();
        }
        System::new(whole, &object, 3, true).unwrap()
    }

    #[test]
    fn an_emitter_sits_on_its_control_point_which_goes_by_its_place_in_the_list() {
        let points = json!([{"id": 5, "offset": "10 0 0"}, {"id": 0, "offset": "0 20 0"}]);
        let s = still(json!({"controlpoint": points.clone()}), json!({}));
        assert_eq!(s.position(0, 1.0), [10.0, 0.0, 0.0]);
        let emitter = json!([{"rate": 1, "distancemax": 0, "controlpoint": 1, "origin": "1 1 0"}]);
        let s =
            still(json!({"controlpoint": points.clone(), "emitter": emitter}), json!({"instanceoverride": {"controlpoint1": "0 30 0"}}));
        assert_eq!(s.position(0, 1.0), [1.0, 31.0, 0.0]);
        // The emitter follows the mouse through its point, not by its own flags.
        assert!(!follows_mouse(&json!({"emitter": [{"flags": 2}], "controlpoint": points})));
        assert!(follows_mouse(&json!({"emitter": [{}], "controlpoint": [{"flags": 1}]})));
        assert!(follows_mouse(&json!({"emitter": [{}], "controlpoint": [{"locktopointer": true}]})));
    }

    #[test]
    fn the_angle_of_a_control_point_turns_what_comes_out() {
        let fast = json!({"name": "velocityrandom", "min": "100 0 0", "max": "100 0 0"});
        let s = still(json!({"initializer": [fast]}), json!({"instanceoverride": {"controlpointangle0": "0 0 1.5707964"}}));
        let [x, y, _] = s.position(0, 1.0);
        assert!(x.abs() < 1e-3 && (y - 100.0).abs() < 1e-3, "{x} {y}");
    }

    #[test]
    fn an_exponent_bends_a_random_value() {
        let sizes = |e: f32| {
            let s = still(json!({"initializer": [{"name": "sizerandom", "min": 0, "max": 100, "exponent": e}]}), json!({}));
            (0..200).map(|n| s.first_size(n) * 4.0).sum::<f32>() / 200.0
        };
        assert!((sizes(1.0) - 50.0).abs() < 7.0 && sizes(3.0) < 35.0 && sizes(0.3) > 65.0);
    }

    #[test]
    fn the_size_of_the_scene_counts_again_in_sizechange() {
        let size = |step: Value| {
            let s = still(json!({"operator": [step]}), json!({"instanceoverride": {"size": 2.5}}));
            s.sprite(0, 1.0, 0.5).size[0]
        };
        assert!((size(json!({"name": "sizechange", "startvalue": 1, "endvalue": 1})) - 250.0).abs() < 1e-2);
        let off = json!({"name": "sizechange", "startvalue": 1, "endvalue": 1, "disabledinstanceoverrides": 1});
        assert!((size(off) - 100.0).abs() < 1e-2);
    }

    #[test]
    fn gravity_stops_speeding_up_at_its_limit() {
        let fall = |limit: Value, velocity: &str| {
            let mut movement = json!({"name": "movement", "gravity": "0 -100 0"});
            movement["gravityspeedlimit"] = limit;
            let s = still(
                json!({"operator": [movement], "initializer": [{"name": "velocityrandom", "min": velocity, "max": velocity}]}),
                json!({}),
            );
            s.position(0, 4.0)[1]
        };
        assert!((fall(Value::Null, "0 0 0") + 800.0).abs() < 1.0);
        // One second to reach the limit, then three at it.
        assert!((fall(json!(100), "0 0 0") + 350.0).abs() < 3.0, "{}", fall(json!(100), "0 0 0"));
        assert!((fall(json!(100), "0 -300 0") + 1200.0).abs() < 1.0);
    }

    #[test]
    fn a_line_between_points_may_bulge_and_thin_out() {
        let line = json!({"name": "mapsequencebetweencontrolpoints", "count": 3, "controlpointstart": 0, "controlpointend": 1,
            "flags": 12, "arcamount": 0.5, "sizereductionamount": 1});
        let s = still(json!({"controlpoint": [{}, {"offset": "200 0 0"}], "initializer": [line]}), json!({}));
        // Ends, middle.
        assert_eq!(s.position(0, 0.0), [0.0; 3]);
        assert_eq!(s.position(1, 0.0), [100.0, 100.0, 0.0]);
        assert!(s.sprite(0, 0.0, 0.0).size[0] < 1e-3 && s.sprite(1, 0.0, 0.0).size[0] > 1.0);
    }

    #[test]
    fn the_picture_of_a_rope_runs_as_often_as_asked() {
        let rope = |more: Value| {
            let mut renderer = json!({"name": "rope", "subdivision": 0});
            for (key, value) in more.as_object().unwrap() {
                renderer[key] = value.clone();
            }
            let s = still(
                json!({"maxcount": 5, "renderer": [renderer], "emitter": [{"instantaneous": 5, "rate": 0, "distancemax": 0}],
                    "initializer": [{"name": "lifetimerandom", "min": 10, "max": 10},
                        {"name": "mapsequencebetweencontrolpoints", "count": 5, "controlpointstart": 0, "controlpointend": 1}],
                    "controlpoint": [{}, {"offset": "400 0 0"}]}),
                json!({}),
            );
            let mut out = Vec::new();
            s.sprites(1.0, &mut out);
            let pieces = if more["subdivision"] == 3 { 16 } else { 4 };
            assert_eq!(out.len(), pieces);
            (out[0].v[0], out[pieces - 1].v[0] + out[pieces - 1].v[1])
        };
        // Four pieces of five particles: U = 5 / scale - 1.
        assert_eq!(rope(json!({})), (0.0, 1.0));
        assert_eq!(rope(json!({"uvscale": 2.0})), (1.0 - 4.0 / 1.5, 1.0));
        // Three pieces more between two particles, the picture the same.
        let (start, end) = rope(json!({"subdivision": 3}));
        assert!(start.abs() < 1e-5 && (end - 1.0).abs() < 1e-5);
    }

    #[test]
    fn a_trail_is_solid() {
        let s = still(
            json!({"renderer": [{"name": "ropetrail", "length": 0.5, "fadealpha": true}],
                "initializer": [{"name": "lifetimerandom", "min": 9, "max": 9}, {"name": "velocityrandom", "min": "100 0 0", "max": "100 0 0"}]}),
            json!({}),
        );
        let mut out = Vec::new();
        s.sprites(0.9, &mut out);
        assert!(!out.is_empty() && out.iter().all(|p| p.color[3] == 1.0));
    }

    #[test]
    fn particles_take_over_how_their_point_moves_and_stay_in_the_scene() {
        let def = json!({"flags": 1, "initializer": [{"name": "lifetimerandom", "min": 10, "max": 10},
            {"name": "inheritcontrolpointvelocity", "min": 1, "max": 1}]});
        let place = |x: f32| Place { at: [x, 0.0], angle: 0.0, scale: [1.0; 2], camera: [0.0, 0.0, 2000.0], origin: [x, 0.0, 0.0] };
        let s = still(def, json!({}));
        let mut out = Vec::new();
        for step in 0..=5 {
            let time = step as f32 * 0.1;
            s.set_place(Some(place(100.0 * time)), time, 0.5);
            s.sprites(time, &mut out);
        }
        // Born at the start, it has not moved; the second one is born moving.
        s.set_place(Some(place(110.0)), 1.1, 0.5);
        s.sprites(1.1, &mut out);
        assert_eq!(s.home(0).speeds.0, [0.0; 2]);
        // Left behind by its system.
        assert!((s.position(0, 1.1)[0] + 110.0).abs() < 1e-3, "{:?}", s.position(0, 1.1));
    }

    #[test]
    fn the_parents_particles_may_be_the_control_points_of_a_child() {
        let mut parent = still(
            json!({"maxcount": 3, "emitter": [{"instantaneous": 3, "rate": 0, "distancemax": 0}],
                "initializer": [{"name": "lifetimerandom", "min": 10, "max": 10},
                    {"name": "mapsequencebetweencontrolpoints", "count": 3, "controlpointstart": 0, "controlpointend": 1}],
                "controlpoint": [{}, {"offset": "200 0 0"}]}),
            json!({}),
        );
        let child = still(json!({"emitter": [{"rate": 1, "distancemax": 0, "controlpoint": 2}], "controlpoint": [{}, {}, {}]}), json!({}));
        parent.attach(child, Spawn::Static, [0.0; 3], 1.0);
        parent.link(&json!({"flags": 1, "controlpointstartindex": 1}));
        let mut out = Vec::new();
        parent.sprites(2.0, &mut out);
        // Point 2 is the second oldest particle of the parent, in the middle of the line.
        assert!(
            out.iter().any(|p| p.picture == 1 && (p.pos[0] - 100.0).abs() < 1e-3),
            "{:?}",
            out.iter().map(|p| p.pos).collect::<Vec<_>>()
        );
    }

    #[test]
    fn a_script_changes_size_opacity_and_pace() {
        let s = still(
            json!({"initializer": [{"name": "sizerandom", "min": 4, "max": 4}]}),
            json!({"instanceoverride": {"size": 0.5, "rate": 2}}),
        );
        let before = s.sprite(0, 1.0, 0.1);
        s.order(Order::Set(Setting::Size, [1.0; 3]), 0.0);
        s.order(Order::Set(Setting::Alpha, [0.5; 3]), 0.0);
        let after = s.sprite(0, 1.0, 0.1);
        assert_eq!((after.size[0], after.color[3]), (before.size[0] * 2.0, before.color[3] * 0.5));
        let pace = |t: f32| s.pace.get().at(t);
        assert_eq!(pace(3.0), 6.0);
        s.order(Order::Set(Setting::Rate, [0.5; 3]), 3.0);
        assert_eq!((pace(3.0), pace(5.0)), (6.0, 7.0));
    }

    #[test]
    fn a_script_sets_values_of_a_system() {
        let fast = json!({"name": "velocityrandom", "min": "100 0 0", "max": "100 0 0"});
        let s = still(json!({"initializer": [{"name": "lifetimerandom", "min": 4, "max": 4}, fast]}), json!({}));
        s.order(Order::Set(Setting::Lifetime, [2.0; 3]), 0.0);
        s.order(Order::Set(Setting::Color, [0.0, 1.0, 0.0]), 0.0);
        s.order(Order::Set(Setting::Point(0), [5.0, 7.0, 0.0]), 0.0);
        s.order(Order::Set(Setting::Angle(0), [0.0, 0.0, std::f32::consts::FRAC_PI_2]), 0.0);
        assert_eq!(s.lifetime(0), 8.0);
        assert_eq!(s.sprite(0, 1.0, 0.1).color, [0.0, 1.0, 0.0, 1.0]);
        let [x, y, _] = s.position(0, 1.0);
        assert!((x - 5.0).abs() < 1e-3 && (y - 107.0).abs() < 1e-3, "{x} {y}");
    }

    #[test]
    fn an_emitter_may_follow_the_sound() {
        let s = still(
            json!({"maxcount": 500, "emitter": [{"rate": 100, "distancemax": 0, "audioprocessingmode": 3, "audioprocessingbounds": "0 1",
                "audioprocessingfrequencyend": 15}]}),
            json!({}),
        );
        let mut out = Vec::new();
        for step in 0..=10 {
            s.sprites(step as f32 * 0.1, &mut out);
        }
        assert!(out.is_empty());
        s.set_audio(&[1.0; 128]);
        for step in 11..=20 {
            s.sprites(step as f32 * 0.1, &mut out);
        }
        assert!((90..=101).contains(&out.len()), "{}", out.len());
    }

    #[test]
    fn a_video_has_more_particles_than_a_live_scene() {
        let def =
            || json!({"maxcount": 100_000, "emitter": [{"rate": 9000}], "initializer": [{"name": "lifetimerandom", "min": 1, "max": 1}]});
        let alive = |live: bool| System::new(def(), &json!({}), 1, live).unwrap().alive(5.0).len();
        assert!((8900..9100).contains(&alive(false)) && (3900..4100).contains(&alive(true)), "{} {}", alive(false), alive(true));
    }
}
