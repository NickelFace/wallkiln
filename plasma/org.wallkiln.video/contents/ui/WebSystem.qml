// SPDX-License-Identifier: GPL-3.0-or-later
// How busy the computer is, for a web page, told by `wallkiln system`.
// Loaded through a Loader: without the org.wallkiln.live module, or with one
// from before `command`, loading fails and the page gets no numbers.
import QtQuick
import org.wallkiln.live

MediaNews {
    command: "system"
}
