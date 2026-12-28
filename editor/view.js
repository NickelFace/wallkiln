// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// view.js — what helps to look at the picture: the tools of the hand, a grid, the edges of
// all layers, the part another screen shows, and how fast it is drawn. None of it is saved
// with the wallpaper; the editor remembers it for the next time.
'use strict';
const SEEN = 'wallkiln-editor-view';
const seeing = { grid: false, edges: false, frames: false, screen: '' };
try { Object.assign(seeing, JSON.parse(localStorage.getItem(SEEN)) || {}); } catch { /* as at first */ }
const TOOLS = [['frame', '⬚', T('Frame: move, resize, turn (Q)', 'Рамка: двигать, менять размер, поворачивать (Q)'), 'KeyQ'], ['move', '✥', T('Move along a line (W)', 'Двигать вдоль оси (W)'), 'KeyW'],
    ['turn', '⟳', T('Turn (E)', 'Поворачивать (E)'), 'KeyE'], ['size', '⤢', T('Stretch (R)', 'Растягивать (R)'), 'KeyR']];
const LOOKS = [['grid', '▦', T('Grid; moved layers stick to it', 'Сетка; слои прилипают к ней')], ['edges', '▢', T('Edges of all layers', 'Границы всех слоёв')], ['frames', '◴', T('Frames a second', 'Кадров в секунду')]];
// A wallpaper fills every screen, and what does not fit is cut at its edges.
const SCREENS = [['', T('Whole wallpaper', 'Обои целиком')], ['16:9', '16:9'], ['16:10', '16:10'], ['4:3', '4:3'], ['21:9', '21:9'], ['32:9', '32:9'], ['9:16', T('Phone, 9:16', 'Телефон, 9:16')]];

function pickTool(name) {
    if (brush) stopBrush(); if (trying) tryOut(false);
    tool = name;
    for (const b of $('hands').children) { b.classList.toggle('on', b.dataset.tool === tool); b.ariaPressed = b.dataset.tool === tool; }
    drawOver();
}
function see(key, value) {
    seeing[key] = value;
    try { localStorage.setItem(SEEN, JSON.stringify(seeing)); } catch { /* not remembered */ }
    for (const b of $('looks').children) { b.classList.toggle('on', !!seeing[b.dataset.look]); b.ariaPressed = !!seeing[b.dataset.look]; }
    $('frames').hidden = !seeing.frames; $('screen').value = seeing.screen;
    if (player) { showPart(); player.wake(); drawOver(); }
}
// Between two lines of the grid: fewer pixels when one looks closer.
function gridStep() {
    const about = design.width / 16 / look.zoom;
    return [640, 320, 160, 80, 40, 20, 10, 5].find(s => s <= about) || 5;
}
// The part of the wallpaper a screen of this shape shows.
function shown(shape) {
    const [a, b] = shape.split(':').map(Number), w = Math.min(design.width, design.height * a / b), h = Math.min(design.height, design.width * b / a);
    return { x: (design.width - w) / 2, y: (design.height - h) / 2, w, h };
}
const showPart = () => { player.options.part = seeing.screen ? shown(seeing.screen) : null; };
// Drawn over the picture, under the handles.
function drawView(g, at) {
    const d = devicePixelRatio, k = player.scale;
    if (seeing.grid) {
        const s = gridStep(), [x0, y0] = at({ x: 0, y: 0 }), [x1, y1] = at({ x: design.width, y: design.height });
        g.lineWidth = d; g.strokeStyle = 'rgba(255,255,255,0.14)'; g.beginPath();
        for (let v = s; v < design.width; v += s) { g.moveTo(x0 + v * k, y0); g.lineTo(x0 + v * k, y1); }
        for (let v = s; v < design.height; v += s) { g.moveTo(x0, y0 + v * k); g.lineTo(x1, y0 + v * k); }
        g.stroke();
        g.strokeStyle = 'rgba(255,255,255,0.3)'; g.beginPath(); g.moveTo((x0 + x1) / 2, y0); g.lineTo((x0 + x1) / 2, y1); g.moveTo(x0, (y0 + y1) / 2); g.lineTo(x1, (y0 + y1) / 2); g.stroke();
    }
    if (seeing.edges) {
        g.lineWidth = d; g.strokeStyle = 'rgba(163,166,187,0.75)'; g.setLineDash([4 * d, 4 * d]);
        for (const l of design.layers) {
            if (!hasPlace(l) || l.visible === false || picked.includes(l.id)) continue;
            const f = frameOf(l);
            g.beginPath(); for (const [x, y] of CORNERS) g.lineTo(...at(outward(f, x * f.w / 2, y * f.h / 2))); g.closePath(); g.stroke();
        }
        g.setLineDash([]);
    }
    if (seeing.screen) {
        const r = shown(seeing.screen), [x, y] = at(r), w = r.w * k, h = r.h * k, [x0, y0] = at({ x: 0, y: 0 });
        g.fillStyle = 'rgba(18,19,28,0.62)'; g.beginPath(); g.rect(x0, y0, design.width * k, design.height * k); g.rect(x, y, w, h); g.fill('evenodd');
        g.lineWidth = 2 * d; g.strokeStyle = '#ffc24b'; g.setLineDash([8 * d, 6 * d]); g.strokeRect(x, y, w, h); g.setLineDash([]);
        g.fillStyle = '#ffc24b'; g.font = 12 * d + 'px "Segoe UI", "Noto Sans", sans-serif'; g.textBaseline = 'bottom'; g.textAlign = 'left';
        g.fillText(seeing.screen, x + 6 * d, y + h - 5 * d);
    }
}

// How fast the picture is drawn, and how long one frame takes. A still picture is not drawn again.
const paced = { frames: 0, spent: 0 };
const drawFrame = WallKilnPlayer.prototype.draw;
WallKilnPlayer.prototype.draw = function (now) {
    const from = performance.now();
    drawFrame.call(this, now);
    if (this === player) { paced.frames++; paced.spent += performance.now() - from; }
};
setInterval(() => {
    if (seeing.frames) $('frames').textContent = paced.frames > 1 ? T('{n} frames a second, {ms} ms each', '{n} к/с, по {ms} мс').replace('{n}', paced.frames).replace('{ms}', round(paced.spent / paced.frames, 1)) : T('Still', 'Неподвижно');
    paced.frames = paced.spent = 0;
}, 1000);

function startView() {
    $('hands').append(...TOOLS.map(([name, sign, hint]) => el('button', { textContent: sign, title: hint, ariaLabel: hint, onclick: () => pickTool(name) })));
    [...$('hands').children].forEach((b, i) => { b.dataset.tool = TOOLS[i][0]; });
    $('looks').append(...LOOKS.map(([key, sign, hint]) => el('button', { textContent: sign, title: hint, ariaLabel: hint, onclick: () => see(key, !seeing[key]) })));
    [...$('looks').children].forEach((b, i) => { b.dataset.look = LOOKS[i][0]; });
    $('screen').append(...SCREENS.map(([value, text]) => el('option', { value, textContent: text })));
    $('screen').title = $('screen').ariaLabel = T('What a screen of another shape shows', 'Что видно на экране другой формы');
    $('screen').onchange = () => see('screen', $('screen').value);
    if (!SCREENS.some(s => s[0] === seeing.screen)) seeing.screen = '';
    see('screen', seeing.screen);
    for (const b of $('hands').children) b.classList.toggle('on', b.dataset.tool === tool);
}
