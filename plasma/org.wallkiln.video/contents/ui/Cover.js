// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// Whether windows hide a place on the screen together (playback.rs has the same for Windows).
.pragma library

// As much as may be seen of it still: the gaps between tiled windows.
var GAPS = 0.03

function within(screen, insets) {
    return { x: screen.x + insets[3], y: screen.y + insets[0],
             width: screen.width - insets[1] - insets[3], height: screen.height - insets[0] - insets[2] }
}

function covered(place, windows) {
    if (!(place.width > 0 && place.height > 0) || windows.length === 0)
        return false
    const right = place.x + place.width, bottom = place.y + place.height
    const cut = windows.map(w => [Math.max(place.x, w.x), Math.max(place.y, w.y), Math.min(right, w.x + w.width), Math.min(bottom, w.y + w.height)])
        .filter(w => w[2] > w[0] && w[3] > w[1])
    // Cut at every edge, each piece is hidden whole or not at all.
    // (Qt's engine has no flatMap.)
    const edges = (a, b) => Array.from(new Set(cut.map(w => w[a]).concat(cut.map(w => w[b])))).sort((m, n) => m - n)
    const xs = edges(0, 2), ys = edges(1, 3)
    let hidden = 0
    for (let i = 0; i + 1 < xs.length; i++)
        for (let j = 0; j + 1 < ys.length; j++)
            if (cut.some(w => w[0] <= xs[i] && w[2] >= xs[i + 1] && w[1] <= ys[j] && w[3] >= ys[j + 1]))
                hidden += (xs[i + 1] - xs[i]) * (ys[j + 1] - ys[j])
    return hidden >= place.width * place.height * (1 - GAPS)
}
