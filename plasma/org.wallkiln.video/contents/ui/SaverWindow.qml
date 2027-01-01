// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// One screen of the screensaver. It is silent: the wallpaper below plays the sound.
import QtQuick
import QtQuick.Window

Window {
    id: win

    // What the desktop of this screen shows, as `wallkiln` read it.
    property var shown: ({})
    property string program
    signal ended()

    readonly property bool span: shown.span === "1"
    readonly property rect all: {
        const s = Qt.application.screens
        const x = Math.min(...s.map(o => o.virtualX)), y = Math.min(...s.map(o => o.virtualY))
        return Qt.rect(x, y, Math.max(...s.map(o => o.virtualX + o.width)) - x, Math.max(...s.map(o => o.virtualY + o.height)) - y)
    }

    color: "black"
    flags: Qt.FramelessWindowHint
    visible: false

    // Only now: a window that is already seen stays on the screen it opened on.
    function begin() {
        showFullScreen()
    }

    Item {
        id: stage

        x: win.span ? win.all.x - win.shown.x : 0
        y: win.span ? win.all.y - win.shown.y : 0
        width: win.span ? win.all.width : win.width
        height: win.span ? win.all.height : win.height
        transform: Scale {
            origin.x: win.width / 2 - stage.x
            xScale: win.shown.flip === "1" ? -1 : 1
        }

        Loader {
            anchors.fill: parent
            active: !!win.shown.video && !win.shown.web
            source: "VideoView.qml"
            onLoaded: {
                item.volume = 0
                item.paused = Qt.binding(() => live.item !== null && live.item.running)
                item.source = win.shown.video
            }
        }

        Image {
            anchors.fill: parent
            source: win.shown.web ? "" : win.shown.image || ""
            asynchronous: true
            fillMode: Image.PreserveAspectCrop
        }

        Loader {
            id: live

            anchors.fill: parent
            active: !!win.shown.live && win.shown.off !== "1"
            source: "LiveView.qml"
            onLoaded: {
                item.program = win.shown.program || win.program
                item.folder = win.shown.live
            }
        }

        ClockOverlay {
            anchors.fill: parent
            description: live.item !== null && live.item.running ? "" : win.shown.overlay || ""
        }

        Loader {
            anchors.fill: parent
            active: !!win.shown.web
            source: "WebView.qml"
            onLoaded: {
                item.saver = true
                item.store = "wallkiln-saver-" + win.shown.x + "-" + win.shown.y
                item.program = win.shown.program || win.program
                item.language = win.shown.language || "en-AU"
                item.properties = win.shown.properties || ""
                item.source = win.shown.web
            }
        }
    }

    MouseArea {
        property var from: null

        anchors.fill: parent
        hoverEnabled: true
        acceptedButtons: Qt.AllButtons
        cursorShape: Qt.BlankCursor
        // The window opening under the mouse is not a move, and a table may shake.
        onPositionChanged: mouse => {
            if (from === null)
                from = Qt.point(mouse.x, mouse.y)
            else if (Math.hypot(mouse.x - from.x, mouse.y - from.y) > 12)
                win.ended()
        }
        onPressed: win.ended()
        onWheel: win.ended()
    }

    Item {
        focus: true
        Keys.onPressed: event => {
            event.accepted = true
            win.ended()
        }
    }
}
