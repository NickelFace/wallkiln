// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// A wallpaper in a window of its own, for recording it (`wallkiln window`).
// Started by wallkiln-play, which gives `play.source`: what to show, as JSON.
import QtQuick
import QtQuick.Window

Window {
    id: win

    readonly property var shown: JSON.parse(play.source)
    readonly property var look: shown.look || ({})
    readonly property var grade: GraphicsInfo.api === GraphicsInfo.OpenGL ? look.grade ?? null : null
    readonly property real volume: shown.sound ? look.volume ?? 1 : 0

    title: shown.title || "WallKiln"
    color: "black"
    visible: false

    // `size` is in pixels, so that a recording has exactly that many.
    Component.onCompleted: {
        const ratio = shown.size ? Screen.devicePixelRatio : 1
        const size = shown.size || shown.usual
        width = Math.round(size[0] / ratio)
        height = Math.round(size[1] / ratio)
        show()
    }
    onClosing: Qt.quit()

    Component {
        id: coloured

        Grade {
            grade: win.grade
        }
    }

    Item {
        anchors.fill: parent
        clip: true

        Loader {
            anchors.fill: parent
            active: !!win.shown.video
            source: "VideoView.qml"
            layer.enabled: win.grade !== null
            layer.effect: coloured
            onLoaded: {
                item.rate = win.look.rate ?? 1
                item.align = win.look.align ?? "fill"
                item.shiftX = win.look.x ?? 0
                item.shiftY = win.look.y ?? 0
                item.volume = win.volume
                item.output = win.shown.output || ""
                item.source = win.shown.video
            }
        }

        Image {
            anchors.fill: parent
            source: win.shown.image || ""
            asynchronous: true
            fillMode: win.look.align === "fit" ? Image.PreserveAspectFit
                : win.look.align === "stretch" ? Image.Stretch : Image.PreserveAspectCrop
            layer.enabled: win.grade !== null
            layer.effect: coloured
        }

        // A scene draws its clocks and takes its own colours itself.
        Loader {
            id: live

            anchors.fill: parent
            active: !!win.shown.live
            source: "LiveView.qml"
            onLoaded: {
                item.program = play.program
                item.folder = win.shown.live
                if ("stretched" in item)
                    item.stretched = win.look.align === "stretch"
                if ("soundVolume" in item)
                    item.soundVolume = Qt.binding(() => sounds.item ? win.volume : 0)
            }
        }

        Loader {
            id: sounds

            active: !!win.shown.tracks && win.volume > 0
            source: "SoundPlayer.qml"
            onLoaded: {
                item.description = win.shown.tracks
                item.volume = win.volume
                item.output = win.shown.output || ""
                item.elsewhere = Qt.binding(() => live.item !== null && "soundVolume" in live.item && live.item.running)
            }
        }

        Connections {
            target: live.item
            function onSound(layer, what) {
                if (sounds.item)
                    sounds.item.command(layer, what)
            }
        }

        ClockOverlay {
            anchors.fill: parent
            description: win.shown.overlay || ""
        }

        Loader {
            anchors.fill: parent
            active: !!win.shown.web
            focus: true
            source: "WebView.qml"
            layer.enabled: win.grade !== null
            layer.effect: coloured
            onLoaded: {
                item.program = play.program
                item.store = "wallkiln-window"
                item.fps = win.look.fps ?? 0
                item.muted = win.volume <= 0
                item.volume = win.volume
                item.language = win.shown.language || "en-AU"
                item.properties = win.shown.properties || ""
                item.source = win.shown.web
                item.takeKeys()
            }
        }

        // A live scene is told where the mouse is and what the left button does.
        MouseArea {
            anchors.fill: parent
            enabled: !win.shown.web && live.item !== null
            hoverEnabled: true
            acceptedButtons: Qt.LeftButton
            onPositionChanged: mouse => live.item.pointer = Qt.point(mouse.x, mouse.y)
            onPressed: mouse => {
                live.item.pointer = Qt.point(mouse.x, mouse.y)
                live.item.button(true)
            }
            onReleased: live.item.button(false)
        }
    }
}
