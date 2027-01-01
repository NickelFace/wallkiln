// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The wallpapers over all windows while nobody uses the computer. Started by
// wallkiln-play, which gives `play.source`: what each screen shows, as JSON.
import QtQuick
import QtQuick.Window

Item {
    id: saver

    readonly property var desktops: JSON.parse(play.source)

    Component.onCompleted: {
        // Over the panels too where the module for it is installed, else full screen.
        let kind = Qt.createComponent("SaverLayer.qml")
        if (kind.status !== Component.Ready)
            kind = Qt.createComponent("SaverWindow.qml")
        for (const s of Qt.application.screens) {
            // A divided monitor shows several, each on its part.
            const shown = desktops.filter(d => d.screenX === s.virtualX && d.screenY === s.virtualY)
            // A screen without a wallpaper of WallKiln goes dark.
            const window = kind.createObject(null, { shown: shown, program: play.program })
            // A window opens on the screen its place is on, whatever its `screen` says.
            window.x = s.virtualX
            window.y = s.virtualY
            window.width = s.width
            window.height = s.height
            window.screen = s
            window.ended.connect(Qt.quit)
            windows.push(window)
            window.begin()
        }
        if (windows.length === 0)
            Qt.quit()
    }

    property var windows: []
}
