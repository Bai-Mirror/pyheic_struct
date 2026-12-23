//! Everything the desktop program does with files: look through folders, pair Live Photos, convert, remember.
//!
//! Rules that hold everywhere in this crate:
//! - Originals are opened for reading only. The only files ever deleted are ones this program has just made
//!   itself, inside a folder that carries its own marker ([`dest::MARKER`]).
//! - Nothing is ever replaced; a taken name means another name.
//! - Whatever happens to a file has a [`Code`], and every file is accounted for in the totals.
#![forbid(unsafe_code)]

pub mod books;
pub mod dest;
mod disk;
mod job;
mod names;
mod pace;
mod run;
mod scan;

pub use disk::{Code, free_space};
pub use job::{
    Entry, Filter, HintRow, Import, Job, LossRow, Note, Page, Row, Src, State, Tally, Way,
};
pub use pace::Pace;
pub use run::{Live, Stop};
pub use scan::{Counts, Found, Progress, ScanEnd, scan};

use std::sync::atomic::{AtomicBool, Ordering};

/// Lets another thread ask a scan or a conversion to stop. Files in progress are finished first.
#[derive(Debug, Default)]
pub struct Control(AtomicBool);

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
}

/// A lock that keeps working after a thread died while holding it.
pub(crate) fn lock<T>(m: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}
