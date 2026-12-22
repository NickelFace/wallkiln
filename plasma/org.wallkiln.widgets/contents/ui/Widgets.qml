// SPDX-License-Identifier: GPL-3.0-or-later
// Pills in a row and one panel above them. Nothing goes to the network until a
// city is typed; then only that name and its coordinates go to open-meteo.com.
import QtQuick
import QtQuick.Controls as QQC2
import QtMultimedia
import org.kde.kirigami as Kirigami
import org.kde.plasma.plasma5support as P5Support
import org.kde.taskmanager as TaskManager

Item {
    id: root

    // city, latitude, longitude, musicFolder, waterMl, waterDay
    required property var settings

    property string open: ""
    property string humidity: ""
    property string temperature: ""
    property string weatherError: ""
    property var tracks: []
    property int track: -1
    property var games: []
    property int seconds: 25 * 60
    property int remaining: seconds
    property double until: 0
    readonly property bool counting: until > 0
    readonly property string today: Qt.formatDate(new Date(), "yyyy-MM-dd")
    // Words in WallKiln's language, keyed by the English ones; English without WallKiln.
    property var words: ({})

    implicitWidth: 560
    implicitHeight: 440

    function tr(english, values) {
        let out = words[english] || english
        for (const name in values || {})
            out = out.replace("{" + name + "}", values[name])
        return out
    }

    // Asked again whenever a panel opens, so a new language shows without a restart.
    function askWords() {
        shell.run("wallkiln words widgets", out => {
            try {
                words = JSON.parse(out || "{}")
            } catch (e) {
                words = {}
            }
        })
    }

    Component.onCompleted: askWords()

    function quoted(text) {
        return "'" + String(text).replace(/'/g, "'\\''") + "'"
    }

    function localPath(url) {
        return decodeURIComponent(String(url).replace(/^file:\/\//, ""))
    }

    function toggle(name) {
        open = open === name ? "" : name
        askWords()
        if (open === "music")
            findMusic()
        if (open === "games")
            shell.run("python3 -I " + quoted(localPath(Qt.resolvedUrl("../code/games.py"))),
                      out => games = JSON.parse(out || "[]"))
    }

    // ── Commands ──
    P5Support.DataSource {
        id: shell

        property var waiting: ({})

        engine: "executable"
        connectedSources: []

        function run(command, done) {
            waiting[command] = done || null
            connectSource(command)
        }

        onNewData: (source, data) => {
            const done = waiting[source]
            delete waiting[source]
            disconnectSource(source)
            if (done)
                done(data["stdout"])
        }
    }

    // ── Weather ──
    function get(url, done) {
        const request = new XMLHttpRequest()
        request.onreadystatechange = () => {
            if (request.readyState !== XMLHttpRequest.DONE)
                return
            if (request.status !== 200) {
                weatherError = root.tr("Cannot reach open-meteo.com")
                return
            }
            done(JSON.parse(request.responseText))
        }
        request.open("GET", url)
        request.send()
    }

    function findCity(name) {
        weatherError = ""
        get("https://geocoding-api.open-meteo.com/v1/search?count=1&language=ru&name=" + encodeURIComponent(name), answer => {
            if (!answer.results) {
                weatherError = root.tr("City not found")
                return
            }
            settings.city = answer.results[0].name
            settings.latitude = answer.results[0].latitude
            settings.longitude = answer.results[0].longitude
            weather()
        })
    }

    function weather() {
        if (!settings.city)
            return
        get("https://api.open-meteo.com/v1/forecast?current=temperature_2m,relative_humidity_2m&latitude="
            + settings.latitude + "&longitude=" + settings.longitude, answer => {
            humidity = Math.round(answer.current.relative_humidity_2m) + "%"
            temperature = Math.round(answer.current.temperature_2m) + "°"
            weatherError = ""
        })
    }

    Timer {
        interval: 30 * 60 * 1000
        running: true
        repeat: true
        triggeredOnStart: true
        onTriggered: root.weather()
    }

    // ── Water ──
    readonly property int water: settings.waterDay === today ? settings.waterMl : 0

    function drink(ml) {
        const total = Math.max(0, water + ml)
        settings.waterDay = Qt.formatDate(new Date(), "yyyy-MM-dd")
        settings.waterMl = total
    }

    // ── Timer ──
    function startStop() {
        if (counting) {
            until = 0
        } else {
            if (remaining <= 0)
                remaining = seconds
            until = Date.now() + remaining * 1000
        }
    }

    function reset() {
        until = 0
        remaining = seconds
    }

    Timer {
        interval: 250
        running: root.counting
        repeat: true
        onTriggered: {
            root.remaining = Math.max(0, Math.ceil((root.until - Date.now()) / 1000))
            if (root.remaining === 0) {
                root.until = 0
                shell.run("notify-send -a WallKiln -u critical " + root.quoted(root.tr("Timer")) + " " + root.quoted(root.tr("Time is up")))
            }
        }
    }

    // ── Music ──
    function findMusic() {
        const folder = settings.musicFolder ? quoted(settings.musicFolder) : "\"$HOME/Music\""
        shell.run("find " + folder + " -type f \\( -iname '*.mp3' -o -iname '*.flac' -o -iname '*.ogg' -o -iname '*.opus'"
                  + " -o -iname '*.m4a' -o -iname '*.wav' \\) 2>/dev/null | sort | head -n 5000",
                  out => {
                      const playing = tracks[track]
                      tracks = out.split("\n").filter(line => line !== "")
                      track = tracks.indexOf(playing)
                  })
    }

    function play(index) {
        if (tracks.length === 0)
            return
        track = (index + tracks.length) % tracks.length
        player.source = "file://" + tracks[track].split("/").map(encodeURIComponent).join("/")
        player.play()
    }

    function title(path) {
        return path.slice(path.lastIndexOf("/") + 1).replace(/\.[^.]+$/, "")
    }

    MediaPlayer {
        id: player

        audioOutput: AudioOutput {}
        onMediaStatusChanged: if (mediaStatus === MediaPlayer.EndOfMedia) root.play(root.track + 1)
    }

    // ── Open windows ──
    TaskManager.TasksModel {
        id: tasks

        groupMode: TaskManager.TasksModel.GroupDisabled
        sortMode: TaskManager.TasksModel.SortAlpha
    }

    // ── Panel ──
    Rectangle {
        id: panel

        visible: root.open !== ""
        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: pills.top
        anchors.bottomMargin: 10
        width: Math.min(420, parent.width)
        height: root.open === "weather" ? 118 : Math.max(120, parent.height - pills.height - 30)
        radius: 18
        color: "#e6101820"
        border.color: "#33ffffff"
        clip: true

        Column {
            visible: root.open === "weather"
            anchors.fill: parent
            anchors.margins: 14
            spacing: 8

            Text {
                color: "white"
                font.pixelSize: 15
                text: root.settings.city
                      ? root.tr("{city}: humidity {humidity}, {temperature}", {city: root.settings.city, humidity: root.humidity || "…", temperature: root.temperature || "…"})
                      : root.tr("Type a city and press Enter")
            }

            QQC2.TextField {
                width: parent.width
                placeholderText: root.tr("City")
                onAccepted: {
                    root.findCity(text.trim())
                    text = ""
                }
            }

            Text {
                color: root.weatherError ? "#ff9a9a" : "#99ffffff"
                font.pixelSize: 11
                text: root.weatherError || root.tr("Data: open-meteo.com")
            }
        }

        ListView {
            id: list

            visible: root.open !== "weather"
            anchors.fill: parent
            anchors.margins: 8
            clip: true
            model: root.open === "music" ? root.tracks : root.open === "games" ? root.games : root.open === "windows" ? tasks : null
            QQC2.ScrollBar.vertical: QQC2.ScrollBar {}

            delegate: Rectangle {
                id: entry

                required property int index
                required property var model

                width: ListView.view.width
                height: 34
                radius: 9
                color: hover.containsMouse ? "#33ffffff"
                     : root.open === "music" && index === root.track ? "#22ffffff" : "transparent"

                Row {
                    anchors.fill: parent
                    anchors.leftMargin: 8
                    spacing: 8

                    Kirigami.Icon {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 20
                        height: 20
                        source: root.open === "windows" ? entry.model.decoration
                              : root.open === "games" ? entry.model.modelData.icon : "audio-x-generic"
                        fallback: "applications-games"
                    }

                    Text {
                        anchors.verticalCenter: parent.verticalCenter
                        width: entry.width - 44
                        elide: Text.ElideRight
                        color: "white"
                        font.pixelSize: 14
                        text: root.open === "windows" ? entry.model.display
                            : root.open === "games" ? entry.model.modelData.name
                            : root.open === "music" ? root.title(entry.model.modelData) : ""
                    }
                }

                MouseArea {
                    id: hover

                    anchors.fill: parent
                    hoverEnabled: true
                    onClicked: {
                        if (root.open === "music") {
                            root.play(entry.index)
                            return
                        }
                        if (root.open === "windows")
                            tasks.requestActivate(tasks.makeModelIndex(entry.index))
                        else
                            shell.run(root.games[entry.index].command)
                        root.open = ""
                    }
                }
            }

            Text {
                anchors.centerIn: parent
                visible: list.count === 0
                color: "#99ffffff"
                text: root.open === "music" ? root.tr("No music in the folder") : root.open === "games" ? root.tr("No games found") : root.tr("No open windows")
            }
        }
    }

    // ── Pills ──
    Row {
        id: pills

        anchors.horizontalCenter: parent.horizontalCenter
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 8
        spacing: 10

        Pill {
            icon: "weather-showers"
            label: root.humidity || "—%"
            active: root.open === "weather"
            onClicked: root.toggle("weather")
        }

        Pill {
            icon: "color-fill"
            label: root.water + " " + root.tr("ml")
            onClicked: root.drink(250)
            onSecondary: root.drink(-250)
        }

        Pill {
            icon: root.counting ? "media-playback-pause" : "chronometer"
            label: Math.floor(root.remaining / 60) + ":" + String(root.remaining % 60).padStart(2, "0")
            onClicked: root.startStop()
            onSecondary: root.reset()
            onWheeled: steps => {
                if (root.counting)
                    return
                root.seconds = Math.max(60, Math.min(180 * 60, root.seconds + steps * 60))
                root.remaining = root.seconds
            }
        }

        Pill {
            icon: player.playbackState === MediaPlayer.PlayingState ? "media-playback-pause" : "view-media-equalizer"
            active: root.open === "music"
            // Click: the list. Right click: play or pause. Wheel: next or previous.
            onClicked: root.toggle("music")
            onSecondary: {
                if (player.playbackState === MediaPlayer.PlayingState)
                    player.pause()
                else if (root.track >= 0)
                    player.play()
            }
            onWheeled: steps => { if (root.track >= 0) root.play(root.track - steps) }
        }

        Pill {
            icon: "window-duplicate"
            label: String(tasks.count)
            active: root.open === "windows"
            onClicked: root.toggle("windows")
        }

        Pill {
            icon: "input-gamepad"
            label: root.tr("Games")
            active: root.open === "games"
            onClicked: root.toggle("games")
        }
    }
}
