// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// Run in every web wallpaper on Windows before its own scripts: the calls of
// Wallpaper Engine's page API, fed by the tray process (win.rs). The Linux
// plugin has the same in WebView.qml.
(function () {
    delete window.RTCPeerConnection;
    delete window.webkitRTCPeerConnection;

    // Pages made with a router keep their place in the address, which is
    // refused for files: they get the entry without the address.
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

    // Sound: 128 values (64 bands left, then 64 right), pushed by WallKiln.
    let levels = new Array(128).fill(0);
    const listeners = [];
    window.wallkilnPaused = false;
    window.wallkilnAudio = function (values) { levels = values; };
    window.wallpaperRegisterAudioListener = function (listener) {
        listeners.push(listener);
        if (listeners.length === 1)
            setInterval(function () { if (!window.wallkilnPaused) for (const l of listeners) l(levels); }, 33);
    };

    // What the media player plays is not read on Windows yet: the calls exist
    // so that pages using them still start.
    for (const name of ['MediaStatus', 'MediaProperties', 'MediaThumbnail', 'MediaPlayback', 'MediaTimeline'])
        window['wallpaperRegister' + name + 'Listener'] = function () {};
    window.wallpaperMediaIntegration = { PLAYBACK_PLAYING: 1, PLAYBACK_PAUSED: 2, PLAYBACK_STOPPED: 0 };
    window.wallpaperRequestRandomFileForProperty = function () {};

    // Settings: given once the page has set up its listener, and again when
    // the user changes them.
    let settings = null;
    function give() {
        const l = window.wallpaperPropertyListener;
        if (!l || !settings) return;
        try {
            if (l.applyGeneralProperties) l.applyGeneralProperties({ fps: 30 });
            if (l.applyUserProperties) l.applyUserProperties(settings);
        } catch (e) {
            console.error('WallKiln:', e);
        }
    }
    window.wallkilnSettings = function (values) {
        settings = values;
        if (document.readyState === 'complete') give();
    };
    window.addEventListener('load', give);

    window.wallkilnPause = function (paused) {
        window.wallkilnPaused = paused;
        const l = window.wallpaperPropertyListener;
        if (l && l.setPaused) try { l.setPaused(paused); } catch (e) {}
    };
})();
