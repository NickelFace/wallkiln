// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// quick.js — quick effects: looks for a picture that take one click. Each is
// made of ordinary layers and effects, which can be changed afterwards.
'use strict';
const falls = (kind, name, more) => ({ type: 'particles', kind, name, ...more });
const QUICK = [
    // The name, effects of the picture, what else changes in it, and layers in front of it.
    [T('Rain', 'Дождь'), { looks: { bright: 88 }, front: [falls('rain', T('Rain', 'Дождь'), { count: 320, color: '#cfe0ee', opacity: 75 })] }],
    [T('Snow', 'Снег'), { front: [falls('snow', T('Snow', 'Снег'), { count: 240 })] }],
    [T('Dust in the light', 'Пыль в лучах'), { front: [falls('dust', T('Dust in the light', 'Пыль в лучах'), { count: 140, color: '#fff0cf', blend: 'lighter' })] }],
    [T('Sparkles', 'Искры'), { front: [falls('fireflies', T('Sparkles', 'Искры'), { count: 60, color: '#ffe0a0', blend: 'lighter' })] }],
    [T('Rays of light', 'Лучи света'), { effects: [['rays', { cx: 72, cy: -10, long: 75, from: 60, amount: 55 }]] }],
    [T('Shine', 'Блик'), { effects: [['shine', { amount: 45, size: 260, speed: 35, wait: 4 }]] }],
    [T('Hot air', 'Горячий воздух'), { effects: [['ripple', { amount: 4, size: 45, speed: 110 }]] }],
    [T('Under water', 'Под водой'), { effects: [['ripple', { amount: 11, size: 170, speed: 40 }], ['tint', { color: '#2f8fc4', amount: 40 }], ['rays', { cx: 50, cy: -20, long: 60, from: 60, amount: 60, color: '#bfeaff' }]],
        front: [falls('bubbles', T('Bubbles', 'Пузыри'), { count: 40, opacity: 60 })] }],
    [T('Fog', 'Туман'), { front: [[-0.2, 0.86, 30], [0.3, 0.98, 22]].map(([x, y, speed]) => ({ type: 'shape', name: T('Fog', 'Туман'), shape: 'ellipse', at: [0.5 + x, y], part: [1.5, 0.42], color: '#dfe6ee', opacity: 38, blur: 90, anim: 'sway', amount: 100, speed })) }],
    [T('Follows the mouse', 'Следует за мышью'), { looks: { parallax: 25 }, larger: 1.06 }],
    [T('Soft glow', 'Мягкое сияние'), { effects: [['bloom', { amount: 45, from: 62, size: 50 }]], looks: { saturate: 112 } }],
    [T('Old film', 'Старая плёнка'), { effects: [['grain', { amount: 18, size: 2 }], ['pulse', { amount: 5, speed: 160 }]], looks: { saturate: 25, contrast: 112, bright: 96 } }],
];

// The picture they are for: the picked one, or the one at the back.
const isPicture = l => (l.type === 'image' || l.type === 'video') && l.asset;
const quickFor = () => picks().find(isPicture) || design.layers.find(isPicture);

// Put one of them into `to`, a design with the picture `id`. The new layers stand right in front of the picture.
function putQuick(to, id, of) {
    const l = to.layers.find(x => x.id === id), was = l.effects || [];
    for (const [kind, values] of of.effects || []) if ((l.effects || []).length < WallKilnEffects.MOST) l.effects = [...(l.effects || []), { ...makeEffect(l, kind), ...values }];
    if (l.effects && l.effects.length === was.length && !was.length) delete l.effects;
    Object.assign(l, of.looks);
    if (of.larger) { l.w = Math.round(Math.max(l.w, to.width * of.larger)); l.h = Math.round(Math.max(l.h, to.height * of.larger)); }
    let after = to.layers.indexOf(l);
    for (const { at, part, ...more } of of.front || []) {
        const size = part ? { w: Math.round(part[0] * to.width), h: Math.round(part[1] * to.height) } : { w: to.width, h: to.height };
        const place = at ? { x: Math.round(at[0] * to.width), y: Math.round(at[1] * to.height) } : { x: to.width / 2, y: to.height / 2 };
        to.layers.splice(++after, 0, { id: newId('l', to.layers.map(x => x.id)), ...clone(COMMON), ...clone(TYPES[more.type].make), ...place, ...size, ...more });
    }
}

let quickTurn = 0; // the present showing of the window; an older one stops drawing
async function drawQuick(l, cards) {
    const mine = ++quickTurn, c = el('canvas', { width: 400, height: Math.round(400 * design.height / design.width) });
    const only = () => ({ ...clone(design), layers: [{ ...clone(l), visible: true }] });
    // One player for all: every card is a copy of what it drew.
    const p = new WallKilnPlayer(c, only(), { editing: true }); p.paused = true;
    const loaded = () => l.type !== 'image' || p.ready(l.asset);
    for (let i = 0; i < 100 && !loaded() && mine === quickTurn; i++) await new Promise(r => setTimeout(r, 50));
    for (const [n, [, of]] of QUICK.entries()) {
        if (mine !== quickTurn) return;
        const d = only(); putQuick(d, l.id, of); p.set(d);
        const from = performance.now(); for (let i = 0; i < 14; i++) p.draw(from + i * 100);
        cards[n].getContext('2d').drawImage(c, 0, 0, cards[n].width, cards[n].height);
        await new Promise(r => setTimeout(r));
    }
}
function showQuick() {
    const l = quickFor(), d = $('quick');
    if (!l) { status(T('Add a picture first.', 'Сначала добавьте картинку.'), true); return; }
    const cards = QUICK.map(() => el('canvas', { width: 400, height: 225 })), chosen = new Set();
    const buttons = QUICK.map(([name], n) => el('button', { ariaPressed: 'false', onclick: e => {
        const on = !chosen.delete(n); if (on) chosen.add(n);
        e.currentTarget.ariaPressed = String(on); $('quick-ok').disabled = !chosen.size;
    } }, cards[n], el('span', { textContent: name })));
    d.querySelector('.cards').replaceChildren(...buttons); $('quick-ok').disabled = true;
    $('quick-ok').onclick = () => {
        d.close();
        for (const n of [...chosen].sort((a, b) => a - b)) putQuick(design, l.id, QUICK[n][1]);
        picked = [l.id]; pickedKey = null; stopBrush(); change(true); refresh();
        status(T('Added. Every part can be changed; Ctrl+Z takes it back.', 'Добавлено. Всё можно изменить, Ctrl+Z отменит.'));
    };
    d.showModal(); drawQuick(l, cards).catch(e => status(e.message, true));
}
function startQuick() {
    const d = $('quick');
    d.querySelector('h1').textContent = T('Quick effects', 'Быстрые эффекты');
    d.querySelector('p').textContent = T('Choose one or more for the picture. Nothing else has to be set.', 'Выберите один или несколько для картинки. Больше ничего настраивать не нужно.');
    $('quick-ok').textContent = T('Add', 'Добавить'); $('quick-no').textContent = T('Close', 'Закрыть'); $('quick-no').onclick = () => d.close(); d.onclose = () => { quickTurn++; };
    $('quick-open').textContent = T('Quick effects…', 'Быстрые эффекты…'); $('quick-open').onclick = showQuick;
}
