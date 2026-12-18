// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! win.rs — WallKiln on Windows: wallpapers, tray icon, autostart.
//!
//! # How a wallpaper gets behind the desktop icons
//! Explorer draws the desktop in a window of class `Progman`. Sent the
//! undocumented message 0x052C, it puts a `WorkerW` window between the icons
//! (`SHELLDLL_DefView`) and the picture. A window made a child of that
//! `WorkerW` is seen behind the icons. Before Windows 11 24H2 the `WorkerW`
//! is a top-level window right after the one holding the icons; since 24H2 it
//! is a child of `Progman`.
//!
//! # Who does what
//! `wallkiln run` (or the window) only writes which file each monitor shows to
//! `shown.json`. The tray process (`wallkiln tray`) reads that file, keeps one
//! window per monitor and plays the file in it with mpv (`--wid`). It also
//! pauses mpv while a maximised or full-screen window covers the monitor,
//! through mpv's JSON IPC pipe. mpv runs in a job object, so it ends with the
//! tray process.
//!
//! # Web wallpapers
//! A page (`.html` in `shown.json`) is shown by a WebView2 made a child of the
//! monitor's window instead of mpv. `win_web.js` runs in it first and gives
//! the page Wallpaper Engine's calls; the tray process feeds it the sound
//! spectrum (WASAPI loopback, `audio.rs`) 30 times a second and its settings
//! from `<page>.wallkiln.json`, which `apply_web` writes beside the page.

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant, SystemTime};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::JobObjects::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

// ── Console ───────────────────────────────────────────────────────────────────

/// The program is built as a window program; started from a console, it
/// writes its messages there.
pub fn attach_console() {
    use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
    // SAFETY: no arguments to get wrong; fails harmlessly without a console.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

// ── One process of a kind ─────────────────────────────────────────────────────

fn run_dir() -> PathBuf {
    let dir = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("wallkiln");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn port_file(name: &str) -> PathBuf {
    run_dir().join(format!("{name}.port"))
}

/// A connection to the process that owns `name`, if it runs.
fn reach(name: &str) -> Option<std::net::TcpStream> {
    let port: u16 = std::fs::read_to_string(port_file(name)).ok()?.trim().parse().ok()?;
    std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)).ok()
}

/// Make this the only process of its kind: an older one is asked to quit.
/// Windows has no Unix sockets in every version, so a local TCP port written
/// to a file plays their part.
pub fn take_over(name: &str) {
    for _ in 0..50 {
        let Some(mut other) = reach(name) else { break };
        let _ = writeln!(other, "quit");
        std::thread::sleep(Duration::from_millis(100));
    }
    let Ok(listener) = std::net::TcpListener::bind(("127.0.0.1", 0)) else {
        log::warn!("cannot tell whether another {name} runs");
        return;
    };
    if let Ok(address) = listener.local_addr() {
        let _ = std::fs::write(port_file(name), address.port().to_string());
    }
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            for line in std::io::BufReader::new(stream).lines().map_while(Result::ok) {
                if line.trim() == "quit" {
                    log::info!("a newer process replaces this one");
                    std::process::exit(0);
                }
            }
        }
    });
}

const HOST: &str = "wallkiln-tray.sock";

/// Start the tray process unless it runs; it shows what `shown.json` says.
pub fn ensure_host() {
    if reach(HOST).is_none() {
        crate::desktop::spawn_tray();
    }
}

// ── What each monitor shows ───────────────────────────────────────────────────

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Shown {
    /// For monitors without their own file.
    all: Option<PathBuf>,
    /// By monitor number, counted from the left.
    screens: BTreeMap<u32, PathBuf>,
}

impl Shown {
    fn path() -> PathBuf {
        dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("wallkiln/shown.json")
    }

    fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn file(&self, screen: u32) -> Option<&PathBuf> {
        self.screens.get(&screen).or(self.all.as_ref())
    }
}

/// Write down the file for one monitor, or for all of them.
pub fn set_shown(screen: Option<u32>, file: &Path) -> Result<()> {
    let mut shown = Shown::load();
    match screen {
        Some(n) => {
            shown.screens.insert(n, file.to_path_buf());
        }
        None => {
            shown.all = Some(file.to_path_buf());
            shown.screens.clear();
        }
    }
    let path = Shown::path();
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    // Written whole and then renamed, so the tray never reads half a file.
    let part = path.with_extension("json.part");
    std::fs::write(&part, serde_json::to_string_pretty(&shown)?)?;
    std::fs::rename(&part, &path)?;
    Ok(())
}

/// Stop showing anything on one monitor, or on all of them; the host then
/// closes its player and Windows' own wallpaper shows again. `false` when
/// nothing was shown there.
pub fn clear_shown(screen: Option<u32>) -> Result<bool> {
    let mut shown = Shown::load();
    let had = match screen {
        Some(n) => shown.screens.remove(&n).is_some() || shown.all.is_some(),
        None => shown.all.take().is_some() | !std::mem::take(&mut shown.screens).is_empty(),
    };
    if let Some(n) = screen {
        // The file for all monitors stays for the others.
        if let Some(all) = shown.all.take() {
            let count = monitors().len() as u32;
            for i in (0..count).filter(|i| *i != n) {
                shown.screens.entry(i).or_insert_with(|| all.clone());
            }
        }
    }
    let path = Shown::path();
    let part = path.with_extension("json.part");
    std::fs::write(&part, serde_json::to_string_pretty(&shown)?)?;
    std::fs::rename(&part, &path)?;
    Ok(had)
}

/// Every file some monitor shows.
pub fn shown_files() -> Vec<PathBuf> {
    let shown = Shown::load();
    shown.all.into_iter().chain(shown.screens.into_values()).collect()
}

/// The list as text, for telling which cached videos are in use.
pub fn shown_text() -> Option<String> {
    std::fs::read_to_string(Shown::path()).ok()
}

// ── Monitors and the desktop window ───────────────────────────────────────────

/// Monitors in screen coordinates, from the left.
pub fn monitors() -> Vec<RECT> {
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, found: LPARAM) -> BOOL {
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(monitor, &mut info) != 0 {
            (*(found as *mut Vec<RECT>)).push(info.rcMonitor);
        }
        TRUE
    }
    let mut found: Vec<RECT> = Vec::new();
    // SAFETY: the callback only runs during the call and gets our vector.
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut found as *mut _ as LPARAM) };
    found.sort_by_key(|r| (r.left, r.top));
    found
}

/// The window behind the desktop icons that wallpapers go into.
fn desktop_worker() -> Option<HWND> {
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        let icons = FindWindowExW(window, std::ptr::null_mut(), wide("SHELLDLL_DefView").as_ptr(), std::ptr::null());
        if !icons.is_null() {
            *(found as *mut HWND) = FindWindowExW(std::ptr::null_mut(), window, wide("WorkerW").as_ptr(), std::ptr::null());
        }
        TRUE
    }
    // SAFETY: plain window queries; the callback writes only into `worker`.
    unsafe {
        let progman = FindWindowW(wide("Progman").as_ptr(), std::ptr::null());
        if progman.is_null() {
            return None;
        }
        let mut answer = 0;
        SendMessageTimeoutW(progman, 0x052C, 0xD, 0x1, SMTO_NORMAL, 1000, &mut answer);
        let mut worker: HWND = std::ptr::null_mut();
        EnumWindows(Some(each), &mut worker as *mut _ as LPARAM);
        if worker.is_null() {
            // Windows 11 24H2 and later.
            worker = FindWindowExW(progman, std::ptr::null_mut(), wide("WorkerW").as_ptr(), std::ptr::null());
        }
        (!worker.is_null()).then_some(worker)
    }
}

/// Which monitors have a maximised or full-screen window on them.
fn covered(monitors: &[RECT]) -> Vec<bool> {
    struct Scan<'a> {
        monitors: &'a [RECT],
        covered: Vec<bool>,
    }
    unsafe extern "system" fn each(window: HWND, scan: LPARAM) -> BOOL {
        let scan = &mut *(scan as *mut Scan);
        if IsWindowVisible(window) == 0 || IsIconic(window) != 0 {
            return TRUE;
        }
        // Windows on other virtual desktops and closed store apps are "cloaked".
        let mut cloaked = 0u32;
        DwmGetWindowAttribute(window, DWMWA_CLOAKED as u32, &mut cloaked as *mut _ as *mut _, 4);
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if cloaked != 0 || style & (WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE) != 0 {
            return TRUE;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(window, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return TRUE;
        }
        let mut r: RECT = std::mem::zeroed();
        GetWindowRect(window, &mut r);
        let zoomed = IsZoomed(window) != 0;
        for (i, m) in scan.monitors.iter().enumerate() {
            let full = r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom;
            let centre = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            let on = centre.0 >= m.left && centre.0 < m.right && centre.1 >= m.top && centre.1 < m.bottom;
            if full || (zoomed && on) {
                scan.covered[i] = true;
            }
        }
        TRUE
    }
    let mut scan = Scan { monitors, covered: vec![false; monitors.len()] };
    // SAFETY: the callback only runs during the call.
    unsafe { EnumWindows(Some(each), &mut scan as *mut _ as LPARAM) };
    scan.covered
}

fn same_rect(a: &RECT, b: &RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

// ── Wallpaper windows ─────────────────────────────────────────────────────────

const CLASS: &str = "WallKilnWallpaper";

fn register_class() {
    // SAFETY: registers a plain class; a second registration fails harmlessly.
    unsafe {
        let class = wide(CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: GetModuleHandleW(std::ptr::null()),
            hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }
}

/// mpv playing one file in one window behind the icons, or a wallpaper that
/// is a program, its window moved into ours.
struct Slot {
    window: HWND,
    /// mpv, or the program of the wallpaper; none for a page.
    mpv: Option<Child>,
    /// A web wallpaper, drawn by WebView2 in `window`.
    web: Option<wry::WebView>,
    /// When the page's settings file last changed.
    settings_stamp: Option<SystemTime>,
    /// For a program: whether its window is in ours yet.
    adopted: Option<bool>,
    file: PathBuf,
    rect: RECT,
    pipe: String,
    paused: bool,
    started: Instant,
}

impl Drop for Slot {
    fn drop(&mut self) {
        // The page goes before the window it lives in.
        self.web = None;
        if let Some(mpv) = self.mpv.as_mut() {
            let _ = mpv.kill();
            let _ = mpv.wait();
        }
        // SAFETY: our own window.
        unsafe { DestroyWindow(self.window) };
    }
}

impl Slot {
    fn new(worker: HWND, rect: RECT, file: &Path, number: usize, job: HANDLE, context: &mut wry::WebContext) -> Result<Self> {
        // SAFETY: plain window calls; the window belongs to this thread.
        let window = unsafe {
            let mut corner = POINT { x: rect.left, y: rect.top };
            ScreenToClient(worker, &mut corner);
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                wide(CLASS).as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_VISIBLE,
                corner.x,
                corner.y,
                rect.right - rect.left,
                rect.bottom - rect.top,
                worker,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        anyhow::ensure!(!window.is_null(), "cannot make a window behind the desktop icons");
        let pipe = format!(r"\\.\pipe\wallkiln-{}-{number}", std::process::id());
        let page = file.extension().is_some_and(|e| e.eq_ignore_ascii_case("html") || e.eq_ignore_ascii_case("htm"));
        if page {
            let web = match open_page(window, &rect, file, context) {
                Ok(web) => web,
                Err(e) => {
                    // SAFETY: our own window.
                    unsafe { DestroyWindow(window) };
                    return Err(e);
                }
            };
            let mut slot = Self {
                window,
                mpv: None,
                web: Some(web),
                settings_stamp: None,
                adopted: None,
                file: file.to_path_buf(),
                rect,
                pipe,
                paused: false,
                started: Instant::now(),
            };
            slot.give_settings();
            return Ok(slot);
        }
        if file.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")) {
            let mut command = std::process::Command::new(file);
            command.current_dir(file.parent().unwrap_or(Path::new(".")));
            if is_unity(file) {
                let (w, h) = ((rect.right - rect.left).to_string(), (rect.bottom - rect.top).to_string());
                command.args(["-popupwindow", "-screen-fullscreen", "0", "-screen-width", &w, "-screen-height", &h]);
            }
            let program = match command.spawn() {
                Ok(p) => p,
                Err(e) => {
                    // SAFETY: our own window.
                    unsafe { DestroyWindow(window) };
                    anyhow::bail!("cannot start {}: {e}", file.display());
                }
            };
            // SAFETY: the handle belongs to the child we just started.
            unsafe {
                use std::os::windows::io::AsRawHandle;
                AssignProcessToJobObject(job, program.as_raw_handle() as HANDLE);
            }
            return Ok(Self {
                window,
                mpv: Some(program),
                web: None,
                settings_stamp: None,
                adopted: Some(false),
                file: file.to_path_buf(),
                rect,
                pipe,
                paused: false,
                started: Instant::now(),
            });
        }
        let started = crate::desktop::tool("mpv")
            .arg(format!("--wid={}", window as isize))
            .arg(format!("--input-ipc-server={pipe}"))
            .args([
                "--loop-file=inf",
                "--image-display-duration=inf",
                "--audio=no",
                // Fill the monitor like Plasma's PreserveAspectCrop.
                "--panscan=1.0",
                "--hwdec=auto-safe",
                "--osc=no",
                "--osd-level=0",
                "--input-default-bindings=no",
                "--input-vo-keyboard=no",
                "--input-cursor=no",
                "--cursor-autohide=no",
                "--terminal=no",
                "--",
            ])
            .arg(file)
            .spawn();
        let mpv = match started {
            Ok(mpv) => mpv,
            Err(e) => {
                // SAFETY: our own window.
                unsafe { DestroyWindow(window) };
                anyhow::bail!("cannot start mpv (put mpv.exe next to wallkiln.exe or on PATH): {e}");
            }
        };
        // SAFETY: the handle belongs to the child we just started.
        unsafe {
            use std::os::windows::io::AsRawHandle;
            AssignProcessToJobObject(job, mpv.as_raw_handle() as HANDLE);
        }
        Ok(Self {
            window,
            mpv: Some(mpv),
            web: None,
            settings_stamp: None,
            adopted: None,
            file: file.to_path_buf(),
            rect,
            pipe,
            paused: false,
            started: Instant::now(),
        })
    }

    /// Move the program's window into ours once it has one, filling it.
    fn adopt(&mut self) {
        if self.adopted != Some(false) {
            return;
        }
        struct Find {
            pid: u32,
            found: HWND,
        }
        unsafe extern "system" fn each(window: HWND, data: LPARAM) -> BOOL {
            let find = &mut *(data as *mut Find);
            let mut pid = 0;
            GetWindowThreadProcessId(window, &mut pid);
            if pid == find.pid && IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null() {
                find.found = window;
                return FALSE;
            }
            TRUE
        }
        let Some(pid) = self.mpv.as_ref().map(Child::id) else { return };
        let mut find = Find { pid, found: std::ptr::null_mut() };
        // SAFETY: the callback only runs during the call; the windows are the program's.
        unsafe {
            EnumWindows(Some(each), &mut find as *mut _ as LPARAM);
            if find.found.is_null() {
                return;
            }
            let style = GetWindowLongPtrW(find.found, GWL_STYLE) as u32;
            SetWindowLongPtrW(find.found, GWL_STYLE, ((style & !(WS_POPUP | WS_CAPTION | WS_THICKFRAME)) | WS_CHILD | WS_VISIBLE) as isize);
            SetParent(find.found, self.window);
            MoveWindow(find.found, 0, 0, self.rect.right - self.rect.left, self.rect.bottom - self.rect.top, TRUE);
        }
        self.adopted = Some(true);
    }

    fn pause(&mut self, pause: bool) {
        // A program keeps running: it has no way to be told.
        if self.adopted.is_some() {
            return;
        }
        if self.paused == pause {
            return;
        }
        if let Some(web) = &self.web {
            // Hidden, the page stops drawing (and its timers slow down).
            let _ = web.evaluate_script(&format!("window.wallkilnPause && window.wallkilnPause({pause})"));
            let _ = web.set_visible(!pause);
            self.paused = pause;
            return;
        }
        let command = format!("{{\"command\":[\"set_property\",\"pause\",{pause}]}}\n");
        let sent = std::fs::OpenOptions::new().write(true).open(&self.pipe).and_then(|mut p| p.write_all(command.as_bytes()));
        if sent.is_ok() {
            self.paused = pause;
        }
    }

    /// The window was lost (Explorer restarted) or mpv ended.
    fn broken(&mut self) -> bool {
        // SAFETY: only asks whether the handle is still a window.
        let lost = unsafe { IsWindow(self.window) == 0 };
        lost || self.mpv.as_mut().is_some_and(|m| m.try_wait().ok().flatten().is_some())
    }

    /// Give the page its settings again when `apply_web` or the window wrote
    /// new ones.
    fn give_settings(&mut self) {
        let Some(web) = &self.web else { return };
        let file = settings_file(&self.file);
        let stamp = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if stamp == self.settings_stamp {
            return;
        }
        self.settings_stamp = stamp;
        let values = std::fs::read_to_string(&file).ok().filter(|t| serde_json::from_str::<serde_json::Value>(t).is_ok());
        let _ = web.evaluate_script(&format!("window.wallkilnSettings && window.wallkilnSettings({})", values.as_deref().unwrap_or("{}")));
    }

    /// Hand the page the latest sound spectrum.
    fn give_sound(&self, values: &str) {
        if let (Some(web), false) = (&self.web, self.paused) {
            let _ = web.evaluate_script(values);
        }
    }
}

/// Where the settings of a page are kept: `index.html` → `index.html.wallkiln.json`.
pub fn settings_file(page: &Path) -> PathBuf {
    let mut name = page.file_name().unwrap_or_default().to_os_string();
    name.push(".wallkiln.json");
    page.with_file_name(name)
}

/// Our window, as the web view wants a parent named.
struct Parent(HWND);

impl raw_window_handle::HasWindowHandle for Parent {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        let handle = std::num::NonZeroIsize::new(self.0 as isize).ok_or(raw_window_handle::HandleError::Unavailable)?;
        let raw = raw_window_handle::RawWindowHandle::Win32(raw_window_handle::Win32WindowHandle::new(handle));
        // SAFETY: the window outlives the web view: `Slot` drops the view first.
        Ok(unsafe { raw_window_handle::WindowHandle::borrow_raw(raw) })
    }
}

/// WebView2's loader, carried inside wallkiln.exe (see build.rs).
const WEBVIEW2_LOADER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/WebView2Loader.dll"));

/// Load WebView2Loader.dll before its first use: the import of it is
/// delay-loaded and then finds this copy already in the process.
fn load_webview2_loader() -> Result<()> {
    static LOADED: std::sync::OnceLock<Result<(), String>> = std::sync::OnceLock::new();
    LOADED
        .get_or_init(|| {
            use windows_sys::Win32::System::LibraryLoader::LoadLibraryW;
            let dll = if WEBVIEW2_LOADER.is_empty() {
                // A build without the copy: one beside wallkiln.exe.
                PathBuf::from("WebView2Loader.dll")
            } else {
                let dir = run_dir().join("bin").join(format!("webview2-{}", WEBVIEW2_LOADER.len()));
                let dll = dir.join("WebView2Loader.dll");
                if !dll.is_file() {
                    let part = dir.join(format!("WebView2Loader.{}.part", std::process::id()));
                    std::fs::create_dir_all(&dir)
                        .and_then(|_| std::fs::write(&part, WEBVIEW2_LOADER))
                        .and_then(|_| std::fs::rename(&part, &dll))
                        .map_err(|e| format!("cannot unpack WebView2Loader.dll: {e}"))?;
                }
                dll
            };
            // SAFETY: a plain library load; the module stays for the process.
            let module = unsafe { LoadLibraryW(wide(&dll.to_string_lossy()).as_ptr()) };
            if module.is_null() {
                return Err(format!("cannot load {}", dll.display()));
            }
            Ok(())
        })
        .clone()
        .map_err(|e| anyhow::anyhow!(e))
}

/// A WebView2 filling `window`, showing `page`.
fn open_page(window: HWND, rect: &RECT, page: &Path, context: &mut wry::WebContext) -> Result<wry::WebView> {
    use wry::dpi::{PhysicalPosition, PhysicalSize};
    load_webview2_loader()?;
    let size = PhysicalSize::new((rect.right - rect.left) as u32, (rect.bottom - rect.top) as u32);
    let parent = Parent(window);
    wry::WebViewBuilder::new_with_web_context(context)
        .with_url(crate::plasma::file_url(page))
        .with_initialization_script(include_str!("win_web.js"))
        .with_bounds(wry::Rect { position: PhysicalPosition::new(0, 0).into(), size: size.into() })
        .with_background_color((0, 0, 0, 255))
        .with_autoplay(true)
        .with_focused(false)
        .with_devtools(false)
        .build_as_child(&parent)
        .context("cannot open the page in WebView2 (is the WebView2 Runtime installed?)")
}

/// Where WebView2 keeps its profile: not beside wallkiln.exe, which may be read-only.
fn web_context() -> wry::WebContext {
    let folder = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("wallkiln").join("webview2");
    wry::WebContext::new(Some(folder))
}

impl Slot {
    fn is_page(&self) -> bool {
        self.web.is_some()
    }
}

/// A job object that ends every process in it when the tray process ends.
fn job() -> HANDLE {
    // SAFETY: creates and configures a fresh job object.
    unsafe {
        let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        SetInformationJobObject(
            job,
            JobObjectExtendedLimitInformation,
            &limits as *const _ as *const _,
            std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        );
        job
    }
}

struct Host {
    job: HANDLE,
    worker: Option<HWND>,
    slots: Vec<Option<Slot>>,
    /// When `shown.json` last changed, to notice new wallpapers.
    stamp: Option<SystemTime>,
    /// Last failure per monitor, so a broken file is not retried every second.
    failed: BTreeMap<usize, (PathBuf, Instant)>,
    web_context: wry::WebContext,
    /// Listening to what plays, while some page is shown.
    spectrum: Option<crate::audio::Spectrum>,
}

impl Host {
    fn update(&mut self) {
        let worker = match self.worker {
            // SAFETY: only asks whether the handle is still a window.
            Some(w) if unsafe { IsWindow(w) } != 0 => w,
            _ => {
                self.slots.clear();
                match desktop_worker() {
                    Some(w) => {
                        self.worker = Some(w);
                        w
                    }
                    None => return,
                }
            }
        };
        let monitors = monitors();
        let stamp = std::fs::metadata(Shown::path()).and_then(|m| m.modified()).ok();
        if stamp != self.stamp {
            self.stamp = stamp;
            self.failed.clear();
        }
        let shown = Shown::load();
        self.slots.resize_with(monitors.len().max(self.slots.len()), || None);
        self.slots.truncate(monitors.len());
        for (i, rect) in monitors.iter().enumerate() {
            let wanted = shown.file(i as u32).filter(|f| f.is_file());
            let keep = match (&mut self.slots[i], wanted) {
                (Some(slot), Some(file)) => {
                    let same = slot.file == *file && same_rect(&slot.rect, rect);
                    // An mpv that ends at once is not restarted in a loop.
                    same && !(slot.broken() && slot.started.elapsed() > Duration::from_secs(10))
                }
                _ => false,
            };
            if keep {
                continue;
            }
            self.slots[i] = None;
            let Some(file) = wanted else { continue };
            if self.failed.get(&i).is_some_and(|(f, when)| f == file && when.elapsed() < Duration::from_secs(60)) {
                continue;
            }
            match Slot::new(worker, *rect, file, i, self.job, &mut self.web_context) {
                Ok(slot) => self.slots[i] = Some(slot),
                Err(e) => {
                    log::warn!("screen {}: {e:#}", i + 1);
                    self.failed.insert(i, (file.clone(), Instant::now()));
                }
            }
        }
        for (slot, covered) in self.slots.iter_mut().zip(covered(&monitors)) {
            if let Some(slot) = slot {
                slot.adopt();
                slot.pause(covered);
                slot.give_settings();
            }
        }
        let pages = self.slots.iter().flatten().any(Slot::is_page);
        if pages && self.spectrum.is_none() {
            self.spectrum = crate::audio::Spectrum::start();
        } else if !pages {
            self.spectrum = None;
        }
    }

    /// Hand every page the latest sound spectrum.
    fn give_sound(&self) {
        let Some(spectrum) = &self.spectrum else { return };
        let values = crate::audio::for_pages(&spectrum.now());
        let mut js = String::with_capacity(1024);
        js.push_str("window.wallkilnAudio && window.wallkilnAudio([");
        for (i, v) in values.iter().enumerate() {
            if i > 0 {
                js.push(',');
            }
            js.push_str(&format!("{:.3}", v.clamp(0.0, 1.5)));
        }
        js.push_str("])");
        for slot in self.slots.iter().flatten() {
            slot.give_sound(&js);
        }
    }
}

/// A Unity build: `<name>_Data` beside `<name>.exe`. It takes its window size
/// on the command line.
fn is_unity(exe: &Path) -> bool {
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    exe.with_file_name(format!("{stem}_Data")).is_dir()
}

/// The program a wallpaper folder runs: its `file`, an .exe inside the folder.
pub fn program(folder: &Path) -> Option<PathBuf> {
    let project = crate::library::read_project(folder).ok()?;
    let exe = crate::library::inside(folder, project["file"].as_str()?)?;
    exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")).then_some(exe)
}

pub fn application_status(folder: &Path) -> crate::gui::WallpaperStatus {
    match program(folder) {
        Some(_) => crate::gui::WallpaperStatus::Works,
        None => crate::gui::WallpaperStatus::NotSupported("the Windows program is missing".into()),
    }
}

// ── Tray icon ─────────────────────────────────────────────────────────────────

/// The logo, for the tray.
fn icon() -> Option<tray_icon::Icon> {
    let (rgba, w, h) = crate::desktop::icon_rgba(crate::desktop::ICON_32)?;
    tray_icon::Icon::from_rgba(rgba, w, h).ok()
}

/// Show the wallpapers and the tray icon until the user quits.
pub fn run_host() -> Result<()> {
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, TrayIconBuilder, TrayIconEvent};

    // Monitor coordinates in real pixels, also on scaled displays.
    // SAFETY: a process-wide setting with no pointers.
    unsafe {
        use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    register_class();
    // Unpacked now, so that the first wallpaper does not wait for it.
    let _ = bundled("mpv");

    let open = MenuItem::new("Open WallKiln", true, None);
    let pause = MenuItem::new("Pause wallpapers", true, None);
    let quit = MenuItem::new("Quit (stop wallpapers)", true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &pause, &PredefinedMenuItem::separator(), &quit])?;
    let mut builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("WallKiln");
    if let Some(icon) = icon() {
        builder = builder.with_icon(icon);
    }
    let _tray = builder.build().context("creating the tray icon")?;

    let mut host = Host {
        job: job(),
        worker: None,
        slots: Vec::new(),
        stamp: None,
        failed: BTreeMap::new(),
        web_context: web_context(),
        spectrum: None,
    };
    let mut paused_by_user = false;
    let mut next = Instant::now();
    loop {
        // SAFETY: the usual message loop of this thread.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == open.id() {
                crate::desktop::open_window();
            } else if event.id == pause.id() {
                paused_by_user = !paused_by_user;
                pause.set_text(if paused_by_user { "Resume wallpapers" } else { "Pause wallpapers" });
                next = Instant::now();
            } else if event.id == quit.id() {
                // The job object ends mpv, and the windows go with the process.
                std::process::exit(0);
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = event {
                crate::desktop::open_window();
            }
        }
        if Instant::now() >= next {
            host.update();
            if paused_by_user {
                for slot in host.slots.iter_mut().flatten() {
                    slot.pause(true);
                }
            }
            next = Instant::now() + Duration::from_millis(700);
        }
        host.give_sound();
        std::thread::sleep(Duration::from_millis(30));
    }
}

// ── mpv and ffmpeg built into the program ─────────────────────────────────────

/// gzip files made by `windows/bundle.sh`; the build with the `bundle`
/// feature needs `WALLKILN_BUNDLE` to name their folder.
#[cfg(feature = "bundle")]
mod built_in {
    pub const MPV: &[u8] = include_bytes!(concat!(env!("WALLKILN_BUNDLE"), "/mpv.exe.gz"));
    pub const FFMPEG: &[u8] = include_bytes!(concat!(env!("WALLKILN_BUNDLE"), "/ffmpeg.exe.gz"));
    pub const NOTICE: &str = include_str!(concat!(env!("WALLKILN_BUNDLE"), "/THIRD-PARTY.txt"));
}

/// The built-in copy of `name`, unpacked on first use to
/// `%LOCALAPPDATA%\wallkiln\bin`. `None` for a build without them.
#[cfg(feature = "bundle")]
pub fn bundled(name: &str) -> Option<PathBuf> {
    use built_in::*;
    let data = match name {
        "mpv" => MPV,
        "ffmpeg" => FFMPEG,
        _ => return None,
    };
    // A new build with other copies unpacks into a new folder.
    let dir = run_dir().join("bin").join(format!("{}-{}", env!("CARGO_PKG_VERSION"), MPV.len() + FFMPEG.len()));
    let exe = dir.join(format!("{name}.exe"));
    if exe.is_file() {
        return Some(exe);
    }
    let unpacked = (|| -> Result<()> {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(dir.join("THIRD-PARTY.txt"), NOTICE)?;
        // Two processes may unpack at once: each into its own file, then renamed.
        let part = dir.join(format!("{name}.{}.part", std::process::id()));
        let mut out = std::fs::File::create(&part)?;
        std::io::copy(&mut flate2::read::GzDecoder::new(data), &mut out)?;
        drop(out);
        if std::fs::rename(&part, &exe).is_err() {
            let _ = std::fs::remove_file(&part);
        }
        Ok(())
    })();
    if let Err(e) = unpacked {
        log::warn!("cannot unpack the built-in {name}: {e:#}");
    }
    exe.is_file().then_some(exe)
}

#[cfg(not(feature = "bundle"))]
pub fn bundled(_name: &str) -> Option<PathBuf> {
    None
}

// ── Start menu, autostart, Steam ──────────────────────────────────────────────

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Start the tray process (which restores the wallpapers) at login.
pub fn set_autostart(enable: bool) {
    use windows_sys::Win32::System::Registry::*;
    let key = wide(RUN_KEY);
    let name = wide("WallKiln");
    // SAFETY: plain registry calls with null-terminated strings.
    unsafe {
        if enable {
            let exe = crate::plasma::plain(&crate::desktop::executable());
            let value = wide(&format!("\"{}\" tray", exe.display()));
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32);
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr());
        }
    }
}

fn read_registry(root: windows_sys::Win32::System::Registry::HKEY, key: &str, name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::*;
    let (key, name) = (wide(key), wide(name));
    let mut buffer = [0u16; 1024];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: the buffer and its size in bytes are passed together.
    let status = unsafe {
        RegGetValueW(root, key.as_ptr(), name.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buffer.as_mut_ptr().cast(), &mut size)
    };
    if status != 0 {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buffer[..len]))
}

/// Where Steam is installed, as Steam itself records it.
pub fn steam_path() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
    read_registry(HKEY_CURRENT_USER, r"Software\Valve\Steam", "SteamPath").map(|p| PathBuf::from(p.replace('/', "\\")))
}

/// A Start menu shortcut, which also makes pinning to the taskbar possible.
pub fn install_launcher() -> Result<()> {
    let exe = crate::plasma::plain(&crate::desktop::executable());
    let programs = dirs::data_dir().context("no data directory")?.join(r"Microsoft\Windows\Start Menu\Programs");
    let link = programs.join("WallKiln.lnk");
    // The shortcut is made again only when the program moved.
    let note = run_dir().join("launcher.txt");
    if link.is_file() && std::fs::read_to_string(&note).is_ok_and(|n| n == exe.to_string_lossy()) {
        return Ok(());
    }
    std::fs::create_dir_all(&programs)?;
    // The paths go in as environment variables, so no quoting can break the script.
    let status = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command"])
        .arg("$s = (New-Object -ComObject WScript.Shell).CreateShortcut($env:WK_LINK); $s.TargetPath = $env:WK_EXE; $s.Arguments = 'gui'; $s.Description = 'Live wallpapers'; $s.Save()")
        .env("WK_LINK", &link)
        .env("WK_EXE", &exe)
        .creation_flags_quiet()
        .status()
        .context("running PowerShell")?;
    anyhow::ensure!(status.success(), "PowerShell could not make the Start menu shortcut");
    std::fs::write(note, exe.to_string_lossy().as_bytes())?;
    Ok(())
}

trait Quiet {
    fn creation_flags_quiet(&mut self) -> &mut Self;
}

impl Quiet for std::process::Command {
    fn creation_flags_quiet(&mut self) -> &mut Self {
        use std::os::windows::process::CommandExt;
        self.creation_flags(0x0800_0000)
    }
}
