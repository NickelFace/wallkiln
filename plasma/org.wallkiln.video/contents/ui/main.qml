// SPDX-License-Identifier: GPL-3.0-or-later
// Plasma draws desktop icons above this item, so they stay visible.
import QtQuick
import QtQuick.Window
import org.kde.plasma.plasmoid
import org.kde.plasma.plasma5support as P5Support

WallpaperItem {
    id: root

    readonly property string page: root.configuration.WebUrl
    readonly property real volume: {
        const v = parseFloat(root.configuration.Volume)
        return isNaN(v) ? 1 : Math.max(0, Math.min(1, v))
    }
    // New on every Apply, so choosing a wallpaper again gives it another try.
    readonly property string attempt: page + " " + root.configuration.WebStamp

    function load() {
        web.active = false
        alive.stop()
        if (page === "")
            return
        let allowed = true
        try {
            allowed = guard.start(attempt)
        } catch (e) {
            console.warn("WallKiln web:", e)
        }
        if (!allowed) {
            console.warn("WallKiln web: this page took Plasma down twice and is not loaded")
            return
        }
        Qt.callLater(() => web.active = true)
        alive.restart()
    }

    Timer {
        id: alive

        interval: 30000
        onTriggered: guard.survived(root.attempt)
    }

    CrashGuard {
        id: guard
    }

    // The desktop icons lie above the wallpaper and take the mouse, so the
    // cursor is watched from the very top of the desktop window: a handler
    // lower down only saw it arrive. Everything passes through to the icons.
    Item {
        parent: root.Window.window ? root.Window.window.contentItem : null
        anchors.fill: parent
        z: 1000000

        HoverHandler {
            enabled: web.item !== null || live.item !== null
            onPointChanged: {
                if (!hovered)
                    return
                if (web.item)
                    web.item.pointerMoved(web.item.mapFromItem(parent, point.position.x, point.position.y))
                else if (live.item)
                    live.item.pointer = live.item.mapFromItem(parent, point.position.x, point.position.y)
            }
        }

        // It only watches the button: icons and widgets get the click as usual.
        PointHandler {
            property point last

            enabled: web.item !== null || live.item !== null
            acceptedButtons: Qt.LeftButton
            onPointChanged: {
                if (!active)
                    return
                if (!web.item) {
                    if (!live.item)
                        return
                    live.item.pointer = live.item.mapFromItem(parent, point.position.x, point.position.y)
                    live.item.button(true)
                    return
                }
                last = web.item.mapFromItem(parent, point.position.x, point.position.y)
                web.item.pointerButton(true, last)
                web.item.pointerMoved(last)
            }
            onActiveChanged: {
                if (active)
                    return
                if (web.item)
                    web.item.pointerButton(false, last)
                else if (live.item)
                    live.item.button(false)
            }
        }
    }

    WindowWatcher {
        id: watcher

        screenGeometry: root.parent.screenGeometry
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

    // Everything that plays stops together.
    readonly property bool paused: watcher.covered
        || (root.configuration.PauseOnBattery !== "0" && root.onBattery)
        || (root.configuration.PauseOnLock !== "0" && root.locked)

    readonly property bool liveShown: live.item !== null && live.item.running

    VideoView {
        anchors.fill: parent
        visible: root.page === "" && !root.liveShown
        source: root.configuration.VideoUrl
        // Under a live scene the video only waits, in case the scene fails.
        paused: root.paused || root.liveShown
        volume: root.volume
        output: root.configuration.SoundOutput
    }

    // A scene that reacts to sound, drawn live over the video it replaces.
    Loader {
        id: live

        anchors.fill: parent
        active: root.page === "" && root.configuration.LiveScene !== ""
        source: "LiveView.qml"
        onLoaded: {
            item.program = Qt.binding(() => root.configuration.LiveProgram)
            item.folder = Qt.binding(() => root.configuration.LiveScene)
            item.paused = Qt.binding(() => root.paused)
        }
        onStatusChanged: if (status === Loader.Error) console.warn("WallKiln live: the org.wallkiln.live module is not available, showing the video")
    }

    // A new player for every scene, so nothing of the last one keeps playing.
    Loader {
        id: sounds

        active: root.page === "" && root.configuration.Sound !== "" && root.volume > 0
        sourceComponent: SoundPlayer {
            description: root.configuration.Sound
            volume: root.volume
            output: root.configuration.SoundOutput
            paused: root.paused
        }
    }

    // Scripts of a live scene start and stop its sounds.
    Connections {
        target: live.item
        function onSound(layer, what) {
            if (sounds.item)
                sounds.item.command(layer, what)
        }
    }

    ClockOverlay {
        anchors.fill: parent
        // A live scene draws its clocks itself.
        description: root.liveShown ? "" : root.configuration.Overlay
        paused: root.paused
    }

    // A new engine view for every page: moving a running one from page to page
    // has crashed the engine, which here would take the panel with it.
    onAttemptChanged: load()
    Component.onCompleted: load()

    // Loaded only when needed: the web engine costs a lot of memory.
    Loader {
        id: web

        anchors.fill: parent
        active: false
        source: "WebView.qml"

        onLoaded: {
            const screen = root.parent.screenGeometry
            item.store = "wallkiln-" + screen.x + "-" + screen.y
            item.source = Qt.binding(() => root.page)
            item.properties = Qt.binding(() => root.configuration.WebProperties)
            item.program = Qt.binding(() => root.configuration.LiveProgram)
            item.paused = Qt.binding(() => root.paused)
        }
    }
}
