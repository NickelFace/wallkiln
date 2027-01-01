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
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_POINTER, HWND, POINT, RECT};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetClassNameW, GetCursorPos, WindowFromPoint, GA_ROOT};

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
    // How busy the computer is, every two seconds: WallKiln's own, no other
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
    window.wallpaperRequestRandomFileForProperty = function () {};
    window.wallpaperGetUtilities = function () {
        return { isScreensaver: function () { return false; }, isWallpaper: function () { return true; } };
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
            const ends = chain(t);
            const target = chain(pressed).find(function (e) { return ends.includes(e); });
            if (target) send(target, 'click', true, 0);
            pressed = null;
        }
    };
})();"#;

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
    load_webview2_loader().map_err(anyhow::Error::msg)?;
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
            CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &store, &options, &handler).map_err(webview2_com::Error::WindowsError)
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
    /// The page has registered an audio listener.
    wants_audio: Cell<bool>,
    /// The page has registered a media listener.
    wants_media: Cell<bool>,
    /// The page has registered a listener for the load of the computer.
    wants_system: Cell<bool>,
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
        let start = format!("{}{relative}", origins[0]);
        let size = (area.right - area.left, area.bottom - area.top);
        let events = Rc::new(Events::default());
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
            settings.SetIsWebMessageEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            if let Ok(s) = settings.cast::<ICoreWebView2Settings3>() {
                s.SetAreBrowserAcceleratorKeysEnabled(false)?;
            }
            view.cast::<ICoreWebView2_8>()?.SetIsMuted(muted)?;
            let mapping = view.cast::<ICoreWebView2_3>()?;
            for (host, folder) in &hosts {
                mapping.SetVirtualHostNameToFolderMapping(
                    &HSTRING::from(host.as_str()),
                    &HSTRING::from(folder.as_path()),
                    COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY_CORS,
                )?;
            }

            let mut token = 0;
            for frames in [false, true] {
                let allowed = origins.clone();
                let handler = NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let to = text(|p| args.Uri(p))?;
                    let inner = frames && ["about:", "data:", "blob:"].iter().any(|s| to.starts_with(s));
                    if !inner && !allowed.iter().any(|o| to.starts_with(o.as_str())) {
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
                    }
                    seen.loaded.set(true);
                    Ok(())
                })),
                &mut token,
            )?;
            let seen = events.clone();
            view.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                    let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND::default();
                    if let Some(args) = args {
                        args.ProcessFailedKind(&mut kind)?;
                    }
                    log::warn!("web: a WebView2 process failed (kind {})", kind.0);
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
            view.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    let Some(args) = args else { return Ok(()) };
                    let mut text = PWSTR::null();
                    if args.TryGetWebMessageAsString(&mut text).is_ok() {
                        let text = take_pwstr(text);
                        if let Some(error) = text.strip_prefix("wallkiln-error ") {
                            log::warn!("web: the page says: {error}");
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            // The language of WallKiln, a code from its own list.
            let shim = HSTRING::from(format!("window.wallkilnLanguage = '{}';\n{SHIM}", crate::i18n::current()));
            let added = view.clone();
            AddScriptToExecuteOnDocumentCreatedCompletedHandler::wait_for_async_operation(
                Box::new(move |handler| {
                    added.AddScriptToExecuteOnDocumentCreated(&shim, &handler).map_err(webview2_com::Error::WindowsError)
                }),
                Box::new(|error, _| error),
            )
            .map_err(|e| anyhow::anyhow!("preparing the page: {e:?}"))?;
            view.Navigate(&HSTRING::from(start))?;
            controller.SetIsVisible(true)?;

            Ok(Self {
                controller,
                view,
                events,
                properties: page.properties.clone(),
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

    fn configure(&self) {
        // JSON is also a JavaScript value.
        let user = serde_json::from_str::<serde_json::Value>(&self.properties).ok().filter(|v| v.is_object());
        let user = user.map_or_else(|| "{}".into(), |v| v.to_string());
        self.run(&format!(
            "if (window.wallpaperPropertyListener) {{ const l = window.wallpaperPropertyListener; \
             if (l.applyGeneralProperties) l.applyGeneralProperties({{fps: 30}}); \
             if (l.applyUserProperties) l.applyUserProperties({user}); if (l.setLeads) l.setLeads({}); }}",
            self.leads
        ));
    }

    /// Give the page new settings; it takes them at once.
    pub fn set_properties(&mut self, properties: &str) {
        if self.properties != properties {
            self.properties = properties.to_owned();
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
            self.media_version = None;
            self.events.wants_system.set(false);
            self.system_read = None;
            self.ask_audio = Some(now + Duration::from_millis(300));
            self.drawn = Some(now + TO_DRAW);
            self.paused = false;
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
        let asked_all = self.events.wants_audio.get() && self.events.wants_media.get() && self.events.wants_system.get();
        if !self.paused && !asked_all && self.ask_audio.is_some_and(|t| now >= t) {
            self.ask_audio = Some(now + Duration::from_secs(2));
            let seen = self.events.clone();
            let handler = ExecuteScriptCompletedHandler::create(Box::new(move |error, result| {
                if error.is_ok() {
                    let flags: u8 = result.trim().parse().unwrap_or(0);
                    seen.wants_audio.set(seen.wants_audio.get() || flags & 1 != 0);
                    seen.wants_media.set(seen.wants_media.get() || flags & 2 != 0);
                    seen.wants_system.set(seen.wants_system.get() || flags & 4 != 0);
                }
                Ok(())
            }));
            let script = "(window.wallkilnWantsAudio ? 1 : 0) + (window.wallkilnWantsMedia ? 2 : 0) + (window.wallkilnWantsSystem ? 4 : 0)";
            // SAFETY: COM call on a live view.
            let _ = unsafe { self.view.ExecuteScript(&HSTRING::from(script), &handler) };
        }
        if !self.paused && self.mouse_on {
            self.mouse();
        }
        true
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

/// Load WebView2Loader.dll before its first use: the import of it is
/// delay-loaded and then finds this copy already in the process.
fn load_webview2_loader() -> std::result::Result<(), String> {
    static LOADED: std::sync::OnceLock<std::result::Result<(), String>> = std::sync::OnceLock::new();
    LOADED
        .get_or_init(|| {
            // The installer puts it beside wallkiln.exe; a lone exe unpacks its own.
            let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("WebView2Loader.dll"))).filter(|p| p.is_file());
            let dll = match beside {
                Some(dll) => dll,
                None => {
                    let data = dirs::data_local_dir().ok_or("no data directory")?;
                    let dir = data.join("wallkiln").join("bin").join(format!("webview2-{}", WEBVIEW2_LOADER.len()));
                    let dll = dir.join("WebView2Loader.dll");
                    if !dll.is_file() {
                        let part = dir.join(format!("WebView2Loader.{}.part", std::process::id()));
                        std::fs::create_dir_all(&dir)
                            .and_then(|_| std::fs::write(&part, WEBVIEW2_LOADER))
                            .and_then(|_| std::fs::rename(&part, &dll))
                            .map_err(|e| format!("cannot unpack WebView2Loader.dll: {e}"))?;
                    }
                    dll
                }
            };
            let name: Vec<u16> = dll.to_string_lossy().encode_utf16().chain([0]).collect();
            // SAFETY: a plain library load; the module stays for the process.
            let module = unsafe { windows_sys::Win32::System::LibraryLoader::LoadLibraryW(name.as_ptr()) };
            if module.is_null() {
                return Err(format!("cannot load {}", dll.display()));
            }
            Ok(())
        })
        .clone()
}

/// Whether the WebView2 runtime is there.
pub fn available() -> bool {
    if let Err(e) = load_webview2_loader() {
        log::warn!("{e}");
        return false;
    }
    let mut version = PWSTR::null();
    // SAFETY: the out pointer is valid for the call.
    let found = unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut version) };
    found.is_ok() && !CoTaskMemPWSTR::from(version).to_string().is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
