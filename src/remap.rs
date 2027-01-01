// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! remap.rs: particle steps that read one value of a particle and turn it into another
//! (`remapvalue`, `remapinitialvalue`), and those that limit its way (distances, speeds, collisions).
//!
//! Wallpaper Engine leaves out settings that have their usual value, and does not say what that is. Those
//! marked "a guess" below come from the examples in its assets.

use crate::particles::{axis, dot, mix, noise, num, random, vec3, Held, Point};
use crate::swarm::Shell;
use serde_json::Value;

type Vec3 = [f32; 3];

/// A particle as the steps see it.
#[derive(Clone, Copy, Default)]
pub struct State {
    pub n: i64,
    /// Seconds of the system's time.
    pub time: f32,
    /// Part of its life that is over.
    pub done: f32,
    pub life: f32,
    pub pos: Vec3,
    pub velocity: Vec3,
    pub size: f32,
    pub alpha: f32,
    pub color: Vec3,
    pub angle: f32,
    /// How fast it turns, in radians a second.
    pub spin: f32,
    pub held: Held,
}

/// How much of a step counts at `done`: it may come in and go out over the life.
#[derive(Clone, Copy)]
pub struct Weight {
    start: (f32, f32),
    end: (f32, f32),
}

impl Weight {
    pub fn of(step: &Value) -> Self {
        let at = |k: &str, or: f32| num(&step[k], or);
        Self { start: (at("blendinstart", 0.0), at("blendinend", 0.0)), end: (at("blendoutstart", 1.0), at("blendoutend", 1.0)) }
    }

    pub fn at(&self, done: f32) -> f32 {
        let ramp =
            |(from, to): (f32, f32)| if to > from { ((done - from) / (to - from)).clamp(0.0, 1.0) } else { (done >= to) as u8 as f32 };
        ramp(self.start) * if self.end.0 >= 1.0 { 1.0 } else { 1.0 - ramp(self.end) }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Input {
    Done,
    Life,
    Size,
    Opacity,
    Rotation,
    Color,
    Speed,
    Velocity,
    Position,
    Time,
    Distance,
    Between,
    Control,
    Delta,
    Direction,
    /// The part of the day that is over.
    Day,
    /// How far it is from the scene's camera.
    Camera,
    /// Where the layer stands in the scene.
    Origin,
    Spin,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Output {
    Size,
    Opacity,
    Rotation,
    Color,
    Speed,
    Velocity,
    Position,
}

impl Output {
    /// It changes how the particle moves, not how it looks.
    pub fn moves(self) -> bool {
        matches!(self, Output::Speed | Output::Velocity | Output::Position)
    }
}

#[derive(Clone, Copy)]
enum Operation {
    Assign,
    Multiply,
    Add,
    Subtract,
}

#[derive(Clone, Copy)]
enum Function {
    None,
    Sine,
    Square,
    Saw,
    Triangle,
    Noise,
    Fbm,
}

pub struct Remap {
    input: Input,
    pub output: Output,
    operation: Operation,
    function: Function,
    scale: f32,
    from: (Vec3, Vec3),
    to: (Vec3, Vec3),
    /// Keep the input, and the result, inside its range.
    clamp: (bool, bool),
    points: [Point; 2],
    weight: Weight,
    seed: u64,
}

impl Remap {
    /// `None` for values that are not known here.
    pub fn of(step: &Value, def: &Value, object: &Value, seed: u64) -> Option<Self> {
        let word = |k: &str, or: &'static str| step[k].as_str().unwrap_or(or).to_owned();
        let input = match word("input", "lifetimefraction").as_str() {
            "lifetimefraction" => Input::Done,
            "maxlifetime" => Input::Life,
            "size" => Input::Size,
            "opacity" => Input::Opacity,
            "rotation" => Input::Rotation,
            "color" => Input::Color,
            "speed" => Input::Speed,
            "velocity" => Input::Velocity,
            "position" => Input::Position,
            "runtime" | "particlesystemtime" | "layertime" => Input::Time,
            "distancetocontrolpoint" => Input::Distance,
            "positionbetweentwocontrolpoints" => Input::Between,
            "controlpoint" => Input::Control,
            "deltatocontrolpoint" => Input::Delta,
            "directiontocontrolpoint" => Input::Direction,
            "timeofday" => Input::Day,
            "distancetocamera" => Input::Camera,
            "layerorigin" => Input::Origin,
            "angularspeed" => Input::Spin,
            _ => return None,
        };
        // That the size is meant when nothing is said is a guess.
        let output = match word("output", "size").as_str() {
            "size" => Output::Size,
            "opacity" => Output::Opacity,
            "rotation" => Output::Rotation,
            "color" => Output::Color,
            "speed" => Output::Speed,
            "velocity" => Output::Velocity,
            "position" => Output::Position,
            _ => return None,
        };
        // Looks are not known while a path is worked out.
        if output.moves() && matches!(input, Input::Size | Input::Opacity | Input::Rotation | Input::Color) {
            return None;
        }
        let operation = match word("operation", "multiply").as_str() {
            "remap" => Operation::Assign,
            "multiply" => Operation::Multiply,
            "add" => Operation::Add,
            "subtract" => Operation::Subtract,
            _ => return None,
        };
        let function = match word("transformfunction", "none").as_str() {
            "none" => Function::None,
            "sine" => Function::Sine,
            "square" => Function::Square,
            "saw" => Function::Saw,
            "triangle" => Function::Triangle,
            "simplexnoise" => Function::Noise,
            "fbmnoise" => Function::Fbm,
            _ => return None,
        };
        let point = |k: &str, or: f32| Point::of(def, num(&step[k], or) as i64, object);
        // A guess: thunderbolt says 0 for an input that must run on, others say nothing.
        let flags = step["flags"].as_i64().unwrap_or(1);
        Some(Self {
            input,
            output,
            operation,
            function,
            scale: num(&step["transforminputscale"], 1.0),
            from: (vec3(&step["inputrangemin"], 0.0), vec3(&step["inputrangemax"], 1.0)),
            to: (vec3(&step["outputrangemin"], 0.0), vec3(&step["outputrangemax"], 1.0)),
            clamp: (flags & 1 != 0, flags & 2 != 0),
            points: [point("inputcontrolpoint0", 0.0), point("inputcontrolpoint1", 1.0)],
            weight: Weight::of(step),
            seed: seed ^ step["id"].as_u64().unwrap_or(0).wrapping_mul(0x9E37),
        })
    }

    fn read(&self, s: &State) -> Option<Vec3> {
        let point = |i: usize| self.points[i].now(&s.held);
        let length = |v: Vec3| dot(v, v).sqrt();
        let to = |p: Vec3| -> Vec3 { std::array::from_fn(|i| p[i] - s.pos[i]) };
        Some(match self.input {
            Input::Done => [s.done; 3],
            Input::Life => [s.life; 3],
            // A remap sees half of what `sizerandom` says, which is the width on screen.
            Input::Size => [s.size / 2.0; 3],
            Input::Opacity => [s.alpha; 3],
            Input::Rotation => [s.angle; 3],
            Input::Color => s.color,
            Input::Speed => [length(s.velocity); 3],
            Input::Velocity => s.velocity,
            Input::Position => s.pos,
            Input::Time => [s.time; 3],
            Input::Day => [s.held.day; 3],
            Input::Camera => [s.held.camera_distance(s.pos); 3],
            Input::Origin => s.held.place.map_or([0.0; 3], |p| p.origin),
            Input::Spin => [s.spin; 3],
            Input::Distance => [length(to(point(0)?)); 3],
            Input::Between => {
                let (a, b) = (point(0)?, point(1)?);
                let line: Vec3 = std::array::from_fn(|i| b[i] - a[i]);
                let from: Vec3 = std::array::from_fn(|i| s.pos[i] - a[i]);
                [dot(from, line) / dot(line, line).max(1e-6); 3]
            }
            Input::Control => point(0)?,
            Input::Delta => to(point(0)?),
            Input::Direction => {
                let d = to(point(0)?);
                let far = length(d).max(1e-6);
                d.map(|x| x / far)
            }
        })
    }

    fn shape(&self, x: f32, i: usize, n: i64) -> f32 {
        let x = x * self.scale;
        let turn = x.rem_euclid(1.0);
        // Each particle, and each part of a vector, has noise of its own.
        let place = |many: f64| [x as f64 * many, i as f64 * 31.7 + 0.5, random(self.seed, n, 8000) as f64 * 1000.0];
        match self.function {
            Function::None => x,
            Function::Sine => 0.5 + 0.5 * x.sin(),
            Function::Square => (turn < 0.5) as u8 as f32,
            Function::Saw => turn,
            Function::Triangle => 1.0 - (turn * 2.0 - 1.0).abs(),
            Function::Noise => (0.5 + 0.7 * noise(place(1.0)) as f32).clamp(0.0, 1.0),
            Function::Fbm => {
                let sum = noise(place(1.0)) + noise(place(2.0)) / 2.0 + noise(place(4.0)) / 4.0;
                (0.5 + 0.7 * sum as f32 / 1.3).clamp(0.0, 1.0)
            }
        }
    }

    /// What `old`, the present value of the output, becomes.
    fn turn(&self, old: Vec3, s: &State) -> Vec3 {
        let Some(read) = self.read(s) else { return old };
        let weight = self.weight.at(s.done);
        std::array::from_fn(|i| {
            let (lo, hi) = (self.from.0[i], self.from.1[i]);
            let mut x = if hi == lo { 0.0 } else { (read[i] - lo) / (hi - lo) };
            if self.clamp.0 {
                x = x.clamp(0.0, 1.0);
            }
            let mut y = self.shape(x, i, s.n);
            if self.clamp.1 {
                y = y.clamp(0.0, 1.0);
            }
            let value = mix(self.to.0[i], self.to.1[i], y);
            let new = match self.operation {
                Operation::Assign => value,
                Operation::Multiply => old[i] * value,
                Operation::Add => old[i] + value,
                Operation::Subtract => old[i] - value,
            };
            mix(old[i], new, weight)
        })
    }

    pub fn apply(&self, s: &mut State) {
        match self.output {
            Output::Size => s.size = 2.0 * self.turn([s.size / 2.0; 3], s)[0].max(0.0),
            Output::Opacity => s.alpha = self.turn([s.alpha; 3], s)[0],
            Output::Rotation => s.angle = self.turn([s.angle; 3], s)[2],
            Output::Color => s.color = self.turn(s.color, s).map(|c| c.max(0.0)),
            Output::Velocity => s.velocity = self.turn(s.velocity, s),
            Output::Position => s.pos = self.turn(s.pos, s),
            Output::Speed => {
                let speed = dot(s.velocity, s.velocity).sqrt();
                if speed > 1e-6 {
                    let new = self.turn([speed; 3], s)[0];
                    s.velocity = s.velocity.map(|v| v / speed * new);
                }
            }
        }
        s.velocity = s.velocity.map(|v| v.clamp(-1e5, 1e5));
    }
}

#[derive(Clone, Copy)]
pub enum Hit {
    Bounce(f32),
    Slide,
    Stop,
    Delete,
}

pub enum Solid {
    /// All that lies against `normal` from `at`; a rectangle of `width` when that is given.
    Plane {
        point: Point,
        offset: Vec3,
        normal: Vec3,
        width: Option<f32>,
    },
    Sphere {
        point: Point,
        offset: Vec3,
        radius: f32,
    },
    /// The edges of the scene.
    Bounds,
    /// The triangles of 3D models.
    Shell,
}

/// Bit of a collision step's `flags`: the particle is kept off by its radius, not by its middle.
const BY_RADIUS: i64 = 4;

/// A step that has a say in the way of a particle.
pub enum Rule {
    Remap(Remap),
    /// Slower near a point (`reducemovementnearcontrolpoint`).
    Near {
        point: Point,
        distance: (f32, f32),
        reduction: (f32, f32),
    },
    Cap {
        most: f32,
        weight: Weight,
    },
    /// As far from a point as asked; `strength` 0 at once.
    Keep {
        point: Point,
        distance: f32,
        strength: f32,
    },
    Between(Point, Point),
    /// Around a point without coming nearer or leaving (`vortex_v2` that keeps the distance).
    Orbit(Point),
    /// The last says whether the particle's radius counts.
    Solid(Solid, Hit, bool),
}

const RULES: [&str; 12] = [
    "vortex_v2",
    "reducemovementnearcontrolpoint",
    "capvelocity",
    "maintaindistancetocontrolpoint",
    "maintaindistancebetweencontrolpoints",
    "collisionplane",
    "collisionquad",
    "collisionsphere",
    "collisionbounds",
    "collisionmodel",
    "collisionmodelstatic",
    "remapvalue",
];

impl Rule {
    pub fn all(def: &Value, object: &Value, seed: u64, live: bool) -> Vec<Self> {
        let steps = def["operator"].as_array().into_iter().flatten();
        steps.filter_map(|s| Self::of(s, def, object, seed)).filter(|r| live || !r.by_mouse()).collect()
    }

    fn of(step: &Value, def: &Value, object: &Value, seed: u64) -> Option<Self> {
        let name = step["name"].as_str().filter(|n| RULES.contains(n))?;
        let at = |k: &str, or: f32| num(&step[k], or);
        let point = |k: &str, or: f32| Point::of(def, at(k, or) as i64, object);
        let normal = || if step["normal"].is_null() { [0.0, 1.0, 0.0] } else { axis(&step["normal"]) };
        let offset = || vec3(&step["origin"], 0.0);
        let solid = match name {
            "vortex_v2" => {
                let mut centre = point("controlpoint", 0.0);
                let offset = vec3(&step["offset"], 0.0);
                centre.at = std::array::from_fn(|i| centre.at[i] + offset[i]);
                return (step["flags"].as_i64().unwrap_or(0) & 2 != 0).then_some(Rule::Orbit(centre));
            }
            "remapvalue" => return Remap::of(step, def, object, seed).filter(|r| r.output.moves()).map(Rule::Remap),
            "reducemovementnearcontrolpoint" => {
                return Some(Rule::Near {
                    point: point("controlpoint", 0.0),
                    // The distances are a guess.
                    distance: (at("distanceinner", 0.0), at("distanceouter", 100.0)),
                    reduction: (at("reductioninner", 10.0), at("reductionouter", 0.0)),
                });
            }
            "capvelocity" => return Some(Rule::Cap { most: at("maxspeed", 100.0), weight: Weight::of(step) }),
            "maintaindistancetocontrolpoint" => {
                // 200 is a guess: the magic orb of Wallpaper Engine puts its particles out there.
                return Some(Rule::Keep {
                    point: point("controlpoint", 0.0),
                    distance: at("distance", 200.0),
                    strength: at("variablestrength", 0.0),
                });
            }
            "maintaindistancebetweencontrolpoints" => {
                return Some(Rule::Between(point("controlpointstart", 0.0), point("controlpointend", 1.0)));
            }
            "collisionplane" => {
                let (normal, distance) = (normal(), at("distance", 0.0));
                Solid::Plane { point: point("controlpoint", 0.0), offset: normal.map(|n| n * distance), normal, width: None }
            }
            "collisionquad" => {
                let width = num(&step["size"], 100.0);
                Solid::Plane { point: point("controlpoint", 0.0), offset: offset(), normal: normal(), width: Some(width) }
            }
            // The radius is a guess.
            "collisionsphere" => Solid::Sphere { point: point("controlpoint", 0.0), offset: offset(), radius: at("radius", 50.0) },
            "collisionmodel" | "collisionmodelstatic" => Solid::Shell,
            _ => Solid::Bounds,
        };
        let hit = match step["collisionbehavior"].as_str().unwrap_or("bounce") {
            "bounce" => Hit::Bounce(at("bouncefactor", 1.0)),
            "slide" => Hit::Slide,
            "stop" => Hit::Stop,
            "delete" => Hit::Delete,
            _ => return None,
        };
        // Which flag "Use particle radius" is, is from Wallpaper Engine's frames; models are met with the middle.
        Some(Rule::Solid(solid, hit, step["flags"].as_i64().unwrap_or(0) & BY_RADIUS != 0))
    }

    fn by_mouse(&self) -> bool {
        match self {
            Rule::Near { point, .. } | Rule::Keep { point, .. } | Rule::Orbit(point) => point.mouse,
            Rule::Between(a, b) => a.mouse || b.mouse,
            Rule::Solid(Solid::Plane { point, .. } | Solid::Sphere { point, .. }, ..) => point.mouse,
            _ => false,
        }
    }

    /// Before a move of `step` seconds.
    pub fn steer(&self, s: &mut State, step: f32) {
        match self {
            Rule::Remap(r) => r.apply(s),
            Rule::Near { point, distance, reduction } => {
                let Some(p) = point.now(&s.held) else { return };
                let d: Vec3 = std::array::from_fn(|i| p[i] - s.pos[i]);
                let far = dot(d, d).sqrt();
                let part = ((far - distance.0) / (distance.1 - distance.0).max(1e-3)).clamp(0.0, 1.0);
                let keep = (-mix(reduction.0, reduction.1, part) * step).exp();
                s.velocity = s.velocity.map(|v| v * keep);
            }
            Rule::Cap { most, weight } => {
                let speed = dot(s.velocity, s.velocity).sqrt();
                if speed > *most {
                    let to = mix(speed, *most, weight.at(s.done)) / speed;
                    s.velocity = s.velocity.map(|v| v * to);
                }
            }
            _ => {}
        }
    }

    /// After the move from `before`. `bounds`: left, bottom, right and top of the scene; `shell`: models in the way.
    pub fn hold(&self, s: &mut State, before: Vec3, step: f32, bounds: Option<[f32; 4]>, shell: &Shell) {
        match self {
            Rule::Keep { point, distance, strength } => {
                let Some(p) = point.now(&s.held) else { return };
                let out: Vec3 = std::array::from_fn(|i| s.pos[i] - p[i]);
                let far = dot(out, out).sqrt();
                if far < 1e-3 {
                    return;
                }
                let out = out.map(|x| x / far);
                let part = if *strength > 0.0 { 1.0 - (-strength * step).exp() } else { 1.0 };
                s.pos = std::array::from_fn(|i| s.pos[i] + out[i] * (distance - far) * part);
                if *strength <= 0.0 {
                    let along = dot(s.velocity, out);
                    s.velocity = std::array::from_fn(|i| s.velocity[i] - out[i] * along);
                }
            }
            Rule::Orbit(point) => {
                let Some(p) = point.now(&s.held) else { return };
                let from = [before[0] - p[0], before[1] - p[1]];
                let far = from[0].hypot(from[1]);
                if far < 1e-3 {
                    return;
                }
                // The part of the speed along the circle goes round it, however fast it is.
                let out = [from[0] / far, from[1] / far];
                let away = s.velocity[0] * out[0] + s.velocity[1] * out[1];
                let around = s.velocity[1] * out[0] - s.velocity[0] * out[1];
                let (sin, cos) = (around * step / far).sin_cos();
                let out = [out[0] * cos - out[1] * sin, out[0] * sin + out[1] * cos];
                let far = (far + away * step).max(1e-3);
                (s.pos[0], s.pos[1]) = (p[0] + out[0] * far, p[1] + out[1] * far);
                (s.velocity[0], s.velocity[1]) = (out[0] * away - out[1] * around, out[1] * away + out[0] * around);
            }
            Rule::Between(a, b) => {
                let (Some(a), Some(b)) = (a.now(&s.held), b.now(&s.held)) else { return };
                let line: Vec3 = std::array::from_fn(|i| b[i] - a[i]);
                let length = dot(line, line).sqrt();
                if length < 1e-3 {
                    return;
                }
                let line = line.map(|x| x / length);
                let along = dot(std::array::from_fn(|i| s.pos[i] - a[i]), line);
                let back = along.clamp(0.0, length) - along;
                if back != 0.0 {
                    s.pos = std::array::from_fn(|i| s.pos[i] + line[i] * back);
                    let speed = dot(s.velocity, line);
                    if speed * back < 0.0 {
                        s.velocity = std::array::from_fn(|i| s.velocity[i] - line[i] * speed);
                    }
                }
            }
            Rule::Solid(Solid::Plane { point, offset, normal, width }, hit, by_radius) => {
                let Some(p) = point.now(&s.held) else { return };
                let from = |pos: Vec3| -> Vec3 { std::array::from_fn(|i| pos[i] - p[i] - offset[i]) };
                let radius = if *by_radius { s.size / 4.0 } else { 0.0 };
                let deep = radius - dot(from(s.pos), *normal);
                if deep <= 0.0 {
                    return;
                }
                if let Some(width) = width {
                    // Only from its front, and only where it is.
                    let side = from(s.pos)[0] * normal[1] - from(s.pos)[1] * normal[0];
                    if dot(from(before), *normal) < -1e-2 || side.abs() > width / 2.0 {
                        return;
                    }
                }
                hit.on(s, *normal, deep);
            }
            Rule::Solid(Solid::Sphere { point, offset, radius }, hit, by_radius) => {
                let Some(p) = point.now(&s.held) else { return };
                let out: Vec3 = std::array::from_fn(|i| s.pos[i] - p[i] - offset[i]);
                let far = dot(out, out).sqrt();
                let radius = radius + if *by_radius { s.size / 4.0 } else { 0.0 };
                if far < radius && far > 1e-3 {
                    hit.on(s, out.map(|x| x / far), radius - far);
                }
            }
            Rule::Solid(Solid::Shell, hit, _) => {
                if let Some((at, normal)) = shell.met(before, s.pos) {
                    // A little in front, so that the next move meets it again.
                    let deep = dot(std::array::from_fn(|i| at[i] - s.pos[i]), normal) + shell.gap;
                    hit.on(s, normal, deep);
                }
            }
            Rule::Solid(Solid::Bounds, hit, by_radius) => {
                let Some([left, bottom, right, top]) = bounds else { return };
                let r = if *by_radius { s.size / 4.0 } else { 0.0 };
                for (normal, deep) in [
                    ([1.0, 0.0, 0.0], left - s.pos[0]),
                    ([-1.0, 0.0, 0.0], s.pos[0] - right),
                    ([0.0, 1.0, 0.0], bottom - s.pos[1]),
                    ([0.0, -1.0, 0.0], s.pos[1] - top),
                ] {
                    if deep + r > 0.0 {
                        hit.on(s, normal, deep + r);
                    }
                }
            }
            _ => {}
        }
    }
}

impl Hit {
    /// `s` is `deep` inside something whose surface looks along `normal`.
    fn on(self, s: &mut State, normal: Vec3, deep: f32) {
        s.pos = std::array::from_fn(|i| s.pos[i] + normal[i] * deep);
        let into = dot(s.velocity, normal).min(0.0);
        match self {
            Hit::Bounce(factor) => s.velocity = std::array::from_fn(|i| s.velocity[i] - normal[i] * into * (1.0 + factor)),
            Hit::Slide => s.velocity = std::array::from_fn(|i| s.velocity[i] - normal[i] * into),
            Hit::Stop => s.velocity = [0.0; 3],
            // Such a particle is not drawn any more.
            Hit::Delete => s.pos = [f32::NAN; 3],
        }
    }
}

/// What a particle of a child system takes from the particle it belongs to.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Inherit {
    /// Colour, opacity; whether they multiply its own.
    Look(bool, bool, bool),
    Size(bool),
    Rotation(bool),
}

impl Inherit {
    pub fn of(step: &Value) -> Option<Self> {
        // The value is known, the name of the setting is not.
        let words = || step.as_object().into_iter().flatten().filter(|(k, _)| *k != "name").filter_map(|(_, v)| v.as_str());
        let word = words().find(|w| w.starts_with("set") || w.starts_with("add") || w.starts_with("multiply")).unwrap_or("setcolor");
        Some(match word {
            "setcolor" => Inherit::Look(true, false, false),
            "multiplycolor" => Inherit::Look(true, false, true),
            "setopacity" => Inherit::Look(false, true, false),
            "multiplyopacity" => Inherit::Look(false, true, true),
            "setcoloropacity" => Inherit::Look(true, true, false),
            "multiplycoloropacity" => Inherit::Look(true, true, true),
            "setsize" => Inherit::Size(false),
            "multiplysize" => Inherit::Size(true),
            "setrotation" => Inherit::Rotation(false),
            "addrotation" => Inherit::Rotation(true),
            _ => return None,
        })
    }
}

/// Whether a step of a kind that is known is also carried out with these settings.
pub fn carried_out(step: &Value) -> bool {
    let none = Value::Null;
    match step["name"].as_str().unwrap_or("") {
        "remapvalue" => Remap::of(step, &none, &none, 0).is_some(),
        // Its own velocity and place are settled before the first move.
        "remapinitialvalue" => Remap::of(step, &none, &none, 0).is_some_and(|r| r.output != Output::Position),
        "inheritvaluefromevent" | "inheritinitialvaluefromevent" => Inherit::of(step).is_some(),
        name if name.starts_with("collision") => Rule::of(step, &none, &none, 0).is_some(),
        _ => true,
    }
}

/// Whether a step was left out before `PUPPETS_VERSION` of the videos.
pub fn is_new(name: &str) -> bool {
    const OTHERS: [&str; 6] = [
        "hsvcolorrandom",
        "colorlist",
        "positionoffsetrandom",
        "remapinitialvalue",
        "inheritinitialvaluefromevent",
        "inheritvaluefromevent",
    ];
    RULES.contains(&name) || OTHERS.contains(&name)
}
