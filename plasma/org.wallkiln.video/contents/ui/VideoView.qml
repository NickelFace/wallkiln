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
        // No AudioOutput: a wallpaper is silent.
        onSourceChanged: view.sync()
        Component.onCompleted: view.sync()
        onErrorOccurred: (error, message) => console.warn("WallKiln video:", message)
    }

    VideoOutput {
        id: output

        anchors.fill: parent
        fillMode: VideoOutput.PreserveAspectCrop
    }
}
