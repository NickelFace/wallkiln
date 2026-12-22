// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// ui.js — words, and the small parts the editor's page is made of.
'use strict';
const $ = id => document.getElementById(id);
// The language is chosen in WallKiln's settings; words.js brings it and its
// words, keyed by the English text. Russian is also written beside the English.
const LANGUAGE = globalThis.WALLKILN_LANGUAGE || 'en-AU';
const WORDS = globalThis.WALLKILN_WORDS || {};
const RU = LANGUAGE === 'ru';
const T = (en, ru) => WORDS[en] ?? (RU && ru !== undefined ? ru : en);
const el = (tag, props, ...kids) => { const e = Object.assign(document.createElement(tag), props); e.append(...kids); return e; };
const clone = v => JSON.parse(JSON.stringify(v));
const clamp = (v, low, high) => Math.max(low, Math.min(high, v));
const round = (v, n) => Math.round(v * 10 ** (n || 0)) / 10 ** (n || 0);

function status(text, bad) {
    $('status').textContent = $('status').title = text;
    $('status').classList.toggle('bad', !!bad);
}
// A button with only a sign on it.
const small = (sign, hint, act, more) => el('button', { className: 'tiny', textContent: sign, title: hint, ariaLabel: hint, onclick: act, ...more });
const head = text => el('h2', { textContent: text });
const note = text => el('p', { className: 'note', textContent: text });
const row = (...kids) => el('div', { className: 'row' }, ...kids);
const field = (label, control) => el('label', { className: 'field' }, el('span', { textContent: label }), control);
