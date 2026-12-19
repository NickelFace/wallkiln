// SPDX-License-Identifier: GPL-3.0-or-later
// Live clocks of a scene, placed in the coordinates of its picture, which is
// cropped to fill the screen exactly like the video underneath.
import QtQuick
import QtQuick.Effects

Item {
    id: overlay

    property string description
    property bool paused: false
    property date now: new Date()

    readonly property var scene: {
        try {
            return description === "" ? null : JSON.parse(description)
        } catch (e) {
            console.warn("WallKiln clock:", e)
            return null
        }
    }
    readonly property real k: scene ? Math.max(width / scene.width, height / scene.height) : 0

    function time(item) {
        const two = n => ("0" + n).slice(-2)
        let hours = now.getHours()
        if (!item.h24)
            hours = hours % 12 || 12
        let text = two(hours) + item.delimiter + two(now.getMinutes())
        if (item.seconds)
            text += item.delimiter + two(now.getSeconds())
        return text
    }

    // The figure at place `item.digit` of HHMMSS, or -1 when the item is a text.
    function figure(item) {
        if (item.digit === undefined || item.digit === null)
            return -1
        const all = time({ h24: item.h24 !== false, delimiter: "", seconds: true })
        return Number(all[item.digit]) || 0
    }

    // One figure of a seven-segment display, filling a box of w by h.
    // The page on Windows draws the same (SCENE_PAGE in win_plasma.rs).
    function segments(g, figure, w, h) {
        const lit = ["abcdef", "bc", "abged", "abgcd", "fgbc", "afgcd", "afgedc", "abc", "abcdefg", "abcdfg"][figure]
        const t = Math.min(w, h) * 0.23, r = t / 2, gap = t * 0.1
        const left = r, right = w - r, top = r, mid = h / 2, low = h - r
        const ends = {
            a: [left, top, right, top], g: [left, mid, right, mid], d: [left, low, right, low],
            f: [left, top, left, mid], b: [right, top, right, mid],
            e: [left, mid, left, low], c: [right, mid, right, low]
        }
        for (let i = 0; i < lit.length; i++) {
            const end = ends[lit[i]]
            g.beginPath()
            if (end[1] === end[3]) {
                const x0 = end[0] + gap, x1 = end[2] - gap, y = end[1]
                g.moveTo(x0, y)
                g.lineTo(x0 + r, y - r)
                g.lineTo(x1 - r, y - r)
                g.lineTo(x1, y)
                g.lineTo(x1 - r, y + r)
                g.lineTo(x0 + r, y + r)
            } else {
                const y0 = end[1] + gap, y1 = end[3] - gap, x = end[0]
                g.moveTo(x, y0)
                g.lineTo(x + r, y0 + r)
                g.lineTo(x + r, y1 - r)
                g.lineTo(x, y1)
                g.lineTo(x - r, y1 - r)
                g.lineTo(x - r, y0 + r)
            }
            g.closePath()
            g.fill()
        }
    }

    clip: true

    Timer {
        running: overlay.scene !== null && !overlay.paused
        interval: 1000
        repeat: true
        triggeredOnStart: true
        onTriggered: overlay.now = new Date()
    }

    Repeater {
        model: overlay.scene ? overlay.scene.items : []

        Item {
            id: clock

            required property var modelData
            // Changes only with the time shown, so a figure is not redrawn every second.
            readonly property int figure: overlay.figure(modelData)

            x: (overlay.width - overlay.scene.width * overlay.k) / 2 + modelData.x * overlay.k
            y: (overlay.height - overlay.scene.height * overlay.k) / 2 + modelData.y * overlay.k
            width: modelData.width * overlay.k
            height: modelData.height * overlay.k
            opacity: modelData.alpha ?? 1

            FontLoader {
                id: face

                source: clock.modelData.font || ""
            }

            Item {
                id: digits

                anchors.fill: parent
                visible: !clock.modelData.mask
                layer.enabled: !visible

                Loader {
                    anchors.fill: parent
                    active: clock.figure >= 0

                    sourceComponent: Canvas {
                        readonly property int figure: clock.figure

                        onFigureChanged: requestPaint()
                        onWidthChanged: requestPaint()
                        onHeightChanged: requestPaint()
                        onPaint: {
                            const g = getContext("2d")
                            g.clearRect(0, 0, width, height)
                            if (figure < 0)
                                return
                            g.fillStyle = clock.modelData.color || "#ffffff"
                            overlay.segments(g, figure, width, height)
                        }
                    }
                }

                Text {
                    anchors.fill: parent
                    anchors.margins: (clock.modelData.padding || 0) * overlay.k
                    visible: clock.figure < 0
                    text: visible ? overlay.time(clock.modelData) : ""
                    color: clock.modelData.color || "#ffffff"
                    font.family: face.status === FontLoader.Ready ? face.name : "monospace"
                    // The box was made to fit the text, so fit the text to it.
                    fontSizeMode: Text.Fit
                    font.pixelSize: 2000
                    minimumPixelSize: 4
                    horizontalAlignment: clock.modelData.halign === "left" ? Text.AlignLeft
                        : clock.modelData.halign === "right" ? Text.AlignRight : Text.AlignHCenter
                    verticalAlignment: clock.modelData.valign === "top" ? Text.AlignTop
                        : clock.modelData.valign === "bottom" ? Text.AlignBottom : Text.AlignVCenter
                }
            }

            Image {
                id: mask

                anchors.fill: parent
                source: clock.modelData.mask || ""
                visible: false
                layer.enabled: true
            }

            MultiEffect {
                anchors.fill: parent
                visible: !!clock.modelData.mask
                source: digits
                maskEnabled: true
                maskSource: mask
                maskThresholdMin: 0.5
                maskSpreadAtMin: 1.0
            }
        }
    }
}
