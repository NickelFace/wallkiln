// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// under.js — the page under the layers, when a web wallpaper that was not made here is edited.
// It is another site for the browser, lies behind the picture, and is moved and sized with it.
'use strict';
let pageUnder = null; // { url, names }: where the page is, and what its own settings are called

function startUnder(got) {
    if (!got) return;
    pageUnder = got;
    const frame = el('iframe', { id: 'under', src: got.url, tabIndex: -1, title: T('The page under the layers', 'Страница под слоями') }), shade = el('div', { id: 'shade' });
    // Its own site, scripts and nothing else: no windows, and it cannot lead the editor away.
    frame.setAttribute('sandbox', 'allow-scripts allow-same-origin');
    stage.prepend(frame, shade);
    const picture = new Image(); picture.onload = () => { player.options.beneath = picture; }; picture.src = 'under';
    setInterval(() => frame.contentWindow.postMessage($('demo').checked ? demoSound(performance.now() / 1000) : new Array(128).fill(0), new URL(got.url).origin), 40);
}
// Where the picture is now. Called whenever it is drawn.
function placeUnder() {
    if (!pageUnder || !player || !player.scale) return;
    const d = devicePixelRatio, place = `translate(${player.left / d}px, ${player.top / d}px) scale(${player.scale / d})`, looks = WallKilnPlayer.looksOfPage(design.page);
    for (const e of [$('under'), $('shade')]) {
        if (e.style.transform !== place) e.style.transform = place;
        if (e.style.width !== design.width + 'px') e.style.width = design.width + 'px';
        if (e.style.height !== design.height + 'px') e.style.height = design.height + 'px';
    }
    if ($('shade').dataset.looks !== looks) { $('shade').dataset.looks = looks; $('shade').style.backdropFilter = looks || 'none'; }
}
function pageFields() {
    if (!design.page) return [];
    const now = { ...WallKilnPlayer.PAGE, ...design.page };
    const one = (key, label, high) => {
        const range = el('input', { type: 'range', min: 0, max: high, step: 1, value: now[key] }), num = el('input', { type: 'number', min: 0, max: high, value: now[key], ariaLabel: label });
        const set = v => { design.page[key] = clamp(v, 0, high); change(); };
        range.oninput = () => { num.value = range.value; set(+range.value); };
        num.oninput = () => { if (num.value === '' || !isFinite(+num.value)) return; range.value = num.value; set(+num.value); };
        return field(label, el('span', { className: 'slide' }, range, num));
    };
    return [head(T('The page under the layers', 'Страница под слоями')), one('bright', T('Brightness, %', 'Яркость, %'), 200), one('contrast', T('Contrast, %', 'Контраст, %'), 200),
        one('saturate', T('Saturation, %', 'Насыщенность, %'), 200), one('hue', T('Hue', 'Оттенок'), 360), one('blur', T('Blur', 'Размытие'), 60),
        note(T('The page itself is not taken apart. Its own settings are in the library, beside the picture of the wallpaper.', 'Сама страница на части не разбирается. Её собственные настройки в библиотеке, рядом с картинкой обоев.'))];
}
