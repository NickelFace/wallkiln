// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! win_web.rs — a page behind the desktop icons, in the WebView2 runtime.
//!
//! Used for web wallpapers and for scene videos that need more than mpv can
//! give them (a live clock, the scene's own sounds). A web wallpaper is
//! somebody else's code: it is served from its own folder under a made-up
//! host name, so it sees no other files, and it gets no navigation, no
//! windows, no downloads and no permissions. It sees no network either,
//! unless the user let that page use the internet: then it runs in a second
//! browser profile that resolves names, and may reach https hosts.

use anyhow::{Context, Result};
use std::cell::{Cell, RefCell};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_POINTER, HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClassNameW, GetCursorPos, GetForegroundWindow, GetGUIThreadInfo, GetWindowThreadProcessId, WindowFromPoint, GA_ROOT,
    GUITHREADINFO,
};

/// What Wallpaper Engine offers to a page, the same as on Plasma (WebView.qml).
const SHIM: &str = r#"
(function () {
    // Errors of the page go to WallKiln's journal.
    const tell = function (text) {
        try { window.chrome.webview.postMessage('wallkiln-error ' + String(text).slice(0, 500)); } catch (e) {}
    };
    window.addEventListener('error', function (e) {
        tell((e.message || 'error') + (e.filename ? ' at ' + e.filename + ':' + e.lineno : ''));
    });
    window.addEventListener('unhandledrejection', function (e) { tell('unhandled promise: ' + (e.reason && e.reason.message || e.reason)); });
    delete window.RTCPeerConnection;
    delete window.webkitRTCPeerConnection;

    // A paused page that can be seen keeps its last picture: what moves is held.
    const frame = window.requestAnimationFrame.bind(window), cancel = window.cancelAnimationFrame.bind(window);
    const waiting = new Map();
    let held = false, heldId = -1, stopped = [];
    window.requestAnimationFrame = function (f) {
        if (!held) return frame(f);
        waiting.set(heldId, f);
        return heldId--;
    };
    window.cancelAnimationFrame = function (id) { if (!waiting.delete(id)) cancel(id); };
    window.wallkilnHold = function (hold) {
        if (hold === held) return;
        held = hold;
        if (hold) {
            for (const a of document.getAnimations()) if (a.playState === 'running') { a.pause(); stopped.push(a); }
            for (const m of document.querySelectorAll('video, audio')) if (!m.paused) { m.pause(); stopped.push(m); }
            return;
        }
        for (const s of stopped) try { const p = s.play(); if (p) p.catch(function () {}); } catch (e) {}
        stopped = [];
        frame(function (now) {
            if (held) return;
            const all = Array.from(waiting.keys());
            for (const id of all) {
                const f = waiting.get(id);
                // One before it may have cancelled it.
                if (!waiting.delete(id)) continue;
                try { f(now); } catch (e) { tell(e && e.message || e); }
            }
        });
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
    // What the system's media controls show, from WallKiln (media.rs).
    const media = {}, lastMedia = {};
    window.wallkilnWantsMedia = false;
    for (const name of ['MediaStatus', 'MediaProperties', 'MediaThumbnail', 'MediaPlayback', 'MediaTimeline']) {
        media[name] = [];
        window['wallpaperRegister' + name + 'Listener'] = function (listener) {
            window.wallkilnWantsMedia = true;
            media[name].push(listener);
            if (lastMedia[name]) try { listener(lastMedia[name]); } catch (e) { console.error(e); }
        };
    }
    window.wallkilnMedia = function (update) {
        for (const name in update) {
            if (!media[name]) continue;
            lastMedia[name] = update[name];
            for (const l of media[name]) try { l(update[name]); } catch (e) { console.error(e); }
        }
    };
    // How busy the computer is, every second: WallKiln's own, no other
    // engine has it. A page looks whether the function is there.
    const systemListeners = [];
    let system = null;
    window.wallkilnWantsSystem = false;
    window.wallkilnSystem = function (value) {
        system = value;
        for (const l of systemListeners) try { l(value); } catch (e) { console.error(e); }
    };
    window.wallkilnRegisterSystemListener = function (listener) {
        window.wallkilnWantsSystem = true;
        systemListeners.push(listener);
        if (system) try { listener(system); } catch (e) { console.error(e); }
    };
    window.wallpaperMediaIntegration = { PLAYBACK_PLAYING: 1, PLAYBACK_PAUSED: 2, PLAYBACK_STOPPED: 0 };
    window.wallpaperGetUtilities = function () {
        return {
            isScreensaver: function () { return window.wallkilnSaver === true; },
            isWallpaper: function () { return window.wallkilnSaver !== true; }
        };
    };

    // Desktop icons take the real mouse, so WallKiln replays it here.
    let over = null, pressed = null;
    function chain(e) { const all = []; for (; e; e = e.parentElement) all.push(e); return all; }
    // The keys, while the desktop has the keyboard and the page wants them.
    window.wallkilnKey = function (down, code, key) {
        const to = document.activeElement || document.body || document;
        to.dispatchEvent(new KeyboardEvent(down ? 'keydown' : 'keyup', { code: code, key: key, bubbles: true, cancelable: true, composed: true, view: window }));
    };
    window.wallkilnMouse = function (kind, x, y, down) {
        // Seen as in a mirror, what lies under the cursor is what the engine finds there, but its own place
        // across the page is the other way round.
        let t = document.elementFromPoint(x, y);
        if (window.wallkilnMirror) x = innerWidth - x;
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
            const ends = chain(t);
            const target = chain(pressed).find(function (e) { return ends.includes(e); });
            if (target) send(target, 'click', true, 0);
            pressed = null;
        }
    };
})();"#;

/// The files and folders the user chose for a page, and the lights.
const FILES_SHIM: &str = include_str!("win_files.js");

/// The volume of a page, the same code as the Plasma plugin gives its pages.
fn levels() -> &'static str {
    let file = include_str!("../plasma/org.wallkiln.video/contents/ui/PageLevels.js");
    file.split('`').nth(1).unwrap_or_default()
}

/// What limits how often a page draws, as Plasma's.
fn easing() -> &'static str {
    let file = include_str!("../plasma/org.wallkiln.video/contents/ui/PageEase.js");
    file.split('`').nth(1).unwrap_or_default()
}

/// The language as Wallpaper Engine names it to pages.
fn their_language(code: &str) -> &'static str {
    match code.split('-').next().unwrap_or_default() {
        "es" => "es-es",
        "it" => "it-it",
        "zh" => "zh-chs",
        "uk" => "uk-ua",
        "ru" => "ru-ru",
        _ => "en-us",
    }
}

/// Whether pages may colour the lights (the user's setting), and how often OpenRGB was found.
static LIGHTS_ON: AtomicBool = AtomicBool::new(false);
static LIGHTS_FOUND: AtomicUsize = AtomicUsize::new(0);
/// The pictures of pages go to the thread that talks to OpenRGB. It starts with the first page that asks.
static LIGHTS: Mutex<Option<Sender<String>>> = Mutex::new(None);

/// The host tells what the settings say.
pub fn allow_lights(on: bool) {
    LIGHTS_ON.store(on, Ordering::Relaxed);
    if !on {
        // The thread ends when nobody can send any more.
        *LIGHTS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        LIGHTS_FOUND.store(0, Ordering::Relaxed);
    }
}

/// A picture of a scene or a video for the lights (`led::line_of`).
pub fn light(picture: String) {
    find_lights();
    if let Some(lights) = &*LIGHTS.lock().unwrap_or_else(|e| e.into_inner()) {
        let _ = lights.send(picture);
    }
}

fn find_lights() {
    let mut lights = LIGHTS.lock().unwrap_or_else(|e| e.into_inner());
    if lights.is_none() {
        let (send, lines) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            crate::led::follow(&lines, crate::led::from_settings(), |devices| {
                log::info!("web: OpenRGB has {devices} devices with lights");
                LIGHTS_FOUND.fetch_add((devices > 0) as usize, Ordering::Relaxed);
                true
            })
        });
        *lights = Some(send);
    }
}

/// What the user chose for a page: how its path begins in the page, the folder to serve, and what follows
/// the address of that folder. A single file is
/// put into a folder of its own first, so that the page sees nothing that lies beside it.
fn places(properties: &str) -> Vec<(String, PathBuf, String)> {
    let all: serde_json::Value = serde_json::from_str(properties).unwrap_or_default();
    let mut out = Vec::new();
    for property in all.as_object().into_iter().flat_map(|all| all.values()) {
        let Some(value) = property["value"].as_str().filter(|v| !v.is_empty()) else { continue };
        if property["type"] == "directory" {
            let folder = PathBuf::from(value);
            if folder.is_absolute() && folder.is_dir() {
                out.push((format!("{}/", value.replace('\\', "/").trim_end_matches('/')), folder, String::new()));
            }
        } else if property["type"] == "file" {
            let Some(file) = crate::jukebox::file_path(&format!("file:///{value}")).filter(|f| f.is_absolute() && f.is_file()) else {
                continue;
            };
            match alone(&file) {
                Ok(folder) => {
                    let name = url_path(&folder, &folder.join(file.file_name().unwrap_or_default())).unwrap_or_default();
                    out.push((file.display().to_string(), folder, name));
                }
                Err(e) => log::warn!("web: the page does not get {}: {e:#}", file.display()),
            }
        }
    }
    // The longest first: a file may come from a chosen folder's own folder.
    out.sort_by_key(|(from, ..)| std::cmp::Reverse(from.len()));
    out
}

/// Let a view load what the user chose for its page. A page that is open already does not see it before it
/// is loaded again.
fn serve(view: &ICoreWebView2, places: &[(String, PathBuf, String)]) {
    for (_, folder, _) in places {
        // SAFETY: COM calls on a live view.
        let served = unsafe {
            view.cast::<ICoreWebView2_3>().and_then(|v| {
                v.SetVirtualHostNameToFolderMapping(
                    &HSTRING::from(host_name(folder)),
                    &HSTRING::from(folder.as_path()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_ALLOW,
                )
            })
        };
        if let Err(e) = served {
            log::warn!("web: the page does not get {}: {e}", folder.display());
        }
    }
}

/// A folder with this file only.
fn alone(file: &Path) -> Result<PathBuf> {
    let about = std::fs::metadata(file)?;
    let changed = about.modified()?.duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis();
    let name = host_name(&file.join(format!("{}-{changed}", about.len())));
    let folder =
        dirs::data_local_dir().context("no data directory")?.join("wallkiln/chosen").join(name.split('.').next().unwrap_or("file"));
    let copy = folder.join(file.file_name().context("no name")?);
    if !copy.is_file() {
        std::fs::create_dir_all(&folder)?;
        // A second name for it where the disk allows that, else a copy.
        if std::fs::hard_link(file, &copy).is_err() {
            let part = folder.join("copy.part");
            std::fs::copy(file, &part)?;
            std::fs::rename(&part, &copy)?;
        }
    }
    Ok(folder)
}

/// Name resolution is switched off as well: a second lock on the same door.
/// Chromium's own occlusion tracking would put a page behind the desktop
/// icons to sleep; WallKiln pauses it itself when a window covers it. Without the
/// media keys Windows does not take the music of a wallpaper for a player's.
const BROWSER_ARGUMENTS: &str = "--disable-features=msSmartScreenProtection,CalculateNativeWinOcclusion,HardwareMediaKeyHandling \
    --autoplay-policy=no-user-gesture-required --host-resolver-rules=\"MAP * ~NOTFOUND\" \
    --force-webrtc-ip-handling-policy=disable_non_proxied_udp";
/// For pages the user let use the internet: names are resolved. Their own
/// content security policy still allows only secure hosts.
const ONLINE_BROWSER_ARGUMENTS: &str = "--disable-features=msSmartScreenProtection,CalculateNativeWinOcclusion,HardwareMediaKeyHandling \
    --autoplay-policy=no-user-gesture-required --force-webrtc-ip-handling-policy=disable_non_proxied_udp";

/// How long a page that has loaded may take to load its pictures and draw.
const TO_DRAW: Duration = Duration::from_secs(4);

thread_local! {
    /// Shared by all monitors, so there is only one browser process; the
    /// second one is for pages that may use the internet.
    static ENVIRONMENT: RefCell<[Option<ICoreWebView2Environment>; 2]> = const { RefCell::new([None, None]) };
    /// Browsers whose graphics process has failed, see [`spoiled`].
    static SPOILED: RefCell<Vec<OwnedHandle>> = const { RefCell::new(Vec::new()) };
}

/// Start COM on this thread, as WebView2 needs.
pub fn init_thread() {
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
    // SAFETY: called once on the host thread before any WebView2 call.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

fn environment(internet: bool) -> Result<ICoreWebView2Environment> {
    let which = internet as usize;
    if let Some(e) = ENVIRONMENT.with_borrow(|e| e[which].clone()) {
        return Ok(e);
    }
    let loader = webview2_loader().map_err(anyhow::Error::msg)?;
    let name = if internet { "wallkiln/webview-online" } else { "wallkiln/webview" };
    let store = dirs::data_local_dir().context("no data directory")?.join(name);
    let _ = std::fs::create_dir_all(&store);
    let store = HSTRING::from(store.as_path());
    let options = CoreWebView2EnvironmentOptions::default();
    let arguments = if internet { ONLINE_BROWSER_ARGUMENTS } else { BROWSER_ARGUMENTS };
    // SAFETY: the options are not shared with anybody yet.
    unsafe { options.set_additional_browser_arguments(arguments.into()) };
    let options: ICoreWebView2EnvironmentOptions = options.into();
    let (send, receive) = std::sync::mpsc::channel();
    CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
        // SAFETY: every argument lives until the call returns.
        Box::new(move |handler| unsafe {
            (loader.create_environment)(PCWSTR::null(), PCWSTR(store.as_ptr()), options.as_raw(), handler.as_raw())
                .ok()
                .map_err(webview2_com::Error::WindowsError)
        }),
        Box::new(move |error, made| {
            error?;
            let _ = send.send(made.ok_or_else(|| windows::core::Error::from(E_POINTER)));
            Ok(())
        }),
    )
    .map_err(|e| anyhow::anyhow!("WebView2 does not start ({e:?}); is its runtime installed?"))?;
    let made = receive.recv().context("no answer from WebView2")??;
    ENVIRONMENT.with_borrow_mut(|e| e[which] = Some(made.clone()));
    Ok(made)
}

/// Let go of the browsers, after one has crashed.
pub fn forget_environment() {
    ENVIRONMENT.set([None, None]);
}

/// Whether a wallpaper has brought down the graphics process of its browser.
/// Chromium starts that again, but gives no page of this browser WebGL any more:
/// those shown next would be blank, through no fault of theirs.
pub fn spoiled() -> bool {
    SPOILED.with_borrow(|s| !s.is_empty())
}

/// Have the next page start in a new browser. All views have to be gone: a
/// browser ends with its last one, and until then the same one would answer.
pub fn renew() {
    use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, PeekMessageW, TranslateMessage, MSG, PM_REMOVE};
    use windows_sys::Win32::Foundation::WAIT_TIMEOUT;
    use windows_sys::Win32::System::Threading::WaitForSingleObject;
    forget_environment();
    let until = Instant::now() + Duration::from_secs(3);
    for browser in SPOILED.take() {
        // SAFETY: a handle of our own; the usual message loop of this thread, which WebView2 needs to let go.
        unsafe {
            while WaitForSingleObject(browser.as_raw_handle(), 10) == WAIT_TIMEOUT {
                if Instant::now() > until {
                    log::warn!("web: a browser without graphics is still there");
                    break;
                }
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
    }
    log::info!("web: a new browser, as the graphics of the last one failed");
}

/// Remember the browser of this view until it has ended.
fn spoil(view: &ICoreWebView2) {
    const SYNCHRONIZE: u32 = 0x0010_0000;
    let mut id = 0;
    // SAFETY: a live view, and a new handle that is closed when it is dropped.
    unsafe {
        if view.BrowserProcessId(&mut id).is_err() {
            return;
        }
        let browser = windows_sys::Win32::System::Threading::OpenProcess(SYNCHRONIZE, 0, id);
        if !browser.is_null() {
            SPOILED.with_borrow_mut(|s| s.push(OwnedHandle::from_raw_handle(browser)));
        }
    }
}

/// A host name per folder, so that each wallpaper has a store of its own.
pub fn host_name(folder: &Path) -> String {
    // The second copy of a page (`web::prepare`) keeps the store of the first.
    let text = folder.to_string_lossy();
    let text = match folder.file_name().map(|n| n.to_string_lossy()) {
        Some(name) => {
            let first = crate::web::first_copy(&name);
            format!("{}{first}", &text[..text.len() - name.len()])
        }
        None => text.into_owned(),
    };
    // FNV-1a: the name has to stay the same from build to build, so that a
    // page finds what it saved.
    let hash = text.to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("w{hash:016x}.wallkiln.example")
}

/// `a/b c.html` as the path part of a URL.
pub fn url_path(folder: &Path, file: &Path) -> Option<String> {
    let relative = file.strip_prefix(folder).ok()?;
    let mut out = String::new();
    for (i, part) in relative.components().enumerate() {
        if i > 0 {
            out.push('/');
        }
        for &b in part.as_os_str().to_string_lossy().as_bytes() {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                out.push(b as char);
            } else {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    Some(out)
}

#[derive(Default)]
struct Events {
    loaded: Cell<bool>,
    dead: Cell<bool>,
    /// It is a site on the internet (`address.rs`): it is told of the sound and nothing else.
    remote: Cell<bool>,
    /// That site did not load.
    failed: Cell<bool>,
    /// The page has registered an audio listener.
    wants_audio: Cell<bool>,
    /// The page has registered a media listener.
    wants_media: Cell<bool>,
    /// The page has registered a listener for the load of the computer.
    wants_system: Cell<bool>,
    /// The page colours the lights.
    wants_lights: Cell<bool>,
    /// The user switched the lights off for this wallpaper.
    lights_off: Cell<bool>,
    /// The page wants the keyboard.
    wants_keys: Cell<bool>,
}

/// What a page needs to be shown.
pub struct Page {
    /// Folders the page may read, each under its own host name; the first holds the page.
    pub folders: Vec<PathBuf>,
    /// The page, inside the first folder.
    pub page: PathBuf,
    /// The wallpaper's properties, given to `applyUserProperties`.
    pub properties: String,
    /// Whether the page is a web wallpaper, which gets the mouse.
    pub mouse: bool,
    /// The user let this page use the internet.
    pub internet: bool,
}

pub struct Web {
    controller: ICoreWebView2Controller,
    view: ICoreWebView2,
    events: Rc<Events>,
    properties: String,
    /// The site it shows, and when to try it again: the network may not be up yet at login.
    address: Option<String>,
    retry: Option<Instant>,
    /// What the page is told of how the user wants it shown, and how many frames it is asked to keep to (0: 30).
    dressed: String,
    fps: u32,
    /// How far it steps back from other work (`ease.rs`).
    eased: u8,
    /// Its picture is mirrored: the mouse is told of that.
    mirrored: bool,
    /// What the user chose for the page, as `places` found it.
    places: Vec<(String, PathBuf, String)>,
    mouse_on: bool,
    /// Corner of the monitor; the cursor is measured from there.
    corner: POINT,
    size: (i32, i32),
    scale: f64,
    cursor: (i32, i32),
    down: bool,
    paused: bool,
    /// Whether this is the screen that plays the music of the page.
    leads: bool,
    /// Put to sleep and hidden, which only a page out of sight may be.
    asleep: bool,
    /// What was last asked for (paused, out of sight); a pause waits until the page has drawn.
    wanted: (bool, bool),
    /// When a page that has loaded has surely drawn. `None` while it loads.
    drawn: Option<Instant>,
    /// Some pages register their listener only after loading has finished.
    configure_again: Option<Instant>,
    freeze: Option<Instant>,
    /// When to ask again what the page listens to.
    ask_audio: Option<Instant>,
    /// Keys the page believes to be down, and whether the desktop had the keyboard last time.
    held: Vec<u8>,
    typing: bool,
    /// How often OpenRGB had been found when the page was told of the lights.
    lit: usize,
    /// The `media::Now::version` the page has; `None` for nothing yet.
    pub media_version: Option<u64>,
    /// When the load of the computer the page has was read.
    pub system_read: Option<Instant>,
}

/// The text behind an out parameter of WebView2.
fn text(get: impl FnOnce(*mut PWSTR) -> windows::core::Result<()>) -> windows::core::Result<String> {
    let mut value = PWSTR::null();
    get(&mut value)?;
    Ok(CoTaskMemPWSTR::from(value).to_string())
}

impl Web {
    pub fn new(hwnd: HWND, area: RECT, page: &Page, muted: bool) -> Result<Self> {
        let environment = environment(page.internet)?;
        let (send, receive) = std::sync::mpsc::channel();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            // SAFETY: the window outlives the view.
            Box::new(move |handler| unsafe {
                environment.CreateCoreWebView2Controller(hwnd, &handler).map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |error, made| {
                error?;
                let _ = send.send(made.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                Ok(())
            }),
        )
        .map_err(|e| anyhow::anyhow!("no web view: {e:?}"))?;
        let controller = receive.recv().context("no answer from WebView2")??;

        let first = page.folders.first().context("no folder for the page")?;
        let hosts: Vec<(String, &PathBuf)> = page.folders.iter().map(|f| (host_name(f), f)).collect();
        let origins: Vec<String> = hosts.iter().map(|(h, _)| format!("https://{h}/")).collect();
        let relative = url_path(first, &page.page).context("the page lies outside its folder")?;
        // A wallpaper that is a page from the internet names it in its copy.
        let address = page.internet.then(|| crate::address::shown_by(first)).flatten();
        let start = address.clone().unwrap_or_else(|| format!("{}{relative}", origins[0]));
        let size = (area.right - area.left, area.bottom - area.top);
        let events = Rc::new(Events::default());
        events.remote.set(address.is_some());
        // SAFETY: COM calls on live objects, all on this thread.
        unsafe {
            let view = controller.CoreWebView2()?;
            // Pages are made for Wallpaper Engine, which gives them the screen in
            // real pixels: a 1920x1080 screen at 150 % is 1920x1080 for the page too.
            let scale = controller.cast::<ICoreWebView2Controller3>().and_then(|c| {
                c.SetShouldDetectMonitorScaleChanges(false)?;
                c.SetRasterizationScale(1.0)?;
                let mut scale = 1.0;
                c.RasterizationScale(&mut scale)?;
                Ok(scale)
            });
            controller.SetBounds(RECT { left: 0, top: 0, right: size.0, bottom: size.1 })?;
            if let Ok(c) = controller.cast::<ICoreWebView2Controller2>() {
                c.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: 0, G: 0, B: 0 })?;
            }
            let settings = view.Settings()?;
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetAreDefaultScriptDialogsEnabled(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            // Only texts, for the journal and the lights: the page can ask for nothing with them.
            settings.SetIsWebMessageEnabled(true)?;
            settings.SetAreHostObjectsAllowed(false)?;
            if let Ok(s) = settings.cast::<ICoreWebView2Settings3>() {
                s.SetAreBrowserAcceleratorKeysEnabled(false)?;
            }
            view.cast::<ICoreWebView2_8>()?.SetIsMuted(muted)?;
            let mapping = view.cast::<ICoreWebView2_3>()?;
            // A site gets no folder of this computer.
            for (host, folder) in hosts.iter().filter(|_| address.is_none()) {
                mapping.SetVirtualHostNameToFolderMapping(
                    &HSTRING::from(host.as_str()),
                    &HSTRING::from(folder.as_path()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
                )?;
            }

            let mut token = 0;
            for frames in [false, true] {
                let allowed = origins.clone();
                let site = address.clone();
                let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let to = text(|p| args.Uri(p))?;
                    let inner = frames && ["about:", "data:", "blob:"].iter().any(|s| to.starts_with(s));
                    let mut redirect = windows::core::BOOL(0);
                    args.IsRedirected(&mut redirect)?;
                    let stays = match &site {
                        // Its own site, wherever that sends it on, and the frames it shows. A file never.
                        Some(site) => {
                            let web = to.starts_with("https://") || to.starts_with("http://");
                            web && (frames || redirect.as_bool() || crate::address::same_site(&to, site))
                        }
                        None => allowed.iter().any(|o| to.starts_with(o.as_str())),
                    };
                    if !inner && !stays {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                }));
                if frames {
                    view.add_FrameNavigationStarting(&handler, &mut token)?;
                } else {
                    view.add_NavigationStarting(&handler, &mut token)?;
                }
            }
            view.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(|_, args| args.map_or(Ok(()), |a| a.SetHandled(true)))),
                &mut token,
            )?;
            view.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(|_, args| {
                    args.map_or(Ok(()), |a| a.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY))
                })),
                &mut token,
            )?;
            view.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
                &DownloadStartingEventHandler::create(Box::new(|_, args| args.map_or(Ok(()), |a| a.SetCancel(true)))),
                &mut token,
            )?;
            let seen = events.clone();
            let shown_page = page.page.display().to_string();
            view.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, args| {
                    let (mut ok, mut status) = (windows::core::BOOL(1), COREWEBVIEW2_WEB_ERROR_STATUS::default());
                    if let Some(args) = args {
                        args.IsSuccess(&mut ok)?;
                        args.WebErrorStatus(&mut status)?;
                    }
                    if ok.as_bool() {
                        log::info!("web: loaded {shown_page}");
                    } else {
                        log::warn!("web: {shown_page} did not load (WebView2 error {})", status.0);
                        // Not what this program stopped itself.
                        seen.failed.set(status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED);
                    }
                    seen.loaded.set(true);
                    Ok(())
                })),
                &mut token,
            )?;
            let seen = events.clone();
            view.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |view, args| {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    if let Some(args) = args {
                        args.ProcessFailedKind(&mut kind)?;
                    }
                    log::warn!("web: a WebView2 process failed (kind {})", kind.0);
                    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_GPU_PROCESS_EXITED {
                        if let Some(view) = view {
                            spoil(&view);
                        }
                    }
                    // The browser replaces its other helpers by itself.
                    if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED
                        || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                    {
                        seen.dead.set(true);
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            let lit = events.clone();
            view.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut text = PWSTR::null();
                    if args.TryGetWebMessageAsString(&mut text).is_ok() {
                        let text = take_pwstr(text);
                        if let Some(error) = text.strip_prefix("wallkiln-error ") {
                            log::warn!("web: the page says: {error}");
                        } else if let Some(picture) = text.strip_prefix("wallkiln-led ").filter(|_| !lit.remote.get()) {
                            if LIGHTS_ON.load(Ordering::Relaxed) && !lit.lights_off.get() && picture.len() < 128 * 128 * 6 + 16 {
                                if let Some(lights) = &*LIGHTS.lock().unwrap_or_else(|e| e.into_inner()) {
                                    let _ = lights.send(picture.to_owned());
                                }
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            // The language of WallKiln, a code from its own list.
            let shim = HSTRING::from(format!(
                "window.wallkilnLanguage = '{}';\n{SHIM}\n{FILES_SHIM}\n{}\n{}\n{}",
                crate::i18n::current(),
                levels(),
                easing(),
                crate::showing::PAGE_COLOURS
            ));
            let added = view.clone();
            AddScriptToExecuteOnDocumentCreatedCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| {
                    added.AddScriptToExecuteOnDocumentCreated(&shim, &handler).map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(|error, _| error),
            )
            .map_err(|e| anyhow::anyhow!("preparing the page: {e:?}"))?;
            let places = places(&page.properties);
            serve(&view, &places);
            view.Navigate(&HSTRING::from(start))?;
            controller.SetIsVisible(true)?;

            Ok(Self {
                controller,
                view,
                events,
                properties: page.properties.clone(),
                address,
                retry: None,
                dressed: String::new(),
                fps: 0,
                eased: 0,
                mirrored: false,
                places,
                mouse_on: page.mouse,
                corner: POINT { x: area.left, y: area.top },
                size,
                scale: scale.unwrap_or(1.0).max(0.1),
                cursor: (-1, -1),
                down: false,
                paused: false,
                leads: true,
                asleep: false,
                wanted: (false, false),
                drawn: None,
                configure_again: None,
                freeze: None,
                ask_audio: None,
                held: Vec::new(),
                typing: false,
                lit: 0,
                media_version: None,
                system_read: None,
            })
        }
    }

    fn run(&self, script: &str) {
        // SAFETY: COM call on a live view.
        if let Err(e) = unsafe { self.view.ExecuteScript(&HSTRING::from(script), None) } {
            log::debug!("script: {e}");
        }
    }

    /// Fill a window that got another size.
    pub fn resize(&mut self, width: i32, height: i32) {
        self.size = (width, height);
        // SAFETY: COM call on a live controller.
        let _ = unsafe { self.controller.SetBounds(RECT { left: 0, top: 0, right: width, bottom: height }) };
    }

    /// Its volume, colours and mirror (`showing::Showing::page_script`) and its frame limit.
    pub fn dress(&mut self, script: String, fps: u32, mirrored: bool) {
        self.dressed = script;
        self.fps = fps;
        self.mirrored = mirrored;
        self.configure();
    }

    /// Step back from other work.
    pub fn ease(&mut self, level: u8) {
        if self.eased != level {
            self.eased = level;
            self.limit();
        }
    }

    fn limit(&self) {
        let usual = if self.fps == 0 { 60 } else { self.fps };
        self.run(&format!("if (window.wallkilnEase) window.wallkilnEase({});", crate::ease::frames(self.eased, usual)));
    }

    fn configure(&self) {
        self.run(&self.dressed);
        self.limit();
        // JSON is also a JavaScript value.
        let user = serde_json::from_str::<serde_json::Value>(&self.properties).ok().filter(|v| v.is_object());
        let mut user = user.unwrap_or_else(|| serde_json::json!({}));
        // The files of chosen folders go to the shim, not to the page.
        let mut folders = serde_json::Map::new();
        for (name, property) in user.as_object_mut().into_iter().flatten().filter(|(_, p)| p["type"] == "directory") {
            let files = property.as_object_mut().and_then(|p| p.remove("wallkilnFiles")).unwrap_or_else(|| serde_json::json!([]));
            folders.insert(name.clone(), serde_json::json!({"files": files, "all": property["mode"] == "fetchall"}));
        }
        let hosts: serde_json::Map<_, _> =
            self.places.iter().map(|(from, folder, rest)| (from.clone(), format!("https://{}/{rest}", host_name(folder)).into())).collect();
        self.run(&format!(
            "if (window.wallkilnPlaces) window.wallkilnPlaces({}); if (window.wallpaperPropertyListener) {{ const l = window.wallpaperPropertyListener; \
             if (l.applyGeneralProperties) l.applyGeneralProperties({{fps: {}, language: \"{}\"}}); \
             if (l.applyUserProperties) l.applyUserProperties({user}); if (l.setLeads) l.setLeads({}); }} \
             if (window.wallkilnDirectories) window.wallkilnDirectories({});",
            serde_json::Value::from(hosts),
            if self.fps == 0 { 30 } else { self.fps },
            their_language(crate::i18n::current()),
            self.leads,
            serde_json::Value::from(folders)
        ));
    }

    /// Give the page new settings; it takes them at once.
    pub fn set_properties(&mut self, properties: &str) {
        if self.properties != properties {
            self.properties = properties.to_owned();
            let places = places(properties);
            if places != self.places {
                self.places = places;
                serve(&self.view, &self.places);
                // It gets its settings again when it has loaded.
                // SAFETY: COM call on a live view.
                if unsafe { self.view.Reload() }.is_ok() {
                    return;
                }
            }
            self.configure();
        }
    }

    /// The same page may be on several screens: one of them plays its music.
    pub fn lead(&mut self, leads: bool) {
        if self.leads != leads {
            self.leads = leads;
            self.configure();
        }
    }

    /// How loud the page's own sounds are, 0 to 1: for fading out and in.
    pub fn level(&self, volume: f64) {
        self.run(&format!("if (window.wallkilnLevel) window.wallkilnLevel({volume:.3});"));
    }

    pub fn mute(&self, muted: bool) {
        // SAFETY: COM call on a live view.
        unsafe {
            if let Ok(v) = self.view.cast::<ICoreWebView2_8>() {
                let _ = v.SetIsMuted(muted);
            }
        }
    }

    /// A page that is put to sleep before its first picture shows a white
    /// window when it is seen again: it happened to wallpapers applied from a
    /// window that covers the desktop. So a new page first gets the time to draw.
    ///
    /// Sleep hides the page and leaves a black window, so only a page `out_of_sight`
    /// is put to sleep. One that is paused in view (on battery, by the user)
    /// keeps its last picture.
    /// Whether the page is shown as the screensaver, for `wallpaperGetUtilities`.
    pub fn screensaver(&self, on: bool) {
        self.run(&format!("window.wallkilnSaver = {on};"));
    }

    pub fn pause(&mut self, paused: bool, out_of_sight: bool) {
        self.wanted = (paused, out_of_sight);
        if paused && self.drawn.is_none_or(|t| Instant::now() < t) {
            return;
        }
        let asleep = paused && out_of_sight;
        if self.asleep != asleep {
            self.asleep = asleep;
            self.sleep(asleep);
        }
        if self.paused != paused {
            self.paused = paused;
            self.run(&format!(
                "window.wallkilnPaused = {paused}; if (window.wallkilnPause) window.wallkilnPause({paused}); \
                 if (window.wallpaperPropertyListener && window.wallpaperPropertyListener.setPaused) \
                 window.wallpaperPropertyListener.setPaused({paused}); \
                 if (window.wallkilnHold) window.wallkilnHold({paused});"
            ));
        }
    }

    fn sleep(&mut self, asleep: bool) {
        if asleep {
            // A frozen page runs no scripts and draws nothing, but first it
            // gets the time to notice.
            self.freeze = Some(Instant::now() + Duration::from_millis(500));
        } else {
            self.freeze = None;
            // SAFETY: COM calls on a live view.
            unsafe {
                let _ = self.controller.SetIsVisible(true);
                if let Ok(v) = self.view.cast::<ICoreWebView2_3>() {
                    let _ = v.Resume();
                }
            }
        }
    }

    /// Follow the cursor and the timers. `false` when the page has crashed.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.events.dead.get() {
            return false;
        }
        if self.events.loaded.replace(false) {
            self.configure();
            self.configure_again = Some(now + Duration::from_millis(700));
            self.events.wants_audio.set(false);
            self.events.wants_media.set(false);
            self.events.wants_lights.set(false);
            self.events.wants_keys.set(false);
            self.lit = 0;
            self.media_version = None;
            self.events.wants_system.set(false);
            self.system_read = None;
            self.ask_audio = Some(now + Duration::from_millis(300));
            self.drawn = Some(now + TO_DRAW);
            self.paused = false;
        }
        if let Some(address) = &self.address {
            if self.events.failed.replace(false) {
                self.retry = Some(now + Duration::from_secs(30));
            }
            if self.retry.is_some_and(|t| now >= t) {
                self.retry = None;
                // SAFETY: COM call on a live view.
                let _ = unsafe { self.view.Navigate(&HSTRING::from(address.as_str())) };
            }
        }
        if self.wanted.0 && !self.paused {
            self.pause(true, self.wanted.1);
        }
        if self.configure_again.is_some_and(|t| now >= t) {
            self.configure_again = None;
            self.configure();
        }
        if self.freeze.is_some_and(|t| now >= t) {
            self.freeze = None;
            // SAFETY: COM calls on a live view.
            unsafe {
                let _ = self.controller.SetIsVisible(false);
                if let Ok(v) = self.view.cast::<ICoreWebView2_3>() {
                    let _ = v.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
                }
            }
        }
        // A page may register its listener late, after a click or a timer.
        let asked_all = self.events.wants_audio.get()
            && self.events.wants_media.get()
            && self.events.wants_lights.get()
            && self.events.wants_keys.get()
            && self.events.wants_system.get();
        if !self.paused && !asked_all && self.ask_audio.is_some_and(|t| now >= t) {
            self.ask_audio = Some(now + Duration::from_secs(2));
            let seen = self.events.clone();
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |error, result| {
                if error.is_ok() {
                    let mut flags: u8 = result.trim().parse().unwrap_or(0);
                    // No keys, news or lights for a site.
                    if seen.remote.get() {
                        flags &= 1;
                    }
                    seen.wants_audio.set(seen.wants_audio.get() || flags & 1 != 0);
                    seen.wants_media.set(seen.wants_media.get() || flags & 2 != 0);
                    seen.wants_lights.set(seen.wants_lights.get() || flags & 4 != 0);
                    seen.wants_keys.set(seen.wants_keys.get() || flags & 8 != 0);
                    seen.wants_system.set(seen.wants_system.get() || flags & 16 != 0);
                }
                Ok(())
            }));
            let script = "(window.wallkilnWantsAudio ? 1 : 0) + (window.wallkilnWantsMedia ? 2 : 0) \
                          + (window.wallpaperPluginListener ? 4 : 0) \
                          + (window.wallkilnWantsKeys === true ? 8 : 0) \
                          + (window.wallkilnWantsSystem ? 16 : 0)";
            // SAFETY: COM call on a live view.
            let _ = unsafe { self.view.ExecuteScript(&HSTRING::from(script), &handler) };
        }
        if self.events.wants_lights.get() && LIGHTS_ON.load(Ordering::Relaxed) {
            find_lights();
            let found = LIGHTS_FOUND.load(Ordering::Relaxed);
            if found != self.lit {
                self.lit = found;
                self.run("if (window.wallkilnLed) window.wallkilnLed()");
            }
        }
        if self.events.wants_keys.get() {
            self.keys();
        }
        if !self.paused && self.mouse_on {
            self.mouse();
        }
        true
    }

    /// Whether the page colours the lights itself.
    pub fn drives_lights(&self) -> bool {
        self.events.wants_lights.get()
    }

    /// Keep the pictures of this page from the lights.
    pub fn leave_lights(&self, leave: bool) {
        self.events.lights_off.set(leave);
    }

    /// Whether the page listens to the sound and is playing.
    pub fn wants_audio(&self) -> bool {
        !self.paused && self.events.wants_audio.get()
    }

    /// Hand the page the 128 levels its audio listeners get, as a JS array.
    pub fn feed_audio(&self, levels: &str) {
        self.run(&format!("if (window.wallkilnAudio) window.wallkilnAudio({levels})"));
    }

    /// Whether the page listens to what the media controls show, and is playing.
    pub fn wants_media(&self) -> bool {
        !self.paused && self.events.wants_media.get()
    }

    /// Tell the page's media listeners: `update` is a JSON object, one entry per kind.
    pub fn feed_media(&self, update: &serde_json::Value) {
        // JSON is also a JavaScript value; `</` cannot matter in a script call.
        self.run(&format!("if (window.wallkilnMedia) window.wallkilnMedia({update})"));
    }

    /// Whether the page listens to how busy the computer is, and is playing.
    pub fn wants_system(&self) -> bool {
        !self.paused && self.events.wants_system.get()
    }

    /// Tell the page's listeners how busy the computer is (`load::numbers`).
    pub fn feed_system(&self, value: &serde_json::Value) {
        self.run(&format!("if (window.wallkilnSystem) window.wallkilnSystem({value})"));
    }

    /// The desktop icons lie above the page and take the mouse, so the page is
    /// told where the cursor is and what the left button does instead.
    /// Hand the keys to the page while the desktop itself has the keyboard. The desktop gets them as well.
    fn keys(&mut self) {
        let on = !self.paused && self.mouse_on && desktop_has_keys();
        let fresh = on && !self.typing;
        self.typing = on;
        for (vk, code) in KEYS.iter().flat_map(|(from, names)| (*from..).zip(names.split(' '))).filter(|(_, code)| *code != "-") {
            // What was tapped since the last look counts, but not what was typed elsewhere before.
            // SAFETY: a plain query.
            let state = if on { unsafe { GetAsyncKeyState(vk as i32) } } else { 0 };
            let (down, tapped) = (state < 0, state & 1 != 0 && !fresh);
            let was = self.held.contains(&vk);
            let letter = match code.strip_prefix("Key").or_else(|| code.strip_prefix("Digit")) {
                Some(letter) => letter.to_lowercase(),
                None if code == "Space" => " ".into(),
                None => code.trim_end_matches("Left").into(),
            };
            let letter = if code == "ArrowLeft" { code } else { &letter };
            let tell = |down: bool| self.run(&format!("if (window.wallkilnKey) window.wallkilnKey({down}, '{code}', '{letter}')"));
            if !was && (down || tapped) {
                tell(true);
            }
            if !down && (was || tapped) {
                tell(false);
            }
            self.held.retain(|k| *k != vk);
            if down {
                self.held.push(vk);
            }
        }
    }

    fn mouse(&mut self) {
        let mut at = POINT::default();
        // SAFETY: plain queries.
        let pressed = unsafe {
            if GetCursorPos(&mut at).is_err() {
                return;
            }
            GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0
        };
        let (x, y) = (at.x - self.corner.x, at.y - self.corner.y);
        let here = x >= 0 && y >= 0 && x < self.size.0 && y < self.size.1 && over_desktop(at);
        // A button let go elsewhere still has to be let go.
        if !here && (!self.down || pressed) {
            return;
        }
        let (px, py) = (x as f64 / self.scale, y as f64 / self.scale);
        let send = |kind: &str, down: bool| {
            self.run(&format!("if (window.wallkilnMouse) window.wallkilnMouse('{kind}', {px}, {py}, {down})"));
        };
        if here && (x, y) != self.cursor {
            send("move", self.down);
        }
        if pressed != self.down {
            send(if pressed { "down" } else { "up" }, pressed);
        }
        self.cursor = (x, y);
        self.down = pressed;
    }
}

impl Drop for Web {
    fn drop(&mut self) {
        // SAFETY: the view is not used after this.
        let _ = unsafe { self.controller.Close() };
    }
}

/// The first virtual key of a row, and what `KeyboardEvent.code` calls them.
const KEYS: [(u8, &str); 6] = [
    (0x08, "Backspace"),
    (0x0D, "Enter"),
    (0x10, "ShiftLeft"),
    (0x20, "Space"),
    (0x25, "ArrowLeft ArrowUp ArrowRight ArrowDown"),
    (0x30, "Digit0 Digit1 Digit2 Digit3 Digit4 Digit5 Digit6 Digit7 Digit8 Digit9 - - - - - - - KeyA KeyB KeyC KeyD KeyE KeyF KeyG KeyH KeyI KeyJ KeyK KeyL KeyM KeyN KeyO KeyP KeyQ KeyR KeyS KeyT KeyU KeyV KeyW KeyX KeyY KeyZ"),
];

/// Whether what is typed goes to the desktop itself: not to a window, not to the new name of an icon, and
/// not together with Ctrl, Alt or the Windows key.
fn desktop_has_keys() -> bool {
    // SAFETY: plain window queries.
    unsafe {
        let class = |window| {
            let mut class = [0u16; 64];
            let n = GetClassNameW(window, &mut class);
            String::from_utf16_lossy(&class[..n.max(0) as usize])
        };
        let front = GetForegroundWindow();
        if !matches!(class(front).as_str(), "Progman" | "WorkerW") {
            return false;
        }
        let mut about = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(GetWindowThreadProcessId(front, None), &mut about).is_err() || class(about.hwndFocus) == "Edit" {
            return false;
        }
        [0x11, 0x12, 0x5B, 0x5C].iter().all(|vk| GetAsyncKeyState(*vk) >= 0)
    }
}

/// Whether the cursor is over the desktop itself, not over a window.
fn over_desktop(at: POINT) -> bool {
    // SAFETY: plain window queries.
    unsafe {
        let top = GetAncestor(WindowFromPoint(at), GA_ROOT);
        let mut class = [0u16; 64];
        let n = GetClassNameW(top, &mut class);
        matches!(String::from_utf16_lossy(&class[..n.max(0) as usize]).as_str(), "Progman" | "WorkerW")
    }
}

/// WebView2's loader, carried inside wallkiln.exe (see build.rs).
const WEBVIEW2_LOADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/WebView2Loader.dll"));

type CreateEnvironment = unsafe extern "system" fn(PCWSTR, PCWSTR, *mut std::ffi::c_void, *mut std::ffi::c_void) -> windows::core::HRESULT;
type BrowserVersion = unsafe extern "system" fn(PCWSTR, *mut PWSTR) -> windows::core::HRESULT;

/// The two functions of WebView2Loader.dll in use. They are looked up by name:
/// calling those of webview2-com makes some linkers import the DLL, and then
/// Windows does not start wallkiln.exe at all without the DLL beside it.
#[derive(Clone, Copy)]
struct Loader {
    create_environment: CreateEnvironment,
    browser_version: BrowserVersion,
}

fn webview2_loader() -> std::result::Result<Loader, String> {
    static LOADED: std::sync::OnceLock<std::result::Result<Loader, String>> = std::sync::OnceLock::new();
    LOADED
        .get_or_init(|| {
            // The installer puts it beside wallkiln.exe; a lone exe, or one with a broken copy, unpacks its own.
            let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("WebView2Loader.dll"))).filter(|p| p.is_file());
            if let Some(dll) = beside {
                match open_loader(&dll) {
                    Ok(loader) => return Ok(loader),
                    Err(e) => log::warn!("{e}"),
                }
            }
            open_loader(&unpack_loader(&dirs::data_local_dir().ok_or("no data directory")?.join("wallkiln").join("bin"))?)
        })
        .clone()
}

/// Write the loader carried in wallkiln.exe under `bin`, once.
fn unpack_loader(bin: &Path) -> std::result::Result<PathBuf, String> {
    let dir = bin.join(format!("webview2-{}", WEBVIEW2_LOADER.len()));
    let dll = dir.join("WebView2Loader.dll");
    if !dll.is_file() {
        let part = dir.join(format!("WebView2Loader.{}.part", std::process::id()));
        std::fs::create_dir_all(&dir)
            .and_then(|_| std::fs::write(&part, WEBVIEW2_LOADER))
            .and_then(|_| std::fs::rename(&part, &dll))
            .map_err(|e| format!("cannot unpack WebView2Loader.dll: {e}"))?;
    }
    Ok(dll)
}

fn open_loader(dll: &Path) -> std::result::Result<Loader, String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    let name = HSTRING::from(dll);
    // SAFETY: a plain library load; the module stays for the process. The types
    // are those of the two functions in WebView2.h.
    unsafe {
        let module = LoadLibraryW(name.as_ptr());
        if module.is_null() {
            return Err(format!("cannot load {}: {}", dll.display(), std::io::Error::last_os_error()));
        }
        let create = GetProcAddress(module, c"CreateCoreWebView2EnvironmentWithOptions".as_ptr().cast());
        let version = GetProcAddress(module, c"GetAvailableCoreWebView2BrowserVersionString".as_ptr().cast());
        let (Some(create), Some(version)) = (create, version) else {
            return Err(format!("{} is not the loader of WebView2", dll.display()));
        };
        Ok(Loader {
            create_environment: std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateEnvironment>(create),
            browser_version: std::mem::transmute::<unsafe extern "system" fn() -> isize, BrowserVersion>(version),
        })
    }
}

/// Whether the WebView2 runtime is there.
pub fn available() -> bool {
    let loader = match webview2_loader() {
        Ok(loader) => loader,
        Err(e) => {
            log::warn!("{e}");
            return false;
        }
    };
    let mut version = PWSTR::null();
    // SAFETY: the out pointer is valid for the call.
    let found = unsafe { (loader.browser_version)(PCWSTR::null(), &mut version) };
    found.is_ok() && !CoTaskMemPWSTR::from(version).to_string().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The names of the DLLs without which Windows does not start this program.
    fn imported() -> Vec<String> {
        // SAFETY: the headers of the running program, which Windows has checked, are only read.
        unsafe {
            let base = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null()) as *const u8;
            let number = |at: usize| base.add(at).cast::<u32>().read_unaligned() as usize;
            let header = number(0x3C);
            // The second data directory of a 64-bit program: entries of 20 bytes, the last one empty.
            let mut entry = number(header + 24 + 112 + 8);
            let mut names = Vec::new();
            while number(entry + 12) != 0 {
                names.push(std::ffi::CStr::from_ptr(base.add(number(entry + 12)).cast()).to_string_lossy().to_lowercase());
                entry += 20;
            }
            names
        }
    }

    #[test]
    fn the_program_starts_without_the_webview2_loader() {
        let names = imported();
        assert!(names.contains(&"kernel32.dll".to_owned()), "{names:?}");
        assert!(!names.contains(&"webview2loader.dll".to_owned()), "{names:?}");
    }

    #[test]
    fn the_loader_inside_the_program_works() {
        let bin = std::env::temp_dir().join(format!("wallkiln-loader-{}", std::process::id()));
        let dll = unpack_loader(&bin).unwrap();
        assert_eq!(std::fs::read(&dll).unwrap(), WEBVIEW2_LOADER);
        assert!(open_loader(&dll).is_ok());
        // Loaded, it cannot be removed; what is left is in the folder for temporary files.
        let _ = std::fs::remove_dir_all(&bin);
    }

    #[test]
    fn url_paths_are_escaped() {
        let f = Path::new(r"C:\a");
        assert_eq!(url_path(f, Path::new(r"C:\a\b c\é.html")).unwrap(), "b%20c/%C3%A9.html");
        assert!(url_path(f, Path::new(r"C:\b\x.html")).is_none());
    }

    #[test]
    fn host_names_are_stable_and_valid() {
        let a = host_name(Path::new(r"C:\Users\x\web\One"));
        assert_eq!(a, host_name(Path::new(r"c:\users\x\web\one")));
        assert_eq!(a, host_name(Path::new(r"C:\Users\x\web\One~2")));
        assert_eq!(a, host_name(Path::new(r"C:\Users\x\web\One~5")));
        assert_ne!(a, host_name(Path::new(r"C:\Users\x\web\One~x")));
        assert!(a.ends_with(".wallkiln.example") && a.len() == "w".len() + 16 + ".wallkiln.example".len());
    }

    /// In the real WebView2, which Windows 11 and the machines of GitHub have.
    #[test]
    fn a_page_gets_the_files_the_user_chose() {
        use windows::core::w;
        use windows::Win32::UI::WindowsAndMessaging::*;
        if !available() {
            eprintln!("no WebView2 here");
            return;
        }
        init_thread();
        let root = std::env::temp_dir().join(format!("wallkiln files {}", std::process::id()));
        let (page, chosen, single) = (root.join("page"), root.join("my pictures"), root.join("single"));
        for folder in [&page, &chosen, &single] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let dot = image::RgbaImage::from_pixel(3, 2, image::Rgba([255, 0, 0, 255]));
        dot.save(chosen.join("a #1.png")).unwrap();
        dot.save(single.join("own.png")).unwrap();
        let html = r#"<!doctype html><script>
            const seen = {};
            const show = function (name, path) {
                const i = new Image();
                i.onload = function () {
                    const c = document.createElement('canvas'), g = c.getContext('2d');
                    g.drawImage(i, 0, 0);
                    seen[name] = i.naturalWidth + 'x' + i.naturalHeight + ' ' + g.getImageData(0, 0, 1, 1).data[0];
                    document.title = JSON.stringify(seen);
                };
                i.onerror = function () { seen[name] = 'error ' + i.src; document.title = JSON.stringify(seen); };
                i.src = 'file:///' + path;
            };
            window.wallpaperPropertyListener = { applyUserProperties: function (p) {
                show('single', p.one.value);
                setTimeout(function () { window.wallpaperRequestRandomFileForProperty('many', show); }, 300);
            } };
            </script>"#;
        std::fs::write(page.join("index.html"), html).unwrap();
        std::fs::write(
            page.join("project.json"),
            serde_json::json!({"type": "web", "file": "index.html", "general": {"properties": {
                "one": {"type": "file", "value": single.join("own.png")}, "many": {"type": "directory", "value": chosen}}}})
            .to_string(),
        )
        .unwrap();
        let properties = crate::web::properties(&page).unwrap();
        // SAFETY: a plain window of this thread, never shown.
        let window =
            unsafe { CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), w!(""), WS_POPUP, 0, 0, 200, 100, None, None, None, None) }.unwrap();
        let shown = Page { folders: vec![page.clone()], page: page.join("index.html"), properties, mouse: false, internet: false };
        let mut web = Web::new(window, RECT { left: 0, top: 0, right: 200, bottom: 100 }, &shown, true).unwrap();
        let other = root.join("other pictures");
        std::fs::create_dir_all(&other).unwrap();
        dot.save(other.join("b.png")).unwrap();
        // First as it was applied, then after the user chose another folder.
        for turn in 0..2 {
            if turn == 1 {
                let mut all: serde_json::Value = serde_json::from_str(&shown.properties).unwrap();
                all["many"]["value"] = other.to_string_lossy().into();
                all["many"]["wallkilnFiles"] = serde_json::json!([other.join("b.png").to_string_lossy().replace('\\', "/")]);
                // SAFETY: COM call on a live view.
                unsafe { web.view.ExecuteScript(w!("document.title = ''"), None) }.unwrap();
                web.set_properties(&all.to_string());
            }
            let begun = Instant::now();
            let mut title = String::new();
            while begun.elapsed() < Duration::from_secs(40)
                && (begun.elapsed() < Duration::from_secs(2) || !(title.contains("many") && title.contains("single")))
            {
                // SAFETY: the usual message loop of this thread.
                unsafe {
                    let mut message = MSG::default();
                    while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                        DispatchMessageW(&message);
                    }
                    title = text(|p| web.view.DocumentTitle(p)).unwrap_or_default();
                }
                assert!(web.tick(Instant::now()));
                std::thread::sleep(Duration::from_millis(20));
            }
            let seen: serde_json::Value = serde_json::from_str(&title).unwrap_or_default();
            assert_eq!(seen, serde_json::json!({"single": "3x2 255", "many": "3x2 255"}), "{title}");
        }
        drop(web);
        let _ = std::fs::remove_dir_all(&root);
    }
}
