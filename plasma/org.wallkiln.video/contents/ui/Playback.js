// SPDX-License-Identifier: GPL-3.0-or-later
// What a wallpaper does (`[playback]` of WallKiln's settings): "keep" playing, "mute", "pause" or "stop". Of
// several that hold the strongest counts. And what the windows of all monitors are like together, for when a
// window counts for every screen: every desktop says its own.
.pragma library

var ORDER = ["keep", "mute", "pause", "stop"]

function rank(action) {
    return Math.max(0, ORDER.indexOf(action))
}

function strongest() {
    let most = 0
    for (let i = 0; i < arguments.length; i++)
        most = Math.max(most, rank(arguments[i]))
    return ORDER[most]
}

var said = []

// `facts` is {focused, maximized, fullscreen}, or null from a desktop that no longer shares its own.
// `hear` is called with those of all together, now and whenever they change.
function say(desktop, facts, hear) {
    said = said.filter(s => s.desktop !== desktop)
    if (facts !== null)
        said.push({ desktop: desktop, facts: facts, hear: hear })
    const all = { focused: false, maximized: false, fullscreen: false }
    for (const s of said) {
        all.focused = all.focused || s.facts.focused
        all.maximized = all.maximized || s.facts.maximized
        all.fullscreen = all.fullscreen || s.facts.fullscreen
    }
    for (const s of said)
        s.hear(all)
}
