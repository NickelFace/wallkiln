// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// brush.js — painting where the effects of a layer act. The mask is a picture
// over the layer's box; its alpha says how strongly. Every stroke becomes a new
// file, so that undo finds the earlier one.
'use strict';
let brush = null; // { id, fx, canvas, erase } while painting; fx is the effect, or nothing for the layer itself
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
function keepMask() {
    const { id, fx } = brush, from = brush.canvas, copy = el('canvas', { width: from.width, height: from.height });
    copy.getContext('2d').drawImage(from, 0, 0);
    strokes = strokes.then(async () => {
        const picture = await new Promise(r => copy.toBlob(r, 'image/png')), { name } = await send('upload?name=mask.png', picture), l = painted({ id, fx });
        if (!l) return;
        masks.set(name, copy); player.media.set(name, copy); l.mask = name;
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
    const pick = (erase, text) => el('button', { className: brush.erase === erase ? 'main' : '', textContent: text, onclick: () => { brush.erase = erase; drawFields(); } });
    return [note(e && e.kind === 'depth' ? T('Paint what is near: the redder, the nearer.', 'Закрасьте то, что ближе: чем краснее, тем ближе.') : e ? T('Paint over the picture: the effect acts only where it is red.', 'Закрасьте нужное место на картинке: эффект действует только там, где красное.')
        : T('Paint over the picture: blur, bending and colours act only where it is red.', 'Закрасьте нужное место на картинке: размытие, искажение и цвета действуют только там, где красное.')),
        row(pick(false, T('Brush', 'Кисть')), pick(true, T('Eraser', 'Ластик'))),
        slideTip('size', T('Size', 'Размер'), 10, 800), slideTip('soft', T('Softness', 'Мягкость'), 0, 100), slideTip('strong', T('Strength, %', 'Сила, %'), 2, 100),
        row(el('button', { textContent: T('All', 'Всё'), onclick: () => fillMask(true) }), el('button', { textContent: T('Nothing', 'Ничего'), onclick: () => fillMask(false) }),
            el('button', { className: 'main', textContent: T('Done', 'Готово'), onclick: stopBrush }))];
}
