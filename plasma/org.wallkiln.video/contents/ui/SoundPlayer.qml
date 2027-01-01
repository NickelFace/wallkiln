// SPDX-License-Identifier: GPL-3.0-or-later
// Sounds of a scene, played beside its video loop so music does not restart
// with the loop. Plain QtMultimedia, so it can be tested outside Plasma.
import QtQuick
import QtMultimedia

Item {
    id: sounds

    // JSON from `wallkiln` (sound.rs): [{id, files, volume, mode, mintime,
    // maxtime, silent, held}].
    property string description
    property real volume: 1
    property bool paused: false
    property string output
    // A scene drawn live plays its spatialised sounds itself: they are mute here.
    property bool elsewhere: false

    SoundDevice {
        id: devices

        wanted: sounds.output
    }

    readonly property var tracks: {
        if (description === "")
            return []
        try {
            return JSON.parse(description)
        } catch (e) {
            console.warn("WallKiln sound:", e)
            return []
        }
    }

    /// A script of the scene plays, pauses or stops the sound of a layer.
    function command(layer, what) {
        for (let i = 0; i < all.count; ++i) {
            const track = all.itemAt(i)
            if (track && track.modelData.id === layer)
                track.command(what)
        }
    }

    Repeater {
        id: all

        model: sounds.tracks

        Item {
            id: track

            required property var modelData
            readonly property var files: modelData.files || []
            readonly property string mode: modelData.mode || "loop"
            property int current: 0
            // Waiting between sounds (mode "random", or a silent start).
            property bool waiting: false
            property bool finished: false

            function pick() {
                return files.length > 1 ? Math.floor(Math.random() * files.length) : 0
            }

            function playNext() {
                waiting = false
                player.source = files[current]
                sync()
            }

            function waitThenPlay() {
                const lo = Math.max(0, modelData.mintime || 0)
                const hi = Math.max(lo, modelData.maxtime || 0)
                pause.interval = Math.max(1, (lo + Math.random() * (hi - lo)) * 1000)
                waiting = true
                sync()
            }

            function command(what) {
                if (files.length === 0)
                    return
                finished = what !== "play"
                if (what === "play") {
                    current = mode === "random" ? pick() : 0
                    // From its start, also while it still sounds.
                    if (player.playbackState !== MediaPlayer.PausedState)
                        player.stop()
                    playNext()
                    return
                }
                waiting = false
                sync()
                if (what === "stop")
                    player.stop()
            }

            function sync() {
                if (sounds.paused || finished) {
                    player.pause()
                    pause.stop()
                } else if (waiting) {
                    player.stop()
                    pause.start()
                } else {
                    player.play()
                }
            }

            Connections {
                target: sounds
                function onPausedChanged() { track.sync() }
            }

            Timer {
                id: pause

                repeat: false
                onTriggered: {
                    track.current = track.pick()
                    track.playNext()
                }
            }

            MediaPlayer {
                id: player

                // One file in a loop is played without a gap.
                loops: track.mode === "loop" && track.files.length === 1 ? MediaPlayer.Infinite : 1
                audioOutput: AudioOutput {
                    device: devices.device
                    muted: sounds.elsewhere && (track.modelData.spatial || false)
                    volume: Math.max(0, Math.min(1, (track.modelData.volume ?? 1) * sounds.volume))
                }
                onErrorOccurred: (error, message) => console.warn("WallKiln sound:", message)
                onMediaStatusChanged: {
                    if (mediaStatus !== MediaPlayer.EndOfMedia || loops === MediaPlayer.Infinite)
                        return
                    if (track.mode === "loop") {
                        track.current = (track.current + 1) % track.files.length
                        track.playNext()
                    } else if (track.mode === "random") {
                        track.waitThenPlay()
                    } else {
                        track.finished = true
                    }
                }
            }

            Component.onCompleted: {
                if (files.length === 0)
                    return
                current = mode === "random" ? pick() : 0
                if (modelData.held || false) {
                    // Ready, so that it sounds at once when a script plays it.
                    finished = true
                    player.source = files[current]
                } else if (modelData.silent || false) {
                    player.source = files[current]
                    waitThenPlay()
                } else {
                    playNext()
                }
            }
        }
    }
}
