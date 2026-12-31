// SPDX-License-Identifier: GPL-3.0-or-later
// A wallpaper as a game: over the whole screen, above the desktop icons, with
// the mouse and the keyboard its own. Started by wallkiln-play, which gives
// `play` (kind, source, program, properties, rules, title, x, y).
import QtQuick
import QtQuick.Window

Window {
    id: win

    // "start": the first screen; "menu": the game paused; "game": playing.
    property string mode: play.open ? "game" : "start"
    // What the page keeps, at first from the desktop; told back at the end.
    property string kept: play.data || ""

    function collect(done) {
        if (!web || play.data === "" || !game.item) {
            done()
            return
        }
        game.item.collect(all => {
            if (all)
                kept = all
            done()
        })
    }

    // Leave, but not before the page's records are safe.
    function leave() {
        if (mode === "game") {
            collect(quit)
            late.start()
        } else {
            quit()
        }
    }

    function quit() {
        if (gone)
            return
        gone = true
        if (play.data !== "")
            console.info("WALLKILN-PLAYED " + kept)
        Qt.quit()
    }
    property bool gone: false

    Timer {
        id: late

        interval: 700
        onTriggered: win.quit()
    }

    onClosing: close => {
        close.accepted = gone
        leave()
    }

    onModeChanged: {
        if (mode === "menu")
            collect(() => {})
        else if (mode === "game" && web && game.item)
            game.item.takeKeys()
    }

    property bool rulesOpen: false
    property bool restarting: false
    readonly property bool web: play.kind === "web"
    // The words in WallKiln's language, keyed by the English ones.
    readonly property var words: {
        try {
            return JSON.parse(play.words || "{}")
        } catch (e) {
            return {}
        }
    }

    function tr(english) {
        return words[english] || english
    }

    function restart() {
        restarting = true
        Qt.callLater(() => restarting = false)
        mode = "game"
    }

    title: play.title || "WallKiln"
    color: "black"
    flags: Qt.FramelessWindowHint
    visible: true

    Component.onCompleted: {
        for (const s of Qt.application.screens) {
            if (s.virtualX === play.x && s.virtualY === play.y) {
                // A window opens on the screen its place is on, whatever its `screen` says.
                win.x = s.virtualX
                win.y = s.virtualY
                win.width = s.width
                win.height = s.height
                win.screen = s
            }
        }
        win.showFullScreen()
    }

    Loader {
        id: game

        anchors.fill: parent
        active: !win.restarting
        focus: true
        source: win.web ? "WebView.qml" : "LiveView.qml"
        onLoaded: {
            item.program = play.program
            item.paused = Qt.binding(() => win.mode !== "game")
            if (win.web) {
                item.store = "wallkiln-play"
                item.muted = false
                item.language = words["language"] || "en-AU"
                item.properties = play.properties
                item.kept = win.kept
                item.source = play.source + (play.open ? "?" + play.open : "")
                item.quitAsked.connect(win.leave)
                item.takeKeys()
            } else {
                item.folder = play.source
            }
        }
    }

    // A live scene is told where the mouse is and what the left button does;
    // a page gets the mouse and the keyboard itself.
    MouseArea {
        anchors.fill: parent
        enabled: !win.web && win.mode === "game" && game.item !== null
        hoverEnabled: true
        acceptedButtons: Qt.LeftButton
        onPositionChanged: mouse => game.item.pointer = Qt.point(mouse.x, mouse.y)
        onPressed: mouse => {
            game.item.pointer = Qt.point(mouse.x, mouse.y)
            game.item.button(true)
        }
        onReleased: game.item.button(false)
    }

    Shortcut {
        sequences: ["Esc"]
        context: Qt.ApplicationShortcut
        // Esc leaves the game for the desktop, from anywhere.
        onActivated: win.leave()
    }

    // While playing: the way back to the menu, in the corner.
    Rectangle {
        anchors.top: parent.top
        anchors.right: parent.right
        anchors.margins: 16
        width: menuLabel.implicitWidth + 32
        height: 40
        radius: 20
        visible: win.mode === "game"
        color: Qt.rgba(0, 0, 0, menuHover.hovered ? 0.75 : 0.4)
        border.color: Qt.rgba(1, 1, 1, 0.25)

        Text {
            id: menuLabel

            anchors.centerIn: parent
            text: win.tr("Menu")
            color: "white"
            font.pixelSize: 16
        }

        HoverHandler {
            id: menuHover
        }

        TapHandler {
            onTapped: win.mode = "menu"
        }
    }

    // The first screen and the menu.
    Rectangle {
        anchors.fill: parent
        visible: win.mode !== "game"
        color: Qt.rgba(0.03, 0.04, 0.06, win.mode === "start" ? 0.92 : 0.7)

        // Clicks stay here, not in the game below.
        MouseArea {
            anchors.fill: parent
        }

        Column {
            anchors.centerIn: parent
            width: Math.min(parent.width * 0.5, 640)
            spacing: 16

            Text {
                width: parent.width
                text: win.mode === "start" ? (play.title || "WallKiln") : win.tr("Paused")
                color: "white"
                font.pixelSize: 40
                font.bold: true
                horizontalAlignment: Text.AlignHCenter
                wrapMode: Text.WordWrap
            }

            Text {
                width: parent.width
                visible: win.rulesOpen || (win.mode === "start" && rulesBody.text !== "")
                text: rulesBody.text
                color: Qt.rgba(1, 1, 1, 0.85)
                font.pixelSize: 18
                lineHeight: 1.25
                wrapMode: Text.WordWrap
            }

            Text {
                id: rulesBody

                visible: false
                // The first line is the title, already shown above.
                text: {
                    const lines = (play.rules || "").split("\n")
                    const body = lines.slice(1).join("\n").trim()
                    const keys = win.web ? win.tr("The mouse and the keyboard play.") : win.tr("The mouse plays: move it, click and drag.")
                    return (body !== "" ? body + "\n\n" : "") + keys + " " + win.tr("The Menu button pauses the game; Esc goes back to the desktop.")
                }
            }

            Item {
                width: 1
                height: 8
            }

            Repeater {
                model: win.mode === "start"
                    ? [[win.tr("Play"), "game"], [win.tr("Back to Desktop"), "quit"]]
                    : [[win.tr("Resume"), "game"], [win.tr("Restart"), "restart"], [win.rulesOpen ? win.tr("Hide Rules") : win.tr("How to Play"), "rules"], [win.tr("Back to Desktop"), "quit"]]

                delegate: Rectangle {
                    required property var modelData

                    width: parent.width
                    height: 52
                    radius: 12
                    color: hover.hovered ? Qt.rgba(1, 1, 1, 0.22) : Qt.rgba(1, 1, 1, 0.1)
                    border.color: Qt.rgba(1, 1, 1, 0.25)

                    Text {
                        anchors.centerIn: parent
                        text: modelData[0]
                        color: "white"
                        font.pixelSize: 20
                    }

                    HoverHandler {
                        id: hover

                        cursorShape: Qt.PointingHandCursor
                    }

                    TapHandler {
                        onTapped: {
                            const what = modelData[1]
                            if (what === "game") {
                                win.rulesOpen = false
                                win.mode = "game"
                            } else if (what === "restart") {
                                win.rulesOpen = false
                                win.restart()
                            } else if (what === "rules") {
                                win.rulesOpen = !win.rulesOpen
                            } else {
                                win.leave()
                            }
                        }
                    }
                }
            }
        }
    }
}
