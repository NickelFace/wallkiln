// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// over.js — layers of the editor over a page that was not made in it. src/editor/page.rs
// puts this behind the player and DESIGN into one function, which runs before the page's own scripts.
const at = document.currentScript.src, canvas = document.createElement('canvas'), shade = document.createElement('div');
// Above everything of the page, which still gets the mouse.
for (const e of [shade, canvas]) e.style.cssText = 'position:fixed;inset:0;width:100%;height:100%;margin:0;padding:0;border:0;max-width:none;max-height:none;display:block;background:none;pointer-events:none;z-index:2147483647';
const looks = WallKilnPlayer.looksOfPage(DESIGN.page);
if (looks) shade.style.backdropFilter = looks;
const { listener: ours } = wallKilnShow(canvas, DESIGN, { version: new URL(at).search, assets: new URL('assets/', at).href });

// The host knows one listener. The page sets its own, and both are told.
let theirs, ready = false;
const both = new Proxy({}, {
    get(_, name) {
        const own = ours[name], f = theirs && theirs[name];
        if (typeof own !== 'function') return typeof f === 'function' ? f.bind(theirs) : f;
        return (...told) => {
            try { own(...told); } catch (e) { console.error(e); }
            if (typeof f === 'function') return f.apply(theirs, told);
        };
    },
    set(_, name, v) { theirs = theirs || {}; theirs[name] = v; return true; },
    has: (_, name) => name in ours || (!!theirs && name in theirs),
});
Object.defineProperty(window, 'wallpaperPropertyListener', {
    configurable: true, enumerable: true,
    // While the page is being read it finds what it would find without the layers.
    get: () => theirs || ready ? both : undefined,
    set: v => { if (v !== both) theirs = v; },
});
const begin = () => { ready = true; if (looks) document.documentElement.append(shade); document.documentElement.append(canvas); };
if (document.readyState === 'loading') addEventListener('DOMContentLoaded', begin); else begin();
