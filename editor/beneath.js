// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//
// beneath.js — in the editor, what a page finds on the desktop: its settings (GIVEN), the language
// and the sound. It runs in the page, before its own scripts; the editor is another site for it.
let levels = new Array(128).fill(0);
const listeners = [];
window.wallkilnPaused = false;
window.wallkilnLanguage = LANGUAGE;
window.wallpaperRegisterAudioListener = f => { listeners.push(f); if (listeners.length === 1) setInterval(() => { for (const l of listeners) l(levels); }, 33); };
for (const name of ['Status', 'Properties', 'Thumbnail', 'Playback', 'Timeline']) window['wallpaperRegisterMedia' + name + 'Listener'] = () => {};
window.wallpaperMediaIntegration = { PLAYBACK_PLAYING: 1, PLAYBACK_PAUSED: 2, PLAYBACK_STOPPED: 0 };
window.wallpaperGetUtilities = () => ({ isScreensaver: () => false, isWallpaper: () => true });
window.wallpaperRequestRandomFileForProperty = () => {};
addEventListener('message', e => { if (e.source === parent && Array.isArray(e.data) && e.data.length === 128) levels = e.data; });
addEventListener('load', () => {
    const l = window.wallpaperPropertyListener; if (!l) return;
    if (l.applyGeneralProperties) l.applyGeneralProperties({ fps: 30 });
    if (l.applyUserProperties) l.applyUserProperties(GIVEN);
});
