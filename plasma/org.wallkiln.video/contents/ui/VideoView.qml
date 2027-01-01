// SPDX-License-Identifier: GPL-3.0-or-later
// Plain QtMultimedia, so it can be tested outside Plasma.
import QtQuick
import QtQuick.Window
import QtMultimedia
import "Place.js" as Place

Rectangle {
    id: view

    property string source
    property alias player: player
    // A paused player keeps the last frame and stops decoding.
    property bool paused: false
    // The video's own sound track, if it has one (0 is silent).
    property real volume: 1
    property string output
    // The same video on another monitor, whose time this one keeps.
    property var leader: null
    // How fast it plays, and how it lies on the screen (Place.js): the shifts are in parts of the picture.
    property real rate: 1
    property string align: "fill"
    property real shiftX: 0
    property real shiftY: 0
    // The size of the video's pictures, once known.
    readonly property size natural: Qt.size(output.sourceRect.width, output.sourceRect.height)
    // Where the video lies when it does not simply fill the view.
    readonly property bool placed: (align !== "fill" || shiftX !== 0 || shiftY !== 0) && natural.width > 0 && natural.height > 0
    readonly property var spot: placed
        ? Place.place(width, height, natural.width / Screen.devicePixelRatio, natural.height / Screen.devicePixelRatio, align, shiftX, shiftY)
        : ({ x: 0, y: 0, width: width, height: height })

    clip: true
    onRateChanged: player.playbackRate = rate

    // Both began at their own moment: a little faster or slower until they
    // meet, and a jump only when they are far apart.
    Timer {
        interval: 250
        repeat: true
        running: view.leader !== null && !view.paused && player.duration > 0
        onRunningChanged: if (!running) player.playbackRate = view.rate
        onTriggered: {
            const length = player.duration
            let late = view.leader.player.position - player.position
            // The short way round the loop.
            late -= Math.round(late / length) * length
            if (Math.abs(late) > 1500 && length > 4000) {
                const to = player.position + late
                player.playbackRate = view.rate
                player.position = ((to % length) + length) % length
            } else {
                player.playbackRate = view.rate * (Math.abs(late) < 12 ? 1 : 1 + Math.max(-0.25, Math.min(0.25, late / 500)))
            }
        }
    }

    function sync() {
        if (source === "")
            return
        if (paused)
            player.pause()
        else
            player.play()
    }

    onPausedChanged: sync()

    color: "black"

    MediaPlayer {
        id: player

        source: view.source
        loops: MediaPlayer.Infinite
        videoOutput: output
        audioOutput: AudioOutput {
            device: devices.device
            volume: view.volume
        }
        onSourceChanged: view.sync()
        Component.onCompleted: {
            playbackRate = view.rate
            view.sync()
        }
        onErrorOccurred: (error, message) => console.warn("WallKiln video:", message)
    }

    SoundDevice {
        id: devices

        wanted: view.output
    }

    VideoOutput {
        id: output

        x: view.spot.x
        y: view.spot.y
        width: view.spot.width
        height: view.spot.height
        fillMode: view.placed ? VideoOutput.Stretch : VideoOutput.PreserveAspectCrop
    }
}
