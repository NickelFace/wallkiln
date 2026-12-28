// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// layers.js — the list of layers on the left, the front one at the top.
'use strict';
const DRAGGED = 'text/wallkiln-layer';
const folded = new Set(); // groups whose layers are not listed

const layerName = l => l.type === 'text' ? l.text.split('\n')[0] || l.name : l.name;

function listRow(ids, name, sign, more) {
    const all = ids.map(find), locked = all.every(l => l.locked), off = all.every(l => l.visible === false);
    const hint = text => text + ': ' + name;
    const li = el('li', { className: [ids.every(id => picked.includes(id)) && 'on', off && 'off', more.className].filter(Boolean).join(' '), draggable: true },
        ...(more.before || []),
        el('button', { className: 'name', textContent: sign + '  ' + name, title: name, onclick: e => e.shiftKey || e.ctrlKey || e.metaKey ? toggle(ids) : select(ids), ondblclick: more.rename || null }),
        small(locked ? '🔒' : '🔓', hint(locked ? T('Unlock', 'Открепить') : T('Lock', 'Закрепить')), () => { for (const l of all) if (locked) delete l.locked; else l.locked = true; change(true); refresh(); }, { className: locked ? 'tiny' : 'tiny faint' }),
        small(off ? '○' : '●', hint(off ? T('Show', 'Показать') : T('Hide', 'Скрыть')), () => { for (const l of all) l.visible = off; change(true); refresh(); }),
        small('✕', hint(T('Delete', 'Удалить')), () => { select(ids); remove(); }, { className: 'tiny only-on' }),
        small('▲', hint(T('Forward', 'Выше')), () => step(ids, 1)),
        small('▼', hint(T('Back', 'Ниже')), () => step(ids, -1)));
    const upper = e => { const r = li.getBoundingClientRect(); return e.clientY < r.top + r.height / 2; };
    li.ondragstart = e => e.dataTransfer.setData(DRAGGED, ids.join(' '));
    li.ondragover = e => {
        if (!e.dataTransfer.types.includes(DRAGGED)) return;
        e.preventDefault();
        li.classList.toggle('over', upper(e)); li.classList.toggle('under', !upper(e));
    };
    li.ondragleave = () => li.classList.remove('over', 'under');
    li.ondrop = e => {
        const dragged = e.dataTransfer.getData(DRAGGED); if (!dragged) return;
        e.preventDefault(); e.stopPropagation(); li.classList.remove('over', 'under');
        moveBeside(dragged.split(' '), upper(e) ? ids[ids.length - 1] : ids[0], upper(e));
    };
    return li;
}

function groupRow(id) {
    const ids = design.layers.filter(l => l.group === id).map(l => l.id), name = (design.groups || {})[id] || T('Group', 'Группа'), shut = folded.has(id);
    const fold = small(shut ? '▸' : '▾', shut ? T('Show its layers', 'Показать слои') : T('Hide its layers', 'Свернуть'), () => { if (shut) folded.delete(id); else folded.add(id); drawLayers(); });
    const rename = () => {
        const n = (prompt(T('Name of the group', 'Название группы'), name) || '').trim();
        if (n) { design.groups = { ...design.groups, [id]: n.slice(0, 60) }; change(true); drawLayers(); }
    };
    return listRow(ids, name, '❐', { className: 'group', before: [fold], rename });
}

function drawLayers() {
    const list = $('layers'); list.replaceChildren();
    let last = null;
    for (const l of [...design.layers].reverse()) {
        if (l.group && l.group !== last) list.append(groupRow(l.group));
        last = l.group || null;
        if (l.group && folded.has(l.group)) continue;
        list.append(listRow([l.id], layerName(l) + (l.keys ? '  ◆' : ''), TYPES[l.type].sign, { className: l.group ? 'member' : '' }));
    }
    if (!design.layers.length) list.append(el('li', { className: 'note', textContent: T('Nothing yet: add a layer above or drop a file onto the picture.', 'Пока пусто: добавьте слой выше или перетащите файл на картинку.') }));
}
