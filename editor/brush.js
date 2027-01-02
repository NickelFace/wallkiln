// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// brush.js — painting where the effects of a layer act. The mask is a picture
// over the layer's box; its alpha says how strongly. Every stroke becomes a new
// file, so that undo finds the earlier one.
'use strict';
let brush = null; // { id, fx, canvas, erase, rect } while painting; fx is the effect, or nothing for the layer itself; also: effects that get the same mask; replace: a new rectangle takes the place of what was there
const painted = b => { const l = find(b.id); return l && b.fx ? (l.effects || []).find(e => e.id === b.fx) : l; };
let pen = null; // { id, at } while the points of a path are drawn: its layer and the picked point, see stage.js
const tip = { size: 160, soft: 60, strong: 100 }; // the same for every layer
const masks = new Map(); // file name → canvas, for undo
let strokes = Promise.resolve(); // masks on their way to WallKiln

function startBrush(l, e) {
    const b = frameOf(l), s = 768 / Math.max(b.w, b.h), c = el('canvas', { width: Math.max(1, Math.round(b.w * s)), height: Math.max(1, Math.round(b.h * s)) });
    const o = e || l, there = o.mask && (masks.get(o.mask) || player.ready(o.mask));
    if (there) c.getContext('2d').drawImage(there, 0, 0, c.width, c.height);
    brush = { id: l.id, fx: e && e.id, canvas: c, erase: false };
    player.options.painting = brush; play(false);
    player.wake(); drawOver(); drawFields();
}
function stopBrush() {
    if (pen) { pen = null; drawFields(); drawOver(); }
    if (!brush) return;
    brush = null; player.options.painting = null; over.style.cursor = 'default';
    player.wake(); drawOver(); drawFields();
}
// After undo: the mask the layer has now.
function rereadBrush() {
    const l = brush && painted(brush), there = l && l.mask && masks.get(l.mask);
    if (!there) { stopBrush(); return; }
    const g = brush.canvas.getContext('2d');
    g.clearRect(0, 0, brush.canvas.width, brush.canvas.height); g.drawImage(there, 0, 0);
}
// One dab, or a row of them since the last one.
function dab(p) {
    const l = find(brush.id); if (!l) return;
    if (brush.rect) { box(l, p); return; }
    const f = frameOf(l), c = brush.canvas, g = c.getContext('2d'), q = inward(f, p), sx = c.width / f.w, sy = c.height / f.h;
    const to = { x: q.x + f.w / 2, y: q.y + f.h / 2 }, from = brush.last || to, r = tip.size / 2, steps = Math.max(1, Math.ceil(Math.hypot(to.x - from.x, to.y - from.y) / (r * 0.2)));
    g.save(); g.scale(sx, sy); g.globalCompositeOperation = brush.erase ? 'destination-out' : 'source-over'; g.globalAlpha = tip.strong / 100;
    for (let i = 1; i <= steps; i++) {
        const x = from.x + (to.x - from.x) * i / steps, y = from.y + (to.y - from.y) * i / steps, paint = g.createRadialGradient(x, y, r * (1 - tip.soft / 100) * 0.98, x, y, r);
        paint.addColorStop(0, 'rgba(255,255,255,' + (tip.soft > 40 ? 0.35 : 1) + ')'); paint.addColorStop(1, 'rgba(255,255,255,0)');
        g.fillStyle = paint; g.fillRect(x - r, y - r, r * 2, r * 2);
    }
    g.restore(); brush.last = to;
    player.draw(performance.now()); drawOver();
}
// A rectangle from where the button went down to `p`, soft at its sides; a side close to the edge of the layer goes over it.
function box(l, p) {
    const f = frameOf(l), c = brush.canvas, g = c.getContext('2d'), q = inward(f, p), to = { x: (q.x + f.w / 2) * c.width / f.w, y: (q.y + f.h / 2) * c.height / f.h };
    if (!brush.start) { brush.start = to; brush.base = el('canvas', { width: c.width, height: c.height }); if (!brush.replace || brush.erase) brush.base.getContext('2d').drawImage(c, 0, 0); }
    g.clearRect(0, 0, c.width, c.height); g.drawImage(brush.base, 0, 0);
    paintBox(c, brush.start, to, tip.soft, brush.erase, tip.strong);
    player.draw(performance.now()); drawOver();
}
function paintBox(c, a, b, soft, erase, strong) {
    const g = c.getContext('2d'), feather = soft / 100 * Math.max(c.width, c.height) * 0.014, far = feather * 2 + 1;
    const out = (v, most) => v < far ? -far : v > most - far ? most + far : v;
    const x = out(Math.min(a.x, b.x), c.width), y = out(Math.min(a.y, b.y), c.height), x2 = out(Math.max(a.x, b.x), c.width), y2 = out(Math.max(a.y, b.y), c.height);
    g.save(); g.filter = 'blur(' + feather + 'px)'; g.globalCompositeOperation = erase ? 'destination-out' : 'source-over'; g.globalAlpha = strong / 100;
    g.fillStyle = '#fff'; g.fillRect(x, y, x2 - x, y2 - y); g.restore();
}
function keepMask() {
    const { id, fx, also = [], canvas: from } = brush, copy = el('canvas', { width: from.width, height: from.height });
    copy.getContext('2d').drawImage(from, 0, 0);
    strokes = strokes.then(async () => {
        const picture = await new Promise(r => copy.toBlob(r, 'image/png')), { name } = await send('upload?name=mask.png', picture), l = painted({ id, fx });
        if (!l) return;
        masks.set(name, copy); player.media.set(name, copy); l.mask = name;
        for (const other of also) { const e = painted({ id, fx: other }); if (e) e.mask = name; }
        change(true);
    }).catch(e => status(e.message, true));
}
function fillMask(full) {
    const c = brush.canvas, g = c.getContext('2d');
    g.clearRect(0, 0, c.width, c.height); if (full) { g.fillStyle = '#fff'; g.fillRect(0, 0, c.width, c.height); }
    player.draw(performance.now()); drawOver(); keepMask();
}

// What is painted, in colour over the picture, and the tip under the mouse.
function drawBrush(g) {
    const l = find(brush.id); if (!l) return;
    const f = frameOf(l), k = player.scale, c = brush.canvas, t = drawBrush.tint || (drawBrush.tint = el('canvas'));
    t.width = c.width; t.height = c.height;
    const tg = t.getContext('2d'); tg.drawImage(c, 0, 0); tg.globalCompositeOperation = 'source-in'; tg.fillStyle = '#ff5c3a'; tg.fillRect(0, 0, t.width, t.height);
    g.save(); g.translate(player.left + f.x * k, player.top + f.y * k); g.rotate(f.rot * Math.PI / 180);
    g.strokeStyle = '#ffc24b'; g.lineWidth = devicePixelRatio; g.strokeRect(-f.w * k / 2, -f.h * k / 2, f.w * k, f.h * k);
    g.globalAlpha = 0.35; g.drawImage(t, -f.w * k / 2, -f.h * k / 2, f.w * k, f.h * k); g.restore();
    if (!brush.at) return;
    if (brush.rect) return;
    g.strokeStyle = '#fff'; g.lineWidth = 1.5 * devicePixelRatio; g.beginPath(); g.arc(player.left + brush.at.x * k, player.top + brush.at.y * k, tip.size / 2 * k, 0, 7); g.stroke();
}

function brushFields(l, e) {
    const o = e || l;
    if (!brush || brush.id !== l.id || brush.fx !== (e && e.id)) return [
        row(el('button', { textContent: o.mask ? T('Repaint the place…', 'Изменить место…') : T('Only in one place…', 'Только в одном месте…'), onclick: () => startBrush(l, e) }),
            ...(o.mask ? [el('button', { textContent: T('Everywhere', 'Везде'), onclick: () => { delete o.mask; change(true); drawFields(); } })] : []))];
    const slideTip = (key, label, low, high) => {
        const range = el('input', { type: 'range', min: low, max: high, value: tip[key], oninput: () => { tip[key] = +range.value; drawOver(); } });
        return field(label, range);
    };
    const pick = (erase, text) => el('button', { className: brush.erase === erase && (erase || !brush.rect) ? 'main' : '', textContent: text, onclick: () => { brush.erase = erase; if (!erase) brush.rect = false; drawFields(); drawOver(); } });
    return [note(e && e.kind === 'depth' ? T('Paint what is near: the redder, the nearer.', 'Закрасьте то, что ближе: чем краснее, тем ближе.') : e ? T('Paint over the picture: the effect acts only where it is red.', 'Закрасьте нужное место на картинке: эффект действует только там, где красное.')
        : T('Paint over the picture: blur, bending and colours act only where it is red.', 'Закрасьте нужное место на картинке: размытие, искажение и цвета действуют только там, где красное.')),
        row(pick(false, T('Brush', 'Кисть')), pick(true, T('Eraser', 'Ластик')), el('button', { className: brush.rect ? 'main' : '', textContent: T('Rectangle', 'Прямоугольник'), ariaPressed: String(!!brush.rect), onclick: () => { brush.rect = !brush.rect; drawFields(); drawOver(); } })),
        ...(brush.rect ? [] : [slideTip('size', T('Size', 'Размер'), 10, 800)]), slideTip('soft', T('Softness', 'Мягкость'), 0, 100), slideTip('strong', T('Strength, %', 'Сила, %'), 2, 100),
        row(el('button', { textContent: T('All', 'Всё'), onclick: () => fillMask(true) }), el('button', { textContent: T('Nothing', 'Ничего'), onclick: () => fillMask(false) }),
            el('button', { className: 'main', textContent: T('Done', 'Готово'), onclick: stopBrush }))];
}
