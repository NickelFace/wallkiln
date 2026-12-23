// SPDX-License-Identifier: GPL-3.0-or-later
// A web wallpaper. The page is somebody else's code, so it gets no navigation
// away from its folder, no windows and no permissions. It reaches the network
// only behind PageGuard (org.wallkiln.web), which keeps it off the disk;
// without that module it gets no network at all.
import QtQuick
import QtWebEngine

Item {
    id: web

    property string source
    property string properties
    property bool paused: false
    // Silent until told otherwise: on the desktop it is heard while sound is on
    // in WallKiln, and a game in its own window always.
    property bool muted: true
    // One store per monitor: two engine profiles must not share one. Set it
    // before the source, so that the page starts with what it saved.
    property string store: ""

    onStoreChanged: {
        saved.storageName = store
        saved.offTheRecord = false
    }

    WebEngineProfile {
        id: saved
    }

    // The wallkiln program, which measures the sound for pages that ask for
    // it; empty (no live module) leaves them silence.
    property string program: ""
    // The page registered an audio listener, or one for the media player.
    property bool wantsAudio: false
    property bool wantsMedia: false

    // PageGuard, when its module is installed: then, and only then, the page
    // may reach the network (https and wss), and of the disk only its own copy
    // and the files the user chose.
    property var guard: null
    readonly property bool guarded: guard !== null

    function guardUp() {
        if (guard !== null)
            return
        try {
            const made = Qt.createQmlObject("import org.wallkiln.web; PageGuard {}", web, "guard")
            made.profile = saved
            guard = made
        } catch (e) {
            console.info("WallKiln web: no org.wallkiln.web module, the page stays off the network")
        }
        allow()
    }

    // The wallpaper's own copy (…/wallkiln/web/<name>) and every chosen file.
    function allow() {
        if (guard === null)
            return
        const path = decodeURIComponent(source.toString().replace(/^file:\/\//, ""))
        const at = path.indexOf("/wallkiln/web/")
        const end = at < 0 ? -1 : path.indexOf("/", at + "/wallkiln/web/".length)
        const places = [end < 0 ? path.substring(0, path.lastIndexOf("/")) : path.substring(0, end)]
        try {
            const all = JSON.parse(properties || "{}")
            for (const name in all) {
                const p = all[name]
                if (p && p.type === "file" && typeof p.value === "string" && p.value !== "")
                    places.push("/" + decodeURIComponent(p.value))
            }
        } catch (e) {}
        guard.allowed = places
    }

    // What Wallpaper Engine offers to a page, reduced to defaults. Without
    // the guard the page cannot reach the network because
    // localContentCanAccessRemoteUrls is false below. The policy written into copied pages is not enough: it
    // does not act on SVG and XHTML documents, and with remote access on
    // such a page has sent a local file to a server. WebRTC is removed here,
    // which neither covers.
    readonly property string shim: `
        (function () {
            delete window.RTCPeerConnection;
            delete window.webkitRTCPeerConnection;

            // Pages made with a router keep their place in the address, which the
            // engine refuses for files: they get the entry without the address.
            for (const name of ['pushState', 'replaceState']) {
                const real = History.prototype[name];
                History.prototype[name] = function (state, title, address) {
                    try {
                        real.call(this, state, title, address);
                    } catch (e) {
                        real.call(this, state, title);
                    }
                };
            }

            let levels = new Array(128).fill(0);
            const listeners = [];
            window.wallkilnPaused = false;
            window.wallkilnWantsAudio = false;
            window.wallkilnAudio = function (values) { levels = values; };
            window.wallpaperRegisterAudioListener = function (listener) {
                window.wallkilnWantsAudio = true;
                listeners.push(listener);
                if (listeners.length === 1)
                    setInterval(function () { if (!window.wallkilnPaused) for (const l of listeners) l(levels); }, 33);
            };
            // Who listens late hears the last news at once.
            const media = {}, news = {};
            window.wallkilnWantsMedia = false;
            window.wallkilnMedia = function (event, value) {
                news[event] = value;
                for (const l of media[event] || []) l(value);
            };
            for (const name of ['MediaStatus', 'MediaProperties', 'MediaThumbnail', 'MediaPlayback', 'MediaTimeline'])
                window['wallpaperRegister' + name + 'Listener'] = function (listener) {
                    const event = name[0].toLowerCase() + name.slice(1) + 'Changed';
                    window.wallkilnWantsMedia = true;
                    (media[event] = media[event] || []).push(listener);
                    if (event in news) listener(news[event]);
                };
            window.wallpaperMediaIntegration = { PLAYBACK_PLAYING: 1, PLAYBACK_PAUSED: 2, PLAYBACK_STOPPED: 0 };
            window.wallpaperRequestRandomFileForProperty = function () {};

            // Desktop icons take the real mouse, so WallKiln replays it here.
            let over = null, pressed = null;
            function chain(e) { const all = []; for (; e; e = e.parentElement) all.push(e); return all; }
            window.wallkilnMouse = function (kind, x, y, down) {
                const t = document.elementFromPoint(x, y);
                if (!t) return;
                const send = function (target, type, bubbles, button) {
                    const C = type.startsWith('pointer') ? PointerEvent : MouseEvent;
                    target.dispatchEvent(new C(type, { clientX: x, clientY: y, screenX: x, screenY: y,
                        bubbles: bubbles, cancelable: true, composed: true, view: window, button: button,
                        buttons: down ? 1 : 0, pointerId: 1, pointerType: 'mouse', isPrimary: true,
                        detail: type === 'click' ? 1 : 0 }));
                };
                if (t !== over) {
                    const before = chain(over), after = chain(t);
                    if (over) {
                        send(over, 'pointerout', true, -1); send(over, 'mouseout', true, 0);
                        for (const e of before) if (!after.includes(e)) { send(e, 'pointerleave', false, -1); send(e, 'mouseleave', false, 0); }
                    }
                    send(t, 'pointerover', true, -1); send(t, 'mouseover', true, 0);
                    for (const e of after.reverse()) if (!before.includes(e)) { send(e, 'pointerenter', false, -1); send(e, 'mouseenter', false, 0); }
                    over = t;
                }
                if (kind === 'move') {
                    send(t, 'pointermove', true, -1); send(t, 'mousemove', true, 0);
                } else if (kind === 'down') {
                    pressed = t;
                    send(t, 'pointerdown', true, 0); send(t, 'mousedown', true, 0);
                    if (t.focus) t.focus();
                } else {
                    send(t, 'pointerup', true, 0); send(t, 'mouseup', true, 0);
                    // As a real click: on the nearest element that saw both ends.
                    const ends = chain(t);
                    const target = chain(pressed).find(function (e) { return ends.includes(e); });
                    if (target) send(target, 'click', true, 0);
                    pressed = null;
                }
            };
        })();`

    function call(expression) {
        view.runJavaScript("if (window.wallpaperPropertyListener) { " + expression + " }")
    }

    function configure() {
        let user = {}
        try {
            user = JSON.parse(properties || "{}")
        } catch (e) {
            console.warn("WallKiln web:", e)
        }
        call("const l = window.wallpaperPropertyListener;"
             + "if (l.applyGeneralProperties) l.applyGeneralProperties({fps: 30});"
             + "if (l.applyUserProperties) l.applyUserProperties(" + JSON.stringify(user) + ");")
    }

    property point pointer
    property bool pointerNew: false
    property bool pointerDown: false

    function send(kind) {
        view.runJavaScript("if (window.wallkilnMouse) window.wallkilnMouse('" + kind + "', "
            + pointer.x + ", " + pointer.y + ", " + pointerDown + ")")
    }

    // The desktop icons lie above the page and take the mouse, so the page is
    // told where the cursor is and what the left button does instead.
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
        send(down ? "down" : "up")
    }

    Timer {
        interval: 16
        repeat: true
        running: web.pointerNew && !web.paused
        onTriggered: {
            web.pointerNew = false
            web.send("move")
        }
    }

    function pause() {
        view.runJavaScript("window.wallkilnPaused = " + paused)
        call("if (window.wallpaperPropertyListener.setPaused) window.wallpaperPropertyListener.setPaused(" + paused + ")")
        // A frozen page runs no scripts and draws nothing; it must be hidden.
        if (paused) {
            freeze.restart()
        } else {
            freeze.stop()
            view.lifecycleState = WebEngineView.LifecycleState.Active
            view.visible = true
        }
    }

    onPausedChanged: pause()

    Timer {
        id: freeze

        interval: 500
        onTriggered: {
            view.visible = false
            view.lifecycleState = WebEngineView.LifecycleState.Frozen
        }
    }

    // Some pages register their listener only after loading has finished.
    Timer {
        id: again

        interval: 700
        onTriggered: {
            web.configure()
            web.askWishes()
        }
    }

    function askWishes() {
        view.runJavaScript("!!window.wallkilnWantsAudio", wants => web.wantsAudio = wants === true)
        view.runJavaScript("!!window.wallkilnWantsMedia", wants => web.wantsMedia = wants === true)
    }

    // Started only for a page that listens, and only with the live module.
    Loader {
        id: audio

        active: web.wantsAudio && web.program !== ""
        source: "WebAudio.qml"
        onLoaded: {
            item.program = Qt.binding(() => web.program)
            item.paused = Qt.binding(() => web.paused)
        }
        onStatusChanged: if (status === Loader.Error) console.warn("WallKiln web: the org.wallkiln.live module is not available, the page hears silence")
    }

    Connections {
        target: audio.item
        function onLevelsChanged() {
            const values = audio.item.levels.map(v => Math.round(v * 1000) / 1000)
            view.runJavaScript("if (window.wallkilnAudio) window.wallkilnAudio(" + JSON.stringify(values) + ")")
        }
    }

    // The same for the media player. Asked again after a pause, so that the
    // page learns what changed meanwhile.
    Loader {
        id: media

        active: web.wantsMedia && web.program !== "" && !web.paused
        source: "WebMedia.qml"
        onLoaded: item.program = web.program
        onStatusChanged: if (status === Loader.Error) console.warn("WallKiln web: the org.wallkiln.live module is not available, the page does not see the media player")
    }

    Connections {
        target: media.item
        // Both are JSON already.
        function onNews(event, value) {
            view.runJavaScript("if (window.wallkilnMedia) window.wallkilnMedia(" + event + ", " + value + ")")
        }
    }

    WebEngineView {
        id: view

        anchors.fill: parent
        profile: saved
        backgroundColor: "black"
        audioMuted: web.muted

        settings.localContentCanAccessFileUrls: true
        // Only behind the guard: see the shim above.
        settings.localContentCanAccessRemoteUrls: web.guarded
        settings.javascriptCanOpenWindows: false
        settings.javascriptCanAccessClipboard: false
        settings.playbackRequiresUserGesture: false
        settings.showScrollBars: false

        Component.onCompleted: {
            web.guardUp()
            userScripts.collection = [{
                name: "wallkiln",
                sourceCode: web.shim,
                injectionPoint: WebEngineScript.DocumentCreation,
                worldId: WebEngineScript.MainWorld,
                runsOnSubFrames: true
            }]
            if (web.source !== "")
                url = web.source
        }

        onNavigationRequested: request => {
            // Both as the engine writes them: the page's own address has
            // %20 for a space, the request a plain space.
            const page = Qt.resolvedUrl(web.source).toString()
            const folder = page.substring(0, page.lastIndexOf("/") + 1)
            if (!request.url.toString().startsWith(folder))
                request.reject()
        }
        onContextMenuRequested: request => request.accepted = true
        onPermissionRequested: permission => permission.deny()
        onJavaScriptDialogRequested: request => {
            request.accepted = true
            request.dialogReject()
        }
        onLoadingChanged: info => {
            if (info.status === WebEngineView.LoadSucceededStatus) {
                web.wantsAudio = false
                web.wantsMedia = false
                web.configure()
                web.askWishes()
                again.restart()
                web.pause()
            }
        }
    }

    onSourceChanged: {
        allow()
        if (source !== "")
            view.url = source
    }
    onPropertiesChanged: {
        allow()
        configure()
    }
}
