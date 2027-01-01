// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The lights of the keyboard and the case for a scene or a video: ten times a
// second a small picture of what is shown goes to `wallkiln led`, which says
// when OpenRGB is there and this wallpaper's pictures are wanted. Loaded
// through a Loader: without the org.wallkiln.live module, or with one from
// before `picture`, nothing happens.
import QtQuick
import org.wallkiln.live

MediaNews {
    id: lights

    property Item target
    property bool paused: false
    // Which screen, part and wallpaper the pictures are of.
    property string from
    property bool wanted: false
    readonly property bool able: typeof lights.picture === "function"

    // The program to start, once the module is known to do pictures.
    property string wallkiln

    command: "led"
    onNews: (event, value) => wanted = JSON.parse(value).devices > 0

    function begin() {
        wanted = false
        program = ""
        if (!able || wallkiln === "")
            return
        program = wallkiln
        say(from)
    }

    onWallkilnChanged: begin()
    // A new process for another wallpaper.
    onFromChanged: begin()

    property Timer timer: Timer {
        interval: 100
        repeat: true
        running: lights.wanted && !lights.paused && lights.target !== null
        onTriggered: lights.target.grabToImage(result => {
            if (lights.wanted)
                lights.picture(result.image)
        }, Qt.size(160, 90))
    }
}
