// SPDX-License-Identifier: GPL-3.0-or-later
// What plays one wallpaper: on the whole monitor, or on a part of a divided one.
// main.qml has what there is once for a monitor.
import QtQuick
import QtQuick.Window
import org.kde.plasma.plasma5support as P5Support
import "Heard.js" as Heard
import "Place.js" as Place
import "Span.js" as Span

Item {
    id: root

    // The desktop it is on (main.qml).
    required property var desktop
    // Which part it is, from 0.
    required property int number
    readonly property var configuration: desktop.configuration
    readonly property rect allScreens: desktop.allScreens
    readonly property bool divided: desktop.parts.length > 1
    readonly property bool resting: desktop.resting
    // Where it is among all monitors.
    readonly property rect screenRect: {
        const s = desktop.screenRect
        return divided ? Qt.rect(s.x + x, s.y + y, width, height) : s
    }
    // What panels cover of it: they lie at the sides of the monitor.
    readonly property var insets: {
        const all = desktop.insets
        if (!divided)
            return all
        const s = desktop.screenRect
        return [all[0] - y, all[1] - (s.width - x - width), all[2] - (s.height - y - height), all[3] - x].map(v => Math.max(0, Math.round(v)))
    }

    clip: divided

    // The settings of its own. The first part has those of an undivided monitor.
    function own(key) {
        return configuration[number === 0 ? key : key + (number + 1)] ?? ""
    }

    function tr(english) {
        return desktop.tr(english)
    }

    function inside(x, y) {
        return contains(mapFromItem(Window.window.contentItem, x, y))
    }

    // What is shown. While a transition begins it is still the wallpaper before.
    property var now: chosen()
    readonly property string choice: Object.values(chosen()).join("\n")

    // What the virtual desktop in view has of its own (JSON, by desktop); not on a divided monitor, nor under one
    // wallpaper over all monitors.
    function ofDesktop() {
        if (divided || configuration.Span === "1" || !configuration.Desktops)
            return null
        try {
            return JSON.parse(configuration.Desktops)[desktop.virtualDesktop] || null
        } catch (e) {
            console.warn("WallKiln desktops:", e)
            return null
        }
    }

    function chosen() {
        const usual = {
            VideoUrl: own("VideoUrl"), WebUrl: own("WebUrl"), WebStamp: own("WebStamp"), LiveScene: own("LiveScene"),
            Overlay: own("Overlay"), Sound: own("Sound"), Rules: own("Rules"), Game: own("Game"), LiveOff: own("LiveOff"),
            Span: divided ? "0" : configuration.Span, Image: own("Image"), WebProperties: own("WebProperties"),
            Look: own("Look")
        }
        const mine = ofDesktop()
        if (mine !== null)
            for (const key in usual)
                usual[key] = mine[key] ?? (key === "Span" ? usual[key] : "")
        return usual
    }

    function keyOf(shown) {
        return shown.WebUrl !== "" ? shown.WebUrl : [shown.LiveScene, shown.VideoUrl, shown.Image].join("\n").trim()
    }

    // The values of a new wallpaper come one after the other.
    function change() {
        gather.stop()
        if (root.configuration.Transition === "" || curtain.item === null || root.paused || keyOf(now) === "")
            now = chosen()
        else
            gather.restart()
    }

    onChoiceChanged: {
        kept = null
        change()
    }

    Timer {
        id: gather

        interval: 50
        onTriggered: {
            if (root.keyOf(root.now) === root.keyOf(root.chosen()) || !curtain.item || root.paused)
                root.now = root.chosen()
            else
                curtain.item.begin(root.configuration.Transition, () => root.now = root.chosen())
        }
    }

    Loader {
        id: curtain

        anchors.fill: parent
        z: 50
        active: root.configuration.Transition !== ""
        source: "Curtain.qml"
        onLoaded: {
            item.what = root
            item.seconds = Qt.binding(() => (parseInt(root.configuration.TransitionTime) || 1500) / 1000)
            item.ready = Qt.binding(() => root.drawn)
        }
        onStatusChanged: if (status === Loader.Error) console.warn("WallKiln: no transitions without QtQuick.Effects")
    }

    // Whether what was chosen last has something to show.
    readonly property bool drawn: page !== "" ? web.item !== null && (!("view" in web.item) || web.item.view.running)
        : hasLive && !off ? liveShown
        : root.now.VideoUrl !== "" ? video.player.position > 0
        : picture.status === Image.Ready

    // Seen as in a mirror. The mouse follows by itself.
    readonly property int turned: own("Flip") === "1" ? -1 : 1

    readonly property string page: root.now.WebUrl
    // How the user wants this wallpaper shown (showing.rs); empty: as usual.
    readonly property var look: {
        try {
            return root.now.Look ? JSON.parse(root.now.Look) : {}
        } catch (e) {
            console.warn("WallKiln look:", e)
            return {}
        }
    }
    readonly property real level: look.volume ?? 1
    readonly property real volume: {
        const v = parseFloat(own("Volume"))
        return (isNaN(v) ? 1 : Math.max(0, Math.min(1, v))) * level
    }
    readonly property string align: look.align ?? "fill"
    readonly property real shiftX: look.x ?? 0
    readonly property real shiftY: look.y ?? 0
    // Colours of the video, the picture or the page (grade.rs). The shader is written for OpenGL.
    readonly property var grade: GraphicsInfo.api === GraphicsInfo.OpenGL ? look.grade ?? null : null

    // Where a picture of `pw` x `ph` lies on the stage; all of it while that is not known.
    function spot(pw, ph) {
        const all = { x: stage.x, y: stage.y, width: stage.width, height: stage.height }
        if ((align === "fill" && shiftX === 0 && shiftY === 0) || !(pw > 0 && ph > 0))
            return all
        const at = Place.place(stage.width, stage.height, pw / Screen.devicePixelRatio, ph / Screen.devicePixelRatio, align, shiftX, shiftY)
        return { x: stage.x + at.x, y: stage.y + at.y, width: at.width, height: at.height }
    }

    Component {
        id: coloured

        Grade {
            grade: root.grade
        }
    }
    // One wallpaper over all monitors: as large as all of them together, of
    // which this desktop shows its part.
    readonly property bool span: root.now.Span === "1" && allScreens.width > 0
        && (allScreens.width > screenRect.width || allScreens.height > screenRect.height)
    // The desktop that plays it, unless this one does.
    property var spanLeader: null
    property bool spanRests: false
    property var spanInsets: [0, 0, 0, 0]
    readonly property bool follows: span && spanLeader !== null
    // What the others show of this one.
    readonly property alias spanVideo: video
    readonly property var spanLive: live.item
    readonly property var spanWeb: web.item
    readonly property string spanKey: span ? [page, root.now.LiveScene, root.now.VideoUrl, root.now.Image, off].join("\n") : ""
    // Panels matter to it at the outer sides.
    readonly property var outerInsets: {
        const s = screenRect, a = allScreens
        return [s.y === a.y, s.x + s.width === a.x + a.width, s.y + s.height === a.y + a.height, s.x === a.x]
            .map((outer, i) => outer ? insets[i] : 0)
    }

    function saySpan() {
        Span.say(root, spanKey, resting, outerInsets, (leader, rests, sides) => {
            root.spanLeader = leader
            root.spanRests = rests
            root.spanInsets = sides
        })
    }

    onSpanKeyChanged: saySpan()
    onRestingChanged: saySpan()
    onOuterInsetsChanged: saySpan()

    // New on every Apply, so choosing a wallpaper again gives it another try.
    readonly property string attempt: page + " " + root.now.WebStamp + (span ? " span" : "")

    // A wallpaper that takes the mouse can be started again, explained and
    // turned off from the desktop's menu (right click).
    readonly property bool hasLive: page === "" && root.now.LiveScene !== ""
    readonly property bool off: root.now.LiveOff === "1"
    readonly property string rules: root.now.Rules
    // A game is only watched on the desktop and played in its own window.
    readonly property bool game: hasLive && !off && root.now.Game === "1"
    property bool playHovered: false
    property bool restarting: false
    property bool rulesShown: false

    function restart() {
        rulesShown = false
        if (follows) {
            spanLeader.restart()
            return
        }
        if (page !== "") {
            load()
            return
        }
        restarting = true
        Qt.callLater(() => restarting = false)
    }

    function setOff(value) {
        rulesShown = false
        root.configuration[number === 0 ? "LiveOff" : "LiveOff" + (number + 1)] = value ? "1" : "0"
        root.configuration.writeConfig()
    }

    // The game over the whole screen, in a window of its own (wallkiln play).
    // With `query` the page starts right there, and gets back what it kept.
    function playGame(query, data) {
        rulesShown = false
        const program = root.own("LiveProgram") || "wallkiln"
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

    // Drawn by wallkiln-web, in a process of its own; without it, here.
    property bool webInside: false

    function load() {
        web.active = false
        alive.stop()
        if (page === "" || unloaded)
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

    readonly property bool watches: web.item !== null || live.item !== null

    // The mouse is at this point of the window, over this part. main.qml says it.
    function pointerAt(window, x, y) {
        if (game) {
            playHovered = playButton.contains(playButton.mapFromItem(window, x, y))
            return
        }
        if (web.item)
            web.item.pointerMoved(web.item.mapFromItem(window, x, y))
        else if (live.item)
            live.item.pointer = live.item.mapFromItem(window, x, y)
    }

    // Above the desktop icons, as the one in main.qml that follows the mouse.
    Item {
        parent: root.Window.window ? root.Window.window.contentItem : null
        anchors.fill: parent
        z: 1000000

        // It only watches the button: icons and widgets get the click as usual.
        PointHandler {
            property point last
            property bool swallowed: false
            property bool begun: false

            enabled: root.watches || root.rulesShown
            acceptedButtons: Qt.LeftButton
            onPointChanged: {
                if (!active || swallowed)
                    return
                if (root.rulesShown) {
                    root.rulesShown = false
                    swallowed = true
                    return
                }
                // A press belongs to the part it began on.
                if (!begun && root.divided && !root.inside(point.position.x, point.position.y)) {
                    swallowed = true
                    return
                }
                begun = true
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
                begun = false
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

    // The keys, for a page that wants them, while the desktop itself has the keyboard.
    Loader {
        id: keyboard

        active: web.item !== null && web.item.wantsKeys === true && !root.paused
            && (!root.divided || root.desktop.pointed === root)
        source: "Keyboard.qml"
        onLoaded: item.window = Qt.binding(() => root.Window.window)
    }
    Connections {
        target: keyboard.item
        function onKey(down, code, letter) {
            if (web.item)
                web.item.key(down, code, letter)
        }
    }

    // Everything that plays stops together, over several monitors when all of them may.
    readonly property bool paused: span ? spanRests : resting

    // The sound fades out before the pause and in after it: 0 to 1 of the volume.
    property real gain: paused || desktop.silenced ? 0 : 1
    Behavior on gain {
        NumberAnimation { duration: root.desktop.playback.fade }
    }
    // What plays stands still: at once when there is nothing to fade.
    readonly property bool halted: paused && (gain === 0 || volume <= 0 || follows)

    // "Stop": what plays is ended and its memory freed, and its last picture stays. One wallpaper over all
    // monitors only pauses.
    readonly property bool stopWanted: desktop.stopped && !span && halted
    property bool unloaded: false
    property var kept: null

    onStopWantedChanged: {
        if (!stopWanted) {
            grabbing.stop()
            unloaded = false
            return
        }
        grabbing.restart()
        const asked = root.grabToImage(picture => {
            if (root.stopWanted && !root.unloaded) {
                root.kept = picture
                grabbing.stop()
                root.unloaded = true
            }
        })
        if (!asked)
            unloaded = true
    }
    // Nothing is drawn behind the lock screen, so no picture comes.
    Timer {
        id: grabbing

        interval: 1500
        onTriggered: root.unloaded = root.stopWanted
    }
    // The picture goes when the wallpaper shows itself again.
    Timer {
        interval: 8000
        running: !root.unloaded && root.kept !== null
        onTriggered: root.kept = null
    }
    onUnloadedChanged: load()
    onDrawnChanged: if (drawn && !unloaded) kept = null
    readonly property bool liveShown: live.item !== null && live.item.running

    // What the wallpaper is drawn on: this monitor, or all of them.
    Item {
        id: stage

        x: root.span ? root.allScreens.x - root.screenRect.x : 0
        y: root.span ? root.allScreens.y - root.screenRect.y : 0
        width: root.span ? root.allScreens.width : root.width
        height: root.span ? root.allScreens.height : root.height
    }

    VideoView {
        id: video

        anchors.fill: stage
        transform: Scale {
            origin.x: root.width / 2 - stage.x
            xScale: root.turned
        }
        leader: root.follows ? root.spanLeader.spanVideo : null
        // Kept shown under a live scene, which covers it: hidden and shown
        // again, it was black until the scene's first frame.
        visible: root.page === ""
        source: root.unloaded ? "" : root.now.VideoUrl
        // Under a live scene the video only waits, in case the scene fails.
        paused: root.halted || root.liveShown
        volume: root.follows ? 0 : root.volume * root.gain
        output: root.configuration.SoundOutput
        rate: root.look.rate ?? 1
        align: root.align
        shiftX: root.shiftX
        shiftY: root.shiftY
        layer.enabled: root.grade !== null && root.now.LiveScene === ""
        layer.effect: coloured
    }

    // A picture has no video view under it: its own black where it does not reach.
    Item {
        anchors.fill: stage
        clip: true
        transform: Scale {
            origin.x: root.width / 2 - stage.x
            xScale: root.turned
        }
        visible: picture.source.toString() !== ""
        layer.enabled: root.grade !== null
        layer.effect: coloured

        Rectangle {
            anchors.fill: parent
            color: "black"
        }

        Image {
            id: picture

            readonly property var at: root.spot(implicitWidth, implicitHeight)
            readonly property bool placed: at.width !== stage.width || at.height !== stage.height || at.x !== stage.x || at.y !== stage.y

            x: at.x - stage.x
            y: at.y - stage.y
            width: at.width
            height: at.height
            source: root.now.Image
            asynchronous: true
            fillMode: placed ? Image.Stretch : Image.PreserveAspectCrop
        }
    }

    // Where a live scene does not reach (fit, centre, a shift), the video under
    // it must not show through.
    Rectangle {
        anchors.fill: stage
        color: "black"
        visible: root.liveShown && (live.x > stage.x || live.y > stage.y
            || live.x + live.width < stage.x + stage.width || live.y + live.height < stage.y + stage.height)
    }

    // A scene that reacts to sound, drawn live over the video it replaces.
    Loader {
        id: live

        // One of an older module does not say how large its frames are, and fills the screen.
        readonly property size frame: item !== null && "frame" in item ? item.frame : Qt.size(0, 0)
        readonly property var at: root.spot(frame.width, frame.height)

        x: at.x
        y: at.y
        width: at.width
        height: at.height
        transform: Scale {
            origin.x: root.width / 2 - live.x
            xScale: root.turned
        }
        active: root.hasLive && !root.off && !root.restarting && !root.unloaded
        source: "LiveView.qml"
        onLoaded: {
            // First: one that follows starts no renderer.
            if ("follows" in item) {
                item.follows = Qt.binding(() => root.follows)
                item.leader = Qt.binding(() => root.follows ? root.spanLeader.spanLive : null)
            }
            item.program = Qt.binding(() => root.own("LiveProgram"))
            item.folder = Qt.binding(() => root.now.LiveScene)
            item.paused = Qt.binding(() => root.halted)
            // So has one from before the wallpapers stepped back.
            if ("ease" in item)
                item.ease = Qt.binding(() => root.desktop.ease)
            if ("stretched" in item)
                item.stretched = Qt.binding(() => root.align === "stretch")
            // One built for an older WallKiln has no such property, and every sound plays here.
            if ("soundVolume" in item)
                item.soundVolume = Qt.binding(() => sounds.item && !root.follows ? root.volume * root.gain : 0)
        }
        onStatusChanged: if (status === Loader.Error) console.warn("WallKiln live: the org.wallkiln.live module is not available, showing the video")
    }

    // A new player for every scene, so nothing of the last one keeps playing.
    Loader {
        id: sounds

        active: root.page === "" && root.now.Sound !== "" && root.volume > 0 && !root.follows && !root.off && !root.restarting
            && !root.unloaded
        sourceComponent: SoundPlayer {
            description: root.now.Sound
            volume: root.volume * root.gain
            output: root.configuration.SoundOutput
            paused: root.halted
            elsewhere: live.item !== null && "soundVolume" in live.item && live.item.running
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

    // The clock lies where the video does.
    ClockOverlay {
        x: stage.x + video.spot.x
        y: stage.y + video.spot.y
        width: video.spot.width
        height: video.spot.height
        transform: Scale {
            origin.x: root.width / 2 - stage.x - video.spot.x
            xScale: root.turned
        }
        // A live scene draws its clocks itself.
        description: root.liveShown ? "" : root.now.Overlay
        paused: root.paused
    }

    // A new engine view for every page: moving a running one from page to page
    // has crashed the engine, which inside Plasma takes the panel with it.
    onAttemptChanged: load()
    Component.onCompleted: {
        // From here on `change` says when.
        now = chosen()
        unloaded = stopWanted
        saySpan()
        load()
        sayHeard()
    }

    // Of the screens with the same page one plays its music.
    property bool leads: true
    readonly property bool unheard: volume <= 0 || halted || follows || (desktop.silenced && gain === 0)

    function sayHeard() {
        Heard.say(root, page, unheard, value => root.leads = value)
    }

    onPageChanged: sayHeard()
    onUnheardChanged: sayHeard()
    Component.onDestruction: {
        Heard.say(root, "", true, null)
        Span.say(root, "", true, null, null)
    }

    // The lights of the keyboard and the case take their colours from a scene, a video or a picture
    // (led.rs). A page that wants them sends its own pictures (WebView.qml).
    Loader {
        active: root.configuration.Lights === "1" && root.page === "" && !root.follows
        source: "FrameLights.qml"
        onStatusChanged: if (status === Loader.Error) console.warn("WallKiln lights: the org.wallkiln.live module is not available")
        onLoaded: {
            item.target = root
            item.paused = Qt.binding(() => root.halted || root.off)
            item.from = Qt.binding(() => "from " + (root.configuration.Monitor || "0") + " " + root.number + " " + root.own("Chosen"))
            item.wallkiln = Qt.binding(() => root.configuration.Program || "wallkiln")
        }
    }

    // Loaded only when needed: the web engine costs a lot of memory.
    Loader {
        id: web

        anchors.fill: stage
        transform: Scale {
            origin.x: root.width / 2 - stage.x
            xScale: root.turned
        }
        active: false
        source: root.webInside ? "WebView.qml" : "WebRemote.qml"
        layer.enabled: root.grade !== null && root.page !== ""
        layer.effect: coloured

        function inside(why) {
            console.warn("WallKiln web:", why, "- the page runs inside Plasma")
            active = false
            root.webInside = true
            Qt.callLater(root.load)
        }

        onStatusChanged: if (status === Loader.Error && !root.webInside) inside("the org.wallkiln.live module is missing or old")

        onLoaded: {
            const screen = root.span ? root.allScreens : root.screenRect
            if (!root.webInside) {
                if (!item.available) {
                    inside("wallkiln-web is not installed")
                    return
                }
                // By it the page finds its monitor.
                item.corner = root.span ? Qt.point(screen.x, screen.y) : Qt.point(root.desktop.screenRect.x, root.desktop.screenRect.y)
                item.follows = Qt.binding(() => root.follows)
                item.leader = Qt.binding(() => root.follows ? root.spanLeader.spanWeb : null)
            }
            item.store = root.span ? "wallkiln-span"
                : "wallkiln-" + root.desktop.screenRect.x + "-" + root.desktop.screenRect.y + (root.number === 0 ? "" : "-part" + (root.number + 1))
            item.part = Qt.binding(() => root.divided)
            item.insets = Qt.binding(() => root.span ? root.spanInsets : root.insets)
            item.language = Qt.binding(() => root.desktop.words["language"] || "en-AU")
            item.source = Qt.binding(() => root.page)
            item.properties = Qt.binding(() => root.now.WebProperties)
            item.program = Qt.binding(() => root.own("LiveProgram"))
            item.paused = Qt.binding(() => root.halted)
            // As on Windows: the page is heard while sound is on in WallKiln.
            item.muted = Qt.binding(() => root.unheard)
            item.volume = Qt.binding(() => root.level * root.gain)
            item.fps = Qt.binding(() => root.look.fps ?? 0)
            item.eased = Qt.binding(() => [0, 30, 10, 10][root.desktop.ease])
            item.leads = Qt.binding(() => root.leads)
        }
    }

    // The last picture of a stopped wallpaper.
    Image {
        anchors.fill: parent
        z: 60
        visible: root.kept !== null
        source: root.kept !== null ? root.kept.url : ""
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
