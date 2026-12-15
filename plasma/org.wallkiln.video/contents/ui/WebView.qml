// SPDX-License-Identifier: GPL-3.0-or-later
// A web wallpaper. The page is somebody else's code, so it gets no network,
// no navigation away from its folder, no windows and no permissions.
import QtQuick
import QtWebEngine

Item {
    id: web

    property string source
    property string properties
    property bool paused: false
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

    // What Wallpaper Engine offers to a page, reduced to silence and defaults.
    // The network is closed by a policy written into the copied pages; this
    // only removes WebRTC, which such a policy does not cover.
    readonly property string shim: `
        (function () {
            delete window.RTCPeerConnection;
            delete window.webkitRTCPeerConnection;

            const silence = new Array(128).fill(0);
            window.wallkilnPaused = false;
            window.wallpaperRegisterAudioListener = function (listener) {
                setInterval(function () { if (!window.wallkilnPaused) listener(silence); }, 33);
            };
            for (const name of ['MediaStatus', 'MediaProperties', 'MediaThumbnail', 'MediaPlayback', 'MediaTimeline'])
                window['wallpaperRegister' + name + 'Listener'] = function () {};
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
        onTriggered: web.configure()
    }

    WebEngineView {
        id: view

        anchors.fill: parent
        profile: saved
        backgroundColor: "black"
        audioMuted: true

        settings.localContentCanAccessFileUrls: true
        settings.localContentCanAccessRemoteUrls: false
        settings.javascriptCanOpenWindows: false
        settings.javascriptCanAccessClipboard: false
        settings.playbackRequiresUserGesture: false
        settings.showScrollBars: false

        Component.onCompleted: {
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
            const folder = web.source.substring(0, web.source.lastIndexOf("/") + 1)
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
                web.configure()
                again.restart()
                web.pause()
            }
        }
    }

    onSourceChanged: if (source !== "") view.url = source
    onPropertiesChanged: configure()
}
