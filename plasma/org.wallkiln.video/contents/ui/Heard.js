// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The same page on several screens would play its music several times, a little
// apart. One copy of this file serves all desktops of Plasma, so it knows every
// page and names the one that is heard: the last one heard while it can, else
// the first that is neither silent nor paused.
.pragma library

let all = []

function decide() {
    for (const one of all) {
        const same = all.filter(o => o.page === one.page), able = same.filter(o => !o.silent)
        const chosen = able.find(o => o.leads) || able[0] || same[0]
        one.next = one === chosen
    }
    for (const one of [...all]) {
        if (one.leads !== one.next) {
            one.leads = one.next
            one.tell(one.leads)
        }
    }
}

// `who` is any object of the desktop; without a page it is forgotten.
function say(who, page, silent, tell) {
    let one = all.find(o => o.who === who)
    if (page === "") {
        all = all.filter(o => o !== one)
    } else if (one) {
        if (one.page !== page)
            one.leads = undefined
        one.page = page
        one.silent = silent
        one.tell = tell
    } else {
        all.push({ who: who, page: page, silent: silent, tell: tell, leads: undefined })
    }
    decide()
}
