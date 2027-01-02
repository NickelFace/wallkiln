// SPDX-License-Identifier: GPL-3.0-or-later
// Plasma draws desktop icons above this item, so they stay visible.
// What plays the wallpaper is in Part.qml: one for the monitor, or one for each of its parts.
import QtQuick
import QtQuick.Window
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import org.kde.taskmanager as TaskManager
import "Parts.js" as Parts
import "Playback.js" as Playback

WallpaperItem {
    id: root

    // The virtual desktop in view, for wallpapers of single ones (Part.qml).
    readonly property string virtualDesktop: String(virtualDesktops.currentDesktop)

    TaskManager.VirtualDesktopInfo {
        id: virtualDesktops
    }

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

    // `[playback]` of WallKiln's settings (playback.rs); empty: as usual.
    readonly property var playback: {
        let told = {}
        try {
            told = JSON.parse(root.configuration.Playback || "{}")
        } catch (e) {
            console.warn("WallKiln playback:", e)
        }
        return Object.assign({
            focused: "keep", maximized: "pause", fullscreen: "pause",
            battery: root.configuration.PauseOnBattery !== "0" ? "pause" : "keep", asleep: "keep",
            all: false, fade: 500, watch: false
        }, told)
    }

    WindowWatcher {
        id: watcher

        screenGeometry: root.screenRect
        insets: root.insets
        onFocusedChanged: root.shareWindows()
        onMaximizedChanged: root.shareWindows()
        onFullscreenChanged: root.shareWindows()
        onWindowsChanged: report.restart()
    }

    // The windows of all monitors, when a window counts for every screen.
    property var allWindows: null
    readonly property var windows: playback.all && allWindows !== null ? allWindows : watcher

    function shareWindows() {
        const own = { focused: watcher.focused, maximized: watcher.maximized, fullscreen: watcher.fullscreen }
        Playback.say(root, playback.all ? own : null, all => root.allWindows = all)
        if (!playback.all)
            allWindows = null
    }

    onPlaybackChanged: {
        shareWindows()
        report.restart()
    }
    Component.onCompleted: shareWindows()
    Component.onDestruction: Playback.say(root, null, null)

    // The rules for programs about windows are read by the tray: it is told of them.
    Timer {
        id: report

        interval: 200
        onTriggered: {
            const program = root.configuration.Program || ""
            if (!root.playback.watch || program === "")
                return
            const quoted = word => "'" + word.replace(/'/g, "'\\''") + "'"
            shell.connectSource(quoted(program) + " windows-seen " + quoted(root.screenRect.x + "," + root.screenRect.y)
                + " " + quoted(watcher.windows))
        }
    }

    // On battery: no AC adapter plugged in (a desktop has none, so never).
    P5Support.DataSource {
        id: power

        engine: "powermanagement"
        connectedSources: ["AC Adapter"]
    }
    readonly property bool onBattery: power.data["AC Adapter"] !== undefined && power.data["AC Adapter"]["Plugged in"] === false

    // The lock screen covers the wallpaper, and a monitor may be switched off to save power; asked every few
    // seconds while it matters.
    property bool locked: false
    property bool asleep: false
    readonly property string lockQuery: "qdbus6 org.freedesktop.ScreenSaver /ScreenSaver org.freedesktop.ScreenSaver.GetActive"
    readonly property string sleepQuery: "grep -H . /sys/class/drm/card*-*/status /sys/class/drm/card*-*/dpms"

    // Every connector with a monitor on it is off.
    function allOff(said) {
        const status = {}, dpms = {}
        for (const line of said.split("\n")) {
            const found = line.match(/\/([^/]+)\/(status|dpms):(.*)$/)
            if (found)
                (found[2] === "status" ? status : dpms)[found[1]] = found[3].trim()
        }
        const there = Object.keys(status).filter(name => status[name] === "connected")
        return there.length > 0 && there.every(name => dpms[name] === "Off")
    }

    P5Support.DataSource {
        id: shell

        engine: "executable"
        onNewData: (source, data) => {
            if (source === root.lockQuery)
                root.locked = data.stdout.trim() === "true"
            else if (source === root.sleepQuery)
                root.asleep = root.allOff(data.stdout)
            else if (data["exit code"] !== 0)
                console.warn("WallKiln rules:", data.stderr)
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
    Timer {
        interval: 5000
        repeat: true
        running: root.playback.asleep !== "keep"
        triggeredOnStart: true
        onTriggered: shell.connectSource(root.sleepQuery)
        onRunningChanged: if (!running) root.asleep = false
    }

    // What a rule for a program says takes the place of what the windows say.
    readonly property string byWindows: root.configuration.Rule || Playback.strongest(
        root.windows.focused ? root.playback.focused : "keep",
        root.windows.maximized ? root.playback.maximized : "keep",
        root.windows.fullscreen ? root.playback.fullscreen : "keep")
    // How far the wallpapers step back from other work, 0 to 3, and "1" in the power saving mode: the tray says it (ease.rs).
    readonly property int ease: Math.max(0, Math.min(3, parseInt(root.configuration.Ease) || 0))
    readonly property string action: Playback.strongest(byWindows,
        root.configuration.Paused === "1" ? "pause" : "keep",
        root.onBattery || root.configuration.Saving === "1" ? root.playback.battery : "keep",
        root.ease === 3 ? "pause" : "keep",
        root.configuration.PauseOnLock !== "0" && root.locked ? "pause" : "keep",
        root.asleep ? root.playback.asleep : "keep",
        // Another program is heard.
        root.configuration.Hush === "1" ? "mute" : "keep")

    // What plays stops; one wallpaper over several monitors when all of them may.
    readonly property bool resting: Playback.rank(action) >= Playback.rank("pause")
    readonly property bool silenced: action !== "keep"
    readonly property bool stopped: action === "stop"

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
