// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// timeline.js — keyframes of the picked layer, and playing them.
'use strict';
const opened = new Set(); // parts of a layer whose rows were asked for: 'l1 blur'
const percent = t => (t / player.length() * 100) + '%';

function play(on) {
    if (player.playing === on) return;
    if (on && design.loop === 'once' && player.at >= player.length()) player.at = 0;
    player.playing = on; player.last = performance.now();
    $('play').textContent = on ? '❚❚' : '▶';
    if (!on) player.at = moment();
    player.wake(); moved();
}
function goTo(t) { player.at = clamp(onStep(t), 0, player.length()); player.draw(performance.now()); moved(); }
// The moment has changed: show it everywhere without making the rows anew.
function moved() {
    $('now').textContent = design.loop === 'day' ? clockOf(Math.min(23.99, player.at / player.length() * 24)) : player.at.toFixed(2).padStart(5, '0');
    if (player.playing && design.loop === 'once' && player.at >= player.length()) { play(false); return; }
    for (const line of document.querySelectorAll('#rows .head')) line.style.left = percent(player.at);
    for (const b of document.querySelectorAll('#rows button[data-track]')) { const l = find(b.dataset.layer); if (l) b.textContent = keyHere(l, b.dataset.track) ? '◆' : '◇'; }
    drawOver(); syncFields();
}

// Follow the mouse over a lane; `to` gets the time under it.
function follow(e, lane, to, done) {
    e.preventDefault(); lane.setPointerCapture(e.pointerId);
    const time = e => { const r = lane.getBoundingClientRect(); return clamp((e.clientX - r.left) / r.width, 0, 1) * player.length(); };
    to(time(e), true);
    lane.onpointermove = e => to(time(e));
    lane.onpointerup = lane.onpointercancel = () => { lane.onpointermove = lane.onpointerup = lane.onpointercancel = null; if (done) done(); };
}

const clockOf = h => String(Math.floor(h + 1e-6)).padStart(2, '0') + ':' + String(Math.round(((h + 1e-6) % 1) * 60) % 60).padStart(2, '0');
function ruler() {
    let every = [0.5, 1, 2, 5, 10, 20, 30, 60].find(s => player.length() / s <= 14) || 60;
    const length = player.length(), lane = el('div', { className: 'lane ruler' });
    if (design.loop === 'day') every = length / 8;
    for (let t = 0; t <= length + 1e-6; t += every) { const m = el('span', { textContent: design.loop === 'day' ? clockOf(t / length * 24) : round(t, 1) }); m.style.left = percent(t); lane.append(m); }
    lane.append(el('i', { className: 'head' }));
    lane.onpointerdown = e => { play(false); follow(e, lane, goTo); };
    return el('div', { className: 'track' }, el('span', { className: 'label', textContent: design.loop === 'day' ? T('Hours', 'Часы') : T('Seconds', 'Секунды') }), lane);
}

function mark(l, track, key, lane) {
    const on = pickedKey && pickedKey.key === key, m = el('button', { className: on ? 'key on' : 'key', title: round(key.t, 2) + ' ' + T('s', 'с'), ariaLabel: T('Keyframe at ', 'Ключевой кадр, секунда ') + round(key.t, 2) });
    m.style.left = percent(key.t);
    m.onclick = () => { if (!pickedKey || pickedKey.key !== key) { pickedKey = { id: l.id, track, key }; drawTimeline(); } };
    m.onpointerdown = e => {
        e.stopPropagation(); play(false); pickedKey = { id: l.id, track, key };
        let gone = false;
        follow(e, lane, (t, first) => {
            if (first) { goTo(key.t); return; }
            const to = clamp(onStep(t), 0, player.length());
            // Two keyframes never share a moment.
            if (to === key.t || keysOf(l, track).some(k => k !== key && Math.abs(k.t - to) < STEP / 2)) return;
            key.t = to; gone = true; l.keys[track].sort((a, b) => a.t - b.t); m.style.left = percent(to); m.title = to + ' ' + T('s', 'с'); goTo(to);
        }, () => { if (gone) change(true); drawTimeline(); });
    };
    return m;
}

function trackRow(l, [track, name]) {
    const lane = el('div', { className: 'lane' }), keys = keysOf(l, track);
    const b = small('◇', T('Add or remove a keyframe here: ', 'Поставить или убрать ключевой кадр здесь: ') + name, () => {
        play(false); const there = keyHere(l, track);
        if (there) { dropKey(l, track, there); pickedKey = null; } else pickedKey = { id: l.id, track, key: keyNow(l, track) };
        useFormat(); change(true); drawTimeline(); drawLayers(); syncFields();
    });
    b.dataset.track = track; b.dataset.layer = l.id;
    lane.append(...keys.map(k => mark(l, track, k, lane)), el('i', { className: 'head' }));
    lane.onpointerdown = e => { play(false); follow(e, lane, goTo); };
    return el('div', { className: 'track' }, el('span', { className: 'label' }, b, name), lane);
}
function rowsOf(l) {
    const more = moreTracks(l), hidden = more.filter(([t]) => !keysOf(l, t).length && !opened.has(l.id + ' ' + t));
    const s = el('select', { ariaLabel: T('More to change over time…', 'Что ещё менять…') }, el('option', { value: '', textContent: T('More to change over time…', 'Что ещё менять…') }), ...hidden.map(([t, name]) => el('option', { value: t, textContent: name })));
    s.onchange = () => { opened.add(l.id + ' ' + s.value); drawTimeline(); };
    return [...tracks(l).filter(([t]) => !hidden.some(h => h[0] === t)).map(t => trackRow(l, t)), ...(hidden.length ? [el('div', { className: 'track more' }, s)] : [])];
}
// A layer that is not picked: all its keyframes in one row.
function layerRow(l) {
    const lane = el('div', { className: 'lane' }), times = new Set(Object.values(l.keys).flat().map(k => k.t));
    for (const t of times) { const m = el('span', { className: 'dot' }); m.style.left = percent(t); lane.append(m); }
    lane.append(el('i', { className: 'head' }));
    lane.onpointerdown = e => { play(false); follow(e, lane, goTo); };
    return el('div', { className: 'track' }, el('span', { className: 'label' }, el('button', { className: 'name', textContent: layerName(l), title: layerName(l), onclick: () => select([l.id]) })), lane);
}

function useFormat() { design.format = formatOf(design); }

function removeKey() {
    if (!pickedKey) return false;
    const l = find(pickedKey.id); if (!l) return false;
    dropKey(l, pickedKey.track, pickedKey.key); pickedKey = null;
    change(true); drawTimeline(); drawLayers(); syncFields();
    return true;
}
// The first keyframe again at the end, so that nothing jumps when it starts over.
function joinEnds(l) {
    const length = player.length();
    for (const [track] of tracks(l)) {
        const keys = keysOf(l, track); if (keys.length < 2) continue;
        const end = { ...clone(keys[0]), t: length };
        l.keys[track] = [...keys.filter(k => k.t < length - STEP / 2), end];
    }
    pickedKey = null; change(true); drawTimeline();
}

function drawTimeline() {
    if (drag && drag.kind !== 'frame' && $('rows').childElementCount) {
        // While a layer is dragged only a new keyframe needs new rows.
        const l = only(), count = l && l.keys ? Object.values(l.keys).flat().length : 0;
        if (count === drawTimeline.count) return;
    }
    const l = only(), rows = $('rows'), top = rows.scrollTop;
    drawTimeline.count = l && l.keys ? Object.values(l.keys).flat().length : 0;
    // Undo and other changes make the keyframes anew: find the picked one again.
    if (pickedKey) { const o = find(pickedKey.id), key = o && keysOf(o, pickedKey.track).find(k => Math.abs(k.t - pickedKey.key.t) < STEP / 2); pickedKey = key && l === o ? { ...pickedKey, key } : null; }
    const keyed = design.layers.filter(x => x.keys).reverse();
    rows.replaceChildren(ruler(), ...(l ? rowsOf(l) : keyed.map(layerRow)));
    if (!l && !keyed.length) rows.append(note(picked.length ? T('Pick one layer to give it keyframes.', 'Чтобы ставить ключевые кадры, выберите один слой.')
        : T('Pick a layer, press ◇ beside what should change, go to another second and change the layer there.', 'Выберите слой, нажмите ◇ у того, что должно меняться, перейдите на другую секунду и измените слой там.')));
    rows.scrollTop = top;
    if (document.activeElement !== $('length')) $('length').value = player.length();
    const tools = $('key-tools'); tools.replaceChildren();
    if (pickedKey) {
        const s = el('select', { ariaLabel: T('Way to the next keyframe', 'Ход к следующему кадру') }, ...EASES.map(([v, t]) => el('option', { value: v, textContent: t })));
        s.value = pickedKey.key.e; s.onchange = () => { pickedKey.key.e = s.value; change(true); };
        tools.append(el('span', { textContent: T('To the next:', 'К следующему:') }), s, el('button', { textContent: T('Remove keyframe', 'Убрать кадр'), onclick: removeKey }));
    }
    if ($('loop').value !== (design.loop || 'loop')) $('loop').value = design.loop || 'loop';
    if (l && l.keys && (design.loop || 'loop') === 'loop' && Object.values(l.keys).some(k => k.length > 1)) tools.append(el('button', { textContent: T('Join the ends', 'Замкнуть цикл'), title: T('Put the first keyframe at the end too, so that nothing jumps when it starts over', 'Повторить первый кадр в конце, чтобы при повторе не было скачка'), onclick: () => joinEnds(l) }));
    moved();
}

function startTimeline() {
    $('play').title = $('play').ariaLabel = T('Play or stop (Space)', 'Запустить или остановить (пробел)'); $('play').onclick = () => play(!player.playing);
    $('rewind').title = $('rewind').ariaLabel = T('To the start', 'В начало'); $('rewind').onclick = () => goTo(0);
    $('try').title = $('try').ariaLabel = T('Try what layers do under the mouse', 'Попробовать, что слои делают под мышью'); $('try').onclick = () => tryOut(!trying);
    $('length-label').firstChild.textContent = T('Length, s ', 'Длина, с ');
    $('loop').append(...LOOPS.map(([v, t]) => el('option', { value: v, textContent: t }))); $('loop').ariaLabel = $('loop').title = T('How the timeline plays', 'Как идёт шкала времени');
    $('loop').onchange = () => { if ($('loop').value === 'loop') delete design.loop; else design.loop = $('loop').value; player.back = false; pickedKey = null; useFormat(); change(true); refresh(); };
    $('length').oninput = () => {
        const v = +$('length').value; if (!(v >= 1 && v <= 600)) return;
        design.length = v; player.at = Math.min(player.at, v); change(); drawTimeline();
    };
    $('length').onblur = () => { $('length').value = player.length(); };
}
