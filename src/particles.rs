// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! particles.rs — sprite particles as a pure function of time.
//!
//! Particle number `n` is born at `n / rate`; everything about it follows from
//! `n` and its age, so any moment can be drawn without simulating the past.

use serde_json::Value;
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
    Streak { factor: f32, longest: f32 },
    /// A ribbon along the path a particle took during the last `seconds`.
    Tail { seconds: f32 },
    /// A ribbon through all particles, oldest to newest.
    Rope,
}

const SEGMENTS: u32 = 16;

pub struct System {
    def: Value,
    shape: Shape,
    /// Picture height divided by width.
    pub aspect: f32,
    /// Systems that follow each particle of this one.
    children: Vec<System>,
    seed: u64,
    rate: f32,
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
}

/// Numbers from a JSON number, "x y z" string or {"value": ...} wrapper.
fn list(v: &Value) -> Vec<f32> {
    match v {
        Value::Number(n) => vec![n.as_f64().unwrap_or(0.0) as f32],
        Value::String(s) => s.split_whitespace().filter_map(|x| x.parse().ok()).collect(),
        Value::Object(o) => o.get("value").map(list).unwrap_or_default(),
        _ => Vec::new(),
    }
}

fn num(v: &Value, or: f32) -> f32 {
    list(v).first().copied().unwrap_or(or)
}

fn vec3(v: &Value, or: f32) -> [f32; 3] {
    let l = list(v);
    std::array::from_fn(|i| l.get(i).or_else(|| if l.len() == 1 { l.first() } else { None }).copied().unwrap_or(or))
}

fn named<'a>(def: &'a Value, group: &str, name: &str) -> Option<&'a Value> {
    def[group].as_array()?.iter().find(|x| x["name"] == name)
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

impl System {
    /// Draw `child` around every particle of this system.
    pub fn follow(&mut self, child: System) {
        self.children.push(child);
    }

    /// `None` for renderers that are not known.
    pub fn new(def: Value, object: &Value, seed: u64) -> Option<Self> {
        let r = &def["renderer"][0];
        let shape = match r["name"].as_str().unwrap_or("sprite") {
            "sprite" => Shape::Sprite,
            "spritetrail" => Shape::Streak { factor: num(&r["length"], 0.05), longest: num(&r["maxlength"], 10.0) },
            "ropetrail" => Shape::Tail { seconds: num(&r["length"], 0.5) },
            "rope" => Shape::Rope,
            _ => return None,
        };
        let o = &object["instanceoverride"];
        let life = named(&def, "initializer", "lifetimerandom")
            .map_or((1.0, 1.0), |l| (num(&l["min"], 0.0), num(&l["max"], 1.0)));
        let life_scale = num(&o["lifetime"], 1.0);
        let count = num(&o["count"], 1.0);
        // The scene's `count` scales how many are born a second.
        let mut rate = num(&def["emitter"][0]["rate"], 5.0) * count;
        let longest = (life.0.max(life.1) * life_scale).max(0.01);
        // Never more alive at once than the system allows.
        let most = num(&def["maxcount"], 100.0).clamp(1.0, 4000.0);
        rate = rate.min(most / longest);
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
            def,
        })
    }

    /// A repeatable random number in 0..1 for property `k` of particle `n`.
    fn random(&self, n: i64, k: u64) -> f32 {
        let mut x = self.seed ^ (n as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ k.wrapping_mul(0xD1B5_4A32_D192_ED03);
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Particles alive at `time` as (number, age, lifetime), oldest first.
    fn alive(&self, time: f32) -> Vec<(i64, f32, f32)> {
        if self.rate <= 0.0 {
            return Vec::new();
        }
        let longest = self.life.0.max(self.life.1) * self.life_scale;
        let first = ((time - longest) * self.rate).floor() as i64;
        let last = (time * self.rate).floor() as i64;
        (first..=last)
            .filter_map(|n| {
                let life = mix(self.life.0, self.life.1, self.random(n, 0)) * self.life_scale;
                let age = time - n as f32 / self.rate;
                (age >= 0.0 && age < life).then_some((n, age, life))
            })
            .collect()
    }

    pub fn sprites(&self, time: f32, out: &mut Vec<Sprite>) {
        out.clear();
        let time = time * self.time_scale;
        let alive = self.alive(time);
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
        for (i, child) in self.children.iter().enumerate() {
            for &(n, age, _) in &alive {
                let at = self.position(n, age);
                // The child is born together with its parent.
                for &(m, child_age, child_life) in child.alive(age).iter().filter(|c| c.0 >= 0) {
                    let mut p = child.sprite(m, child_age, child_age / child_life);
                    p.pos = [p.pos[0] + at[0], p.pos[1] + at[1]];
                    p.picture = i + 1;
                    near.push(p.halved());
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
        if emitter["name"] == "boxrandom" {
            // Without a distance the emitter spreads 256 units each way.
            let (lo, hi) = (vec3(&emitter["distancemin"], 0.0), vec3(&emitter["distancemax"], 256.0));
            for (i, p) in pos.iter_mut().enumerate() {
                let sign = if r(10 + i as u64) < 0.5 { -1.0 } else { 1.0 };
                *p += sign * mix(lo[i], hi[i], r(13 + i as u64));
            }
        } else {
            let mask = vec3(&emitter["directions"], 1.0);
            let angle = r(10) * TAU;
            let far = mix(num(&emitter["distancemin"], 0.0), num(&emitter["distancemax"], 256.0), r(11).sqrt());
            pos[0] += angle.cos() * far * mask[0];
            pos[1] += angle.sin() * far * mask[1];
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
        let (cos, sin) = ((r(10) * TAU).cos(), (r(10) * TAU).sin());
        velocity[0] += cos * outward;
        velocity[1] += sin * outward;
        let (gravity, drag) = op("movement").map_or(([0.0; 3], 0.0), |m| (vec3(&m["gravity"], 0.0), num(&m["drag"], 0.0)));
        // Time travelled, shortened by drag.
        let travelled = if drag > 0.001 { (1.0 - (-drag * age).exp()) / drag } else { age };
        for i in 0..2 {
            pos[i] += (velocity[i] * travelled + 0.5 * gravity[i] * age * age) * self.speed_scale;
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
        let mut color = init("colorrandom").map_or([1.0; 3], |c| {
            let (lo, hi) = (vec3(&c["min"], 255.0), vec3(&c["max"], 255.0));
            let t = r(3);
            std::array::from_fn(|i| mix(lo[i], hi[i], t) / 255.0)
        });
        // The scene's colour override tints the system's own colours.
        if let Some(tint) = self.color {
            color = std::array::from_fn(|i| color[i] * tint[i]);
        }
        if let Some((one, two)) = self.blend {
            let t = color[0];
            color = std::array::from_fn(|i| mix(one[i], two[i], t));
            alpha *= 0.5;
        }
        // Every rotation initializer adds its own turn; z is the turn on screen.
        let mut angle = 0.0;
        for (i, rot) in self.def["initializer"].as_array().into_iter().flatten().filter(|x| x["name"] == "rotationrandom").enumerate() {
            let z = |v: &Value, or: f32| list(v).last().copied().unwrap_or(or);
            angle += mix(z(&rot["min"], 0.0), z(&rot["max"], TAU), r(4 + 100 * i as u64));
        }
        if let Some(a) = init("angularvelocityrandom") {
            let lo = list(&a["min"]).last().copied().unwrap_or(-5.0);
            let hi = list(&a["max"]).last().copied().unwrap_or(5.0);
            angle += mix(lo, hi, r(5)) * age;
        }
        let frames = self.frames.max(1);
        let frame = if self.random_frame {
            (r(6) * frames as f32) as usize
        } else {
            ((done * self.sequence).fract() * frames as f32) as usize
        };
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
        System::new(def, &json!({}), 1).unwrap().sprites(2.0, &mut out);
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
        let system = System::new(def, &json!({}), 7).unwrap();
        let (mut a, mut b) = (Vec::new(), Vec::new());
        system.sprites(5.0, &mut a);
        system.sprites(5.0, &mut b);
        assert!(!a.is_empty() && a.len() <= 11);
        assert_eq!(a.iter().map(|s| s.pos).collect::<Vec<_>>(), b.iter().map(|s| s.pos).collect::<Vec<_>>());
    }
}
