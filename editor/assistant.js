// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// assistant.js — changes to a design that an AI assistant asks for over MCP
// (src/mcp). It runs inside WallKiln, not in a page, after player.js and
// kinds.js, so that the assistant has the layers and defaults of the editor.
'use strict';
const pairs = (...names) => names.map(n => [n]);
const CHOICES = {
    anim: ANIMS, blend: BLENDS, warp: WARPS, clip: CLIPS, hover: HOVERS, click: CLICKS, order: ORDERS, from: FROMS, floor: FLOORS, cells: CELLS, tints: TINTS, weight: [[100], [300], [400], [600], [800]],
    fit: pairs('cover', 'contain', 'stretch'), gradient: pairs('none', 'linear', 'radial'), shape: pairs('rect', 'ellipse'), form: FORMS, material: MATERIALS, align: pairs('left', 'center', 'right'), anchor: ANCHORS,
};
const KINDS = { particles: pairs('snow', 'rain', 'stars', 'fireflies', 'dust', 'bubbles', 'own'), sound: pairs('bars', 'mirror', 'ring', 'wave'), lamp: LAMPS };
// What the sliders of the editor allow (fields.js). A huge count or blur would stop the computer.
const LIMITS = {
    x: [-16384, 16384], y: [-16384, 16384], w: [1, 16384], h: [1, 16384], rot: [-36000, 36000], opacity: [0, 100], speed: [0, 1000], amount: [0, 1000], parallax: [-100, 100], bass: [0, 200],
    blur: [0, 80], glow: [0, 120], bright: [0, 200], contrast: [0, 200], saturate: [0, 200], hue: [-180, 180], clipSoft: [0, 200], warpAmount: [0, 120], warpSize: [10, 1000], warpSpeed: [0, 200],
    dayFrom: [0, 24], dayTo: [0, 24], daySoft: [0, 240], radius: [0, 8192], volume: [0, 100], overlap: [0, 30], rate: [10, 300], size: [8, 2000], spacing: [-20, 100], stroke: [0, 60], angle: [0, 360],
    count: [5, 800], grain: [5, 200], flow: [0, 200], pull: [-100, 100], dir: [-180, 180], spread: [0, 360], life: [1, 30], fall: [-100, 100], turn: [0, 200], thickness: [5, 100], gain: [10, 300],
    wrap: [0, 16384], maxLines: [0, 100], leading: [50, 300], backOpacity: [0, 100], backPad: [0, 400], backRadius: [0, 400],
    wayAt: [0, 100], waySpeed: [-5000, 5000], curveAt: [0, 100], curveSpeed: [-5000, 5000], dash: [0, 400], vary: [0, 100], slow: [0, 100], swirl: [0, 400], sizeEnd: [0, 500], trail: [0, 3000], wait: [0, 60], onBass: [0, 100], deathCount: [1, 40],
    power: [0, 400], high: [1, 5000], halo: [0, 100], coverFade: [0, 10000], cols: [1, 64], rows: [1, 64], row: [0, 63], frame: [0, 1e6], fps: [0, 60],
    z: [-16384, 16384], rotX: [-36000, 36000], rotY: [-36000, 36000], spinX: [-720, 720], spinY: [-720, 720], lens: [5, 60], act: [0, 64], actSpeed: [0, 400], metal: [0, 100], rough: [0, 100], emit: [0, 300],
    light: [0, 400], lightDir: [-180, 180], lightHigh: [-90, 90], ambient: [0, 300], rim: [0, 300],
};
const ABOUT = {
    x: 'middle of the layer, pixels from the left', y: 'middle of the layer, pixels from the top', w: 'width', h: 'height', rot: 'degrees', size: 'height of the letters in pixels',
    asset: 'file name that add_file returned', fontAsset: 'own font: file name that add_file returned', clipAsset: 'for clip "picture": file name that add_file returned', mask: 'PNG whose opaque parts say where blur, warp and colours act',
    anim: 'ready-made motion', speed: 'of anim', amount: 'strength of anim', parallax: 'moves with the mouse', bass: 'grows with the bass of the music that is playing', bright: 'percent', contrast: 'percent', saturate: 'percent', hue: 'degrees',
    clip: 'cut the layer to a form', clipSoft: 'soft edge', clipOut: 'cut the form out instead', clipLight: 'bright parts of clipAsset stay instead of opaque ones', warp: 'bends the layer, moving', glow: 'light or shadow around it', glowColor: 'of glow',
    hover: 'when the mouse is over the layer', click: 'when it is clicked', clickTarget: 'for click "toggle": id of the layer to show or hide; empty for itself', dayOn: 'seen only between dayFrom and dayTo (hours)', daySoft: 'minutes it takes to come and go',
    code: 'JavaScript of this layer, without network or files. Events: init(), update(seconds), cursorClick(p), cursorDown(p), cursorUp(p) (the button went down on the layer, and up again wherever the mouse is: for dragging), cursorEnter(p), cursorLeave(p), cursorMove(p), keyDown(k) and keyUp(k) (k.code such as ArrowLeft; after a click on the desktop; also input.isDown(code)). A layer of the type canvas is drawn by its function draw(g, width, height), where g is an empty 2D canvas each time; return false keeps the last picture. It has thisLayer (read and set ' + Object.keys(WallKilnScripts.FIELDS).join(', ') + '; null gives the value of the design back), thisScene.copyLayer(layer) and removeLayer(copy) (at most 200 copies), settings.s1 (and settingsChanged()), storage.get(name, other) and storage.set(name, value) (kept until the next start), engine.media (title, artist, album, playing, position, duration, color; and mediaChanged()), thisScene.getLayer(name or id), thisScene.width, thisScene.height, engine.runtime, engine.frametime, engine.timeOfDay (0 to 1), engine.bass, engine.audio (64 values), engine.playSound(file, volume 0 to 100) for a file listed in sounds of the design, input.cursorWorldPosition, shared, console.log. design_picture shows its errors',
    bind: 'values that settings of the wallpaper give, such as {"opacity": "s1"}; see settings of change_design', showWhen: 'seen only while a setting of the kind choice says so: {"setting": "s2", "is": "night"}',
    effects: 'a list that acts from the first to the last, such as [{"kind": "ripple", "amount": 8}]; mask is a PNG whose opaque parts say where; see effects of layer_reference', only: 'an effects layer acts only on the layers of its group',
    power: 'percent', high: 'how far the lamp is above the picture, pixels', halo: 'percent: how much of the lamp itself is seen', toMouse: 'the lamp follows the mouse',
    points: 'of a path: x and y from -0.5 to 0.5 in the box of the layer; ix, iy and ox, oy are the bezier handles before and after it, relative to the point', way: 'id of a path layer: this layer goes along it', wayAt: 'percent of the path where it begins; can have keyframes', waySpeed: 'pixels a second', wayTurn: 'turned as the path is',
    curve: 'id of a path layer: the text is written along its form, around x and y of this layer; give it the x and y of the path to lie on it', curveAt: 'percent of the path where the text is, by align', curveSpeed: 'pixels a second',
    fromPath: 'for from "path": id of a path layer', fromAsset: 'for from "picture": its opaque parts', burst: 'all are born at once', wait: 'seconds between two lives', vary: 'percent: how much the speeds differ', slow: 'air that slows them down', swirl: 'pixels they wander', sizeEnd: 'percent of the size at birth', tints: 'how many colours over a life: color, tint2, tint3', trail: 'milliseconds of a tail',
    floor: 'at the lower edge of the layer', cells: 'the picture is a sheet of cols x rows: frames over a life, or any one', onBass: 'percent: how much being born depends on the bass', onDeath: 'id of another particles layer of the kind own: where one dies, some of those are born', deathCount: 'how many for each',
    expose: 'people can hide it and change its colour and text in the settings of the wallpaper', locked: 'cannot be moved by hand in the editor', color2: 'second colour, of gradient or the second hand', clear: 'the gradient fades to nothing', fill: 'false: only the outline (stroke)',
    format: 'HH H hh h mm ss A, dddd ddd D DD, MMMM MMM MM M, YYYY YY, [plain text]; dates day, month, year unless asked otherwise, such as D MMMM YYYY', count: 'how many', grain: 'size of a particle', flow: 'speed of the particles',
    kind: 'what it looks like', pull: 'particles go to the mouse, or away when below 0', from: 'kind "own": where they start', dir: 'kind "own": direction, 0 is up', spread: 'kind "own": degrees', life: 'kind "own": seconds', fall: 'kind "own": gravity', turn: 'kind "own"', fade: 'kind "own"',
    wrap: 'width in pixels at which lines are broken; 0 breaks them only where the text does', maxLines: 'more lines are cut off with …; 0 for all', leading: 'height of a line, percent', back: 'a plate behind the text',
    cover: 'a picture that shows the cover of the music that is playing; asset is shown without one', coverFade: 'ms until a new cover has come', whenPlaying: 'seen only while a media player plays',
    text: 'the text; {title}, {artist} and {album} in it are those of the music that is playing',
    anchor: 'on a screen of another shape the layer keeps its distance to this edge or corner', pixel: 'sharp pixels: pixel art grows without blurring; best when the wallpaper grows by a whole number, such as 640 x 360 on 1920 x 1080',
    flip: 'turns the picture left to right', cols: 'a sheet of frames: cells across; the layer shows one cell', rows: 'a sheet of frames: rows of cells, one for each motion',
    row: 'which row of the sheet plays', frame: 'which cell of the row is shown when fps is 0', fps: 'frames a second; the row plays in a loop',
    sortY: 'among neighbouring layers that have it, the one whose bottom is lower on the screen is drawn in front, as in a view from above',
    form: 'a ready-made form, used when there is no asset (a GLB file added with add_file)', z: 'towards the viewer, pixels; farther away below 0', rotX: 'degrees: tilts the top towards the viewer', rotY: 'degrees: turns around the upright line', spinX: 'degrees a second', spinY: 'degrees a second',
    lens: 'degrees the eye sees; more is a stronger perspective', act: 'which motion of the file plays, from 1; 0 for none', actSpeed: 'percent', material: '"file": as in the GLB, tinted with color (white leaves it as it is); "own": color, metal and rough of the layer', metal: 'percent', rough: 'percent; 0 is a mirror',
    emit: 'percent: shines by itself', light: 'percent: strength of the light', lightDir: 'degrees: -90 from the left, 0 from the viewer, 90 from the right', lightHigh: 'degrees: 90 from above', ambient: 'percent: light from all around', rim: 'percent: light on the edge',
    files: 'the music, one file after another: OGG, MP3 or WAV file names that add_file returned; only music that may be passed on, if the wallpaper is', order: '"round": over again, "mixed": in a chance order, "once"', overlap: 'seconds in which one file goes and the next one comes', duck: 'silent while a media player of the user plays',
    volume: 'percent; heard only when the user turned sound on', rate: 'percent', gain: 'height of the bars', name: 'shown in the list of layers', visible: 'false: hidden until a click shows it', radius: 'of the corners',
};

// Every field of a type with its default.
function fieldsOf(type) {
    const { anchor, cover, coverFade, whenPlaying, ...plate } = PLAIN, own = TYPES[type]; if (own && !hasPlace({ type })) return { name: own.name, ...own.make, ...commonOf(type), code: '', expose: false, bind: {}, showWhen: null, locked: false };
    if (!own) throw Error('there is no layer type "' + type + '"; the types are ' + Object.keys(TYPES).join(', '));
    const files = { image: { asset: '', ...SHEET, pixel: false, flip: false, cover, coverFade }, video: { asset: '' }, particles: { asset: '', ...OWN, cols: 1, rows: 1 }, model: { asset: '' } }[type] || {}, letters = own.make.font ? { fontAsset: '', ...plate, ...CURVE } : {}, along = type === 'path' ? {} : ALONG;
    const box = own.make.font ? {} : { w: 1920, h: 1080 };
    return { name: own.name, x: 960, y: 540, ...box, ...own.make, ...files, ...letters, ...along, ...COMMON, clipAsset: '', clipLight: false, mask: '', code: '', expose: false, effects: [], bind: {}, showWhen: null, anchor, whenPlaying, locked: false, sortY: false };
}
const choicesOf = (type, key) => key === 'kind' ? KINDS[type] : key === 'shape' && type !== 'shape' ? null : CHOICES[key];
const FILES = ['asset', 'fontAsset', 'clipAsset', 'mask', 'fromAsset', 'way', 'curve', 'fromPath', 'onDeath'];

function reference(type) {
    const one = t => Object.fromEntries(Object.entries(fieldsOf(t)).map(([k, v]) => {
        const f = { default: v }, c = choicesOf(t, k);
        if (c) f.one_of = c.map(x => x[0]); else if (LIMITS[k]) f.range = LIMITS[k];
        if (ABOUT[k]) f.about = ABOUT[k];
        return [k, f];
    }));
    if (type) return { type, fields: one(type), effects: effectsHelp(), keyframe_tracks: tracksOf({ type, ...fieldsOf(type) }) };
    // All of them: what they share only once. Music is heard and not seen, and has little of it.
    const seenTypes = Object.keys(TYPES).filter(t => hasPlace({ type: t })), shared = Object.keys(fieldsOf('shape')).filter(k => seenTypes.every(t => k in fieldsOf(t) && k !== 'name' && JSON.stringify(one(t)[k]) === JSON.stringify(one('shape')[k])));
    const pick = (o, yes) => Object.fromEntries(Object.entries(o).filter(([k]) => shared.includes(k) === yes));
    return { every_layer: pick(one('shape'), true), types: { ...Object.fromEntries(seenTypes.map(t => [t, pick(one(t), false)])), music: { only: one('music') } },
        keyframe_tracks: { place: ['x', 'y'], size: 'size for text and clock, w and h for the others', rot: ['rot'], opacity: ['opacity'], color: ['color'], tilt: 'rotX and rotY, only of model', depth: 'z, only of model',
            'fx e1': 'the numbers and colours of the effect with the id e1', blur: ['blur'], glow: ['glow'], tone: ['bright', 'contrast', 'saturate', 'hue'], warp: ['warpAmount'], radius: 'radius, of image, video and shape', count: 'count, only of particles', volume: 'volume, only of video and music' }, eases: EASES.map(e => e[0]), effects: effectsHelp(), samples: samples() };
}
const samples = () => TEMPLATES.filter(t => t[1]).map(t => t[0]);

function checked(type, key, v) {
    const all = fieldsOf(type);
    if (!(key in all)) throw Error('a ' + type + ' layer has no field "' + key + '"; its fields are ' + Object.keys(all).join(', '));
    const c = choicesOf(type, key), was = all[key];
    if (c) { if (!c.some(x => x[0] === v)) throw Error(key + ' is one of ' + c.map(x => JSON.stringify(x[0])).join(', ')); return v; }
    if (typeof was === 'number') {
        const [low, high] = LIMITS[key] || [-1e5, 1e5];
        if (typeof v !== 'number' || !isFinite(v) || v < low || v > high) throw Error(key + ' is a number from ' + low + ' to ' + high);
        return v;
    }
    if (typeof was === 'boolean') { if (typeof v !== 'boolean') throw Error(key + ' is true or false'); return v; }
    if (key === 'code') return codeOf(v);
    if (key === 'effects') return ownEffects(v);
    if (key === 'files') {
        if (!Array.isArray(v) || !v.length || v.length > WallKilnMusic.MOST || !v.every(s => typeof s === 'string' && /\.(ogg|mp3|wav)$/i.test(s))) throw Error('files is a list of 1 to ' + WallKilnMusic.MOST + ' music files (OGG, MP3 or WAV) added with add_file');
        return [...new Set(v)];
    }
    if (key === 'points') {
        if (!Array.isArray(v) || v.length < 2 || v.length > WallKilnWay.MOST) throw Error('points is a list of 2 to ' + WallKilnWay.MOST + ' like {"x": -0.5, "y": 0, "ix": 0, "iy": 0, "ox": 0.2, "oy": 0}');
        return v.map(p => Object.fromEntries(['x', 'y', 'ix', 'iy', 'ox', 'oy'].map(n => { const x = p && p[n] === undefined && n.length === 2 ? 0 : p && p[n]; if (typeof x !== 'number' || !isFinite(x) || Math.abs(x) > 100) throw Error(n + ' of a point is a number: a part of the width or height of the layer, 0 is its middle'); return [n, x]; })));
    }
    if (key === 'bind') {
        if (!v || typeof v !== 'object' || Array.isArray(v)) throw Error('bind is like {"opacity": "s1"}: a field and the id of a setting');
        for (const [k, id] of Object.entries(v)) if (typeof id !== 'string' || !(k in WallKilnScripts.BINDS || /^fx e\d+ \w+$/.test(k))) throw Error('"' + k + '" cannot be bound; these can: ' + Object.keys(WallKilnScripts.BINDS).join(', '));
        return v;
    }
    if (key === 'showWhen') { if (v !== null && !(v && typeof v.setting === 'string' && typeof v.is === 'string')) throw Error('showWhen is null or {"setting": id of a choice, "is": one of its values}'); return v; }
    if (typeof v !== 'string' || v.length > 4000) throw Error(key + ' is a text of at most 4000 letters');
    if (/^#/.test(was) && !/^#[0-9a-f]{6}$/i.test(v)) throw Error(key + ' is a colour like #ff8800');
    return v;
}
function codeOf(v) {
    if (typeof v !== 'string' || v.length > WallKilnScripts.LONGEST) throw Error('code is a text of at most ' + WallKilnScripts.LONGEST + ' letters');
    return v;
}
const layerOf = (d, id) => { const l = d.layers.find(l => l.id === id); if (!l) throw Error('there is no layer "' + id + '"; the layers are ' + (d.layers.map(l => l.id + ' (' + l.name + ')').join(', ') || 'none')); return l; };
const tracksOf = l => Object.fromEntries(tracks(l).map(([name, , values]) => [name, values]));

function fill(d, l, fields) {
    for (const [k, v] of Object.entries(fields || {})) {
        const good = checked(l.type, k, v), track = Object.entries(tracksOf(l)).find(([, names]) => names.includes(k));
        if (track && ((l.keys || {})[track[0]] || []).length) throw Error(k + ' of ' + l.id + ' follows its keyframes: change them with set_keyframes (track "' + track[0] + '"), or remove them first');
        if ((FILES.includes(k) || k === 'code') && good === '' || good === null) delete l[k]; else l[k] = good;
    }
    for (const [k, id] of Object.entries(l.bind || {})) {
        const s = (d.settings || []).find(s => s.id === id); if (!s) throw Error('there is no setting "' + id + '"; add it with "settings" of change_design first');
        if (!canBind(l, s.kind).some(b => b[0] === k)) throw Error('a setting of the kind ' + s.kind + ' cannot give ' + k + '; it can give ' + (canBind(l, s.kind).map(b => b[0]).join(', ') || 'nothing'));
    }
    if (l.showWhen && !(d.settings || []).some(s => s.id === l.showWhen.setting && s.kind === 'choice' && s.options.some(o => o.value === l.showWhen.is))) throw Error('showWhen needs a setting of the kind choice and one of its values');
    if (l.bind && !Object.keys(l.bind).length) delete l.bind;
    if (l.effects && !l.effects.length) delete l.effects;
    for (const e of l.effects || []) if (e.layer) layerOf(d, e.layer);
    for (const t of Object.keys(l.keys || {})) if (!(t in tracksOf(l))) delete l.keys[t];
    if (l.clickTarget) layerOf(d, l.clickTarget);
    for (const n of ['way', 'curve', 'fromPath']) if (l[n] && (layerOf(d, l[n]).type !== 'path' || l[n] === l.id)) throw Error(n + ' is the id of another layer of the type path');
    if (l.onDeath) { const o = layerOf(d, l.onDeath); if (o === l || o.type !== 'particles' || o.kind !== 'own') throw Error('onDeath is the id of another particles layer of the kind own'); }
    for (const [key, all] of [['way', ALONG], ['curve', CURVE]]) { if (l[key]) for (const n in all) { if (l[n] == null) l[n] = all[n]; } else for (const n in all) delete l[n]; }
    if ((l.type === 'image' || l.type === 'video') && !l.asset && !l.cover) throw Error('a layer of type ' + l.type + ' needs "asset": add the file with add_file first');
    if (l.type === 'music' && !l.files.length) throw Error('a layer of type music needs "files": add them with add_file first');
    if (l.clip === 'picture' && !l.clipAsset) throw Error('clip "picture" needs "clipAsset"');
}
// The effects of a layer as an assistant wrote them.
function ownEffects(list) {
    if (!Array.isArray(list) || list.length > WallKilnEffects.MOST) throw Error('effects is a list of at most ' + WallKilnEffects.MOST);
    const ids = new Set();
    return list.map((e, i) => {
        if (!e || !WallKilnEffects.has(e.kind)) throw Error('the kind of an effect is one of ' + Object.keys(WallKilnEffects.KINDS).join(', '));
        const known = WallKilnEffects.KINDS[e.kind], o = { id: e.id || 'e' + (i + 1), kind: e.kind, on: e.on !== false, ...WallKilnEffects.first(e.kind) };
        if (!/^e\d{1,3}$/.test(o.id) || ids.has(o.id)) throw Error('the id of an effect is "e1", "e2" and so on, each once'); ids.add(o.id);
        for (const [k, v] of Object.entries(e)) {
            if (['id', 'kind', 'on'].includes(k)) continue;
            if (k === 'code' && known.own) { if (typeof v !== 'string' || v.length > WallKilnEffects.LONGEST) throw Error('code of the effect shader is a text of at most ' + WallKilnEffects.LONGEST + ' letters'); o.code = v; continue; }
            if (k === 'mask' || (k === 'asset' && known.asset) || (k === 'layer' && known.layer)) { if (typeof v !== 'string') throw Error(k + ' is a text'); if (v) o[k] = v; continue; }
            if (!(k in known.of)) throw Error('the effect ' + e.kind + ' has no "' + k + '"; it has ' + [...Object.keys(known.of), 'on', 'mask', ...(known.asset ? ['asset'] : []), ...(known.layer ? ['layer'] : [])].join(', '));
            const s = known.of[k], good = WallKilnEffects.good(e.kind, k, v);
            if (good !== v) throw Error(k + ' of the effect ' + e.kind + (typeof s === 'string' ? ' is a colour like #ff8800' : typeof s[0] === 'string' ? ' is one of ' + s.join(', ') : ' is a number from ' + s[1] + ' to ' + s[2]));
            o[k] = v;
        }
        return o;
    });
}
const effectsHelp = () => Object.fromEntries(FX.flatMap(g => g[1]).map(([k, name]) => [k, { is: name, fields: Object.fromEntries(Object.entries(WallKilnEffects.KINDS[k].of).map(([n, s]) => [n, typeof s === 'string' ? { default: s } : typeof s[0] === 'string' ? { one_of: s } : { default: s[0], range: [s[1], s[2]] }])), ...(WallKilnEffects.KINDS[k].asset ? { asset: 'a picture' } : {}), ...(WallKilnEffects.KINDS[k].own ? { code: 'GLSL (WebGL 1) with vec4 paint(vec2 uv), the new colour multiplied by its alpha, or vec2 bend(vec2 uv), how many pixels to look away. It has at(uv) (the picture), noise(p), hash(p), time (seconds), size (pixels), mouse (as uv), bass (0 to 1), value1 to value4 (0 to 100), color, color2, and texture2D(other, uv) (the asset) when has > 0.5' } : {}) }]));
// The settings of a wallpaper as an assistant wrote them.
function ownSettings(list) {
    if (!Array.isArray(list) || list.length > 64) throw Error('settings is a list of at most 64');
    const ids = new Set(), text = (v, what) => { if (typeof v !== 'string' || v.length > 200) throw Error(what + ' is a text of at most 200 letters'); return v; }, number = (v, what) => { if (typeof v !== 'number' || !isFinite(v)) throw Error(what + ' is a number'); return v; };
    return list.map(s => {
        if (!s || !/^s[0-9]{1,4}$/.test(s.id) || ids.has(s.id)) throw Error('the id of a setting is "s1", "s2" and so on, each once'); ids.add(s.id);
        if (!SETTINGS.some(k => k[0] === s.kind)) throw Error('kind is one of ' + SETTINGS.map(k => k[0]).join(', '));
        const o = { id: s.id, kind: s.kind, label: text(s.label, 'label') };
        if (s.kind === 'slider') { o.min = number(s.min ?? 0, 'min'); o.max = number(s.max ?? 100, 'max'); o.step = number(s.step ?? 1, 'step'); if (!(o.max > o.min && o.step > 0)) throw Error('max is more than min, and step more than 0'); o.value = number(s.value ?? o.min, 'value'); if (o.value < o.min || o.value > o.max) throw Error('value is between min and max'); }
        else if (s.kind === 'check') o.value = s.value !== false;
        else if (s.kind === 'color') { if (!/^#[0-9a-f]{6}$/i.test(s.value)) throw Error('the value of a colour is like #ff8800'); o.value = s.value; }
        else if (s.kind === 'text') o.value = text(s.value ?? '', 'value');
        else if (s.kind === 'choice') {
            if (!Array.isArray(s.options) || !s.options.length || s.options.length > 32) throw Error('options is a list of 1 to 32 like {"label": "Night", "value": "night"}');
            o.options = s.options.map(x => { if (!x || !/^[\w-]{1,40}$/.test(x.value)) throw Error('the value of an option has letters, digits, _ and - only'); return { label: text(x.label, 'label'), value: x.value }; });
            o.value = s.value ?? o.options[0].value; if (!o.options.some(x => x.value === o.value)) throw Error('value is one of the options');
        }
        if (s.when) { if (!list.some(x => x && x.id === s.when && x.kind === 'check')) throw Error('when is the id of a setting of the kind check'); o.when = s.when; }
        return o;
    });
}
function move(d, l, position) {
    if (position == null) return;
    if (!Number.isInteger(position) || position < 0) throw Error('position is a whole number; 0 is the back');
    d.layers = d.layers.filter(o => o !== l); d.layers.splice(Math.min(position, d.layers.length), 0, l);
}

function effectValue(l, track, name, v) {
    const e = l.effects.find(e => 'fx ' + e.id === track); if (v === undefined) return e[name];
    if (WallKilnEffects.good(e.kind, name, v) !== v) throw Error(name + ' of the effect ' + e.kind + ' is ' + JSON.stringify(effectsHelp()[e.kind].fields[name])); return v;
}
const ASK = {
    reference: (d, a) => reference(a.type),
    start: (d, a) => {
        if (!a.sample) { d = blank([]); } else {
            const t = TEMPLATES.find(t => t[1] && t[0].toLowerCase() === String(a.sample).toLowerCase());
            if (!t) throw Error('there is no sample "' + a.sample + '"; the samples are ' + samples().join(', '));
            d = t[1]();
        }
        return ASK.wallpaper(d, a);
    },
    wallpaper: (d, a) => {
        const whole = (v, low, high, what) => { if (!Number.isInteger(v) || v < low || v > high) throw Error(what + ' is a whole number from ' + low + ' to ' + high); return v; };
        for (const k of ['width', 'height']) if (a[k] != null) d[k] = whole(a[k], 16, 16384, k);
        if (a.background != null) { if (!/^#[0-9a-f]{6}$/i.test(a.background)) throw Error('background is a colour like #101426'); d.background = a.background; }
        if (a.fps != null) { if (a.fps !== 30 && a.fps !== 60) throw Error('fps is 30 or 60'); d.fps = a.fps; }
        if (a.length != null) { if (typeof a.length !== 'number' || !(a.length >= 1 && a.length <= 600)) throw Error('length is 1 to 600 seconds'); d.length = a.length; }
        if (a.loop != null) { if (!LOOPS.some(x => x[0] === a.loop)) throw Error('loop is one of ' + LOOPS.map(x => x[0]).join(', ')); if (a.loop === 'loop') delete d.loop; else d.loop = a.loop; }
        if (a.code != null) { if (codeOf(a.code)) d.code = a.code; else delete d.code; }
        if (a.sounds != null) {
            if (!Array.isArray(a.sounds) || a.sounds.length > 32 || !a.sounds.every(s => typeof s === 'string' && /\.(ogg|mp3|wav)$/i.test(s))) throw Error('sounds is a list of at most 32 sound files (OGG, MP3 or WAV) added with add_file');
            if (a.sounds.length) d.sounds = [...new Set(a.sounds)]; else delete d.sounds;
        }
        if (a.settings != null) { d.settings = ownSettings(a.settings); tidySettings(d); }
        return { design: d };
    },
    add: (d, a) => {
        if (d.layers.length >= 500) throw Error('a wallpaper has at most 500 layers');
        fieldsOf(a.type);
        let n = 1; while (d.layers.some(l => l.id === 'l' + n)) n++;
        const size = FULL.includes(a.type) ? { w: d.width, h: d.height } : {};
        const l = { id: 'l' + n, type: a.type, name: TYPES[a.type].name, x: d.width / 2, y: d.height / 2, ...size, ...commonOf(a.type), ...TYPES[a.type].make };
        d.layers.push(l); fill(d, l, a.fields); move(d, l, a.position);
        return { design: d, layer: l.id };
    },
    change: (d, a) => { const l = layerOf(d, a.layer); fill(d, l, a.fields); move(d, l, a.position); return { design: d, layer: l.id }; },
    remove: (d, a) => {
        const l = layerOf(d, a.layer); d.layers = d.layers.filter(o => o !== l); tidyWays(d);
        for (const o of d.layers) if (o.clickTarget === l.id) { o.clickTarget = ''; o.click = 'none'; }
        for (const g of Object.keys(d.groups || {})) { const left = d.layers.filter(o => o.group === g); if (left.length < 2) { for (const o of left) delete o.group; delete d.groups[g]; } }
        if (d.groups && !Object.keys(d.groups).length) delete d.groups;
        return { design: d };
    },
    keys: (d, a) => {
        const l = layerOf(d, a.layer), names = tracksOf(l)[a.track], length = d.length || 10;
        if (!names) throw Error('the tracks of ' + l.id + ' are ' + Object.keys(tracksOf(l)).join(', '));
        if (!Array.isArray(a.keys) || a.keys.length > 500) throw Error('keys is a list of at most 500 keyframes');
        const keys = a.keys.map(k => {
            if (!k || typeof k.t !== 'number' || !(k.t >= 0 && k.t <= length)) throw Error('t of a keyframe is 0 to ' + length + ' seconds (the length of the wallpaper, see change_design)');
            const ease = k.ease || 'linear'; if (!EASES.some(e => e[0] === ease)) throw Error('ease is one of ' + EASES.map(e => e[0]).join(', '));
            const extra = Object.keys(k).find(n => !['t', 'ease', ...names].includes(n)); if (extra) throw Error('a keyframe of the track "' + a.track + '" has no "' + extra + '"; it has t, ease, ' + names.join(', '));
            // What is not said stays as the layer has it.
            return { t: Math.round(k.t * 20) / 20, ...Object.fromEntries(names.map(n => [n, a.track.startsWith('fx ') ? effectValue(l, a.track, n, k[n]) : checked(l.type, n, k[n] === undefined ? l[n] ?? fieldsOf(l.type)[n] : k[n])])), e: ease };
        }).sort((p, q) => p.t - q.t);
        if (keys.some((k, i) => i && k.t === keys[i - 1].t)) throw Error('two keyframes of a track cannot be at the same moment (steps of 0.05 s)');
        if (keys.length) l.keys = { ...l.keys, [a.track]: keys };
        else if (l.keys) { delete l.keys[a.track]; if (!Object.keys(l.keys).length) delete l.keys; }
        return { design: d, layer: l.id };
    },
    settings: d => settingsOf(d),
};
function assistant(what, design, args) {
    try {
        const done = ASK[what](JSON.parse(design), JSON.parse(args));
        if (done.design) named(done.design);
        if (done.design) done.design.format = formatOf(done.design);
        return JSON.stringify({ ok: done });
    } catch (e) { return JSON.stringify({ error: e.message }); }
}
