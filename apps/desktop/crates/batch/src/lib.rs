//! Everything the desktop program does with files: look through folders, pair Live Photos, convert, remember.
//!
//! Rules that hold everywhere in this crate:
//! - Originals are opened for reading only. They stay where they are, unless the user chose for this one batch
//!   that they go to the system's trash ([`Trash`]); then only those go whose new files were read again and found
//!   complete. No original is ever deleted or replaced.
//! - The only files ever deleted are ones this program has just made itself.
//! - Nothing is ever replaced; a taken name means another name.
//! - Whoever writes, moves or deletes has a [`pen`]; once the program ends there is none.
//! - Whatever happens to a file has a [`Code`], and every file is accounted for in the totals.
#![forbid(unsafe_code)]

mod after;
mod ask;
pub mod books;
pub mod dest;
mod disk;
mod halves;
mod job;
mod names;
mod pace;
mod pen;
mod plan;
mod reach;
mod run;
mod save;
mod scan;

// what the tests outside of this crate play with, under the name that they know
#[cfg(all(test, not(windows)))]
extern crate self as stillmoves_batch;
#[cfg(all(test, not(windows)))]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
#[path = "../tests/util/mod.rs"]
mod util;

#[cfg(any(test, feature = "testing"))]
pub use after::LOOKING;
pub use after::{Handed, Look, NO_TRASH, Photos, Room, STAYS, Trash};
#[cfg(any(test, feature = "testing"))]
pub use ask::{ASKED, DISKS, later};
pub use ask::{Quiet, Wait, quietly, still_waits, waits};
pub use disk::{Code, free_space};
pub use job::{
    Entry, Fate, Filter, HintRow, Import, Job, LossRow, Note, Page, Row, SkipRow, Src, State,
    StayRow, Tally, Way,
};
pub use pace::Pace;
pub use pen::{Pen, Reading, at_it, pen, pick_up, put_down, reading, stale};
pub use plan::{Plan, SUFFIXES, Where, Which};
#[cfg(any(test, feature = "testing"))]
pub use reach::{PLAYED, Play, UNSYNCED, as_windows};
pub use run::{Live, Phase, Stop};
pub use scan::{Counts, Found, Progress, ScanEnd, scan};

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// Lets another thread ask a scan or a conversion to stop. Files in progress are finished first.
#[derive(Debug, Default)]
pub struct Control(Arc<AtomicBool>);

impl Control {
    pub fn stop(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn clear(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
    pub fn stopped(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
    /// The very same one, for somebody else who has to know.
    pub(crate) fn again(&self) -> Self {
        Self(self.0.clone())
    }
}

/// A path for the eyes of the user or for another program, never to be opened by this one: see
/// [`stillmoves_trash::plain`].
pub fn shown(p: &std::path::Path) -> String {
    stillmoves_trash::plain(p).to_string_lossy().into_owned()
}

/// A lock that keeps working after a thread died while holding it.
pub(crate) fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
