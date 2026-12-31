// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
// More of what Wallpaper Engine offers to a page, on Windows (win_web.rs): the files and folders the
// user chose for it, and the lights of the keyboard. On Plasma WebView.qml has the same.
(function () {
    // Pages put `file:///` before the path of a chosen file. Here a page has an address of its own and
    // may load no such thing, so WallKiln serves these files too and the addresses are changed on the way.
    let places = [];
    const slashes = function (path) { return path.replace(/\\/g, '/'); };
    window.wallkilnPlaces = function (all) {
        places = Object.keys(all).map(function (from) { return [slashes(from).toLowerCase(), all[from]]; });
    };
    // Also what would end a `url(...)` or the attribute it stands in.
    const part = function (name) { return encodeURIComponent(name).replace(/[()']/g, function (c) { return '%' + c.charCodeAt(0).toString(16); }); };
    const local = function (value) {
        const text = value instanceof URL ? value.href : value;
        if (typeof text !== 'string' || !/^\s*file:/i.test(text)) return value;
        let path = text.trim().replace(/^file:[/\\]*/i, '');
        try { path = decodeURIComponent(path); } catch (e) {}
        path = slashes(path);
        for (const [from, to] of places)
            if (path.toLowerCase().startsWith(from)) return to + path.slice(from.length).split('/').map(part).join('/');
        return value;
    };
    const inStyle = function (value) {
        if (typeof value !== 'string' || !/file:/i.test(value)) return value;
        return value.replace(/url\(\s*(?:"(file:[^"]*)"|'(file:[^']*)'|(file:[^"')]*))\s*\)/gi, function (all, a, b, c) {
            return 'url(' + local(a || b || c) + ')';
        });
    };
    const inPage = function (value) {
        if (typeof value !== 'string' || !/file:/i.test(value)) return value;
        return inStyle(value.replace(/\b(src|href|poster)\s*=\s*(?:"(file:[^"]*)"|'(file:[^']*)')/gi, function (all, name, a, b) {
            return name + '="' + local(a || b) + '"';
        }));
    };
    const change = function (type, name, by) {
        const own = Object.getOwnPropertyDescriptor(type.prototype, name);
        if (!own || !own.set) return;
        Object.defineProperty(type.prototype, name, Object.assign({}, own, { set: function (value) {
            const to = by(value);
            // Pages read the points of their pictures, which another address allows only when asked so.
            if (to !== value && by === local && 'crossOrigin' in this) this.crossOrigin = 'anonymous';
            own.set.call(this, to);
        } }));
    };
    for (const type of [HTMLImageElement, HTMLMediaElement, HTMLSourceElement]) change(type, 'src', local);
    change(HTMLVideoElement, 'poster', local);
    change(Element, 'innerHTML', inPage);
    change(CSSStyleDeclaration, 'cssText', inStyle);
    const setAttribute = Element.prototype.setAttribute;
    Element.prototype.setAttribute = function (name, value) {
        const key = String(name).toLowerCase();
        if (key === 'style') return setAttribute.call(this, name, inStyle(value));
        if (key !== 'src' && key !== 'href' && key !== 'poster') return setAttribute.call(this, name, value);
        const to = local(value);
        if (to !== value && 'crossOrigin' in this) this.crossOrigin = 'anonymous';
        return setAttribute.call(this, name, to);
    };
    const setProperty = CSSStyleDeclaration.prototype.setProperty;
    CSSStyleDeclaration.prototype.setProperty = function (name, value, priority) {
        return setProperty.call(this, name, inStyle(value), priority === undefined ? '' : priority);
    };
    // `style.backgroundImage = ...` reaches no setter that could be changed, so the style itself is stood in for.
    const styles = new WeakMap();
    const style = Object.getOwnPropertyDescriptor(HTMLElement.prototype, 'style');
    if (style && style.get) Object.defineProperty(HTMLElement.prototype, 'style', {
        configurable: true, enumerable: true,
        set: function (value) { style.set.call(this, inStyle(value)); },
        get: function () {
            const real = style.get.call(this);
            if (!styles.has(real)) styles.set(real, new Proxy(real, {
                get: function (_, name) {
                    const value = real[name];
                    return typeof value === 'function' ? value.bind(real) : value;
                },
                set: function (_, name, value) { real[name] = inStyle(value); return true; },
            }));
            return styles.get(real);
        },
    });
    const RealAudio = window.Audio;
    window.Audio = function (src) {
        const audio = new RealAudio();
        audio.preload = 'auto';
        if (src !== undefined) audio.src = src;
        return audio;
    };
    window.Audio.prototype = RealAudio.prototype;
    const fetched = window.fetch;
    window.fetch = function (what, how) { return fetched.call(window, local(what), how); };
    const open = XMLHttpRequest.prototype.open;
    XMLHttpRequest.prototype.open = function (method, url) {
        const rest = Array.prototype.slice.call(arguments, 2);
        return open.apply(this, [method, local(url)].concat(rest));
    };

    // Folders the user chose for settings of the kind "directory". A page
    // either asks for one file at a time, or ("fetchall") is told of all.
    const folders = {};
    const encoded = function (path) { return path.split('/').map(encodeURIComponent).join('/'); };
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
        answer(name, folder.last);
    };

    // The lights, as Wallpaper Engine's LED plugin: a small picture is spread
    // over them. WallKiln hands it to OpenRGB, at most twenty times a second.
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
        window.chrome.webview.postMessage('wallkiln-led ' + width + ' ' + height + ' ' + hex);
    } } };
})();
