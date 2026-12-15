// SPDX-License-Identifier: GPL-3.0-or-later
// Counts page loads that did not survive. Unlike the settings of Plasma it can
// be forced to disk before the engine starts.
import QtCore
import QtQuick

Item {
    Settings {
        id: store

        location: StandardPaths.writableLocation(StandardPaths.GenericStateLocation) + "/wallkiln-web.conf"
        property string starts: "{}"
    }

    function read() {
        try {
            return JSON.parse(store.starts)
        } catch (e) {
            return {}
        }
    }

    function write(all) {
        store.starts = JSON.stringify(all)
        store.sync()
    }

    // False after two starts in a row that never reported being alive.
    function start(key) {
        const all = read()
        const count = all[key] || 0
        if (count >= 2)
            return false
        all[key] = count + 1
        write(all)
        return true
    }

    function survived(key) {
        const all = read()
        delete all[key]
        write(all)
    }
}
