//! Convert what is pending.
use crate::books::{self, Earlier, Results};
use crate::dest;
use crate::disk::{Code, Fault, Stamp, core_fault, fault};
use crate::job::{Entry, Finished, Job, Note, Notes, State, Way};
use crate::names;
use crate::pace::{Gate, Pace};
use crate::reach::{self, Open};
use crate::save::{self, Saved};
use crate::scan::{barred, error_code, fault_code};
use crate::{Control, lock};
use motion_core::{Error, Outcome};
use serde::Serialize;
use std::collections::VecDeque;
use std::ffi::{OsStr, OsString};
use std::fs::{FileTimes, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Why a run ended. After anything but `Finished` the rest is still pending and can go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stop {
    Finished,
    Paused,
    /// No space where the new files go.
    DiskFull,
    /// The new folder or its disk is gone.
    DestGone,
    /// The new folder cannot be made or written to.
    DestDenied,
    /// The originals' folder or its disk is gone.
    SourceGone,
    /// The originals are there, but nobody may look at them. That says nothing about them.
    SourceDenied,
    /// The new files are to be compared once more before their originals move, and nobody can read them now. That
    /// says nothing about them.
    DestUnread,
    /// The folder is there, but not the file in it that says what Photos has. Without that, Photos might get things
    /// twice.
    BookUnread,
    /// The user does not let this program into Photos.
    PhotosDenied,
    /// An original is not where it was, and it cannot be confirmed that it is in the trash. Nothing more is moved.
    Vanished,
    /// The program cannot write its own notes; going on without them could mean doing things twice.
    Journal,
    /// The user wanted to stop here for good, or to leave this batch, and that could not be noted. So it does not
    /// count, and the batch is still as it was.
    Unnoted,
}

/// What is being done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    #[default]
    Convert,
    /// Handing new Live Photos to Photos.
    Import,
    /// Checking new files again and moving their originals to the trash.
    Move,
}

/// Shown while running.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Live {
    pub done: u64,
    pub failed: u64,
    pub total: u64,
    pub bytes: u64,
    pub bytes_left: u64,
    /// The original being worked on.
    pub current: String,
    pub width: usize,
    pub ms: u64,
    pub phase: Phase,
    /// How far a phase after converting is.
    pub step: u64,
    pub steps: u64,
}

enum Trouble {
    One(Code, String),
    All(Stop),
}
use Trouble::{All, One};

struct Task {
    i: u32,
    e: Entry,
    file: PathBuf,
    movie: Option<PathBuf>,
    rel: PathBuf,
}
impl Task {
    fn size(&self) -> u64 {
        self.e.file.stamp.0 + self.e.movie.as_ref().map_or(0, |m| m.stamp.0)
    }
}

impl Job {
    /// Work until everything has been tried, something stops the whole batch, or `control` says stop. Files in
    /// progress are always finished. `told` is called a few times per second.
    pub fn run(&self, control: &Control, told: &mut dyn FnMut(&Live)) -> Stop {
        let _work = self.at_work(Some(control));
        // the files of one photo belong together, so all of it is one thing
        let Ok(_pen) = crate::pen() else {
            return Stop::Journal;
        };
        let began = Instant::now();
        let (to, source, d) = {
            let g = lock(&self.inner);
            let to = g.dests.last().cloned().unwrap_or_default();
            (to, g.source.clone(), g.dests.len().saturating_sub(1) as u16)
        };
        let todo: VecDeque<u32> = {
            let g = lock(&self.inner);
            let pending = (0..).zip(&g.entries);
            let pending = pending.filter(|(_, e)| e.state == State::Pending);
            // whatever may take minutes again comes when everything else is done
            let slow = lock(&self.slow);
            let (last, first): (Vec<u32>, _) =
                pending.map(|(i, _)| i).partition(|i| slow.contains(i));
            first.into_iter().chain(last).collect()
        };
        let start = self.tally();
        let mut turf = None;
        if !todo.is_empty() {
            self.wake();
            let beside = to.as_os_str().is_empty();
            let lands = match beside {
                true => self.roots(),
                false => vec![to.clone()],
            };
            turf = crate::halves::Turf::work(&lands, control);
            if turf.is_none() {
                return Stop::Paused;
            }
            let tidy = self.tidy();
            let resumed = lock(&self.inner).entries.iter().any(|e| {
                e.state == State::Done && e.dest == d && !e.cleared
                    || e.begun.as_ref().is_some_and(|b| b.1 == d)
            });
            // a folder that was there and is not any more has to be put back by the user
            // but whoever pauses while the disk is asked does not hear that it is gone
            let gone = || match control.stopped() {
                true => Stop::Paused,
                false => Stop::DestGone,
            };
            if resumed && !beside && !dest::is_marked(&to) {
                return gone();
            }
            if !beside && let Err(f) = dest::prepare(&to, &source) {
                return match f {
                    Fault::Full => Stop::DiskFull,
                    Fault::Missing | Fault::Silent => gone(),
                    _ => Stop::DestDenied,
                };
            }
            // The disk was away for a moment, and is there now. Once the work is finished, nobody would look any more.
            if !tidy {
                self.tidy();
            }
            // the others are not asked now: the user may have gone elsewhere because they do not answer
            lock(&self.gone).remove(&to);
        }
        let run = Run {
            job: self,
            results: Results::load(&to),
            to,
            d,
            control,
            gate: Gate::new(1),
            todo: Mutex::new(todo),
            later: Mutex::default(),
            away: AtomicBool::new(false),
            before: AtomicU64::new(u64::MAX),
            stop: Mutex::new(None),
            bytes: AtomicU64::new(0),
            done: AtomicU64::new(start.done),
            failed: AtomicU64::new(start.failed),
            current: Mutex::new(PathBuf::new()),
        };
        let us = reach::this();
        let mut pace = Pace::new(Instant::now());
        // so many threads do this, and the user is told how far it is
        let mut busy = |threads: usize, f: &(dyn Fn() + Sync)| {
            std::thread::scope(|s| {
                let work = || {
                    let _us = reach::join(us.clone());
                    f();
                };
                let workers: Vec<_> = (0..threads).map(|_| s.spawn(work)).collect();
                let over = || workers.iter().all(|w| w.is_finished());
                while !over() {
                    // told ten times a second, and at once when it is over
                    for _ in 0..20 {
                        if !over() {
                            std::thread::sleep(Duration::from_millis(5));
                        }
                    }
                    let bytes = run.bytes.load(Ordering::Relaxed);
                    if pace.tick(Instant::now(), bytes) {
                        run.gate.set(pace.width());
                    }
                    told(&Live {
                        done: run.done.load(Ordering::Relaxed),
                        failed: run.failed.load(Ordering::Relaxed),
                        total: start.total,
                        bytes,
                        bytes_left: start.bytes_left.saturating_sub(bytes),
                        current: crate::shown(&lock(&run.current)),
                        width: pace.width(),
                        ms: began.elapsed().as_millis() as u64,
                        ..Live::default()
                    });
                }
            })
        };
        loop {
            busy(Pace::most(), &|| run.work());
            if lock(&run.later).is_empty() || lock(&run.stop).is_some() || control.stopped() {
                break;
            }
            // nobody writes anything now
            busy(1, &|| run.settle());
            if lock(&run.todo).is_empty() {
                break;
            }
            run.gate.open();
        }
        // whatever held them may be done with them by now
        self.clean_parts(|_| !control.stopped());
        drop(turf);
        let away = run.away.load(Ordering::Relaxed);
        let stop = lock(&run.stop).or(away.then_some(Stop::SourceGone));
        let noted = self.ran(began.elapsed()).is_ok();
        match stop {
            Some(s) => s,
            None if self.tally().pending > 0 => Stop::Paused,
            None if noted => Stop::Finished,
            None => Stop::Journal,
        }
    }
}

struct Run<'a> {
    job: &'a Job,
    results: Results,
    to: PathBuf,
    d: u16,
    control: &'a Control,
    gate: Gate,
    todo: Mutex<VecDeque<u32>>,
    later: Mutex<Vec<Later>>,
    /// Some originals are on a disk that does not answer.
    away: AtomicBool,
    /// How far it was when it was settled last.
    before: AtomicU64,
    stop: Mutex<Option<Stop>>,
    bytes: AtomicU64,
    done: AtomicU64,
    failed: AtomicU64,
    current: Mutex<PathBuf>,
}

/// Its disk was given up. If it was this original that the system gave up on: what it said.
struct Later {
    i: u32,
    why: Option<String>,
}

impl Run<'_> {
    fn work(&self) {
        while let Some(_pass) = self.gate.enter() {
            let next = if self.control.stopped() {
                None
            } else {
                lock(&self.todo).pop_front()
            };
            let Some(t) = next.and_then(|i| self.task(i)) else {
                self.gate.close();
                return;
            };
            lock(&self.current).clone_from(&t.file);
            let size = t.size();
            let later = |why| lock(&self.later).push(Later { i: t.i, why });
            if self.silent(&t).is_some() {
                later(None);
                continue;
            }
            let began = Instant::now();
            reach::none_spared();
            let made = {
                let _off = reach::put_off();
                self.convert(&t)
            };
            let lost = reach::given_up(began);
            // what went wrong after that says nothing about this photo
            let unknown = || lost.is_some() || reach::spared() || self.silent(&t).is_some();
            if made.is_err() && unknown() {
                if lost.is_some() {
                    lock(&self.job.slow).insert(t.i);
                }
                let own = |p: &PathBuf| *p == t.file || Some(p) == t.movie.as_ref();
                // something else that it needs is known to be bad now, so it goes on as if that had failed at once
                later(lost.filter(|(p, _)| own(p)).map(|(_, why)| why));
                continue;
            }
            let written = match made {
                Ok((stem, made)) => {
                    self.done.fetch_add(1, Ordering::Relaxed);
                    self.job.finished(t.i, stem, self.d, made)
                }
                Err(One(code, detail)) => {
                    self.failed.fetch_add(1, Ordering::Relaxed);
                    self.job.failed(t.i, code, detail)
                }
                Err(All(s)) => {
                    self.halt(s);
                    return;
                }
            };
            self.bytes.fetch_add(size, Ordering::Relaxed);
            if written.is_err() {
                self.halt(Stop::Journal);
                return;
            }
        }
    }

    /// Everything that could be done is done, but for what is on disks that were given up. It may have been only one
    /// file that cannot be read: then its folder is there, that file has failed, and the others are done after all.
    fn settle(&self) {
        let later = std::mem::take(&mut *lock(&self.later));
        let roots = self.job.roots();
        let both = |r: &PathBuf| crate::ask::same_disk(r, &self.to);
        if !self.beside() && !roots.iter().any(both) && !reach::alive(&self.to) {
            // after a pause nobody was asked
            if self.control.stopped() {
                return;
            }
            return self.halt(Stop::DestGone);
        }
        let mut again = Vec::new();
        for l in later {
            let Some(t) = self.task(l.i) else { continue };
            let mut files = std::iter::once(&t.file).chain(&t.movie);
            if files.all(|f| reach::alive(reach::root_of(&roots, f))) {
                again.push((l, t.size()));
            } else if self.control.stopped() {
                return;
            } else {
                self.away.store(true, Ordering::Relaxed);
            }
        }
        if again.is_empty() || self.control.stopped() {
            return;
        }
        // everything answers, and still nothing came of it, and nothing new is known to be bad
        let now = self.done.load(Ordering::Relaxed) + self.failed.load(Ordering::Relaxed);
        let now = now + reach::bad();
        let same = self.before.swap(now, Ordering::Relaxed) == now;
        if same && again.iter().all(|(l, _)| l.why.is_none()) {
            return self.halt(Stop::DestGone);
        }
        // as after a crash; and it must know what was begun, also of those that have failed
        self.job.tidy();
        for (l, size) in again {
            let Some(why) = l.why else {
                lock(&self.todo).push_back(l.i);
                continue;
            };
            self.failed.fetch_add(1, Ordering::Relaxed);
            self.bytes.fetch_add(size, Ordering::Relaxed);
            if self.job.failed(l.i, Code::Other, why).is_err() {
                return self.halt(Stop::Journal);
            }
        }
    }

    /// No new folder: results go to where their originals are, and `Task::rel` is that whole path.
    fn beside(&self) -> bool {
        self.to.as_os_str().is_empty()
    }
    fn dest_there(&self) -> bool {
        self.beside() || dest::is_marked(&self.to)
    }

    fn may_write(&self) -> bool {
        crate::disk::writable(&self.to)
    }

    /// Has the system given up on a disk that this one needs? Then nothing more can be done, and nothing taken back.
    fn silent(&self, t: &Task) -> Option<Stop> {
        if !self.beside() && reach::silent(&self.to) {
            return Some(Stop::DestGone);
        }
        let mut files = std::iter::once(&t.file).chain(&t.movie);
        files.any(|f| reach::silent(f)).then_some(Stop::SourceGone)
    }

    fn halt(&self, s: Stop) {
        lock(&self.stop).get_or_insert(s);
        self.gate.close();
    }

    fn task(&self, i: u32) -> Option<Task> {
        let g = lock(&self.job.inner);
        let e = g.entries.get(i as usize)?.clone();
        Some(Task {
            i,
            file: g.path(&e.file),
            movie: e.movie.as_ref().map(|m| g.path(m)),
            rel: g.home(&e, self.beside()),
            e,
        })
    }

    /// Is the original still the file that was looked at, and readable?
    fn check(&self, path: &Path, want: Stamp) -> Result<(), Trouble> {
        // noted by an earlier version, which did not look at names
        if barred(path) {
            return Err(One(Code::BadEnding, String::new()));
        }
        let bad = |e: std::io::Error| self.source_trouble(path, fault(&e), e.to_string());
        let m = reach::meta(path).map_err(bad)?;
        if Stamp::of(&m) != want || !m.is_file() {
            return Err(One(Code::Changed, String::new()));
        }
        let mut one = [0];
        Open::old(path)
            .and_then(|mut f| f.read(&mut one))
            .map_err(bad)?;
        Ok(())
    }

    fn source_trouble(&self, path: &Path, f: Fault, detail: String) -> Trouble {
        // nothing is known about it, and whether the disk is there is found out by others
        if f == Fault::Silent {
            return All(Stop::SourceGone);
        }
        // one missing file, or the whole disk?
        let mut roots = lock(&self.job.inner).roots.clone();
        roots.sort_by_key(|r| !path.starts_with(r));
        let there =
            |r: &PathBuf| !self.control.stopped() && !reach::silent(r) && reach::meta(r).is_ok();
        if f == Fault::Denied || roots.iter().any(there) {
            return One(fault_code(f), detail);
        }
        // whoever has paused does not wait for another disk: this one is looked at again
        All(match self.control.stopped() {
            true => Stop::Paused,
            false => Stop::SourceGone,
        })
    }

    fn unchanged(&self, t: &Task) -> Result<(), Trouble> {
        self.check(&t.file, t.e.file.stamp)?;
        match (&t.movie, &t.e.movie) {
            (Some(p), Some(m)) => self.check(p, m.stamp),
            _ => Ok(()),
        }
    }

    /// A problem with the new place. `Err(None)`: the name is the problem, a tamer one may work.
    fn dest_trouble(&self, f: Fault, detail: String) -> Result<Trouble, ()> {
        Ok(match f {
            Fault::Full => All(Stop::DiskFull),
            _ if !self.dest_there() => All(Stop::DestGone),
            Fault::TooLong => One(Code::TooLong, detail),
            Fault::BadName => return Err(()),
            // beside originals every folder has its own rules
            Fault::Denied if !self.beside() && !self.may_write() => All(Stop::DestDenied),
            Fault::Denied | Fault::Missing => One(Code::DestRefused, detail),
            Fault::Busy => One(Code::Busy, detail),
            Fault::Other | Fault::Silent => One(Code::Other, detail),
        })
    }

    fn convert(&self, t: &Task) -> Result<Finding, Trouble> {
        self.unchanged(t)?;
        if !self.dest_there() {
            return Err(All(Stop::DestGone));
        }
        let files = std::iter::once(&t.file).chain(&t.movie);
        let files: Vec<&Path> = files.map(PathBuf::as_path).collect();
        let from: std::io::Result<Vec<_>> = files.iter().map(|f| books::sum(f)).collect();
        let from = from.map_err(|e| self.source_trouble(&t.file, fault(&e), e.to_string()))?;
        let key = books::key(&from);
        let claim = self.results.claim(&key);
        // the other one may have waited for nothing
        if let Some(s) = self.silent(t) {
            return Err(All(s));
        }
        let place = |folder: &Path, stem: &OsStr| t.e.results(&self.to.join(folder), stem);
        // the same content has a result already, under whatever name
        let spoiled = match claim.found(&|m| place(&m.folder, &m.stem)) {
            Earlier::Good(m) => {
                let made = Finished {
                    folder: m.folder,
                    pair: m.pair,
                    known: !self.ours(t),
                    sums: m.sums,
                    from,
                    lost: m.lost,
                    // notes of an older version have no hints; those depend on the original alone
                    hints: if m.hints.is_empty() {
                        t.e.hints.clone()
                    } else {
                        m.hints
                    },
                };
                return Ok((m.stem, made));
            }
            Earlier::Spoiled(files) => files,
            Earlier::None => vec![],
        };
        if let Some(s) = self.silent(t) {
            return Err(All(s));
        }
        let (stem, mut made) = match self.attempt(t, false) {
            Err(None) => self.attempt(t, true).map_err(|e| {
                e.unwrap_or_else(|| One(Code::DestRefused, "name not accepted".into()))
            }),
            r => r.map_err(|e| e.unwrap_or(One(Code::Other, String::new()))),
        }?;
        made.from = from;
        claim.note(&stem, &made);
        // The spoiled ones stay where they are; this one has another name. Said once, for this batch.
        made.lost.extend(spoiled.iter().map(|f| Note {
            code: SPOILED.into(),
            detail: crate::shown(f),
            important: false,
        }));
        Ok((stem, made))
    }

    /// `Err(None)`: the new place does not take a name like this.
    fn attempt(&self, t: &Task, tame: bool) -> Result<Finding, Option<Trouble>> {
        let rel = if tame && !self.beside() {
            names::safe_path(&t.rel)
        } else {
            t.rel.clone()
        };
        let folder = self.to.join(&rel);
        let place = |f: Fault, m: String| self.dest_trouble(f, m).ok();
        // the originals' own folder is there, or something is wrong
        let made = if self.beside() {
            reach::first(&folder)
        } else {
            reach::make_in(&self.to, &folder)
        };
        if let Err(e) = made {
            return Err(place(fault(&e), e.to_string()));
        }
        let fit = |s: &OsStr| {
            if tame {
                names::safe(s)
            } else {
                s.to_os_string()
            }
        };
        let there = |f: &PathBuf| reach::meta(f).is_ok();
        let is_file = |f: &PathBuf| reach::is_file(f);
        // Results without a line in the book, as after a crash or if it was deleted: compared byte for byte.
        // Beside originals, also under the name that this program gives in its other language.
        let plain = lock(&self.job.inner).bases(&t.e);
        for plain in plain {
            for n in 1.. {
                let stem = fit(&names::numbered(&plain, n));
                let files = t.e.results(&folder, &stem);
                if !files.iter().any(there) {
                    break;
                }
                // With only half of a pair, the name was somebody else's, and ours has a higher number.
                if !files.iter().all(is_file) {
                    continue;
                }
                if let Ok(s) = self.call(t, &files) {
                    return self.finish(t, &files, rel, stem, s);
                }
                if let Some(s) = self.silent(t) {
                    return Err(Some(All(s)));
                }
            }
        }
        let mut stem = fit(&t.e.stem);
        let mut n = 1;
        loop {
            let files = t.e.results(&folder, &stem);
            let fresh = files.iter().all(|f| reach::gone(f));
            if self.job.begin(t.i, stem.clone(), self.d, fresh).is_err() {
                return Err(Some(All(Stop::Journal)));
            }
            // the original was read, and what is written now would be somebody else's file the next time
            let _now = reach::at_once();
            match self.call(t, &files) {
                Ok(s) => return self.finish(t, &files, rel, stem, s),
                Err(Error::OutputExists) => {
                    // somebody else's file
                    let next = lock(&self.job.inner).rename(t.i, &mut n);
                    stem = fit(&next.ok_or(Some(One(Code::DestRefused, "no free name".into())))?);
                }
                Err(e) => return Err(self.explain(t, &e)),
            }
        }
    }

    /// Begun in this place before the program was killed: then a result that is there is this batch's own, and
    /// saying "converted before" would be wrong.
    fn ours(&self, t: &Task) -> bool {
        t.e.begun.as_ref().is_some_and(|b| b.1 == self.d)
    }

    fn finish(
        &self,
        t: &Task,
        files: &[PathBuf],
        folder: PathBuf,
        stem: OsString,
        saved: Saved,
    ) -> Result<Finding, Option<Trouble>> {
        // An original that changed meanwhile may be half old, half new in the result.
        if let Err(x) = self.unchanged(t) {
            if saved.outcome != Outcome::AlreadyDone {
                for f in files.iter().rev() {
                    let _ = reach::remove(f);
                }
            }
            return Err(Some(x));
        }
        // some network disks refuse; the files are complete all the same
        let dated: std::io::Result<Vec<()>> =
            files.iter().map(|f| same_time(f, t.e.file.stamp)).collect();
        // One of the last steps may not have been done, or not all of it: the next run looks at what is there.
        if let Some(s) = self.silent(t) {
            return Err(Some(All(s)));
        }
        let Notes { mut lost, hints } = saved.report.into();
        if let Err(e) = dated {
            lost.push(Note {
                code: FILE_DATE.into(),
                detail: e.to_string(),
                important: false,
            });
        }
        let made = Finished {
            folder,
            pair: saved.content_id,
            known: saved.outcome == Outcome::AlreadyDone && !self.ours(t),
            sums: saved.sums,
            from: vec![],
            lost,
            hints,
        };
        Ok((stem, made))
    }

    fn call(&self, t: &Task, files: &[PathBuf]) -> motion_core::Result<Saved> {
        let r = match (t.e.way, &t.movie, files) {
            (Some(Way::Iphone), _, [video, still]) => save::iphone(&t.file, [video, still]),
            (Some(Way::Samsung), Some(movie), [out]) => save::samsung(&t.file, movie, out),
            _ => Err(Error::NotMotionPhoto),
        };
        // noted before the photo is: nobody would look for them after that. If it cannot be, that cannot be either.
        let _ = self.job.parts(save::left(), vec![]);
        r
    }

    /// The converter does not say which side failed, so look.
    fn explain(&self, t: &Task, e: &Error) -> Option<Trouble> {
        if let Some(s) = self.silent(t) {
            return Some(All(s));
        }
        if let Err(x) = self.unchanged(t) {
            return Some(x);
        }
        match core_fault(e) {
            Some(f) => self.dest_trouble(f, e.to_string()).ok(),
            None => Some(One(error_code(e), e.to_string())),
        }
    }
}

/// Notes that are not from the converter: the date of the original could not be set, and …
pub const FILE_DATE: &str = "file_date";
/// … an earlier result of the same original is there, but its content is not what was written.
pub const SPOILED: &str = "earlier_spoiled";

/// Name of the result, and what is known about it.
type Finding = (OsString, Finished);

/// Give a new file the date of its original.
fn same_time(path: &Path, stamp: Stamp) -> std::io::Result<()> {
    let Some(t) = stamp.time() else { return Ok(()) };
    if reach::stat(path)?.modified().is_ok_and(|m| m == t) {
        return Ok(());
    }
    let f = Open::with(path, OpenOptions::new().write(true))?;
    f.ask("date", |f| f.set_times(FileTimes::new().set_modified(t)))
}

// Windows itself would not let the files be made this way
#[cfg(all(test, not(windows)))]
mod tests {
    use crate::disk::Code;
    use crate::scan::Windows;
    use crate::util::{play::*, samsung};
    use crate::{Control, Job, Stop};
    use std::fs;

    /// A batch that an earlier version began: names that Windows takes for others are in its notes as work to do.
    #[test]
    fn names_that_windows_takes_for_others_in_old_notes() {
        let windows = Windows::alone();
        let p = Place::new("old-ends");
        p.put("d/a.heic", &samsung(1));
        p.put("d./a.heic", &samsung(2));
        live(&p, "e./b", 3);
        // not barred on this system, as it was not on any before
        let j = p.job(trash());
        assert_eq!(j.tally().pending, 3);
        drop(j);
        windows.on();
        let j = Job::open(&p.state()).unwrap().unwrap();
        let bin = Bin::new(&p);
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        let bad = j.problems(&all(), 0, 9).rows;
        let bad: Vec<_> = bad.iter().map(|r| (&*r.name, r.code, r.retry)).collect();
        assert_eq!(
            bad,
            [
                ("a.heic", Code::BadEnding, false),
                ("b.HEIC", Code::BadEnding, false)
            ]
        );
        assert_eq!((j.tally().done, bin.names()), (1, vec!["a.heic".into()]));
        assert_eq!(p.originals(), ["d./a.heic", "e./b.HEIC", "e./b.MOV"]);
        assert_eq!(p.files(&p.out()), ["d/a.HEIC", "d/a.MOV"]);
        assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 0);
        drop(windows);
        assert!(fs::read(p.src.join("d./a.heic")).unwrap() == samsung(2));
    }
}
