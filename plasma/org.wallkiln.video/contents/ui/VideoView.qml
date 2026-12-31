// SPDX-License-Identifier: GPL-3.0-or-later
// Plain QtMultimedia, so it can be tested outside Plasma.
import QtQuick
import QtMultimedia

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

    // Both began at their own moment: a little faster or slower until they
    // meet, and a jump only when they are far apart.
    Timer {
        interval: 250
        repeat: true
        running: view.leader !== null && !view.paused && player.duration > 0
        onRunningChanged: if (!running) player.playbackRate = 1
        onTriggered: {
            const length = player.duration
            let late = view.leader.player.position - player.position
            // The short way round the loop.
            late -= Math.round(late / length) * length
            if (Math.abs(late) > 1500 && length > 4000) {
                const to = player.position + late
                player.playbackRate = 1
                player.position = ((to % length) + length) % length
            } else {
                player.playbackRate = Math.abs(late) < 12 ? 1 : 1 + Math.max(-0.25, Math.min(0.25, late / 500))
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
        Component.onCompleted: view.sync()
        onErrorOccurred: (error, message) => console.warn("WallKiln video:", message)
    }

    SoundDevice {
        id: devices

        wanted: view.output
    }

    VideoOutput {
        id: output

        anchors.fill: parent
        fillMode: VideoOutput.PreserveAspectCrop
    }
}
