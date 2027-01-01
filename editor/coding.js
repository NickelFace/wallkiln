// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// coding.js — the window in which the code of a layer, or of the whole wallpaper, is written.
'use strict';
const EXAMPLES = [
    [T('Goes in a circle', 'Ходит по кругу'), `// ${T('The place of the layer in the design is the middle of the circle.', 'Место слоя в проекте — середина круга.')}
const middle = { x: thisLayer.x, y: thisLayer.y };
const radius = 200;

function update() {
    const a = engine.runtime * 0.8;
    thisLayer.x = middle.x + Math.cos(a) * radius;
    thisLayer.y = middle.y + Math.sin(a) * radius;
}
`],
    [T('Looks at the mouse', 'Смотрит на курсор'), `function update() {
    const mouse = input.cursorWorldPosition;
    const a = Math.atan2(mouse.y - thisLayer.y, mouse.x - thisLayer.x);
    // ${T('Turn a little at a time, the short way round.', 'Поворачиваться понемногу и по короткому пути.')}
    const want = a * 180 / Math.PI;
    const way = ((want - thisLayer.rot + 540) % 360 + 360) % 360 - 180;
    thisLayer.rot += way * Math.min(1, engine.frametime * 5);
}
`],
    [T('Runs away from the mouse', 'Убегает от курсора'), `const home = { x: thisLayer.x, y: thisLayer.y };

function update() {
    const mouse = input.cursorWorldPosition;
    const dx = thisLayer.x - mouse.x, dy = thisLayer.y - mouse.y;
    const far = Math.hypot(dx, dy) || 1, part = Math.min(1, engine.frametime * 4);
    const push = input.cursorSeen ? Math.max(0, 400 - far) : 0;
    thisLayer.x += (home.x - thisLayer.x) * part + dx / far * push * part;
    thisLayer.y += (home.y - thisLayer.y) * part + dy / far * push * part;
}
`],
    [T('Counts clicks', 'Считает щелчки'), `// ${T('For a text layer.', 'Для слоя с текстом.')}
let clicks = 0;

function cursorClick() {
    clicks++;
    thisLayer.text = '${T('Clicks: ', 'Щелчков: ')}' + clicks;
}
function cursorEnter() { thisLayer.color = '#ffc24b'; }
function cursorLeave() { thisLayer.color = null; } // ${T('as it is in the design', 'как в проекте')}
`],
    [T('Greets by the hour', 'Приветствует по времени'), `// ${T('For a text layer.', 'Для слоя с текстом.')}
function update() {
    const hour = engine.timeOfDay * 24;
    thisLayer.text = hour < 5 ? '${T('Good night', 'Доброй ночи')}' : hour < 12 ? '${T('Good morning', 'Доброе утро')}' : hour < 18 ? '${T('Good afternoon', 'Добрый день')}' : '${T('Good evening', 'Добрый вечер')}';
}
`],
    [T('Colour from the sound', 'Цвет от звука'), `let heat = 0;

function update() {
    heat += (engine.bass - heat) * Math.min(1, engine.frametime * 8);
    thisLayer.hue = heat * 180;
    thisLayer.glow = heat * 100;
}
`],
    [T('Steered with the arrow keys', 'Управляется стрелками'), `// ${T('Click the desktop first: then the keys are for the wallpaper.', 'Сначала щёлкните по рабочему столу: тогда клавиши достаются обоям.')}
function update() {
    const step = 500 * engine.frametime;
    if (input.isDown('ArrowLeft')) thisLayer.x -= step;
    if (input.isDown('ArrowRight')) thisLayer.x += step;
    if (input.isDown('ArrowUp')) thisLayer.y -= step;
    if (input.isDown('ArrowDown')) thisLayer.y += step;
    thisLayer.x = Math.max(0, Math.min(thisScene.width, thisLayer.x));
    thisLayer.y = Math.max(0, Math.min(thisScene.height, thisLayer.y));
}
`],
    [T('Draws a trail of the mouse', 'Рисует след курсора'), `// ${T('For a layer “Drawn by code” as large as the wallpaper.', 'Для слоя «Рисунок из кода» размером со все обои.')}
const trail = [];

function draw(g, width, height) {
    const mouse = input.cursorWorldPosition;
    trail.push({ x: mouse.x - thisLayer.x + width / 2, y: mouse.y - thisLayer.y + height / 2 });
    if (trail.length > 40) trail.shift();
    g.strokeStyle = '#ffc24b';
    g.lineCap = 'round';
    for (let i = 1; i < trail.length; i++) {
        g.globalAlpha = i / trail.length;
        g.lineWidth = 14 * i / trail.length;
        g.beginPath();
        g.moveTo(trail[i - 1].x, trail[i - 1].y);
        g.lineTo(trail[i].x, trail[i].y);
        g.stroke();
    }
}
`],
    [T('Remembers clicks', 'Помнит щелчки'), `// ${T('For a text layer. The number is still there after a restart.', 'Для слоя с текстом. Число сохраняется после перезапуска.')}
let clicks = storage.get('clicks', 0);

function init() { thisLayer.text = '${T('Clicks: ', 'Щелчков: ')}' + clicks; }
function cursorClick() {
    storage.set('clicks', ++clicks);
    thisLayer.text = '${T('Clicks: ', 'Щелчков: ')}' + clicks;
}
`],
    [T('Leaves a trail of copies', 'Оставляет след из копий'), `let last = 0;
const trail = [];

function update() {
    for (const t of trail) t.opacity -= 60 * engine.frametime;
    while (trail.length && trail[0].opacity <= 0) thisScene.removeLayer(trail.shift());
    if (engine.runtime - last < 0.1) return;
    last = engine.runtime;
    const copy = thisScene.copyLayer(thisLayer);
    copy.opacity = 60;
    trail.push(copy);
}
`],
];
const CODE_HELP = () => [
    ['function init()', T('once, when the wallpaper starts', 'один раз, когда обои запускаются')],
    ['function update(seconds)', T('before every picture', 'перед каждым кадром')],
    ['cursorClick(p), cursorEnter(p), cursorLeave(p), cursorMove(p)', T('the mouse on this layer; cursorMove anywhere; p.x, p.y', 'мышь на этом слое; cursorMove — где угодно; p.x, p.y')],
    ['thisLayer.x, y, rot, opacity, w, h, size, text, color, visible, blur, glow, hue…', T('values of this layer; null gives back the one of the design', 'значения этого слоя; null возвращает то, что в проекте')],
    ['thisScene.getLayer(\'' + T('Moon', 'Луна') + '\')', T('another layer by its name; also thisScene.layers, width, height', 'другой слой по названию; ещё thisScene.layers, width, height')],
    ['engine.runtime, frametime, timeOfDay', T('seconds since the start and since the last picture; the day from 0 to 1', 'секунды с запуска и с прошлого кадра; сутки от 0 до 1')],
    ['engine.bass, engine.audio[0…63]', T('the sound that is playing, 0 to 1, low tones first', 'звук, который играет, от 0 до 1, сначала низкие')],
    ['input.cursorWorldPosition', T('where the mouse is, in pixels of the design', 'где курсор, в точках проекта')],
    ['function draw(g, width, height)', T('makes the picture of a layer “Drawn by code”; g is a canvas, empty each time; return false keeps the last one', 'рисует слой «Рисунок из кода»; g — холст, каждый раз пустой; return false оставляет прошлую картинку')],
    ['keyDown(k), keyUp(k), input.isDown(\'ArrowLeft\')', T('the keyboard, after a click on the desktop; k.code is the key, k.key its letter', 'клавиатура после щелчка по рабочему столу; k.code — клавиша, k.key — её буква')],
    ['settings.s1, function settingsChanged()', T('what people chose under Settings for others', 'что выбрано в «Настройках для других»')],
    ['storage.get(name, other), storage.set(name, value)', T('kept until the next start', 'сохраняется до следующего запуска')],
    ['thisScene.copyLayer(layer), removeLayer(copy)', T('up to 200 copies while the wallpaper runs', 'до 200 копий, пока обои работают')],
    ['engine.media.title, artist, album, playing, position, duration, color; function mediaChanged()', T('what the media player plays', 'что играет медиаплеер')],
    ['shared.' + T('anything', 'что_угодно'), T('what the code of all layers can see', 'то, что видит код всех слоёв')],
    ['console.log(…)', T('shows here while you try', 'выводится здесь во время пробы')],
];

// What the code said last, by layer; '' is the wallpaper.
const said = new Map();
function heardCode(m) {
    if (m.kind === 'error') said.set(m.id, { bad: true, text: m.text }); else if (!(said.get(m.id) || {}).bad) said.set(m.id, { text: m.text });
    if (m.kind === 'error') status(T('Code of ', 'Код: ') + codeName(m.id) + ': ' + m.text, true);
    for (const e of document.querySelectorAll('[data-code]')) showSaid(e);
}
const codeName = id => { const l = find(id); return l ? layerName(l) : T('the wallpaper', 'обои'); };
function showSaid(e) { const s = said.get(e.dataset.code); e.textContent = s ? s.text : ''; e.classList.toggle('bad', !!(s && s.bad)); }

// The line beside the settings of a layer or of the wallpaper.
function codeFields(o) {
    const id = o === design ? '' : o.id, e = el('p', { className: 'note said' }); e.dataset.code = id; showSaid(e);
    return [head(T('Code', 'Код')), row(el('button', { textContent: o.code ? T('Change the code…', 'Изменить код…') : T('Write code…', 'Написать код…'), onclick: () => openCode(o) }),
        ...(o.code ? [el('button', { textContent: T('Remove', 'Убрать'), onclick: () => { delete o.code; said.delete(id); change(true); drawFields(); } })] : [])), e,
        ...(o.code ? [note(T('It runs while you try the wallpaper (☝ above the timeline) and on the desktop.', 'Работает, когда вы пробуете обои (☝ над шкалой времени), и на рабочем столе.'))] : []),
        ...(Object.keys(player.memory).length ? [row(el('button', { textContent: T('Forget what the code kept here', 'Стереть память кода'), onclick: () => { player.memory = {}; drawFields(); } }))] : [])];
}

let coding = null, checker = null, checking = 0;
function openCode(o) {
    if (trying) tryOut(false);
    coding = o; const id = o === design ? '' : o.id, d = $('code'), t = $('code-text');
    $('code-title').textContent = T('Code of ', 'Код: ') + codeName(id); t.value = o.code || ''; $('code-said').dataset.code = id; showSaid($('code-said'));
    $('code-help').replaceChildren(...CODE_HELP().flatMap(([a, b]) => [el('dt', {}, el('code', { textContent: a })), el('dd', { textContent: b })]));
    const s = $('code-examples'); s.replaceChildren(el('option', { value: '', textContent: T('Put in an example…', 'Вставить пример…') }), ...EXAMPLES.map(([name], i) => el('option', { value: i, textContent: name })));
    d.showModal(); t.focus();
}
// GLSL of an effect of one's own, under its values.
function shaderFields(l, e) {
    const t = el('textarea', { className: 'glsl', rows: 12, spellcheck: false, wrap: 'off', maxLength: WallKilnEffects.LONGEST, value: WallKilnEffects.codeOf(e), ariaLabel: T('Shader', 'Шейдер') }), said = el('p', { className: 'note said' });
    said.dataset.shader = l.id + ' ' + e.id; showShader(said);
    t.oninput = () => { if (t.value === WallKilnEffects.KINDS.shader.code) delete e.code; else e.code = t.value; change(); };
    t.onkeydown = x => { if (x.key !== 'Tab' || x.shiftKey || x.ctrlKey || x.altKey) return; x.preventDefault(); t.setRangeText('    ', t.selectionStart, t.selectionEnd, 'end'); t.oninput(); };
    return [t, said, note(T('Write vec4 paint(vec2 uv) for a new colour, or vec2 bend(vec2 uv) for how many pixels to look away. at(uv) is the picture, time counts seconds, mouse is where the mouse is, bass is the music. value1 to value4, color and color2 are the fields above.', 'Напишите vec4 paint(vec2 uv), чтобы задать новый цвет, или vec2 bend(vec2 uv), чтобы сдвинуть картинку на столько пикселей. at(uv) — картинка, time — секунды, mouse — где курсор, bass — музыка. value1–value4, color и color2 — поля выше.'))];
}
function showShader(p) { const wrong = player.wrong.get(p.dataset.shader) || ''; p.textContent = wrong; p.classList.toggle('bad', !!wrong); }
function heardShader() { for (const p of document.querySelectorAll('[data-shader]')) showShader(p); }

function codeChanged() {
    const t = $('code-text').value, id = $('code-said').dataset.code;
    if (t.trim()) coding.code = t; else delete coding.code;
    said.delete(id); showSaid($('code-said')); change();
    clearTimeout(checking); checking = setTimeout(() => checkCode(coding, id), 500);
}
// Only whether it can be read, without running its events.
function checkCode(o, id) {
    if (checker) checker.end(); checker = null;
    if (!o || !o.code) return;
    const c = checker = new WallKilnScripts(player, [{ id, code: o.code }], heardCode, true);
    c.done = () => { if (c.ready && !c.ended) { c.end(); if (checker === c) checker = null; } };
}
function startCoding() {
    const d = $('code'), t = $('code-text');
    t.placeholder = 'function update() {\n    thisLayer.rot += 10 * engine.frametime;\n}'; t.maxLength = WallKilnScripts.LONGEST; t.ariaLabel = T('Code', 'Код');
    t.oninput = codeChanged;
    t.onkeydown = e => {
        if (e.key !== 'Tab' || e.shiftKey || e.ctrlKey || e.altKey) return;
        e.preventDefault(); t.setRangeText('    ', t.selectionStart, t.selectionEnd, 'end'); codeChanged();
    };
    $('code-examples').ariaLabel = T('Examples', 'Примеры');
    $('code-examples').onchange = e => { const x = EXAMPLES[e.target.value]; e.target.value = ''; if (x) { t.setRangeText((t.value && !t.value.endsWith('\n') ? '\n' : '') + x[1], t.value.length, t.value.length, 'end'); codeChanged(); t.focus(); } };
    $('code-try').textContent = T('Try it', 'Попробовать'); $('code-try').onclick = () => { d.close(); tryOut(true); };
    $('code-ok').textContent = T('Done', 'Готово'); $('code-ok').onclick = () => d.close();
    d.onclose = () => { if (held) keep(); coding = null; drawFields(); };
}
