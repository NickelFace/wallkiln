// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! showing.rs — how one wallpaper is shown on the desktop: where it lies on the screen, how loud and how fast it
//! plays, how often it is drawn, its colours (videos, pictures and web pages; a scene has its own, `grade.rs`) and
//! whether a scene follows the mouse.
//!
//! The values are the user's, not the wallpaper's: they are kept beside the values of its settings
//! (`we::show_file`), and what applies to every wallpaper in `we::show_defaults_file`. Only what differs is written.

use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

/// How a video, a picture or a scene lies on a screen of another shape.
pub const ALIGNMENTS: [(&str, &str); 4] = [("fill", "Fill"), ("fit", "Fit"), ("stretch", "Stretch"), ("center", "Centre")];

/// The keys that mean the same for every wallpaper, and may have a value for all of them.
const SHARED: [&str; 7] = ["align", "x", "y", "volume", "rate", "fps", "parallax"];

#[derive(Debug, Clone, PartialEq)]
pub struct Showing {
    /// One of [`ALIGNMENTS`].
    pub align: String,
    /// Moved right and down, in percent of the picture as it is shown.
    pub x: f64,
    pub y: f64,
    /// 0 to 100.
    pub volume: f64,
    /// Speed of videos and scenes; 1 is their own.
    pub rate: f64,
    /// Frames a second at most of a live scene or a web page; 0: as WallKiln is set.
    pub fps: u32,
    /// A scene's layers move with the mouse, where the scene wants that.
    pub parallax: bool,
    /// Colours of videos, pictures and pages, 0 to 100; 50 changes nothing.
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub hue: f64,
    /// The key of a colour filter (`grade::FILTERS`), or empty; and how much of it, 0 to 100.
    pub filter: String,
    pub strength: f64,
}

impl Default for Showing {
    fn default() -> Self {
        Showing {
            align: "fill".into(),
            x: 0.0,
            y: 0.0,
            volume: 100.0,
            rate: 1.0,
            fps: 0,
            parallax: true,
            brightness: 50.0,
            contrast: 50.0,
            saturation: 50.0,
            hue: 50.0,
            filter: String::new(),
            strength: 100.0,
        }
    }
}

impl Showing {
    /// How the wallpaper the user picked (`original`) is shown.
    pub fn of(original: &Path) -> Showing {
        let mut all = read_shared();
        if let Some(file) = crate::we::show_file(original) {
            all.extend(read(&file));
        }
        Showing::from(&all)
    }

    /// What applies to a wallpaper with nothing of its own.
    pub fn shared() -> Showing {
        Showing::from(&read_shared())
    }

    fn from(values: &Map<String, Value>) -> Showing {
        let d = Showing::default();
        let number = |key: &str, or: f64, least: f64, most: f64| {
            values.get(key).and_then(Value::as_f64).filter(|n| n.is_finite()).map_or(or, |n| n.clamp(least, most))
        };
        let text = |key: &str| values.get(key).and_then(Value::as_str).unwrap_or_default();
        let align = ALIGNMENTS.iter().find(|(key, _)| *key == text("align")).map_or(d.align, |(key, _)| (*key).into());
        let fps = number("fps", 0.0, 0.0, 240.0) as u32;
        Showing {
            align,
            x: number("x", d.x, -100.0, 100.0),
            y: number("y", d.y, -100.0, 100.0),
            volume: number("volume", d.volume, 0.0, 100.0),
            rate: number("rate", d.rate, 0.1, 4.0),
            fps: if fps == 0 { 0 } else { fps.max(5) },
            parallax: values.get("parallax").and_then(Value::as_bool).unwrap_or(d.parallax),
            brightness: number("brightness", d.brightness, 0.0, 100.0),
            contrast: number("contrast", d.contrast, 0.0, 100.0),
            saturation: number("saturation", d.saturation, 0.0, 100.0),
            hue: number("hue", d.hue, 0.0, 100.0),
            filter: text("filter").into(),
            strength: number("strength", d.strength, 0.0, 100.0),
        }
    }

    fn values(&self) -> Map<String, Value> {
        let value = json!({
            "align": self.align, "x": self.x, "y": self.y, "volume": self.volume, "rate": self.rate, "fps": self.fps,
            "parallax": self.parallax, "brightness": self.brightness, "contrast": self.contrast,
            "saturation": self.saturation, "hue": self.hue, "filter": self.filter, "strength": self.strength,
        });
        value.as_object().cloned().unwrap_or_default()
    }

    /// Frames a second of a live scene, which is otherwise drawn with `usual`.
    pub fn frames(&self, usual: u32) -> u32 {
        if self.fps == 0 {
            usual
        } else {
            self.fps
        }
    }

    /// Write down what differs from the values for every wallpaper.
    pub fn save(&self, original: &Path) -> anyhow::Result<()> {
        let file = crate::we::show_file(original).ok_or_else(|| anyhow::anyhow!("no config directory"))?;
        write_changed(&file, self.values(), &Showing::shared().values())
    }

    /// Make these the values of every wallpaper that has none of its own (alignment, volume, speed, frame limit and
    /// mouse parallax; colours stay with their wallpaper).
    pub fn save_for_all(&self) -> anyhow::Result<()> {
        let file = crate::we::show_defaults_file().ok_or_else(|| anyhow::anyhow!("no config directory"))?;
        let mut values = self.values();
        values.retain(|key, _| SHARED.contains(&key.as_str()));
        write_changed(&file, values, &Showing::default().values())
    }

    /// Forget what a wallpaper has of its own.
    pub fn forget(original: &Path) {
        if let Some(file) = crate::we::show_file(original) {
            let _ = std::fs::remove_file(file);
        }
    }

    /// The colours as a picture is drawn with them; `None` when they stay.
    pub fn grade(&self) -> Option<crate::grade::Grade> {
        crate::grade::Grade::new([self.brightness, self.contrast, self.saturation, self.hue], &self.filter, self.strength)
    }

    /// What the Plasma plugin and the web views are told, as JSON; empty when all is as usual.
    pub fn told(&self) -> String {
        let usual = Showing { parallax: self.parallax, ..Showing::default() };
        if *self == usual {
            return String::new();
        }
        let grade = self.grade().map(|g| g.uniforms());
        json!({
            "align": self.align, "x": self.x / 100.0, "y": self.y / 100.0, "volume": self.volume / 100.0,
            "rate": self.rate, "fps": self.fps, "grade": grade,
        })
        .to_string()
    }
}

/// The values of one wallpaper while it is drawn: read again when the user changes them.
pub struct Watch {
    original: PathBuf,
    stamp: [Option<std::time::SystemTime>; 2],
    checked: std::time::Instant,
    pub now: Showing,
}

impl Watch {
    pub fn new(original: &Path) -> Watch {
        Watch { original: original.to_path_buf(), stamp: stamp(original), checked: std::time::Instant::now(), now: Showing::of(original) }
    }

    /// `true` when they changed; looked at twice a second.
    pub fn poll(&mut self, now: std::time::Instant) -> bool {
        if now.duration_since(self.checked) < std::time::Duration::from_millis(500) {
            return false;
        }
        self.checked = now;
        let stamp = stamp(&self.original);
        if stamp == self.stamp {
            return false;
        }
        self.stamp = stamp;
        let read = Showing::of(&self.original);
        let changed = read != self.now;
        self.now = read;
        changed
    }
}

/// When the files of `original` were last written: to notice a change without reading them.
pub fn stamp(original: &Path) -> [Option<std::time::SystemTime>; 2] {
    let written = |file: Option<PathBuf>| file.and_then(|f| std::fs::metadata(f).ok()?.modified().ok());
    [written(crate::we::show_defaults_file()), written(crate::we::show_file(original))]
}

fn read_shared() -> Map<String, Value> {
    let mut values = crate::we::show_defaults_file().map(|f| read(&f)).unwrap_or_default();
    values.retain(|key, _| SHARED.contains(&key.as_str()));
    values
}

fn read(file: &Path) -> Map<String, Value> {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_changed(file: &Path, mut values: Map<String, Value>, usual: &Map<String, Value>) -> anyhow::Result<()> {
    values.retain(|key, value| usual.get(key) != Some(value));
    if values.is_empty() {
        let _ = std::fs::remove_file(file);
        return Ok(());
    }
    std::fs::create_dir_all(file.parent().unwrap_or(Path::new(".")))?;
    // Written whole and then renamed: a renderer may be reading.
    let part = file.with_extension("json.part");
    std::fs::write(&part, serde_json::to_string_pretty(&values)?)?;
    std::fs::rename(&part, file)?;
    Ok(())
}

/// Where a picture of `source` pixels lies on a screen of `screen` pixels: left, top, width and height. The same
/// arithmetic as `Place.js` of the plugin.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn place(screen: [f64; 2], source: [f64; 2], align: &str, x: f64, y: f64) -> [f64; 4] {
    let [sw, sh] = screen;
    let [pw, ph] = [source[0].max(1.0), source[1].max(1.0)];
    let [w, h] = match align {
        "stretch" => [sw, sh],
        "center" => [pw, ph],
        _ => {
            let k = if align == "fit" { (sw / pw).min(sh / ph) } else { (sw / pw).max(sh / ph) };
            [pw * k, ph * k]
        }
    };
    [(sw - w) / 2.0 + x / 100.0 * w, (sh - h) / 2.0 + y / 100.0 * h, w, h]
}

// ── Windows: mpv and WebView2, which have no layers of Qt to do it with ──

/// The arithmetic of the colours, the same as the plugin draws with.
#[cfg_attr(not(windows), allow(dead_code))]
const GRADE: &str = include_str!("../plasma/shaders/grade.glsl");

#[cfg_attr(not(windows), allow(dead_code))]
impl Showing {
    /// mpv's properties for a wallpaper shown so; `flipped`: its picture is mirrored by [`Showing::shader`].
    pub fn mpv(&self, flipped: bool) -> [(&'static str, String); 7] {
        let yes = |on: bool| if on { "yes" } else { "no" }.to_owned();
        let x = if flipped { -self.x } else { self.x } / 100.0;
        [
            ("panscan", if self.align == "fill" { "1.0" } else { "0.0" }.to_owned()),
            ("keepaspect", yes(self.align != "stretch")),
            ("video-unscaled", yes(self.align == "center")),
            ("video-pan-x", x.to_string()),
            ("video-pan-y", (self.y / 100.0).to_string()),
            ("speed", self.rate.to_string()),
            // mpv's steps are cubic, those of the slider are not.
            ("volume", format!("{:.1}", (self.volume / 100.0).cbrt() * 100.0)),
        ]
    }

    /// A shader for mpv that colours its picture (with `colours`) and mirrors it (with `flipped`); `None` when it
    /// is to do neither.
    pub fn shader(&self, colours: bool, flipped: bool) -> Option<String> {
        let grade = self.grade().filter(|_| colours);
        if grade.is_none() && !flipped {
            return None;
        }
        let at = if flipped { "vec2(1.0 - HOOKED_pos.x, HOOKED_pos.y)" } else { "HOOKED_pos" };
        let colour = grade.map_or_else(String::new, |g| {
            let u = g.uniforms();
            let v = |k: &str| {
                let n: Vec<String> = u[k].as_array().into_iter().flatten().map(|n| format!("{:.5}", n.as_f64().unwrap_or(0.0))).collect();
                format!("vec4({})", n.join(", "))
            };
            format!("    c.rgb = clamp(graded(c.rgb, {}, {}, {}, {}), 0.0, 1.0);\n", v("colour"), v("filter"), v("shadows"), v("lights"))
        });
        Some(format!("//!HOOK MAIN\n//!BIND HOOKED\n{GRADE}\nvec4 hook() {{\n    vec4 c = HOOKED_tex({at});\n{colour}    return c;\n}}\n"))
    }

    /// The same colours as an SVG filter, for a page: `None` when they stay. Saturation is the engine's, which
    /// differs a little from the shaders'.
    pub fn svg(&self) -> Option<String> {
        let g = self.grade()?;
        let [brightness, contrast, saturation, hue] = g.params.map(f64::from);
        let linear = |name: &str, slopes: [f64; 3], at: [f64; 3]| {
            let f = |channel: &str, i: usize| format!("<feFunc{channel} type='linear' slope='{:.5}' intercept='{:.5}'/>", slopes[i], at[i]);
            format!("<feComponentTransfer result='{name}'>{}{}{}</feComponentTransfer>", f("R", 0), f("G", 1), f("B", 2))
        };
        let mut out = linear("a", [contrast * brightness; 3], [0.5 * (1.0 - contrast) * brightness; 3]);
        if hue != 0.0 {
            // A turn about the grey axis.
            let (sin, cos) = (hue * std::f64::consts::TAU).sin_cos();
            let (k, rest) = (sin / 3.0_f64.sqrt(), (1.0 - cos) / 3.0);
            let (d, p, m) = (cos + rest, rest + k, rest - k);
            out += &format!(
                "<feColorMatrix type='matrix' values='{d:.5} {m:.5} {p:.5} 0 0 {p:.5} {d:.5} {m:.5} 0 0 {m:.5} {p:.5} {d:.5} 0 0 0 0 0 1 0'/>"
            );
        }
        out += &format!("<feColorMatrix type='saturate' values='{saturation:.5}' result='plain'/>");
        if let Some(f) = g.filter {
            let u = g.uniforms();
            let three = |k: &str| [0, 1, 2].map(|i| u[k][i].as_f64().unwrap_or(0.0));
            if f.key == "console" {
                // The four greens, by the root of how light it is.
                let table = |i: usize| {
                    let greens = [[0.09, 0.16, 0.10], [0.24, 0.38, 0.22], [0.52, 0.65, 0.31], [0.78, 0.86, 0.55]];
                    let steps: Vec<String> =
                        (0..16).map(|n| greens[(((n as f64 + 0.5) / 16.0).sqrt() * 4.0) as usize][i].to_string()).collect();
                    steps.join(" ")
                };
                out += &format!(
                    "<feColorMatrix type='saturate' values='0'/><feComponentTransfer result='filtered'>\
                     <feFuncR type='discrete' tableValues='{}'/><feFuncG type='discrete' tableValues='{}'/>\
                     <feFuncB type='discrete' tableValues='{}'/></feComponentTransfer>",
                    table(0),
                    table(1),
                    table(2)
                );
            } else {
                let [fsat, fcontrast, gamma] = three("filter");
                out += &format!("<feColorMatrix type='saturate' values='{fsat:.5}'/>");
                out += &linear("b", [fcontrast; 3], [0.5 * (1.0 - fcontrast); 3]);
                let e = 1.0 / gamma;
                out += &format!(
                    "<feComponentTransfer><feFuncR type='gamma' exponent='{e:.5}'/><feFuncG type='gamma' exponent='{e:.5}'/>\
                     <feFuncB type='gamma' exponent='{e:.5}'/></feComponentTransfer>"
                );
                let (low, high) = (three("shadows"), three("lights"));
                out += &linear("filtered", [0, 1, 2].map(|i| high[i] - low[i]), low);
            }
            let s = f64::from(g.strength);
            out += &format!("<feComposite in='filtered' in2='plain' operator='arithmetic' k2='{s:.5}' k3='{:.5}'/>", 1.0 - s);
        }
        Some(format!("<filter id='wallkilnGrade' color-interpolation-filters='sRGB' x='0' y='0' width='100%' height='100%'>{out}</filter>"))
    }

    /// What a page on Windows is told, as JavaScript: its volume, its colours and whether it is mirrored; the page
    /// of a scene's video also where that lies and how fast it plays.
    pub fn page_script(&self, flipped: bool) -> String {
        let place = json!({"align": self.align, "x": self.x / 100.0, "y": self.y / 100.0, "rate": self.rate});
        format!(
            "window.wallkilnMirror = {flipped}; if (window.wallkilnLevel) window.wallkilnLevel({}); \
             if (window.wallkilnColours) window.wallkilnColours({}); if (window.wallkilnShow) window.wallkilnShow({place});",
            self.volume / 100.0,
            serde_json::Value::from(self.svg().unwrap_or_default())
        )
    }
}

/// `window.wallkilnColours` of a page on Windows: colours by an SVG filter, a mirror by a turn.
#[cfg_attr(not(windows), allow(dead_code))]
pub const PAGE_COLOURS: &str = r#"
(function () {
    if (window !== window.top) return;
    window.wallkilnColours = function (filter) {
        const root = document.documentElement;
        if (!root) return;
        let holder = document.getElementById('wallkilnColours');
        if (filter && !holder) {
            holder = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
            holder.id = 'wallkilnColours';
            holder.style.cssText = 'position:absolute;width:0;height:0;overflow:hidden';
            root.appendChild(holder);
        }
        if (holder) holder.innerHTML = filter;
        root.style.filter = filter ? 'url(#wallkilnGrade)' : '';
        root.style.transform = window.wallkilnMirror ? 'scaleX(-1)' : '';
    };
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn from(v: Value) -> Showing {
        Showing::from(v.as_object().unwrap())
    }

    #[test]
    fn strange_values_are_the_usual_ones() {
        let s = from(json!({"align": "sideways", "volume": 900, "rate": 0, "fps": 2, "x": "left"}));
        assert_eq!((s.align.as_str(), s.volume, s.rate, s.fps, s.x), ("fill", 100.0, 0.1, 5, 0.0));
        assert_eq!(from(json!({})), Showing::default());
    }

    #[test]
    fn nothing_is_told_of_the_usual() {
        assert_eq!(Showing::default().told(), "");
        // Parallax is the renderer's alone.
        assert_eq!(from(json!({"parallax": false})).told(), "");
        let told: Value = serde_json::from_str(&from(json!({"align": "fit", "volume": 40, "x": 10})).told()).unwrap();
        assert_eq!((told["align"].as_str(), told["volume"].as_f64(), told["x"].as_f64()), (Some("fit"), Some(0.4), Some(0.1)));
        assert!(told["grade"].is_null());
        let grey: Value = serde_json::from_str(&from(json!({"saturation": 0})).told()).unwrap();
        assert_eq!(grey["grade"]["colour"][2].as_f64(), Some(0.0));
    }

    #[test]
    fn a_picture_lies_as_chosen() {
        let (screen, source) = ([1600.0, 900.0], [1000.0, 1000.0]);
        assert_eq!(place(screen, source, "fill", 0.0, 0.0), [0.0, -350.0, 1600.0, 1600.0]);
        assert_eq!(place(screen, source, "fit", 0.0, 0.0), [350.0, 0.0, 900.0, 900.0]);
        assert_eq!(place(screen, source, "stretch", 0.0, 0.0), [0.0, 0.0, 1600.0, 900.0]);
        assert_eq!(place(screen, source, "center", 0.0, 0.0), [300.0, -50.0, 1000.0, 1000.0]);
        assert_eq!(place(screen, source, "fit", 10.0, -10.0), [440.0, -90.0, 900.0, 900.0]);
    }

    #[test]
    fn mpv_and_pages_are_told_the_same() {
        let s = from(json!({"align": "center", "x": 20, "rate": 0.5, "volume": 12.5, "filter": "sepia", "hue": 75}));
        let told = s.mpv(true);
        assert_eq!(told[0], ("panscan", "0.0".to_owned()));
        assert_eq!(told[2], ("video-unscaled", "yes".to_owned()));
        assert_eq!(told[3], ("video-pan-x", "-0.2".to_owned()));
        assert_eq!(told[6], ("volume", "50.0".to_owned()));
        assert!(s.shader(true, false).is_some_and(|g| g.contains("c.rgb = clamp(graded(") && g.contains("HOOKED_tex(HOOKED_pos)")));
        assert!(s.shader(false, false).is_none() && s.shader(false, true).is_some_and(|g| !g.contains("c.rgb =")));
        let svg = s.svg().unwrap();
        assert!(svg.contains("id='wallkilnGrade'") && svg.contains("feComposite") && svg.contains("type='matrix'"), "{svg}");
        assert!(Showing::default().svg().is_none() && Showing::default().shader(true, false).is_none());
        assert!(from(json!({"filter": "console"})).svg().unwrap().contains("type='discrete'"));
    }

    #[test]
    fn only_what_differs_is_written() {
        let file = std::env::temp_dir().join(format!("wallkiln-showing-{}.json", std::process::id()));
        let usual = Showing::default().values();
        write_changed(&file, from(json!({"rate": 2.0})).values(), &usual).unwrap();
        assert_eq!(read(&file), *json!({"rate": 2.0}).as_object().unwrap());
        write_changed(&file, usual.clone(), &usual).unwrap();
        assert!(!file.exists());
    }
}
