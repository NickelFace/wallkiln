// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// Where a picture of pw x ph lies on a screen of sw x sh: the same arithmetic as `showing::place` of wallkiln.
.pragma library

function place(sw, sh, pw, ph, align, x, y) {
    let w = sw, h = sh
    if (align === "center") {
        w = pw
        h = ph
    } else if (align !== "stretch") {
        const k = align === "fit" ? Math.min(sw / pw, sh / ph) : Math.max(sw / pw, sh / ph)
        w = pw * k
        h = ph * k
    }
    return { x: (sw - w) / 2 + x * w, y: (sh - h) / 2 + y * h, width: w, height: h }
}
