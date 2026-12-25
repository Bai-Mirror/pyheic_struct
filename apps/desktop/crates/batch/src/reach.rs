//! One question to a disk at a time. A network folder that is not there any more takes the system minutes to give up,
//! for every single question. So once it has given up on one, that disk is not asked again before the work that
//! needs it has ended: whatever would have asked fails at once, as [`Fault::Silent`](crate::disk::Fault).
//!
//! What was asked last may have been done all the same, only the answer got lost. So a failure of that kind says
//! nothing about files: they are neither there nor gone, neither made nor moved.
use crate::ask::{asking, near, same_disk, taking};
use crate::{Control, lock};
use std::cell::RefCell;
use std::ffi::OsString;
use std::fs::{self, Metadata, OpenOptions};
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Whoever fails after so long was not refused: nobody has answered. A disk that has to wake up needs less.
const GIVES_UP: Duration = Duration::from_secs(20);
/// What begins so soon after something else has ended was not asked for by the user in between.
const JUST_NOW: Duration = Duration::from_secs(1);

/// Files that the system has given up on, and when.
type Lost = Mutex<Vec<(PathBuf, Instant)>>;
/// Of a batch: what came out last. The next step begins with it if it follows at once.
pub(crate) type Lately = Arc<Lost>;

/// What one piece of work has found out, for all of its threads.
#[derive(Default)]
pub(crate) struct Found {
    lost: Lost,
    lately: Lately,
    /// Folders whose disk was asked once more, in vain. Locked while one is asked: nobody else has to wait as well.
    dead: Mutex<Vec<PathBuf>>,
}
thread_local! {
    static WORK: RefCell<Option<Arc<Found>>> = const { RefCell::new(None) };
    /// The last file that the system gave up on for this very thread, when, and what it said.
    static MINE: RefCell<Option<(PathBuf, Instant, String)>> = const { RefCell::new(None) };
    /// The last one that this thread did not ask about, because its disk was given up.
    static SPARED: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

/// As long as this lives, this thread asks no disk again that was given up.
#[must_use]
pub(crate) struct Work(Option<Arc<Found>>);
impl Drop for Work {
    fn drop(&mut self) {
        WORK.set(self.0.take());
    }
}
/// Belongs to the work that this thread does already, if there is any.
pub(crate) fn begin(lately: &Lately) -> Work {
    let now = this().unwrap_or_else(|| {
        let mut old = lock(lately).clone();
        old.retain(|(_, t)| t.elapsed() < JUST_NOW);
        Arc::new(Found {
            lost: Mutex::new(old),
            lately: lately.clone(),
            ..Found::default()
        })
    });
    join(Some(now))
}
/// To hand on to another thread, which has to [`join`].
pub(crate) fn this() -> Option<Arc<Found>> {
    WORK.with_borrow(Clone::clone)
}
pub(crate) fn join(work: Option<Arc<Found>>) -> Work {
    Work(WORK.replace(work))
}
/// For the program's own notes, which are where they always are.
pub(crate) fn apart() -> Work {
    join(None)
}

/// Has the system given up on the disk of this file or folder, during this work?
pub(crate) fn silent(p: &Path) -> bool {
    let is = |w: &Found| lock(&w.lost).iter().any(|(q, _)| same_disk(p, q));
    WORK.with_borrow(|w| w.as_deref().is_some_and(is))
}
/// What this very thread has given up on since then, and why.
pub(crate) fn given_up(since: Instant) -> Option<(PathBuf, String)> {
    MINE.with_borrow(|m| {
        let (p, when, why) = m.as_ref()?;
        (*when >= since).then(|| (p.clone(), why.clone()))
    })
}
/// One bad file may take as long as a disk that is away. So if this disk was given up, the folder where the user's
/// files are is asked, once. If it is there, it was only that file, and the disk is asked again as before.
pub(crate) fn alive(root: &Path) -> bool {
    let Some(w) = this() else { return true };
    let mut dead = lock(&w.dead);
    if !silent(root) {
        return true;
    }
    let itself = lock(&w.lost).iter().any(|(p, _)| p == root);
    if itself || dead.iter().any(|d| same_disk(d, root)) {
        return false;
    }
    let there = {
        let _once = join(Some(Arc::default()));
        // the name alone may be something that the system remembers
        let r = meta(root).and_then(|m| match m.is_dir() {
            true => first(root),
            false => Ok(()),
        });
        let refused = |e: &io::Error| answer(e) && e.kind() == ErrorKind::PermissionDenied;
        !silent(root) && r.as_ref().err().is_none_or(refused)
    };
    if there {
        for l in [&w.lost, &*w.lately] {
            lock(l).retain(|(p, _)| !same_disk(p, root));
        }
    } else {
        dead.push(root.into());
    }
    there
}
/// The folder of the user that this file was found in. A file that was chosen by itself: the folder it is in.
pub(crate) fn root_of<'a>(roots: &'a [PathBuf], p: &'a Path) -> &'a Path {
    let mut all = roots.iter().filter(|r| *r != p && p.starts_with(r));
    all.next().map_or(p.parent().unwrap_or(p), |r| r)
}
/// Find something out about one file. If nobody could, because the system gave up on another one meanwhile, and the
/// disk is there: once more.
pub(crate) fn fair<T>(root: &Path, control: &Control, mut f: impl FnMut() -> T) -> T {
    loop {
        let began = Instant::now();
        SPARED.set(None);
        let r = f();
        // by now another thread may have found out that the disk is there
        let spared = SPARED.take();
        let mine = given_up(began).is_some();
        if control.stopped() {
            return r;
        }
        let there = match &spared {
            Some(p) if !same_disk(p, root) => {
                // the other half of a pair may be on another disk, and a root is not on that of what is above it
                let up = p.parent().filter(|u| same_disk(u, p));
                alive(up.unwrap_or(p))
            }
            _ => alive(root),
        };
        if mine || spared.is_none() || !there {
            return r;
        }
    }
}
fn give_up(p: &Path, why: &str) {
    // the disk that the system runs from is there; whatever took so long was about that file
    if crate::ask::own_disk(p) {
        return;
    }
    WORK.with_borrow(|w| {
        if let Some(w) = w {
            let now = Instant::now();
            MINE.set(Some((p.into(), now, why.into())));
            lock(&w.lost).push((p.into(), now));
            let mut l = lock(&w.lately);
            l.retain(|(_, t)| t.elapsed() < JUST_NOW);
            l.push((p.into(), now));
        }
    });
}

fn no_answer(why: &str) -> io::Error {
    io::Error::new(ErrorKind::TimedOut, format!("no answer: {why}"))
}

/// These are answers, however long they took: it is not there, it is there already, it is full, or it is not allowed,
/// which may be what the user has just told the system.
fn answer(e: &io::Error) -> bool {
    #[cfg(unix)]
    {
        use rustix::io::Errno as E;
        let n = e.raw_os_error().map(E::from_raw_os_error);
        matches!(
            n,
            Some(
                E::NOENT
                    | E::NOTDIR
                    | E::EXIST
                    | E::NOTEMPTY
                    | E::NOSPC
                    | E::DQUOT
                    | E::ACCESS
                    | E::PERM
                    | E::ROFS
            )
        )
    }
    #[cfg(windows)]
    {
        // FILE_NOT_FOUND, PATH_NOT_FOUND, ACCESS_DENIED, WRITE_PROTECT, HANDLE_DISK_FULL, FILE_EXISTS, DISK_FULL,
        // DIR_NOT_EMPTY, ALREADY_EXISTS, DISK_QUOTA_EXCEEDED
        matches!(
            e.raw_os_error(),
            Some(2 | 3 | 5 | 19 | 39 | 80 | 112 | 145 | 183 | 1295)
        )
    }
    #[cfg(not(any(unix, windows)))]
    false
}

/// What a test makes of a question.
#[cfg(any(test, feature = "testing"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Play {
    /// Ask the real disk.
    Go,
    /// The same, and it takes long.
    Slow,
    /// It is not done, or it is done all the same; the system says that it failed, at once or after minutes.
    Fails { done: bool, long: bool },
}
#[cfg(any(test, feature = "testing"))]
type Player = Arc<dyn Fn(&str, &Path) -> Play + Send + Sync>;
/// Called with every question: what it is, and about which file or folder.
#[cfg(any(test, feature = "testing"))]
pub static PLAYED: Mutex<Option<Player>> = Mutex::new(None);

/// Runs one question. Whoever calls it has said what is waited for.
fn timed<T>(
    what: &str,
    p: &Path,
    most: Duration,
    f: impl FnOnce() -> io::Result<T>,
) -> io::Result<T> {
    if silent(p) {
        SPARED.set(Some(p.into()));
        return Err(no_answer("not asked again"));
    }
    let began = Instant::now();
    #[cfg(any(test, feature = "testing"))]
    let (r, more) = {
        // not locked while it answers
        let hook = lock(&PLAYED).clone();
        let play = hook.map_or(Play::Go, |h| h(what, p));
        let long = Duration::from_secs(300);
        match play {
            Play::Go => (f(), Duration::ZERO),
            Play::Slow => (f(), long),
            Play::Fails { done, long: l } => {
                if done {
                    let _ = f();
                }
                #[cfg(windows)]
                let n = 59; // UNEXP_NET_ERR
                #[cfg(not(windows))]
                let n = 5; // EIO
                let after = if l { long } else { Duration::ZERO };
                (Err(io::Error::from_raw_os_error(n)), after)
            }
        }
    };
    #[cfg(not(any(test, feature = "testing")))]
    let (r, more) = (f(), Duration::ZERO);
    let _ = what;
    match r {
        Err(e) if began.elapsed() + more >= most && !answer(&e) => {
            give_up(p, &e.to_string());
            match crate::ask::own_disk(p) {
                true => Err(e),
                false => Err(no_answer(&e.to_string())),
            }
        }
        r => r,
    }
}
fn file<T>(what: &str, p: &Path, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let _asks = near(p);
    timed(what, p, GIVES_UP, f)
}
fn folder<T>(what: &str, p: &Path, f: impl FnOnce() -> io::Result<T>) -> io::Result<T> {
    let _asks = asking(p);
    timed(what, p, GIVES_UP, f)
}

/// Something of the system that asks a disk by itself and copies up to so many bytes. `refused`: it did not do it.
/// `None`: nobody has answered, and it may have been done or not.
pub(crate) fn other<T>(
    p: &Path,
    bytes: u64,
    f: impl FnOnce() -> T,
    refused: impl FnOnce(&T) -> bool,
) -> Option<T> {
    let _asks = taking(&[p.parent().unwrap_or(p)], bytes);
    let most = GIVES_UP + Duration::from_secs(bytes / crate::ask::SLOW);
    let mut got = None;
    let r = timed("other", p, most, || {
        let t = f();
        let no = refused(&t);
        got = Some(t);
        if no {
            return Err(io::Error::other("refused"));
        }
        Ok(())
    });
    if r.is_err() && silent(p) {
        return None;
    }
    got
}

pub(crate) fn meta(p: &Path) -> io::Result<Metadata> {
    file("meta", p, || fs::symlink_metadata(p))
}
/// Through a link.
pub(crate) fn stat(p: &Path) -> io::Result<Metadata> {
    file("stat", p, || fs::metadata(p))
}
pub(crate) fn is_file(p: &Path) -> bool {
    stat(p).is_ok_and(|m| m.is_file())
}
pub(crate) fn is_dir(p: &Path) -> bool {
    folder("dir", p, || fs::metadata(p)).is_ok_and(|m| m.is_dir())
}
/// Its disk says that there is nothing of this name. Any other failure says nothing about the file.
pub(crate) fn gone(p: &Path) -> bool {
    // Windows also calls it "not found" when the server cannot be found
    let no = |e: io::Error| e.kind() == ErrorKind::NotFound && answer(&e);
    meta(p).is_err_and(no)
}
#[cfg(unix)]
pub(crate) fn may_write(p: &Path) -> io::Result<()> {
    use rustix::fs::{Access, access};
    let how = Access::WRITE_OK | Access::EXEC_OK;
    folder("access", p, || Ok(access(p, how)?))
}
pub(crate) fn free(p: &Path) -> io::Result<u64> {
    folder("space", p, || fs4::available_space(p))
}
pub(crate) fn real(p: &Path) -> io::Result<PathBuf> {
    folder("real", p, || dunce::canonicalize(p))
}
/// Something in a folder. Does not keep that open, as the system's own entry does.
pub(crate) struct Item {
    pub path: PathBuf,
    pub name: OsString,
    /// Some disks have to be asked for that.
    pub kind: io::Result<fs::FileType>,
}
/// Everything in a folder.
pub(crate) fn list(p: &Path) -> io::Result<Vec<Item>> {
    some(p, usize::MAX)
}
/// Can anything be read in it?
fn first(p: &Path) -> io::Result<()> {
    some(p, 1).map(drop)
}
fn some(p: &Path, most: usize) -> io::Result<Vec<Item>> {
    let mut d = folder("list", p, || fs::read_dir(p))?;
    let mut all = Vec::new();
    // a large folder takes long, too, but it says something all the time
    let r = loop {
        if all.len() == most {
            break Ok(());
        }
        match folder("next", p, || d.next().transpose()) {
            Ok(Some(e)) => all.push(Item {
                path: e.path(),
                name: e.file_name(),
                kind: folder("kind", p, || e.file_type()),
            }),
            Ok(None) => break Ok(()),
            Err(e) => break Err(e),
        }
    };
    close(p, p, d);
    r.map(|()| all)
}
/// To close something is a question as well, and nobody hears whether it was done. So if it takes that long, it counts
/// as given up; and what is given up already is closed by somebody who can wait.
fn close<T: Send + 'static>(p: &Path, at: &Path, x: T) {
    if silent(p) {
        let _ = std::thread::Builder::new().spawn(move || drop(x));
        return;
    }
    let _asks = asking(at);
    let _ = timed("close", p, GIVES_UP, || {
        drop(x);
        Err::<(), _>(io::Error::other("closing it took too long"))
    });
}
pub(crate) fn make(p: &Path) -> io::Result<()> {
    let _pen = crate::pen()?;
    folder("make", p, || fs::create_dir(p))
}
/// With everything above it that is missing, but only inside `top`. If that is not there any more, its disk was pulled
/// out, and to make it again would put new files where nobody looks for them.
pub(crate) fn make_in(top: &Path, p: &Path) -> io::Result<()> {
    if p == top {
        return stat(p).map(drop);
    }
    let up = p.parent().filter(|u| !u.as_os_str().is_empty());
    let made = match (make(p), up) {
        // only if the disk itself says that something above is missing, not if nobody finds the disk
        (Err(e), Some(up)) if e.kind() == ErrorKind::NotFound && answer(&e) => {
            make_in(top, up)?;
            make(p)
        }
        (r, _) => r,
    };
    // it is there already, or somebody else was faster
    made.or_else(|e| if is_dir(p) { Ok(()) } else { Err(e) })
}
pub(crate) fn remove(p: &Path) -> io::Result<()> {
    let _pen = crate::pen()?;
    file("remove", p, || fs::remove_file(p))
}
/// Only an empty one.
pub(crate) fn remove_dir(p: &Path) -> io::Result<()> {
    let _pen = crate::pen()?;
    folder("remove", p, || fs::remove_dir(p))
}
pub(crate) fn rename(from: &Path, to: &Path) -> io::Result<()> {
    let _pen = crate::pen()?;
    file("rename", to, || fs::rename(from, to))
}
/// Fails if the name is taken, or if the disk cannot do that.
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let _pen = crate::pen()?;
    #[cfg(unix)]
    let r = file("rename new", to, || {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        Ok(renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?)
    });
    #[cfg(not(unix))]
    let r = {
        let _ = (from, to);
        Err(ErrorKind::Unsupported.into())
    };
    r
}
pub(crate) fn link(from: &Path, to: &Path) -> io::Result<()> {
    let _pen = crate::pen()?;
    file("link", to, || fs::hard_link(from, to))
}
pub(crate) fn read(p: &Path) -> io::Result<Vec<u8>> {
    let mut f = Open::old(p)?;
    let mut all = Vec::new();
    f.read_to_end(&mut all)?;
    Ok(all)
}

/// A test in which the power stays on does not wait until everything is really on the disk.
#[cfg(any(test, feature = "testing"))]
pub static UNSYNCED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What is in this file has to survive a power cut. `all`: also its date and the like.
pub(crate) fn sync(f: &fs::File, all: bool) -> io::Result<()> {
    #[cfg(any(test, feature = "testing"))]
    if UNSYNCED.load(std::sync::atomic::Ordering::Relaxed) {
        return Ok(());
    }
    match all {
        true => f.sync_all(),
        false => f.sync_data(),
    }
}

/// An open file. Every read and write is a question of its own.
pub(crate) struct Open {
    file: Option<fs::File>,
    path: PathBuf,
}
impl Open {
    pub fn with(p: &Path, how: &OpenOptions) -> io::Result<Self> {
        let f = file("open", p, || how.open(p))?;
        Ok(Self {
            file: Some(f),
            path: p.into(),
        })
    }
    pub fn old(p: &Path) -> io::Result<Self> {
        Self::with(p, OpenOptions::new().read(true))
    }
    pub fn ask<T>(&self, what: &str, f: impl FnOnce(&fs::File) -> io::Result<T>) -> io::Result<T> {
        let Some(x) = &self.file else {
            return Err(ErrorKind::NotFound.into());
        };
        file(what, &self.path, || f(x))
    }
}
impl Read for Open {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.ask("read", |mut f| f.read(b))
    }
}
impl Seek for Open {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.ask("seek", |mut f| f.seek(to))
    }
}
impl Write for Open {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.ask("write", |mut f| f.write(b))
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        if let Some(f) = self.file.take() {
            close(&self.path, self.path.parent().unwrap_or(&self.path), f);
        }
    }
}

/// An original or a new file, for the converter.
pub(crate) struct Source {
    file: Mutex<Open>,
    len: u64,
}
impl Source {
    pub fn open(p: &Path) -> motion_core::Result<Self> {
        let f = Open::old(p)?;
        let m = f.ask("stat", fs::File::metadata)?;
        if !m.is_file() {
            return Err(motion_core::Error::Io("not a regular file".into()));
        }
        Ok(Self {
            file: Mutex::new(f),
            len: m.len(),
        })
    }
}
impl motion_core::Source for Source {
    fn size(&self) -> u64 {
        self.len
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> motion_core::Result<()> {
        let mut f = lock(&self.file);
        f.seek(SeekFrom::Start(offset))?;
        Ok(f.read_exact(buf)?)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const NAS: &str = "/Volumes/stillmoves-nowhere/a";

    /// Not asked because of another file, and in the same moment somebody finds out that the disk is there: that is
    /// not what became of this one. But if the other half is on a disk that is really away, that is the answer.
    #[test]
    fn whoever_was_not_asked_is_asked_again() {
        let (nas, root) = (Path::new(NAS), Path::new("/Volumes/stillmoves-nowhere"));
        for (root, again) in [(root, 2), (Path::new("/a"), 1)] {
            let _w = begin(&Lately::default());
            let w = this().unwrap();
            lock(&w.lost).push((nas.with_file_name("b"), Instant::now()));
            let mut n = 0;
            let r = fair(root, &Control::default(), || {
                n += 1;
                let r = timed("test", nas, GIVES_UP, || Ok(()));
                if again == 2 {
                    lock(&w.lost).clear();
                }
                r
            });
            assert_eq!((n, r.is_ok()), (again, again == 2));
        }
    }

    /// To close a file on a disk that was given up may take minutes as well: nobody waits for that.
    #[test]
    fn what_was_given_up_is_closed_by_somebody_else() {
        use std::thread::{ThreadId, current};
        struct Tell(std::sync::mpsc::Sender<ThreadId>);
        impl Drop for Tell {
            fn drop(&mut self) {
                let _ = self.0.send(current().id());
            }
        }
        let (tell, told) = std::sync::mpsc::channel();
        let nas = Path::new(NAS);
        let _w = begin(&Lately::default());
        close(nas, nas, Tell(tell.clone()));
        assert_eq!(told.recv().unwrap(), current().id());
        assert!(!silent(nas), "that was quick");
        let _ = timed("test", nas, Duration::ZERO, || {
            Err::<(), _>(io::Error::other("it failed"))
        });
        close(nas, nas, Tell(tell));
        assert_ne!(told.recv().unwrap(), current().id());
    }

    /// Only a failure after a long time counts, and only on that disk and during that work.
    #[test]
    fn what_was_given_up_is_not_asked_again() {
        let lately = Lately::default();
        let (nas, usb) = (Path::new(NAS), Path::new("/Volumes/stillmoves-other/a"));
        let zero = Duration::ZERO;
        let ask = |p: &Path, most, r: io::Result<()>| {
            let mut asked = false;
            let r = timed("test", p, most, || {
                asked = true;
                r
            });
            (asked, r.err().map(|e| e.kind()))
        };
        let refused = || Err(io::Error::other("it failed"));
        let kind = |k| Some(k);
        // nobody has begun any work, so nothing is remembered
        assert_eq!(ask(nas, zero, refused()), (true, kind(ErrorKind::TimedOut)));
        assert!(!silent(nas));
        let w = begin(&lately);
        // slow, but there; failed at once; and an answer after a long time
        assert_eq!(ask(nas, zero, Ok(())), (true, None));
        let no = (true, kind(ErrorKind::Other));
        assert_eq!(ask(nas, GIVES_UP, refused()), no);
        let missing = fs::symlink_metadata(NAS).map(drop);
        assert_eq!(ask(nas, zero, missing), (true, kind(ErrorKind::NotFound)));
        #[cfg(unix)]
        let (full, denied) = (28, 13);
        #[cfg(windows)]
        let (full, denied) = (112, 5);
        for n in [full, denied] {
            let r = ask(nas, zero, Err(io::Error::from_raw_os_error(n)));
            assert!(r.0 && r.1 != kind(ErrorKind::TimedOut), "{n}: {r:?}");
        }
        assert!(!silent(nas));
        // the system's own disk cannot go away
        #[cfg(unix)]
        {
            let own = Path::new("/a");
            assert_eq!(ask(own, zero, refused()), no);
            assert!(!silent(own));
        }
        assert_eq!(ask(nas, zero, refused()), (true, kind(ErrorKind::TimedOut)));
        assert_eq!(ask(nas, zero, Ok(())), (false, kind(ErrorKind::TimedOut)));
        assert_eq!(ask(usb, zero, Ok(())), (true, None));
        // the other threads of this work, and the program's own notes
        let us = this();
        std::thread::scope(|s| {
            s.spawn(|| {
                assert!(!silent(nas));
                let _w = join(us);
                assert!(silent(nas) && !silent(usb));
            });
        });
        {
            let _own = apart();
            assert!(!silent(nas));
        }
        assert!(silent(nas));
        drop(w);
        assert!(!silent(nas));
        // what follows at once knows it, but not what the user asks for later
        let w = begin(&lately);
        assert!(silent(nas));
        drop(w);
        std::thread::sleep(JUST_NOW);
        let _w = begin(&lately);
        assert!(!silent(nas));
    }
}
