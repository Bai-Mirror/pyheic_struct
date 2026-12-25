//! What happens after converting, and only then: hand new Live Photos to Photos, move originals to the trash,
//! clear out what was only made on the way to Photos.
//!
//! Every step is written down before it is taken and again when it is over, so that a program that was killed in
//! between finds out what happened instead of doing it twice. Nothing in here deletes an original: the only way
//! an original leaves its place is [`Trash::put`].
use crate::ask::same_disk;
use crate::books::{self, Again};
use crate::disk::{Fault, Stamp, fault};
use crate::job::{Entry, Fate, Job, Line, State};
use crate::plan::Where;
use crate::run::{Live, Phase, Stop};
use crate::{Control, dest, lock, reach, shown};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::Instant;

/// The Photos library, or something that stands in for it in tests.
pub trait Photos: Sync {
    /// May be asked before every batch; the system asks the user only once.
    fn allowed(&self, album: bool) -> bool;
    /// Both files as one Live Photo. When this returns `Ok`, the library has it.
    fn add(&self, photo: &Path, movie: &Path, album: Option<&str>) -> Result<(), String>;
}

/// The system's trash, or something that stands in for it in tests.
pub trait Trash: Sync {
    /// Files are about to be moved. What it remembers from earlier about how full it is does not count any more.
    fn begin(&self);
    /// Will the trash of their disk take these files, all of them, without deleting anything for good, neither
    /// them nor what is in it already? Anything but [`Room::Yes`] means that nothing is moved.
    fn room(&self, files: &[&Path]) -> Room;
    /// Move one there. [`NO_TRASH`] if it turns out that there is none. Returns where it is now, if the system
    /// says so. Neither answer is believed: what counts is where the file is afterwards.
    fn put(&self, file: &Path) -> Result<Option<PathBuf>, String>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Room {
    Yes,
    /// The disk has no trash.
    None,
    /// It is switched off, or how it is set cannot be told.
    Off,
    /// It would not fit, or push something else out.
    Full,
    /// The path of one of them is too long for it.
    Long,
}

/// See [`Trash::put`].
pub const NO_TRASH: &str = "no trash";

/// How handing over to Photos is going, or went.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Handed {
    pub running: bool,
    pub done: u64,
    pub total: u64,
    /// Photos did not take these.
    pub refused: u64,
    /// Not handed over, because the files are not what was written.
    pub spoiled: u64,
    /// `denied`, `notes` (nothing can be written down), `unread` (the new files cannot be read now), or what Photos
    /// said.
    pub error: Option<String>,
}

/// Why an original stayed although the user wanted it moved. Stable words, used by the windows. The first group
/// is known beforehand, the second is found out when its turn comes.
pub const STAYS: [&str; 24] = [
    "lost",
    "known",
    "shared",
    "unsure",
    "not_in_photos",
    "waiting",
    "stopped",
    "failed",
    // ----
    "changed",
    "gone",
    "unread",
    "no_trash",
    "refused",
    "split",
    "photos_before",
    "bin_off",
    "bin_full",
    "path_long",
    // its movie went, and then there was one again that is not the same file: nothing more is done to either
    "swapped",
    // it was not certain what had become of it, and then all of it was in its place again, with the same content
    "back",
    // its move was cut off, and all of it is in its place: it never went, or the user put it back
    "unclear",
    // nobody can say where these are, so they must never be counted as kept
    "vanished",
    "altered",
    "unseen",
];

pub(crate) const SWAPPED: &str = "swapped";
/// Not where it was, and not known to be in the trash.
pub(crate) const VANISHED: &str = "vanished";
/// The file in its place is not the one that was to be moved: it was edited, or it went and this is another one.
pub(crate) const ALTERED: &str = "altered";
/// The user did not want to wait until its place could be looked at again.
pub(crate) const UNSEEN: &str = "unseen";

/// All of it is where it was again, and what it was. It is not moved any more.
pub(crate) const BACK: &str = "back";
pub(crate) const SPLIT: &str = "split";
/// The program ended, or the disk was pulled out, while it was to go, and what was there then is in its place now. It
/// never went, or it went and the user put it back: that looks the same, so it stays.
const UNCLEAR: &str = "unclear";

/// So many results in a row that cannot be read are enough to leave the rest of that folder for later.
const ENOUGH: u32 = 3;

/// Is it open what became of the original? Once this has happened, the batch moves nothing more.
pub(crate) fn is_lost(why: &str) -> bool {
    matches!(why, VANISHED | ALTERED | UNSEEN)
}

/// One original file.
enum Now {
    Here,
    Gone,
    Changed,
    /// Its disk or folder is not there, which says nothing about the file.
    Away,
    /// It cannot be looked at, which says nothing about it either.
    Hidden,
}

fn now(p: &Path, want: Stamp) -> Now {
    match reach::meta(p) {
        Ok(m) if m.is_file() && Stamp::of(&m) == want => Now::Here,
        Ok(_) => Now::Changed,
        Err(e) if fault(&e) == Fault::Missing => {
            if p.parent().is_some_and(reach::is_dir) {
                Now::Gone
            } else {
                Now::Away
            }
        }
        Err(e) if fault(&e) == Fault::Silent => Now::Away,
        Err(_) => Now::Hidden,
    }
}

#[cfg(any(test, feature = "testing"))]
thread_local! {
    /// Called whenever a list looks at the place of an original, which may take long on a disk in the network.
    pub static LOOKING: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

/// A disk in the network may take long to answer: whoever looks at an original must not hold a lock.
fn looking() {
    #[cfg(any(test, feature = "testing"))]
    LOOKING.with_borrow(|h| {
        if let Some(h) = h {
            h()
        }
    });
}

/// Is the original where it was, just as it was? A disk in the network may take long to answer.
pub(crate) fn is_here(f: &File) -> bool {
    looking();
    matches!(now(&f.0, f.1), Now::Here)
}

/// The folder that hides this file: the last one on the way to it that can still be seen itself.
fn shut(f: &File) -> Option<PathBuf> {
    if !matches!(now(&f.0, f.1), Now::Hidden) {
        return None;
    }
    let mut on_the_way = f.0.ancestors().skip(1);
    on_the_way
        .find(|p| reach::meta(p).is_ok())
        .map(PathBuf::from)
}

/// Is the file really where the system says that it put it? macOS may not let this program look into the trash;
/// then the place that it named has to do.
fn landed(to: &Path, size: u64) -> bool {
    match reach::meta(to) {
        Ok(m) => m.is_file() && m.len() == size,
        Err(e) => e.kind() == std::io::ErrorKind::PermissionDenied,
    }
}

/// This new file cannot be read. Is it really gone, or does its disk just not say anything now?
pub(crate) fn is_gone(p: &Path, root: &Path, e: &std::io::Error) -> bool {
    let there = || match root.as_os_str().is_empty() {
        true => p.parent().is_some_and(reach::is_dir),
        false => dest::is_marked(root),
    };
    // looked at once more after that: the disk may just have come back
    let still = || reach::meta(p).is_err_and(|e| fault(&e) == Fault::Missing);
    fault(e) == Fault::Missing && there() && still()
}

/// Out of the trash again, to where it was. Never over another file.
fn put_back(from: &Path, to: &Path, want: Stamp) -> bool {
    if !reach::gone(to) {
        return false;
    }
    // Whatever the system says: what counts is where it is now. One look may fail for no good reason.
    let _ = reach::rename(from, to);
    (0..2).any(|_| matches!(now(to, want), Now::Here))
}

pub(crate) type File = (PathBuf, Stamp);

/// A folder that was renamed or deleted concerns only what was in it; without what the user chose, the whole disk
/// may be unplugged, and that says nothing.
fn seen(f: &File, roots: &[PathBuf]) -> Now {
    let root = |p: &Path| roots.iter().any(|r| p.starts_with(r) && reach::is_dir(r));
    match now(&f.0, f.1) {
        Now::Away if root(&f.0) => Now::Gone,
        n => n,
    }
}

/// How a move ended that was cut off, if that can be told already; not while the disk of what is left is away, or
/// something cannot be looked at. A file that is gone is only known to be in the trash if that was written down.
/// Another file in its place does not mean that it is still there.
fn ended(i: u32, e: &Entry, files: &[File], states: &[Now]) -> Option<Line> {
    if states.iter().any(|s| matches!(s, Now::Hidden)) {
        return None;
    }
    let unknown = |is: fn(&Now) -> bool| {
        let all = files.iter().zip(states).skip(e.went.len());
        let some = all.filter(|(_, s)| is(s)).map(|(f, _)| shown(&f.0));
        some.collect::<Vec<_>>().join("\n")
    };
    let gone = unknown(|s| matches!(s, Now::Gone));
    let other = unknown(|s| matches!(s, Now::Changed));
    for (why, detail) in [(VANISHED, gone), (ALTERED, other)] {
        if !detail.is_empty() {
            let why = why.into();
            return Some(Line::Stay { i, why, detail });
        }
    }
    let mut all = states.iter();
    all.all(|s| matches!(s, Now::Gone | Now::Changed))
        .then_some(Line::Moved { i })
}

/// What a look at originals found. A disk may take long to answer, so an earlier look can come to its end after a
/// later one; then [`Job::tell`] does not take it.
pub struct Look {
    turn: u64,
    seen: Vec<Seen>,
}

/// What is known now of an original of which it was not certain what had become of it.
struct Seen {
    i: u32,
    was: Fate,
    /// How many of its files had gone by then.
    went: usize,
    now: Line,
}

/// Has a new folder said what Photos has?
#[derive(Clone, Copy, PartialEq)]
enum Known {
    Told,
    /// The folder is there, but its book cannot be read.
    Book,
    Away,
}

impl Job {
    /// The folder itself comes first: if its disk does not answer, that is the only question that waits.
    fn ask(&self, folder: &Path) -> Known {
        let beside = folder.as_os_str().is_empty();
        if beside || reach::is_dir(folder) && self.learn(folder) {
            return Known::Told;
        }
        match dest::is_marked(folder) {
            true => Known::Book,
            false => Known::Away,
        }
    }

    /// Everything the user chose, from converting to the last original. Can be stopped and called again; it goes
    /// on where it was.
    pub fn work(
        &self,
        control: &Control,
        photos: &dyn Photos,
        trash: &dyn Trash,
        told: &mut dyn FnMut(&Live, &Handed),
    ) -> Stop {
        let Ok(_pen) = crate::pen() else {
            return Stop::Journal;
        };
        let _work = self.at_work(Some(control));
        let mut handed = Handed::default();
        let stop = self.run(control, &mut |l| told(l, &handed));
        if stop != Stop::Finished {
            return stop;
        }
        self.wake();
        let began = Instant::now();
        let t = self.tally();
        let mut live = Live {
            done: t.done,
            failed: t.failed,
            total: t.total,
            ..Live::default()
        };
        let mut stop = None;
        if self.plan().place == Where::Library {
            handed = self.hand_over(control, photos, &mut |h| {
                (live.phase, live.step, live.steps) = (Phase::Import, h.done, h.total);
                live.ms = began.elapsed().as_millis() as u64;
                told(&live, h);
            });
            stop = match handed.error.as_deref() {
                Some("denied") => Some(Stop::PhotosDenied),
                Some("notes") => Some(Stop::Journal),
                Some("unread") => Some(Stop::DestUnread),
                Some("book") => Some(Stop::BookUnread),
                _ if control.stopped() => Some(Stop::Paused),
                _ => None,
            };
        }
        if stop.is_none() && self.plan().trash {
            stop = self.move_originals(control, trash, &mut |step, steps, name| {
                (live.phase, live.step, live.steps) = (Phase::Move, step, steps);
                live.current = shown(name);
                live.ms = began.elapsed().as_millis() as u64;
                told(&live, &handed);
            });
        }
        told(&live, &handed);
        if stop.is_none() && self.clear_out().is_err() {
            stop = Some(Stop::Journal);
        }
        if self.ran(began.elapsed()).is_err() {
            stop = stop.or(Some(Stop::Journal));
        }
        stop.unwrap_or(Stop::Finished)
    }

    /// Give Photos what it has not got yet. One at a time, each written down before and after: a crash leaves at
    /// most one in doubt, and one that Photos refuses does not hold up the others.
    pub fn hand_over(
        &self,
        control: &Control,
        photos: &dyn Photos,
        told: &mut dyn FnMut(&Handed),
    ) -> Handed {
        let _work = self.at_work(Some(control));
        self.wake();
        let list = self.imports();
        // the same content may be in more than one place
        let mut copies: HashMap<&str, u32> = HashMap::new();
        // the new folders that may know whether Photos has it
        let mut places: HashMap<&str, Vec<&Path>> = HashMap::new();
        for x in &list {
            *copies.entry(&x.pair).or_default() += 1;
            let all = places.entry(&x.pair).or_default();
            if !all.contains(&x.root()) {
                all.push(x.root());
            }
        }
        let mut h = Handed {
            total: copies.len() as u64,
            ..Handed::default()
        };
        if list.is_empty() {
            return h;
        }
        let plan = self.plan();
        let Ok(_pen) = crate::pen() else {
            h.error = Some("notes".into());
            return h;
        };
        // an album is something the user chose for this way of saving, not for a click afterwards
        let album = plan.album.filter(|_| plan.place == Where::Library);
        let mut in_a_row = 0;
        // new folders that do not answer, and how many in each could not be read in a row
        let mut silent: HashMap<&Path, u32> = HashMap::new();
        // all new folders of this batch, and those that were asked what Photos has
        let dests = lock(&self.inner).dests.clone();
        let mut learned: HashMap<&Path, Known> = HashMap::new();
        // the first book that cannot be read although its folder is there
        let mut book = None;
        let mut seen: HashSet<&str> = HashSet::new();
        // what is still to come, because it could not be read
        let mut open: HashSet<&str> = HashSet::new();
        *lock(&self.shut) = None;
        'all: for x in &list {
            if control.stopped() {
                break;
            }
            if silent.get(x.root()).is_some_and(|n| *n >= ENOUGH) {
                if !seen.contains(&*x.pair) {
                    open.insert(&x.pair);
                }
                continue;
            }
            // The program's own book may have been lost, and then only the new folders know what Photos has. All with
            // this photo are asked, also if the first one cannot say it. The others may know it from another batch, but
            // nothing waits for them: those on another disk are only asked by [`Job::look_around`].
            let mine = places.get(&*x.pair).map_or(&[][..], Vec::as_slice);
            let others = dests.iter().map(PathBuf::as_path);
            let others = others.filter(|d| !mine.contains(d) && same_disk(d, x.root()));
            let mut mute = None;
            for (n, r) in mine.iter().copied().chain(others).enumerate() {
                if !learned.contains_key(r) {
                    if control.stopped() {
                        break 'all;
                    }
                    learned.insert(r, self.ask(r));
                }
                let known = learned
                    .get(r)
                    .filter(|k| n < mine.len() && **k != Known::Told);
                mute = mute.or(known.map(|k| (r, *k)));
            }
            let known = seen.contains(&*x.pair) || lock(&self.imported).knows(&x.pair);
            if known {
                open.remove(&*x.pair);
            }
            // Photos may have it already, and nobody can tell now
            if !known && let Some((r, why)) = mute {
                if why == Known::Book {
                    book = book.or_else(|| Some(r.join(books::IMPORTED)));
                } else {
                    let mut first = lock(&self.shut);
                    *first = first.take().or(Some(r.into()));
                }
                lock(&self.unread).insert(x.i);
                open.insert(&x.pair);
                continue;
            }
            if known || !x.may() {
                let n = copies.entry(&x.pair).or_default();
                *n = n.saturating_sub(1);
                if *n == 0 && !seen.contains(&*x.pair) {
                    h.total = h.total.saturating_sub(1);
                }
                continue;
            }
            if !h.running {
                if !photos.allowed(album.is_some()) {
                    h.error = Some("denied".into());
                    return h;
                }
                h.running = true;
            }
            told(&h);
            match x.again() {
                Again::Unread(p, e) if !is_gone(&p, x.root(), &e) => {
                    let mut first = lock(&self.shut);
                    *first = first.take().or(p.parent().map(PathBuf::from));
                    drop(first);
                    lock(&self.unread).insert(x.i);
                    open.insert(&x.pair);
                    let root = x.root();
                    let there = root.as_os_str().is_empty() || dest::is_marked(root);
                    let n = silent.entry(root).or_default();
                    *n = if there { *n + 1 } else { ENOUGH };
                    continue;
                }
                again => {
                    seen.insert(&x.pair);
                    open.remove(&*x.pair);
                    silent.remove(x.root());
                    lock(&self.unread).remove(&x.i);
                    h.done += 1;
                    if !matches!(again, Again::Same) {
                        h.spoiled += 1;
                        continue;
                    }
                }
            }
            // with the first line, a later run knows that it was this batch that asked
            if self.asking(x.i).is_err() || self.importing(x).is_err() {
                h.error = Some("notes".into());
                break;
            }
            let r = photos.add(&x.photo, &x.movie, album.as_deref());
            let noted = self.import_ended(x, r.is_ok());
            in_a_row = if r.is_ok() { 0 } else { in_a_row + 1 };
            if let Err(e) = r {
                h.refused += 1;
                h.error = Some(e);
            }
            if noted.is_err() {
                h.error = Some("notes".into());
            }
            // Photos is not taking anything at all
            if in_a_row >= 5 || noted.is_err() {
                break;
            }
        }
        // the others were not held up by it, but it is not over
        let noted = h.error.as_deref() != Some("notes");
        if !open.is_empty() && noted && !control.stopped() {
            // a folder that is away comes first: then nobody knows about the rest of it
            let mut shut = lock(&self.shut);
            let only = shut.is_none() && book.is_some();
            *shut = shut.take().or(book);
            h.error = Some(if only { "book" } else { "unread" }.into());
        }
        if !h.running {
            return h;
        }
        h.running = false;
        told(&h);
        h
    }

    /// Originals whose turn has come go to the trash, one photo after the other. `None`: all were looked at.
    fn move_originals(
        &self,
        control: &Control,
        trash: &dyn Trash,
        told: &mut dyn FnMut(u64, u64, &Path),
    ) -> Option<Stop> {
        self.moves(control, trash, false, told)
    }

    /// The user is done with this batch. If a move was cut off, it is written down how that ended. Nothing moves any
    /// more. False if the notes cannot be written: then it is still open.
    pub fn settle(&self, trash: &dyn Trash) -> bool {
        self.moves(&Control::default(), trash, true, &mut |_, _, _| {}) != Some(Stop::Journal)
    }

    /// The user is done with this batch: clean up after it. `Some(false)` if that showed that an original is not
    /// accounted for, or apart from its movie, which nobody has told the user yet. `None` if the notes cannot be
    /// written, so that this is still to be found out: then the batch must not be closed.
    pub fn let_go(&self, trash: &dyn Trash) -> Option<bool> {
        let bad = || {
            let t = self.tally();
            let by = |why: &str| t.stay_by.get(why).copied().unwrap_or(0);
            t.vanished + by(SPLIT) + by(SWAPPED)
        };
        let _work = self.at_work(None);
        self.recheck();
        let before = bad();
        self.tidy();
        // what could not be cleaned when that was tried does not have to be waited for now
        if !self.swept.load(Ordering::SeqCst) {
            self.sweep();
        }
        self.settle(trash).then(|| bad() == before)
    }

    /// After the program was killed: how did the move end that was going on? Only looks and writes that down;
    /// nothing is moved. What cannot be told yet (its disk is away) waits, and so does what still has a file in its
    /// place: it is said beforehand that it will stay, and that is written down when the user goes on or stops.
    pub fn check(&self) {
        self.tell(self.look_at_moves());
    }

    /// The first half of [`Job::check`], which may take long. Nothing is locked meanwhile, and nothing is noted.
    pub fn look_at_moves(&self) -> Look {
        let _work = self.at_work(None);
        let turn = self.turn();
        let (list, roots) = {
            let g = lock(&self.inner);
            let all = g.entries.iter().enumerate();
            let begun = all.filter(|(_, e)| e.fate == Fate::Moving);
            let begun: Vec<u32> = begun.map(|(i, _)| i as u32).collect();
            (begun, g.roots.clone())
        };
        let new = |i: u32| {
            let (e, files, _) = self.originals(i)?;
            let look = |f: &File| {
                looking();
                seen(f, &roots)
            };
            let states: Vec<Now> = files.iter().map(look).collect();
            let now = ended(i, &e, &files, &states)?;
            Some(Seen {
                i,
                was: e.fate,
                went: e.went.len(),
                now,
            })
        };
        let seen = list.into_iter().filter_map(new).collect();
        Look { turn, seen }
    }

    fn turn(&self) -> u64 {
        self.looks.fetch_add(1, Ordering::SeqCst) + 1
    }

    /// Originals that are not accounted for, or apart from their movie: the user may have put them back since.
    /// Only looks and reads; that may take long, and nothing is locked meanwhile. What is new has to be
    /// [told](Job::tell).
    pub fn look_again(&self) -> Look {
        let _work = self.at_work(None);
        let turn = self.turn();
        let (list, roots) = {
            let g = lock(&self.inner);
            let open = |e: &Entry| matches!(&e.fate, Fate::Stayed { why, .. } if is_lost(why) || why == SPLIT || why == SWAPPED);
            let list = g.entries.iter().enumerate().filter(|(_, e)| open(e));
            let list: Vec<u32> = list.map(|(i, _)| i as u32).collect();
            (list, g.roots.clone())
        };
        let new = |i: u32| {
            let (e, files, _) = self.originals(i)?;
            let (why, detail) = self.found_again(&e, &files, &roots)?;
            let (was, went) = (e.fate, e.went.len());
            let same =
                matches!(&was, Fate::Stayed { why: w, detail: d } if w == why && *d == detail);
            let why = why.into();
            (!same).then_some(Seen {
                i,
                was,
                went,
                now: Line::Stay { i, why, detail },
            })
        };
        let seen = list.into_iter().filter_map(new).collect();
        Look { turn, seen }
    }

    /// Writes down what a look found, unless a later one was told already, or something else has become of an
    /// original meanwhile. True if anything is different now.
    pub fn tell(&self, look: Look) -> bool {
        let mut told = lock(&self.told);
        if look.turn < *told {
            return false;
        }
        *told = look.turn;
        let mut any = false;
        for s in look.seen {
            let still = |e: &Entry| e.fate == s.was && e.went.len() == s.went;
            if lock(&self.inner)
                .entries
                .get(s.i as usize)
                .is_some_and(still)
            {
                any |= self.record(s.now).is_ok();
            }
        }
        any
    }

    /// Both at once, for whoever holds no lock.
    pub fn recheck(&self) -> bool {
        self.tell(self.look_again())
    }

    /// Why this original stays, by what is in its place now. `None`: that cannot be told, so what was said before
    /// has to do. It is back only if every file has the size, the date and the content that it had.
    fn found_again(
        &self,
        e: &Entry,
        files: &[File],
        roots: &[PathBuf],
    ) -> Option<(&'static str, String)> {
        let names = |is: &dyn Fn(usize) -> bool| {
            let some = files.iter().enumerate().filter(|(k, _)| is(*k));
            some.map(|(_, f)| shown(&f.0))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let look = |f: &File| {
            looking();
            seen(f, roots)
        };
        let states: Vec<Now> = files.iter().map(look).collect();
        if states.iter().any(|s| matches!(s, Now::Hidden | Now::Away)) {
            return None;
        }
        let is = |k: usize, f: fn(&Now) -> bool| states.get(k).is_some_and(f);
        let lost = matches!(&e.fate, Fate::Stayed { why, .. } if is_lost(why));
        // nobody knows where these went; what went before them is noted
        let unknown = |k: usize| k >= e.went.len();
        let gone = names(&|k| unknown(k) && is(k, |s| matches!(s, Now::Gone)));
        let other = names(&|k| unknown(k) && is(k, |s| matches!(s, Now::Changed)));
        let all = states.iter().all(|s| matches!(s, Now::Here));
        match (gone.is_empty(), other.is_empty()) {
            _ if !lost && !all => return None,
            (false, _) => return Some((VANISHED, gone)),
            (_, false) => return Some((ALTERED, other)),
            _ => {}
        }
        let here = |k: usize| is(k, |s| matches!(s, Now::Here));
        let same = self.same_content(e, files, &here)?;
        if !same.iter().all(|s| *s) {
            // the size and the date are as they were, but it is another file
            let other = |k: usize| same.get(k) == Some(&false);
            return lost.then(|| (ALTERED, names(&other)));
        }
        if all {
            return Some((BACK, String::new()));
        }
        let other = names(&|k| is(k, |s| matches!(s, Now::Changed)));
        Some(match other.is_empty() {
            true => (SPLIT, names(&here)),
            false => (SWAPPED, other),
        })
    }

    /// Reads the files that are there again: are they what was converted? `None` if that is not known, or they
    /// cannot be read.
    fn same_content(
        &self,
        e: &Entry,
        files: &[File],
        here: &dyn Fn(usize) -> bool,
    ) -> Option<Vec<bool>> {
        let read = |k: usize, f: &File| match here(k) {
            true => books::sum(&f.0).ok().map(Some),
            false => Some(None),
        };
        let sums: Option<Vec<Option<String>>> =
            files.iter().enumerate().map(|(k, f)| read(k, f)).collect();
        let sums = sums?;
        // it may have been written to while it was read
        let still = |(k, f): (usize, &File)| !here(k) || matches!(now(&f.0, f.1), Now::Here);
        if !files.iter().enumerate().all(still) {
            return None;
        }
        if e.from.len() == files.len() {
            // the photo is first there, and last here
            let pairs = sums.iter().zip(e.from.iter().rev());
            return Some(
                pairs
                    .map(|(s, w)| s.as_ref().is_none_or(|s| s == w))
                    .collect(),
            );
        }
        // Notes of 1.1.0 say nothing of it, but the book in the new folder does, for photo and movie together.
        let root = lock(&self.inner).dests.get(e.dest as usize)?.clone();
        let key = books::Results::load(&root).source(&e.made, &e.stem, &e.sums)?;
        let all: Option<Vec<String>> = sums.into_iter().rev().collect();
        (books::key(&all?) == key).then(|| vec![true; files.len()])
    }

    fn moves(
        &self,
        control: &Control,
        trash: &dyn Trash,
        only_torn: bool,
        told: &mut dyn FnMut(u64, u64, &Path),
    ) -> Option<Stop> {
        let (list, uses, roots) = {
            let g = lock(&self.inner);
            let books = lock(&self.imported);
            let lost = |e: &Entry| matches!(&e.fate, Fate::Stayed { why, .. } if is_lost(why));
            if !only_torn && g.entries.iter().any(lost) {
                return Some(Stop::Vanished);
            }
            let mut uses: HashMap<PathBuf, u32> = HashMap::new();
            for e in g.entries.iter().filter(|e| e.state != State::Fine) {
                for s in std::iter::once(&e.file).chain(&e.movie) {
                    *uses.entry(g.path(s)).or_default() += 1;
                }
            }
            let due = |e: &Entry| match only_torn {
                true => e.fate == Fate::Moving,
                false => g.stays(e, &books) == Some("waiting"),
            };
            let list = g.entries.iter().enumerate().filter(|(_, e)| due(e));
            // what is in the new folder of now comes first: the disk of another one may be why the user left it
            let now = g.dests.len().saturating_sub(1);
            let mut list: Vec<_> = list
                .map(|(i, e)| (e.dest as usize != now, i as u32))
                .collect();
            list.sort_unstable();
            (
                list.into_iter().map(|(_, i)| i).collect::<Vec<_>>(),
                uses,
                g.roots.clone(),
            )
        };
        let _work = self.at_work(Some(control));
        let all = list.len() as u64;
        // those that could not be read last time come last, so that they do not hold up the others for ever
        let mut list = list;
        {
            let last = lock(&self.unread);
            list.sort_by_key(|i| last.contains(i));
        }
        let mut away = None;
        // new folders that do not answer, and how many of the results in each could not be read in a row
        let mut silent: HashMap<u16, u32> = HashMap::new();
        *lock(&self.shut) = None;
        trash.begin();
        for (n, i) in list.into_iter().enumerate() {
            if control.stopped() {
                return Some(Stop::Paused);
            }
            let Some((e, files, made)) = self.originals(i) else {
                continue;
            };
            // every single one could take minutes until the system gives up
            if !only_torn && silent.get(&e.dest).is_some_and(|n| *n >= ENOUGH) {
                continue;
            }
            told(n as u64, all, files.first().map_or(Path::new(""), |f| &f.0));
            // Until it is noted how it ended. What was cut off is only looked at.
            let Ok(_pen) = (!only_torn).then(crate::pen).transpose() else {
                return Some(Stop::Journal);
            };
            let shared = files.iter().any(|f| uses.get(&f.0).is_some_and(|n| *n > 1));
            let moved = self.move_one(i, &e, &files, &made, shared, &roots, trash);
            if moved.as_ref().is_err_and(|s| *s == Stop::SourceDenied) {
                let shut = files.iter().find_map(shut);
                let mut first = lock(&self.shut);
                *first = first.take().or(shut);
            }
            let line = match moved {
                Ok(l) => l,
                // all of it is noted to have gone; that it cannot be looked at now does not make that uncertain
                Err(Stop::SourceGone | Stop::SourceDenied)
                    if only_torn && e.went.len() >= files.len() =>
                {
                    Line::Moved { i }
                }
                // nobody will come back to it when the disk is there again, so it must not count as kept
                Err(Stop::SourceGone | Stop::SourceDenied) if only_torn => {
                    let names = files.iter().skip(e.went.len()).map(|f| shown(&f.0));
                    Line::Stay {
                        i,
                        why: UNSEEN.into(),
                        detail: names.collect::<Vec<_>>().join("\n"),
                    }
                }
                // one of several disks may be unplugged; that does not hold up what is on the others
                Err(s @ (Stop::SourceGone | Stop::SourceDenied)) => {
                    away = away.or(Some(s));
                    continue;
                }
                Err(Stop::DestUnread) => {
                    away = away.or(Some(Stop::DestUnread));
                    lock(&self.unread).insert(i);
                    let n = silent.entry(e.dest).or_default();
                    let root = lock(&self.inner).dests.get(e.dest as usize).cloned();
                    let there = |r: PathBuf| r.as_os_str().is_empty() || dest::is_marked(&r);
                    *n = if root.is_some_and(there) {
                        *n + 1
                    } else {
                        ENOUGH
                    };
                    continue;
                }
                Err(s) => return Some(s),
            };
            silent.remove(&e.dest);
            lock(&self.unread).remove(&i);
            let lost = matches!(&line, Line::Stay { why, .. } if is_lost(why));
            if self.record(line).is_err() {
                return Some(Stop::Journal);
            }
            if lost && !only_torn {
                return Some(Stop::Vanished);
            }
        }
        away
    }

    fn originals(&self, i: u32) -> Option<(Entry, Vec<File>, Vec<PathBuf>)> {
        let g = lock(&self.inner);
        let e = g.entries.get(i as usize)?.clone();
        // The movie first: if anything goes wrong in between, the picture is still where the user knows it.
        let files = e.movie.iter().chain(std::iter::once(&e.file));
        let files = files.map(|s| (g.path(s), s.stamp)).collect();
        let made = match &e.pair {
            // Photos has said that it has it, and there may be no other files
            Some(p) if e.asked && lock(&self.imported).done.contains(p) => vec![],
            _ => e.results(&g.dests.get(e.dest as usize)?.join(&e.made), &e.stem),
        };
        Some((e, files, made))
    }

    /// The line that says how it ended.
    #[allow(clippy::too_many_arguments)]
    fn move_one(
        &self,
        i: u32,
        e: &Entry,
        files: &[File],
        made: &[PathBuf],
        shared: bool,
        roots: &[PathBuf],
        trash: &dyn Trash,
    ) -> Result<Line, Stop> {
        let stay = |why: &str, detail: String| {
            Ok(Line::Stay {
                i,
                why: why.into(),
                detail,
            })
        };
        let state = |f: &File| seen(f, roots);
        let states: Vec<Now> = files.iter().map(state).collect();
        let any = |f: fn(&Now) -> bool| states.iter().any(f);
        if any(|s| matches!(s, Now::Away)) {
            return Err(Stop::SourceGone);
        }
        if any(|s| matches!(s, Now::Hidden)) {
            return Err(Stop::SourceDenied);
        }
        let begun = e.fate == Fate::Moving;
        if begun && let Some(l) = ended(i, e, files, &states) {
            return Ok(l);
        }
        let with = |is: fn(&Now) -> bool| {
            let some = files.iter().zip(&states).filter(|(_, s)| is(s));
            some.map(|(f, _)| f).collect::<Vec<&File>>()
        };
        // what is changed now is known to have gone: the user may have put it back, and both go or none
        if begun && let Some(f) = with(|s| matches!(s, Now::Changed)).first() {
            return stay(SWAPPED, shown(&f.0));
        }
        // What was to go when it was cut off is in its place. It may have gone, and the user has put it back: then it
        // must not go again, and nothing tells that from one that never went. So it stays, whatever it was.
        if begun {
            let left = with(|s| matches!(s, Now::Here));
            if left.len() == files.len() {
                return stay(UNCLEAR, String::new());
            }
            let names = left.iter().map(|f| shown(&f.0));
            return stay(SPLIT, names.collect::<Vec<_>>().join("\n"));
        }
        let no = |why: &str| stay(why, String::new());
        if any(|s| matches!(s, Now::Gone)) {
            return no("gone");
        }
        if any(|s| matches!(s, Now::Changed)) {
            return no("changed");
        }
        if shared {
            return no("shared");
        }
        let first = files.first().map_or(Path::new(""), |f| &f.0);
        let room = || trash.room(&files.iter().map(|f| f.0.as_path()).collect::<Vec<_>>());
        match reach::other(first, 0, room, |r| *r != Room::Yes) {
            // it has not said anything about the trash
            None => return Err(Stop::SourceGone),
            Some(Room::Yes) => {}
            Some(Room::None) => return no("no_trash"),
            Some(Room::Off) => return no("bin_off"),
            Some(Room::Full) => return no("bin_full"),
            Some(Room::Long) => return no("path_long"),
        }
        // Read again from the first to the last byte, at the place where it is going to stay.
        let made: Vec<&Path> = made.iter().map(PathBuf::as_path).collect();
        if !made.is_empty() {
            match books::again(&made, &e.sums) {
                Again::Same => {}
                Again::Unread(p, x) => {
                    let root = lock(&self.inner).dests.get(e.dest as usize).cloned();
                    if is_gone(&p, &root.unwrap_or_default(), &x) {
                        return no("unread");
                    }
                    // nothing is noted: once it can be read, this one is compared, and moves only then
                    let mut first = lock(&self.shut);
                    *first = first.take().or(p.parent().map(PathBuf::from));
                    return Err(Stop::DestUnread);
                }
                Again::Other => return no("unread"),
            }
        }
        self.moving(i).map_err(|_| Stop::Journal)?;
        let mut gone: Vec<(&File, Option<PathBuf>)> = Vec::new();
        for f in files {
            // reading the results took a while
            let failed = match now(&f.0, f.1) {
                Now::Here => {
                    // on Windows, and between disks, the system copies it
                    let put = || trash.put(&f.0);
                    // it may have gone or not; when its disk is back, it will show
                    let Some(said) = reach::other(&f.0, 2 * f.1.0, put, Result::is_err) else {
                        return Err(Stop::SourceGone);
                    };
                    let after = state(f);
                    match said {
                        // somebody may have put something else in its place meanwhile
                        Ok(Some(to))
                            if !matches!(after, Now::Here)
                                && landed(&to, f.1.0)
                                && (!matches!(after, Now::Hidden) || reach::is_file(&to)) =>
                        {
                            self.went(i, &to).map_err(|_| Stop::Journal)?;
                            gone.push((f, Some(to)));
                            None
                        }
                        Err(why) if matches!(after, Now::Here) && why == NO_TRASH => {
                            Some(("no_trash", String::new()))
                        }
                        Err(why) if matches!(after, Now::Here) => Some(("refused", why)),
                        Ok(_) if matches!(after, Now::Here) => {
                            Some(("refused", "still there".into()))
                        }
                        // the disk was pulled out; when it is back, it will show
                        Err(_) if matches!(after, Now::Away) => return Err(Stop::SourceGone),
                        _ if matches!(after, Now::Hidden) => return Err(Stop::SourceDenied),
                        _ if matches!(after, Now::Changed) => return stay(ALTERED, shown(&f.0)),
                        // whatever it said: the file is not here, and nobody knows that it is there
                        _ => return stay(VANISHED, shown(&f.0)),
                    }
                }
                Now::Away => return Err(Stop::SourceGone),
                Now::Hidden => return Err(Stop::SourceDenied),
                Now::Gone | Now::Changed => Some(("changed", String::new())),
            };
            let Some((why, detail)) = failed else {
                continue;
            };
            // both or none: what has gone already comes back
            let mut back = gone.iter().rev();
            let back = back.all(|(f, to)| to.as_ref().is_some_and(|t| put_back(t, &f.0, f.1)));
            if back {
                return stay(why, detail);
            }
            // nobody can tell what is where; that is found out like after a crash
            if files.iter().any(|f| reach::silent(&f.0)) {
                return Err(Stop::SourceGone);
            }
            let went = |f: &File| gone.iter().any(|g| g.0.0 == f.0);
            let there = |f: &&File| match now(&f.0, f.1) {
                Now::Here => true,
                Now::Changed => !went(f),
                _ => false,
            };
            let names = files.iter().filter(there);
            let names = names.map(|f| shown(&f.0));
            return stay(SPLIT, names.collect::<Vec<_>>().join("\n"));
        }
        Ok(Line::Moved { i })
    }

    /// Files that were only made for Photos, and that Photos has. Files from earlier batches stay, and so does
    /// anything that is not exactly what the converter wrote.
    pub fn clear_out(&self) -> std::io::Result<()> {
        if self.plan().place != Where::Library {
            return Ok(());
        }
        let _work = self.at_work(None);
        let list: Vec<(u32, Entry, PathBuf)> = {
            let g = lock(&self.inner);
            let books = lock(&self.imported);
            let has = |e: &Entry| e.pair.as_ref().is_some_and(|p| books.done.contains(p));
            let all = g.entries.iter().enumerate();
            all.filter(|(_, e)| e.state == State::Done && !e.known && !e.cleared && has(e))
                .filter_map(|(i, e)| {
                    Some((i as u32, e.clone(), g.dests.get(e.dest as usize)?.clone()))
                })
                .collect()
        };
        let mut roots: Vec<PathBuf> = Vec::new();
        for (i, e, root) in list {
            if !dest::is_marked(&root) {
                continue;
            }
            let folder = root.join(&e.made);
            let files = e.results(&folder, &e.stem);
            // from last to first, so that a movie without its photo is the worst that is left
            for (f, s) in files.iter().zip(&e.sums).rev() {
                if books::intact(&[f], std::slice::from_ref(s))
                    && let Ok(_pen) = crate::pen()
                {
                    let _ = reach::remove(f);
                }
            }
            // if the whole folder is gone, its disk was pulled out, and that says nothing about them
            if !files.iter().all(|f| reach::gone(f)) || !dest::is_marked(&root) {
                continue;
            }
            let _pen = crate::pen()?;
            self.record(Line::Cleared { i })?;
            // only empty ones can be removed this way
            for p in folder
                .ancestors()
                .take_while(|p| *p != root && p.starts_with(&root))
            {
                if reach::remove_dir(p).is_err() {
                    break;
                }
            }
            if !roots.contains(&root) {
                roots.push(root);
            }
        }
        for r in roots {
            dest::remove_if_unused(&r);
        }
        self.see_gone();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::fs;

    /// The disk was away when the file was asked for, and is there again now.
    #[test]
    fn what_is_back_is_not_gone() {
        let root = std::env::temp_dir().join(format!("stillmoves-gone-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let f = root.join("a.MOV");
        let e = fs::symlink_metadata(&f).unwrap_err();
        assert!(is_gone(&f, Path::new(""), &e));
        fs::write(&f, b"a").unwrap();
        assert!(!is_gone(&f, Path::new(""), &e));
        // nothing says that the folder is the one that it was
        fs::remove_file(&f).unwrap();
        assert!(!is_gone(&f, &root, &e));
        fs::remove_dir_all(&root).unwrap();
    }
}
