// SPDX-License-Identifier: GPL-3.0-or-later
// A web wallpaper drawn by wallkiln-web, a process of its own, so that a crash
// of the web engine leaves Plasma alone. It looks like WebView.qml from the
// outside. Loaded through a Loader: without the org.wallkiln.live module, or
// with one from before WebScene, loading fails and the page runs here.
import QtQuick
import org.wallkiln.live

Item {
    id: remote

    property string source
    property string properties
    property bool paused: false
    property bool muted: true
    property real volume: 1
    property int fps: 0
    property int eased: 0
    property bool leads: true
    property string store: ""
    property string program: ""
    property var insets: [0, 0, 0, 0]
    property bool part: false
    property string language: "en-AU"
    property point corner
    readonly property bool available: scene.available()
    // One page over several monitors: this one shows the frames of `leader`,
    // another WebRemote. `spans` says whether the module knows how.
    property bool follows: false
    property var leader: null
    readonly property var view: scene
    readonly property bool spans: "follows" in scene

    onFollowsChanged: if (spans) scene.follows = follows
    onLeaderChanged: if (spans) scene.leader = leader ? leader.view : null

    signal playAsked(string query, string data)

    property point pointer
    property bool pointerNew: false
    property bool pointerDown: false

    function pointerMoved(position) {
        if (position.x === pointer.x && position.y === pointer.y)
            return
        pointer = position
        pointerNew = true
    }

    function pointerButton(down, position) {
        if (paused || down === pointerDown)
            return
        pointer = position
        pointerNew = false
        pointerDown = down
        scene.call("button", [down, position.x, position.y])
    }

    // Whether the page wants the keyboard. A module from before does not say.
    property bool ownKeys: false
    readonly property bool wantsKeys: follows && leader ? leader.ownKeys : ownKeys
    function key(down, code, letter) {
        scene.call("key", [down, code, letter])
    }
    Connections {
        target: scene
        ignoreUnknownSignals: true
        function onKeysAsked(wants) {
            remote.ownKeys = wants
        }
    }

    function played(json) {
        scene.call("played", [json])
    }

    Timer {
        interval: 16
        repeat: true
        running: remote.pointerNew && !remote.paused
        onTriggered: {
            remote.pointerNew = false
            scene.call("move", [remote.pointer.x, remote.pointer.y])
        }
    }

    WebScene {
        id: scene

        anchors.fill: parent
        host: remote.available && remote.source !== "" ? Qt.resolvedUrl("WebHost.qml") : ""
        store: remote.store
        corner: remote.corner
        state: ({
            source: remote.source,
            properties: remote.properties,
            program: remote.program,
            language: remote.language,
            insets: remote.insets,
            part: remote.part,
            muted: remote.muted,
            volume: remote.volume,
            fps: remote.fps,
            eased: remote.eased,
            leads: remote.leads,
            paused: remote.paused
        })
        onPlayAsked: (query, data) => remote.playAsked(query, data)
        onRunningChanged: if (running) console.info("WallKiln web: the page is drawn by its own process")
    }
}
