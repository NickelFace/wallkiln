//! The lamps of a scene and what they do in 3D: kinds of lamps, shadows, light seen in the air,
//! and corners that get less of the light that is everywhere.

use crate::model::{self, Mat};
use crate::we::{numbers, plain, vec3};
use serde_json::Value;

type Vec3 = [f32; 3];

/// So many lamps can shine on one thing.
pub const MOST: usize = 64;
/// So many lamps can throw a picture.
pub const COOKIES: usize = 4;
/// The shadow picture is a square of `ROW` by `ROW` tiles.
pub const ROW: usize = 4;
pub const TILE: u32 = 1024;
const TILES: usize = ROW * ROW;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Point,
    Spot,
    Tube,
    Sun,
}

/// Light seen in the air (`castvolumetrics`).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Air {
    pub density: f32,
    pub bright: f32,
    pub exponent: f32,
    /// How far it is seen from the viewer, for a sun.
    pub distance: f32,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Lamp {
    pub kind: Kind,
    /// Of the first generation (`point`): it shines only on what has shaders of that time, and those see no other lamps.
    pub old: bool,
    pub at: Vec3,
    /// Which way a spotlight or a sun shines; the other end of a tube.
    pub way: Vec3,
    /// Colour times intensity.
    pub color: Vec3,
    pub radius: f32,
    pub exponent: f32,
    /// Half angles of a spotlight in degrees: fully lit inside the first, dark outside the second.
    cone: [f32; 2],
    shadow: bool,
    /// How large the lamp itself is: larger ones have softer shadows.
    size: f32,
    /// How much of the scene each shadow picture of a sun covers.
    covers: [f32; 3],
    pub air: Option<Air>,
    /// Its own way up: pictures it throws turn with it.
    up: Vec3,
    /// The texture a spotlight throws (`usecookie`).
    pub cookie: Option<String>,
}

impl Lamp {
    /// What kind of lamp an object is, and whether one of the first generation.
    pub fn kind_of(o: &Value) -> (Kind, bool) {
        match plain(&o["light"]).as_str() {
            Some("lspot") => (Kind::Spot, false),
            Some("ltube") => (Kind::Tube, false),
            Some("ldirectional") => (Kind::Sun, false),
            Some("lpoint") => (Kind::Point, false),
            _ => (Kind::Point, true),
        }
    }

    /// The lamp of an object that stands where `m` says. What is not said is a guess.
    pub fn of(o: &Value, m: &Mat) -> Self {
        let number = |k: &str, or: f32| numbers(&o[k]).first().copied().filter(|n| n.is_finite()).unwrap_or(or);
        let yes = |k: &str| plain(&o[k]).as_bool() == Some(true);
        let (kind, old) = Self::kind_of(o);
        let put = |p: Vec3| -> Vec3 { std::array::from_fn(|r| m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]) };
        let bright = number("intensity", 1.0);
        let outer = number("outercone", 45.0).clamp(0.1, 89.0);
        Self {
            kind,
            old,
            at: [m[12], m[13], m[14]],
            // Unturned they shine to the right.
            way: if kind == Kind::Tube { put(vec3(&o["controlpoint"], [0.0; 3])) } else { unit([m[0], m[1], m[2]]) },
            color: vec3(&o["color"], [1.0; 3]).map(|c| c * bright),
            radius: number("radius", 1.0).max(1e-3),
            exponent: number("exponent", 2.0).max(0.0),
            cone: [number("innercone", 30.0).clamp(0.0, outer - 0.01), outer],
            // Tubes cast none in Wallpaper Engine.
            shadow: yes("castshadow") && kind != Kind::Tube && !old,
            size: number("lightsourcesize", 0.0).max(0.0),
            covers: [0, 1, 2]
                .map(|i| number(["cascadedistance0", "cascadedistance1", "cascadedistance2"][i], [10.0, 50.0, 200.0][i]).max(0.0)),
            air: (yes("castvolumetrics") && kind != Kind::Tube).then(|| Air {
                density: number("density", 1.0).max(0.0),
                bright: number("volumetricsscattering", 1.0).max(0.0),
                exponent: number("volumetricsexponent", 1.0).max(0.0),
                distance: number("distance", 100.0).max(0.0),
            }),
            up: unit([m[4], m[5], m[6]]),
            cookie: (yes("usecookie") && kind == Kind::Spot)
                .then(|| plain(&o["cookie"]).as_str().filter(|c| !c.is_empty()).unwrap_or("cookie/flashlight1").to_owned()),
        }
    }

    /// The light on something at `p` that looks along z, on both its sides and without shadows.
    pub fn on_flat(&self, p: Vec3) -> Vec3 {
        if self.old {
            return [0.0; 3];
        }
        let less = |a: Vec3, b: Vec3| -> Vec3 { std::array::from_fn(|i| a[i] - b[i]) };
        let dot = |a: Vec3, b: Vec3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        if self.kind == Kind::Sun {
            return self.color.map(|c| c * self.way[2].abs() / std::f32::consts::PI);
        }
        let mut to = less(self.at, p);
        if self.kind == Kind::Tube {
            let long = less(self.way, self.at);
            let part = (-dot(to, long) / dot(long, long).max(1e-6)).clamp(0.0, 1.0);
            to = std::array::from_fn(|i| to[i] + long[i] * part);
        }
        let far = dot(to, to).sqrt().max(1e-4);
        let cone = if self.kind == Kind::Spot {
            let [inner, outer] = self.cone.map(|a| a.to_radians().cos());
            let t = ((-dot(to, self.way) / far - outer) / (inner - outer).max(1e-6)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        } else {
            1.0
        };
        let near = (1.0 - far / self.radius).clamp(0.0, 1.0);
        let all = if near > 0.0 { near.powf(self.exponent) } else { 0.0 } * cone * (to[2] / far).abs() / std::f32::consts::PI;
        self.color.map(|c| c * all)
    }

    /// Where the picture it throws lies: its outer cone just fits into it.
    pub fn throws(&self) -> Mat {
        let view = model::look_at(self.at, std::array::from_fn(|i| self.at[i] + self.way[i]), self.up).0;
        model::mul(&model::perspective(self.cone[1] * 2.0, 1.0, self.radius * 0.002, self.radius), &view)
    }

    /// As four groups of four numbers for the shaders; `tile` is its first shadow.
    pub fn numbers(&self, tile: Option<usize>) -> [[f32; 4]; 4] {
        let ([x, y, z], [r, g, b], [dx, dy, dz]) = (self.at, self.color, self.way);
        let [inner, outer] = self.cone.map(|a| a.to_radians().cos());
        [
            [x, y, z, self.kind as u8 as f32],
            // Shaders pass over those that reach nowhere.
            [r, g, b, if self.old { 0.0 } else { self.radius }],
            [dx, dy, dz, self.exponent],
            [inner, outer, tile.map_or(-1.0, |t| t as f32), self.size],
        ]
    }
}

/// The first four lamps as older effects take their colours: three in front, the fourth spread over
/// the ends. How a radius goes into them is a guess: there the light only fades with distance.
pub fn for_older(lamps: &[&Lamp]) -> [[f32; 4]; 3] {
    let color = |i: usize| lamps.get(i).map_or([0.0; 3], |l| l.color.map(|c| c * l.radius * l.radius));
    [0, 1, 2].map(|i| {
        let [r, g, b] = color(i);
        [r, g, b, color(3)[i]]
    })
}

/// The lamps as Wallpaper Engine's third generation of shaders takes them: an array for each kind.
pub const KINDS: [(Kind, &str, &str); 4] = [
    (Kind::Point, "LIGHTS_POINT", "LPoint"),
    (Kind::Spot, "LIGHTS_SPOT", "LSpot"),
    (Kind::Tube, "LIGHTS_TUBE", "LTube"),
    (Kind::Sun, "LIGHTS_DIRECTIONAL", "LDirectional"),
];

/// What goes into these arrays for one lamp, or for a place without one.
pub fn by_kind(kind: Kind, lamp: Option<&Lamp>) -> Vec<(&'static str, [f32; 4])> {
    let Some(l) = lamp else {
        // Far away and dark.
        return [
            ("Color", [0.0, 0.0, 0.0, 1.0]),
            ("Origin", [0.0, 0.0, 1e6, 1.0]),
            ("OriginA", [0.0, 0.0, 1e6, 0.0]),
            ("OriginB", [0.0, 0.0, 1e6, 0.0]),
            ("Direction", [0.0, 0.0, 1.0, 0.0]),
        ]
        .into();
    };
    let four = |[x, y, z]: Vec3, w: f32| [x, y, z, w];
    // One that throws a picture shines to all sides there.
    let [inner, outer] = if l.cookie.is_some() { [-2.0, -3.0] } else { l.cone.map(|a| a.to_radians().cos()) };
    let color = ("Color", four(l.color, l.radius));
    match kind {
        Kind::Point => vec![color, ("Origin", four(l.at, 0.0))],
        Kind::Spot => vec![color, ("Origin", four(l.at, inner)), ("Direction", four(l.way, outer))],
        Kind::Tube => vec![color, ("OriginA", four(l.at, 0.0)), ("OriginB", four(l.way, 0.0))],
        Kind::Sun => vec![color, ("Direction", four(l.way.map(|x| -x), 0.0))],
    }
}

pub fn apart(a: Vec3, b: Vec3) -> f32 {
    (0..3).map(|i| (a[i] - b[i]) * (a[i] - b[i])).sum::<f32>().sqrt()
}

/// Which lamps shaders hear of: all, or as many as they have room for. Then first those that reach what stands in
/// `ball` (without one: all are as good), and of them those nearest to the viewer. In the order of the scene.
pub fn nearest(lamps: &[Lamp], ball: Option<(Vec3, f32)>, eye: Vec3) -> Vec<usize> {
    if lamps.len() <= MOST {
        return (0..lamps.len()).collect();
    }
    let from = |l: &Lamp, p: Vec3| match l.kind {
        Kind::Sun => 0.0,
        Kind::Tube => {
            let long: Vec3 = std::array::from_fn(|i| l.way[i] - l.at[i]);
            let (square, along) = (0..3).fold((0.0, 0.0), |(s, a), i| (s + long[i] * long[i], a + long[i] * (p[i] - l.at[i])));
            let part = (along / square.max(1e-6)).clamp(0.0, 1.0);
            apart(p, std::array::from_fn(|i| l.at[i] + long[i] * part))
        }
        _ => apart(p, l.at),
    };
    let mut all: Vec<(f32, f32, usize)> = (lamps.iter().enumerate())
        .filter(|(_, l)| !l.old)
        .map(|(i, l)| {
            let gap = ball.filter(|_| l.kind != Kind::Sun).map_or(0.0, |(middle, radius)| (from(l, middle) - radius - l.radius).max(0.0));
            (gap, from(l, eye), i)
        })
        .collect();
    all.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    let mut chosen: Vec<usize> = all.into_iter().take(MOST).map(|l| l.2).collect();
    chosen.sort_unstable();
    chosen
}

fn unit(v: Vec3) -> Vec3 {
    let long = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if long < 1e-9 {
        [0.0, 0.0, -1.0]
    } else {
        v.map(|x| x / long)
    }
}

/// One shadow picture: what its lamp sees.
#[derive(Clone, PartialEq, Debug)]
pub struct Tile {
    pub sees: Mat,
    /// The size in the scene of one of its points: at distance 1 from a lamp, or everywhere for a sun (negative).
    pub grain: f32,
}

/// The shadows of `lamps`, and the first tile of each lamp that has some. Lamps that find no room
/// have none. `middle` is what a sun's shadows are around; `whole` is the size of a flat scene.
pub fn tiles(lamps: &[Lamp], middle: Vec3, whole: Option<f32>) -> (Vec<Tile>, Vec<Option<usize>>) {
    let mut out: Vec<Tile> = Vec::new();
    let first = lamps
        .iter()
        .map(|l| {
            let need = match l.kind {
                Kind::Point => 6,
                Kind::Spot => 1,
                Kind::Sun => 3,
                Kind::Tube => return None,
            };
            if !l.shadow || out.len() + need > TILES {
                return None;
            }
            let first = out.len();
            let near = l.size.max(l.radius * 0.002);
            let look = |way: Vec3| {
                let up = if way[1].abs() > 0.99 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
                model::look_at(l.at, std::array::from_fn(|i| l.at[i] + way[i]), up).0
            };
            // A little wider than it has to be, so that soft edges do not run out of the picture.
            let wide = |angle: f32, way: Vec3| {
                let angle = angle.min(175.0);
                let sees = model::mul(&model::perspective(angle, 1.0, near, l.radius.max(near * 1.01)), &look(way));
                Tile { sees, grain: 2.0 * (angle.to_radians() / 2.0).tan() / TILE as f32 }
            };
            match l.kind {
                Kind::Spot => out.push(wide(l.cone[1] * 2.0 * 1.05, l.way)),
                Kind::Point => {
                    for way in [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0], [0.0, 0.0, -1.0]] {
                        out.push(wide(92.0, way));
                    }
                }
                _ => {
                    let up = if l.way[1].abs() > 0.99 { [0.0, 0.0, 1.0] } else { [0.0, 1.0, 0.0] };
                    let view = model::look_at(middle, std::array::from_fn(|i| middle[i] + l.way[i]), up).0;
                    for cover in l.covers {
                        let cover = whole.unwrap_or(cover);
                        let (half, deep) = (cover.max(1e-3) / 2.0, cover.max(1.0) * 10.0);
                        let sees = model::mul(&model::ortho(-half, half, -half, half, -deep, deep), &view);
                        out.push(Tile { sees, grain: -cover / TILE as f32 });
                    }
                }
            }
            Some(first)
        })
        .collect();
    (out, first)
}

/// What shaders know of lamps, and how to ask for shadows. `u_soft`: edges get softer with distance.
pub const SHADOWS: &str = "
uniform int u_lights;
uniform vec4 u_lightAt[64];
uniform vec4 u_lightColor[64];
uniform vec4 u_lightWay[64];
uniform vec4 u_lightCone[64];
uniform mat4 u_shade[16];
uniform float u_grain[16];
uniform sampler2D u_shades;
uniform int u_soft;
// The lamps that throw a picture, -1 for none.
uniform int u_cookieLamp[4];
uniform mat4 u_cookieSees[4];
uniform sampler2D u_cookie;
int wk_thrower(int i) {
    for (int k = 0; k < 4; k++) if (u_cookieLamp[k] == i) return k;
    return -1;
}
vec3 wk_cookie(int i, vec3 at, float wide) {
    int k = wk_thrower(i);
    if (k < 0) return vec3(1.0);
    vec4 p = u_cookieSees[k] * vec4(at, 1.0);
    if (p.w <= 0.0) return vec3(0.0);
    vec2 uv = p.xy / p.w * vec2(0.5, -0.5) * wide + 0.5;
    return uv == clamp(uv, 0.0, 1.0) ? texture2D(u_cookie, uv).rgb : vec3(0.0);
}
float wk_deep(vec2 uv, vec4 edge) { return texture2D(u_shades, clamp(uv, edge.xy, edge.zw)).r; }
// How much of a lamp a place in tile t sees; below 0 when the tile does not show the place.
float wk_tile(int t, vec3 at, vec3 normal, float far, float size) {
    float grain = u_grain[t] < 0.0 ? -u_grain[t] : u_grain[t] * far;
    vec4 p = u_shade[t] * vec4(at + normal * grain * 2.0, 1.0);
    if (p.w <= 0.0) return -1.0;
    vec3 q = p.xyz / p.w * 0.5 + 0.5;
    if (q.x < 0.0 || q.y < 0.0 || q.x > 1.0 || q.y > 1.0 || q.z > 1.0 || q.z < 0.0) return -1.0;
    float side = 1.0 / 4.0, point = side / 1024.0;
    vec2 corner = vec2(float(t - (t / 4) * 4), float(t / 4)) * side;
    vec4 edge = vec4(corner + point, corner + side - point);
    vec2 uv = corner + q.xy * side;
    float deep = q.z - 0.00002;
    float wide = 1.5;
    if (u_soft != 0) {
        // The further what is in the way is from the place, the softer the edge.
        float blocked = 0.0, sum = 0.0;
        for (int i = 0; i < 12; i++) {
            float a = float(i) * 2.4, r = sqrt((float(i) + 0.5) / 12.0) * 12.0;
            float d = wk_deep(uv + vec2(cos(a), sin(a)) * r * point, edge);
            if (d < deep) { blocked += 1.0; sum += d; }
        }
        if (blocked == 0.0) return 1.0;
        float between = (deep - sum / blocked) * far * max(size, 0.02 * far) / max(grain, 1e-6);
        wide = clamp(between, 1.0, 12.0);
    }
    float seen = 0.0;
    for (int i = 0; i < 16; i++) {
        float a = float(i) * 2.4, r = sqrt((float(i) + 0.5) / 16.0) * wide;
        seen += step(deep, wk_deep(uv + vec2(cos(a), sin(a)) * r * point, edge));
    }
    return seen / 16.0;
}
float wk_shadow(int i, vec3 at, vec3 normal) {
    int t = int(u_lightCone[i].z);
    if (t < 0) return 1.0;
    float size = u_lightCone[i].w;
    vec3 from = at - u_lightAt[i].xyz;
    float seen;
    if (u_lightAt[i].w > 2.5) {
        for (int k = 0; k < 3; k++) {
            seen = wk_tile(t + k, at, normal, 1.0, size);
            if (seen >= 0.0) return seen;
        }
        return 1.0;
    }
    if (u_lightAt[i].w < 0.5) {
        vec3 a = abs(from);
        if (a.x >= a.y && a.x >= a.z) t += from.x > 0.0 ? 0 : 1;
        else if (a.y >= a.z) t += from.y > 0.0 ? 2 : 3;
        else t += from.z > 0.0 ? 4 : 5;
    }
    seen = wk_tile(t, at, normal, length(from), size);
    return seen < 0.0 ? 1.0 : seen;
}
// What throws a picture has no cone: the whole picture is seen.
float wk_cone(int i, vec3 from) {
    return wk_thrower(i) < 0 && u_lightAt[i].w > 0.5 && u_lightAt[i].w < 1.5 ? smoothstep(u_lightCone[i].y, u_lightCone[i].x, dot(from, u_lightWay[i].xyz)) : 1.0;
}
";

/// The place Wallpaper Engine leaves to itself in its newer shaders (`#require LightingV1`).
/// `WALLKILN_OWN`: the shader brings no formula for one lamp, so surfaces are matt.
/// `WALLKILN_BOTH`: both sides are lit.
pub const LIGHTING: &str = "
uniform sampler2D u_corners;
uniform vec3 u_cornerSize;
// Under names of our own: some shaders declare theirs as well.
uniform vec3 u_cornerAmbient;
uniform vec3 u_cornerSky;
#ifdef WALLKILN_OWN
vec3 ComputePBRLightShadow(vec3 N, vec3 L, vec3 V, vec3 albedo, vec3 color, float radius, float exponent, vec3 tint, vec3 f0, float roughness, float metallic, float seen) {
    float far = max(length(L), 1e-4);
    return albedo * (1.0 - metallic) / 3.14159 * color * max(dot(L / far, N), 0.0) * pow(clamp(1.0 - far / radius, 1e-5, 1.0), exponent) * seen;
}
#else
vec3 ComputePBRLightShadow(vec3 N, vec3 L, vec3 V, vec3 albedo, vec3 lightColor, float radius, float exponent, vec3 specularTint, vec3 baseReflectance, float roughness, float metallic, float shadowFactor);
#endif
vec3 PerformLighting_V1(vec3 at, vec3 albedo, vec3 normal, vec3 view, vec3 tint, vec3 f0, float roughness, float metallic) {
    vec3 sum = vec3(0.0);
    for (int i = 0; i < 64 && i < u_lights; i++) {
        float kind = u_lightAt[i].w, radius = max(u_lightColor[i].w, 1e-4), exponent = u_lightWay[i].w;
        vec3 to = u_lightAt[i].xyz - at;
        if (kind > 2.5) {
            // As far as the sun is, its light is the same everywhere.
            to = -u_lightWay[i].xyz; radius = 1e9; exponent = 1.0;
        } else if (kind > 1.5) {
            vec3 along = u_lightWay[i].xyz - u_lightAt[i].xyz;
            to += along * clamp(-dot(to, along) / max(dot(along, along), 1e-6), 0.0, 1.0);
        }
        float far = length(to);
        if (far >= radius) continue;
        float seen = wk_cone(i, -to / max(far, 1e-4));
#ifdef WALLKILN_BOTH
        if (seen > 0.0) seen *= wk_shadow(i, at, normal);
#else
        if (seen > 0.0 && dot(to, normal) > 0.0) seen *= wk_shadow(i, at, normal);
#endif
        sum += ComputePBRLightShadow(normal, to, view, albedo, u_lightColor[i].rgb * wk_cookie(i, at, 1.0), radius, exponent, tint, f0, roughness, metallic, seen);
    }
    if (u_cornerSize.z > 0.0) {
        float open = texture2D(u_corners, gl_FragCoord.xy / u_cornerSize.xy).r;
        sum -= albedo * mix(u_cornerSky, u_cornerAmbient, normal.y * 0.5 + 0.5) * (1.0 - open);
    }
    return sum;
}
";

/// Light in the air on the way from the viewer to what is seen: one lamp at a time. Comes after `SHADOWS` and `FOG`:
/// the fog of the scene dims it, as in Wallpaper Engine.
pub const AIR: &str = "
uniform sampler2D u_depth;
uniform mat4 u_back;
uniform int u_lamp;
uniform vec4 u_air;
uniform bool u_foggy;
in vec2 v_uv;
// How much of the light the fog lets through.
float wk_through(vec3 at) {
    vec2 thick = clamp(wk_thick_at(at), 0.0, 1.0);
    float most = max(thick.x, thick.y);
    return 1.0 - most * most;
}
void main() {
    vec2 ndc = v_uv * 2.0 - 1.0;
    vec4 a = u_back * vec4(ndc, -1.0, 1.0), b = u_back * vec4(ndc, texture2D(u_depth, v_uv).r * 2.0 - 1.0, 1.0);
    vec3 from = a.xyz / a.w, way = b.xyz / b.w - from;
    float whole = max(length(way), 1e-6), start = 0.0, stop = whole;
    way /= whole;
    vec3 lamp = u_lightAt[u_lamp].xyz;
    float radius = u_lightColor[u_lamp].w, kind = u_lightAt[u_lamp].w, thick;
    bool sun = kind > 2.5;
    if (sun) {
        stop = min(stop, u_air.w);
        thick = (stop - start) * 0.03;
    } else {
        // Only inside the ball the lamp reaches.
        vec3 to = lamp - from;
        float mid = dot(to, way), half2 = radius * radius - dot(to, to) + mid * mid;
        if (half2 <= 0.0) discard;
        start = max(mid - sqrt(half2), 0.0);
        stop = min(mid + sqrt(half2), whole);
        thick = (stop - start) / radius * (kind < 0.5 ? 0.5 : 1.0);
    }
    if (stop <= start) discard;
    float shift = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715))));
    vec3 sum = vec3(0.0);
    float open = 0.0;
    for (int i = 0; i < 48; i++) {
        vec3 at = from + way * mix(start, stop, (float(i) + shift) / 48.0);
        float through = u_foggy ? wk_through(at) : 1.0;
        open += through;
        vec3 out_ = at - lamp;
        float far = max(length(out_), 1e-4);
        float part = sun ? 1.0 : pow(clamp(1.0 - far / radius, 1e-5, 1.0), u_air.z) * wk_cone(u_lamp, out_ / far);
        if (part > 0.001) {
            part *= wk_shadow(u_lamp, at, vec3(0.0));
            // Lamps, but not suns, count twice in fog there.
            if (u_foggy) part *= sun ? through : part * through;
            sum += part * wk_cookie(u_lamp, at, 1.05);
        }
    }
    vec3 seen = sun ? pow(clamp(sum / max(open, 1e-4), 0.0, 1.0), vec3(1.5)) * open / 48.0 : sum / 48.0;
    gl_FragColor = vec4(u_lightColor[u_lamp].rgb * seen * (1.0 - exp(-u_air.x * thick)) * 0.25 * u_air.y, 1.0);
}
";

/// Lays the light of all lamps in the air over the picture. It covers what is behind it and so never gets brighter than its colour.
pub const OVER: &str = "
uniform sampler2D g_Texture0;
in vec2 v_uv;
void main() {
    vec3 light = texture2D(g_Texture0, v_uv).rgb;
    float most = max(light.r, max(light.g, light.b));
    gl_FragColor = vec4(light / max(most, 0.0001), 1.0 - exp(-most));
}
";

/// How open each place is to light from everywhere, by what stands around it.
pub const CORNERS: &str = "
uniform sampler2D u_depth;
uniform mat4 u_back;
uniform vec4 u_reach;
in vec2 v_uv;
vec3 place(vec2 uv) {
    vec4 p = u_back * vec4(vec3(uv, texture2D(u_depth, uv).r) * 2.0 - 1.0, 1.0);
    return p.xyz / p.w;
}
// The nearer neighbour on each side, so that edges do not tilt the surface.
vec3 slope(vec2 uv, vec2 d, vec3 p) {
    vec3 a = place(uv + d) - p, b = p - place(uv - d);
    return dot(a, a) < dot(b, b) ? a : b;
}
void main() {
    if (texture2D(u_depth, v_uv).r >= 1.0) { gl_FragColor = vec4(1.0); return; }
    vec2 point = u_reach.xy;
    vec3 p = place(v_uv), normal = normalize(cross(slope(v_uv, vec2(point.x, 0.0), p), slope(v_uv, vec2(0.0, point.y), p)));
    vec4 eye4 = u_back * vec4(v_uv * 2.0 - 1.0, -1.0, 1.0);
    vec3 view = eye4.xyz / eye4.w - p;
    if (dot(normal, view) < 0.0) normal = -normal;
    // How large the reach is in the picture: where a step to the side leads.
    float scale = length(slope(v_uv, vec2(point.x, 0.0), p));
    float wide = clamp(u_reach.z / max(scale, 1e-6), 2.0, 96.0);
    float shift = fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) * 6.2832;
    float shut = 0.0;
    for (int i = 0; i < 24; i++) {
        float a = float(i) * 2.4 + shift, r = sqrt((float(i) + 0.5) / 24.0) * wide;
        vec3 d = place(v_uv + vec2(cos(a), sin(a)) * r * point) - p;
        float far = max(length(d), 1e-5);
        shut += max(dot(d / far, normal) - 0.08, 0.0) * clamp(1.0 - far * far / (u_reach.z * u_reach.z), 0.0, 1.0);
    }
    gl_FragColor = vec4(vec3(clamp(1.0 - shut / 24.0 * 2.0, 0.0, 1.0)), 1.0);
}
";

/// Evens out the grain of `CORNERS`, but not over edges.
pub const SMOOTH: &str = "
uniform sampler2D g_Texture0, u_depth;
uniform vec4 u_reach;
in vec2 v_uv;
void main() {
    float here = texture2D(u_depth, v_uv).r, sum = 0.0, all = 0.0;
    float far = 1.0 - here;
    for (int y = -2; y <= 2; y++) for (int x = -2; x <= 2; x++) {
        vec2 uv = v_uv + vec2(float(x), float(y)) * u_reach.xy;
        float w = clamp(1.0 - abs(texture2D(u_depth, uv).r - here) / max(far * 0.05, 1e-7), 0.0, 1.0);
        sum += texture2D(g_Texture0, uv).r * w; all += w;
    }
    gl_FragColor = vec4(vec3(sum / max(all, 1e-4)), 1.0);
}
";

/// The fog of a scene by distance and by height: whether there is some, and its numbers as the
/// shaders take them (start, length, density at the start, how much more at the end).
pub struct Fog {
    pub name: &'static str,
    pub define: &'static str,
}

/// What shaders know of the fog, and how to put it over a colour. It does not change the opacity.
pub const FOG: &str = "
uniform vec4 g_FogDistanceParams, g_FogHeightParams;
uniform vec3 u_eye, g_FogDistanceColor, g_FogHeightColor;
float wk_thick(vec4 fog, float at) {
    float part = clamp((at - fog.x) / fog.y, 0.0, 1.0);
    return fog.z + fog.w * part * part;
}
// How thick it is at a place: by distance, then by height.
vec2 wk_thick_at(vec3 at) { return vec2(wk_thick(g_FogDistanceParams, length(u_eye - at)), wk_thick(g_FogHeightParams, at.y)); }
vec3 wk_fogged(vec3 c, vec2 thick) { return mix(mix(c, g_FogHeightColor, thick.y), g_FogDistanceColor, thick.x); }
";

/// Scenes of an older version have no fog on pictures and texts, only on those that lie along a path.
const FOGGED_PICTURES: i64 = 3;

/// Whether the fog of a scene covers a picture (`material`: its first pass, the layer's own values, and what its
/// shader says of the combo `FOG`) or a text (`None`).
pub fn covers(version: &Value, bent: bool, material: Option<(&Value, &Value, i64)>) -> bool {
    (bent || version.as_i64().unwrap_or(0) >= FOGGED_PICTURES)
        && material.is_none_or(|(pass, instance, usual)| crate::pkg::combo(pass, instance, "FOG").unwrap_or(usual) != 0)
}

pub const FOGS: [Fog; 2] = [Fog { name: "fogdistance", define: "FOG_DIST" }, Fog { name: "fogheight", define: "FOG_HEIGHT" }];

impl Fog {
    pub fn is_on(&self, general: &Value) -> bool {
        plain(&general[self.name]).as_bool() == Some(true)
    }

    pub fn numbers(&self, general: &Value) -> (Vec3, [f32; 4]) {
        let number = |k: &str, or: f32| numbers(&general[format!("{}{k}", self.name)]).first().copied().unwrap_or(or);
        if !self.is_on(general) {
            return ([0.0; 3], [0.0, 1.0, 0.0, 0.0]);
        }
        let (start, end, thin, thick) =
            (number("start", 0.0), number("end", 100.0), number("startdensity", 0.0), number("enddensity", 1.0));
        let long = if (end - start).abs() < 1e-5 { 1e-5 } else { end - start };
        (vec3(&general[format!("{}color", self.name)], [0.5; 3]), [start, long, thin, thick - thin])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn lamp(o: Value) -> Lamp {
        Lamp::of(&o, &model::translate(0.0, 0.0, 10.0))
    }

    /// The same turned from the right, where lamps shine at first, to the scene below it.
    fn down(o: Value) -> Lamp {
        Lamp::of(&o, &model::mul(&model::translate(0.0, 0.0, 10.0), &model::rotate(0.0, std::f32::consts::FRAC_PI_2, 0.0)))
    }

    fn near(a: &[f32], b: &[f32]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4)
    }

    #[test]
    fn of_too_many_lamps_those_near_shine() {
        let of = |x: f32, kind: &str| Lamp::of(&json!({"light": kind, "radius": 1}), &model::translate(x, 0.0, 0.0));
        let few: Vec<Lamp> = (0..MOST).map(|i| of(i as f32, "lpoint")).collect();
        assert_eq!(nearest(&few, None, [0.0; 3]), (0..MOST).collect::<Vec<_>>());
        let mut many: Vec<Lamp> = (0..2 * MOST).map(|i| of(i as f32, "lpoint")).collect();
        many.push(of(900.0, "ldirectional"));
        // A thing at the far end is lit by the lamps there and by the sun.
        let end = nearest(&many, Some(([2.0 * MOST as f32, 0.0, 0.0], 0.5)), [0.0; 3]);
        assert_eq!(end.len(), MOST);
        assert!(end.contains(&(2 * MOST)) && end.contains(&(2 * MOST - 1)) && !end.contains(&0));
        // What is everywhere is lit by those near to the viewer.
        let all = nearest(&many, Some(([0.0; 3], 1000.0)), [0.0; 3]);
        assert!(all.contains(&0) && !all.contains(&(2 * MOST - 1)));
    }

    #[test]
    fn lamps_shine_to_the_right_until_they_are_turned() {
        assert!(near(&lamp(json!({"light": "lspot"})).way, &[1.0, 0.0, 0.0]));
        assert!(near(&down(json!({"light": "ldirectional"})).way, &[0.0, 0.0, -1.0]));
    }

    #[test]
    fn spotlights_throw_pictures() {
        let throws = |o: Value| lamp(o).cookie;
        assert_eq!(throws(json!({"light": "lspot", "usecookie": true, "cookie": "cookie/mine"})).as_deref(), Some("cookie/mine"));
        assert_eq!(throws(json!({"light": "lspot", "usecookie": true})).as_deref(), Some("cookie/flashlight1"));
        assert_eq!(throws(json!({"light": "lspot", "cookie": "cookie/mine"})), None);
        assert_eq!(throws(json!({"light": "lpoint", "usecookie": true})), None);
        // Its edge is where the outer cone is: 10 below a cone of 45 degrees to each side.
        let sees = down(json!({"light": "lspot", "usecookie": true, "outercone": 45, "radius": 50})).throws();
        let at = |p: Vec3| -> [f32; 2] {
            let q: [f32; 4] = std::array::from_fn(|r| sees[r] * p[0] + sees[4 + r] * p[1] + sees[8 + r] * p[2] + sees[12 + r]);
            [q[0] / q[3], q[1] / q[3]]
        };
        assert!(near(&at([0.0; 3]), &[0.0, 0.0]) && near(&at([10.0, 0.0, 0.0]), &[1.0, 0.0]) && near(&at([0.0, 10.0, 0.0]), &[0.0, 1.0]));
    }

    #[test]
    fn older_shaders_take_lamps_by_kind() {
        let part = |kind: Kind, l: &Lamp, name: &str| by_kind(kind, Some(l)).into_iter().find(|p| p.0 == name).unwrap().1;
        let spot = down(json!({"light": "lspot", "radius": 7, "intensity": 2, "innercone": 30, "outercone": 60}));
        assert!(near(&part(Kind::Spot, &spot, "Color"), &[2.0, 2.0, 2.0, 7.0]));
        assert!(near(&part(Kind::Spot, &spot, "Origin"), &[0.0, 0.0, 10.0, 0.75f32.sqrt()]));
        assert!(near(&part(Kind::Spot, &spot, "Direction"), &[0.0, 0.0, -1.0, 0.5]));
        // With a picture, which they do not know, it shines to all sides.
        let thrower = lamp(json!({"light": "lspot", "usecookie": true}));
        assert!(part(Kind::Spot, &thrower, "Origin")[3] < -1.0);
        // Towards the sun, not from it.
        assert!(near(&part(Kind::Sun, &down(json!({"light": "ldirectional"})), "Direction"), &[0.0, 0.0, 1.0, 0.0]));
        let tube = lamp(json!({"light": "ltube", "controlpoint": "5 0 0"}));
        assert!(near(&part(Kind::Tube, &tube, "OriginB"), &[5.0, 0.0, 10.0, 0.0]));
        // Where there is no lamp of a kind nothing shines.
        assert!(KINDS.iter().all(|k| by_kind(k.0, None).iter().any(|p| p.0 == "Color" && p.1[..3] == [0.0; 3])));
    }

    #[test]
    fn lamps_of_the_first_time_shine_only_on_what_is_as_old() {
        let old = lamp(json!({"light": "point", "radius": 20, "castshadow": true}));
        assert!(old.old && old.on_flat([0.0; 3]) == [0.0; 3] && old.numbers(None)[1][3] == 0.0);
        assert_eq!(tiles(&[old], [0.0; 3], None).1, [None]);
        assert!(!lamp(json!({"light": "lpoint"})).old);
    }

    #[test]
    fn lamps_light_what_they_reach() {
        let bulb = lamp(json!({"light": "lpoint", "radius": 20, "exponent": 1, "intensity": std::f32::consts::PI}));
        assert!((bulb.on_flat([0.0; 3])[0] - 0.5).abs() < 1e-3);
        assert_eq!(bulb.on_flat([30.0, 0.0, 0.0]), [0.0; 3]);
        let spot = down(json!({"light": "lspot", "radius": 100, "innercone": 10, "outercone": 20}));
        assert!(spot.on_flat([0.0; 3])[0] > 0.0);
        assert_eq!(spot.on_flat([10.0, 0.0, 0.0]), [0.0; 3]);
        let tube = lamp(json!({"light": "ltube", "radius": 20, "controlpoint": "50 0 0"}));
        assert!((tube.on_flat([0.0; 3])[0] - tube.on_flat([40.0, 0.0, 0.0])[0]).abs() < 1e-4);
        let sun = down(json!({"light": "ldirectional"}));
        assert_eq!(sun.on_flat([0.0; 3]), sun.on_flat([1e5, 0.0, 0.0]));
    }

    #[test]
    fn older_effects_know_four_lamps() {
        let bulb = |color: &str| lamp(json!({"light": "lpoint", "radius": 2, "intensity": 3, "color": color}));
        assert_eq!(for_older(&[&bulb("1 0 0")]), [[12.0, 0.0, 0.0, 0.0], [0.0; 4], [0.0; 4]]);
        let five = ["0 0 0", "0 1 0", "0 0 0", "1 0.5 0", "1 1 1"].map(bulb);
        assert_eq!(for_older(&five.each_ref()), [[0.0, 0.0, 0.0, 12.0], [0.0, 12.0, 0.0, 6.0], [0.0; 4]]);
    }

    #[test]
    fn shadows_see_what_is_lit() {
        let lamps: Vec<Lamp> = [
            json!({"light": "lpoint", "radius": 20, "castshadow": true}),
            json!({"light": "lspot", "radius": 20, "castshadow": true, "down": true}),
            json!({"light": "ltube", "radius": 20, "castshadow": true}),
            json!({"light": "ldirectional", "castshadow": true, "down": true}),
            json!({"light": "lpoint", "radius": 20}),
            json!({"light": "lpoint", "radius": 20, "castshadow": true}),
            json!({"light": "lpoint", "radius": 20, "castshadow": true}),
        ]
        .into_iter()
        .map(|o| if o["down"] == true { down(o) } else { lamp(o) })
        .collect();
        let (tiles, first) = tiles(&lamps, [0.0; 3], None);
        assert_eq!(first, [Some(0), Some(6), None, Some(7), None, Some(10), None]);
        assert_eq!(tiles.len(), 16);
        let see = |t: &Tile, p: Vec3| {
            let q: [f32; 4] = std::array::from_fn(|r| t.sees[r] * p[0] + t.sees[4 + r] * p[1] + t.sees[8 + r] * p[2] + t.sees[12 + r]);
            q[3] > 0.0 && (0..3).all(|i| (q[i] / q[3]).abs() <= 1.0)
        };
        // Below the lamp, which hangs at 10: the last side of a bulb, the spotlight and the sun.
        assert!([5, 6, 7].iter().all(|i| see(&tiles[*i], [0.0, 0.0, 1.0])));
        assert!(!see(&tiles[4], [0.0, 0.0, 1.0]) && see(&tiles[0], [5.0, 0.0, 10.0]));
    }

    #[test]
    fn fog_covers_pictures_of_newer_scenes() {
        let (none, pass) = (Value::Null, json!({"combos": {"fog": 0}}));
        let on = |version: Value, bent: bool, pass: &Value, usual: i64| covers(&version, bent, Some((pass, &Value::Null, usual)));
        assert!(on(json!(3), false, &none, 1) && on(json!(5), false, &none, 1));
        // Older scenes have none, but for what lies along a path.
        assert!(!on(json!(2), false, &none, 1) && !on(Value::Null, false, &none, 1) && on(Value::Null, true, &none, 1));
        // Older shaders have it only when the material asks for it, and any may refuse.
        assert!(!on(json!(3), false, &none, 0) && on(json!(3), false, &json!({"combos": {"FOG": 1}}), 0));
        assert!(!on(json!(3), false, &pass, 1) && !on(json!(3), true, &pass, 1));
        assert!(covers(&json!(3), false, None) && !covers(&json!(0), false, None));
    }

    #[test]
    fn fog_has_a_start_and_a_length() {
        let general = json!({"fogheight": true, "fogheightstart": 5, "fogheightend": -5, "fogheightenddensity": 0.8});
        assert!(!FOGS[0].is_on(&general) && FOGS[1].is_on(&general));
        assert_eq!(FOGS[1].numbers(&general).1, [5.0, -10.0, 0.0, 0.8]);
    }
}
