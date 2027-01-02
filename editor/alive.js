// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// alive.js — "Bring to life": one picture, one kind of motion, its strength, its speed and where it acts. What it adds
// are ordinary effects of the picture's layer, marked with `alive`, so the editor can change everything about them.
'use strict';
const ALIVE = [
    // The sliders: the value of the first effect they stand for, and how much of it the others get.
    { id: 'rain', name: T('Rain on glass', 'Дождь на стекле'), effects: [['drops', {}]], strength: ['amount', 5, 100, 55], speed: ['speed', 5, 200, 50] },
    { id: 'clouds', name: T('Moving clouds', 'Облака'), effects: [['drift', {}]], strength: ['amount', 10, 300, 90], speed: ['speed', 5, 150, 35], place: [0, 0, 1, 0.33] },
    { id: 'water', name: T('Water', 'Вода'), effects: [['waves', { dir: 90, size: 70 }], ['ripple', { size: 45 }]], strength: ['amount', 1, 30, 6], speed: ['speed', 10, 200, 60], part: [1, 0.8], place: [0, 0.6, 1, 1] },
    { id: 'depth', name: T('Depth', 'Глубина'), effects: [['depth', { edges: 'solid' }]], strength: ['amount', 5, 120, 40], larger: 1.06 },
];
const aliveKept = new Map(); // choice → its effects, as they were left
const pictureLayer = () => design.layers.find(l => l.type === 'image');
const aliveNow = () => ALIVE.find(a => (pictureLayer()?.effects || []).some(e => e.alive === a.id));
const aliveEffects = () => (pictureLayer().effects || []).filter(e => e.alive);

// A mask drawn here, as the brush makes them: it is a file of the wallpaper like any other.
function drawnMask(effects, draw) {
    const l = pictureLayer(), b = frameOf(l), s = 768 / Math.max(b.w, b.h), c = el('canvas', { width: Math.max(1, Math.round(b.w * s)), height: Math.max(1, Math.round(b.h * s)) });
    draw(c);
    strokes = strokes.then(async () => {
        const picture = await new Promise(r => c.toBlob(r, 'image/png')), { name } = await send('upload?name=mask.png', picture);
        masks.set(name, c); player.media.set(name, c);
        for (const e of effects) { const there = (pictureLayer().effects || []).find(x => x.id === e.id && x.alive === e.alive); if (there) there.mask = name; else e.mask = name; }
        change(true); drawAlive();
    }).catch(e => status(e.message, true));
}
const area = (effects, [x, y, x2, y2]) => drawnMask(effects, c => paintBox(c, { x: x * c.width, y: y * c.height }, { x: x2 * c.width, y: y2 * c.height }, 100, false, 100));
// Where nothing else is known, what is lower in a picture is nearer.
const slope = effects => drawnMask(effects, c => {
    const g = c.getContext('2d'), f = g.createLinearGradient(0, 0, 0, c.height);
    f.addColorStop(0.15, 'rgba(255,255,255,0.05)'); f.addColorStop(1, 'rgba(255,255,255,1)'); g.fillStyle = f; g.fillRect(0, 0, c.width, c.height);
});

function chooseAlive(a) {
    const l = pictureLayer(), was = aliveNow();
    if (was === a) return;
    stopBrush();
    if (was) aliveKept.set(was.id, aliveEffects());
    const rest = (l.effects || []).filter(e => !e.alive);
    let made = aliveKept.get(a.id);
    const fresh = !made;
    if (fresh) {
        made = [];
        for (const [kind, values] of a.effects) {
            const e = { ...makeEffect({ effects: [...rest, ...made] }, kind), ...values, alive: a.id };
            made.push(e);
        }
        const [key, , , value] = a.strength; made.forEach((e, i) => { e[key] = Math.round(value * (a.part?.[i] ?? 1)); if (a.speed) e.speed = a.speed[3]; });
    }
    l.effects = [...rest, ...made];
    // Depth looks beside the picture at its edges, so it is a little larger than the wallpaper then.
    const k = a.larger || 1;
    Object.assign(l, { w: Math.round(design.width * k), h: Math.round(design.height * k), x: design.width / 2, y: design.height / 2 });
    useFormat(); change(true);
    if (fresh && a.place) area(made, a.place);
    if (fresh && a.id === 'depth') slope(made);
    drawAlive(); drawOver();
}

function drawAlive() {
    const l = pictureLayer(), a = aliveNow(), box = $('alive'), f = [el('h2', { textContent: T('Bring to life', 'Оживить картинку') }),
        note(T('Choose what should move. The picture itself stays as it is: this is saved as a new wallpaper.', 'Выберите, что должно двигаться. Сама картинка не меняется: результат сохраняется как новые обои.')),
        el('div', { className: 'choices' }, ...ALIVE.map(x => el('button', { className: x === a ? 'on' : '', ariaPressed: String(x === a), textContent: x.name, onclick: () => chooseAlive(x) })))];
    if (!WallKilnEffects.engine()) f.push(el('p', { className: 'note said bad', textContent: T('This browser has no WebGL, which effects need.', 'В этом браузере нет WebGL, без него эффекты не работают.') }));
    if (l && a) {
        const effects = aliveEffects(), e = effects[0];
        const slider = (label, [key, low, high, first], parts) => {
            const range = el('input', { type: 'range', min: low, max: high, step: 1, value: e[key] ?? first, ariaLabel: label }), out = el('output', { textContent: range.value });
            range.oninput = () => { out.textContent = range.value; effects.forEach((x, i) => { x[key] = Math.round(range.value * (parts?.[i] ?? 1)); }); change(); };
            return field(label, el('span', { className: 'slide' }, range, out));
        };
        f.push(slider(T('Strength', 'Сила'), a.strength, a.part));
        if (a.speed) f.push(slider(T('Speed', 'Скорость'), a.speed));
        if (a.id === 'rain') f.push(slider(T('Size of drops', 'Размер капель'), ['size', 10, 80, 26]), slider(T('Mist on the glass', 'Туман на стекле'), ['mist', 0, 100, 30]));
        if (a.id === 'clouds') f.push(slider(T('Direction', 'Направление'), ['dir', -180, 180, 0]));
        if (a.id === 'depth') {
            f.push(head(T('What is near', 'Что ближе')), note(T('Move the mouse over the picture to try it. Bright or red places are near and move most.', 'Проведите мышью по картинке, чтобы увидеть. Светлые или красные места ближе и движутся сильнее.')),
                row(el('button', { textContent: e.asset ? T('Another depth picture…', 'Другая карта глубины…') : T('Depth picture…', 'Карта глубины…'), onclick: () => browse(TYPES.image.pick, names => { stopBrush(); e.asset = names[0]; change(true); drawAlive(); }) }),
                    el('button', { textContent: T('Lower is nearer', 'Ниже значит ближе'), onclick: () => { stopBrush(); delete e.asset; slope(effects); change(true); drawAlive(); } })));
            if (!e.asset) f.push(...placeFields(l, effects, false));
        } else f.push(head(T('Where it moves', 'Где двигается')), ...placeFields(l, effects, true));
    }
    f.push(row(el('button', { className: 'main', textContent: T('Save as a new wallpaper', 'Сохранить как новые обои'), disabled: !a, onclick: () => { stopBrush(); save(); } }),
        el('button', { textContent: T('Save and put on desktop', 'Сохранить и на рабочий стол'), disabled: !a, onclick: () => { stopBrush(); $('apply').onclick(); } })),
        row(el('button', { textContent: T('All the tools of the editor', 'Все инструменты редактора'), onclick: endAlive })));
    box.replaceChildren(...f);
}
function placeFields(l, effects, whole) {
    const e = effects[0], also = effects.slice(1).map(x => x.id);
    if (brush && brush.fx === e.id) return brushFields(l, e);
    const paint = rect => { startBrush(l, e); brush.also = also; brush.rect = brush.replace = rect; drawFields(); drawOver(); };
    return [row(...(whole ? [el('button', { textContent: T('Whole picture', 'Вся картинка'), onclick: () => { for (const x of effects) delete x.mask; change(true); drawAlive(); } })] : []),
        el('button', { textContent: T('Rectangle', 'Прямоугольник'), onclick: () => paint(true) }), el('button', { textContent: T('Brush', 'Кисть'), onclick: () => paint(false) }))];
}

function startAlive() {
    if (!pictureLayer()) return;
    alive = true; document.body.classList.add('alive'); $('alive').hidden = false;
    title += T(' (alive)', ' (живая)'); $('title').value = title;
    select([]); fit(); drawAlive();
}
function endAlive() {
    stopBrush(); alive = false; document.body.classList.remove('alive'); $('alive').hidden = true;
    fit(); refresh();
}
