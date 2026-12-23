//! One batch: what there is to do, what has been done, and a journal of it on disk.
//!
//! The journal is a text file with one JSON object per line that is only ever appended to. If the program is
//! killed, at worst the last line is missing; the converter recognises files that are finished already, so
//! doing the last step again changes nothing.
use crate::books::Imported;
use crate::disk::{Code, Stamp, fault};
use crate::names::{self, key, numbered};
use crate::run::SPOILED;
use crate::scan::{
    Buffers, Counts, Dir, Folders, Found, Look, NO_MOVIE, NO_PHOTO, Progress, Start, forecast, go,
    look,
};
use crate::{Control, books, dest, lock};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// One Samsung or Android file becomes a photo and a movie.
    Iphone,
    /// Photo and movie become one file.
    Samsung,
}

/// Something the new file lacks. `important`: keep the original.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Note {
    pub code: String,
    pub detail: String,
    pub important: bool,
}

impl From<motion_core::Notice> for Note {
    fn from(n: motion_core::Notice) -> Self {
        Self {
            code: n.code.into(),
            detail: n.detail,
            important: n.important,
        }
    }
}

/// What the converter says about one photo. Only `lost` can be a reason to keep the original.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Notes {
    pub lost: Vec<Note>,
    pub hints: Vec<Note>,
}

impl From<motion_core::Report> for Notes {
    fn from(r: motion_core::Report) -> Self {
        let list = |l: Vec<motion_core::Notice>| l.into_iter().map(Note::from).collect();
        Self {
            lost: list(r.dropped),
            hints: list(r.hints),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Src {
    pub dir: u32,
    #[serde(with = "names::os")]
    pub name: OsString,
    pub stamp: Stamp,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Pending,
    /// Would be pending, but the user stopped before its turn or asked for others only.
    Left,
    Done,
    Failed {
        code: Code,
        detail: String,
    },
    /// Looked at again, and there is nothing to convert after all.
    Fine,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub file: Src,
    pub movie: Option<Src>,
    pub way: Option<Way>,
    pub jpeg: bool,
    /// Not a file but a folder that could not be looked into.
    pub folder: bool,
    /// Name of the result, without ending.
    #[serde(with = "names::os")]
    pub stem: OsString,
    /// Which of the job's destinations the result is in.
    pub dest: u16,
    /// Before converting: a forecast. Afterwards: the converter's report.
    pub lost: Vec<Note>,
    /// Nothing is lost, but the result may surprise. From the same two sources. Batches begun with an older
    /// version have none.
    #[serde(default)]
    pub hints: Vec<Note>,
    /// Trouble noticed while looking, so it was never part of the work.
    pub at_scan: bool,
    /// Folder of the result below the new folder, if there is one.
    #[serde(with = "names::os")]
    pub made: PathBuf,
    /// Pairing identifier of the new Live Photo.
    pub pair: Option<String>,
    /// The result was there from an earlier batch.
    pub known: bool,
    /// Content of the result's files, movie first.
    #[serde(default)]
    pub sums: Vec<String>,
    pub state: State,
    /// Work on it began, and the names were free at that moment. So half a result there is this program's.
    #[serde(skip)]
    pub(crate) begun: Option<(OsString, u16, bool)>,
}

impl Entry {
    pub(crate) fn new(file: Src) -> Self {
        Self {
            file,
            movie: None,
            way: None,
            jpeg: false,
            folder: false,
            stem: OsString::new(),
            dest: 0,
            lost: Vec::new(),
            hints: Vec::new(),
            at_scan: false,
            made: PathBuf::new(),
            pair: None,
            known: false,
            sums: Vec::new(),
            state: State::Pending,
            begun: None,
        }
    }
    pub fn keep_original(&self) -> bool {
        self.lost.iter().any(|n| n.important)
    }
    fn code(&self) -> Option<Code> {
        match self.state {
            State::Failed { code, .. } => Some(code),
            _ => None,
        }
    }
    /// The files a result with this name consists of; the one written last comes last.
    pub(crate) fn results(&self, folder: &Path, stem: &std::ffi::OsStr) -> Vec<PathBuf> {
        let f = |e| names::with_ext(folder, stem, e);
        match (self.way, self.jpeg) {
            (Some(Way::Samsung), true) => vec![f("jpg")],
            (Some(Way::Samsung), false) => vec![f("heic")],
            (_, true) => vec![f("MOV"), f("JPG")],
            (_, false) => vec![f("MOV"), f("HEIC")],
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
enum Line {
    Job {
        v: u32,
        #[serde(with = "names::list")]
        roots: Vec<PathBuf>,
        #[serde(with = "names::os")]
        source: PathBuf,
        counts: Counts,
        scan_ms: u64,
    },
    Dir {
        #[serde(with = "names::os")]
        p: PathBuf,
        #[serde(with = "names::os")]
        r: PathBuf,
    },
    Entry {
        e: Entry,
    },
    /// The plan is complete.
    Ready,
    Dest {
        #[serde(with = "names::os")]
        p: PathBuf,
    },
    Begin {
        i: u32,
        #[serde(with = "names::os")]
        n: OsString,
        d: u16,
        fresh: bool,
    },
    Done {
        i: u32,
        #[serde(with = "names::os")]
        n: OsString,
        d: u16,
        #[serde(flatten)]
        made: Finished,
    },
    Fail {
        i: u32,
        c: Code,
        m: String,
    },
    Set {
        i: u32,
        e: Entry,
    },
    Counts {
        counts: Counts,
    },
    Ran {
        ms: u64,
    },
    /// What is pending has to wait. `end`: because the user ended the batch.
    Hold {
        end: bool,
    },
    /// What had to wait is pending again.
    Take,
}

/// What is known about a result.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(crate) struct Finished {
    #[serde(with = "names::os")]
    pub folder: PathBuf,
    pub pair: Option<String>,
    pub known: bool,
    #[serde(default)]
    pub sums: Vec<String>,
    pub lost: Vec<Note>,
    #[serde(default)]
    pub hints: Vec<Note>,
}

const VERSION: u32 = 2;

#[derive(Default)]
pub(crate) struct Inner {
    pub roots: Vec<PathBuf>,
    /// What the new folder is named after.
    pub source: PathBuf,
    pub counts: Counts,
    pub scan_ms: u64,
    pub dirs: Vec<Dir>,
    pub entries: Vec<Entry>,
    pub dests: Vec<PathBuf>,
    pub ran: Duration,
    /// The user does not want the rest.
    pub ended: bool,
    /// Names promised to a result, below the new folder.
    pub taken: HashSet<String>,
}

pub struct Job {
    pub(crate) inner: Mutex<Inner>,
    journal: Mutex<Journal>,
    path: PathBuf,
    imported: Mutex<Imported>,
}

/// A new Live Photo for the Photos app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub pair: String,
    pub photo: PathBuf,
    pub movie: PathBuf,
    root: PathBuf,
    sums: Vec<String>,
}

impl Import {
    /// Reads both files completely. Whatever is not what the converter wrote does not go to Photos.
    pub fn intact(&self) -> bool {
        books::intact(&[&self.movie, &self.photo], &self.sums)
    }
}

struct Journal {
    file: File,
    len: u64,
}

impl Journal {
    /// All of the line or nothing: a full disk must not leave half a line that later ones are glued to.
    fn put(&mut self, line: &[u8]) -> std::io::Result<()> {
        match self.file.write_all(line) {
            Ok(()) => {
                self.len += line.len() as u64;
                Ok(())
            }
            Err(e) => {
                let _ = self.file.set_len(self.len);
                let _ = self.file.seek(SeekFrom::Start(self.len));
                Err(e)
            }
        }
    }
}

/// The bill: every number the windows show.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub total: u64,
    pub done: u64,
    pub failed: u64,
    pub pending: u64,
    /// Not tried, because the user stopped or asked for others only.
    pub left: u64,
    /// Done before, and recognised.
    pub known: u64,
    /// Made again because the earlier result was spoiled.
    pub spoiled: u64,
    pub to_iphone: u64,
    pub to_samsung: u64,
    pub done_iphone: u64,
    pub done_samsung: u64,
    /// Converted (or about to be) without something important.
    pub keep: u64,
    pub keep_by: BTreeMap<String, u64>,
    /// Converted, and only small notes of the phone are missing.
    pub minor: u64,
    /// Photos with a hint, by hint. They are not counted as lacking anything.
    pub hinted: u64,
    pub hint_by: BTreeMap<String, u64>,
    /// Results that Photos already has, from this batch or an earlier one.
    pub imported: u64,
    /// The program died while Photos was taking these, so it may have them or not.
    pub unsure: u64,
    /// One of them by name.
    pub unsure_name: Option<String>,
    pub failed_by: BTreeMap<&'static str, u64>,
    /// Noticed before converting.
    pub before_by: BTreeMap<&'static str, u64>,
    pub before: u64,
    /// Originals still to convert, in bytes: about what the new files will need.
    pub bytes_left: u64,
}

/// One line in the list of problems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Row {
    pub i: u32,
    pub name: String,
    pub folder: String,
    pub code: Code,
    pub retry: bool,
    pub detail: String,
    pub at_scan: bool,
}

/// One line in the list of what new files lack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LossRow {
    pub i: u32,
    pub name: String,
    pub folder: String,
    pub keep: bool,
    pub notes: Vec<Note>,
}

/// One line in the list of hints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct HintRow {
    pub i: u32,
    pub name: String,
    pub folder: String,
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Filter {
    /// Problems and hints: codes. Losses: `keep`, `minor` or codes of notes. Empty: all.
    pub kinds: Vec<String>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Page<T> {
    pub rows: Vec<T>,
    /// How many match, and how many there are.
    pub shown: u64,
    pub all: u64,
    /// Of the matching ones.
    pub retry: u64,
}

fn text(e: serde_json::Error) -> std::io::Error {
    std::io::Error::other(e)
}

/// The program's own book of imports. Kept when batches are forgotten.
const BOOK: &str = "imported.txt";

impl Job {
    /// Begin a batch. Nothing is remembered on disk before this.
    pub fn create(state: &Path, found: Found, source: &Path, to: &Path) -> std::io::Result<Self> {
        let mut inner = Inner {
            roots: found.roots,
            source: source.into(),
            counts: found.counts,
            scan_ms: found.took.as_millis() as u64,
            dirs: found.dirs,
            entries: found.entries,
            dests: vec![to.into()],
            ..Inner::default()
        };
        inner.name_all();
        fs::create_dir_all(state)?;
        let path = state.join("batch.jsonl");
        let temp = state.join("batch.new");
        let mut w = BufWriter::new(File::create(&temp)?);
        let mut put = |l: &Line| -> std::io::Result<()> {
            serde_json::to_writer(&mut w, l).map_err(text)?;
            w.write_all(b"\n")
        };
        put(&Line::Job {
            v: VERSION,
            roots: inner.roots.clone(),
            source: inner.source.clone(),
            counts: inner.counts.clone(),
            scan_ms: inner.scan_ms,
        })?;
        for d in &inner.dirs {
            put(&Line::Dir {
                p: d.path.clone(),
                r: d.rel.clone(),
            })?;
        }
        for e in &inner.entries {
            put(&Line::Entry { e: e.clone() })?;
        }
        put(&Line::Dest { p: to.into() })?;
        put(&Line::Ready)?;
        let f = w.into_inner().map_err(|e| e.into_error())?;
        f.sync_all()?;
        // Windows cannot rename open files
        drop(f);
        fs::rename(&temp, &path)?;
        let mut file = OpenOptions::new().write(true).open(&path)?;
        let len = file.seek(SeekFrom::End(0))?;
        Ok(Self {
            inner: Mutex::new(inner),
            journal: Mutex::new(Journal { file, len }),
            path,
            imported: Mutex::new(Imported::load(state.join(BOOK))),
        }
        .remember())
    }

    /// The batch from last time, if there is one.
    pub fn open(state: &Path) -> std::io::Result<Option<Self>> {
        let path = state.join("batch.jsonl");
        let mut f = match OpenOptions::new().read(true).write(true).open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let mut inner = Inner::default();
        let (mut good, mut ready) = (0u64, false);
        let mut r = BufReader::new(&f);
        let mut line = Vec::new();
        loop {
            line.clear();
            r.read_until(b'\n', &mut line)?;
            // The end, a line cut off by a crash, or (after a power cut) garbage: nothing after it counts.
            if line.last() != Some(&b'\n') {
                break;
            }
            let Ok(l) = serde_json::from_slice::<Line>(&line) else {
                break;
            };
            if matches!(l, Line::Job { v, .. } if v != VERSION) {
                return Ok(None);
            }
            ready |= matches!(l, Line::Ready);
            inner.apply(l);
            good += line.len() as u64;
        }
        drop(r);
        if !ready || inner.dests.is_empty() {
            return Ok(None);
        }
        f.set_len(good)?;
        f.seek(SeekFrom::End(0))?;
        inner.taken = inner
            .entries
            .iter()
            .filter(|e| !e.stem.is_empty())
            .map(|e| inner.key_of(e, &e.stem))
            .collect();
        Ok(Some(
            Self {
                inner: Mutex::new(inner),
                journal: Mutex::new(Journal { file: f, len: good }),
                path,
                imported: Mutex::new(Imported::load(state.join(BOOK))),
            }
            .remember(),
        ))
    }

    /// Every new folder also remembers what Photos got from it.
    fn remember(self) -> Self {
        let dests = lock(&self.inner).dests.clone();
        for d in dests {
            lock(&self.imported).learn(&d);
        }
        self
    }

    /// Forget the batch. The files it made stay, and so does the book of imports.
    pub fn forget(self) {
        let Self { path, journal, .. } = self;
        drop(journal);
        let _ = fs::remove_file(path);
    }

    fn log(&self, l: &Line) -> std::io::Result<()> {
        let mut t = serde_json::to_vec(l).map_err(text)?;
        t.push(b'\n');
        lock(&self.journal).put(&t)
    }

    /// Write it down first, then believe it.
    fn record(&self, l: Line) -> std::io::Result<()> {
        self.log(&l)?;
        lock(&self.inner).apply(l);
        Ok(())
    }

    pub(crate) fn begin(&self, i: u32, n: OsString, d: u16, fresh: bool) -> std::io::Result<()> {
        self.record(Line::Begin { i, n, d, fresh })
    }
    pub(crate) fn finished(
        &self,
        i: u32,
        n: OsString,
        d: u16,
        made: Finished,
    ) -> std::io::Result<()> {
        self.record(Line::Done { i, n, d, made })
    }
    pub(crate) fn failed(&self, i: u32, c: Code, m: String) -> std::io::Result<()> {
        self.record(Line::Fail { i, c, m })
    }
    pub(crate) fn ran(&self, t: Duration) -> std::io::Result<()> {
        let ms = t.as_millis() as u64;
        self.record(Line::Ran { ms })?;
        lock(&self.journal).file.sync_data()
    }
    /// Whatever is pending has to wait until [`Job::take`]. `end`: the user does not want it at all.
    pub fn hold(&self, end: bool) -> std::io::Result<()> {
        self.record(Line::Hold { end })
    }
    pub fn take(&self) -> std::io::Result<()> {
        self.record(Line::Take)
    }

    /// Nothing to come back to next time?
    pub fn closed(&self) -> bool {
        let g = lock(&self.inner);
        let any = |s: State| g.entries.iter().any(|e| e.state == s);
        !any(State::Pending) && (g.ended || !any(State::Left))
    }
    pub fn dest(&self) -> PathBuf {
        lock(&self.inner).dests.last().cloned().unwrap_or_default()
    }
    /// All folders that hold results, the current one last.
    pub fn dests(&self) -> Vec<PathBuf> {
        let g = lock(&self.inner);
        let used: BTreeSet<u16> = g.done().map(|e| e.dest).collect();
        let last = g.dests.len().saturating_sub(1);
        g.dests
            .iter()
            .enumerate()
            .filter(|(i, _)| *i == last || used.contains(&(*i as u16)))
            .map(|(_, p)| p.clone())
            .collect()
    }
    pub fn source(&self) -> PathBuf {
        lock(&self.inner).source.clone()
    }
    pub fn roots(&self) -> Vec<PathBuf> {
        lock(&self.inner).roots.clone()
    }
    pub fn counts(&self) -> Counts {
        lock(&self.inner).counts.clone()
    }
    /// Time spent converting so far, and looking.
    pub fn times(&self) -> (Duration, Duration) {
        let g = lock(&self.inner);
        (g.ran, Duration::from_millis(g.scan_ms))
    }

    pub fn tally(&self) -> Tally {
        let g = lock(&self.inner);
        let mut t = g.tally();
        let books = lock(&self.imported);
        for e in g.done() {
            let Some(p) = &e.pair else { continue };
            t.imported += u64::from(books.done.contains(p));
            if books.unsure.contains(p) {
                t.unsure += 1;
                let name = || e.stem.to_string_lossy().into_owned();
                t.unsure_name.get_or_insert_with(name);
            }
        }
        t
    }

    /// Put the rest somewhere else. What is done stays where it is.
    pub fn set_dest(&self, to: &Path) -> std::io::Result<()> {
        if self.dest() == to {
            return Ok(());
        }
        self.tidy();
        self.record(Line::Dest { p: to.into() })?;
        lock(&self.imported).learn(to);
        Ok(())
    }

    /// Remove what a killed run left behind: temporary files, and movies whose photo was never written. Only
    /// looks into folders of its own where work had begun and was not finished.
    pub fn tidy(&self) {
        let g = lock(&self.inner);
        let mut seen = BTreeSet::new();
        for e in g
            .entries
            .iter()
            .filter(|e| matches!(e.state, State::Pending | State::Left))
        {
            let Some((stem, d, fresh)) = &e.begun else {
                continue;
            };
            let Some(root) = g.dests.get(*d as usize).filter(|p| dest::is_marked(p)) else {
                continue;
            };
            let rel = g.rel(e);
            for folder in [root.join(&rel), root.join(names::safe_path(&rel))] {
                if seen.insert(folder.clone()) {
                    let _ = motion_core::remove_leftovers(&folder, Duration::ZERO);
                }
                if let ([movie, photo], true) = (&*e.results(&folder, stem), *fresh)
                    && photo.symlink_metadata().is_err()
                    && made_here(movie)
                {
                    let _ = fs::remove_file(movie);
                }
            }
        }
    }

    pub fn problems(&self, f: &Filter, from: usize, most: usize) -> Page<Row> {
        lock(&self.inner).rows().problems(f, from, most)
    }
    pub fn losses(&self, f: &Filter, from: usize, most: usize) -> Page<LossRow> {
        lock(&self.inner).rows().losses(f, from, most)
    }
    pub fn hints(&self, f: &Filter, from: usize, most: usize) -> Page<HintRow> {
        lock(&self.inner).rows().hints(f, from, most)
    }
    /// The original's full path.
    pub fn path_of(&self, i: u32) -> Option<PathBuf> {
        let g = lock(&self.inner);
        let e = g.entries.get(i as usize)?;
        Some(g.path(&e.file))
    }
    /// Live Photos that Photos has not got yet, each content once.
    pub fn to_import(&self) -> Vec<Import> {
        let g = lock(&self.inner);
        let books = lock(&self.imported);
        let mut seen = HashSet::new();
        g.done()
            .filter_map(|e| {
                let pair = e.pair.clone().filter(|p| !books.knows(p))?;
                let root = g.dests.get(e.dest as usize)?;
                match &*e.results(&root.join(&e.made), &e.stem) {
                    [m, p] if m.is_file() && p.is_file() && seen.insert(pair.clone()) => {
                        Some(Import {
                            pair,
                            photo: p.clone(),
                            movie: m.clone(),
                            root: root.clone(),
                            sums: e.sums.clone(),
                        })
                    }
                    _ => None,
                }
            })
            .collect()
    }
    /// Has to be called, and to succeed, before Photos is asked.
    pub fn importing(&self, x: &Import) -> std::io::Result<()> {
        lock(&self.imported).mark('?', &x.pair, &x.root)
    }
    pub fn import_ended(&self, x: &Import, taken: bool) -> std::io::Result<()> {
        lock(&self.imported).mark(if taken { '+' } else { '-' }, &x.pair, &x.root)
    }

    /// Look again at the problems that match and make work of those that are solved. Returns how many. Whatever
    /// else was still pending has to wait: only these were asked for.
    pub fn retry(&self, f: &Filter, control: &Control) -> std::io::Result<u64> {
        type Again = (u32, Entry, PathBuf, Option<PathBuf>);
        let list: Vec<Again> = {
            let g = lock(&self.inner);
            let page = g.rows().problems(f, 0, usize::MAX);
            let rows = page.rows.iter().filter(|r| r.retry);
            rows.filter_map(|r| {
                let e = g.entries.get(r.i as usize)?;
                let movie = e.movie.as_ref().map(|m| g.path(m));
                Some((r.i, e.clone(), g.path(&e.file), movie))
            })
            .collect()
        };
        let waiting = lock(&self.inner)
            .entries
            .iter()
            .any(|e| e.state == State::Pending);
        if waiting {
            self.hold(false)?;
        }
        let (mut n, mut b, mut near) = (0, Buffers::default(), Folders::default());
        for (i, e, path, movie) in list {
            if control.stopped() {
                break;
            }
            if e.folder {
                n += self.reopen(i, &e, path, control)?;
                continue;
            }
            let new = again(&e, &path, &mut b, &mut near, movie);
            let new = {
                let mut g = lock(&self.inner);
                g.named(new)
            };
            n += u64::from(new.state == State::Pending);
            self.record(Line::Set { i, e: new })?;
        }
        if n == 0 && waiting {
            self.take()?;
        }
        Ok(n)
    }

    /// A folder that could not be read before.
    fn reopen(&self, i: u32, e: &Entry, path: PathBuf, control: &Control) -> std::io::Result<u64> {
        if let Err(x) = fs::read_dir(&path) {
            let code = crate::scan::fault_code(fault(&x));
            self.record(Line::Fail {
                i,
                c: code,
                m: x.to_string(),
            })?;
            return Ok(0);
        }
        let rel = lock(&self.inner).rel(e).join(&e.file.name);
        let start = Start {
            path,
            rel,
            file: None,
        };
        let Some((dirs, entries, counts)) = go(vec![start], control, &mut |_: &Progress| {}) else {
            return Ok(0);
        };
        let shift = lock(&self.inner).dirs.len() as u32;
        for d in dirs {
            self.record(Line::Dir {
                p: d.path,
                r: d.rel,
            })?;
        }
        let mut n = 0;
        for mut x in entries {
            x.file.dir += shift;
            if let Some(m) = &mut x.movie {
                m.dir += shift;
            }
            let x = lock(&self.inner).named(x);
            n += u64::from(x.state == State::Pending);
            self.record(Line::Entry { e: x })?;
        }
        let mut c = self.counts();
        c.add(&counts);
        self.record(Line::Counts { counts: c })?;
        let fine = Entry {
            state: State::Fine,
            ..e.clone()
        };
        self.record(Line::Set { i, e: fine })?;
        Ok(n)
    }
}

/// The converter's own identifiers are UUIDs of version 8; phones make version 4. So a movie that somebody else
/// put under this name is never touched.
fn made_here(movie: &Path) -> bool {
    movie.symlink_metadata().is_ok_and(|m| m.is_file())
        && motion_core::inspect_video_file(movie).is_ok_and(|v| {
            v.content_id
                .is_some_and(|id| id.as_bytes().get(14) == Some(&b'8'))
        })
}

/// What an entry has become since it failed.
fn again(
    e: &Entry,
    path: &Path,
    b: &mut Buffers,
    near: &mut Folders,
    movie: Option<PathBuf>,
) -> Entry {
    let folder = path.parent().unwrap_or(path);
    let (l, stamp, _) = look(path, b);
    let mut n = e.clone();
    n.file.stamp = stamp;
    n.begun = None;
    let half = |mut n: Entry, why: &str| {
        n.state = State::Failed {
            code: Code::Half,
            detail: why.into(),
        };
        n
    };
    let ok = |mut n: Entry| {
        n.state = State::Pending;
        n.at_scan = false;
        n
    };
    let pair = |mut n: Entry, notes: Result<Notes, (Code, String)>| match notes {
        Ok(x) => {
            (n.lost, n.hints) = (x.lost, x.hints);
            ok(n)
        }
        Err((code, detail)) => {
            n.state = State::Failed { code, detail };
            n
        }
    };
    match l {
        Look::Bad(code, detail) => {
            n.state = State::Failed { code, detail };
            n
        }
        Look::Clip { jpeg, notes } => {
            (n.way, n.movie, n.jpeg) = (Some(Way::Iphone), None, jpeg);
            (n.lost, n.hints) = (notes.lost, notes.hints);
            ok(n)
        }
        Look::Still { jpeg, id, .. } => match near.partner(folder, &id, true, &n.file.name) {
            Some((name, stamp, _)) => {
                let dir = n.file.dir;
                let notes = forecast(path, Some(&folder.join(&name)));
                (n.way, n.jpeg) = (Some(Way::Samsung), jpeg);
                n.movie = Some(Src { dir, name, stamp });
                pair(n, notes)
            }
            // its movie may be in another folder, as it was before
            None => match (&mut n.movie, movie.map(|p| (look(&p, b), p))) {
                (Some(m), Some(((Look::Movie { id: i }, stamp, _), p))) if i == id => {
                    m.stamp = stamp;
                    pair(n, forecast(path, Some(&p)))
                }
                _ => half(n, NO_MOVIE),
            },
        },
        Look::Movie { id } => match near.partner(folder, &id, false, &n.file.name) {
            Some((name, stamp, Look::Still { jpeg, .. })) => {
                let dir = n.file.dir;
                let notes = forecast(&folder.join(&name), Some(path));
                let movie = std::mem::replace(&mut n.file, Src { dir, name, stamp });
                (n.way, n.jpeg, n.movie) = (Some(Way::Samsung), jpeg, Some(movie));
                pair(n, notes)
            }
            _ => half(n, NO_PHOTO),
        },
        Look::Plain | Look::Video | Look::Other => {
            n.state = State::Fine;
            n
        }
    }
}

impl Inner {
    pub fn path(&self, s: &Src) -> PathBuf {
        let d = self.dirs.get(s.dir as usize);
        d.map_or_else(PathBuf::new, |d| d.path.join(&s.name))
    }
    pub fn rel(&self, e: &Entry) -> PathBuf {
        let d = self.dirs.get(e.file.dir as usize);
        d.map_or_else(PathBuf::new, |d| d.rel.clone())
    }
    pub fn key_of(&self, e: &Entry, stem: &std::ffi::OsStr) -> String {
        key(&self.rel(e), stem)
    }
    fn done(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.state == State::Done)
    }

    /// Give every entry that will be converted a name of its own.
    fn name_all(&mut self) {
        for i in 0..self.entries.len() {
            if let Some(e) = self.entries.get(i).cloned() {
                let e = self.named(e);
                if let Some(x) = self.entries.get_mut(i) {
                    *x = e;
                }
            }
        }
    }
    fn named(&mut self, mut e: Entry) -> Entry {
        if e.state != State::Pending || !e.stem.is_empty() {
            return e;
        }
        let stem = Path::new(&e.file.name).file_stem().unwrap_or_default();
        let stem = stem.to_os_string();
        for n in 1.. {
            let s = numbered(&stem, n);
            if self.taken.insert(self.key_of(&e, &s)) {
                e.stem = s;
                break;
            }
        }
        e
    }
    /// The next free name after one turned out to be taken by a file that is not ours.
    pub fn rename(&mut self, i: u32, n: &mut u32) -> Option<OsString> {
        let e = self.entries.get(i as usize)?.clone();
        let stem = Path::new(&e.file.name).file_stem().unwrap_or_default();
        loop {
            *n += 1;
            if *n > 9999 {
                return None;
            }
            let s = numbered(stem, *n);
            if self.taken.insert(self.key_of(&e, &s)) {
                return Some(s);
            }
        }
    }

    fn apply(&mut self, l: Line) {
        let set = |list: &mut Vec<Entry>, i: u32, f: &mut dyn FnMut(&mut Entry)| {
            if let Some(e) = list.get_mut(i as usize) {
                f(e);
            }
        };
        match l {
            Line::Job {
                roots,
                source,
                counts,
                scan_ms,
                ..
            } => {
                (self.roots, self.source, self.counts, self.scan_ms) =
                    (roots, source, counts, scan_ms);
            }
            Line::Dir { p, r } => self.dirs.push(Dir { path: p, rel: r }),
            Line::Entry { e } => self.entries.push(e),
            Line::Ready => {}
            Line::Dest { p } => self.dests.push(p),
            Line::Begin { i, n, d, fresh } => set(&mut self.entries, i, &mut |e| {
                // seen free once is enough: from then on what is there is ours
                let was = e
                    .begun
                    .as_ref()
                    .is_some_and(|b| b.0 == n && b.1 == d && b.2);
                e.stem = n.clone();
                e.begun = Some((n.clone(), d, fresh || was));
            }),
            Line::Done { i, n, d, made } => set(&mut self.entries, i, &mut |e| {
                e.state = State::Done;
                (e.stem, e.dest) = (n.clone(), d);
                (e.lost, e.hints) = (made.lost.clone(), made.hints.clone());
                (e.made, e.pair, e.known) = (made.folder.clone(), made.pair.clone(), made.known);
                e.sums = made.sums.clone();
                e.begun = None;
            }),
            Line::Fail { i, c, m } => set(&mut self.entries, i, &mut |e| {
                e.state = State::Failed {
                    code: c,
                    detail: m.clone(),
                };
                e.begun = None;
            }),
            Line::Set { i, e: new } => set(&mut self.entries, i, &mut |e| *e = new.clone()),
            Line::Counts { counts } => self.counts = counts,
            Line::Ran { ms } => self.ran += Duration::from_millis(ms),
            Line::Hold { end } => {
                self.ended |= end;
                self.swap(&State::Pending, &State::Left);
            }
            Line::Take => {
                self.ended = false;
                self.swap(&State::Left, &State::Pending);
            }
        }
    }

    fn swap(&mut self, from: &State, to: &State) {
        for e in self.entries.iter_mut().filter(|e| e.state == *from) {
            e.state = to.clone();
        }
    }

    fn tally(&self) -> Tally {
        tally(&self.entries)
    }

    fn rows(&self) -> Rows<'_> {
        Rows {
            dirs: &self.dirs,
            entries: &self.entries,
        }
    }
}

/// Lists for the windows, before and after a batch has begun.
struct Rows<'a> {
    dirs: &'a [Dir],
    entries: &'a [Entry],
}

impl Rows<'_> {
    fn row(&self, i: usize, e: &Entry) -> Option<Row> {
        let State::Failed { code, detail } = &e.state else {
            return None;
        };
        Some(Row {
            i: i as u32,
            name: e.file.name.to_string_lossy().into_owned(),
            folder: self.folder(e),
            code: *code,
            retry: code.retry(),
            detail: detail.clone(),
            at_scan: e.at_scan,
        })
    }
    fn folder(&self, e: &Entry) -> String {
        let d = self.dirs.get(e.file.dir as usize);
        d.map_or_else(String::new, |d| d.path.to_string_lossy().into_owned())
    }
    fn problems(&self, f: &Filter, from: usize, most: usize) -> Page<Row> {
        page(
            self.entries,
            from,
            most,
            |i, e| self.row(i, e),
            |r| {
                (
                    f.has(&[r.code.name()]) && f.finds(&r.name, &r.folder),
                    r.retry,
                )
            },
        )
    }
    fn hints(&self, f: &Filter, from: usize, most: usize) -> Page<HintRow> {
        let row = |i: usize, e: &Entry| {
            // the same ones as in the bill
            let shown = matches!(e.state, State::Done | State::Pending) && !e.hints.is_empty();
            shown.then(|| HintRow {
                i: i as u32,
                name: e.file.name.to_string_lossy().into_owned(),
                folder: self.folder(e),
                notes: e.hints.clone(),
            })
        };
        page(self.entries, from, most, row, |r| {
            let words: Vec<&str> = r.notes.iter().map(|n| &*n.code).collect();
            (f.has(&words) && f.finds(&r.name, &r.folder), false)
        })
    }
    fn losses(&self, f: &Filter, from: usize, most: usize) -> Page<LossRow> {
        let row = |i: usize, e: &Entry| {
            let shown =
                matches!(e.state, State::Done | State::Pending | State::Left) && !e.lost.is_empty();
            shown.then(|| LossRow {
                i: i as u32,
                name: e.file.name.to_string_lossy().into_owned(),
                folder: self.folder(e),
                keep: e.keep_original(),
                notes: e.lost.clone(),
            })
        };
        page(self.entries, from, most, row, |r| {
            let mut words = Vec::new();
            if r.keep {
                words.push("keep");
            } else if r.notes.iter().any(|n| n.code != SPOILED) {
                words.push("minor");
            }
            if r.notes.iter().any(|n| n.code == SPOILED) {
                words.push(SPOILED);
            }
            // only what matters can be picked by name
            words.extend(r.notes.iter().filter(|n| n.important).map(|n| &*n.code));
            (f.has(&words) && f.finds(&r.name, &r.folder), false)
        })
    }
}

impl Filter {
    fn has(&self, words: &[&str]) -> bool {
        self.kinds.is_empty() || words.iter().any(|w| self.kinds.iter().any(|k| k == w))
    }
    fn finds(&self, name: &str, folder: &str) -> bool {
        let t = self.text.trim().to_lowercase();
        t.is_empty() || name.to_lowercase().contains(&t) || folder.to_lowercase().contains(&t)
    }
}

fn page<T>(
    list: &[Entry],
    from: usize,
    most: usize,
    row: impl Fn(usize, &Entry) -> Option<T>,
    fits: impl Fn(&T) -> (bool, bool),
) -> Page<T> {
    let mut p = Page {
        rows: Vec::new(),
        shown: 0,
        all: 0,
        retry: 0,
    };
    for (i, e) in list.iter().enumerate() {
        let Some(r) = row(i, e) else { continue };
        p.all += 1;
        let (fits, retry) = fits(&r);
        if fits {
            if p.shown >= from as u64 && p.rows.len() < most {
                p.rows.push(r);
            }
            p.shown += 1;
            p.retry += u64::from(retry);
        }
    }
    p
}

pub(crate) fn tally(list: &[Entry]) -> Tally {
    let mut t = Tally::default();
    for e in list {
        if e.state == State::Fine {
            continue;
        }
        if e.at_scan {
            t.before += 1;
            if let Some(c) = e.code() {
                *t.before_by.entry(c.name()).or_default() += 1;
            }
            continue;
        }
        t.total += 1;
        let iphone = u64::from(e.way == Some(Way::Iphone));
        t.to_iphone += iphone;
        t.to_samsung += 1 - iphone;
        match &e.state {
            State::Done => {
                t.done += 1;
                t.done_iphone += iphone;
                t.done_samsung += 1 - iphone;
                t.known += u64::from(e.known);
                t.spoiled += u64::from(e.lost.iter().any(|n| n.code == SPOILED));
            }
            State::Left => {
                t.left += 1;
                continue;
            }
            State::Pending => {
                t.pending += 1;
                t.bytes_left += e.file.stamp.0 + e.movie.as_ref().map_or(0, |m| m.stamp.0);
            }
            State::Failed { code, .. } => {
                t.failed += 1;
                *t.failed_by.entry(code.name()).or_default() += 1;
                continue;
            }
            State::Fine => {}
        }
        let hints: BTreeSet<&str> = e.hints.iter().map(|n| &*n.code).collect();
        t.hinted += u64::from(!hints.is_empty());
        for k in hints {
            *t.hint_by.entry(k.to_string()).or_default() += 1;
        }
        if e.keep_original() {
            t.keep += 1;
            let kinds: HashMap<&str, ()> = e
                .lost
                .iter()
                .filter(|n| n.important)
                .map(|n| (&*n.code, ()))
                .collect();
            for k in kinds.keys() {
                *t.keep_by.entry(k.to_string()).or_default() += 1;
            }
        } else if e.lost.iter().any(|n| n.code != SPOILED) {
            t.minor += 1;
        }
    }
    t
}

impl Found {
    pub fn tally(&self) -> Tally {
        tally(&self.entries)
    }
    fn rows(&self) -> Rows<'_> {
        Rows {
            dirs: &self.dirs,
            entries: &self.entries,
        }
    }
    pub fn problems(&self, f: &Filter, from: usize, most: usize) -> Page<Row> {
        self.rows().problems(f, from, most)
    }
    pub fn losses(&self, f: &Filter, from: usize, most: usize) -> Page<LossRow> {
        self.rows().losses(f, from, most)
    }
    pub fn hints(&self, f: &Filter, from: usize, most: usize) -> Page<HintRow> {
        self.rows().hints(f, from, most)
    }
    pub fn path_of(&self, i: u32) -> Option<PathBuf> {
        let e = self.entries.get(i as usize)?;
        let d = self.dirs.get(e.file.dir as usize)?;
        Some(d.path.join(&e.file.name))
    }
    /// The first few, for a short batch: name, bytes, direction.
    pub fn first(&self, n: usize) -> Vec<(String, u64, Way)> {
        let ready = self.entries.iter().filter(|e| e.state == State::Pending);
        ready
            .take(n)
            .filter_map(|e| {
                let size = e.file.stamp.0 + e.movie.as_ref().map_or(0, |m| m.stamp.0);
                Some((e.file.name.to_string_lossy().into_owned(), size, e.way?))
            })
            .collect()
    }
    /// What the new folder is named after: the folder everything is in, or the first one chosen.
    pub fn source(&self) -> PathBuf {
        let first = || self.roots.first().cloned().unwrap_or_default();
        self.base.clone().unwrap_or_else(first)
    }
}
