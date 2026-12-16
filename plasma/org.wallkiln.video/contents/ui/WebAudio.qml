// SPDX-License-Identifier: GPL-3.0-or-later
// The sound spectrum for a web page, measured by `wallkiln spectrum`.
// Loaded through a Loader: without the org.wallkiln.live module loading fails
// and the page hears silence.
import QtQuick
import org.wallkiln.live

Item {
    property alias program: spectrum.program
    property alias paused: spectrum.paused
    readonly property var levels: spectrum.levels

    AudioSpectrum {
        id: spectrum
    }
}
