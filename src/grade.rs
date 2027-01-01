// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! grade.rs: the colours of a whole scene, as the user wants them: brightness, contrast, saturation, hue and a filter.
//!
//! The first four have the names and the range Wallpaper Engine gives them in presets (`wec_brs` and so on, 50 changes
//! nothing). The filters are our own: each is a table of colours made from a few numbers.

use serde_json::{json, Value};

use crate::we::Settings;

pub const FILTER: &str = "wallkiln_filter";
pub const STRENGTH: &str = "wallkiln_filter_strength";
/// Colours along one side of a filter's table.
pub const SIDE: u32 = 32;

pub struct Filter {
    pub key: &'static str,
    pub name: &'static str,
    saturation: f32,
    contrast: f32,
    gamma: f32,
    /// What black and white become.
    shadows: [f32; 3],
    lights: [f32; 3],
}

const fn f(
    key: &'static str,
    name: &'static str,
    saturation: f32,
    contrast: f32,
    gamma: f32,
    shadows: [f32; 3],
    lights: [f32; 3],
) -> Filter {
    Filter { key, name, saturation, contrast, gamma, shadows, lights }
}

pub const FILTERS: [Filter; 25] = [
    f("crisp", "Crisp", 1.25, 1.18, 1.0, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    f("deep", "Deep shadows", 1.2, 1.25, 0.86, [0.0, 0.0, 0.01], [1.0, 1.0, 1.0]),
    f("bold", "Bold colours", 1.55, 1.05, 1.0, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
    f("film", "Soft film", 0.88, 0.88, 1.06, [0.045, 0.035, 0.05], [0.99, 0.97, 0.92]),
    f("moonlit", "Moonlit", 0.55, 1.08, 0.82, [0.0, 0.01, 0.06], [0.72, 0.84, 1.08]),
    f("afterdark", "After dark", 0.8, 1.12, 0.74, [0.02, 0.0, 0.06], [0.86, 0.8, 1.0]),
    f("dunes", "Dunes", 0.85, 1.06, 1.08, [0.04, 0.02, 0.0], [1.06, 0.96, 0.76]),
    f("noon", "Noon", 1.08, 1.14, 1.12, [0.02, 0.015, 0.0], [1.06, 1.0, 0.84]),
    f("firstlight", "First light", 1.05, 0.96, 1.08, [0.05, 0.01, 0.06], [1.07, 0.94, 0.88]),
    f("honey", "Honey", 1.05, 1.0, 1.04, [0.03, 0.015, 0.0], [1.08, 0.97, 0.7]),
    f("autumn", "Autumn", 1.12, 1.06, 0.98, [0.035, 0.01, 0.0], [1.09, 0.92, 0.72]),
    f("sepia", "Sepia", 0.0, 1.04, 1.02, [0.05, 0.03, 0.01], [1.05, 0.9, 0.7]),
    f("oldwest", "Old west", 0.5, 1.12, 1.0, [0.06, 0.03, 0.0], [1.06, 0.9, 0.64]),
    f("lastlight", "Last light", 1.2, 1.08, 0.92, [0.05, 0.0, 0.05], [1.12, 0.82, 0.68]),
    f("teal", "Teal and orange", 1.15, 1.12, 1.0, [-0.02, 0.03, 0.06], [1.08, 0.96, 0.82]),
    f("amber", "Amber", 0.25, 1.1, 0.98, [0.05, 0.015, 0.0], [1.12, 0.8, 0.36]),
    f("nightvision", "Night vision", 0.0, 1.2, 1.15, [0.0, 0.05, 0.01], [0.42, 1.1, 0.4]),
    f("meadow", "Meadow", 1.15, 1.02, 1.05, [0.0, 0.02, 0.0], [0.97, 1.05, 0.84]),
    f("emerald", "Emerald", 0.9, 1.08, 0.96, [0.0, 0.03, 0.02], [0.8, 1.05, 0.88]),
    f("overcast", "Overcast", 0.6, 0.9, 1.02, [0.03, 0.035, 0.045], [0.93, 0.97, 1.01]),
    f("deepsea", "Deep sea", 0.8, 1.06, 0.9, [0.0, 0.02, 0.07], [0.66, 0.95, 1.1]),
    f("seaside", "Seaside", 1.12, 0.98, 1.1, [0.01, 0.03, 0.05], [1.03, 1.02, 0.95]),
    f("studio", "Studio", 1.02, 1.1, 1.1, [0.01, 0.01, 0.015], [1.02, 1.01, 1.0]),
    f("dust", "Dust", 0.42, 1.2, 0.98, [0.05, 0.04, 0.02], [1.0, 0.93, 0.78]),
    f("console", "Pocket console", 0.0, 1.1, 1.0, [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]),
];

/// The four greens of `console`.
const GREENS: [[f32; 3]; 4] = [[0.09, 0.16, 0.10], [0.24, 0.38, 0.22], [0.52, 0.65, 0.31], [0.78, 0.86, 0.55]];

impl Filter {
    fn change(&self, c: [f32; 3]) -> [f32; 3] {
        let grey = c[0] * 0.2126 + c[1] * 0.7152 + c[2] * 0.0722;
        if self.key == "console" {
            return GREENS[((grey.sqrt() * 4.0) as usize).min(3)];
        }
        std::array::from_fn(|i| {
            let v = grey + (c[i] - grey) * self.saturation;
            let v = ((v - 0.5) * self.contrast + 0.5).clamp(0.0, 1.0).powf(1.0 / self.gamma);
            (self.shadows[i] + v * (self.lights[i] - self.shadows[i])).clamp(0.0, 1.0)
        })
    }

    /// The table as a picture `SIDE` wide: red goes right, green down, and blue from one square to the next below.
    pub fn table(&self) -> Vec<u8> {
        let part = |v: u32| v as f32 / (SIDE - 1) as f32;
        let mut out = Vec::with_capacity((SIDE * SIDE * SIDE * 4) as usize);
        for b in 0..SIDE {
            for g in 0..SIDE {
                for r in 0..SIDE {
                    out.extend(self.change([part(r), part(g), part(b)]).map(|v| (v * 255.0).round() as u8));
                    out.push(255);
                }
            }
        }
        out
    }
}

/// What the user wants of the colours.
pub struct Grade {
    /// Brightness, contrast, saturation (1 changes nothing) and hue (parts of the circle).
    pub params: [f32; 4],
    pub filter: Option<&'static Filter>,
    pub strength: f32,
}

impl Grade {
    /// `None` when the colours stay as they are.
    pub fn of(settings: &Settings) -> Option<Grade> {
        let number = |k: &str, or: f64| match settings.get(k) {
            Some(Value::Number(n)) => n.as_f64().unwrap_or(or),
            Some(Value::String(s)) => s.trim().parse().unwrap_or(or),
            _ => or,
        };
        let part = |k: &str| (number(k, 50.0).clamp(0.0, 100.0) / 50.0) as f32;
        let on = settings.get("wec_e").is_some_and(|v| v.as_bool().unwrap_or(false));
        let params =
            if on { [part("wec_brs"), part("wec_con"), part("wec_sa"), (part("wec_hue") - 1.0) / 2.0] } else { [1.0, 1.0, 1.0, 0.0] };
        let wanted = settings.get(FILTER).and_then(Value::as_str).unwrap_or("");
        let strength = (number(STRENGTH, 100.0).clamp(0.0, 100.0) / 100.0) as f32;
        let filter = FILTERS.iter().find(|f| f.key == wanted).filter(|_| strength > 0.0);
        (filter.is_some() || params != [1.0, 1.0, 1.0, 0.0]).then_some(Grade { params, filter, strength })
    }
}

impl Grade {
    /// The colours a video, a picture or a page is drawn with: brightness, contrast, saturation and hue from 0 to
    /// 100 (50 changes nothing), a filter's key and how much of it. `None` when the colours stay.
    pub fn new(values: [f64; 4], filter: &str, strength: f64) -> Option<Grade> {
        let [brightness, contrast, saturation, hue] = values.map(|v| (v.clamp(0.0, 100.0) / 50.0) as f32);
        let params = [brightness, contrast, saturation, (hue - 1.0) / 2.0];
        let strength = (strength.clamp(0.0, 100.0) / 100.0) as f32;
        let filter = FILTERS.iter().find(|f| f.key == filter).filter(|_| strength > 0.0);
        (filter.is_some() || params != [1.0, 1.0, 1.0, 0.0]).then_some(Grade { params, filter, strength })
    }

    /// The numbers the plugin's shader (`plasma/shaders/grade.py`) draws with.
    pub fn uniforms(&self) -> Value {
        let f = self.filter;
        json!({
            "colour": self.params,
            "filter": f.map_or([1.0, 1.0, 1.0, 0.0], |f| [f.saturation, f.contrast, f.gamma, self.strength]),
            "shadows": f.map_or([0.0; 4], |f| {
                let [r, g, b] = f.shadows;
                [r, g, b, if f.key == "console" { 1.0 } else { 0.0 }]
            }),
            "lights": f.map_or([1.0; 4], |f| [f.lights[0], f.lights[1], f.lights[2], 1.0]),
        })
    }
}

/// The settings a scene gets besides its own, as `project.json` would describe them.
pub fn settings() -> Vec<(&'static str, Value)> {
    let slider = |text: &str, value: i64, condition: &str| json!({"type": "slider", "text": text, "min": 0, "max": 100, "step": 1, "value": value, "condition": condition});
    let mut choices = vec![json!({"label": "No filter", "value": ""})];
    choices.extend(FILTERS.iter().map(|f| json!({"label": f.name, "value": f.key})));
    vec![
        (FILTER, json!({"type": "combo", "text": "Colour filter", "value": "", "options": choices})),
        (STRENGTH, slider("Filter strength", 100, "wallkiln_filter.value")),
        ("wec_e", json!({"type": "bool", "text": "Change the colours", "value": false})),
        ("wec_brs", slider("Brightness", 50, "wec_e.value")),
        ("wec_con", slider("Contrast", 50, "wec_e.value")),
        ("wec_sa", slider("Saturation", 50, "wec_e.value")),
        ("wec_hue", slider("Hue shift", 50, "wec_e.value")),
    ]
}

/// Draws the picture `g_Texture0` with other colours; `g_Texture1` is the table of the filter.
pub const SHADER: &str = "#version 130
uniform sampler2D g_Texture0, g_Texture1; uniform vec4 u_params; uniform float u_strength; in vec2 v_uv;
vec3 table(vec3 c) {
    c = clamp(c, 0.0, 1.0) * 31.0;
    float low = min(floor(c.b), 30.0);
    vec2 at = vec2((c.r + 0.5) / 32.0, (c.g + 0.5 + low * 32.0) / 1024.0);
    return mix(texture2D(g_Texture1, at).rgb, texture2D(g_Texture1, at + vec2(0.0, 1.0 / 32.0)).rgb, c.b - low);
}
vec3 turn(vec3 c, float part) {
    float a = part * 6.2831853; vec3 k = vec3(0.57735);
    return c * cos(a) + cross(k, c) * sin(a) + k * dot(k, c) * (1.0 - cos(a));
}
void main() {
    vec4 c = texture2D(g_Texture0, v_uv);
    vec3 v = mix(vec3(0.5), c.rgb, u_params.y) * u_params.x;
    if (u_params.w != 0.0) v = turn(v, u_params.w);
    v = max(mix(vec3(max(v.r, max(v.g, v.b))), v, u_params.z), vec3(0.0));
    if (u_strength > 0.0) v = mix(v, table(v), u_strength);
    gl_FragColor = vec4(v, c.a);
}";

#[cfg(test)]
mod tests {
    use super::*;

    fn of(values: Value) -> Option<Grade> {
        let properties: serde_json::Map<String, Value> =
            values.as_object().unwrap().iter().map(|(k, v)| (k.clone(), json!({"value": v}))).collect();
        Grade::of(&Settings::from_project(&json!({"general": {"properties": properties}})))
    }

    #[test]
    fn only_what_was_changed_is_drawn_anew() {
        assert!(of(json!({})).is_none());
        assert!(of(json!({"wec_e": true, "wec_brs": 50, "wec_con": 50, "wec_sa": 50, "wec_hue": 50})).is_none());
        assert!(of(json!({"wec_e": false, "wec_brs": 80})).is_none());
        assert!(of(json!({FILTER: "no such filter"})).is_none() && of(json!({FILTER: "honey", STRENGTH: 0})).is_none());
        let g = of(json!({"wec_e": true, "wec_brs": 75, "wec_sa": "0", FILTER: "honey", STRENGTH: 40})).unwrap();
        assert_eq!((g.params, g.filter.unwrap().key, g.strength), ([1.5, 1.0, 0.0, 0.0], "honey", 0.4));
    }

    #[test]
    fn filters_have_tables_and_names() {
        let mut seen = std::collections::HashSet::new();
        for f in &FILTERS {
            assert!(seen.insert(f.key));
            let t = f.table();
            assert_eq!(t.len(), 32 * 32 * 32 * 4);
            // White stays brighter than black.
            let sum = |at: usize| t[at..at + 3].iter().map(|v| *v as u32).sum::<u32>();
            assert!(sum(t.len() - 4) > sum(0) + 200, "{}", f.key);
        }
        for (_, s) in settings() {
            for name in std::iter::once(&s["text"]).chain(s["options"].as_array().into_iter().flatten().map(|o| &o["label"])) {
                assert!(crate::i18n::has_setting(name.as_str().unwrap()), "{name}");
            }
        }
    }
}
