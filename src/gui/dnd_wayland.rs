// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! dnd_wayland.rs — drag and drop into the window on Wayland, which winit 0.30
//! does not do.
//!
//! A second event queue on the window's own connection has its own data device:
//! the compositor tells it of what is dragged over any surface of the program,
//! and there is only the window. The same way the clipboard of egui works.
//! Nothing here may break the protocol: an error would end the whole window.

use eframe::egui;
use raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use std::io::Read;
use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{self, DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::{wl_registry, wl_seat};
use wayland_client::{event_created_child, Connection, Dispatch, Proxy, QueueHandle, WEnum};

const URI_LIST: &str = "text/uri-list";
/// A list of thousands of files is still far smaller.
const LONGEST: u64 = 1 << 20;
/// How long the program that is dragged from may take to hand the list over.
const PATIENCE: Duration = Duration::from_secs(5);

#[derive(Default)]
struct Shared {
    over: AtomicBool,
    stop: AtomicBool,
    dropped: Mutex<Vec<PathBuf>>,
}

/// The thread that listens; it ends when this is dropped.
pub struct Watch {
    shared: Arc<Shared>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Watch {
    /// `None` when the window is not a Wayland one.
    pub fn start(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let RawDisplayHandle::Wayland(handle) = cc.display_handle().ok()?.as_raw() else { return None };
        // SAFETY: the display of the window, which lives until the window has
        // gone; the thread is joined before that (`Drops::stop` on exit).
        let backend = unsafe { wayland_backend::client::Backend::from_foreign_display(handle.display.as_ptr().cast()) };
        let connection = Connection::from_backend(backend);
        let shared = Arc::new(Shared::default());
        let (theirs, ctx) = (shared.clone(), cc.egui_ctx.clone());
        let thread = std::thread::Builder::new().name("drag-and-drop".into()).spawn(move || {
            if let Err(e) = listen(&connection, theirs, &ctx) {
                log::warn!("files cannot be dragged into the window: {e:#}");
            }
        });
        Some(Self { shared, thread: Some(thread.ok()?) })
    }

    pub fn over(&self) -> bool {
        self.shared.over.load(Ordering::Relaxed)
    }

    pub fn dropped(&self) -> Vec<PathBuf> {
        self.shared.dropped.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default()
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct State {
    shared: Arc<Shared>,
    ctx: egui::Context,
    connection: Connection,
    /// What is held over the window now, when it is files.
    held: Option<WlDataOffer>,
}

/// What an offer has said about itself.
#[derive(Default)]
struct Offer {
    files: AtomicBool,
    /// The compositor chose an action: only then may the offer be finished.
    agreed: AtomicBool,
}

fn listen(connection: &Connection, shared: Arc<Shared>, ctx: &egui::Context) -> anyhow::Result<()> {
    let (globals, mut queue) = registry_queue_init::<State>(connection)?;
    let handle = queue.handle();
    // Version 3 has the actions of a drag.
    let manager: WlDataDeviceManager = globals.bind(&handle, 1..=3, ())?;
    let seats: Vec<wl_seat::WlSeat> = globals.contents().with_list(|all| {
        all.iter()
            .filter(|g| g.interface == wl_seat::WlSeat::interface().name)
            .map(|g| globals.registry().bind(g.name, 1, &handle, ()))
            .collect()
    });
    let _devices: Vec<WlDataDevice> = seats.iter().map(|seat| manager.get_data_device(seat, &handle, ())).collect();
    let mut state = State { shared, ctx: ctx.clone(), connection: connection.clone(), held: None };
    while !state.shared.stop.load(Ordering::Relaxed) {
        queue.dispatch_pending(&mut state)?;
        connection.flush()?;
        // The window reads the same connection: wait with a limit, to see `stop`.
        let Some(guard) = queue.prepare_read() else { continue };
        if readable(guard.connection_fd().as_raw_fd(), Duration::from_millis(100)) {
            // "Would block" when the window read it first.
            let _ = guard.read();
        }
    }
    Ok(())
}

fn readable(fd: i32, wait: Duration) -> bool {
    let mut poll = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
    // SAFETY: one record, which lives over the call.
    unsafe { libc::poll(&mut poll, 1, wait.as_millis() as i32) > 0 }
}

/// Ask for the list of files and read it.
fn receive(connection: &Connection, offer: &WlDataOffer) -> Option<Vec<u8>> {
    let mut ends = [0; 2];
    // SAFETY: room for the two descriptors, which are owned right after.
    if unsafe { libc::pipe2(ends.as_mut_ptr(), libc::O_CLOEXEC) } != 0 {
        return None;
    }
    // SAFETY: both were just made and belong to nobody else.
    let (read, write) = unsafe { (std::fs::File::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) };
    offer.receive(URI_LIST.to_owned(), write.as_fd());
    connection.flush().ok()?;
    drop(write);
    let mut all = Vec::new();
    let mut read = read.take(LONGEST);
    let since = Instant::now();
    let mut part = [0; 4096];
    loop {
        let left = PATIENCE.checked_sub(since.elapsed())?;
        if !readable(read.get_ref().as_raw_fd(), left) {
            return None;
        }
        match read.read(&mut part) {
            Ok(0) => return Some(all),
            Ok(n) => all.extend_from_slice(&part[..n]),
            Err(_) => return None,
        }
    }
}

/// The files of a `text/uri-list`: lines of addresses, `#` starting a remark.
/// What is not a file of this computer is left out.
fn files_of(list: &[u8]) -> Vec<PathBuf> {
    list.split(|&b| b == b'\n')
        .filter_map(|line| {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let rest = line.strip_prefix(b"file://")?;
            let rest = rest.strip_prefix(b"localhost").unwrap_or(rest);
            // Another computer's file names itself before the first slash.
            if !rest.starts_with(b"/") {
                return None;
            }
            let mut path = Vec::with_capacity(rest.len());
            let mut i = 0;
            while i < rest.len() {
                let coded = (rest[i] == b'%').then(|| rest.get(i + 1..i + 3)).flatten();
                let coded = coded.and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
                path.push(coded.unwrap_or(rest[i]));
                i += if coded.is_some() { 3 } else { 1 };
            }
            Some(PathBuf::from(std::ffi::OsString::from_vec(path)))
        })
        .collect()
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(_: &mut Self, _: &wl_seat::WlSeat, _: wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: wl_data_device_manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataOffer, Offer> for State {
    fn event(_: &mut Self, _: &WlDataOffer, event: wl_data_offer::Event, offer: &Offer, _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_offer::Event::Offer { mime_type } if mime_type == URI_LIST => offer.files.store(true, Ordering::Relaxed),
            wl_data_offer::Event::Action { dnd_action } => {
                let agreed = matches!(dnd_action, WEnum::Value(action) if !action.is_empty());
                offer.agreed.store(agreed, Ordering::Relaxed);
            }
            _ => {}
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, Offer::default()),
    ]);

    fn event(state: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_device::Event::Enter { serial, id: Some(offer), .. } => {
                let files = offer.data::<Offer>().is_some_and(|o| o.files.load(Ordering::Relaxed));
                if !files {
                    offer.accept(serial, None);
                    offer.destroy();
                    return;
                }
                offer.accept(serial, Some(URI_LIST.to_owned()));
                if offer.version() >= 3 {
                    offer.set_actions(DndAction::Copy, DndAction::Copy);
                }
                state.held = Some(offer);
                state.shared.over.store(true, Ordering::Relaxed);
                state.ctx.request_repaint();
            }
            wl_data_device::Event::Leave => {
                if let Some(offer) = state.held.take() {
                    offer.destroy();
                }
                state.shared.over.store(false, Ordering::Relaxed);
                state.ctx.request_repaint();
            }
            wl_data_device::Event::Drop => {
                if let Some(offer) = state.held.take() {
                    if let Some(list) = receive(&state.connection, &offer) {
                        if let Ok(mut dropped) = state.shared.dropped.lock() {
                            dropped.extend(files_of(&list));
                        }
                        let agreed = offer.data::<Offer>().is_some_and(|o| o.agreed.load(Ordering::Relaxed));
                        if offer.version() >= 3 && agreed {
                            offer.finish();
                        }
                    }
                    offer.destroy();
                }
                state.shared.over.store(false, Ordering::Relaxed);
                state.ctx.request_repaint();
            }
            // The clipboard is egui's.
            wl_data_device::Event::Selection { id: Some(offer) } => offer.destroy(),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_of_this_computer_are_taken_from_a_list() {
        let list = b"# from a file manager\r\nfile:///home/me/My%20video%20%231.mp4\r\nfile://localhost/tmp/a.gif\r\n\
                     https://example.com/b.png\r\nfile://otherbox/c.png\r\nfile:///bad%zz\r\n";
        let files: Vec<PathBuf> = ["/home/me/My video #1.mp4", "/tmp/a.gif", "/bad%zz"].map(PathBuf::from).to_vec();
        assert_eq!(files_of(list), files);
    }
}
