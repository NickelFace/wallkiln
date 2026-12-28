// SPDX-License-Identifier: GPL-3.0-or-later
// Plasma draws desktop icons above this item, so they stay visible.
import QtQuick
import QtQuick.Window
import org.kde.plasma.plasmoid
import org.kde.plasma.core as PlasmaCore
import org.kde.plasma.plasma5support as P5Support
import "Heard.js" as Heard

WallpaperItem {
    id: root

    readonly property string page: root.configuration.WebUrl
    readonly property real volume: {
        const v = parseFloat(root.configuration.Volume)
        return isNaN(v) ? 1 : Math.max(0, Math.min(1, v))
    }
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
    // New on every Apply, so choosing a wallpaper again gives it another try.
    readonly property string attempt: page + " " + root.configuration.WebStamp

    // A wallpaper that takes the mouse can be started again, explained and
    // turned off from the desktop's menu (right click).
    readonly property bool hasLive: page === "" && root.configuration.LiveScene !== ""
    readonly property bool off: root.configuration.LiveOff === "1"
    readonly property string rules: root.configuration.Rules
    // The words of the menu in WallKiln's language, keyed by the English ones.
    readonly property var words: {
        try {
            return JSON.parse(root.configuration.Words || "{}")
        } catch (e) {
            return {}
        }
    }
    // A game is only watched on the desktop and played in its own window.
    readonly property bool game: hasLive && !off && root.configuration.Game === "1"
    property bool playHovered: false
    property bool restarting: false
    property bool rulesShown: false

    function restart() {
        rulesShown = false
        if (page !== "") {
            load()
            return
        }
        restarting = true
        Qt.callLater(() => restarting = false)
    }

    function setOff(value) {
        rulesShown = false
        root.configuration.LiveOff = value ? "1" : "0"
        root.configuration.writeConfig()
    }

    // The game over the whole screen, in a window of its own (wallkiln play).
    // With `query` the page starts right there, and gets back what it kept.
    function playGame(query, data) {
        rulesShown = false
        const program = root.configuration.LiveProgram || "wallkiln"
        const g = root.screenRect
        const at = Math.round(g.x + g.width / 2) + "," + Math.round(g.y + g.height / 2)
        const quoted = word => "'" + word.replace(/'/g, "'\\''") + "'"
        launcher.connectSource(quoted(program) + " play --at " + at
            + (query === undefined ? "" : " --open " + quoted(query) + " --data " + quoted(data)))
    }

    P5Support.DataSource {
        id: launcher

        engine: "executable"
        onNewData: (source, data) => {
            if (data["exit code"] !== 0)
                console.warn("WallKiln play:", data.stderr)
            disconnectSource(source)
            if (source.indexOf(" --data ") < 0 || !web.item)
                return
            const told = data.stderr.split("\n").find(line => line.indexOf("WALLKILN-PLAYED ") >= 0)
            if (told)
                web.item.played(told.substring(told.indexOf("WALLKILN-PLAYED ") + 16))
            else if (data["exit code"] !== 0)
                web.item.played("")
        }
    }

    Connections {
        target: web.item
        function onPlayAsked(query, data) {
            root.playGame(query, data)
        }
    }

    contextualActions: [
        PlasmaCore.Action {
            text: root.tr("Play")
            icon.name: "input-gaming"
            visible: (root.hasLive && !root.off) || root.page !== ""
            onTriggered: root.playGame()
        },
        PlasmaCore.Action {
            text: root.tr("Restart")
            icon.name: "view-refresh"
            visible: (root.hasLive && !root.off) || root.page !== ""
            onTriggered: root.restart()
        },
        PlasmaCore.Action {
            text: root.tr("How to Play")
            icon.name: "help-about"
            visible: root.rules !== ""
            onTriggered: root.rulesShown = true
        },
        PlasmaCore.Action {
            text: root.off ? root.tr("Turn On") : root.tr("Turn Off")
            icon.name: root.off ? "media-playback-start" : "media-playback-stop"
            visible: root.hasLive
            onTriggered: root.setOff(!root.off)
        }
    ]

    function tr(english) {
        return words[english] || english
    }

    // Drawn by wallkiln-web, in a process of its own; without it, here.
    property bool webInside: false

    function load() {
        web.active = false
        alive.stop()
        if (page === "")
            return
        if (!webInside) {
            Qt.callLater(() => web.active = true)
            return
        }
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
                if (root.game) {
                    const p = playButton.mapFromItem(parent, point.position.x, point.position.y)
                    root.playHovered = playButton.contains(p)
                    return
                }
                if (web.item)
                    web.item.pointerMoved(web.item.mapFromItem(parent, point.position.x, point.position.y))
                else if (live.item)
                    live.item.pointer = live.item.mapFromItem(parent, point.position.x, point.position.y)
            }
        }

        // It only watches the button: icons and widgets get the click as usual.
        PointHandler {
            property point last
            property bool swallowed: false

            enabled: web.item !== null || live.item !== null || root.rulesShown
            acceptedButtons: Qt.LeftButton
            onPointChanged: {
                if (!active || swallowed)
                    return
                if (root.rulesShown) {
                    root.rulesShown = false
                    swallowed = true
                    return
                }
                if (root.game) {
                    // Watched only: the click is the game's way in, or nothing.
                    swallowed = true
                    if (playButton.contains(playButton.mapFromItem(parent, point.position.x, point.position.y)))
                        root.playGame()
                    return
                }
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
                if (swallowed) {
                    swallowed = false
                    return
                }
                if (web.item)
                    web.item.pointerButton(false, last)
                else if (live.item)
                    live.item.button(false)
            }
        }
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

    // Everything that plays stops together.
    readonly property bool paused: watcher.covered
        || root.configuration.Paused === "1"
        || (root.configuration.PauseOnBattery !== "0" && root.onBattery)
        || (root.configuration.PauseOnLock !== "0" && root.locked)

    readonly property bool liveShown: live.item !== null && live.item.running

    VideoView {
        anchors.fill: parent
        // Kept shown under a live scene, which covers it: hidden and shown
        // again, it was black until the scene's first frame.
        visible: root.page === ""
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
        active: root.hasLive && !root.off && !root.restarting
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

        active: root.page === "" && root.configuration.Sound !== "" && root.volume > 0 && !root.off && !root.restarting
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
    // has crashed the engine, which inside Plasma takes the panel with it.
    onAttemptChanged: load()
    Component.onCompleted: {
        load()
        sayHeard()
    }

    // Of the screens with the same page one plays its music.
    property bool leads: true
    readonly property bool unheard: volume <= 0 || paused

    function sayHeard() {
        Heard.say(root, page, unheard, value => root.leads = value)
    }

    onPageChanged: sayHeard()
    onUnheardChanged: sayHeard()
    Component.onDestruction: Heard.say(root, "", true, null)

    // Loaded only when needed: the web engine costs a lot of memory.
    Loader {
        id: web

        anchors.fill: parent
        active: false
        source: root.webInside ? "WebView.qml" : "WebRemote.qml"

        function inside(why) {
            console.warn("WallKiln web:", why, "- the page runs inside Plasma")
            active = false
            root.webInside = true
            Qt.callLater(root.load)
        }

        onStatusChanged: if (status === Loader.Error && !root.webInside) inside("the org.wallkiln.live module is missing or old")

        onLoaded: {
            const screen = root.screenRect
            if (!root.webInside) {
                if (!item.available) {
                    inside("wallkiln-web is not installed")
                    return
                }
                item.corner = Qt.point(screen.x, screen.y)
            }
            item.store = "wallkiln-" + screen.x + "-" + screen.y
            item.insets = Qt.binding(() => root.insets)
            item.language = Qt.binding(() => root.words["language"] || "en-AU")
            item.source = Qt.binding(() => root.page)
            item.properties = Qt.binding(() => root.configuration.WebProperties)
            item.program = Qt.binding(() => root.configuration.LiveProgram)
            item.paused = Qt.binding(() => root.paused)
            // As on Windows: the page is heard while sound is on in WallKiln.
            item.muted = Qt.binding(() => root.unheard)
            item.leads = Qt.binding(() => root.leads)
        }
    }

    // How to play, over the wallpaper until the next click.
    Rectangle {
        anchors.centerIn: parent
        width: Math.min(parent.width * 0.6, 760)
        height: rulesText.implicitHeight + 64
        visible: root.rulesShown
        z: 100
        radius: 16
        color: Qt.rgba(0.06, 0.07, 0.09, 0.88)
        border.color: Qt.rgba(1, 1, 1, 0.18)

        Text {
            id: rulesText

            anchors.fill: parent
            anchors.margins: 32
            text: root.rules + "\n\n" + root.tr("Click anywhere to close.")
            color: "white"
            font.pixelSize: 20
            lineHeight: 1.25
            wrapMode: Text.WordWrap
        }
    }

    // The way into a game, in the bottom right corner.
    Rectangle {
        id: playButton

        anchors.right: parent.right
        anchors.bottom: parent.bottom
        anchors.margins: 32
        width: playLabel.implicitWidth + 48
        height: 52
        radius: 26
        z: 100
        visible: root.game
        color: Qt.rgba(0.05, 0.06, 0.08, root.playHovered ? 0.85 : 0.55)
        border.color: Qt.rgba(1, 1, 1, root.playHovered ? 0.6 : 0.3)

        Text {
            id: playLabel

            anchors.centerIn: parent
            text: "\u25B6  " + root.tr("Play")
            color: "white"
            font.pixelSize: 20
        }
    }
}
