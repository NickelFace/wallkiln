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

#[test]
fn keyframes_go_round_there_and_back_once_or_with_the_day() {
    let of = said(
        "const at = (loop, ...times) => times.map(t => +WallKilnPlayer.along(loop, t, 10, 6).toFixed(3));
         const p = play({ loop: 'mirror', length: 10 }, { editing: true }); p.at = 9; const way = []; for (let i = 0; i < 4; i++) { p.go(4, 10); way.push(+p.at.toFixed(3)); }
         return [at(undefined, 3, 13, 27), at('mirror', 3, 13, 27), at('once', 3, 13, 27), at('day', 3, 13, 27), way];",
    );
    assert_eq!(of, json!([[3, 3, 7], [3, 7, 7], [3, 10, 10], [2.5, 2.5, 2.5], [7, 3, 1, 5]]));
}

#[test]
fn a_step_stays_and_then_jumps_and_effects_have_keyframes() {
    let of = said(
        "const l = { id: 'l1', type: 'shape', name: 'A', w: 10, h: 10, radius: 0, keys: { blur: [{ t: 0, blur: 0, e: 'step' }, { t: 5, blur: 20, e: 'linear' }, { t: 10, blur: 40, e: 'linear' }] } };
         const p = play({ layers: [l] }), see = t => { p.at = t; return p.now(l).blur; };
         return [see(0), see(4.9), see(5), see(7.5), formatOf({ layers: [l] }), formatOf({ layers: [], loop: 'once' }), formatOf({ layers: [], loop: 'loop' }), p.keysRun()];",
    );
    assert_eq!(of, json!([0, 0, 20, 30, 8, 8, 1, true]));
}

#[test]
fn long_text_is_broken_and_cut() {
    // Each letter of the stand-in is 10 pixels wide.
    let of = said(
        "const l = { id: 'l1', type: 'text', name: 'A', size: 10, text: 'one two three four\\nabcdefghijklmnop' }, p = play({ layers: [l] });
         const lines = more => p.box({ ...l, ...more }).lines, plain = p.box(l), back = p.box({ ...l, back: true, backPad: 7 });
         return [lines({ wrap: 100 }), lines({ wrap: 100, maxLines: 2 }), lines({}), back.w - plain.w, back.h - plain.h, p.box({ ...l, leading: 200 }).h / plain.h];",
    );
    assert_eq!(of[0], json!(["one two", "three four", "abcdefghij", "klmnop"]));
    assert_eq!(of[1], json!(["one two", "three fou…"]));
    assert_eq!(of[2], json!(["one two three four", "abcdefghijklmnop"]));
    assert_eq!((&of[3], &of[4], &of[5]), (&json!(14), &json!(14), &json!(2)));
}

#[test]
fn a_layer_keeps_its_distance_to_the_edge_of_any_screen() {
    let of = said(
        "const l = { id: 'l1', type: 'shape', name: 'A', w: 100, h: 100, x: 1800, y: 100, anchor: 'top-right' }, p = play({ layers: [l] });
         return [[3840, 1080], [1080, 1920], [1920, 1080]].map(([w, h]) => {
             p.canvas.width = w; p.canvas.height = h; p.draw(1000); const at = p.place(l);
             return [Math.round(w / p.scale - (at.x + p.left / p.scale)), Math.round(at.y + p.top / p.scale)]; });",
    );
    assert_eq!(of, json!([[120, 100], [120, 100], [120, 100]]));
}

#[test]
fn what_the_media_player_plays_is_shown() {
    let of = said(
        "const text = { id: 'l1', type: 'text', name: 'A', size: 10, text: '{title} by {artist} {other}' }, disc = { id: 'l2', type: 'shape', name: 'B', w: 5, h: 5, whenPlaying: true };
         const d = { layers: [text, disc] }, p = play(d), before = [p.lines(text), p.shown(disc)];
         p.hearMedia('Properties', { title: 'Song', artist: 'Somebody', albumTitle: 'Disc' }); p.hearMedia('Playback', { state: 1 }); p.hearMedia('Timeline', { position: 12, duration: 200 });
         return [before, [p.lines(text), p.shown(disc)], p.playingNow(), [d, { layers: [{ id: 'l1', type: 'text', text: 'plain' }] }, { layers: [], code: 'function mediaChanged() {}' }].map(d => [WallKilnPlayer.usesMedia(d), formatOf(d)])];",
    );
    assert_eq!(of[0], json!([[" by  {other}"], false]));
    assert_eq!(of[1], json!([["Song by Somebody {other}"], true]));
    assert_eq!((&of[2]["album"], &of[2]["position"], &of[2]["playing"]), (&json!("Disc"), &json!(12), &json!(true)));
    assert_eq!(of[3], json!([[true, 8], [false, 1], [true, 8]]));
}

#[test]
fn copies_of_code_are_drawn_in_front_of_their_layer() {
    let of = said(
        "const d = { layers: [{ id: 'l1', type: 'shape', name: 'A', w: 5, h: 5, x: 1 }, { id: 'l2', type: 'shape', name: 'B', w: 5, h: 5 }] }, p = play(d);
         p.scripts = Object.assign(Object.create(WallKilnScripts.prototype), { player: p, values: new Map(), copies: [], say() {} });
         p.scripts.heard({ copies: [{ id: 'copy-1', of: 'l1' }, { id: 'copy-2', of: 'none' }, { id: '__proto__', of: 'l1' }], set: { 'copy-1': { x: 50 } } });
         const first = p.layers.map(l => [l.id, p.now(l).x ?? 0]); p.user.l1_visible = false; const hidden = p.layers.map(l => p.shown(l));
         p.scripts.heard({ copies: [{ gone: 'copy-1' }] }); return [first, hidden, p.layers.length];",
    );
    assert_eq!(of, json!([[["l1", 1], ["copy-1", 50], ["l2", 0]], [false, false, true], 2]));
}

const WITH_EFFECTS: &str = "
    const d = { layers: [{ id: 'l1', type: 'image', name: 'A', w: 100, h: 100, effects: [{ id: 'e1', kind: 'ripple', on: true, amount: 10 }, { id: 'e2', kind: 'tint', on: true, color: '#ff0000' }, { id: 'e3', kind: 'later', on: true }],
        keys: { 'fx e1': [{ t: 0, amount: 0, e: 'linear' }, { t: 10, amount: 100 }] }, bind: { 'fx e2 color': 's1' } }], length: 20,
        settings: [{ id: 's1', kind: 'color', label: 'C', value: '#00ff00' }] };
";

#[test]
fn values_of_effects_come_from_keyframes_settings_and_code() {
    let of = said(&format!(
        "{WITH_EFFECTS} const p = play(d), fx = () => WallKilnEffects.of(p.now(d.layers[0])); p.at = 5; const first = fx();
         p.scripts = {{ values: new Map([['l1', {{ 'fx e1 speed': 77 }}]]), moves: () => false }}; const then = fx();
         return [first.length, first[0].amount, first[0].size, first[1].color, then[0].speed, d.layers[0].effects[0].amount, formatOf(d)];"
    ));
    assert_eq!(of, json!([2, 50, 60, "#00ff00", 77, 10, 9]), "an unknown effect is left out and the design stays as it was");
}

#[test]
fn values_of_effects_keep_to_their_limits() {
    let of = said(
        "const good = WallKilnEffects.good; return [good('ripple', 'amount', 1e6), good('ripple', 'nothing', 1) === undefined, good('tint', 'color', 'red') === undefined, good('blend', 'how', 'screen'), good('blend', 'how', 'x') === undefined,
            good('constructor', 'of', 1) === undefined, WallKilnEffects.of({ effects: Array(20).fill({ id: 'e1', kind: 'tint' }) }).length, WallKilnEffects.of({ effects: [{ id: 'e1', kind: 'tint', on: false }] }).length,
            FX.flatMap(g => g[1]).length === Object.keys(WallKilnEffects.KINDS).length, Object.values(WallKilnEffects.KINDS).every(k => Object.keys(k.of).every(n => FX_FIELDS[n]))];",
    );
    assert_eq!(of, json!([120, true, true, "screen", true, true, 8, 0, true, true]));
}

#[test]
fn a_path_is_followed_from_end_to_end() {
    let of = said(
        "const r = v => Math.round(v), see = q => [r(q.x), r(q.y), r(q.rot * 180 / Math.PI)], form = i => new WallKilnWay(WAYS[i][5], WAYS[i][4], WAYS[i][2], WAYS[i][3]), line = form(2), circle = form(0);
         return [[0, 0.5, 1, 1.25].map(t => see(line.at(t))), r(line.long), Math.abs(circle.long - Math.PI * 600) < 3, [0.25, 0.5, 0.75, 1.5].map(t => see(circle.at(t)).slice(0, 2)),
            new WallKilnWay([], true, 10, 10).at(0.5), new WallKilnWay('x', true, 10, 10).long, new WallKilnWay([{ x: 'a' }, { y: null }], false, 10, 10).at(1).x];",
    );
    assert_eq!(of[0], json!([[-500, 0, 0], [0, 0, 0], [500, 0, 0], [-250, 0, 0]]));
    assert_eq!((&of[1], &of[2]), (&json!(1000), &json!(true)));
    assert_eq!(of[3], json!([[-300, 0], [0, -300], [300, 0], [0, -300]]), "clockwise from the bottom");
    assert_eq!((&of[4]["x"], &of[5], &of[6]), (&json!(0), &json!(0), &json!(0)), "damaged points do no harm");
}

const WITH_PATHS: &str = "
    const d = { layers: [{ id: 'l1', type: 'path', name: 'P', x: 960, y: 540, w: 1000, h: 4, rot: 90, points: WAYS[2][5], closed: false }, { id: 'l2', type: 'shape', name: 'S', x: 5, y: 5, w: 10, h: 10, way: 'l1', wayAt: 50, waySpeed: 100, wayTurn: true },
        { id: 'l3', type: 'text', name: 'T', text: 'abc', size: 20, x: 0, y: 0, curve: 'l1', curveAt: 50 }, { id: 'l4', type: 'particles', kind: 'own', w: 100, h: 100, from: 'path', fromPath: 'l1', onDeath: 'l5' }, { id: 'l5', type: 'particles', kind: 'own', w: 100, h: 100 }] };
";

#[test]
fn layers_go_along_a_path_that_may_go_away() {
    let of = said(&format!(
        "{WITH_PATHS} const p = play(d), see = () => {{ const q = p.place(d.layers[1]); return [q.x, q.y, q.rot * 180 / Math.PI].map(Math.round); }}; const first = see(); p.time = 2; const then = see(); d.layers[1].wayTurn = false; const upright = see()[2];
         const wide = p.box(d.layers[2]).w, format = formatOf(d); d.layers.shift(); tidyWays(d); const once = JSON.parse(JSON.stringify(d.layers)); d.layers.pop(); tidyWays(d);
         return [first, then, upright, wide, format, once, d.layers[2].onDeath === undefined, play(d).place(d.layers[0]).x];"
    ));
    assert_eq!((&of[0], &of[1]), (&json!([960, 540, 90]), &json!([960, 740, 90])), "a line turned to go down");
    assert_eq!((&of[2], &of[3], &of[4]), (&json!(0), &json!(1030), &json!(10)));
    assert!(of[5][0].get("way").is_none() && of[5][0].get("waySpeed").is_none() && of[5][1].get("curve").is_none(), "{of}");
    assert_eq!((&of[5][2]["from"], &of[5][2]["onDeath"], &of[6], &of[7]), (&json!("all"), &json!("l5"), &json!(true), &json!(5)));
}

#[test]
fn particles_live_as_they_are_told() {
    let of = said(
        "const l = { id: 'l1', type: 'particles', kind: 'own', w: 1000, h: 1000, count: 100, life: 2, flow: 50, spread: 0, dir: 90, color: '#000000', vary: 0, fade: false }, next = { ...l, id: 'l2', life: 1 };
         const rnd = (i, s) => { const v = Math.sin(i * 127.1 + s * 311.7) * 43758.5453; return v - Math.floor(v); };
         const at = (more, time) => { const p = play({ layers: [{ ...l, ...more }, next] }); p.time = time; const all = []; let fill = ''; const g = { save() {}, restore() {}, beginPath() {}, moveTo() {}, lineTo() {}, stroke() {}, fill() {}, arc: (x, y, r) => all.push([Math.round(x), Math.round(y), +r.toFixed(3), fill]), set fillStyle(v) { fill = v; }, set strokeStyle(v) {} };
            WallKilnParticles.draw(p, g, p.layers[0], 100, rnd, (x, y) => [x, y], 1); return all; };
         const half = at({ wait: 2 }, 100).length, move = (more, t) => WallKilnParticles.move(WallKilnParticles.of(play({}), { ...l, ...more }), 3, t, 0, 0, rnd).map(Math.round);
         return [at({}, 7).length, at({ burst: true }, 0).length, at({ burst: true, wait: 1 }, 2.5).length, half > 30 && half < 70, at({ burst: true, tints: 3, tint2: '#ff0000', tint3: '#0000ff' }, 1)[0][3], at({ burst: true, onDeath: 'l2', deathCount: 3, wait: 3 }, 2.5).length,
            move({}, 2), move({ slow: 100 }, 1000), move({ fall: 100, floor: 'stop' }, 9)[1], move({ fall: 100, floor: 'bounce' }, 3.2)[1] < 1000, at({ onBass: 100 }, 5).length, WallKilnParticles.move(WallKilnParticles.of(play({}), l), 3, 1.7, 0, 0, rnd)[0]];",
    );
    assert_eq!((&of[0], &of[1], &of[2], &of[3]), (&json!(100), &json!(100), &json!(0), &json!(true)));
    assert_eq!(
        (&of[4], &of[5]),
        (&json!("rgb(255,0,0)"), &json!(300)),
        "the second colour in the middle of a life; three for each that died"
    );
    assert_eq!((&of[6], &of[7]), (&json!([300, 0]), &json!([38, 0])));
    assert_eq!((&of[8], &of[9], &of[10]), (&json!(1000), &json!(true), &json!(0)));
}

/// Runs a layer of music with stand-ins for the audio elements: `sounds` has them all.
const MUSIC: &str = "
    let clock = 1000; performance.now = () => clock; globalThis.setInterval = () => 7; globalThis.clearInterval = () => {};
    const sounds = []; globalThis.Audio = class { constructor(url) { this.name = url.slice(7); this.duration = 20; this.currentTime = 0; this.paused = true; this.ended = false; this.volume = 1; sounds.push(this); }
        play() { this.paused = false; return { catch() {} }; } pause() { this.paused = true; } removeAttribute() { this.gone = true; } load() {} };
    const layer = more => ({ id: 'l1', type: 'music', name: 'M', visible: true, files: ['a.ogg', 'b.ogg', 'c.ogg'], volume: 50, order: 'round', overlap: 2, duck: false, ...more });
    const go = (p, seconds) => { for (let i = 0; i < Math.round(seconds * 10); i++) { clock += 100; for (const s of sounds) if (!s.paused) { s.currentTime = Math.min(s.duration, s.currentTime + 0.1); if (s.currentTime >= s.duration - 1e-6) { s.ended = true; s.paused = true; } } p.stepMusic(); } };
    const heard = () => sounds.filter(s => !s.paused && !s.gone).map(s => [s.name, Math.round(s.volume * 100)]);
";

#[test]
fn music_goes_from_file_to_file() {
    let of = said(&format!(
        "{MUSIC} const p = play({{ layers: [layer()] }}, {{}}), out = []; go(p, 3); out.push(heard()); go(p, 16); out.push(heard()); go(p, 2); out.push(heard());
         p.setPaused(true); out.push(heard()); const at = sounds[1].currentTime; p.setPaused(false); go(p, 3); out.push(heard(), sounds[1].currentTime > at);
         p.setLeads(false); go(p, 0.1); out.push(sounds[1].muted, heard().length); p.set({{ ...p.design, layers: [] }}); out.push(sounds.every(s => s.gone), p.beat); return out;"
    ));
    assert_eq!(of[0], json!([["a.ogg", 50]]));
    // Half way: both are heard, together as loud as one.
    assert_eq!(of[1].as_array().unwrap().len(), 2, "{of}");
    assert_eq!(of[2], json!([["b.ogg", 50]]));
    assert_eq!(of[3], json!([]));
    assert_eq!((&of[4], &of[5]), (&json!([["b.ogg", 50]]), &json!(true)));
    assert_eq!((&of[6], &of[7], &of[8], &of[9]), (&json!(true), &json!(1), &json!(true), &json!(0)));
}

#[test]
fn music_plays_once_or_mixed_and_skips_what_is_broken() {
    let of = said(&format!(
        "{MUSIC} const once = play({{ layers: [layer({{ order: 'once', files: ['a.ogg', 'b.ogg'] }})] }}, {{}}); go(once, 60); const played = sounds.map(s => s.name), after = heard();
         sounds.length = 0; const mixed = play({{ layers: [layer({{ order: 'mixed' }})] }}, {{}}); go(mixed, 100); const row = sounds.map(s => s.name);
         sounds.length = 0; const broken = play({{ layers: [layer()] }}, {{}}); go(broken, 1); sounds[0].onerror(); go(broken, 1); const next = heard()[0][0];
         for (const s of [...sounds]) if (s.onerror) s.onerror(); go(broken, 1); for (const s of [...sounds]) if (s.onerror) s.onerror(); go(broken, 5);
         return [played, after, row.slice(0, 3).sort(), row.some((n, i) => i && n === row[i - 1]), next, heard(), sounds.length];"
    ));
    assert_eq!((&of[0], &of[1]), (&json!(["a.ogg", "b.ogg"]), &json!([])));
    assert_eq!((&of[2], &of[3]), (&json!(["a.ogg", "b.ogg", "c.ogg"]), &json!(false)));
    assert_eq!((&of[4], &of[5], &of[6]), (&json!("b.ogg"), &json!([]), &json!(3)));
}

#[test]
fn music_gives_way_and_is_silent_in_the_editor() {
    let of = said(&format!(
        "{MUSIC} const p = play({{ layers: [layer({{ duck: true }})] }}, {{}}), out = [WallKilnPlayer.usesMedia(p.design), formatOf(p.design), tracks(p.design.layers[0]).map(t => t[0])]; go(p, 3);
         p.track.playing = true; go(p, 3); out.push(heard()); p.track.playing = false; go(p, 3); out.push(heard());
         p.applyProperties({{ l1_volume: {{ value: 20 }} }}); go(p, 0.2); out.push(heard()); p.applyProperties({{ l1_visible: {{ value: false }} }}); go(p, 3); out.push(heard());
         sounds.length = 0; const e = play({{ layers: [layer({{ duck: true }})] }}, {{ editing: true }}); out.push(e.beat, sounds.length); e.listen('l1', 'b.ogg'); go(e, 3); out.push(heard()); e.listen(null); out.push(heard(), e.beat);
         const m = p.music.get('l1'); p.user = {{}}; m.ask('next'); go(p, 4); out.push(heard()); m.ask('stop'); go(p, 3); out.push(heard()); return out;"
    ));
    assert_eq!((&of[0], &of[1], &of[2]), (&json!(true), &json!(12), &json!(["volume"])));
    assert_eq!((&of[3], &of[4]), (&json!([]), &json!([["a.ogg", 50]])));
    assert_eq!((&of[5], &of[6]), (&json!([["a.ogg", 20]]), &json!([])));
    assert_eq!((&of[7], &of[8], &of[9]), (&json!(0), &json!(0), &json!([["b.ogg", 50]])));
    assert_eq!((&of[10], &of[11]), (&json!([]), &json!(0)));
    assert_eq!((&of[12], &of[13]), (&json!([["b.ogg", 50]]), &json!([])));
}

#[test]
fn the_export_says_what_a_scene_loses() {
    let source = include_str!("../../editor/export.js").replace("'use strict';", "");
    let of = said(&format!(
        "{source}; const l = (id, type, more) => ({{ id, type, name: id, w: 9, h: 9, size: 9, text: 'x', ...more }});
         globalThis.design = {{ width: 1920, height: 1080, code: 'x', layers: [l('a', 'shape', {{ anim: 'float' }}), l('b', 'clock'), l('c', 'text', {{ text: '{{title}}' }}),
             l('d', 'shape', {{ visible: false }}), l('e', 'image', {{ keys: {{ rot: [{{ t: 0, rot: 1 }}] }}, hover: 'grow' }}), l('f', 'particles', {{ kind: 'snow', flow: 100, grain: 50 }}),
             l('g', 'shape', {{ dayOn: true, dayFrom: 20, dayTo: 6 }}), l('h', 'shape', {{ hover: 'show' }}), l('i', 'canvas'),
             l('j', 'shape', {{ effects: [{{ id: 'e1', kind: 'shader', code: 'vec4 paint(vec2 uv) {{ return at(uv) * bass; }}' }}, {{ id: 'e2', kind: 'spin', speed: 0 }}] }}),
             l('k', 'shape', {{ effects: [{{ id: 'e1', kind: 'shader', code: 'vec4 paint(vec2 uv) {{ return at(uv); }}' }}] }})] }};
         globalThis.player = play(design, {{ editing: true, hour: 12 }}); const p = scenePlan(), snow = particlesOf(design.layers[5]);
         return [p.goes.map(l => l.id), p.out.map(o => o[0]), p.still, [snow.flow, snow.dir]];"
    ));
    assert_eq!(of[0], json!(["a", "e", "f", "j", "k"]), "what is hidden is not spoken of");
    assert_eq!(of[1], json!(["b", "c", "g", "h", "i", "Code of the wallpaper"]));
    assert_eq!(of[2], json!([["e", "keyframes, reaction to the mouse"], ["j", "movement of effects, reaction to sound"]]));
    assert_eq!(of[3], json!([50, 180]), "twice as fast as the ready-made snow");
}

#[test]
fn drawings_shaders_and_keys_need_the_newest_format() {
    let of = said(
        "const f = l => formatOf({ layers: [{ id: 'l1', type: 'shape', ...l }] });
         return [f({ type: 'canvas' }), f({ effects: [{ id: 'e1', kind: 'shader' }] }), f({ code: 'function keyDown(k) {}' }), f({ code: 'if (input.isDown(\"KeyA\")) {}' }), f({ effects: [{ id: 'e1', kind: 'tint' }] }),
             /vec4 paint/.test(WallKilnEffects.source('shader')), WallKilnEffects.source('shader', 'vec2  bend (vec2 uv) { return uv; }').includes('at(uv + bend(uv)')];",
    );
    assert_eq!(of, json!([13, 13, 13, 13, 9, true, true]));
}

#[test]
fn rain_and_clouds_need_their_own_format_and_stand_still_in_a_scene() {
    let source = include_str!("../../editor/export.js").replace("'use strict';", "");
    let of = said(&format!(
        "{source}; const l = (id, kind) => ({{ id, type: 'image', name: id, w: 9, h: 9, effects: [{{ id: 'e1', kind }}] }});
         globalThis.design = {{ width: 1920, height: 1080, layers: [l('rain', 'drops'), l('sky', 'drift'), l('near', 'depth')] }};
         globalThis.player = play(design, {{ editing: true, hour: 12 }});
         return [design.layers.map(x => formatOf({{ layers: [x] }})), scenePlan().still, player.flows(design.layers[0]), player.flows(design.layers[1])];"
    ));
    assert_eq!(of[0], json!([15, 15, 9]));
    assert_eq!(of[1], json!([["rain", "movement of effects"], ["sky", "movement of effects"], ["near", "reaction to the mouse"]]));
    assert_eq!((&of[2], &of[3]), (&json!(true), &json!(true)));
}
