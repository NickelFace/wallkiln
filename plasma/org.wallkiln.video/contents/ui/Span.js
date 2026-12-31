// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// One wallpaper over several monitors. Every desktop shows its part of it, but
// it is played once: the first desktop with it leads, the others show the
// frames of that one. One copy of this file serves all desktops of Plasma.
.pragma library

let all = []

function decide() {
    for (const one of [...all]) {
        const same = all.filter(o => o.key === one.key)
        const leader = same.find(o => o.leads) || same[0]
        leader.leads = true
        // It rests only when nobody sees any part of it.
        const rests = same.every(o => o.rests)
        const insets = [0, 1, 2, 3].map(i => Math.max(...same.map(o => o.insets[i])))
        one.tell(leader === one ? null : leader.who, rests, insets)
    }
}

// `who` is the wallpaper item of a desktop; without a key it is forgotten.
function say(who, key, rests, insets, tell) {
    const one = all.find(o => o.who === who)
    if (key === "") {
        if (!one)
            return
        all = all.filter(o => o !== one)
    } else if (one) {
        if (one.key !== key)
            one.leads = false
        one.key = key
        one.rests = rests
        one.insets = insets
    } else {
        all.push({ who: who, key: key, rests: rests, insets: insets, tell: tell, leads: false })
    }
    decide()
}
