// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! playing.rs — tests of what player.js works out, without a browser: a canvas
//! that draws nothing stands in for the real one.

use super::*;

const STAGE: &str = "
    var self = globalThis, WALLKILN = {};
    const RU = false, T = (en, ru) => en;
    var performance = { now: () => 1000 }, requestAnimationFrame = () => 1, setTimeout = () => 1, clearTimeout = () => {};
    const canvas = () => {
        const c = { width: 1920, height: 1080, addEventListener() {} };
        const g = new Proxy({ canvas: c, font: '' }, { get: (o, k) => k in o ? o[k] : k === 'measureText' ? t => ({ width: t.length * 10, actualBoundingBoxAscent: 8 })
            : k === 'getTransform' ? () => ({ a: 1, b: 0 }) : () => ({ addColorStop() {} }), set: (o, k, v) => { o[k] = v; return true; } });
        c.getContext = kind => kind === '2d' ? g : null;
        return c;
    };
    var document = { createElement: () => canvas(), fonts: { add() {} } };
    const play = (design, options) => { const p = new WallKilnPlayer(canvas(), { width: 1920, height: 1080, layers: [], ...design }, options); p.scale = 1; p.left = p.top = 0; p.time = 0; return p; };
";

/// What `script`, an expression, gives with the player and the kinds of layers there.
fn said(script: &str) -> Value {
    let runtime = rquickjs::Runtime::new().unwrap();
    let context = rquickjs::Context::full(&runtime).unwrap();
    context.with(|ctx| {
        let source = format!("{STAGE}\n{PLAYER}\n{}\nJSON.stringify((() => {{ {script} }})())", include_str!("../../editor/kinds.js"));
        let text: String = ctx.eval(source).map_err(|_| format!("{:?}", ctx.catch())).unwrap();
        serde_json::from_str(&text).unwrap()
    })
}

const WITH_SETTINGS: &str = "
    const d = { settings: [{ id: 's1', kind: 'slider', label: 'Snow', min: 0, max: 100, step: 0.5, value: 40 }, { id: 's2', kind: 'choice', label: 'Scene', value: 'day', options: [{ label: 'Day', value: 'day' }, { label: 'Night', value: 'night' }] },
        { id: 's3', kind: 'color', label: 'Tint', value: '#ff8000', when: 's4' }, { id: 's4', kind: 'check', label: 'More', value: false }, { id: 's5', kind: 'title', label: 'Head' }],
        layers: [{ id: 'l1', type: 'shape', name: 'A', w: 10, h: 10, opacity: 100, color: '#ffffff', bind: { opacity: 's1', color: 's3' }, keys: { opacity: [{ t: 0, opacity: 5, e: 'linear' }] } },
            { id: 'l2', type: 'text', name: 'B', text: 'x', size: 20, color: '#000000', expose: true, showWhen: { setting: 's2', is: 'night' } }, { id: 'l3', type: 'shape', name: 'C', w: 5, h: 5, bind: { visible: 's4' } }] };
";

#[test]
fn settings_change_what_is_bound_to_them() {
    let of = said(&format!(
        "{WITH_SETTINGS} const p = play(d), see = () => [p.now(d.layers[0]).opacity, p.value(p.now(d.layers[0]), 'color'), p.shown(d.layers[1]), p.shown(d.layers[2])];
         const first = see(); p.applyProperties({{ s1: {{ value: 1000 }}, s2: {{ value: 'night' }}, s3: {{ value: '0 1 0' }}, s4: {{ value: 'true' }} }}); const then = see();
         p.applyProperties({{ s1: {{ value: 'nonsense' }}, l2_visible: {{ value: false }} }}); return [first, then, see()];"
    ));
    assert_eq!(of[0], json!([40, "#ff8000", false, false]), "a setting wins over keyframes");
    assert_eq!(of[1], json!([100, "#00ff00", true, true]), "kept within the limits of the field");
    assert_eq!(of[2], json!([40, "#00ff00", false, true]));
}

#[test]
fn what_a_setting_hides_code_does_not_show() {
    let of = said(&format!(
        "{WITH_SETTINGS} const p = play(d); p.scripts = {{ values: new Map([['l3', {{ visible: true, h: 9 }}]]), moves: () => false }};
         const hidden = p.shown(d.layers[2]); p.applyProperties({{ s4: {{ value: true }} }}); return [hidden, p.shown(d.layers[2]), p.now(d.layers[2]).h];"
    ));
    assert_eq!(of, json!([false, true, 9]));
}

#[test]
fn settings_are_written_as_wallpaper_engine_has_them() {
    let of = said(&format!("{WITH_SETTINGS} return [settingsOf(d), formatOf(d), formatOf({{ layers: [{{ id: 'l1', type: 'shape', name: 'A', expose: true }}] }})];"));
    let p = &of[0];
    assert_eq!((&p["s1"]["type"], &p["s1"]["max"], &p["s1"]["fraction"]), (&json!("slider"), &json!(100), &json!(true)));
    assert_eq!((&p["s2"]["type"], &p["s2"]["options"][1]["value"]), (&json!("combo"), &json!("night")));
    assert_eq!((&p["s3"]["value"], &p["s3"]["condition"]), (&json!("1 0.502 0"), &json!("s4.value")));
    assert_eq!((&p["s4"]["type"], &p["s5"]["type"], p["s5"].get("value")), (&json!("bool"), &json!("text"), None));
    assert!(p["l2_visible"].is_object() && p["l2_text"].is_object(), "those of the layers keep their names");
    assert_eq!((&of[1], &of[2]), (&json!(8), &json!(1)));
}

#[test]
fn a_setting_that_is_gone_leaves_nothing_behind() {
    let of = said(&format!(
        "{WITH_SETTINGS} d.settings = d.settings.filter(s => s.id === 's3'); tidySettings(d); const once = JSON.parse(JSON.stringify(d)); d.settings = []; tidySettings(d); return [once, d];"
    ));
    assert_eq!((&of[0]["layers"][0]["bind"], of[0]["settings"][0].get("when")), (&json!({"color": "s3"}), None));
    assert!(of[0]["layers"][1].get("showWhen").is_none() && of[0]["layers"][2].get("bind").is_none());
    assert!(of[1].get("settings").is_none() && of[1]["layers"][0].get("bind").is_none());
}
