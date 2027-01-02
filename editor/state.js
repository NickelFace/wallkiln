// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// state.js — the design, what is picked in it, undo, and changes to layers.
'use strict';
let design = null, title = '', describe = '', tags = [], license = '', moving = false, dirty = false;
let alive = false; // only a picture is brought to life, see alive.js
let picked = []; // ids of the picked layers
let pickedKey = null; // the picked keyframe: { id, track, key }
let history = [], future = [], held = null;
let player = null, drag = null;

const find = id => design.layers.find(l => l.id === id);
const picks = () => design.layers.filter(l => picked.includes(l.id)); // back to front
const only = () => picked.length === 1 ? find(picked[0]) : null;
// Those that may be moved on the picture.
const free = () => picks().filter(l => !l.locked && l.visible !== false);
function newId(prefix, taken) { let n = 1; while (taken.includes(prefix + n)) n++; return prefix + n; }

// ── Undo ──
// One step for everything until the hand rests.
function change(now) {
    dirty = true;
    player.set(design); player.draw(performance.now()); drawOver();
    clearTimeout(held);
    // A drag is one step, however long it takes.
    if (now) keep(); else if (!drag) held = setTimeout(keep, 350);
}
function keep() {
    clearTimeout(held); held = null;
    const text = JSON.stringify(design);
    if (history[history.length - 1] === text) return;
    history.push(text); future = [];
    if (history.length > 120) history.shift();
    buttons();
}
function undo() { if (drag) return; if (held) keep(); if (history.length > 1) { future.push(history.pop()); restore(); } }
function redo() { if (drag) return; if (held) keep(); if (future.length) { history.push(future.pop()); restore(); } }
function restore() {
    design = JSON.parse(history[history.length - 1]);
    picked = picked.filter(find); pickedKey = null; dirty = true;
    player.set(design); player.at = Math.min(player.at, player.length()); if (brush) rereadBrush(); refresh(); player.draw(performance.now());
}
function buttons() { $('undo').disabled = history.length < 2; $('redo').disabled = !future.length; }
function refresh() {
    buttons(); drawLayers(); drawFields(); drawTimeline();
    player.options.still = picked; player.wake(); drawOver();
}

// ── Picking ──
// A layer of a group is picked with the whole group, unless it is asked for alone.
const withGroup = l => l.group ? design.layers.filter(o => o.group === l.group).map(o => o.id) : [l.id];
function select(ids) {
    if (ids.length === picked.length && ids.every(id => picked.includes(id))) return;
    if (trying && ids.length) tryOut(false);
    picked = ids; pickedKey = null; stopBrush(); refresh();
}
function toggle(ids) { select(ids.every(id => picked.includes(id)) ? picked.filter(id => !ids.includes(id)) : [...new Set([...picked, ...ids])]); }

// ── Values, which may be keyframes ──
const trackOf = (l, name) => tracks(l).find(t => !t[0].startsWith('fx ') && t[2].includes(name));
// What holds the values of a track: the layer, or one of its effects.
const holds = (l, track) => track.startsWith('fx ') ? (l.effects || []).find(e => 'fx ' + e.id === track) : l;
const keysOf = (l, track) => (l.keys && l.keys[track]) || [];
const STEP = 0.05; // seconds between two places a keyframe can have
const onStep = t => round(Math.round(t / STEP) * STEP, 2);
const moment = () => onStep(player.at);
const keyHere = (l, track) => keysOf(l, track).find(k => Math.abs(k.t - moment()) < STEP / 2);

// The keyframe at the present moment; made from the present values when there is none.
function keyNow(l, track) {
    const there = keyHere(l, track); if (there) return there;
    const t = moment(), keys = keysOf(l, track), names = tracks(l).find(x => x[0] === track)[2], o = holds(player.now(l), track);
    const before = [...keys].reverse().find(k => k.t < t);
    const key = { t, ...Object.fromEntries(names.map(n => [n, o[n]])), e: before ? before.e : 'in-out' };
    l.keys = { ...l.keys, [track]: [...keys, key].sort((a, b) => a.t - b.t) };
    return key;
}
function dropKey(l, track, key) {
    const left = keysOf(l, track).filter(k => k !== key);
    if (left.length) { l.keys[track] = left; return; }
    // Without keyframes the layer stays as it is seen now.
    const o = holds(player.now(l), track), to = holds(l, track);
    for (const n of tracks(l).find(x => x[0] === track)[2]) to[n] = o[n];
    delete l.keys[track];
    if (!Object.keys(l.keys).length) delete l.keys;
}
// Change a value: of the keyframe here when the value has keyframes, else of the layer.
function write(l, name, v) {
    const track = trackOf(l, name);
    if (track && keysOf(l, track[0]).length) keyNow(l, track[0])[name] = v; else l[name] = v;
}

function writeEffect(l, e, name, v) { const track = 'fx ' + e.id; if (keysOf(l, track).length && typeof v !== 'boolean' && tracks(l).find(t => t[0] === track)[2].includes(name)) keyNow(l, track)[name] = v; else e[name] = v; }

// ── Layers ──
function add(type, more) {
    const full = FULL.includes(type) ? { w: design.width, h: design.height } : {};
    const l = { id: newId('l', design.layers.map(x => x.id)), type, name: TYPES[type].name, x: design.width / 2, y: design.height / 2, ...full, ...clone(commonOf(type)), ...clone(TYPES[type].make), ...more };
    design.layers.push(l); picked = [l.id]; pickedKey = null; stopBrush();
    change(true); refresh();
    return l;
}
function remove() {
    if (!picked.length) return;
    design.layers = design.layers.filter(l => !picked.includes(l.id)); picked = []; pickedKey = null; stopBrush();
    tidy(); change(true); refresh();
}
// Put copies of layers in front of the picked ones.
function insert(layers, shift) {
    const groups = {}, ids = design.layers.map(l => l.id), made = [], names = {};
    for (const from of layers) {
        const l = clone(from); l.id = newId('l', ids); ids.push(l.id); names[from.id] = l.id;
        if (l.group) {
            if (!groups[l.group]) groups[l.group] = newGroup();
            l.group = groups[l.group];
        }
        l.x += shift; l.y += shift;
        for (const k of keysOf(l, 'place')) { k.x += shift; k.y += shift; }
        made.push(l);
    }
    for (const l of made) { for (const k of ['clickTarget', 'way', 'curve', 'fromPath', 'onDeath']) if (names[l[k]]) l[k] = names[l[k]]; for (const e of l.effects || []) if (names[e.layer]) e.layer = names[e.layer]; }
    const front = Math.max(-1, ...picks().map(l => design.layers.indexOf(l)));
    design.layers.splice(front < 0 ? design.layers.length : front + 1, 0, ...made);
    picked = made.map(l => l.id); pickedKey = null; stopBrush();
    tidySettings(design); tidy(); change(true); refresh();
}
function duplicate() { if (picked.length) insert(picks(), 40); }

// ── Groups ──
function newGroup() {
    const id = newId('g', Object.keys(design.groups || {}));
    design.groups = { ...design.groups, [id]: T('Group', 'Группа') };
    return id;
}
// The layers of a group lie together, where its front one is; a group of one is none.
function tidy() {
    tidyWays(design);
    const size = {};
    for (const l of design.layers) if (l.group) size[l.group] = (size[l.group] || 0) + 1;
    for (const l of design.layers) if (l.group && size[l.group] < 2) delete l.group;
    const done = new Set(), order = [];
    for (const l of [...design.layers].reverse()) {
        if (!l.group) order.push(l);
        else if (!done.has(l.group)) { done.add(l.group); order.push(...design.layers.filter(o => o.group === l.group).reverse()); }
    }
    design.layers = order.reverse();
    if (design.groups) for (const g of Object.keys(design.groups)) if (!done.has(g)) delete design.groups[g];
    if (!done.size) delete design.groups;
}
const isGroup = () => picked.length > 1 && picks().every(l => l.group && l.group === picks()[0].group);
function group() {
    if (picked.length < 2 || isGroup()) return;
    const id = newGroup();
    for (const l of picks()) l.group = id;
    tidy(); change(true); refresh();
}
function ungroup() {
    if (!picks().some(l => l.group)) return;
    for (const l of picks()) delete l.group;
    tidy(); change(true); refresh();
}

// Put layers where `target` is, in front of it or behind it.
function moveBeside(ids, target, front) {
    if (ids.includes(target)) return;
    const moved = design.layers.filter(l => ids.includes(l.id)), rest = design.layers.filter(l => !ids.includes(l.id));
    const at = rest.findIndex(l => l.id === target) + (front ? 1 : 0), below = rest[at - 1], above = rest[at];
    if (moved.length === 1) {
        // Between two layers of a group it joins them; away from its own group it leaves that.
        const l = moved[0];
        if (below && above && below.group && below.group === above.group) l.group = below.group;
        else if (l.group && ![below, above].some(o => o && o.group === l.group)) delete l.group;
    }
    rest.splice(at, 0, ...moved); design.layers = rest;
    tidy(); change(true); refresh();
}
// One place forward (1) or back (-1); a group goes past its neighbour as a whole.
function step(ids, by) {
    const places = ids.map(id => design.layers.findIndex(l => l.id === id));
    const next = design.layers[by > 0 ? Math.max(...places) + 1 : Math.min(...places) - 1];
    if (!next) return;
    const past = ids.length > 1 && next.group ? design.layers.filter(l => l.group === next.group) : [next];
    moveBeside(ids, (by > 0 ? past[past.length - 1] : past[0]).id, by > 0);
}
