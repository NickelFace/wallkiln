// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// How one wallpaper gives way to the next. `src/transition.rs` has the same names.
.pragma library

// Moves of the whole picture; Curtain.qml has them.
const MOVES = ["fade", "black", "slide-h", "slide-v", "zoom", "door", "twister", "hole", "crt", "pixels"]

// The others follow a picture that WallKiln writes to `maps`: it is transparent where the old wallpaper goes
// first. `soft` is how gradually a place goes, `edge` a colour along the border.
const MAPS = {
    "fade-h": { soft: 0.35 },
    "fade-v": { soft: 0.35 },
    "circle": { soft: 0.06 },
    "radial": { soft: 0.03 },
    "clouds": { soft: 0.3 },
    "diffuse": { soft: 0.1 },
    "mosaic": { soft: 0.12 },
    "bricks": { soft: 0.05 },
    "lines": { soft: 0.05 },
    "zipper": { soft: 0.02 },
    "drip": { soft: 0.02 },
    "paint": { soft: 0.04 },
    "burn": { soft: 0.03, edge: "#ff7b1e" },
    "shatter": { soft: 0.02 },
    "bullets": { soft: 0.02 },
    "ice": { soft: 0.08, edge: "#dff3ff" },
    "boil": { soft: 0.04 },
}

const ALL = MOVES.concat(Object.keys(MAPS))

// One of them for "random", the first for a name this version does not know.
function pick(name) {
    if (name === "random")
        return ALL[Math.floor(Math.random() * ALL.length)]
    return ALL.includes(name) ? name : ALL[0]
}
