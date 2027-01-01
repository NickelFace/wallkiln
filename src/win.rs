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
//! `wallkiln run` (or the window) only writes what each monitor shows to
//! `shown.json`. The tray process (`wallkiln tray`) reads that file and keeps
//! one window per monitor. In it, it plays videos and pictures with mpv
//! (`--wid`), shows pages in WebView2 (`win_web.rs`), draws a scene live with
//! `wallkiln live` (`animate::live_window`), or runs a wallpaper program
//! (stopped with its threads while paused). It pauses them while a maximised or full-screen window covers the
//! monitor, on battery and on the lock screen, as the settings say. Child
//! processes run in a job object, so they end with the tray process.

use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, Ordering};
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

/// Do not hand the pipes of this process on to the programs it starts: whoever
/// reads them would wait for the last of those to end.
pub fn keep_streams() {
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    for which in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        // SAFETY: a handle that is missing or of another kind is refused.
        unsafe { SetHandleInformation(GetStdHandle(which), HANDLE_FLAG_INHERIT, 0) };
    }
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
        'wait: for stream in listener.incoming().flatten() {
            for line in std::io::BufReader::new(stream).lines().map_while(Result::ok) {
                if line.trim() == "quit" {
                    break 'wait;
                }
            }
        }
        log::info!("a newer process replaces this one");
        if !QUIT_GENTLY.load(Ordering::Relaxed) {
            std::process::exit(0);
        }
        // The tray takes its icon away itself (`run_host`): a process that
        // just ends leaves a dead icon in the tray until the mouse passes
        // over it. The listener is closed by now, so the newer process goes on.
        drop(listener);
        QUIT.store(true, Ordering::Relaxed);
        std::thread::sleep(Duration::from_secs(5));
        std::process::exit(0);
    });
}

/// Set by the tray process, which ends by itself when asked to (`QUIT`).
static QUIT_GENTLY: AtomicBool = AtomicBool::new(false);
/// A newer tray process asked this one to end.
static QUIT: AtomicBool = AtomicBool::new(false);

const HOST: &str = "wallkiln-tray.sock";

/// Start the tray process unless it runs; it shows what `shown.json` says.
pub fn ensure_host() {
    if reach(HOST).is_none() {
        log::info!("the tray does not answer: starting it");
        crate::desktop::spawn_tray();
    }
}

// ── What each monitor shows ───────────────────────────────────────────────────

/// What one monitor shows.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
pub enum Show {
    /// A video or a picture, played by mpv. Also what earlier versions wrote.
    File(PathBuf),
    /// A page in WebView2: a web wallpaper, or a scene video with its clock
    /// and sounds.
    Page {
        page: PathBuf,
        /// Folders the page may read; the first holds the page.
        folders: Vec<PathBuf>,
        #[serde(default)]
        properties: String,
        /// A web wallpaper gets the mouse; a scene page does not.
        #[serde(default)]
        mouse: bool,
        /// The user let this page use the internet.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        internet: bool,
        /// The scene this page shows, by the folder the user picked.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        scene: Option<PathBuf>,
    },
    /// A wallpaper that is a program of its own (Wallpaper Engine's "application").
    Program { program: PathBuf },
    /// A scene that reacts to sound or to the mouse, drawn live by
    /// `wallkiln live`; its rendered video plays when that cannot run.
    Live {
        live: PathBuf,
        video: PathBuf,
        /// Another one for each change of settings: the scene starts over.
        #[serde(default)]
        revision: u64,
        /// Only until the video with the new settings is rendered.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        trying: bool,
    },
    /// The video (or picture) of a scene, which is in the folder `scene`.
    Scene { scene: PathBuf, file: PathBuf },
}

impl Show {
    /// Whether what it shows is still there.
    fn there(&self) -> bool {
        match self {
            Show::Live { live, .. } => live.is_dir(),
            _ => self.needed().is_file(),
        }
    }

    /// The file it plays; for a live scene, when that cannot run.
    fn needed(&self) -> &Path {
        match self {
            Show::File(f) => f,
            Show::Page { page, .. } => page,
            Show::Program { program } => program,
            Show::Live { video, .. } => video,
            Show::Scene { file, .. } => file,
        }
    }

    /// The folder of the scene that is shown, in whatever way.
    fn scene(&self) -> Option<&Path> {
        match self {
            Show::Live { live, .. } => Some(live),
            Show::Scene { scene, .. } => Some(scene),
            Show::Page { scene, .. } => scene.as_deref(),
            _ => None,
        }
    }

    /// The scene drawn live with the settings it has now.
    fn live_now(&self, revision: u64) -> Option<Show> {
        let live = self.scene()?.to_path_buf();
        let (video, trying) = match self {
            Show::Live { video, trying, .. } => (video.clone(), *trying),
            Show::Page { page, .. } => (page.with_extension("mp4"), true),
            _ => (self.needed().to_path_buf(), true),
        };
        Some(Show::Live { live, video, revision, trying })
    }

    /// Whether `other` can be shown by the view made for `self`, perhaps
    /// with other settings.
    fn same_view(&self, other: &Show) -> bool {
        match (self, other) {
            (
                Show::Page { page: a, folders: fa, mouse: ma, internet: ia, .. },
                Show::Page { page: b, folders: fb, mouse: mb, internet: ib, .. },
            ) => a == b && fa == fb && ma == mb && ia == ib,
            (Show::Live { live: a, revision: ra, .. }, Show::Live { live: b, revision: rb, .. }) => a == b && ra == rb,
            _ => self == other,
        }
    }
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
struct Shown {
    /// For monitors without their own wallpaper.
    all: Option<Show>,
    /// By monitor number, counted from the left.
    screens: BTreeMap<u32, Show>,
}

impl Shown {
    fn path() -> PathBuf {
        dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("wallkiln/shown.json")
    }

    fn load() -> Self {
        std::fs::read_to_string(Self::path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    fn get(&self, screen: u32) -> Option<&Show> {
        self.screens.get(&screen).or(self.all.as_ref())
    }

    fn save(&self) -> Result<()> {
        let path = Self::path();
        std::fs::create_dir_all(path.parent().context("bad path")?)?;
        // Written whole and then renamed, so the tray never reads half a file.
        let part = path.with_extension("json.part");
        std::fs::write(&part, serde_json::to_string_pretty(self)?)?;
        std::fs::rename(&part, &path)?;
        Ok(())
    }
}

/// Write down what one monitor, or all of them, shows.
pub fn set_shown(screen: Option<u32>, show: Show) -> Result<()> {
    let mut shown = Shown::load();
    match screen {
        Some(n) => {
            shown.screens.insert(n, show);
        }
        None => {
            shown.all = Some(show);
            shown.screens.clear();
        }
    }
    log::info!(
        "shown.json: {} shows {}",
        screen.map_or("every screen".into(), |n| format!("screen {}", n + 1)),
        describe(shown.all.as_ref().filter(|_| screen.is_none()).or_else(|| screen.and_then(|n| shown.screens.get(&n))))
    );
    shown.save()
}

/// A short name of what is shown, for the journal.
fn describe(show: Option<&Show>) -> String {
    match show {
        None => "nothing".into(),
        Some(Show::File(f)) => format!("the file {}", f.display()),
        Some(Show::Page { page, .. }) => format!("the page {}", page.display()),
        Some(other) => format!("{other:?}").chars().take(200).collect(),
    }
}

/// Give the page of the wallpaper in `folder` new settings wherever it is shown.
pub fn set_page_properties(folder: &Path, properties: &str) -> Result<()> {
    let own = folder.file_name().unwrap_or_default().to_string_lossy();
    let web = dirs::data_dir().unwrap_or_default().join("wallkiln").join("web");
    let its = |page: &Path| {
        let copy = page.strip_prefix(&web).ok().and_then(|p| p.components().next());
        copy.is_some_and(|c| crate::web::first_copy(&c.as_os_str().to_string_lossy()) == own)
    };
    let mut shown = Shown::load();
    let mut changed = false;
    for show in shown.all.iter_mut().chain(shown.screens.values_mut()) {
        match show {
            Show::Page { page, properties: p, mouse: true, .. } if its(page) => {
                *p = properties.to_owned();
                changed = true;
            }
            _ => {}
        }
    }
    if changed {
        shown.save()?;
    }
    Ok(())
}

/// What became of new settings of a scene.
#[derive(Debug, PartialEq)]
pub enum Tried {
    /// No screen shows it.
    NotShown,
    /// It is always drawn live, and now with the new settings.
    Live,
    /// It is drawn live until `wallkiln refresh` has rendered its video.
    UntilRendered,
}

impl Shown {
    fn try_live(&mut self, folder: &Path, revision: u64) -> Tried {
        let mut tried = Tried::NotShown;
        for show in self.all.iter_mut().chain(self.screens.values_mut()).filter(|s| s.scene() == Some(folder)) {
            let Some(now) = show.live_now(revision) else { continue };
            match now {
                Show::Live { trying: true, .. } => tried = Tried::UntilRendered,
                _ if tried == Tried::NotShown => tried = Tried::Live,
                _ => {}
            }
            *show = now;
        }
        tried
    }

    fn replace_scene(&mut self, folder: &Path, new: &Show) {
        for show in self.all.iter_mut().chain(self.screens.values_mut()).filter(|s| s.scene() == Some(folder)) {
            *show = new.clone();
        }
    }
}

/// Settings of the scene in `folder` changed: draw it live with them wherever
/// it is shown, at once, instead of playing the video made before.
pub fn try_live(folder: &Path) -> Result<Tried> {
    let mut shown = Shown::load();
    let revision = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_millis() as u64);
    let tried = shown.try_live(folder, revision);
    if tried != Tried::NotShown {
        shown.save()?;
    }
    Ok(tried)
}

/// Show `new` wherever the scene in `folder` is shown, and nowhere else: the
/// user may have chosen another wallpaper while it was rendered.
pub fn replace_scene(folder: &Path, new: &Show) -> Result<()> {
    let mut shown = Shown::load();
    shown.replace_scene(folder, new);
    shown.save()
}

/// Stop showing anything on one monitor, or on all of them; the host then
/// closes its view and Windows' own wallpaper shows again. `false` when
/// nothing was shown there.
pub fn clear_shown(screen: Option<u32>) -> Result<bool> {
    let mut shown = Shown::load();
    let had = match screen {
        Some(n) => shown.screens.remove(&n).is_some() || shown.all.is_some(),
        None => shown.all.take().is_some() | !std::mem::take(&mut shown.screens).is_empty(),
    };
    if let Some(n) = screen {
        // What all monitors showed stays on the others.
        if let Some(all) = shown.all.take() {
            let count = monitors().len() as u32;
            for i in (0..count).filter(|i| *i != n) {
                shown.screens.entry(i).or_insert_with(|| all.clone());
            }
        }
    }
    shown.save()?;
    Ok(had)
}

/// The paths of what a monitor shows: the wallpaper's folder where that is
/// known, or else its file or page.
pub fn shown_on(screen: u32) -> Option<String> {
    let shown = Shown::load();
    let show = shown.get(screen)?;
    Some(show.scene().unwrap_or(show.needed()).to_string_lossy().into_owned())
}

/// What every monitor is set to show.
pub fn snapshot() -> Result<serde_json::Value> {
    Ok(serde_json::to_value(Shown::load())?)
}

/// Show `before` again, unless the user chose something since `after`. Without
/// `after` the change was cut short.
pub fn bring_back(before: &serde_json::Value, after: &serde_json::Value) -> Result<()> {
    if !after.is_null() && snapshot()? != *after {
        return Ok(());
    }
    serde_json::from_value::<Shown>(before.clone())?.save()
}

/// The file names of all running programs.
pub fn process_names() -> Vec<String> {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    let mut names = Vec::new();
    // SAFETY: the size is set as asked, the names end with a zero, and the handle is closed again.
    unsafe {
        let list = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if list == INVALID_HANDLE_VALUE {
            return names;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(list, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            names.push(String::from_utf16_lossy(&entry.szExeFile[..len]));
            more = Process32NextW(list, &mut entry) != 0;
        }
        CloseHandle(list);
    }
    names
}

/// The list as text, for telling which cached videos are in use.
pub fn shown_text() -> Option<String> {
    std::fs::read_to_string(Shown::path()).ok()
}

/// No wallpaper was ever applied.
pub fn nothing_shown_yet() -> bool {
    matches!(Shown::path().try_exists(), Ok(false))
}

// ── Wallpaper programs need the user's yes ────────────────────────────────────

/// A program the user allowed to run as a wallpaper, as it was then.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Allowed {
    path: PathBuf,
    size: u64,
    modified: u64,
}

fn allowed_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("wallkiln/programs.json")
}

fn allowed_entry(program: &Path) -> Option<Allowed> {
    let path = crate::plasma::plain(&program.canonicalize().ok()?);
    let meta = std::fs::metadata(&path).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(Allowed { path, size: meta.len(), modified })
}

fn allowed_list() -> Vec<Allowed> {
    std::fs::read_to_string(allowed_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Whether the user allowed this program, and it has not changed since.
pub fn program_allowed(program: &Path) -> bool {
    allowed_entry(program).is_some_and(|e| allowed_list().contains(&e))
}

/// Remember that the user allows this program to run as a wallpaper.
pub fn allow_program(program: &Path) -> Result<()> {
    let entry = allowed_entry(program).with_context(|| format!("no program at {}", program.display()))?;
    let mut list = allowed_list();
    list.retain(|e| e.path != entry.path);
    list.push(entry);
    let path = allowed_path();
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    std::fs::write(path, serde_json::to_string_pretty(&list)?)?;
    Ok(())
}

// ── Web wallpapers reach the internet only with the user's yes ────────────────

fn internet_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(std::env::temp_dir).join("wallkiln/internet.json")
}

fn internet_list() -> Vec<PathBuf> {
    std::fs::read_to_string(internet_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn internet_key(folder: &Path) -> PathBuf {
    folder.canonicalize().map(|p| crate::plasma::plain(&p)).unwrap_or_else(|_| folder.to_path_buf())
}

/// Whether the user lets the web wallpaper in `folder` use the internet.
pub fn internet_allowed(folder: &Path) -> bool {
    let key = internet_key(folder);
    internet_list().iter().any(|p| p.as_os_str().eq_ignore_ascii_case(key.as_os_str()))
}

/// Let the web wallpaper in `folder` use the internet, or no longer.
pub fn allow_internet(folder: &Path, allow: bool) -> Result<()> {
    let key = internet_key(folder);
    let mut list = internet_list();
    list.retain(|p| !p.as_os_str().eq_ignore_ascii_case(key.as_os_str()));
    if allow {
        list.push(key);
    }
    let path = internet_path();
    std::fs::create_dir_all(path.parent().context("bad path")?)?;
    std::fs::write(path, serde_json::to_string_pretty(&list)?)?;
    Ok(())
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

/// Whether the point is over the desktop itself, not over a window.
pub fn over_desktop(at: POINT) -> bool {
    // SAFETY: plain window queries.
    let top = unsafe { GetAncestor(WindowFromPoint(at), GA_ROOT) };
    matches!(class_name(top).as_str(), "Progman" | "WorkerW")
}

/// Set on a wallpaper window while its live scene (`wallkiln live`) is to pause.
pub const PAUSE_PROPERTY: &str = "WallKilnPause";

fn class_name(window: HWND) -> String {
    let mut class = [0u16; 64];
    // SAFETY: the buffer and its length go together.
    let n = unsafe { GetClassNameW(window, class.as_mut_ptr(), class.len() as i32) };
    String::from_utf16_lossy(&class[..n.max(0) as usize])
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
        if matches!(class_name(window).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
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

/// Whether the computer runs on its battery now.
fn on_battery() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    // SAFETY: fills a plain struct.
    unsafe {
        let mut status: SYSTEM_POWER_STATUS = std::mem::zeroed();
        GetSystemPowerStatus(&mut status) != 0 && status.ACLineStatus == 0
    }
}

/// Whether the lock screen (or another secure desktop) is up.
fn locked() -> bool {
    use windows_sys::Win32::System::StationsAndDesktops::*;
    // SAFETY: the desktop handle is closed again; the buffer and its size go together.
    unsafe {
        let desktop = OpenInputDesktop(0, 0, DESKTOP_READOBJECTS);
        if desktop.is_null() {
            return true;
        }
        let mut name = [0u16; 64];
        let mut needed = 0;
        let ok = GetUserObjectInformationW(desktop, UOI_NAME, name.as_mut_ptr().cast(), (name.len() * 2) as u32, &mut needed) != 0;
        CloseDesktop(desktop);
        let len = name.iter().position(|&c| c == 0).unwrap_or(0);
        ok && !String::from_utf16_lossy(&name[..len]).eq_ignore_ascii_case("Default")
    }
}

// ── Settings, read again when they change ─────────────────────────────────────

struct Settings {
    stamp: Option<SystemTime>,
    config: crate::config::Config,
}

impl Settings {
    fn refresh(&mut self) {
        let path = crate::config::Config::system_path();
        let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        if stamp != self.stamp {
            self.stamp = stamp;
            self.config = if stamp.is_some() { crate::config::Config::load(&path).unwrap_or_default() } else { Default::default() };
        }
    }
}

// ── Wallpaper windows ─────────────────────────────────────────────────────────

const CLASS: &str = "WallKilnWallpaper";

unsafe extern "system" fn wallpaper_proc(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // A program's window placed in ours follows its size.
    if message == WM_SIZE {
        let child = GetWindow(window, GW_CHILD);
        if !child.is_null() {
            let (width, height) = ((l & 0xFFFF) as i32, ((l >> 16) & 0xFFFF) as i32);
            MoveWindow(child, 0, 0, width, height, 1);
        }
    }
    DefWindowProcW(window, message, w, l)
}

fn register_class() {
    // SAFETY: registers a plain class; a second registration fails harmlessly.
    unsafe {
        let class = wide(CLASS);
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wallpaper_proc),
            hInstance: GetModuleHandleW(std::ptr::null()),
            hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
    }
}

/// What plays in one wallpaper window.
enum View {
    Mpv {
        child: Child,
        pipe: String,
    },
    Web(Box<crate::win_web::Web>),
    /// A wallpaper program. A program that is not built with Unity makes a
    /// window of its own, which is moved into ours (`adopted`).
    Program {
        child: Child,
        adopted: bool,
    },
    /// A scene drawn live by `wallkiln live` into a window of its own in ours.
    Live {
        child: Child,
        /// It could not be drawn, and `child` renders its video instead.
        rendering: bool,
    },
}

impl Drop for View {
    fn drop(&mut self) {
        // A paused program is ended as it is: ending a process needs no resuming.
        if let View::Mpv { child, .. } | View::Program { child, .. } | View::Live { child, .. } = self {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// A window of ours, destroyed with its owner.
struct OwnedWindow(HWND);

impl Drop for OwnedWindow {
    fn drop(&mut self) {
        // SAFETY: our own window, not used after this.
        unsafe { DestroyWindow(self.0) };
    }
}

/// One wallpaper in one window behind the icons. Fields are dropped in
/// order, so the view goes before its window.
struct Slot {
    view: View,
    show: Show,
    rect: RECT,
    paused: bool,
    muted: bool,
    started: Instant,
    /// What showed the same scene before, seen until this one has drawn.
    before: Option<Box<Slot>>,
    /// When this one was first found to have a window to draw into.
    drawing: Option<Instant>,
    window: OwnedWindow,
}

/// The pipe that commands an mpv.
fn mpv_command(pipe: &str, command: &str) -> bool {
    std::fs::OpenOptions::new().write(true).open(pipe).and_then(|mut p| p.write_all(format!("{command}\n").as_bytes())).is_ok()
}

/// What the host needs to know to start a view.
struct Start<'a> {
    worker: HWND,
    rect: RECT,
    job: HANDLE,
    config: &'a crate::config::Config,
}

impl Slot {
    fn new(start: &Start, show: &Show) -> Result<Self> {
        let rect = start.rect;
        // SAFETY: plain window calls; the window belongs to this thread.
        let window = unsafe {
            let mut corner = POINT { x: rect.left, y: rect.top };
            ScreenToClient(start.worker, &mut corner);
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                wide(CLASS).as_ptr(),
                std::ptr::null(),
                WS_CHILD | WS_VISIBLE | WS_CLIPCHILDREN,
                corner.x,
                corner.y,
                rect.right - rect.left,
                rect.bottom - rect.top,
                start.worker,
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        anyhow::ensure!(!window.is_null(), "cannot make a window behind the desktop icons");
        let muted = !start.config.sound;
        let view = match show {
            Show::File(file) | Show::Scene { file, .. } => Self::mpv(window, file, start),
            Show::Page { page, folders, properties, mouse, internet, .. } => {
                let page = crate::win_web::Page {
                    folders: folders.clone(),
                    page: page.clone(),
                    properties: properties.clone(),
                    mouse: *mouse,
                    internet: *internet,
                };
                let area = RECT { left: rect.left, top: rect.top, right: rect.right, bottom: rect.bottom };
                crate::win_web::Web::new(windows::Win32::Foundation::HWND(window), to_rect(&area), &page, muted)
                    .map(|w| View::Web(Box::new(w)))
            }
            Show::Program { program } => Self::program(window, program, start),
            Show::Live { live, .. } => Self::live(window, live, start),
        };
        // A program starts with its sound on, and is muted once it plays.
        let muted = muted && !matches!(view, Ok(View::Program { .. }));
        let window = OwnedWindow(window);
        Ok(Self {
            view: view?,
            show: show.clone(),
            rect,
            paused: false,
            muted,
            started: Instant::now(),
            before: None,
            drawing: None,
            window,
        })
    }

    fn live(window: HWND, folder: &Path, start: &Start) -> Result<View> {
        let exe = std::env::current_exe().context("where is wallkiln.exe")?;
        let child = std::process::Command::new(exe)
            .arg("live")
            .arg(folder)
            .arg(format!("--window={}", window as isize))
            .stdin(std::process::Stdio::null())
            .spawn()
            .context("cannot start drawing the scene")?;
        assign(start.job, &child);
        Ok(View::Live { child, rendering: false })
    }

    /// Stay behind `old`, which shows the same scene, until this one has drawn:
    /// otherwise each change of a setting would show an empty window first.
    fn begin_behind(&mut self, mut old: Slot) {
        // One that has not drawn yet leaves its place to the one it waited behind.
        let old = match old.before.take() {
            Some(before) => before,
            None => Box::new(old),
        };
        // SAFETY: two windows of this thread.
        unsafe { SetWindowPos(self.window.0, old.window.0, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
        self.before = Some(old);
    }

    /// Take away what was shown before once this one has had the time to draw.
    fn come_forward(&mut self) {
        if self.before.is_none() {
            return;
        }
        if self.drawing.is_none() {
            // SAFETY: looks for a child of our own window; each kind of view makes one.
            let child = unsafe { FindWindowExW(self.window.0, std::ptr::null_mut(), std::ptr::null(), std::ptr::null()) };
            self.drawing = (!child.is_null()).then(Instant::now);
        }
        let needs = Duration::from_millis(if matches!(self.view, View::Web(_)) { 2000 } else { 800 });
        if self.drawing.is_some_and(|d| d.elapsed() > needs) || self.started.elapsed() > Duration::from_secs(20) {
            if let Some(before) = self.before.take() {
                // Ending what plays in it takes a moment, in which it would be seen empty.
                // SAFETY: a window of this thread.
                unsafe { ShowWindow(before.window.0, SW_HIDE) };
            }
        }
    }

    /// A live scene that could not run: its video plays instead, in the same
    /// window, and the slot keeps saying what it shows so it is not restarted.
    fn fall_back(&mut self, start: &Start) {
        let Show::Live { live, video, .. } = &self.show else { return };
        let View::Live { child, rendering } = &mut self.view else { return };
        if child.try_wait().ok().flatten().is_none() {
            return;
        }
        let video = if video.is_file() { video.clone() } else { crate::animate::video_path(live).unwrap_or_else(|_| video.clone()) };
        if !video.is_file() {
            if !std::mem::replace(rendering, true) {
                log::warn!("the scene {} cannot be drawn live here; its video is rendered", live.display());
                let mut command = std::process::Command::new(crate::desktop::executable());
                match command.arg("convert").arg(live).stdin(std::process::Stdio::null()).spawn() {
                    Ok(started) => {
                        assign(start.job, &started);
                        *child = started;
                    }
                    Err(e) => log::warn!("it cannot be rendered: {e}"),
                }
            }
            return;
        }
        log::warn!("the scene {} cannot be drawn live here; its video plays", live.display());
        match Self::mpv(self.window.0, &video, start) {
            Ok(view) => {
                self.view = view;
                self.paused = false;
                self.muted = !start.config.sound;
            }
            Err(e) => log::warn!("{e:#}"),
        }
    }

    fn mpv(window: HWND, file: &Path, start: &Start) -> Result<View> {
        // Two may play at one monitor for a moment (`begin_behind`).
        static STARTED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let pipe = format!(r"\\.\pipe\wallkiln-{}-{}", std::process::id(), STARTED.fetch_add(1, Ordering::Relaxed));
        let mut command = crate::desktop::tool("mpv");
        command
            .arg(format!("--wid={}", window as isize))
            .arg(format!("--input-ipc-server={pipe}"))
            .arg(format!("--mute={}", if start.config.sound { "no" } else { "yes" }))
            .args([
                "--loop-file=inf",
                "--image-display-duration=inf",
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
            ]);
        if !start.config.sound_output.is_empty() {
            command.arg(format!("--audio-device={}", start.config.sound_output));
        }
        let child = command
            .arg("--")
            .arg(file)
            .spawn()
            .map_err(|e| anyhow::anyhow!("cannot start mpv (put mpv.exe next to wallkiln.exe or on PATH): {e}"))?;
        assign(start.job, &child);
        Ok(View::Mpv { child, pipe })
    }

    fn program(window: HWND, program: &Path, start: &Start) -> Result<View> {
        anyhow::ensure!(
            program_allowed(program),
            "{} was not allowed to run as a wallpaper, or it changed since; apply it again in the window",
            program.display()
        );
        let dir = program.parent().context("bad program path")?;
        let stem = program.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let unity = dir.join("UnityPlayer.dll").is_file() || dir.join(format!("{stem}_Data")).is_dir();
        let mut command = std::process::Command::new(program);
        command.current_dir(dir);
        if unity {
            // Unity draws into the window it is given, filling it.
            command.arg("-parentHWND").arg((window as isize).to_string());
        }
        let child = command.spawn().with_context(|| format!("cannot start {}", program.display()))?;
        assign(start.job, &child);
        Ok(View::Program { child, adopted: unity })
    }

    /// `out_of_sight`: covered or behind the lock screen, not just paused.
    fn pause(&mut self, pause: bool, out_of_sight: bool) {
        if let Some(before) = &mut self.before {
            before.pause(pause, out_of_sight);
        }
        // A page also minds whether it can be seen, and knows by itself what it was told.
        if let View::Web(web) = &mut self.view {
            web.pause(pause, out_of_sight);
            self.paused = pause;
            return;
        }
        if self.paused == pause {
            return;
        }
        let done = match &mut self.view {
            View::Mpv { pipe, .. } => mpv_command(pipe, &format!("{{\"command\":[\"set_property\",\"pause\",{pause}]}}")),
            View::Web(_) => true,
            View::Program { child, .. } => suspend(child, pause),
            View::Live { .. } => {
                let name = wide(PAUSE_PROPERTY);
                // SAFETY: a property of our own window; the value is only a flag.
                unsafe {
                    if pause {
                        SetPropW(self.window.0, name.as_ptr(), 1 as HANDLE) != 0
                    } else {
                        RemovePropW(self.window.0, name.as_ptr());
                        true
                    }
                }
            }
        };
        if done {
            self.paused = pause;
        }
    }

    fn mute(&mut self, muted: bool) {
        if self.muted == muted {
            return;
        }
        let done = match &mut self.view {
            View::Mpv { pipe, .. } => mpv_command(pipe, &format!("{{\"command\":[\"set_property\",\"mute\",{muted}]}}")),
            View::Web(web) => {
                web.mute(muted);
                true
            }
            // A program may begin to play a while after it starts: tried
            // again with each update for a minute.
            View::Program { child, .. } => {
                crate::audio::mute_process(child.id(), muted) || self.started.elapsed() > Duration::from_secs(60)
            }
            // A live scene plays nothing.
            View::Live { .. } => true,
        };
        if done {
            self.muted = muted;
        }
    }

    /// The window was lost (Explorer restarted), or what plays in it ended.
    fn broken(&mut self) -> bool {
        // SAFETY: only asks whether the handle is still a window.
        let lost = unsafe { IsWindow(self.window.0) == 0 };
        lost || match &mut self.view {
            View::Mpv { child, .. } | View::Program { child, .. } => child.try_wait().ok().flatten().is_some(),
            // Its video takes over instead (`fall_back`).
            View::Web(_) | View::Live { .. } => false,
        }
    }

    /// Run the page's timers and mouse; move a program's window into ours.
    /// `false` when the view has died.
    fn tick(&mut self, now: Instant) -> bool {
        self.come_forward();
        match &mut self.view {
            View::Web(web) => web.tick(now),
            View::Program { child, adopted } if !*adopted => {
                if let Some(found) = top_window_of(child.id()) {
                    adopt(self.window.0, found, &self.rect);
                    *adopted = true;
                } else if self.started.elapsed() > Duration::from_secs(30) {
                    // It never made a window: it draws by itself somehow.
                    *adopted = true;
                }
                true
            }
            _ => true,
        }
    }
}

fn to_rect(r: &RECT) -> windows::Win32::Foundation::RECT {
    windows::Win32::Foundation::RECT { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

/// Stop or go on with every thread of a wallpaper program, as a debugger does.
fn suspend(child: &Child, pause: bool) -> bool {
    #[link(name = "ntdll")]
    extern "system" {
        fn NtSuspendProcess(process: HANDLE) -> i32;
        fn NtResumeProcess(process: HANDLE) -> i32;
    }
    use std::os::windows::io::AsRawHandle;
    let handle = child.as_raw_handle() as HANDLE;
    // SAFETY: the handle belongs to the child, which we started with full rights.
    let status = unsafe {
        if pause {
            NtSuspendProcess(handle)
        } else {
            NtResumeProcess(handle)
        }
    };
    status >= 0
}

fn assign(job: HANDLE, child: &Child) {
    // SAFETY: the handle belongs to the child just started.
    unsafe {
        use std::os::windows::io::AsRawHandle;
        AssignProcessToJobObject(job, child.as_raw_handle() as HANDLE);
    }
}

/// The main visible window of a process, if it has made one.
fn top_window_of(pid: u32) -> Option<HWND> {
    struct Find {
        pid: u32,
        found: HWND,
    }
    unsafe extern "system" fn each(window: HWND, find: LPARAM) -> BOOL {
        let find = &mut *(find as *mut Find);
        let mut owner = 0;
        GetWindowThreadProcessId(window, &mut owner);
        if owner == find.pid && IsWindowVisible(window) != 0 && GetWindow(window, GW_OWNER).is_null() {
            find.found = window;
            return FALSE;
        }
        TRUE
    }
    let mut find = Find { pid, found: std::ptr::null_mut() };
    // SAFETY: the callback only runs during the call.
    unsafe { EnumWindows(Some(each), &mut find as *mut _ as LPARAM) };
    (!find.found.is_null()).then_some(find.found)
}

/// Put a program's window into a wallpaper window, without frame, filling it.
fn adopt(parent: HWND, child: HWND, rect: &RECT) {
    // SAFETY: window calls on handles that are checked by Windows.
    unsafe {
        let style = GetWindowLongW(child, GWL_STYLE) as u32;
        let style = (style & !(WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX)) | WS_CHILD;
        SetWindowLongW(child, GWL_STYLE, style as i32);
        SetParent(child, parent);
        SetWindowPos(
            child,
            std::ptr::null_mut(),
            0,
            0,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SWP_NOZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        );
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

/// A program with everything it starts: all of it ends when this is dropped.
pub struct Family(HANDLE);

impl Family {
    pub fn of(child: &Child) -> Family {
        let job = job();
        assign(job, child);
        Family(job)
    }
}

impl Drop for Family {
    fn drop(&mut self) {
        // SAFETY: the handle is this one's own.
        unsafe { CloseHandle(self.0) };
    }
}

/// Why every wallpaper is paused.
#[derive(Clone, Copy, PartialEq)]
enum Why {
    User,
    Program,
    Battery,
    Locked,
}

impl Why {
    fn text(self) -> &'static str {
        match self {
            Why::User => "the user paused them",
            Why::Program => "a program with a rule in the settings runs",
            Why::Battery => "the computer runs on battery",
            Why::Locked => "the screen is locked",
        }
    }
}

struct Host {
    job: HANDLE,
    why: Option<Why>,
    worker: Option<HWND>,
    slots: Vec<Option<Slot>>,
    /// When `shown.json` last changed, to notice new wallpapers.
    stamp: Option<SystemTime>,
    /// Last failure per monitor, so a broken wallpaper is not retried every second.
    failed: BTreeMap<usize, (Show, Instant)>,
    /// Wallpapers whose files are missing, said once in the journal.
    missing: Vec<(usize, Show)>,
    /// Which screen plays the music of its page.
    playing_music: Vec<bool>,
    settings: Settings,
    /// What is playing, while a page listens to it.
    spectrum: Option<crate::audio::Spectrum>,
    /// When no page has listened since then, the capture ends.
    heard: Instant,
    fed: Instant,
    /// What the media controls show, while a page listens to it.
    media: Option<crate::media::Media>,
    media_heard: Instant,
    media_fed: Instant,
    /// How busy the computer is, while a page listens to it.
    load: Option<crate::system::Load>,
    load_heard: Instant,
    load_fed: Instant,
}

impl Host {
    fn update(&mut self, paused_by_user: bool) {
        self.settings.refresh();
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
            if self.stamp.is_some() || stamp.is_some() {
                log::info!("tray: shown.json changed");
            }
            self.stamp = stamp;
            self.failed.clear();
            self.missing.clear();
        }
        let shown = Shown::load();
        self.slots.resize_with(monitors.len().max(self.slots.len()), || None);
        self.slots.truncate(monitors.len());
        for (i, rect) in monitors.iter().enumerate() {
            if let Some(slot) = &mut self.slots[i] {
                slot.fall_back(&Start { worker, rect: *rect, job: self.job, config: &self.settings.config });
            }
            let asked = shown.get(i as u32);
            let wanted = asked.filter(|s| s.there());
            if let (Some(show), None) = (asked, wanted) {
                if !self.missing.contains(&(i, show.clone())) {
                    log::warn!("tray: screen {}: {} is not there, so nothing is shown", i + 1, describe(Some(show)));
                    self.missing.push((i, show.clone()));
                }
            }
            let keep = match (&mut self.slots[i], wanted) {
                (Some(slot), Some(show)) => {
                    let same = slot.show.same_view(show) && same_rect(&slot.rect, rect);
                    // A view that ends at once is not restarted in a loop.
                    let keep = same && !(slot.broken() && slot.started.elapsed() > Duration::from_secs(10));
                    if same && !keep {
                        log::warn!("tray: screen {}: {} stopped working, starting it again", i + 1, describe(Some(show)));
                    }
                    if keep {
                        if let (View::Web(web), Show::Page { properties, .. }) = (&mut slot.view, show) {
                            web.set_properties(properties);
                        }
                        slot.show = show.clone();
                    }
                    keep
                }
                _ => false,
            };
            if keep {
                continue;
            }
            let old = self.slots[i].take();
            let Some(show) = wanted else { continue };
            let old = old.filter(|o| show.scene().is_some() && o.show.scene() == show.scene() && same_rect(&o.rect, rect));
            if self.failed.get(&i).is_some_and(|(s, when)| s == show && when.elapsed() < Duration::from_secs(60)) {
                log::debug!("tray: screen {}: failed less than a minute ago, not tried again yet", i + 1);
                continue;
            }
            let start = Start { worker, rect: *rect, job: self.job, config: &self.settings.config };
            log::info!("tray: screen {}: showing {}", i + 1, describe(Some(show)));
            match Slot::new(&start, show) {
                Ok(mut slot) => {
                    if let Some(old) = old {
                        slot.begin_behind(old);
                    }
                    self.slots[i] = Some(slot)
                }
                Err(e) => {
                    log::warn!("screen {}: {e:#}", i + 1);
                    self.failed.insert(i, (show.clone(), Instant::now()));
                }
            }
        }
        let config = &self.settings.config;
        let locked = config.pause_on_lock && locked();
        let why = if locked {
            Some(Why::Locked)
        } else if paused_by_user {
            Some(Why::User)
        } else if crate::programs::pausing().is_some() {
            Some(Why::Program)
        } else if config.pause_on_battery && on_battery() {
            Some(Why::Battery)
        } else {
            None
        };
        if why != self.why {
            match why {
                Some(why) => log::info!("tray: every wallpaper pauses: {}", why.text()),
                None => log::info!("tray: the wallpapers go on"),
            }
            self.why = why;
        }
        let everywhere = why.is_some();
        // For checking wallpapers behind windows: WALLKILN_KEEP_PLAYING=1 never pauses for a covering window.
        let keep_playing = std::env::var_os("WALLKILN_KEEP_PLAYING").is_some_and(|v| v == "1");
        let covering = if keep_playing { vec![false; monitors.len()] } else { covered(&monitors) };
        let mut screens = Vec::new();
        for (slot, covered) in self.slots.iter_mut().zip(covering) {
            let mut page = None;
            if let Some(slot) = slot {
                slot.pause(everywhere || covered, covered || locked);
                // A page paused in view is not asleep: its timers might still play something.
                let silent = matches!(slot.view, View::Web(_)) && (everywhere || covered);
                slot.mute(!config.sound || silent);
                if let (View::Web(_), Show::Page { page: file, .. }) = (&slot.view, &slot.show) {
                    page = Some((file.clone(), !config.sound || everywhere || covered));
                }
            }
            screens.push(page);
        }
        self.playing_music = heard(&screens, &self.playing_music);
        for (slot, leads) in self.slots.iter_mut().zip(&self.playing_music) {
            if let Some(View::Web(web)) = slot.as_mut().map(|s| &mut s.view) {
                web.lead(*leads);
            }
        }
    }

    fn tick(&mut self) {
        let now = Instant::now();
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if slot.as_mut().is_some_and(|s| !s.tick(now)) {
                log::warn!("screen {}: the page stopped; it starts again", i + 1);
                *slot = None;
                crate::win_web::forget_environment();
            }
        }
        self.feed_audio(now);
        self.feed_media(now);
        self.feed_system(now);
    }

    /// Tell pages that listen how busy the computer is, when there are new numbers.
    fn feed_system(&mut self, now: Instant) {
        if now < self.load_fed + Duration::from_millis(500) {
            return;
        }
        self.load_fed = now;
        let listening = self.slots.iter().flatten().any(|s| matches!(&s.view, View::Web(w) if w.wants_system()));
        if !listening {
            if self.load.is_some() && now > self.load_heard + Duration::from_secs(10) {
                self.load = None;
            }
            return;
        }
        self.load_heard = now;
        let Some((read, value)) = self.load.get_or_insert_with(crate::system::Load::start).now() else { return };
        for slot in self.slots.iter_mut().flatten() {
            if let View::Web(web) = &mut slot.view {
                if web.wants_system() && web.system_read != Some(read) {
                    web.feed_system(&value);
                    web.system_read = Some(read);
                }
            }
        }
    }

    /// Tell pages with media listeners what plays: everything when it changed,
    /// else where the track is, once a second.
    fn feed_media(&mut self, now: Instant) {
        if now < self.media_fed + Duration::from_millis(1000) {
            return;
        }
        self.media_fed = now;
        let listening = self.slots.iter().flatten().any(|s| matches!(&s.view, View::Web(w) if w.wants_media()));
        if !listening {
            if self.media.is_some() && now > self.media_heard + Duration::from_secs(10) {
                self.media = None;
            }
            return;
        }
        self.media_heard = now;
        let state = self.media.get_or_insert_with(crate::media::Media::start).now();
        for slot in self.slots.iter_mut().flatten() {
            if let View::Web(web) = &mut slot.view {
                if !web.wants_media() {
                    continue;
                }
                if web.media_version == Some(state.version) {
                    web.feed_media(&state.timeline());
                } else {
                    web.feed_media(&state.full());
                    web.media_version = Some(state.version);
                }
            }
        }
    }

    /// Give pages with an audio listener what the speakers play, 30 times a second.
    fn feed_audio(&mut self, now: Instant) {
        if now < self.fed + Duration::from_millis(33) {
            return;
        }
        self.fed = now;
        let listening: Vec<&crate::win_web::Web> = self
            .slots
            .iter()
            .flatten()
            .filter_map(|s| match &s.view {
                View::Web(web) if web.wants_audio() => Some(&**web),
                _ => None,
            })
            .collect();
        if listening.is_empty() {
            // Kept a while, so that a short pause does not restart the capture.
            if self.spectrum.is_some() && now > self.heard + Duration::from_secs(10) {
                self.spectrum = None;
            }
            return;
        }
        self.heard = now;
        if self.spectrum.is_none() {
            self.spectrum = crate::audio::Spectrum::start();
            if self.spectrum.is_none() {
                return;
            }
        }
        let Some(spectrum) = &self.spectrum else { return };
        let levels = crate::audio::for_pages(&spectrum.now());
        let mut text = String::with_capacity(levels.len() * 6 + 2);
        text.push('[');
        for (i, v) in levels.iter().enumerate() {
            if i > 0 {
                text.push(',');
            }
            text.push_str(&format!("{:.3}", v));
        }
        text.push(']');
        for web in listening {
            web.feed_audio(&text);
        }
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
    crate::win_web::init_thread();
    register_class();
    // Unpacked now, so that the first wallpaper does not wait for it.
    let _ = bundled("mpv");
    if let Some(shown) = shown_text() {
        std::thread::spawn(move || crate::storage::clear_leftovers(&shown));
    }

    let open = MenuItem::new(t!("Open WallKiln"), true, None);
    let pause = MenuItem::new(t!("Pause wallpapers"), true, None);
    let following = MenuItem::new(t!("Next wallpaper"), true, None);
    let quit = MenuItem::new(t!("Quit (stop wallpapers)"), true, None);
    let menu = Menu::new();
    menu.append_items(&[&open, &pause, &following, &PredefinedMenuItem::separator(), &quit])?;
    let mut builder = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("WallKiln");
    if let Some(icon) = icon() {
        builder = builder.with_icon(icon);
    }
    let tray = builder.build().context("creating the tray icon")?;
    // From now on there is an icon to take away before ending.
    QUIT_GENTLY.store(true, Ordering::Relaxed);
    watch_for_updates();

    let mut host = Host {
        job: job(),
        why: None,
        worker: None,
        slots: Vec::new(),
        stamp: None,
        failed: BTreeMap::new(),
        missing: Vec::new(),
        playing_music: Vec::new(),
        settings: Settings { stamp: None, config: Default::default() },
        spectrum: None,
        heard: Instant::now(),
        fed: Instant::now(),
        media: None,
        media_heard: Instant::now(),
        media_fed: Instant::now(),
        load: None,
        load_heard: Instant::now(),
        load_fed: Instant::now(),
    };
    let mut paused_by_user = false;
    let (mut on_battery, mut told_of_battery) = (false, false);
    let mut next = Instant::now();
    'run: while !QUIT.load(Ordering::Relaxed) {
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
                // Written to the settings, which `wallkiln pause` changes too.
                if let Err(e) = crate::playlist::set_paused(None) {
                    log::warn!("the pause was not changed: {e:#}");
                }
                next = Instant::now();
            } else if event.id == following.id() {
                // Not in this loop: a scene may take a while to render.
                std::thread::spawn(|| {
                    if let Err(e) = crate::playlist::next(None) {
                        log::warn!("playlist: {e:#}");
                    }
                });
            } else if event.id == quit.id() {
                break 'run;
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } = event {
                crate::desktop::open_window();
            }
        }
        if Instant::now() >= next {
            host.settings.refresh();
            if host.settings.config.paused != paused_by_user {
                paused_by_user = host.settings.config.paused;
                pause.set_text(if paused_by_user { t!("Resume wallpapers") } else { t!("Pause wallpapers") });
            }
            host.update(paused_by_user);
            let battery = host.why == Some(Why::Battery) && host.slots.iter().any(Option::is_some);
            if battery != on_battery {
                on_battery = battery;
                let tip = if battery { format!("WallKiln: {}", t!("Wallpapers are paused on battery")) } else { "WallKiln".to_owned() };
                if let Err(e) = tray.set_tooltip(Some(tip)) {
                    log::debug!("tooltip: {e}");
                }
                // Once is enough: the icon goes on saying it.
                if battery && !std::mem::replace(&mut told_of_battery, true) {
                    tell_of_battery();
                }
            }
            next = Instant::now() + Duration::from_millis(700);
        }
        host.tick();
        std::thread::sleep(Duration::from_millis(16));
    }
    // Wallpapers first (mpv, pages, programs and live scenes end with their
    // views), then the icon, which Windows would otherwise keep showing.
    drop(host);
    drop(tray);
    Ok(())
}

// ── News of a newer version ───────────────────────────────────────────────────

/// How Windows knows WallKiln in its notifications.
const NOTICE_APP: &str = "WallKiln.WallKiln";
const LOOK_EVERY: Duration = Duration::from_secs(60 * 60);

/// The last notification of each kind, kept so that a click still finds its handler.
static NOTICES: std::sync::Mutex<BTreeMap<&str, windows::UI::Notifications::ToastNotification>> = std::sync::Mutex::new(BTreeMap::new());

/// Say why the wallpapers stand still: it looks like a fault otherwise.
fn tell_of_battery() {
    std::thread::spawn(|| {
        // SAFETY: this thread's own COM, for the notification; never undone.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let told = toast(
            "battery",
            t!("Wallpapers are paused on battery"),
            t!("They go on when the charger is plugged in. To keep them playing, turn off Pause on battery in Settings."),
            crate::desktop::open_window,
        );
        if let Err(e) = told {
            log::warn!("no notification of the pause on battery: {e:#}");
        }
    });
}

/// While the tray runs, as Claude does: look for a newer WallKiln a minute
/// after it starts and then once an hour, download and check it in the
/// background, and then tell once, with a notification of Windows, that it is
/// ready. A click on it restarts WallKiln into the new version; without one it
/// goes in at the next login. *Settings → Look for updates* turns all this off.
fn watch_for_updates() {
    std::thread::spawn(|| {
        // SAFETY: this thread's own COM, for the notifications; never undone.
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        // Not among everything that starts at login.
        std::thread::sleep(Duration::from_secs(60));
        loop {
            if crate::gui::looks_for_updates() {
                let ready = match crate::update::newer() {
                    Ok(Some(release)) => crate::update::download(&release).map(|setup| Some((release.version, setup))),
                    Ok(None) => Ok(None),
                    Err(e) => Err(e),
                };
                match ready {
                    Ok(Some((version, setup))) => tell_once(&version, setup),
                    Ok(None) => {}
                    Err(e) => {
                        log::info!("no newer version now: {e:#}");
                        // GitHub may not answer: one downloaded before is still there.
                        if let Some((release, setup)) = crate::update::ready() {
                            tell_once(&release.version, setup);
                        }
                    }
                }
            }
            std::thread::sleep(LOOK_EVERY);
        }
    });
}

/// A notification that `version` is ready, unless one was shown for it before.
fn tell_once(version: &str, setup: PathBuf) {
    let Ok(cache) = crate::catalogue::cache() else { return };
    let told = cache.join("told-of-version.txt");
    if std::fs::read_to_string(&told).is_ok_and(|v| v.trim() == version) {
        return;
    }
    match notify(version, setup) {
        Ok(()) => {
            let _ = std::fs::write(&told, version);
        }
        Err(e) => log::warn!("no notification of WallKiln {version}: {e:#}"),
    }
}

fn notify(version: &str, setup: PathBuf) -> Result<()> {
    let title = tf!("WallKiln {version} is ready", version = version);
    toast("update", &title, t!("Click to restart WallKiln and update it."), move || {
        // Checked again: it may have been installed or changed since.
        match crate::update::ready() {
            Some((_, ready)) if ready == setup => {
                if let Err(e) = crate::update::start(&ready, crate::update::Then::Window) {
                    log::warn!("{e:#}");
                    open_window_to_update();
                }
            }
            _ => open_window_to_update(),
        }
    })
}

/// Show a notification of Windows; `clicked` runs when the user clicks it.
fn toast(kind: &'static str, title: &str, text: &str, clicked: impl Fn() + Send + 'static) -> Result<()> {
    use windows::core::HSTRING;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};
    name_for_notifications()?;
    let escape = |s: &str| s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let xml = format!(
        r#"<toast launch="{kind}"><visual><binding template="ToastGeneric"><text>{}</text><text>{}</text></binding></visual></toast>"#,
        escape(title),
        escape(text)
    );
    let document = XmlDocument::new()?;
    document.LoadXml(&HSTRING::from(xml))?;
    let toast = ToastNotification::CreateToastNotification(&document)?;
    toast.Activated(&TypedEventHandler::new(move |_, _| {
        clicked();
        Ok(())
    }))?;
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(NOTICE_APP))?.Show(&toast)?;
    NOTICES.lock().unwrap_or_else(|e| e.into_inner()).insert(kind, toast);
    Ok(())
}

/// The name and the picture Windows shows on WallKiln's notifications. A
/// program without a package of the Store gives them under its own key.
fn name_for_notifications() -> Result<()> {
    use windows_sys::Win32::System::Registry::*;
    let picture = run_dir().join("wallkiln-notification.png");
    if !picture.is_file() {
        std::fs::write(&picture, crate::desktop::ICON_64)?;
    }
    let key = wide(&format!(r"Software\Classes\AppUserModelId\{NOTICE_APP}"));
    for (name, value) in [("DisplayName", "WallKiln".to_owned()), ("IconUri", crate::plasma::plain(&picture).display().to_string())] {
        let (name, value) = (wide(name), wide(&value));
        // SAFETY: plain registry calls with null-terminated strings.
        let status = unsafe {
            RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32)
        };
        anyhow::ensure!(status == 0, "the registry refused WallKiln's name for notifications ({status})");
    }
    Ok(())
}

/// The window, asking whether to install the newer version.
fn open_window_to_update() {
    match std::process::Command::new(crate::desktop::executable()).args(["gui", "--update"]).spawn() {
        Ok(mut child) => {
            std::thread::spawn(move || child.wait());
        }
        Err(e) => log::warn!("cannot open the window: {e}"),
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

// ── Sound outputs ─────────────────────────────────────────────────────────────

/// Outputs mpv can play on, as its name and a description.
pub fn sound_outputs() -> Vec<(String, String)> {
    static FOUND: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();
    FOUND
        .get_or_init(|| {
            let Ok(out) = crate::desktop::tool("mpv").args(["--audio-device=help", "--no-config"]).output() else { return Vec::new() };
            parse_audio_devices(&String::from_utf8_lossy(&out.stdout))
        })
        .clone()
}

/// mpv lists devices as `  'wasapi/{id}' (Speakers (Realtek))`.
fn parse_audio_devices(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim();
            let rest = line.strip_prefix('\'')?;
            let (name, rest) = rest.split_once('\'')?;
            if name == "auto" {
                return None;
            }
            let rest = rest.trim();
            let description = rest.strip_prefix('(').and_then(|r| r.strip_suffix(')')).unwrap_or(rest).to_owned();
            Some((name.to_owned(), if description.is_empty() { name.to_owned() } else { description }))
        })
        .collect()
}

// ── Recycle Bin ───────────────────────────────────────────────────────────────

/// Move a file or folder to the Recycle Bin, without asking.
pub fn move_to_recycle_bin(path: &Path) -> Result<()> {
    use windows_sys::Win32::UI::Shell::*;
    let full = crate::plasma::plain(&path.canonicalize()?);
    // The list of paths ends with an empty one.
    let mut from: Vec<u16> = full.as_os_str().to_string_lossy().encode_utf16().collect();
    from.extend([0, 0]);
    // SAFETY: the struct points at the double-terminated buffer, which lives through the call.
    let result = unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = from.as_ptr();
        // Asks before anything that the bin cannot take would be deleted for good.
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING) as u16;
        let r = SHFileOperationW(&mut op);
        if op.fAnyOperationsAborted != 0 {
            -1
        } else {
            r
        }
    };
    anyhow::ensure!(result == 0, "Windows could not move it to the Recycle Bin (code {result})");
    Ok(())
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

/// The wallkiln.exe that Setup installed, as its uninstall entry records it
/// (the AppId in windows/installer/wallkiln.iss).
fn installed_exe() -> Option<PathBuf> {
    use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;
    const ENTRY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{5A0D4C0B-2B7E-4C0E-8C37-9E0B6C1F2D58}_is1";
    let exe = PathBuf::from(read_registry(HKEY_CURRENT_USER, ENTRY, "InstallLocation")?).join("wallkiln.exe");
    exe.is_file().then_some(exe)
}

/// A Start menu shortcut, which also makes pinning to the taskbar possible.
pub fn install_launcher() -> Result<()> {
    let exe = crate::plasma::plain(&crate::desktop::executable());
    // A copy started from some other folder leaves the installed one its shortcut.
    if installed_exe().is_some_and(|i| !i.as_os_str().eq_ignore_ascii_case(exe.as_os_str())) {
        return Ok(());
    }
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

/// Of the screens with the same page one plays its music (Heard.js does the same
/// on Plasma): the one that did `before` while it can, else the first that is
/// neither silent nor paused. A screen is its page and whether it is silent.
fn heard(screens: &[Option<(PathBuf, bool)>], before: &[bool]) -> Vec<bool> {
    let chosen = |page: &PathBuf| {
        let same = || screens.iter().enumerate().filter_map(|(i, s)| s.as_ref().filter(|(p, _)| p == page).map(|(_, silent)| (i, *silent)));
        let mut able = same().filter(|(_, silent)| !silent).map(|(i, _)| i);
        let first = able.next();
        let still = first.into_iter().chain(able).find(|i| before.get(*i) == Some(&true));
        still.or(first).or_else(|| same().next().map(|(i, _)| i))
    };
    screens.iter().enumerate().map(|(i, s)| s.as_ref().is_some_and(|(page, _)| chosen(page) == Some(i))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_screen_plays_the_music_of_a_page() {
        let on = |page: &str, silent: bool| Some((PathBuf::from(page), silent));
        assert_eq!(heard(&[on("a", false), on("a", false), on("b", false), None], &[]), [true, false, true, false]);
        // Covered: the other one goes on, and keeps it when the first is seen again.
        assert_eq!(heard(&[on("a", true), on("a", false)], &[true, false]), [false, true]);
        assert_eq!(heard(&[on("a", false), on("a", false)], &[false, true]), [false, true]);
        assert_eq!(heard(&[on("a", true), on("a", true)], &[false, true]), [true, false]);
    }

    #[test]
    fn reads_what_earlier_versions_wrote() {
        let old: Shown = serde_json::from_str(r#"{"all": "C:\\a\\v.mp4", "screens": {"1": "C:\\b.png"}}"#).unwrap();
        assert_eq!(old.all, Some(Show::File(PathBuf::from(r"C:\a\v.mp4"))));
        assert_eq!(old.get(1), Some(&Show::File(PathBuf::from(r"C:\b.png"))));
        assert_eq!(old.get(0), old.all.as_ref());
    }

    #[test]
    fn pages_and_programs_survive_a_round_trip() {
        let shown = Shown {
            all: Some(Show::Page {
                page: "C:\\w\\index.html".into(),
                folders: vec!["C:\\w".into()],
                properties: "{}".into(),
                mouse: true,
                internet: false,
                scene: None,
            }),
            screens: [(2, Show::Program { program: "C:\\p\\sheep.exe".into() })].into(),
        };
        let back: Shown = serde_json::from_str(&serde_json::to_string(&shown).unwrap()).unwrap();
        assert_eq!(back.all, shown.all);
        assert_eq!(back.screens, shown.screens);
    }

    #[test]
    fn new_settings_keep_the_page() {
        let a =
            Show::Page { page: "p".into(), folders: vec!["f".into()], properties: "{}".into(), mouse: true, internet: false, scene: None };
        let b = Show::Page {
            page: "p".into(),
            folders: vec!["f".into()],
            properties: "{\"x\":1}".into(),
            mouse: true,
            internet: false,
            scene: None,
        };
        assert!(a.same_view(&b));
        assert!(!a.same_view(&Show::File("p".into())));
    }

    #[test]
    fn a_scene_is_drawn_live_until_its_video_is_made() {
        let scene = Path::new("C:\\scene");
        let video = |n: &str| Show::Scene { scene: scene.into(), file: n.into() };
        let other = Show::File("other.mp4".into());
        let mut shown = Shown { all: Some(video("a.mp4")), screens: [(1, other.clone())].into() };
        assert_eq!(shown.try_live(Path::new("C:\\else"), 1), Tried::NotShown);
        assert_eq!(shown.try_live(scene, 1), Tried::UntilRendered);
        let first = shown.all.clone().unwrap();
        assert_eq!(first.needed(), Path::new("a.mp4"));
        // Saved and read again it is the same; another change starts it over.
        let mut shown: Shown = serde_json::from_str(&serde_json::to_string(&shown).unwrap()).unwrap();
        assert!(first.same_view(shown.all.as_ref().unwrap()));
        assert_eq!(shown.try_live(scene, 2), Tried::UntilRendered);
        assert!(!first.same_view(shown.all.as_ref().unwrap()));
        shown.replace_scene(scene, &video("b.mp4"));
        assert_eq!((shown.all, shown.screens.remove(&1)), (Some(video("b.mp4")), Some(other)));
    }

    #[test]
    fn a_scene_that_is_always_live_stays_so() {
        let mut shown: Shown = serde_json::from_str(r#"{"all": {"live": "s", "video": "v.mp4"}, "screens": {}}"#).unwrap();
        assert_eq!(shown.try_live(Path::new("s"), 7), Tried::Live);
        assert_eq!(shown.all, Some(Show::Live { live: "s".into(), video: "v.mp4".into(), revision: 7, trying: false }));
    }

    #[test]
    fn lists_mpv_audio_devices() {
        let text = "List of detected audio devices:\n  'auto' (Autoselect device)\n  'wasapi/{0.0.0.00000000}.{abc}' (Speakers (Realtek(R) Audio))\n";
        assert_eq!(parse_audio_devices(text), [("wasapi/{0.0.0.00000000}.{abc}".to_owned(), "Speakers (Realtek(R) Audio)".to_owned())]);
    }
}
