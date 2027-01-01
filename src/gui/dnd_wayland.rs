// SPDX-FileCopyrightText: WallKiln Contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! dnd_wayland.rs — files dragged into the window on Wayland, which winit 0.30
//! does not take. egui's clipboard, a thread that has a data device there
//! already, hands them over (vendor/smithay-clipboard). On X11 it stays silent.

use eframe::egui;
use smithay_clipboard::dnd;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

pub fn watch(ctx: egui::Context) {
    dnd::watch(move || ctx.request_repaint());
}

pub fn over() -> bool {
    dnd::over()
}

pub fn dropped() -> Vec<PathBuf> {
    dnd::take().iter().flat_map(|list| files_of(list)).collect()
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
