// SPDX-License-Identifier: GPL-3.0-or-later
// A web wallpaper. The page is somebody else's code, so it gets no navigation
// away from its folder, no windows and no permissions. It reaches the network
// only behind PageGuard (org.wallkiln.web), which keeps it off the disk;
// without that module it gets no network at all.
import QtQuick
import QtWebEngine
import "PageEase.js" as Ease
import "PageLevels.js" as Levels

Item {
    id: web

    property string source
    property string properties
    property bool paused: false
    // Silent until told otherwise: on the desktop it is heard while sound is on
    // in WallKiln, and a game in its own window always.
    property bool muted: true
    // How loud the page's sounds are, 0 to 1, and how many frames a second it is asked to keep to (0: 30).
    property real volume: 1
    property int fps: 0
    onVolumeChanged: {
        prepare()
        view.runJavaScript(tellVolume())
    }
    onFpsChanged: tellGeneral()
    // Pictures a second while the computer has other work; 0: as usual.
    property int eased: 0
    readonly property int most: eased > 0 && (fps === 0 || eased < fps) ? eased : fps
    onMostChanged: view.runJavaScript(tellEase())
    function tellEase() {
        return "if (window.wallkilnEase) window.wallkilnEase(" + most + ");"
    }
    function tellVolume() {
        return "if (window.wallkilnLevel) window.wallkilnLevel(" + volume + ");"
    }
    // Whether the page is shown as the screensaver.
    property bool saver: false
    // Whether this is the screen that plays the music of the page.
    property bool leads: true
    // One store per monitor: two engine profiles must not share one. Set it
    // before the source, so that the page starts with what it saved.
    property string store: ""
    // The folder of that store, when it is not the program's own. Set before it.
    property string keptIn: ""

    onStoreChanged: {
        saved.storageName = store
        if (keptIn !== "")
            saved.persistentStoragePath = keptIn
        saved.offTheRecord = false
    }

    WebEngineProfile {
        id: saved
    }

    // The wallkiln program, which measures the sound for pages that ask for
    // it; empty (no live module) leaves them silence.
    property string program: ""
    // The page registered an audio listener, one for the media player, or one
    // for the load of the computer.
    property bool wantsAudio: false
    property bool wantsMedia: false
    property bool wantsSystem: false
    property bool wantsLed: false
    property bool wantsKeys: false

    // PageGuard, when its module is installed: then, and only then, the page
    // may reach the network (https and wss), and of the disk only its own copy
    // and the files the user chose.
    property var guard: null
    readonly property bool guarded: guard !== null

    // A wallpaper that is a page from the internet: WallKiln names its address
    // behind the "#" of the page of its own (address.rs), after the user agreed.
    // Such a page is a stranger's site, so no guard is needed to keep it off the
    // disk (a site cannot read files), and it is told only of the sound.
    property string address: ""
    function addressOf(from) {
        const found = from.match(/#wallkiln-address=([^&#]*)$/)
        const named = found ? decodeURIComponent(found[1]) : ""
        return /^https?:[/][/]/i.test(named) ? named : ""
    }
    // Before a page is opened: the guard watches WallKiln's copies only, and
    // would keep a site's plain http requests from it.
    function turnTo() {
        const next = addressOf(source)
        if (next === address)
            return
        address = next
        retry.stop()
        if (guard !== null)
            guard.profile = address === "" ? saved : null
        else if (address === "")
            guardUp()
        // Between a page of the disk and a site, the old one goes first.
        const old = view.url.toString()
        if (old !== "" && old !== "about:blank")
            sized = false
    }
    // The network may not be up yet when the desktop starts.
    Timer {
        id: retry

        interval: 30000
        onTriggered: if (web.address !== "") view.url = web.address
    }
    function host(of) {
        const found = of.match(/^https?:[/][/]([^/?#]*)/i)
        return found ? found[1].toLowerCase().replace(/^www[.]/, "") : ""
    }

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
        if (guard === null || addressOf(source) !== "")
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
                // A chosen folder, with what lies in it.
                if (p && p.type === "directory" && typeof p.value === "string" && p.value.startsWith("/"))
                    places.push(p.value.replace(/\/+$/, ""))
            }
        } catch (e) {}
        guard.allowed = places
    }

    // Pixels at each side of the page that panels cover: [top, right, bottom, left].
    property var insets: [0, 0, 0, 0]
    // It is on a part of a divided monitor, which is the whole screen to the page.
    property bool part: false
    function tellPart() {
        return part ? `for (const [name, from] of [['width', 'innerWidth'], ['height', 'innerHeight']])
            Object.defineProperty(screen, name, { get: () => window[from], configurable: true });` : ""
    }
    onPartChanged: prepare()

    // Told before the page starts, and again whenever a panel changes.
    function tellInsets() {
        return "if (window.wallkilnPanels) window.wallkilnPanels(" + JSON.stringify(insets) + ");"
    }
    onInsetsChanged: {
        prepare()
        view.runJavaScript(tellInsets())
    }

    // The language WallKiln is set to, as "en-AU" or "ru".
    property string language: "en-AU"
    function tellLanguage() {
        return "if (window.wallkilnSpeak) window.wallkilnSpeak(" + JSON.stringify(language) + ");"
    }
    onLanguageChanged: {
        prepare()
        view.runJavaScript(tellLanguage())
    }

    // Set only in a game's own window: what the page kept on the desktop, as
    // JSON. It is put back before the page starts.
    property string kept: ""
    onKeptChanged: prepare()
    // The page asks for a window of its own, opened with `query`, and hands over
    // what it keeps; or, in that window, says that it is done.
    signal playAsked(string query, string data)
    signal quitAsked()
    // The process of the page itself crashed, and the view stays empty.
    signal died()
    property double pressedAt: 0

    // Everything the page keeps, for the one who opened its window.
    function collect(done) {
        view.runJavaScript("JSON.stringify(Object.assign({}, localStorage))", done)
    }

    // What came back from that window; null when it could not be opened.
    property string news: ""
    function played(json) {
        news = json === "" ? "null" : json
        if (!paused)
            tell.restart()
    }
    Timer {
        id: tell

        interval: 400
        onTriggered: {
            if (web.news !== "" && !web.paused) {
                view.runJavaScript("if (window.wallkilnPlayed) window.wallkilnPlayed(" + web.news + ")")
                web.news = ""
            }
        }
    }

    function takeKeys() {
        view.forceActiveFocus()
    }

    function prepare() {
        view.userScripts.collection = [{
            name: "wallkiln",
            sourceCode: web.shim + "\n" + Levels.code + Ease.code + web.tellEase() + web.tellVolume() + web.tellPart() + web.tellInsets() + web.tellLanguage()
                + (kept === "" ? "" : "if (window === window.top) { window.wallkilnWindow = true; const kept = " + kept
                    + "; for (const k in kept) localStorage.setItem(k, kept[k]); }"),
            injectionPoint: WebEngineScript.DocumentCreation,
            worldId: WebEngineScript.MainWorld,
            runsOnSubFrames: true
        }]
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

            // A page may ask, on a click, for a window of its own, where the right
            // button, the wheel and the keyboard are its own too.
            window.wallkilnPlay = function (query, data) {
                console.info('wallkiln:play ' + JSON.stringify([String(query), JSON.stringify(data || {})]));
            };
            window.wallkilnQuit = function () { console.info('wallkiln:quit'); };

            // What the panels leave free: window.wallkilnFree, and the usual
            // screen.availWidth and the like, which the engine does not know here.
            window.wallkilnPanels = function (sides) {
                if (window !== window.top) return;
                const [top, right, bottom, left] = sides;
                window.wallkilnFree = { top, right, bottom, left };
                const say = { availTop: top, availLeft: left, availWidth: screen.width - left - right, availHeight: screen.height - top - bottom };
                for (const name in say) Object.defineProperty(screen, name, { value: say[name], configurable: true });
                window.dispatchEvent(new Event('wallkilnpanels'));
            };

            // The language of WallKiln: the engine only knows the system's.
            window.wallkilnSpeak = function (language) {
                window.wallkilnLanguage = language;
                window.dispatchEvent(new Event('wallkilnlanguage'));
            };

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
            // How busy the computer is, every second: WallKiln's own, no other
            // engine has it. A page looks whether the function is there.
            const systemListeners = [];
            let system = null;
            window.wallkilnWantsSystem = false;
            window.wallkilnSystem = function (value) {
                system = value;
                for (const l of systemListeners) l(value);
            };
            window.wallkilnRegisterSystemListener = function (listener) {
                window.wallkilnWantsSystem = true;
                systemListeners.push(listener);
                if (system) listener(system);
            };
            window.wallpaperMediaIntegration = { PLAYBACK_PLAYING: 1, PLAYBACK_PAUSED: 2, PLAYBACK_STOPPED: 0 };
            // The lights of the keyboard and the case, as Wallpaper Engine's LED
            // plugin: a small picture is spread over them. WallKiln hands it to
            // OpenRGB, at most twenty times a second.
            let ledAt = 0, ledLoaded = false;
            window.wallkilnLed = function () {
                if (ledLoaded) return;
                ledLoaded = true;
                const told = window.wallpaperPluginListener;
                if (told && told.onPluginLoaded) told.onPluginLoaded('led', '1.0');
            };
            window.wpPlugins = { led: { setAllDevicesByImageData: function (data, width, height) {
                const now = Date.now();
                if (!ledLoaded || now - ledAt < 50 || window.wallkilnPaused) return;
                if (!(width > 0 && height > 0 && width * height <= 16384) || data.length < width * height * 3) return;
                ledAt = now;
                let hex = '';
                for (let i = 0; i < width * height * 3; i++) hex += (256 + (data.charCodeAt(i) & 255)).toString(16).slice(1);
                console.info('wallkiln:led ' + width + ' ' + height + ' ' + hex);
            } } };

            window.wallpaperGetUtilities = function () {
                return { isScreensaver: function () { return ${saver}; }, isWallpaper: function () { return ${!saver}; } };
            };

            // Folders the user chose for settings of the kind "directory". A page
            // either asks for one file at a time, or ("fetchall") is told of all.
            const folders = {};
            const address = function (path) { return path.replace(/^[/]/, ''); };
            const encoded = function (path) { return address(path).split('/').map(encodeURIComponent).join('/'); };
            window.wallkilnDirectories = function (all) {
                const told = window.wallpaperPropertyListener || {};
                for (const name in all) {
                    const before = folders[name] ? folders[name].files : [];
                    const files = all[name].files;
                    folders[name] = { files: files, left: [], last: null };
                    if (!all[name].all) continue;
                    const gone = before.filter(function (f) { return !files.includes(f); }).map(encoded);
                    const come = files.filter(function (f) { return !before.includes(f); }).map(encoded);
                    for (let i = 0; i < gone.length && told.userDirectoryFilesRemoved; i += 200)
                        told.userDirectoryFilesRemoved(name, gone.slice(i, i + 200));
                    for (let i = 0; i < come.length && told.userDirectoryFilesAddedOrChanged; i += 200)
                        told.userDirectoryFilesAddedOrChanged(name, come.slice(i, i + 200));
                }
            };
            // Every file once before any comes again, and never the same twice in a row.
            window.wallpaperRequestRandomFileForProperty = function (name, answer) {
                const folder = folders[name];
                if (!folder || !folder.files.length || typeof answer !== 'function') return;
                if (!folder.left.length) folder.left = folder.files.slice();
                let at = Math.floor(Math.random() * folder.left.length);
                if (folder.left[at] === folder.last && folder.left.length > 1) at = (at + 1) % folder.left.length;
                folder.last = folder.left.splice(at, 1)[0];
                answer(name, address(folder.last));
            };

            // The keys, while the desktop has the keyboard and the page wants them
            // (window.wallkilnWantsKeys = true).
            window.wallkilnKey = function (down, code, key) {
                const to = document.activeElement || document.body || document;
                to.dispatchEvent(new KeyboardEvent(down ? 'keydown' : 'keyup', { code: code, key: key, bubbles: true, cancelable: true, composed: true, view: window }));
            };

            // Desktop icons take the real mouse, so WallKiln replays it here.
            let over = null, pressed = null;
            function chain(e) { const all = []; for (; e; e = e.parentElement) all.push(e); return all; }
            window.wallkilnMouse = function (kind, x, y, down) {
                let t = document.elementFromPoint(x, y);
                // Into the page's own frames; one from elsewhere stays shut.
                while (t && t.tagName === 'IFRAME') {
                    let inner = null;
                    try { inner = t.contentDocument; } catch (e) {}
                    if (!inner) break;
                    const box = t.getBoundingClientRect();
                    const found = inner.elementFromPoint(x - box.left - t.clientLeft, y - box.top - t.clientTop);
                    if (!found) break;
                    x -= box.left + t.clientLeft;
                    y -= box.top + t.clientTop;
                    t = found;
                }
                if (!t) return;
                const send = function (target, type, bubbles, button) {
                    const C = type.startsWith('pointer') ? PointerEvent : MouseEvent;
                    target.dispatchEvent(new C(type, { clientX: x, clientY: y, screenX: x, screenY: y,
                        bubbles: bubbles, cancelable: true, composed: true, view: target.ownerDocument.defaultView, button: button,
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

    // The language as Wallpaper Engine names it to pages ("en-us", "zh-chs").
    function theirLanguage() {
        const known = { en: "en-us", es: "es-es", it: "it-it", zh: "zh-chs", uk: "uk-ua", ru: "ru-ru" }
        return known[language.split("-")[0]] || "en-us"
    }

    function configure() {
        let user = {}
        try {
            user = JSON.parse(properties || "{}")
        } catch (e) {
            console.warn("WallKiln web:", e)
        }
        // The files of chosen folders go to the shim, not to the page.
        const folders = {}
        for (const name in user) {
            const p = user[name]
            if (!p || p.type !== "directory")
                continue
            folders[name] = { files: p.wallkilnFiles || [], all: p.mode === "fetchall" }
            delete p.wallkilnFiles
        }
        tellGeneral()
        call("const l = window.wallpaperPropertyListener;"
             + "if (l.applyUserProperties) l.applyUserProperties(" + JSON.stringify(user) + ");")
        view.runJavaScript("if (window.wallkilnDirectories) window.wallkilnDirectories(" + JSON.stringify(folders) + ")")
    }

    // The settings of the program a page may follow.
    function tellGeneral() {
        call("const g = window.wallpaperPropertyListener;"
             + "if (g.applyGeneralProperties) g.applyGeneralProperties({fps: " + (fps > 0 ? fps : 30) + ", language: "
             + JSON.stringify(theirLanguage()) + "});")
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

    function key(down, code, letter) {
        if (!paused || !down)
            view.runJavaScript("if (window.wallkilnKey) window.wallkilnKey(" + down + ", " + JSON.stringify(code) + ", " + JSON.stringify(letter) + ")")
    }

    function pointerButton(down, position) {
        if (paused || down === pointerDown)
            return
        pointer = position
        pointerNew = false
        pointerDown = down
        if (down)
            pressedAt = Date.now()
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
            if (news !== "")
                tell.restart()
        }
    }

    onPausedChanged: pause()

    function sayLeads() {
        call("if (window.wallpaperPropertyListener.setLeads) window.wallpaperPropertyListener.setLeads(" + leads + ")")
    }

    onLeadsChanged: sayLeads()

    // Hidden by a pause: nothing but black is left to draw.
    readonly property bool hidden: !view.visible

    Timer {
        id: freeze

        interval: 500
        onTriggered: {
            // A frozen page would never say its size: see open().
            if (web.source !== "" && !web.sized) {
                restart()
                return
            }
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
        // A site gets no keys, no news of what plays or of the computer, and no lights.
        if (address !== "")
            return
        view.runJavaScript("!!window.wallkilnWantsMedia", wants => web.wantsMedia = wants === true)
        view.runJavaScript("!!window.wallkilnWantsSystem", wants => web.wantsSystem = wants === true)
        view.runJavaScript("window.wallkilnWantsKeys === true", wants => web.wantsKeys = wants === true)
        view.runJavaScript("!!window.wallpaperPluginListener", wants => web.wantsLed = wants === true)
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

    // And for the load of the computer. Nothing is measured during a pause.
    Loader {
        id: system

        active: web.wantsSystem && web.program !== "" && !web.paused
        source: "WebSystem.qml"
        onLoaded: item.program = web.program
        onStatusChanged: if (status === Loader.Error) console.warn("WallKiln web: the org.wallkiln.live module is missing or old, the page does not see the load of the computer")
    }

    Connections {
        target: system.item
        function onNews(event, value) {
            view.runJavaScript("if (window.wallkilnSystem) window.wallkilnSystem(" + value + ")")
        }
    }

    // And the lights. `wallkiln led` ends at once unless Settings turn them on.
    Loader {
        id: led

        active: web.wantsLed && web.program !== "" && !web.paused
        source: "WebLed.qml"
        onLoaded: {
            item.program = web.program
            // Whose pictures these are, so that the wallpaper can be switched off.
            if (typeof item.say === "function")
                item.say("from web " + web.source)
        }
    }

    Connections {
        target: led.item
        // OpenRGB is there: the page may send its pictures.
        function onNews(event, value) {
            view.runJavaScript("if (window.wallkilnLed) window.wallkilnLed()")
        }
    }

    WebEngineView {
        id: view

        anchors.fill: parent
        profile: saved
        backgroundColor: "black"
        audioMuted: web.muted

        settings.localContentCanAccessFileUrls: web.address === ""
        // Only behind the guard: see the shim above.
        settings.localContentCanAccessRemoteUrls: web.guarded && web.address === ""
        settings.javascriptCanOpenWindows: false
        settings.javascriptCanAccessClipboard: false
        settings.playbackRequiresUserGesture: false
        settings.showScrollBars: false

        Component.onCompleted: {
            web.turnTo()
            if (web.address === "")
                web.guardUp()
            web.prepare()
            web.open()
        }

        onNavigationRequested: request => {
            if (!web.sized && request.url.toString() === "about:blank")
                return
            if (web.address !== "") {
                // Its own site, wherever that sends it on, and the frames it shows. A file never.
                const to = request.url.toString()
                const inner = !request.isMainFrame && /^(about|data|blob):/.test(to)
                const host = web.host(to), home = web.host(web.address)
                const own = !request.isMainFrame || request.navigationType === WebEngineNavigationRequest.RedirectNavigation
                    || host === home || host.endsWith("." + home)
                if (!inner && !(host !== "" && own))
                    request.reject()
                return
            }
            // Both as the engine writes them: the page's own address has
            // %20 for a space, the request a plain space.
            const page = Qt.resolvedUrl(web.source).toString()
            const folder = page.substring(0, page.lastIndexOf("/") + 1)
            if (!request.url.toString().startsWith(folder))
                request.reject()
        }
        onJavaScriptConsoleMessage: (level, message, line, source) => {
            // A site neither opens windows of WallKiln nor colours the lights.
            if (web.address !== "" && message.startsWith("wallkiln:"))
                return
            if (message === "wallkiln:quit") {
                web.quitAsked()
            } else if (message.startsWith("wallkiln:led ")) {
                if (led.item !== null && typeof led.item.say === "function")
                    led.item.say(message.substring(13))
            } else if (message.startsWith("wallkiln:play ")) {
                // Only as the answer to a click, so no page opens windows by itself.
                if (Date.now() - web.pressedAt > 2000)
                    return
                web.pressedAt = 0
                const asked = JSON.parse(message.substring(14))
                web.playAsked(asked[0], asked[1])
            } else {
                console.warn("js:", message, source.split("/").pop() + ":" + line)
            }
        }
        onRenderProcessTerminated: (status, code) => {
            console.warn("WallKiln web: the page crashed", status, code)
            web.died()
        }
        onContextMenuRequested: request => request.accepted = true
        // Nothing asks the user for a file or a password behind the icons.
        onFileDialogRequested: request => {
            request.accepted = true
            request.dialogReject()
        }
        onAuthenticationDialogRequested: request => {
            request.accepted = true
            request.dialogReject()
        }
        onPermissionRequested: permission => permission.deny()
        onJavaScriptDialogRequested: request => {
            request.accepted = true
            request.dialogReject()
        }
        onLoadingChanged: info => {
            if (!web.sized) {
                if (info.status === WebEngineView.LoadSucceededStatus)
                    measure.restart()
                return
            }
            if (web.address !== "" && info.status === WebEngineView.LoadFailedStatus)
                retry.restart()
            if (info.status === WebEngineView.LoadSucceededStatus) {
                web.wantsAudio = false
                web.wantsMedia = false
                web.wantsSystem = false
                web.wantsLed = false
                web.wantsKeys = false
                web.configure()
                web.sayLeads()
                web.askWishes()
                again.restart()
                web.pause()
            }
        }
    }

    // The engine gives its view a size only after the first page has begun, so
    // that page would start in a window of 0 x 0: a canvas made then stays one
    // pixel. An empty page goes first, and the wallpaper once that has a size.
    property bool sized: false
    function open() {
        if (source === "")
            return
        if (sized)
            view.url = address !== "" ? address : source
        else if (view.url.toString() !== "about:blank")
            view.url = "about:blank"
    }
    onSizedChanged: open()

    Timer {
        id: measure

        property int tries: 0

        interval: 16
        onTriggered: view.runJavaScript("innerWidth > 0 && innerHeight > 0", there => {
            // After two seconds it opens anyway, as without any size.
            if (there === true || ++tries > 120)
                web.sized = true
            else
                restart()
        })
    }

    onSourceChanged: {
        turnTo()
        allow()
        open()
    }
    onPropertiesChanged: {
        allow()
        configure()
    }
}
