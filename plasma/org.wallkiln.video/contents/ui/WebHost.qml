// SPDX-License-Identifier: GPL-3.0-or-later
// A web wallpaper inside wallkiln-web, the process that draws it for Plasma.
// `storeName` and `storePath` come from there, everything else from
// WebRemote.qml as lines of JSON.
import QtQuick

Item {
    id: host

    // A line for Plasma.
    signal asked(string line)

    // Nothing is drawn meanwhile, so that Plasma keeps the last frame.
    readonly property bool still: page.hidden
    // The most frames a second Plasma is given; 0: as many as it can.
    readonly property int fps: page.most

    function order(line) {
        let what
        try {
            what = JSON.parse(line)
        } catch (e) {
            console.warn("WallKiln web:", e)
            return
        }
        if (what.set) {
            // The page starts with everything else in place.
            for (const name in what.set) {
                if (name !== "source")
                    page[name] = what.set[name]
            }
            if ("source" in what.set)
                page.source = what.set.source
        } else if (what.call === "move") {
            page.pointerMoved(Qt.point(what.with[0], what.with[1]))
        } else if (what.call === "button") {
            page.pointerButton(what.with[0], Qt.point(what.with[1], what.with[2]))
        } else if (what.call === "key") {
            page.key(what.with[0], what.with[1], what.with[2])
        } else if (what.call === "played") {
            page.played(what.with[0])
        }
    }

    Component.onCompleted: {
        page.keptIn = storePath
        page.store = storeName
    }

    WebView {
        id: page

        anchors.fill: parent
        // Plasma starts a new process, as after any crash.
        onDied: Qt.exit(7)
        onWantsKeysChanged: host.asked(JSON.stringify({ keys: wantsKeys }))
        onPlayAsked: (query, data) => host.asked(JSON.stringify({ play: [query, data] }))
    }
}
