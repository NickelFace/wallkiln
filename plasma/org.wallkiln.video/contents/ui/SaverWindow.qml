// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// One screen of the screensaver. It is silent: the wallpaper below plays the sound.
import QtQuick
import QtQuick.Window

Window {
    id: win

    // What the desktop of this screen shows, as `wallkiln` read it: one wallpaper, or one for each part.
    property var shown: []
    property string program
    signal ended()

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

    Repeater {
        model: win.shown

        Item {
            id: part

            required property var modelData
            readonly property bool span: modelData.span === "1"
            readonly property var look: {
                try {
                    return modelData.look ? JSON.parse(modelData.look) : {}
                } catch (e) {
                    return {}
                }
            }
            readonly property var grade: GraphicsInfo.api === GraphicsInfo.OpenGL ? look.grade ?? null : null

            x: modelData.x - modelData.screenX
            y: modelData.y - modelData.screenY
            width: modelData.part ? modelData.w : win.width
            height: modelData.part ? modelData.h : win.height
            clip: !!modelData.part

            Item {
                id: stage

                x: part.span ? win.all.x - part.modelData.x : 0
                y: part.span ? win.all.y - part.modelData.y : 0
                width: part.span ? win.all.width : part.width
                height: part.span ? win.all.height : part.height
                transform: Scale {
                    origin.x: part.width / 2 - stage.x
                    xScale: part.modelData.flip === "1" ? -1 : 1
                }

                Component {
                    id: coloured

                    Grade {
                        grade: part.grade
                    }
                }

                Loader {
                    anchors.fill: parent
                    active: !!part.modelData.video && !part.modelData.web
                    source: "VideoView.qml"
                    layer.enabled: part.grade !== null && !part.modelData.live
                    layer.effect: coloured
                    onLoaded: {
                        item.rate = part.look.rate ?? 1
                        item.align = part.look.align ?? "fill"
                        item.shiftX = part.look.x ?? 0
                        item.shiftY = part.look.y ?? 0
                        item.volume = 0
                        item.paused = Qt.binding(() => live.item !== null && live.item.running)
                        item.source = part.modelData.video
                    }
                }

                Image {
                    anchors.fill: parent
                    source: part.modelData.web ? "" : part.modelData.image || ""
                    asynchronous: true
                    fillMode: part.look.align === "fit" ? Image.PreserveAspectFit
                        : part.look.align === "stretch" ? Image.Stretch : Image.PreserveAspectCrop
                    layer.enabled: part.grade !== null
                    layer.effect: coloured
                }

                Loader {
                    id: live

                    anchors.fill: parent
                    active: !!part.modelData.live && part.modelData.off !== "1"
                    source: "LiveView.qml"
                    onLoaded: {
                        item.program = part.modelData.program || win.program
                        item.folder = part.modelData.live
                    }
                }

                ClockOverlay {
                    anchors.fill: parent
                    description: live.item !== null && live.item.running ? "" : part.modelData.overlay || ""
                }

                Loader {
                    anchors.fill: parent
                    active: !!part.modelData.web
                    source: "WebView.qml"
                    layer.enabled: part.grade !== null
                    layer.effect: coloured
                    onLoaded: {
                        item.fps = part.look.fps ?? 0
                        item.saver = true
                        item.part = !!part.modelData.part
                        item.store = "wallkiln-saver-" + part.modelData.x + "-" + part.modelData.y
                        item.program = part.modelData.program || win.program
                        item.language = part.modelData.language || "en-AU"
                        item.properties = part.modelData.properties || ""
                        item.source = part.modelData.web
                    }
                }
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
