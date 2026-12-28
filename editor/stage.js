// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// stage.js — the picture in the middle: pick, move, resize and turn layers, and look closer.
'use strict';
const view = $('view'), over = $('over'), stage = $('stage');
const look = { zoom: 1, x: 0, y: 0 }; // pixels of the canvas
let guides = [];
let trying = false; // the mouse does what it does on the desktop
function tryOut(on) {
    select([]); trying = on; $('try').classList.toggle('main', on); $('try').ariaPressed = on;
    if (!on) player.touch.clear(); else said.clear(); // as it was before
    player.run(on); if (on) drawFields();
    player.wake(); drawOver();
}

// ── Places ──
const inCanvas = e => { const r = over.getBoundingClientRect(), d = devicePixelRatio; return { x: (e.clientX - r.left) * d, y: (e.clientY - r.top) * d }; };
const toDesign = e => { const p = inCanvas(e); return { x: (p.x - player.left) / player.scale, y: (p.y - player.top) / player.scale }; };
const pointAt = p => player.point(clamp(p.x / design.width * 2 - 1, -1, 1), clamp(p.y / design.height * 2 - 1, -1, 1));
const near = pixels => pixels * devicePixelRatio / player.scale;
const spin = (x, y, degrees) => { const a = degrees * Math.PI / 180; return { x: x * Math.cos(a) - y * Math.sin(a), y: x * Math.sin(a) + y * Math.cos(a) }; };
const inward = (o, p) => spin(p.x - o.x, p.y - o.y, -(o.rot || 0)); // a point as the turned frame sees it
const outward = (o, x, y) => { const p = spin(x, y, o.rot || 0); return { x: o.x + p.x, y: o.y + p.y }; };
const CORNERS = [[-1, -1], [1, -1], [1, 1], [-1, 1]];

// The box of a layer as it is seen now, with its middle and turn.
function frameOf(l) { const o = player.now(l), b = player.box(o); return { x: o.x, y: o.y, rot: o.rot || 0, w: b.w, h: b.h }; }
function bounds(all) {
    const points = all.flatMap(l => { const f = frameOf(l); return CORNERS.map(([x, y]) => outward(f, x * f.w / 2, y * f.h / 2)); });
    const xs = points.map(p => p.x), ys = points.map(p => p.y);
    return { x1: Math.min(...xs), y1: Math.min(...ys), x2: Math.max(...xs), y2: Math.max(...ys) };
}
// The frame with the handles: turned with a single layer, upright around several.
function frame(all) {
    if (all.length === 1) return frameOf(all[0]);
    const b = bounds(all);
    return { x: (b.x1 + b.x2) / 2, y: (b.y1 + b.y2) / 2, rot: 0, w: b.x2 - b.x1, h: b.y2 - b.y1 };
}
// Which handles the picked layers have: the frame with corners, or arrows that move along one line,
// a ring that turns, or bars that stretch one side.
let tool = 'frame';
const ARM = 78; // pixels of the screen from the middle to a handle
const ACROSS = '#ff7a6b', DOWN = '#7bd88f', DEEP = '#6aa8ff';
function handles(f) {
    const arm = near(ARM), solid = free().length === 1 && free()[0].type === 'model';
    if (tool === 'move') return [{ kind: 'move', axis: 'x', x: f.x + arm, y: f.y }, { kind: 'move', axis: 'y', x: f.x, y: f.y - arm }, ...(solid ? [{ kind: 'depth', axis: 'z', x: f.x - arm * 0.7, y: f.y + arm * 0.7 }] : []), { kind: 'move', x: f.x, y: f.y }];
    // A model turns around three lines: two narrow rings and the round one. The middle turns it both ways.
    if (tool === 'turn') return [...(solid ? [{ kind: 'tilt', x: f.x, y: f.y }, { kind: 'tilt', axis: 'x', x: f.x, y: f.y, rx: 0.28, ry: 0.8, rot: f.rot }, { kind: 'tilt', axis: 'y', x: f.x, y: f.y, rx: 0.8, ry: 0.28, rot: f.rot }] : []), { kind: 'turn', ring: true, x: f.x, y: f.y }];
    if (tool === 'size') return [{ kind: 'stretch', axis: 'x', ...outward(f, arm, 0) }, { kind: 'stretch', axis: 'y', ...outward(f, 0, -arm) }, { kind: 'stretch', x: f.x, y: f.y }];
    return CORNERS.map(([sx, sy]) => ({ kind: 'size', sx, sy, ...outward(f, sx * f.w / 2, sy * f.h / 2) })).concat({ kind: 'turn', ...outward(f, 0, -f.h / 2 - near(34)) });
}
// How far a point is from a handle; from its line when it is a ring.
function awayFrom(h, p) {
    if (h.ring) return Math.abs(Math.hypot(h.x - p.x, h.y - p.y) - near(ARM));
    if (!h.rx) return Math.hypot(h.x - p.x, h.y - p.y);
    const q = inward(h, p); let best = Infinity;
    for (let i = 0; i < 72; i++) { const a = i * Math.PI / 36; best = Math.min(best, Math.hypot(Math.cos(a) * h.rx * near(ARM) - q.x, Math.sin(a) * h.ry * near(ARM) - q.y)); }
    return best;
}
const handleAt = p => { const all = free(); return all.length ? handles(frame(all)).map(h => ({ h, far: awayFrom(h, p) })).filter(x => x.far < near(11)).sort((a, b) => a.far - b.far).map(x => x.h)[0] || null : null; };
const covers = (l, p) => { const f = frameOf(l), q = inward(f, p); return Math.abs(q.x) <= f.w / 2 && Math.abs(q.y) <= f.h / 2; };
const under = p => [...design.layers].reverse().find(l => l.visible !== false && !l.locked && covers(l, p));

// ── What is drawn over the picture ──
function drawOver() {
    const g = over.getContext('2d'), d = devicePixelRatio, k = player.scale;
    g.setTransform(1, 0, 0, 1, 0, 0); g.clearRect(0, 0, over.width, over.height);
    // What lies outside the wallpaper is dimmed.
    g.fillStyle = 'rgba(18,19,28,0.72)'; g.beginPath(); g.rect(0, 0, over.width, over.height); g.rect(player.left, player.top, design.width * k, design.height * k); g.fill('evenodd');
    const at = p => [player.left + p.x * k, player.top + p.y * k];
    drawView(g, at);
    const outline = f => { g.beginPath(); for (const [x, y] of CORNERS) g.lineTo(...at(outward(f, x * f.w / 2, y * f.h / 2))); g.closePath(); g.stroke(); };
    g.strokeStyle = '#ffc24b'; g.lineWidth = d;
    for (const u of guides) {
        g.beginPath();
        if (u.x != null) { g.moveTo(player.left + u.x * k, 0); g.lineTo(player.left + u.x * k, over.height); } else { g.moveTo(0, player.top + u.y * k); g.lineTo(over.width, player.top + u.y * k); }
        g.stroke();
    }
    if (drag && drag.kind === 'frame') {
        const [x1, y1] = at(drag.from), [x2, y2] = at(drag.to);
        g.fillStyle = 'rgba(255,194,75,0.12)'; g.beginPath(); g.rect(x1, y1, x2 - x1, y2 - y1); g.fill(); g.stroke();
    }
    if (brush) { drawBrush(g); return; }
    const seenNow = picks().filter(l => l.visible !== false), all = free(); if (!seenNow.length) return;
    drawPath(g, at, seenNow);
    g.lineWidth = d; g.strokeStyle = '#8a8da3'; for (const l of seenNow) if (l.locked || all.length > 1) outline(frameOf(l));
    if (!all.length) return;
    const f = frame(all), hs = handles(f);
    g.strokeStyle = '#d9713c'; g.lineWidth = 2 * d; outline(f);
    if (tool !== 'frame') { drawTool(g, at, f, hs); return; }
    g.beginPath(); g.moveTo(...at(outward(f, 0, -f.h / 2))); g.lineTo(...at(hs[4])); g.stroke();
    g.fillStyle = '#fff';
    for (const h of hs) { const [x, y] = at(h); g.beginPath(); if (h.kind === 'turn') g.arc(x, y, 6 * d, 0, 7); else g.rect(x - 5 * d, y - 5 * d, 10 * d, 10 * d); g.fill(); g.stroke(); }
}
// The handles of the tools: red goes across, green goes down the layer, blue towards the viewer.
function drawTool(g, at, f, hs) {
    const d = devicePixelRatio, [cx, cy] = at(f);
    g.lineWidth = 2.5 * d; g.lineCap = 'round';
    for (const h of hs) {
        const [x, y] = at(h), colour = h.axis === 'x' ? ACROSS : h.axis === 'y' ? DOWN : h.axis === 'z' ? DEEP : '#fff';
        g.strokeStyle = g.fillStyle = colour;
        if (h.rx) { g.beginPath(); g.ellipse(x, y, h.rx * ARM * d, h.ry * ARM * d, h.rot * Math.PI / 180, 0, 7); g.stroke(); continue; }
        if (h.ring) { g.strokeStyle = '#ffc24b'; g.beginPath(); g.arc(x, y, ARM * d, 0, 7); g.stroke(); const [tx, ty] = at(outward(f, 0, -near(ARM))); g.fillStyle = '#fff'; g.beginPath(); g.arc(tx, ty, 5 * d, 0, 7); g.fill(); g.stroke(); continue; }
        if (!h.axis) { g.strokeStyle = '#1c1e2c'; g.lineWidth = d; g.beginPath(); g.rect(x - 6 * d, y - 6 * d, 12 * d, 12 * d); g.fill(); g.stroke(); g.lineWidth = 2.5 * d; continue; }
        g.beginPath(); g.moveTo(cx, cy); g.lineTo(x, y); g.stroke();
        const a = Math.atan2(y - cy, x - cx), s = 7 * d;
        g.save(); g.translate(x, y); g.rotate(a); g.beginPath();
        if (h.kind !== 'stretch') { g.moveTo(s * 1.4, 0); g.lineTo(-s * 0.6, -s); g.lineTo(-s * 0.6, s); g.closePath(); } else g.rect(-s * 0.8, -s * 0.8, s * 1.6, s * 1.6);
        g.fill(); g.restore();
    }
    g.lineCap = 'butt';
}
// The way a layer goes between its keyframes.
function drawPath(g, at, all) {
    const d = devicePixelRatio;
    g.strokeStyle = g.fillStyle = 'rgba(255,194,75,0.8)'; g.lineWidth = d;
    for (const l of all) {
        const keys = keysOf(l, 'place'); if (keys.length < 2) continue;
        g.setLineDash([5 * d, 5 * d]); g.beginPath(); for (const k of keys) g.lineTo(...at(k)); g.stroke(); g.setLineDash([]);
        for (const k of keys) { const [x, y] = at(k); g.beginPath(); g.arc(x, y, 3.5 * d, 0, 7); g.fill(); }
    }
}

// ── The mouse ──
over.onpointerdown = e => {
    if (e.button === 1) { e.preventDefault(); drag = { kind: 'pan', from: inCanvas(e), was: { ...look } }; over.setPointerCapture(e.pointerId); over.style.cursor = 'grabbing'; return; }
    if (e.button) return;
    if (trying) { over.setPointerCapture(e.pointerId); pointAt(toDesign(e)); player.press(); return; }
    if (brush) { drag = { kind: 'paint' }; brush.last = null; over.setPointerCapture(e.pointerId); over.focus(); dab(toDesign(e)); return; }
    const p = toDesign(e), h = !e.shiftKey && handleAt(p), hit = under(p);
    play(false);
    if (h) drag = { kind: h.kind, h, from: p };
    else if (e.shiftKey) drag = { kind: 'frame', from: p, to: p, hit, before: picked };
    else if (hit) {
        // What is picked already is dragged, also from under another layer; a mere click picks the front one.
        const held = free().some(l => covers(l, p));
        if (!held) select(withGroup(hit));
        drag = { kind: 'move', from: p, front: held ? hit : null };
    }
    else { select([]); drag = { kind: 'frame', from: p, to: p, hit: null, before: [] }; }
    if (drag.kind !== 'frame') {
        const all = free();
        Object.assign(drag, { frame: frame(all), around: bounds(all), was: new Map(all.map(l => [l, { ...player.now(l) }])), lines: drag.kind === 'move' ? snapLines(all) : null });
    }
    over.setPointerCapture(e.pointerId); over.focus();
};
// One layer of a group alone.
over.ondblclick = e => { if (brush || trying) return; const hit = under(toDesign(e)); if (hit && hit.group) select([hit.id]); };

over.onpointermove = e => {
    const p = toDesign(e);
    pointAt(p);
    if (trying) { over.style.cursor = 'default'; return; }
    if (brush && (!drag || drag.kind === 'paint')) { brush.at = p; over.style.cursor = 'none'; if (drag) dab(p); else drawOver(); return; }
    if (!drag) { const h = handleAt(p); over.style.cursor = h ? (h.kind === 'turn' || h.kind === 'tilt' ? 'grab' : h.kind === 'move' || h.kind === 'depth' ? 'move' : h.kind === 'stretch' ? 'pointer' : h.sx === h.sy ? 'nwse-resize' : 'nesw-resize') : under(p) ? 'move' : 'default'; return; }
    if (drag.kind === 'pan') { const c = inCanvas(e); look.x = drag.was.x + c.x - drag.from.x; look.y = drag.was.y + c.y - drag.from.y; looked(); return; }
    if (drag.kind === 'frame') {
        drag.to = p; if (Math.hypot(p.x - drag.from.x, p.y - drag.from.y) < near(4) && !drag.drawn) return;
        drag.drawn = true;
        const x1 = Math.min(p.x, drag.from.x), x2 = Math.max(p.x, drag.from.x), y1 = Math.min(p.y, drag.from.y), y2 = Math.max(p.y, drag.from.y);
        const inside = design.layers.filter(l => { if (l.locked || l.visible === false) return false; const b = bounds([l]); return b.x1 < x2 && b.x2 > x1 && b.y1 < y2 && b.y2 > y1 && !(b.x1 < x1 && b.x2 > x2 && b.y1 < y1 && b.y2 > y2); });
        select([...new Set([...drag.before, ...inside.flatMap(withGroup)])]); drawOver();
        return;
    }
    if (!drag.was.size) return;
    if (!drag.changed && Math.hypot(p.x - drag.from.x, p.y - drag.from.y) < near(3)) return;
    ({ move: moveTo, size: sizeTo, turn: turnTo, stretch: stretchTo, tilt: tiltTo, depth: depthTo })[drag.kind](p, e);
    drag.changed = true; change(); syncFields(); drawTimeline();
};
over.onpointerup = over.onpointercancel = e => {
    if (trying) { pointAt(toDesign(e)); player.release(); return; }
    if (!drag) return;
    const d = drag; drag = null; guides = [];
    if (d.kind === 'paint') { if (brush) keepMask(); return; }
    if (d.kind === 'frame' && !d.drawn && d.hit) toggle(withGroup(d.hit));
    if (d.changed) keep();
    else if (d.front && !picked.includes(d.front.id)) select(withGroup(d.front));
    over.style.cursor = 'default'; drawOver();
};

// Lines that moved layers stick to: the wallpaper's and those of other layers.
function snapLines(moved) {
    const x = [0, design.width / 2, design.width], y = [0, design.height / 2, design.height];
    for (const l of design.layers.filter(l => !moved.includes(l) && l.visible !== false).slice(-40)) { const b = bounds([l]); x.push(b.x1, (b.x1 + b.x2) / 2, b.x2); y.push(b.y1, (b.y1 + b.y2) / 2, b.y2); }
    if (seeing.grid) { const s = gridStep(); for (let v = s; v < design.width; v += s) x.push(v); for (let v = s; v < design.height; v += s) y.push(v); }
    return { x, y };
}
function moveTo(p, e) {
    let dx = p.x - drag.from.x, dy = p.y - drag.from.y; const a = drag.around;
    if (e.shiftKey) { if (Math.abs(dx) > Math.abs(dy)) dy = 0; else dx = 0; }
    const along = drag.h && drag.h.axis; if (along === 'x') dy = 0; else if (along === 'y') dx = 0;
    guides = [];
    if (!e.altKey) {
        const snap = (axis, low, high, d) => {
            let best = null;
            for (const at of [(low + high) / 2, low, high]) for (const to of drag.lines[axis]) { const off = to - at - d; if (Math.abs(off) < near(7) && (!best || Math.abs(off) < Math.abs(best.off))) best = { off, to }; }
            if (best) guides.push({ [axis]: best.to });
            return best ? d + best.off : d;
        };
        if (along !== 'y') dx = snap('x', a.x1, a.x2, dx); if (along !== 'x') dy = snap('y', a.y1, a.y2, dy);
    }
    for (const [l, o] of drag.was) { write(l, 'x', round(o.x + dx)); write(l, 'y', round(o.y + dy)); }
}
function turnTo(p, e) {
    const f = drag.frame, angle = q => Math.atan2(q.x - f.x, f.y - q.y) * 180 / Math.PI;
    const ring = drag.h.ring, wrap = a => a > 180 ? a - 360 : a < -180 ? a + 360 : a;
    let to = drag.was.size > 1 || ring ? wrap(angle(p) - angle(drag.from)) : angle(p);
    if (e.shiftKey) to = Math.round(to / 15) * 15; else if (Math.abs(to) < 2 && !ring) to = 0;
    if (drag.was.size === 1) { for (const [l, o] of drag.was) write(l, 'rot', round(ring ? wrap((o.rot || 0) + to) : to, 1)); return; }
    for (const [l, o] of drag.was) {
        const q = spin(o.x - f.x, o.y - f.y, to), rot = wrap((o.rot || 0) + to);
        write(l, 'x', round(f.x + q.x)); write(l, 'y', round(f.y + q.y)); write(l, 'rot', round(rot, 1));
    }
}
// A model turned in depth: along the mouse, as if its front were taken by the hand.
function tiltTo(p, e) {
    const q = spin(p.x - drag.from.x, p.y - drag.from.y, -(drag.frame.rot || 0)), by = 90 / near(ARM), axis = drag.h.axis, wrap = a => ((a + 180) % 360 + 360) % 360 - 180;
    const to = v => wrap(e.shiftKey ? Math.round(v / 15) * 15 : round(v, 1));
    for (const [l, o] of drag.was) { if (axis !== 'x') write(l, 'rotY', to((o.rotY || 0) + q.x * by)); if (axis !== 'y') write(l, 'rotX', to((o.rotX || 0) + q.y * by)); }
}
// The blue arrow comes towards the viewer: down and to the left.
function depthTo(p) {
    const by = (drag.from.x - p.x + p.y - drag.from.y) / Math.SQRT2;
    for (const [l, o] of drag.was) write(l, 'z', round(clamp((o.z || 0) + by * 2, -1e5, 1e5)));
}
// A bar makes the layers wider or taller around the middle; the square in the middle makes them larger.
function stretchTo(p) {
    const f = drag.frame, axis = drag.h.axis, q = inward(f, p), q0 = inward(f, drag.from);
    const k = clamp(axis === 'x' ? q.x / q0.x : axis === 'y' ? q.y / q0.y : Math.exp((p.x - drag.from.x - p.y + drag.from.y) / near(160)), 0.02, 50);
    const several = drag.was.size > 1;
    for (const [l, o] of drag.was) {
        if (l.size != null) write(l, 'size', Math.max(6, round(o.size * k)));
        else { if (axis !== 'y') write(l, 'w', Math.max(4, round(o.w * k))); if (axis !== 'x') write(l, 'h', Math.max(4, round(o.h * k))); }
        if (!several) continue;
        if (axis !== 'y') write(l, 'x', round(f.x + (o.x - f.x) * k)); if (axis !== 'x') write(l, 'y', round(f.y + (o.y - f.y) * k));
    }
}
function sizeTo(p, e) {
    // The corner across stays where it is.
    const f = drag.frame, h = drag.h, q = inward(f, p), ox = -h.sx * f.w / 2, oy = -h.sy * f.h / 2;
    let w = Math.max(8, (q.x - ox) * h.sx), t = Math.max(8, (q.y - oy) * h.sy);
    const even = Math.max(w / f.w, t / f.h);
    if (drag.was.size > 1) {
        const c = outward(f, ox, oy);
        for (const [l, o] of drag.was) {
            write(l, 'x', round(c.x + (o.x - c.x) * even)); write(l, 'y', round(c.y + (o.y - c.y) * even));
            if (l.size != null) write(l, 'size', Math.max(6, round(o.size * even))); else { write(l, 'w', Math.max(4, round(o.w * even))); write(l, 'h', Math.max(4, round(o.h * even))); }
        }
        return;
    }
    const [l, o] = [...drag.was][0];
    if (l.size != null) { write(l, 'size', Math.max(6, round(o.size * even))); const b = player.box(player.now(l)); w = b.w; t = b.h; }
    else {
        const keepShape = e.shiftKey || ['analog', 'image', 'video'].includes(l.type) && !(e.ctrlKey || e.metaKey);
        if (keepShape) { w = f.w * even; t = f.h * even; }
        write(l, 'w', round(w)); write(l, 'h', round(t));
    }
    const c = outward(f, ox + h.sx * w / 2, oy + h.sy * t / 2);
    write(l, 'x', round(c.x)); write(l, 'y', round(c.y));
}

// ── Looking closer ──
function looked() {
    // Some of the wallpaper always stays in sight.
    const k = Math.min(over.width / design.width, over.height / design.height) * look.zoom, rim = 80 * devicePixelRatio, far = (size, all) => Math.max(0, (size * k + all) / 2 - rim);
    look.x = clamp(look.x, -far(design.width, over.width), far(design.width, over.width)); look.y = clamp(look.y, -far(design.height, over.height), far(design.height, over.height));
    player.draw(performance.now()); drawOver(); $('zoom-value').textContent = Math.round(player.scale * 100) + '%';
}
function zoomBy(by, at) {
    const p = at || { x: over.width / 2, y: over.height / 2 }, zoom = clamp(look.zoom * by, 0.2, 16), k = zoom / look.zoom;
    // The point under the mouse stays under it.
    look.x = p.x - over.width / 2 - (p.x - over.width / 2 - look.x) * k; look.y = p.y - over.height / 2 - (p.y - over.height / 2 - look.y) * k; look.zoom = zoom;
    looked();
}
function zoomAll() { Object.assign(look, { zoom: 1, x: 0, y: 0 }); looked(); }
stage.addEventListener('wheel', e => {
    e.preventDefault();
    if (e.ctrlKey || e.metaKey) { zoomBy(Math.exp(-clamp(e.deltaY, -100, 100) / 400), inCanvas(e)); return; }
    const d = devicePixelRatio; look.x -= (e.shiftKey ? e.deltaY : e.deltaX) * d; look.y -= (e.shiftKey ? 0 : e.deltaY) * d; looked();
}, { passive: false });

function fit() {
    const r = stage.getBoundingClientRect(), w = Math.max(1, Math.round(r.width * devicePixelRatio)), h = Math.max(1, Math.round(r.height * devicePixelRatio));
    over.width = w; over.height = h; player.resize(w, h); looked();
}
