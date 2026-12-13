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

            x: (overlay.width - overlay.scene.width * overlay.k) / 2 + modelData.x * overlay.k
            y: (overlay.height - overlay.scene.height * overlay.k) / 2 + modelData.y * overlay.k
            width: modelData.width * overlay.k
            height: modelData.height * overlay.k
            opacity: modelData.alpha

            FontLoader {
                id: face

                source: clock.modelData.font || ""
            }

            Item {
                id: digits

                anchors.fill: parent
                visible: !clock.modelData.mask
                layer.enabled: !visible

                Text {
                    anchors.fill: parent
                    anchors.margins: clock.modelData.padding * overlay.k
                    text: overlay.time(clock.modelData)
                    color: clock.modelData.color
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
