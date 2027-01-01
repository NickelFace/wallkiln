// SPDX-License-Identifier: GPL-3.0-or-later
// Plasma draws desktop icons above this item, so they stay visible.
// What plays the wallpaper is in Part.qml: one for the monitor, or one for each of its parts.
import QtQuick
import QtQuick.Window
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import "Parts.js" as Parts

WallpaperItem {
    id: root

    // Where its parts are; one over everything unless the monitor is divided.
    readonly property var parts: Parts.cut(root.configuration.Split, root.width, root.height)
    // The part the mouse was over last: the menu is for it, and the keys.
    property var pointed: null
    readonly property var chosen: pointed || first
    readonly property bool still: chosen === null || chosen.off
    readonly property bool scene: chosen !== null && chosen.hasLive
    readonly property bool moves: (scene && !still) || (chosen !== null && chosen.page !== "")

    // Where this wallpaper is. Plasma 6.6 can leave a desktop without a screen
    // number (seen after login): then its screenGeometry is empty, and the
    // window this item is shown in still knows its monitor.
    readonly property rect screenRect: root.parent && root.parent.screenGeometry.width > 0
        ? root.parent.screenGeometry
        : Qt.rect(Screen.virtualX, Screen.virtualY, Screen.width, Screen.height)
    // What panels cover at each side: [top, right, bottom, left].
    readonly property var insets: {
        const free = root.parent ? root.parent.availableScreenRect : undefined
        const w = screenRect.width, h = screenRect.height
        if (!free || free.width <= 0 || free.height <= 0)
            return [0, 0, 0, 0]
        return [free.y, w - free.x - free.width, h - free.y - free.height, free.x].map(v => Math.max(0, Math.round(v)))
    }
    onInsetsChanged: console.info("WallKiln: panels cover", insets.join(" "), "on", screenRect.x + "," + screenRect.y)

    // All monitors together.
    readonly property rect allScreens: {
        let left = Infinity, top = Infinity, right = -Infinity, bottom = -Infinity
        const screens = Application.screens
        for (let i = 0; i < screens.length; i++) {
            const s = screens[i]
            left = Math.min(left, s.virtualX)
            top = Math.min(top, s.virtualY)
            right = Math.max(right, s.virtualX + s.width)
            bottom = Math.max(bottom, s.virtualY + s.height)
        }
        return screens.length > 0 ? Qt.rect(left, top, right - left, bottom - top) : Qt.rect(0, 0, 0, 0)
    }
    // The words of the menu in WallKiln's language, keyed by the English ones.
    readonly property var words: {
        try {
            return JSON.parse(root.configuration.Words || "{}")
        } catch (e) {
            return {}
        }
    }
    contextualActions: [
        PlasmaCore.Action {
            text: root.tr("Play")
            icon.name: "input-gaming"
            visible: root.moves
            onTriggered: root.chosen.playGame()
        },
        PlasmaCore.Action {
            text: root.tr("Restart")
            icon.name: "view-refresh"
            visible: root.moves
            onTriggered: root.chosen.restart()
        },
        PlasmaCore.Action {
            text: root.tr("How to Play")
            icon.name: "help-about"
            visible: root.chosen !== null && root.chosen.rules !== ""
            onTriggered: root.chosen.rulesShown = true
        },
        PlasmaCore.Action {
            text: root.still ? root.tr("Turn On") : root.tr("Turn Off")
            icon.name: root.still ? "media-playback-start" : "media-playback-stop"
            visible: root.scene
            onTriggered: root.chosen.setOff(!root.chosen.off)
        }
    ]

    function tr(english) {
        return words[english] || english
    }

    WindowWatcher {
        id: watcher

        screenGeometry: root.screenRect
    }

    // On battery: no AC adapter plugged in (a desktop has none, so never).
    P5Support.DataSource {
        id: power

        engine: "powermanagement"
        connectedSources: ["AC Adapter"]
    }
    readonly property bool onBattery: power.data["AC Adapter"] !== undefined && power.data["AC Adapter"]["Plugged in"] === false

    // The lock screen covers the wallpaper; asked every few seconds while it matters.
    property bool locked: false
    readonly property string lockQuery: "qdbus6 org.freedesktop.ScreenSaver /ScreenSaver org.freedesktop.ScreenSaver.GetActive"
    P5Support.DataSource {
        id: shell

        engine: "executable"
        onNewData: (source, data) => {
            root.locked = data.stdout.trim() === "true"
            disconnectSource(source)
        }
    }
    Timer {
        interval: 5000
        repeat: true
        running: root.configuration.PauseOnLock !== "0"
        triggeredOnStart: true
        onTriggered: shell.connectSource(root.lockQuery)
        onRunningChanged: if (!running) root.locked = false
    }

    // What plays stops; one wallpaper over several monitors when all of them may.
    readonly property bool resting: watcher.covered
        || root.configuration.Paused === "1"
        || (root.configuration.PauseOnBattery !== "0" && root.onBattery)
        || (root.configuration.PauseOnLock !== "0" && root.locked)

    // The desktop icons lie above the wallpaper and take the mouse, so the
    // cursor is watched from the very top of the desktop window: a handler
    // lower down only saw it arrive. Everything passes through to the icons.
    // One for all parts: of several handlers Qt tells only the topmost.
    Item {
        id: top

        parent: root.Window.window ? root.Window.window.contentItem : null
        anchors.fill: parent
        z: 1000000

        HoverHandler {
            enabled: root.parts.length > 1 || first.watches
            onPointChanged: {
                if (!hovered)
                    return
                const x = point.position.x, y = point.position.y
                let part = first
                for (let i = 0; i < others.count; i++) {
                    const other = others.itemAt(i)
                    if (other && other.inside(x, y))
                        part = other
                }
                root.pointed = part
                part.pointerAt(top, x, y)
            }
        }
    }

    // It stays when the monitor is divided, and only becomes smaller.
    Part {
        id: first

        desktop: root
        number: 0
        x: root.parts[0].x
        y: root.parts[0].y
        width: root.parts[0].width
        height: root.parts[0].height
    }

    Repeater {
        id: others

        model: root.parts.length - 1

        Part {
            required property int index

            readonly property rect place: root.parts[number] ?? Qt.rect(0, 0, 0, 0)

            desktop: root
            number: index + 1
            x: place.x
            y: place.y
            width: place.width
            height: place.height
        }
    }
}
