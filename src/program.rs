//! Wallpapers that are Windows programs (`"type": "application"`, mostly Unity
//! builds). Wine runs the program on a hidden X server (Xvfb); its picture is
//! copied into the same shared frame file a live scene writes, and the mouse
//! over the wallpaper is played back to it with XTEST.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

/// What is missing to run Windows programs here, if anything.
pub fn missing() -> Option<&'static str> {
    if !crate::doctor::on_path("wine") {
        return Some("needs Wine (sudo apt install wine)");
    }
    if !crate::doctor::on_path("Xvfb") {
        return Some("needs Xvfb (sudo apt install xvfb)");
    }
    None
}

/// The program a wallpaper folder runs: its `file`, an .exe inside the folder.
pub fn program(folder: &Path) -> Option<PathBuf> {
    let project = crate::library::read_project(folder).ok()?;
    let file = project["file"].as_str()?;
    let exe = crate::library::inside(folder, file)?;
    exe.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")).then_some(exe)
}

/// Where Wine keeps the Windows that WallKiln's programs run in, apart from
/// the user's own ~/.wine.
fn prefix() -> Result<PathBuf> {
    Ok(dirs::data_dir().context("no data directory")?.join("wallkiln/wine"))
}

/// The size the program draws at: 16:9, the longer side from the settings.
fn size() -> (u16, u16) {
    let side = crate::animate::Quality::from_config().max_side.min(1920.0) as u16 & !1;
    (side, (side as u32 * 9 / 16) as u16 & !1)
}

/// Show the program in `folder` on the Plasma desktop. Until it draws, and
/// without the live module, the plugin shows a still of its preview.
pub fn apply_to_plasma(folder: &Path) -> Result<()> {
    if let Some(why) = missing() {
        anyhow::bail!("this wallpaper is a Windows program and {why}");
    }
    anyhow::ensure!(crate::plasma::is_plasma(), "Windows programs are shown only in KDE Plasma");
    anyhow::ensure!(crate::plasma::live_ready(), "Windows programs need the live module: run live/install.sh");
    if let Ok(true) = crate::plasma::use_live_module() {
        println!("Restart Plasma once to see it: systemctl --user restart plasma-plasmashell");
    }
    let (base, _) = crate::library::resolve_preset(folder);
    let still = still(&base)?;
    crate::plasma::apply_video(&still, None, None, Some(folder))?;
    Ok(())
}

/// Two seconds of video made from the preview picture, or black without one.
/// A clip of one frame plays black between its loops.
fn still(folder: &Path) -> Result<PathBuf> {
    let dir = dirs::data_dir().context("no data directory")?.join("wallkiln/programs");
    std::fs::create_dir_all(&dir)?;
    let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let out = dir.join(format!("{name}-2s.mp4"));
    if out.exists() {
        return Ok(out);
    }
    let preview =
        crate::library::read_project(folder).ok().and_then(|p| p["preview"].as_str().and_then(|f| crate::library::inside(folder, f)));
    let mut ffmpeg = crate::desktop::tool("ffmpeg");
    ffmpeg.args(["-loglevel", "error", "-y"]);
    match preview {
        Some(picture) => ffmpeg.args(["-loop", "1", "-i"]).arg(picture),
        None => ffmpeg.args(["-f", "lavfi", "-i", "color=black:s=1280x720"]),
    };
    let made =
        ffmpeg.args(["-t", "2", "-r", "10", "-an", "-pix_fmt", "yuv420p", "-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2"]).arg(&out).status();
    anyhow::ensure!(made.is_ok_and(|s| s.success()), "ffmpeg could not make a picture of the program");
    Ok(out)
}

/// A child process that is stopped when this is dropped.
struct Reaped(Child);

impl Drop for Reaped {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Run the program in `folder` and copy its picture into `out` until told to
/// stop, like `animate::live`.
pub fn live(folder: &Path, out: &Path) -> Result<()> {
    use crate::animate::shared;
    use std::os::unix::fs::FileExt;
    use std::os::unix::process::CommandExt;
    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{self, ConnectionExt as _};
    use x11rb::protocol::xtest::ConnectionExt as _;

    if let Some(why) = missing() {
        anyhow::bail!("this wallpaper is a Windows program and {why}");
    }
    let exe = program(folder).context("the wallpaper names no Windows program in its folder")?;
    let (w, h) = size();

    // The X server picks a free display and says which on its output.
    let mut xvfb = Command::new("Xvfb")
        .args(["-displayfd", "1", "-nolisten", "tcp", "-screen", "0", &format!("{w}x{h}x24")])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .context("cannot start Xvfb")?;
    let mut number = String::new();
    {
        use std::io::BufRead;
        let stdout = xvfb.stdout.take().context("no output from Xvfb")?;
        std::io::BufReader::new(stdout).read_line(&mut number)?;
    }
    let xvfb = Reaped(xvfb);
    let display = format!(":{}", number.trim());
    anyhow::ensure!(number.trim().parse::<u32>().is_ok(), "Xvfb did not start");

    let prefix = prefix()?;
    std::fs::create_dir_all(&prefix)?;
    // At most one core: rendered without a graphics card (llvmpipe) a program
    // takes every core it finds. Short periods keep its sound from stuttering.
    let mut wine = if crate::doctor::on_path("systemd-run") {
        let mut c = Command::new("systemd-run");
        c.args(["--user", "--scope", "--quiet", "-p", "CPUQuota=100%", "-p", "CPUQuotaPeriodSec=10ms", "wine"]);
        c
    } else {
        Command::new("wine")
    };
    // Direct3D through Vulkan: the graphics card draws even on a hidden X server,
    // where OpenGL would be drawn by the processor.
    if std::env::var_os("WINE_D3D_CONFIG").is_none() {
        wine.env("WINE_D3D_CONFIG", "renderer=vulkan");
    }
    wine.arg(&exe)
        .current_dir(exe.parent().unwrap_or(folder))
        .env("WINEPREFIX", &prefix)
        .env("DISPLAY", &display)
        .env("WINEDEBUG", "-all")
        // No Mono or Gecko installer when the prefix is made: nothing could click it.
        .env("WINEDLLOVERRIDES", "mscoree,mshtml=")
        .env_remove("WAYLAND_DISPLAY")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        // Its own group: pausing and stopping reach every process Wine starts.
        .process_group(0);
    if is_unity(&exe) {
        let (w, h) = (w.to_string(), h.to_string());
        wine.args(["-popupwindow", "-screen-fullscreen", "0", "-screen-width", &w, "-screen-height", &h]);
    }
    let mut running = Reaped(wine.spawn().context("cannot start Wine")?);
    let mut group = running.0.id() as i32;
    let signal = |group: i32, s: i32| unsafe {
        libc::kill(-group, s);
    };
    let mut restarts = 0u32;

    let (conn, screen) = x11rb::connect(Some(&display)).context("cannot reach the hidden X server")?;
    let root = conn.setup().roots[screen].root;
    let (w, h) = (conn.setup().roots[screen].width_in_pixels, conn.setup().roots[screen].height_in_pixels);

    let frame_len = w as u64 * h as u64 * 4;
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(out)
        .with_context(|| format!("creating {}", out.display()))?;
    file.set_len(shared::DATA_AT + 2 * frame_len)?;
    file.write_at(&(w as u32).to_le_bytes(), shared::WIDTH_AT)?;
    file.write_at(&(h as u32).to_le_bytes(), shared::HEIGHT_AT)?;
    file.write_at(&[(-1.0f32).to_le_bytes(), (-1.0f32).to_le_bytes()].concat(), shared::POINTER_AT)?;
    file.write_at(&shared::MAGIC.to_le_bytes(), shared::MAGIC_AT)?;

    let fps = crate::animate::Quality::from_config().fps;
    let step = std::time::Duration::from_secs_f32(1.0 / fps as f32);
    let parent = std::os::unix::process::parent_id();
    let mut px = vec![0u8; frame_len as usize];
    let (mut seq, mut word) = (0u64, [0u8; 4]);
    let (mut paused, mut clicks, mut last_at) = (false, None::<[u32; 2]>, None::<(i16, i16)>);
    let mut placed = std::time::Instant::now() - std::time::Duration::from_secs(10);
    let mut started = std::time::Instant::now();
    let result = (|| -> Result<()> {
        loop {
            let began = std::time::Instant::now();
            if std::os::unix::process::parent_id() != parent {
                return Ok(());
            }
            // A program that ends (it crashed, or was closed) is started again.
            if running.0.try_wait()?.is_some() {
                restarts += 1;
                anyhow::ensure!(restarts <= 5, "the program keeps ending");
                std::thread::sleep(std::time::Duration::from_secs(1));
                running = Reaped(wine.spawn().context("cannot start Wine")?);
                group = running.0.id() as i32;
                placed = std::time::Instant::now() - std::time::Duration::from_secs(10);
            } else if began.duration_since(started).as_secs() > 60 {
                restarts = 0;
                started = began;
            }
            file.read_exact_at(&mut word, shared::CONTROL_AT)?;
            match u32::from_le_bytes(word) {
                2 => return Ok(()),
                1 => {
                    if !paused {
                        signal(group, libc::SIGSTOP);
                        paused = true;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    continue;
                }
                _ if paused => {
                    signal(group, libc::SIGCONT);
                    paused = false;
                }
                _ => {}
            }
            // The program's windows open late and anywhere: put the largest over the screen.
            if placed.elapsed().as_secs() >= 2 {
                placed = std::time::Instant::now();
                fill_screen(&conn, root, w, h);
            }

            // The mouse, and the left button, as the viewer saw them.
            let mut xy = [0u8; 8];
            file.read_exact_at(&mut xy, shared::POINTER_AT)?;
            let (x, y) = (f32::from_le_bytes(xy[..4].try_into()?), f32::from_le_bytes(xy[4..].try_into()?));
            if x >= 0.0 && y >= 0.0 {
                let at = ((x.min(1.0) * (w - 1) as f32) as i16, (y.min(1.0) * (h - 1) as f32) as i16);
                if last_at != Some(at) {
                    conn.xtest_fake_input(xproto::MOTION_NOTIFY_EVENT, 0, 0, root, at.0, at.1, 0)?;
                    last_at = Some(at);
                }
            }
            let mut counts = [0u32; 2];
            for (count, at) in counts.iter_mut().zip([shared::PRESSES_AT, shared::RELEASES_AT]) {
                file.read_exact_at(&mut word, at)?;
                *count = u32::from_le_bytes(word);
            }
            let known = clicks.get_or_insert(counts);
            for down in crate::animate::presses(known, counts) {
                let kind = if down { xproto::BUTTON_PRESS_EVENT } else { xproto::BUTTON_RELEASE_EVENT };
                conn.xtest_fake_input(kind, 1, 0, root, 0, 0, 0)?;
            }
            conn.flush()?;

            let image = conn.get_image(xproto::ImageFormat::Z_PIXMAP, root, 0, 0, w, h, !0)?.reply()?;
            // 24-bit screens come as BGRX; the viewer wants RGBA.
            if image.data.len() == px.len() {
                for (to, from) in px.as_chunks_mut::<4>().0.iter_mut().zip(image.data.as_chunks::<4>().0) {
                    *to = [from[2], from[1], from[0], 255];
                }
            }
            // Until the program draws, its screen is black: the viewer keeps
            // showing the preview meanwhile.
            if seq == 0 && !px.as_chunks::<4>().0.iter().step_by(997).any(|p| p[0] > 8 || p[1] > 8 || p[2] > 8) {
                if let Some(rest) = step.checked_sub(began.elapsed()) {
                    std::thread::sleep(rest);
                }
                continue;
            }
            seq += 1;
            file.write_all_at(&px, shared::DATA_AT + (seq % 2) * frame_len)?;
            file.write_all_at(&seq.to_le_bytes(), shared::SEQ_AT)?;
            if let Some(rest) = step.checked_sub(began.elapsed()) {
                std::thread::sleep(rest);
            }
        }
    })();

    if paused {
        signal(group, libc::SIGCONT);
    }
    signal(group, libc::SIGTERM);
    drop(running);
    // Wine's server leaves by itself once its programs are gone. Killing it
    // would also end a program that another screen has just started.
    drop(xvfb);
    let _ = std::fs::remove_file(out);
    result
}

/// A Unity build: `<name>_Data` beside `<name>.exe`. It takes its window size
/// on the command line.
fn is_unity(exe: &Path) -> bool {
    let stem = exe.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    exe.with_file_name(format!("{stem}_Data")).is_dir()
}

/// Move the largest shown window to cover the whole screen. No window manager
/// runs on the hidden server to do it.
fn fill_screen(conn: &impl x11rb::connection::Connection, root: u32, w: u16, h: u16) {
    use x11rb::protocol::xproto::{ConfigureWindowAux, ConnectionExt as _, MapState};
    let Ok(Ok(tree)) = conn.query_tree(root).map(|c| c.reply()) else { return };
    let mut best: Option<(u32, u32, x11rb::protocol::xproto::GetGeometryReply)> = None;
    for &window in &tree.children {
        let shown = conn.get_window_attributes(window).ok().and_then(|c| c.reply().ok()).is_some_and(|a| a.map_state == MapState::VIEWABLE);
        let Some(g) = conn.get_geometry(window).ok().and_then(|c| c.reply().ok()) else { continue };
        let area = g.width as u32 * g.height as u32;
        if shown && area > 64 * 64 && best.is_none_or(|(a, ..)| area > a) {
            best = Some((area, window, g));
        }
    }
    if let Some((_, window, g)) = best {
        // Unity takes the mouse only while its window has the focus, which a
        // window manager would give it.
        let focus = conn.get_input_focus().ok().and_then(|c| c.reply().ok()).map(|f| f.focus);
        if focus != Some(window) {
            use x11rb::protocol::xproto::InputFocus;
            let _ = conn.set_input_focus(InputFocus::PARENT, window, x11rb::CURRENT_TIME);
        }
        if g.x != 0 || g.y != 0 || g.width != w || g.height != h {
            let aux = ConfigureWindowAux::new().x(0).y(0).width(w as u32).height(h as u32);
            let _ = conn.configure_window(window, &aux);
            let _ = conn.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_unity_build_is_told_apart() {
        let root = std::env::temp_dir().join(format!("wallkiln-program-{}", std::process::id()));
        std::fs::create_dir_all(root.join("sheep_Data")).unwrap();
        assert!(super::is_unity(&root.join("sheep.exe")));
        assert!(!super::is_unity(&root.join("other.exe")));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
