//! Look through folders. Reads only the two ends of ordinary files, and never writes anything.
use crate::disk::{Code, Fault, Stamp, common_parent, core_fault, fault, in_cloud};
use crate::job::{Entry, Notes, Src, State, Way};
use crate::pace::{Gate, Pace};
use crate::plan::{Which, made_beside};
use crate::reach::{self, Open, Source};
use crate::{Control, books, dest, lock};
use motion_core::{Container, Error, Kind, QUICK_HEAD, QUICK_TAIL};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Files that need nothing, by kind. With the entries they add up to `files`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// Every file that was met.
    pub files: u64,
    /// Photos without a clip.
    pub plain: u64,
    /// Pairs that came from a Samsung phone: already converted before.
    pub live: u64,
    /// Motion photos with the same content as another one of these. Converted once.
    pub twins: u64,
    /// Their files.
    pub twin_files: u64,
    /// Movies that belong to no photo.
    pub videos: u64,
    /// Everything that is neither photo nor movie.
    pub others: u64,
    /// Links are not followed, so loops cannot happen.
    pub links: u64,
    /// Folders the system hides, such as a disk's trash.
    pub hidden: u64,
    /// Folders with earlier results of this program.
    pub ours: u64,
    /// Files this program once made beside their originals, known by their names.
    #[serde(default)]
    pub made: u64,
}

impl Counts {
    pub(crate) fn add(&mut self, o: &Counts) {
        self.files += o.files;
        self.plain += o.plain;
        self.live += o.live;
        self.twins += o.twins;
        self.twin_files += o.twin_files;
        self.videos += o.videos;
        self.others += o.others;
        self.links += o.links;
        self.hidden += o.hidden;
        self.ours += o.ours;
        self.made += o.made;
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Progress {
    pub files: u64,
    pub to_iphone: u64,
    pub to_samsung: u64,
    pub plain: u64,
    pub trouble: u64,
    pub folder: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dir {
    pub path: PathBuf,
    /// The same place below the new folder.
    pub rel: PathBuf,
}

/// Result of a scan: everything that can be converted or needs attention, in a fixed order.
#[derive(Debug, Clone, Default)]
pub struct Found {
    pub roots: Vec<PathBuf>,
    /// The folder all roots have in common, if there is a sensible one.
    pub base: Option<PathBuf>,
    pub counts: Counts,
    pub took: Duration,
    /// See [`Found::choose`].
    pub(crate) which: Which,
    pub(crate) dirs: Vec<Dir>,
    pub(crate) entries: Vec<Entry>,
}

#[derive(Debug)]
pub enum ScanEnd {
    Done(Box<Found>),
    Stopped,
}

/// What one file is.
#[derive(Debug, Clone)]
pub(crate) enum Look {
    Other,
    Plain,
    Video,
    Clip {
        jpeg: bool,
        notes: Notes,
    },
    Still {
        jpeg: bool,
        id: String,
        samsung: bool,
    },
    Movie {
        id: String,
    },
    Bad(Code, String),
}

pub(crate) fn error_code(e: &Error) -> Code {
    match e {
        Error::Truncated | Error::Damaged(_) | Error::UnknownFormat => Code::Broken,
        Error::VideoMissing => Code::NoClip,
        Error::PairMismatch | Error::PairIdMissing => Code::Half,
        Error::Unsupported(_) | Error::TooLarge | Error::AlreadyMotionPhoto => Code::Unsupported,
        Error::Io(_) => core_fault(e).map_or(Code::Other, fault_code),
        _ => Code::Other,
    }
}

/// A fault while reading an original.
pub(crate) fn fault_code(f: Fault) -> Code {
    match f {
        Fault::Denied => Code::Denied,
        Fault::Missing => Code::Missing,
        Fault::TooLong => Code::TooLong,
        Fault::Busy => Code::Busy,
        _ => Code::Other,
    }
}

/// Reusable buffers for one worker.
#[derive(Default)]
pub(crate) struct Buffers {
    head: Vec<u8>,
    tail: Vec<u8>,
}

fn fill(f: &mut Open, buf: &mut Vec<u8>, at: u64, n: usize) -> std::io::Result<()> {
    buf.resize(n, 0);
    f.seek(SeekFrom::Start(at))?;
    f.read_exact(buf)
}

#[cfg(test)]
static WINDOWS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Lets a test play Windows, from [`Windows::on`] until this is dropped. One test at a time.
#[cfg(test)]
pub(crate) struct Windows(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);
#[cfg(test)]
impl Windows {
    pub(crate) fn alone() -> Self {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        Self(ONE.lock().unwrap_or_else(|e| e.into_inner()))
    }
    pub(crate) fn on(&self) {
        WINDOWS.store(true, Ordering::SeqCst);
    }
}
#[cfg(test)]
impl Drop for Windows {
    fn drop(&mut self) {
        WINDOWS.store(false, Ordering::SeqCst);
    }
}

/// This system would open another file under this name. Nothing may be read or even asked about it.
pub(crate) fn barred(path: &Path) -> bool {
    let windows = cfg!(windows);
    #[cfg(test)]
    let windows = windows || WINDOWS.load(Ordering::SeqCst);
    windows && stillmoves_trash::ends_badly(path)
}

/// What to call it, without what is wrong with the end.
fn trimmed(path: &Path) -> PathBuf {
    path.to_string_lossy().trim_end_matches(['.', ' ']).into()
}

/// Also returns how many bytes were read, roughly, and the file's size and date.
pub(crate) fn look(path: &Path, b: &mut Buffers) -> (Look, Stamp, u64) {
    if barred(path) {
        let name = trimmed(path);
        let look = if photo_name(&name) || is_mov(&name) {
            Look::Bad(Code::BadEnding, String::new())
        } else {
            Look::Other
        };
        return (look, Stamp::default(), 0);
    }
    let bad = |e: std::io::Error| Look::Bad(fault_code(fault(&e)), e.to_string());
    let meta = match reach::meta(path) {
        Ok(m) => m,
        Err(e) => return (bad(e), Stamp::default(), 0),
    };
    let stamp = Stamp::of(&meta);
    if !meta.is_file() {
        return (Look::Other, stamp, 0);
    }
    if in_cloud(&meta) {
        // judged by its name, because reading it would download it
        let look = if photo_name(path) || is_mov(path) {
            Look::Bad(Code::Cloud, String::new())
        } else {
            Look::Other
        };
        return (look, stamp, 0);
    }
    let r = (|| -> std::io::Result<(Look, u64)> {
        let mut f = Open::old(path)?;
        let total = stamp.0;
        fill(&mut f, &mut b.head, 0, total.min(4096) as usize)?;
        let jpeg = b.head.starts_with(&[0xff, 0xd8, 0xff]);
        if !jpeg && b.head.get(4..8) != Some(b"ftyp") {
            // a copy that never got its content; other pictures with a wrong ending are not our business
            let hollow = b.head.iter().take(64).all(|x| *x == 0);
            let look = if hollow && photo_name(path) {
                Look::Bad(Code::Broken, "empty".into())
            } else {
                Look::Other
            };
            return Ok((look, 4096));
        }
        fill(
            &mut f,
            &mut b.head,
            0,
            total.min(QUICK_HEAD as u64) as usize,
        )?;
        let n = total.min(QUICK_TAIL as u64);
        fill(&mut f, &mut b.tail, total - n, n as usize)?;
        let used = (QUICK_HEAD + QUICK_TAIL) as u64;
        let q = motion_core::inspect_quick(&b.head, &b.tail, total);
        let look = match q.kind {
            Some(Kind::SamsungHeic | Kind::SamsungJpeg) => ready(path, jpeg),
            Some(Kind::Ordinary) if jpeg => Look::Plain,
            _ => closer(path),
        };
        Ok((look, used))
    })();
    match r {
        Ok((l, n)) => (l, stamp, n),
        // shorter than a moment ago
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            (Look::Bad(Code::Changed, String::new()), stamp, 0)
        }
        Err(e) => (bad(e), stamp, 0),
    }
}

/// The two ends were not enough: read the file's structure, on demand.
fn closer(path: &Path) -> Look {
    let fail = |e: Error| Look::Bad(error_code(&e), e.to_string());
    let file = match Source::open(path) {
        Ok(f) => f,
        Err(e) => return fail(e),
    };
    let i = motion_core::inspect_source(&file);
    let jpeg = i.container == Container::Jpeg;
    match i.container {
        Container::Movie => {
            return match motion_core::inspect_video_source(&file) {
                Ok(v) => v.content_id.map_or(Look::Video, |id| Look::Movie {
                    id: id.to_ascii_uppercase(),
                }),
                // Not every movie has to be understood, only halves of a Live Photo. What cannot be read is
                // reported if it has the ending of such a half; this program ignores all other movies.
                Err(e @ (Error::Truncated | Error::Damaged(_) | Error::Io(_))) if is_mov(path) => {
                    fail(e)
                }
                Err(_) => Look::Video,
            };
        }
        Container::Heic | Container::Jpeg => {}
        _ => return Look::Other,
    }
    let make = i.make.unwrap_or_default();
    let make = make.trim_matches(|c: char| c.is_whitespace() || c == '\0');
    let samsung = make.eq_ignore_ascii_case("samsung");
    // Samsung's trailer makes it Samsung's, even if the photo does not say who made it
    let other = matches!(i.kind, Kind::AndroidHeic | Kind::AndroidJpeg) && !samsung;
    match (i.issue, i.kind) {
        // who made it is all this program can say about it, and only if the photo itself says so
        _ if other => Look::Bad(Code::Coming, make.chars().take(40).collect()),
        (Some(e), _) => fail(e),
        (None, k) if k.has_clip() => ready(path, jpeg),
        (None, _) => match i.content_id {
            Some(id) => Look::Still {
                jpeg,
                id: id.to_ascii_uppercase(),
                samsung,
            },
            None => Look::Plain,
        },
    }
}

fn ready(path: &Path, jpeg: bool) -> Look {
    match forecast(path, None) {
        Ok(notes) => Look::Clip { jpeg, notes },
        Err((code, detail)) => Look::Bad(code, detail),
    }
}

/// What the converter would leave out or point out, from the converter itself.
pub(crate) fn forecast(photo: &Path, movie: Option<&Path>) -> Result<Notes, (Code, String)> {
    let r = || {
        let photo = Source::open(photo)?;
        let movie = movie.map(Source::open).transpose()?;
        motion_core::forecast(
            &photo,
            movie.as_ref().map(|m| m as &dyn motion_core::Source),
        )
    };
    match r() {
        Ok(r) => Ok(r.into()),
        Err(e) => Err((error_code(&e), e.to_string())),
    }
}

fn photo_name(p: &Path) -> bool {
    let ext = p.extension().unwrap_or_default().to_ascii_lowercase();
    ["heic", "heif", "jpg", "jpeg"].iter().any(|e| ext == *e)
}

fn is_mov(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("mov"))
}

/// Where to look, and where that is below the new folder.
pub(crate) struct Start {
    pub path: PathBuf,
    pub rel: PathBuf,
    /// A single file in `path`.
    pub file: Option<OsString>,
}

type Opener<'a> = dyn FnMut(&Path, &Path) -> (u32, Arc<PathBuf>) + 'a;
type Job = (u32, Arc<PathBuf>, OsString);
enum Said {
    Dir(PathBuf, PathBuf),
    /// A folder that could not be read, or is left alone on purpose: number of the folder above, and its name.
    Shut(u32, OsString, Code, String),
    Link,
    Hidden,
    Ours,
    Made,
    File(u32, OsString, Look, Stamp),
}

fn skip(name: &OsStr) -> bool {
    let n = name.to_string_lossy();
    n.starts_with('.')
        || n.eq_ignore_ascii_case("$RECYCLE.BIN")
        || n.eq_ignore_ascii_case("System Volume Information")
}

fn library(p: &Path) -> bool {
    p.extension().is_some_and(|e| {
        ["photoslibrary", "aplibrary", "migratedphotolibrary"]
            .iter()
            .any(|x| e.eq_ignore_ascii_case(x))
    })
}

fn split(p: &Path) -> (PathBuf, PathBuf) {
    (
        p.parent().unwrap_or(p).into(),
        p.file_name().unwrap_or_default().into(),
    )
}

/// Look through everything in `roots`. `told` is called a few times per second.
pub fn scan(roots: &[PathBuf], control: &Control, told: &mut dyn FnMut(&Progress)) -> ScanEnd {
    let began = Instant::now();
    let _work = reach::begin(&reach::Lately::default());
    reach::about(vec![], Some(control));
    // a link is followed if the user chose it, and only then
    let mut list: Vec<PathBuf> = roots
        .iter()
        .map(|r| match barred(r) {
            true => r.clone(),
            false => {
                let real = reach::fair(split(r).0.as_path(), control, || reach::real(r));
                real.unwrap_or_else(|_| r.clone())
            }
        })
        .collect();
    list.sort();
    list.dedup();
    let all = list.clone();
    list.retain(|r| !all.iter().any(|o| o != r && r.starts_with(o)));

    let is_dir = |r: &Path| match barred(r) {
        // only its name can tell
        true => !photo_name(&trimmed(r)) && !is_mov(&trimmed(r)),
        false => reach::fair(split(r).0.as_path(), control, || reach::is_dir(r)),
    };
    let folder = |r: &PathBuf| if is_dir(r) { r.clone() } else { split(r).0 };
    let folders: Vec<PathBuf> = list.iter().map(folder).collect();
    reach::about(folders.clone(), Some(control));
    let base = common_parent(&folders);
    let starts = list.iter().zip(&folders).map(|(r, f)| {
        let rel = match &base {
            Some(b) => f.strip_prefix(b).unwrap_or(Path::new("")).to_path_buf(),
            // different disks: each folder keeps its name
            None => f.file_name().map(PathBuf::from).unwrap_or_default(),
        };
        Start {
            path: f.clone(),
            rel,
            file: (r != f).then(|| split(r).1.into_os_string()),
        }
    });
    let Some((dirs, entries, counts)) = go(starts.collect(), control, told) else {
        return ScanEnd::Stopped;
    };
    ScanEnd::Done(Box::new(Found {
        roots: list,
        base,
        counts,
        took: began.elapsed(),
        which: Which::Both,
        dirs,
        entries,
    }))
}

/// Folders and files, in order, handed out one at a time.
fn walk(starts: Vec<Start>, control: &Control, say: &dyn Fn(Said), work: &dyn Fn(Job) -> bool) {
    let mut dirs = 0u32;
    let roots: Vec<PathBuf> = starts.iter().map(|s| s.path.clone()).collect();
    let mut open = |path: &Path, rel: &Path| {
        say(Said::Dir(path.into(), rel.into()));
        dirs += 1;
        (dirs - 1, Arc::new(path.to_path_buf()))
    };
    let shut = |open: &mut Opener<'_>, path: &Path, rel: &Path, code, detail| {
        let (above, name) = split(path);
        let (n, _) = open(&above, rel.parent().unwrap_or(Path::new("")));
        say(Said::Shut(n, name.into_os_string(), code, detail));
    };
    let mut todo: Vec<(PathBuf, PathBuf)> = Vec::new();
    // files from one folder share its number
    let mut single: HashMap<PathBuf, (u32, Arc<PathBuf>)> = HashMap::new();
    for s in starts {
        match s.file {
            Some(name) => {
                let (n, dir) = single
                    .entry(s.path.clone())
                    .or_insert_with(|| open(&s.path, &s.rel))
                    .clone();
                if !work((n, dir, name)) {
                    return;
                }
            }
            None => todo.push((s.path, s.rel)),
        }
    }
    todo.reverse();
    while let Some((path, rel)) = todo.pop() {
        if control.stopped() {
            return;
        }
        if barred(&path) {
            shut(&mut open, &path, &rel, Code::BadEnding, String::new());
            continue;
        }
        if library(&path) {
            shut(&mut open, &path, &rel, Code::Library, String::new());
            continue;
        }
        let root = match roots.contains(&path) {
            true => &path,
            false => reach::root_of(&roots, &path),
        };
        let mut list = match reach::fair(root, control, || reach::list(&path)) {
            Ok(l) => l,
            Err(e) => {
                let code = fault_code(fault(&e));
                shut(&mut open, &path, &rel, code, e.to_string());
                continue;
            }
        };
        list.sort_by(|a, b| a.name.cmp(&b.name));
        let (n, dir) = open(&path, &rel);
        let mut below = Vec::new();
        for e in list {
            let name = e.name;
            match e.kind {
                Ok(t) if t.is_symlink() => say(Said::Link),
                Ok(t) if t.is_dir() => {
                    let p = path.join(&name);
                    let mark = || reach::fair(root, control, || dest::marked(&p));
                    let mark = match skip(&name) || barred(&p) {
                        true => Ok(false),
                        false => mark(),
                    };
                    if skip(&name) {
                        say(Said::Hidden);
                    } else {
                        match mark {
                            Ok(true) => say(Said::Ours),
                            Ok(false) => below.push((p, rel.join(&name))),
                            // its files may be results of this program
                            Err(e) => {
                                let why = e.to_string();
                                shut(&mut open, &p, &rel.join(&name), Code::Other, why);
                            }
                        }
                    }
                }
                // only when met in a folder: a file the user chose by itself is meant
                Ok(t) if t.is_file() && made_beside(&name) => say(Said::Made),
                // pipes and devices are never opened; `look` checks again
                _ => {
                    if !work((n, dir.clone(), name)) {
                        return;
                    }
                }
            }
        }
        todo.extend(below.into_iter().rev());
    }
}

type Parts = (Vec<Dir>, Vec<Entry>, Counts);

/// `None` if stopped.
pub(crate) fn go(
    starts: Vec<Start>,
    control: &Control,
    told: &mut dyn FnMut(&Progress),
) -> Option<Parts> {
    let (say, said) = channel();
    let (give, take) = sync_channel::<Job>(256);
    let take = Mutex::new(take);
    let (gate, bytes) = (Gate::new(1), AtomicU64::new(0));
    let mut c = Collect {
        roots: starts.iter().map(|s| s.path.clone()).collect(),
        ..Collect::default()
    };
    let roots = c.roots.clone();
    let us = reach::this();
    std::thread::scope(|s| {
        let (walker, ours) = (say.clone(), us.clone());
        s.spawn(move || {
            let _us = reach::join(ours);
            walk(starts, control, &|m| drop(walker.send(m)), &|j| {
                !control.stopped() && give.send(j).is_ok()
            });
        });
        for _ in 0..Pace::most() {
            let (say, take, gate, bytes) = (say.clone(), &take, &gate, &bytes);
            let roots = &roots;
            let ours = us.clone();
            s.spawn(move || {
                let _us = reach::join(ours);
                let mut b = Buffers::default();
                while let Some(_pass) = gate.enter() {
                    let Ok((n, dir, name)) = lock(take).recv() else {
                        return;
                    };
                    // after a stop: empty the queue, so that the walker can end
                    if control.stopped() {
                        continue;
                    }
                    let p = dir.join(&name);
                    let root = reach::root_of(roots, &p);
                    let (l, stamp, used) = reach::fair(root, control, || look(&p, &mut b));
                    // small files cost time, too
                    bytes.fetch_add(used + 100_000, Ordering::Relaxed);
                    let _ = say.send(Said::File(n, name, l, stamp));
                }
            });
        }
        drop(say);
        c.listen(&said, &gate, &bytes, told);
    });
    c.finish(control)
}

struct Half {
    src: Src,
    jpeg: bool,
    samsung: bool,
    id: String,
}

#[derive(Default)]
struct Collect {
    /// The folders that are looked through.
    roots: Vec<PathBuf>,
    dirs: Vec<Dir>,
    entries: Vec<Entry>,
    counts: Counts,
    stills: Vec<Half>,
    movies: Vec<Half>,
    ids: HashMap<String, u8>,
    progress: Progress,
}

impl Collect {
    fn listen(
        &mut self,
        said: &Receiver<Said>,
        gate: &Gate,
        bytes: &AtomicU64,
        told: &mut dyn FnMut(&Progress),
    ) {
        let mut pace = Pace::new(Instant::now());
        let mut last = Instant::now();
        loop {
            match said.recv_timeout(Duration::from_millis(100)) {
                Ok(m) => self.take(m),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if last.elapsed() >= Duration::from_millis(100) {
                last = Instant::now();
                told(&self.progress);
                if pace.tick(last, bytes.load(Ordering::Relaxed)) {
                    gate.set(pace.width());
                }
            }
        }
    }

    fn take(&mut self, m: Said) {
        let p = &mut self.progress;
        match m {
            Said::Dir(path, rel) => {
                p.folder = crate::shown(&path);
                self.dirs.push(Dir { path, rel });
            }
            Said::Shut(dir, name, code, detail) => {
                p.trouble += 1;
                let stamp = Stamp::default();
                let mut e = Entry::bad(Src { dir, name, stamp }, code, detail);
                e.folder = true;
                self.entries.push(e);
            }
            Said::Link => self.counts.links += 1,
            Said::Hidden => self.counts.hidden += 1,
            Said::Ours => self.counts.ours += 1,
            Said::Made => {
                self.counts.files += 1;
                self.counts.made += 1;
                p.files += 1;
            }
            Said::File(dir, name, look, stamp) => {
                self.counts.files += 1;
                p.files += 1;
                let src = Src { dir, name, stamp };
                let both = &mut self.ids;
                let mut half = |id: &str, bit: u8| {
                    let b = both.entry(id.to_string()).or_default();
                    let new = *b | bit == 3 && *b != 3;
                    *b |= bit;
                    p.to_samsung += u64::from(new);
                };
                match look {
                    Look::Other => self.counts.others += 1,
                    Look::Video => self.counts.videos += 1,
                    Look::Plain => {
                        p.plain += 1;
                        self.counts.plain += 1;
                    }
                    Look::Clip { jpeg, notes } => {
                        p.to_iphone += 1;
                        self.entries
                            .push(Entry::ready(src, None, Way::Iphone, jpeg, notes));
                    }
                    Look::Still { jpeg, id, samsung } => {
                        half(&id, 1);
                        self.stills.push(Half {
                            src,
                            jpeg,
                            samsung,
                            id,
                        });
                    }
                    Look::Movie { id } => {
                        half(&id, 2);
                        self.movies.push(Half {
                            src,
                            jpeg: false,
                            samsung: false,
                            id,
                        });
                    }
                    Look::Bad(code, detail) => {
                        p.trouble += 1;
                        self.entries.push(Entry::bad(src, code, detail));
                    }
                }
            }
        }
    }

    /// `None` if stopped.
    fn finish(mut self, control: &Control) -> Option<Parts> {
        // pairs, by identifier only; the name decides just between copies
        let order = |h: &Half| (h.src.dir, h.src.name.clone());
        self.stills.sort_by_key(order);
        self.movies.sort_by_key(order);
        let mut by_id: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, m) in self.movies.iter().enumerate() {
            by_id.entry(&m.id).or_default().push(i);
        }
        let mut pairs = Vec::new();
        // how many photos have the same movie
        let mut uses: HashMap<Src, u32> = HashMap::new();
        let with_still: HashSet<&str> = self.stills.iter().map(|s| &*s.id).collect();
        for s in &self.stills {
            let Some(m) = by_id
                .get(&*s.id)
                .and_then(|l| best(&s.src, l.iter().filter_map(|i| self.movies.get(*i))))
            else {
                self.entries
                    .push(Entry::bad(s.src.clone(), Code::Half, NO_MOVIE.into()));
                continue;
            };
            *uses.entry(m.src.clone()).or_default() += 1;
            if s.samsung {
                self.counts.live += 1;
                continue;
            }
            pairs.push((s.src.clone(), m.src.clone(), s.jpeg));
        }
        let path = |s: &Src| {
            let d = self.dirs.get(s.dir as usize);
            d.map_or_else(PathBuf::new, |d| d.path.join(&s.name))
        };
        let notes = each(&pairs, control, |(s, m, _)| {
            let p = path(s);
            let root = reach::root_of(&self.roots, &p);
            reach::fair(root, control, || forecast(&p, Some(&path(m))))
        });
        for ((s, m, jpeg), notes) in pairs.into_iter().zip(notes) {
            self.entries.push(match notes? {
                Ok(x) => Entry {
                    shared: uses.get(&m).is_some_and(|n| *n > 1),
                    ..Entry::ready(s, Some(m), Way::Samsung, jpeg, x)
                },
                Err((code, detail)) => Entry {
                    movie: Some(m),
                    ..Entry::bad(s, code, detail)
                },
            });
        }
        for m in &self.movies {
            if !with_still.contains(&*m.id) {
                self.entries
                    .push(Entry::bad(m.src.clone(), Code::Half, NO_PHOTO.into()));
            }
        }
        let dirs = &self.dirs;
        self.entries.sort_by_cached_key(|e| {
            let d = dirs.get(e.file.dir as usize).map(|d| d.path.clone());
            (d, e.file.name.clone())
        });
        self.drop_twins(control)?;
        (!control.stopped()).then_some((self.dirs, self.entries, self.counts))
    }

    /// Copies of one photo in several folders give one result: the first one stays. Only files of the same size
    /// are read for this, and hardly any two photos have the same size without being the same.
    fn drop_twins(&mut self, control: &Control) -> Option<()> {
        let size = |e: &Entry| (e.file.stamp.0, e.movie.as_ref().map(|m| m.stamp.0));
        let mut same: HashMap<_, Vec<usize>> = HashMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            if e.state == State::Pending {
                same.entry(size(e)).or_default().push(i);
            }
        }
        let mut list: Vec<usize> = same
            .into_values()
            .filter(|v| v.len() > 1)
            .flatten()
            .collect();
        list.sort();
        let path = |s: &Src| Some(self.dirs.get(s.dir as usize)?.path.join(&s.name));
        let keys = each(&list, control, |i| {
            let e = self.entries.get(*i)?;
            let movie = e.movie.as_ref().and_then(path);
            let files: Vec<PathBuf> = path(&e.file).into_iter().chain(movie).collect();
            let files: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
            let sum =
                || -> std::io::Result<Vec<_>> { files.iter().map(|f| books::sum(f)).collect() };
            let root = reach::root_of(&self.roots, files.first()?);
            let sums = reach::fair(root, control, sum);
            sums.ok().map(|s| books::key(&s))
        });
        let (mut seen, mut twins) = (HashSet::new(), HashSet::new());
        for (i, k) in list.into_iter().zip(keys) {
            if k?.is_some_and(|k| !seen.insert(k)) {
                twins.insert(i);
            }
        }
        let mut n = 0;
        self.entries.retain(|e| {
            n += 1;
            let twin = twins.contains(&(n - 1));
            if twin {
                self.counts.twins += 1;
                self.counts.twin_files += 1 + u64::from(e.movie.is_some());
            }
            !twin
        });
        Some(())
    }
}

/// A few at a time, results in order. Entries are `None` after a stop.
fn each<T: Sync, R: Send>(
    list: &[T],
    control: &Control,
    f: impl Fn(&T) -> R + Sync,
) -> Vec<Option<R>> {
    let next = AtomicU64::new(0);
    let out: Vec<Mutex<Option<R>>> = list.iter().map(|_| Mutex::new(None)).collect();
    let us = reach::this();
    std::thread::scope(|s| {
        for _ in 0..3.min(list.len()) {
            s.spawn(|| {
                let _us = reach::join(us.clone());
                while !control.stopped() {
                    let i = next.fetch_add(1, Ordering::Relaxed) as usize;
                    let (Some(x), Some(o)) = (list.get(i), out.get(i)) else {
                        return;
                    };
                    *lock(o) = Some(f(x));
                }
            });
        }
    });
    out.into_iter()
        .map(|m| m.into_inner().unwrap_or_else(|e| e.into_inner()))
        .collect()
}

pub(crate) const NO_MOVIE: &str = "no movie";
pub(crate) const NO_PHOTO: &str = "no photo";

/// Between copies: the same folder, then the same name.
fn best<'a>(s: &Src, list: impl Iterator<Item = &'a Half>) -> Option<&'a Half> {
    let stem = |n: &OsStr| Path::new(n).file_stem().map(OsStr::to_ascii_lowercase);
    let want = stem(&s.name);
    list.max_by_key(|m| {
        (
            m.src.dir == s.dir,
            stem(&m.src.name) == want,
            std::cmp::Reverse((m.src.dir, m.src.name.clone())),
        )
    })
}

type Near = (OsString, Stamp, Look);

/// Halves of Live Photos, folder by folder, each looked through once.
#[derive(Default)]
pub(crate) struct Folders(HashMap<PathBuf, Vec<Near>>);

impl Folders {
    /// After the user put the other half back: look for it in the same folder.
    pub fn partner(
        &mut self,
        folder: &Path,
        id: &str,
        movie: bool,
        near: &OsStr,
        control: &Control,
    ) -> Option<Near> {
        let list = self.0.entry(folder.into()).or_insert_with(|| {
            let mut b = Buffers::default();
            let files = reach::fair(folder, control, || reach::list(folder));
            let mut v: Vec<Near> = files
                .unwrap_or_default()
                .into_iter()
                .filter(|e| e.kind.as_ref().is_ok_and(|t| t.is_file()))
                .map(|e| {
                    let (l, stamp, _) = reach::fair(folder, control, || look(&e.path, &mut b));
                    (e.name, stamp, l)
                })
                .filter(|x| matches!(x.2, Look::Movie { .. } | Look::Still { .. }))
                .collect();
            v.sort_by(|a, b| a.0.cmp(&b.0));
            v
        });
        let stem = |n: &OsStr| Path::new(n).file_stem().map(OsStr::to_ascii_lowercase);
        let fits = |l: &Look| match l {
            Look::Movie { id: i } => movie && i == id,
            Look::Still { id: i, .. } => !movie && i == id,
            _ => false,
        };
        let hits = list.iter().filter(|x| fits(&x.2));
        hits.min_by_key(|x| stem(&x.0) != stem(near)).cloned()
    }
}

impl Entry {
    fn bad(file: Src, code: Code, detail: String) -> Self {
        Self {
            at_scan: true,
            state: State::Failed { code, detail },
            ..Self::new(file)
        }
    }
    pub(crate) fn ready(file: Src, movie: Option<Src>, way: Way, jpeg: bool, notes: Notes) -> Self {
        Self {
            movie,
            way: Some(way),
            jpeg,
            lost: notes.lost,
            hints: notes.hints,
            ..Self::new(file)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// On Windows, `a.heic.` and `b./a.heic` would be read as `a.heic` and `b/a.heic`, and then be called copies of
    /// those. They have to be named instead, and nothing may be read under their names.
    #[test]
    fn names_that_windows_takes_for_others() {
        let top = std::env::temp_dir().join(format!("stillmoves-{}-ends", std::process::id()));
        let _ = fs::remove_dir_all(&top);
        fs::create_dir(&top).unwrap();
        // this way of writing it is the only one in which Windows takes such names
        let exact = fs::canonicalize(&top).unwrap();
        let text = b"nothing that is a photo or a movie";
        for f in [
            "in/a.jpg",
            "in/a.jpg.",
            "in/m.mov ",
            "in/n.txt.",
            "in/b/a.jpg",
            "in/b./a.jpg",
            "in/b./c/a.jpg",
        ] {
            let p: PathBuf = exact.iter().chain(Path::new(f)).collect();
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, text).unwrap();
        }
        let top = dunce::canonicalize(top).unwrap();
        // earlier results of this program are not looked at; that is `b`, and not `b.`
        fs::write(top.join("in").join("b").join(dest::MARKER), "").unwrap();
        // nor is it asked whether `b.` is one, since the answer would be about `b`
        fs::write(exact.join("in").join("b.").join(dest::MARKER), "").unwrap();
        let look = |roots: &[&str]| {
            let roots: Vec<PathBuf> = roots.iter().map(|r| top.join(r)).collect();
            let ScanEnd::Done(f) = scan(&roots, &Control::default(), &mut |_| {}) else {
                panic!("stopped");
            };
            let bad: Vec<(String, bool, Code)> = f
                .entries
                .iter()
                .map(|e| match &e.state {
                    State::Failed { code, .. } => {
                        (e.file.name.to_string_lossy().into(), e.folder, *code)
                    }
                    _ => panic!("{e:?}"),
                })
                .collect();
            (bad, f.counts)
        };
        let bad = |n: &str, folder| (n.to_string(), folder, Code::BadEnding);
        let windows = Windows::alone();
        // the other systems open all of them
        #[cfg(not(windows))]
        assert!(look(&["in"]).0.iter().all(|x| x.2 != Code::BadEnding));

        windows.on();
        let (found, counts) = look(&["in"]);
        assert_eq!(
            found,
            [bad("a.jpg.", false), bad("b.", true), bad("m.mov ", false)]
        );
        assert_eq!((counts.files, counts.others, counts.ours), (4, 2, 1));
        // chosen by themselves, or something in them
        for (root, want) in [
            ("in/a.jpg.", bad("a.jpg.", false)),
            ("in/b.", bad("b.", true)),
            ("in/b./c", bad("c", true)),
            ("in/b./a.jpg", bad("a.jpg", false)),
        ] {
            assert_eq!(look(&[root]).0, [want], "{root}");
        }
        // another name makes it another file, so trying again is not offered
        assert!(!Code::BadEnding.retry());
        drop(windows);
        fs::remove_dir_all(&exact).unwrap();
    }
}
