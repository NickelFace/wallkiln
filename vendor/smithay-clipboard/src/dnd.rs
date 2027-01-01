//! Added by WallKiln: what is dragged over the program's window.
//!
//! The compositor may tell only the first data device of a program of a drag
//! (KWin does), and that is the one this crate makes for the clipboard. So
//! the drop has to be taken here.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

/// The only kind of data that is taken.
pub(crate) const URI_LIST: &str = "text/uri-list";
/// A list of thousands of files is still far smaller.
pub(crate) const LONGEST: usize = 1 << 20;

static WAKE: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
static OVER: AtomicBool = AtomicBool::new(false);
static DROPPED: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());

/// Take lists of files that are dragged over the program. `wake` is called when
/// something changes. Without this call a drag is left alone, as before.
pub fn watch(wake: impl Fn() + Send + Sync + 'static) {
    let _ = WAKE.set(Box::new(wake));
}

/// Whether files are held over the program.
pub fn over() -> bool {
    OVER.load(Ordering::Relaxed)
}

/// The `text/uri-list`s dropped since the last call.
pub fn take() -> Vec<Vec<u8>> {
    DROPPED.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default()
}

pub(crate) fn watched() -> bool {
    WAKE.get().is_some()
}

pub(crate) fn set_over(over: bool) {
    if OVER.swap(over, Ordering::Relaxed) != over {
        wake();
    }
}

pub(crate) fn dropped(list: Vec<u8>) {
    if let Ok(mut dropped) = DROPPED.lock() {
        dropped.push(list);
    }
    wake();
}

fn wake() {
    if let Some(wake) = WAKE.get() {
        wake();
    }
}
