// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// How often a web page draws at most: what it does for every picture is held back, so that it also works less.
// Animations of its style sheets go on as they are. Used by WebView.qml here and, through win_web.rs, on Windows,
// which takes what is between the two backquotes of this file.
.pragma library

var code = `
(function () {
    const frame = window.requestAnimationFrame.bind(window), cancel = window.cancelAnimationFrame.bind(window);
    const waiting = new Map();
    let least = 0, last = 0, next = -1000000000, asked = false;
    function step(now) {
        // A little early is in time: the pictures of the engine do not fall on even moments.
        if (least > 0 && now - last < least - 4 && now >= last) { frame(step); return; }
        asked = false;
        last = now;
        for (const id of Array.from(waiting.keys())) {
            const f = waiting.get(id);
            // One before it may have cancelled it.
            if (!waiting.delete(id)) continue;
            try { f(now); } catch (e) { setTimeout(function () { throw e; }); }
        }
    }
    window.requestAnimationFrame = function (f) {
        if (least === 0) return frame(f);
        waiting.set(next, f);
        if (!asked) { asked = true; frame(step); }
        return next++;
    };
    window.cancelAnimationFrame = function (id) { if (!waiting.delete(id)) cancel(id); };
    // Pictures a second; 0: as many as the engine gives.
    window.wallkilnEase = function (most) { least = most > 0 && most < 60 ? 1000 / most : 0; };
})();
`
