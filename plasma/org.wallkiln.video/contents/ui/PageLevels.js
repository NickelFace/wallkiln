// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// The volume of a web page: neither engine has one for a whole page, so the page's own sounds are turned down. Used by
// WebView.qml here and, through win_web.rs, on Windows, which takes what is between the two backquotes of this file.
.pragma library

var code = `
(function () {
    let master = 1;
    const real = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, 'volume');
    // What the page asked of each player, which it also reads back.
    const asked = new WeakMap(), players = new Set();
    function apply(player) {
        real.set.call(player, Math.max(0, Math.min(1, asked.get(player) * master)));
    }
    function hear(player) {
        if (!asked.has(player)) asked.set(player, real.get.call(player));
        players.add(player);
        apply(player);
    }
    Object.defineProperty(HTMLMediaElement.prototype, 'volume', {
        configurable: true,
        enumerable: true,
        get: function () { return asked.has(this) ? asked.get(this) : real.get.call(this); },
        set: function (value) {
            // The engine's own checks first.
            real.set.call(this, value);
            asked.set(this, real.get.call(this));
            players.add(this);
            apply(this);
        }
    });
    const play = HTMLMediaElement.prototype.play;
    HTMLMediaElement.prototype.play = function () {
        hear(this);
        return play.apply(this, arguments);
    };
    // Those that start by themselves.
    document.addEventListener('play', function (e) { if (e.target instanceof HTMLMediaElement) hear(e.target); }, true);

    // Sounds made by the page itself go through one knob before the speakers.
    const knobs = new Set();
    if (window.AudioNode) {
        const of = new WeakMap();
        const connect = AudioNode.prototype.connect, disconnect = AudioNode.prototype.disconnect;
        const knob = function (context) {
            let gain = of.get(context);
            if (!gain) {
                gain = context.createGain();
                gain.gain.value = master;
                connect.call(gain, context.destination);
                of.set(context, gain);
                knobs.add(gain);
            }
            return gain;
        };
        const speakers = function (node) {
            return window.AudioDestinationNode && node instanceof AudioDestinationNode
                && !(window.OfflineAudioContext && node.context instanceof OfflineAudioContext);
        };
        AudioNode.prototype.connect = function (to) {
            if (!speakers(to)) return connect.apply(this, arguments);
            const rest = Array.prototype.slice.call(arguments, 1);
            connect.apply(this, [knob(to.context)].concat(rest));
            return to;
        };
        AudioNode.prototype.disconnect = function (to) {
            if (!speakers(to)) return disconnect.apply(this, arguments);
            return disconnect.apply(this, [knob(to.context)].concat(Array.prototype.slice.call(arguments, 1)));
        };
    }

    window.wallkilnLevel = function (level) {
        master = Math.max(0, Math.min(1, Number(level)));
        for (const player of players) apply(player);
        for (const gain of knobs) gain.gain.value = master;
    };
})();
`
