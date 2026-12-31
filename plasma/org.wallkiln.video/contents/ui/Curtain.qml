// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The last picture of the old wallpaper. It lies over the new one until that
// has something to show, and then goes away in the chosen manner.
// Loaded through a Loader: without QtQuick.Effects wallpapers change at once.
import QtQuick
import QtQuick.Effects
import "Transitions.js" as Transitions

Item {
    id: curtain

    // What the picture is taken of.
    property Item what
    // Whether the new wallpaper has something to show.
    property bool ready: false
    property string kind: "fade"
    property real seconds: 1.5
    readonly property var map: Transitions.MAPS[kind]
    // How far it is, from 0 to 1.
    property real gone: 0
    readonly property bool closed: visible

    property var grabbed: null
    property var change: null

    // Take the picture, then call `apply`, which brings the new wallpaper.
    function begin(name, apply) {
        going.stop()
        settle.stop()
        change = apply
        giveUp.restart()
        const scale = Math.min(1, 2560 / Math.max(1, what.width * Screen.devicePixelRatio)) * Screen.devicePixelRatio
        const size = Qt.size(Math.round(what.width * scale), Math.round(what.height * scale))
        const asked = what.grabToImage(result => {
            if (!change)
                return
            kind = Transitions.pick(name)
            gone = 0
            grabbed = result
            old.source = result.url
            visible = true
            Qt.callLater(covered)
        }, size)
        if (!asked)
            end()
    }

    function covered() {
        if (!change || !visible || old.status !== Image.Ready)
            return
        // Two frames later the curtain is surely on the screen.
        cover.frames = 0
        cover.running = true
    }

    function bring() {
        const apply = change
        change = null
        if (apply)
            apply()
    }

    function end() {
        going.stop()
        settle.stop()
        giveUp.stop()
        cover.running = false
        visible = false
        old.source = ""
        grabbed = null
        bring()
    }

    visible: false

    FrameAnimation {
        id: cover

        property int frames: 0

        onTriggered: {
            if (++frames < 3)
                return
            running = false
            curtain.bring()
            settle.waited = 0
            settle.restart()
        }
    }

    // A window that is not drawn gives no pictures.
    Timer {
        id: giveUp

        interval: 15000
        onTriggered: curtain.end()
    }

    Timer {
        interval: 1500
        running: curtain.change !== null
        onTriggered: curtain.end()
    }

    // The new one needs a moment: the old may still count as ready at first.
    Timer {
        id: settle

        property int waited: 0

        interval: 100
        repeat: true
        onTriggered: {
            waited += interval
            if ((waited >= 500 && curtain.ready) || waited >= 6000) {
                stop()
                going.restart()
            }
        }
    }

    NumberAnimation {
        id: going

        target: curtain
        property: "gone"
        from: 0
        to: 1
        duration: Math.max(100, curtain.seconds * 1000)
        easing.type: curtain.map ? Easing.Linear : Easing.InOutQuad
        onFinished: curtain.end()
    }

    Rectangle {
        anchors.fill: parent
        color: "black"
        visible: curtain.kind === "black" && curtain.gone > 0
        opacity: curtain.gone < 0.5 ? 1 : 2 - curtain.gone * 2
    }

    Image {
        id: old

        readonly property string kind: curtain.kind
        readonly property real gone: curtain.gone

        width: parent.width
        height: parent.height
        visible: !curtain.map && kind !== "door"
        onStatusChanged: if (status === Image.Ready) curtain.covered()
        x: kind === "slide-h" ? -width * gone : 0
        y: kind === "slide-v" ? -height * gone : 0
        opacity: kind === "fade" ? 1 - gone
            : kind === "black" ? Math.max(0, 1 - gone * 2)
            : kind === "zoom" ? 1 - gone * gone
            : kind === "pixels" ? Math.min(1, 3 - gone * 3)
            : 1
        rotation: kind === "twister" ? 720 * gone : kind === "hole" ? 180 * gone * gone : 0
        scale: kind === "zoom" ? 1 + gone * 0.8 : kind === "twister" ? 1 - gone : 1
        transform: Scale {
            origin.x: old.width / 2
            origin.y: old.height / 2
            // First it shrinks to a line, then the line to a point; a hole takes the width later than the height.
            xScale: old.kind === "crt" ? Math.min(1, 2.5 - old.gone * 2.5) : old.kind === "hole" ? Math.pow(1 - old.gone, 2) : 1
            yScale: old.kind === "crt" ? Math.max(0.006, 1 - old.gone / 0.55) : old.kind === "hole" ? Math.pow(1 - old.gone, 3) : 1
        }
        layer.enabled: curtain.map !== undefined || (kind === "pixels" && gone > 0)
        layer.smooth: kind !== "pixels"
        layer.textureSize: {
            const block = kind === "pixels" ? 1 + 90 * gone * gone : 1
            return Qt.size(Math.max(2, Math.round(width / block)), Math.max(2, Math.round(height / block)))
        }
    }

    // The two wings of the door.
    Repeater {
        model: curtain.kind === "door" ? 2 : 0

        Item {
            id: wing

            required property int index

            x: index === 0 ? -width * curtain.gone : width + width * curtain.gone
            width: curtain.width / 2
            height: curtain.height
            clip: true

            Image {
                x: wing.index === 0 ? 0 : -wing.width
                width: curtain.width
                height: curtain.height
                source: old.source
            }
        }
    }

    // Transparent where it goes first, solid where it goes last.
    Image {
        id: drawn

        source: curtain.map ? Qt.resolvedUrl("maps/" + curtain.kind + ".png") : ""
        visible: false
        layer.enabled: true
        layer.smooth: true
    }

    // The glow along the border: the same map a little behind.
    Rectangle {
        id: glow

        anchors.fill: parent
        visible: false
        layer.enabled: curtain.map !== undefined && curtain.map.edge !== undefined
        color: curtain.map && curtain.map.edge ? curtain.map.edge : "black"
    }

    MultiEffect {
        anchors.fill: parent
        visible: glow.layer.enabled
        source: glow
        maskEnabled: true
        maskSource: drawn
        maskThresholdMin: Math.max(0, curtain.gone * 1.04 - 0.04)
        maskSpreadAtMin: 0.04
    }

    MultiEffect {
        anchors.fill: parent
        visible: curtain.map !== undefined
        source: old
        maskEnabled: true
        maskSource: drawn
        maskThresholdMin: curtain.gone
        maskSpreadAtMin: curtain.map ? curtain.map.soft : 0
    }
}
