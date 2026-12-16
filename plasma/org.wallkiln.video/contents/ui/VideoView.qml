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
