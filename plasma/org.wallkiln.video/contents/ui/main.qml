// SPDX-License-Identifier: GPL-3.0-or-later
// Plasma draws desktop icons above this item, so they stay visible.
import QtQuick
import org.kde.plasma.plasmoid

WallpaperItem {
    id: root

    WindowWatcher {
        id: watcher

        screenGeometry: root.parent.screenGeometry
    }

    VideoView {
        anchors.fill: parent
        source: root.configuration.VideoUrl
        paused: watcher.covered
    }

    ClockOverlay {
        anchors.fill: parent
        description: root.configuration.Overlay
        paused: watcher.covered
    }
}
