// SPDX-License-Identifier: GPL-3.0-or-later
// The output sound goes to. Qt ties its stream to one device, which the
// sound applet cannot move, so the output is chosen here: the one named in
// WallKiln's settings, or else the default one (followed when it changes).
import QtQuick
import QtMultimedia

MediaDevices {
    id: devices

    // Description of the wanted output (its name also works where Qt gives
    // it as text); empty for the default.
    property string wanted
    readonly property var device: pick(wanted, audioOutputs, defaultAudioOutput)

    function text(id) {
        if (typeof id === "string")
            return id
        try {
            return String.fromCharCode.apply(null, new Uint8Array(id))
        } catch (e) {
            return ""
        }
    }

    function pick(wanted, outputs, fallback) {
        if (wanted === "")
            return fallback
        for (const d of outputs) {
            if (text(d.id) === wanted || d.description === wanted)
                return d
        }
        console.warn("WallKiln sound: no output", wanted, "among", outputs, "- the default one plays")
        return fallback
    }
}
