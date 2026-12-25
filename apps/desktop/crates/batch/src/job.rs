//! One batch: what there is to do, what has been done, and a journal of it on disk.
//!
//! The journal is a text file with one JSON object per line that is only ever appended to. If the program is
//! killed, at worst the last line is missing; the converter recognises files that are finished already, so
//! doing the last step again changes nothing.
use crate::books::Imported;
use crate::disk::{Code, Stamp, fault};
use crate::halves::Half;
use crate::names::{self, key, numbered};
use crate::plan::{self, Plan, SUFFIXES, Where, Which, suffixed};
use crate::run::SPOILED;
use crate::scan::{
    Buffers, Counts, Dir, Folders, Found, Look, NO_MOVIE, NO_PHOTO, Progress, Start, forecast, go,
    look,
};
use crate::{Control, books, lock, reach};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64};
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

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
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
    /// Could be converted, but the user wants the other direction only. Left alone.
    Skipped,
}

/// What became of the original.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fate {
    /// It is where it was.
    #[default]
    Untouched,
    /// About to go to the trash. If this is all that is known, the program died in between.
    Moving,
    Moved,
    /// It should have gone, but stayed. One of [`crate::STAYS`].
    Stayed {
        why: String,
        detail: String,
    },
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
    /// Content of the original when it was converted, photo first. Not in the notes of 1.1.0 and before.
    #[serde(default)]
    pub from: Vec<String>,
    /// One of its files belongs to another photo as well.
    #[serde(default)]
    pub shared: bool,
    /// This batch has offered the result to Photos.
    #[serde(default)]
    pub asked: bool,
    /// The result was only made for Photos and has been removed again.
    #[serde(default)]
    pub cleared: bool,
    #[serde(default)]
    pub fate: Fate,
    /// Where in the trash its files went, in the order in which they go: the movie, then the photo.
    #[serde(default, with = "names::list")]
    pub went: Vec<PathBuf>,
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
            from: Vec::new(),
            shared: false,
            asked: false,
            cleared: false,
            fate: Fate::Untouched,
            went: vec![],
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
pub(crate) enum Line {
    Job {
        v: u32,
        #[serde(default)]
        plan: Plan,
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
        /// Temporary files that could not be deleted, and those that are not there any more. In this line, because
        /// earlier versions take a line that they do not know for the end of the notes, but not a field.
        #[serde(default, with = "names::list", skip_serializing_if = "Vec::is_empty")]
        left: Vec<PathBuf>,
        #[serde(default, with = "names::list", skip_serializing_if = "Vec::is_empty")]
        clean: Vec<PathBuf>,
    },
    /// What is pending has to wait. `end`: because the user ended the batch.
    Hold {
        end: bool,
    },
    /// What had to wait is pending again.
    Take,
    /// The user chose differently while the batch was stopped.
    Plan {
        plan: Plan,
    },
    /// Photos is going to be asked to take this result.
    Ask {
        i: u32,
    },
    Cleared {
        i: u32,
    },
    /// The original is about to go to the trash.
    Move {
        i: u32,
        /// So many of its files went before, and for certain. 1.1.0 went on with a pair that was cut off.
        #[serde(default)]
        went: usize,
    },
    /// One of its files is there now.
    Went {
        i: u32,
        #[serde(with = "names::os")]
        p: PathBuf,
    },
    Moved {
        i: u32,
    },
    Stay {
        i: u32,
        why: String,
        detail: String,
    },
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
    #[serde(default)]
    pub from: Vec<String>,
    pub lost: Vec<Note>,
    #[serde(default)]
    pub hints: Vec<Note>,
}

/// 3 since 1.1, which knows more lines. An older program does not open such a journal, instead of reading half.
const VERSION: u32 = 3;
/// 1.0 wrote these. They are read as a batch with the choices 1.0 had.
const OLDEST: u32 = 2;

#[derive(Default)]
pub(crate) struct Inner {
    pub plan: Plan,
    pub roots: Vec<PathBuf>,
    /// What the new folder is named after.
    pub source: PathBuf,
    pub counts: Counts,
    pub scan_ms: u64,
    pub dirs: Vec<Dir>,
    pub entries: Vec<Entry>,
    /// New folders, the current one last. An empty path stands for "beside each original".
    pub dests: Vec<PathBuf>,
    pub ran: Duration,
    /// The user does not want the rest.
    pub ended: bool,
    /// Names promised to a result, below the new folder.
    pub taken: HashSet<String>,
    /// What may have been left in folders that new files do not go to any more.
    pub halves: Vec<Half>,
    /// Temporary files that could not be deleted when their photo was finished.
    pub parts: Vec<PathBuf>,
}

pub struct Job {
    pub(crate) inner: Mutex<Inner>,
    journal: Mutex<Journal>,
    path: PathBuf,
    pub(crate) imported: Mutex<Imported>,
    /// The folder that could not be looked into when the batch stopped for that.
    pub(crate) shut: Mutex<Option<PathBuf>>,
    /// Entries whose new files could not be read when they were to be compared.
    pub(crate) unread: Mutex<HashSet<u32>>,
    /// New folders that are not there any more.
    pub(crate) gone: Mutex<HashSet<PathBuf>>,
    /// How often anybody has begun to look at originals, and the latest of those looks that was told.
    pub(crate) looks: AtomicU64,
    pub(crate) told: Mutex<u64>,
    /// It was tried to clean folders that are not used any more.
    pub(crate) swept: AtomicBool,
    /// Movies that were left there, because they may be the user's.
    pub(crate) unsure: Mutex<Vec<(Half, Vec<PathBuf>)>>,
    /// Originals that the system gave up on while it was asked for them. They come last.
    pub(crate) slow: Mutex<HashSet<u32>>,
    /// Disks that the system has just given up on.
    pub(crate) lately: reach::Lately,
}

/// A new Live Photo for the Photos app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub i: u32,
    pub pair: String,
    pub photo: PathBuf,
    pub movie: PathBuf,
    root: PathBuf,
    sums: Vec<String>,
}

impl Import {
    /// Reads both files completely. Whatever is not what the converter wrote does not go to Photos.
    pub fn intact(&self) -> bool {
        matches!(self.again(), books::Again::Same)
    }
    pub(crate) fn again(&self) -> books::Again {
        books::again(&[&self.movie, &self.photo], &self.sums)
    }
    /// Are its files there, or can that not be told now?
    pub(crate) fn may(&self) -> bool {
        [&self.movie, &self.photo]
            .into_iter()
            .all(|f| match reach::meta(f) {
                Ok(m) => m.is_file(),
                Err(e) => !crate::after::is_gone(f, &self.root, &e),
            })
    }
    /// The new folder it is in.
    pub(crate) fn root(&self) -> &Path {
        &self.root
    }
}

struct Journal {
    file: File,
    len: u64,
    /// Longer lines do not fit any more.
    #[cfg(any(test, feature = "testing"))]
    room: usize,
}

impl Journal {
    /// All of the line or nothing: a full disk must not leave half a line that later ones are glued to.
    fn put(&mut self, line: &[u8]) -> std::io::Result<()> {
        let _pen = crate::pen()?;
        #[cfg(any(test, feature = "testing"))]
        if line.len() > self.room {
            return Err(std::io::ErrorKind::StorageFull.into());
        }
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
    /// Not wanted this time, because they are for the other phone already.
    pub skipped: u64,
    /// Everything that can be converted, wanted or not.
    pub from_samsung: u64,
    pub from_iphone: u64,
    /// Motion photos of other makers, by what the photo itself says.
    pub makers: BTreeMap<String, u64>,
    /// Originals that may go to the trash if the user wants that: at most so many.
    pub movable: u64,
    /// Originals that stay for certain only because another photo uses the same movie. Those that also lose
    /// something important are in `keep`, so `movable + keep + shared` is everything converted or about to be.
    pub shared: u64,
    /// Originals in the trash.
    pub moved: u64,
    /// Originals that stayed although the user chose to move them, and why. Without what was never converted.
    pub stayed: u64,
    pub stay_by: BTreeMap<String, u64>,
    /// In `stay_by`, but not in `stayed`: not where they were, and not known to be in the trash either.
    pub vanished: u64,
    /// What was added to the names of those that are beside their originals. Results of an earlier batch are used
    /// under the name that they got then, which may be in the other language.
    pub endings: BTreeSet<String>,
    /// New files that are beside their originals. The rest of that batch may have gone into a folder.
    pub beside: u64,
    /// Their turn has not come yet.
    pub to_move: u64,
    /// In `to_move`: the program was killed, or the disk pulled out, while these were being moved. A movie may be in
    /// the trash already while its photo is not.
    pub cut: u64,
    /// New Live Photos that Photos has not got, though they were meant for it.
    pub not_in_photos: u64,
    /// Photos had these from an earlier batch, so they were not added again.
    pub photos_before: u64,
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

/// One line in the list of what was passed over on purpose.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkipRow {
    pub i: u32,
    pub name: String,
    /// The other half of a Live Photo.
    pub movie: Option<String>,
    pub folder: String,
    /// `iphone`, `samsung` (it is for that phone already) or `coming` (another maker).
    pub why: &'static str,
    /// Another maker's name, as the photo gives it. Empty if it does not say.
    pub maker: String,
}

/// One line in the list of originals that were to be moved and stayed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct StayRow {
    pub i: u32,
    pub name: String,
    pub folder: String,
    pub why: String,
    pub detail: String,
    /// If nobody can say where all of the original is, or it is torn apart: which of its files went to the trash and
    /// are not back.
    pub went: Vec<String>,
    /// Its move was cut off, and it is not written down yet how that ended.
    pub cut: bool,
    /// It is a photo and its movie, not a single file.
    pub pair: bool,
    /// Where its new files are, if the original is nowhere to be seen.
    pub made: Vec<String>,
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
    /// Begin a batch as 1.0 did: both ways, into a new folder, originals untouched.
    pub fn create(state: &Path, found: Found, source: &Path, to: &Path) -> std::io::Result<Self> {
        Self::begin_with(state, found, source, to, Plan::default())
    }

    /// Begin a batch. Nothing is remembered on disk before this. `to` does not matter beside originals.
    pub fn begin_with(
        state: &Path,
        found: Found,
        source: &Path,
        to: &Path,
        plan: Plan,
    ) -> std::io::Result<Self> {
        let to = if plan.place == Where::Beside {
            Path::new("")
        } else {
            to
        };
        let mut inner = Inner {
            plan,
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
        let pen = crate::pen()?;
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
            plan: inner.plan.clone(),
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
        reach::sync(&f, true)?;
        // Windows cannot rename open files
        drop(f);
        fs::rename(&temp, &path)?;
        let mut file = OpenOptions::new().write(true).open(&path)?;
        let len = file.seek(SeekFrom::End(0))?;
        drop(pen);
        Ok(Self {
            inner: Mutex::new(inner),
            journal: Mutex::new(Journal {
                file,
                len,
                #[cfg(any(test, feature = "testing"))]
                room: usize::MAX,
            }),
            path,
            imported: Mutex::new(Imported::load(state.join(BOOK))),
            shut: Mutex::default(),
            unread: Mutex::default(),
            gone: Mutex::default(),
            looks: AtomicU64::default(),
            told: Mutex::default(),
            swept: AtomicBool::default(),
            unsure: Mutex::default(),
            slow: Mutex::default(),
            lately: reach::Lately::default(),
        })
    }

    /// The batch from last time, if there is one.
    /// Are there notes of a batch? Looks nowhere else.
    pub fn noted(state: &Path) -> bool {
        state.join("batch.jsonl").exists()
    }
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
            if matches!(l, Line::Job { v, .. } if !(OLDEST..=VERSION).contains(&v)) {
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
        let pen = crate::pen()?;
        f.set_len(good)?;
        drop(pen);
        f.seek(SeekFrom::End(0))?;
        inner.taken = inner
            .entries
            .iter()
            .filter(|e| !e.stem.is_empty())
            .map(|e| inner.key_of(e, &e.stem))
            .collect();
        // Only what Photos has is cleared from a folder, so the notes know that as well, if the book was lost.
        let mut imported = Imported::load(state.join(BOOK));
        let cleared = inner.entries.iter().filter(|e| e.cleared);
        let mut gone = Imported::default();
        gone.done.extend(cleared.filter_map(|e| e.pair.clone()));
        imported.learn(&gone);
        // No disk but the one with the notes is asked here: the window shows nothing before this is over, and a server
        // that does not answer may take many minutes. See [`Job::look_around`].
        Ok(Some(Self {
            inner: Mutex::new(inner),
            journal: Mutex::new(Journal {
                file: f,
                len: good,
                #[cfg(any(test, feature = "testing"))]
                room: usize::MAX,
            }),
            path,
            imported: Mutex::new(imported),
            shut: Mutex::default(),
            unread: Mutex::default(),
            gone: Mutex::default(),
            looks: AtomicU64::default(),
            told: Mutex::default(),
            swept: AtomicBool::default(),
            unsure: Mutex::default(),
            slow: Mutex::default(),
            lately: reach::Lately::default(),
        }))
    }

    /// Every new folder also remembers what Photos got from it, in case the program's own book was lost. Asks them if
    /// there is something that Photos has not got as far as is known, and whether the folders on the way to Photos are
    /// there. May take long. Only a Mac has Photos: elsewhere nobody needs this. True if anything is new.
    pub fn look_around(&self) -> bool {
        let _work = self.at_work(None);
        let mut roots = lock(&self.inner).dests.clone();
        if self.imports().is_empty() {
            roots.clear();
        }
        let known = || {
            let books = lock(&self.imported);
            (books.done.len(), books.unsure.len(), self.dests())
        };
        let before = known();
        for r in roots.iter().rev() {
            // if it cannot be read, that is found out again before Photos is asked
            let _ = reach::is_dir(r) && self.learn(r);
        }
        self.see_gone();
        before != known()
    }
    /// This thread begins to ask the disks of this batch, or goes on with that.
    pub(crate) fn at_work(&self, control: Option<&crate::Control>) -> reach::Work {
        let work = reach::begin(&self.lately);
        let mut all = self.folders();
        all.extend(lock(&self.inner).dests.iter().cloned());
        reach::about(all, control);
        work
    }
    /// A disk was given up a moment ago, maybe for one file. Those that are needed are asked whether they are there.
    pub(crate) fn wake(&self) {
        let mut all = self.folders();
        all.push(self.dest());
        for p in all.iter().filter(|p| !p.as_os_str().is_empty()) {
            let _ = reach::alive(p);
        }
    }
    /// False if that folder cannot say it now.
    pub(crate) fn learn(&self, folder: &Path) -> bool {
        // read first: nobody has to wait for that disk to know what is known already
        let Ok(here) = Imported::inside(folder) else {
            return false;
        };
        lock(&self.imported).learn(&here);
        true
    }

    /// Forget the batch. The files it made stay, and so does the book of imports.
    pub fn forget(self) {
        let Self { path, journal, .. } = self;
        drop(journal);
        if let Ok(_pen) = crate::pen() {
            let _ = fs::remove_file(path);
        }
    }

    /// The disk with the notes is full: from now on only lines of up to so many bytes fit.
    #[cfg(any(test, feature = "testing"))]
    pub fn room_for_notes(&self, bytes: usize) {
        lock(&self.journal).room = bytes;
    }

    fn log(&self, l: &Line) -> std::io::Result<()> {
        let mut t = serde_json::to_vec(l).map_err(text)?;
        t.push(b'\n');
        lock(&self.journal).put(&t)
    }

    /// Write it down first, then believe it.
    pub(crate) fn record(&self, l: Line) -> std::io::Result<()> {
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
        let (left, clean) = (vec![], vec![]);
        self.record(Line::Ran { ms, left, clean })?;
        reach::sync(&lock(&self.journal).file, false)
    }
    /// These temporary files are still there, or are not any more.
    pub(crate) fn parts(&self, left: Vec<PathBuf>, clean: Vec<PathBuf>) -> std::io::Result<()> {
        match left.is_empty() && clean.is_empty() {
            true => Ok(()),
            false => self.record(Line::Ran { ms: 0, left, clean }),
        }
    }
    /// Whatever is pending has to wait until [`Job::take`]. `end`: the user does not want it at all.
    /// Like everything else, that counts only once it is written down.
    pub fn hold(&self, end: bool) -> std::io::Result<()> {
        self.record(Line::Hold { end })
    }
    /// The user wants the rest after all. Nothing else undoes that they stopped here.
    pub fn take(&self) -> std::io::Result<()> {
        self.record(Line::Take)
    }
    /// Before going on after a pause or in a new window. If nothing is left to do of what was asked for, the others
    /// that had to wait for it are next: some were tried again, and then it was paused. Not if the user stopped
    /// here: then what is left stays left, and going on only comes to the end.
    pub fn go_on(&self) -> std::io::Result<()> {
        let t = self.tally();
        if self.ended() || t.pending + t.to_move + t.not_in_photos > 0 {
            return Ok(());
        }
        self.take()
    }

    pub fn plan(&self) -> Plan {
        lock(&self.inner).plan.clone()
    }
    /// What was made for Photos stays in the new folder instead.
    pub fn keep_in_folder(&self) -> std::io::Result<()> {
        let plan = Plan {
            place: Where::Folder,
            ..self.plan()
        };
        self.record(Line::Plan { plan })
    }
    pub(crate) fn asking(&self, i: u32) -> std::io::Result<()> {
        // a batch of 1.0 has nothing that would depend on this
        if self.plan().place != Where::Library {
            return Ok(());
        }
        self.record(Line::Ask { i })
    }
    /// On the disk before the original is touched: a power cut must not make this forgotten.
    pub(crate) fn moving(&self, i: u32) -> std::io::Result<()> {
        self.record(Line::Move { i, went: 0 })?;
        reach::sync(&lock(&self.journal).file, false)
    }

    /// One of its files is in the trash; that is certain. On the disk before the next one is touched.
    pub(crate) fn went(&self, i: u32, to: &Path) -> std::io::Result<()> {
        self.record(Line::Went { i, p: to.into() })?;
        reach::sync(&lock(&self.journal).file, false)
    }

    /// Did the user stop here? Then no original moves any more, also not of what is tried again, until they
    /// choose to go on with the rest.
    pub fn ended(&self) -> bool {
        lock(&self.inner).ended
    }

    /// Nothing to come back to next time?
    pub fn closed(&self) -> bool {
        let g = lock(&self.inner);
        let any = |s: State| g.entries.iter().any(|e| e.state == s);
        if any(State::Pending) {
            return false;
        }
        let books = lock(&self.imported);
        let later = |e: &Entry| g.stays(e, &books) == Some("waiting") || g.not_in_photos(e, &books);
        let lost = |e: &Entry| g.stays(e, &books).is_some_and(crate::after::is_lost);
        g.ended || !any(State::Left) && !g.done().any(|e| later(e) || lost(e))
    }
    pub fn dest(&self) -> PathBuf {
        lock(&self.inner).dests.last().cloned().unwrap_or_default()
    }
    /// The folder on the way to Photos is taken away when it is empty. Looks, so that [`Job::dests`] does not have to.
    pub(crate) fn see_gone(&self) {
        let (library, dests) = {
            let g = lock(&self.inner);
            // nobody asks for the others, and their disks may not answer any more
            let used: HashSet<u16> = g.done().filter(|e| !e.cleared).map(|e| e.dest).collect();
            let last = g.dests.len().saturating_sub(1);
            let all = g.dests.iter().enumerate();
            let shown = all.filter(|(i, _)| *i == last || used.contains(&(*i as u16)));
            let shown: Vec<PathBuf> = shown.map(|(_, p)| p.clone()).collect();
            (g.plan.place == Where::Library, shown)
        };
        let _work = self.at_work(None);
        let away = |p: &PathBuf| !reach::is_dir(p);
        let gone = |p: &PathBuf| library && !p.as_os_str().is_empty() && away(p);
        let new = dests.into_iter().filter(gone).collect();
        *lock(&self.gone) = new;
    }
    /// All folders that hold results, the current one last. Not those that were gone when this was last looked at.
    pub fn dests(&self) -> Vec<PathBuf> {
        let g = lock(&self.inner);
        let used: BTreeSet<u16> = g.done().filter(|e| !e.cleared).map(|e| e.dest).collect();
        let last = g.dests.len().saturating_sub(1);
        let gone = lock(&self.gone);
        g.dests
            .iter()
            .enumerate()
            .filter(|(i, p)| {
                !p.as_os_str().is_empty() && (*i == last || used.contains(&(*i as u16)))
            })
            .filter(|(_, p)| !gone.contains(*p))
            .map(|(_, p)| p.clone())
            .collect()
    }
    pub fn source(&self) -> PathBuf {
        lock(&self.inner).source.clone()
    }
    pub fn roots(&self) -> Vec<PathBuf> {
        lock(&self.inner).roots.clone()
    }
    /// The same, but for a file that was chosen by itself, the folder it is in.
    pub(crate) fn folders(&self) -> Vec<PathBuf> {
        let g = lock(&self.inner);
        let folder = |r: &PathBuf| match g.dirs.iter().any(|d| d.path == *r) {
            true => r.clone(),
            false => reach::root_of(&[], r).to_path_buf(),
        };
        g.roots.iter().map(folder).collect()
    }
    /// Which folder nobody may look into, if [`crate::Stop::SourceDenied`] was the last word.
    pub fn shut(&self) -> Option<PathBuf> {
        lock(&self.shut).clone()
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
        for e in g.done() {
            let to = g.dests.get(e.dest as usize);
            if to.is_some_and(|p| p.as_os_str().is_empty()) {
                t.beside += 1;
                t.endings
                    .extend(plan::ending(&e.file.name, &e.stem, &g.plan.suffix));
            }
            t.not_in_photos += u64::from(g.not_in_photos(e, &books));
            t.photos_before += u64::from(g.photos_before(e, &books));
            match g.stays(e, &books) {
                Some(why) if crate::after::is_lost(why) => {
                    t.vanished += 1;
                    *t.stay_by.entry(why.into()).or_default() += 1;
                }
                Some(why) => {
                    t.stayed += 1;
                    t.to_move += u64::from(why == "waiting");
                    t.cut += u64::from(why == "waiting" && e.fate == Fate::Moving);
                    *t.stay_by.entry(why.into()).or_default() += 1;
                }
                None => t.moved += u64::from(e.fate == Fate::Moved),
            }
        }
        t
    }

    /// Put the rest somewhere else. What is done stays where it is.
    pub fn set_dest(&self, to: &Path) -> std::io::Result<()> {
        if self.dest() == to {
            return Ok(());
        }
        // What an interrupted run left in the old place is cleaned later: its disk may be why the user goes elsewhere.
        // Nothing is read in the new place either, before the work begins there.
        self.record(Line::Dest { p: to.into() })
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
    pub fn skips(&self, f: &Filter, from: usize, most: usize) -> Page<SkipRow> {
        lock(&self.inner).rows().skips(f, from, most)
    }
    /// Originals that were to be moved and are still there. Empty if the user never wanted that. This may look at
    /// the places of originals, so nothing may be locked meanwhile that others wait for.
    pub fn stays(&self, f: &Filter, from: usize, most: usize) -> Page<StayRow> {
        let p = self.stay_rows(f, from, most);
        let rows = p.rows.into_iter().map(|(mut r, went)| {
            // the user may have put it back already
            let went = went.iter().filter(|f| !crate::after::is_here(f));
            r.went = went.map(|(p, _)| crate::shown(p)).collect();
            r
        });
        Page {
            rows: rows.collect(),
            shown: p.shown,
            all: p.all,
            retry: p.retry,
        }
    }
    /// Which originals [`Job::stays`] would list, without looking at any of them.
    pub fn stay_ids(&self, f: &Filter) -> Vec<u32> {
        let p = self.stay_rows(f, 0, usize::MAX);
        p.rows.iter().map(|(r, _)| r.i).collect()
    }
    /// The rows, and what of each went to the trash.
    fn stay_rows(
        &self,
        f: &Filter,
        from: usize,
        most: usize,
    ) -> Page<(StayRow, Vec<crate::after::File>)> {
        let g = lock(&self.inner);
        let books = lock(&self.imported);
        let row = |i: usize, e: &Entry| {
            let why = match &e.state {
                State::Done => g.stays(e, &books)?,
                State::Failed { .. } if g.plan.trash && !e.at_scan => "failed",
                _ => return None,
            };
            let detail = match &e.fate {
                Fate::Stayed { detail, .. } => detail.clone(),
                _ => String::new(),
            };
            let folder = g.dests.get(e.dest as usize).filter(|_| !e.cleared);
            let lost = crate::after::is_lost(why);
            let went = e.movie.iter().chain(std::iter::once(&e.file));
            let torn = lost || why == crate::after::SPLIT;
            let went = went.take(if torn { e.went.len() } else { 0 });
            let went = went.map(|s| (g.path(s), s.stamp)).collect();
            let made = match folder.filter(|_| lost) {
                Some(d) => e.results(&d.join(&e.made), &e.stem),
                None => vec![],
            };
            let made = made.iter().map(|p| crate::shown(p));
            let made = made.collect();
            let row = StayRow {
                i: i as u32,
                name: e.file.name.to_string_lossy().into_owned(),
                folder: g.rows().folder(e),
                why: why.into(),
                detail,
                went: vec![],
                cut: e.fate == Fate::Moving,
                pair: e.movie.is_some(),
                made,
            };
            Some((row, went))
        };
        page(&g.entries, from, most, row, |(r, _)| {
            (f.has(&[&r.why]) && f.finds(&r.name, &r.folder), false)
        })
    }
    /// The original's full path.
    pub fn path_of(&self, i: u32) -> Option<PathBuf> {
        let g = lock(&self.inner);
        let e = g.entries.get(i as usize)?;
        Some(g.path(&e.file))
    }
    /// One of the new files, to show where they are when there is no folder of their own.
    pub fn a_result(&self) -> Option<PathBuf> {
        let g = lock(&self.inner);
        let one = |e: &Entry| {
            let folder = g.dests.get(e.dest as usize)?.join(&e.made);
            e.results(&folder, &e.stem).pop()
        };
        g.done().filter(|e| !e.cleared).find_map(one)
    }
    /// Live Photos that Photos has not got yet, each content once. Files that cannot be looked at now are among them.
    pub fn to_import(&self) -> Vec<Import> {
        // nothing is locked while the disk is asked
        let mut seen = HashSet::new();
        let all = self.imports().into_iter();
        all.filter(|x| x.may() && seen.insert(x.pair.clone()))
            .collect()
    }
    /// Is there anything to import? Looks no further than it has to.
    pub fn any_to_import(&self) -> bool {
        self.imports().iter().any(Import::may)
    }
    /// The same as far as the notes know. What could not be read last time comes last, and before that what is not in
    /// the folder of now: the user may have gone elsewhere because that disk does not answer.
    pub(crate) fn imports(&self) -> Vec<Import> {
        let mut all: Vec<Import> = {
            let g = lock(&self.inner);
            let books = lock(&self.imported);
            let all = g.entries.iter().enumerate();
            all.filter(|(_, e)| e.state == State::Done && !e.cleared)
                .filter_map(|(i, e)| {
                    let pair = e.pair.clone().filter(|p| !books.knows(p))?;
                    let root = g.dests.get(e.dest as usize)?;
                    let [movie, photo] = &*e.results(&root.join(&e.made), &e.stem) else {
                        return None;
                    };
                    Some(Import {
                        i: i as u32,
                        pair,
                        photo: photo.clone(),
                        movie: movie.clone(),
                        root: root.clone(),
                        sums: e.sums.clone(),
                    })
                })
                .collect()
        };
        let (now, last) = (self.dest(), lock(&self.unread));
        all.sort_by_key(|x| (last.contains(&x.i), x.root != now));
        all
    }
    /// Has to be called, and to succeed, before Photos is asked.
    pub fn importing(&self, x: &Import) -> std::io::Result<()> {
        self.mark('?', x)
    }
    pub fn import_ended(&self, x: &Import, taken: bool) -> std::io::Result<()> {
        self.mark(if taken { '+' } else { '-' }, x)
    }
    fn mark(&self, mark: char, x: &Import) -> std::io::Result<()> {
        lock(&self.imported).mark(mark, &x.pair)?;
        books::also(&x.root, mark, &x.pair);
        Ok(())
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
        let (ended, waiting) = {
            let g = lock(&self.inner);
            let all = (0..).zip(&g.entries);
            let all = all.filter(|(_, e)| e.state == State::Pending);
            (
                g.ended,
                all.map(|(i, e)| (i, e.clone())).collect::<Vec<_>>(),
            )
        };
        if !waiting.is_empty() {
            self.hold(false)?;
        }
        let _work = self.at_work(Some(control));
        let roots = self.roots();
        let (mut n, mut b, mut near) = (0, Buffers::default(), Folders::default());
        for (i, e, path, movie) in list {
            if control.stopped() {
                break;
            }
            if e.folder {
                n += self.reopen(i, &e, path, control)?;
                continue;
            }
            let root = reach::root_of(&roots, &path);
            let new = reach::fair(root, control, || {
                again(&e, &path, &mut b, &mut near, movie.clone(), control)
            });
            let new = {
                let mut g = lock(&self.inner);
                g.named(new)
            };
            n += u64::from(new.state == State::Pending);
            self.record(Line::Set { i, e: new })?;
        }
        if n == 0 && ended {
            // `take` would also bring back what the user did not want any more
            for (i, e) in waiting {
                self.record(Line::Set { i, e })?;
            }
        } else if n == 0 && !waiting.is_empty() {
            self.take()?;
        }
        Ok(n)
    }

    /// A folder that could not be read before.
    fn reopen(&self, i: u32, e: &Entry, path: PathBuf, control: &Control) -> std::io::Result<u64> {
        let there = reach::list(&path).map(drop);
        if let Err(x) = there {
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

/// What an entry has become since it failed.
fn again(
    e: &Entry,
    path: &Path,
    b: &mut Buffers,
    near: &mut Folders,
    movie: Option<PathBuf>,
    control: &Control,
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
        Look::Still { jpeg, id, .. } => {
            match near.partner(folder, &id, true, &n.file.name, control) {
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
            }
        }
        Look::Movie { id } => match near.partner(folder, &id, false, &n.file.name, control) {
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
    /// Where the result goes, below the new folder or, beside its original, from the very top.
    pub fn home(&self, e: &Entry, beside: bool) -> PathBuf {
        if !beside {
            return self.rel(e);
        }
        let d = self.dirs.get(e.file.dir as usize);
        d.map_or_else(PathBuf::new, |d| d.path.clone())
    }
    fn beside(&self) -> bool {
        self.dests.last().is_some_and(|d| d.as_os_str().is_empty())
    }
    pub fn key_of(&self, e: &Entry, stem: &std::ffi::OsStr) -> String {
        key(&self.home(e, self.beside()), stem)
    }
    /// The name a result gets if nobody else has it.
    pub fn base(&self, e: &Entry) -> OsString {
        let stem = Path::new(&e.file.name).file_stem().unwrap_or_default();
        if self.beside() {
            suffixed(stem, &self.plan.suffix)
        } else {
            stem.to_os_string()
        }
    }

    /// All names a result may have, so that it is recognised: the one it would get now comes first.
    pub fn bases(&self, e: &Entry) -> Vec<OsString> {
        let mut v = vec![self.base(e)];
        if self.beside() {
            let stem = Path::new(&e.file.name).file_stem().unwrap_or_default();
            for s in SUFFIXES.map(|s| suffixed(stem, s)) {
                if !v.contains(&s) {
                    v.push(s);
                }
            }
        }
        v
    }

    /// Made for Photos, and it neither has it nor may have it.
    fn not_in_photos(&self, e: &Entry, books: &Imported) -> bool {
        self.plan.place == Where::Library && e.pair.as_ref().is_some_and(|p| !books.knows(p))
    }
    /// Photos got it from an earlier batch.
    fn photos_before(&self, e: &Entry, books: &Imported) -> bool {
        self.plan.place == Where::Library
            && !e.asked
            && e.pair.as_ref().is_some_and(|p| books.done.contains(p))
    }
    /// Why the original of a converted photo is not in the trash. `waiting`: nothing speaks against moving it.
    /// `None`: it is there, or the user never wanted that.
    pub fn stays<'a>(&self, e: &'a Entry, books: &Imported) -> Option<&'a str> {
        if !self.plan.trash || e.state != State::Done {
            return None;
        }
        match &e.fate {
            Fate::Moved => return None,
            Fate::Stayed { why, .. } => return Some(why),
            // begun: it has to be found out how that ended
            Fate::Moving => return Some(if self.ended { "stopped" } else { "waiting" }),
            Fate::Untouched => {}
        }
        let in_photos = |p: &String| e.asked && books.done.contains(p);
        Some(if e.keep_original() {
            "lost"
        } else if self.photos_before(e, books) {
            "photos_before"
        } else if e.known {
            // its new file is from another day, and nobody compared it with this original today
            "known"
        } else if e.shared {
            "shared"
        } else if e.pair.as_ref().is_some_and(|p| books.unsure.contains(p)) {
            "unsure"
        } else if self.not_in_photos(e, books) {
            "not_in_photos"
        } else if e.sums.is_empty() && !e.pair.as_ref().is_some_and(in_photos) {
            "unread"
        } else if self.ended {
            "stopped"
        } else {
            "waiting"
        })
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
        if e.state == State::Pending && !self.plan.which.takes(e.way) {
            e.state = State::Skipped;
        }
        if e.state != State::Pending || !e.stem.is_empty() {
            return e;
        }
        let stem = self.base(&e);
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
        let stem = self.base(&e);
        loop {
            *n += 1;
            if *n > 9999 {
                return None;
            }
            let s = numbered(&stem, *n);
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
                plan,
                roots,
                source,
                counts,
                scan_ms,
                ..
            } => {
                (self.roots, self.source, self.counts, self.scan_ms) =
                    (roots, source, counts, scan_ms);
                self.plan = plan;
            }
            Line::Dir { p, r } => self.dirs.push(Dir { path: p, rel: r }),
            Line::Entry { e } => self.entries.push(e),
            Line::Ready => {}
            Line::Dest { p } => {
                // the rest of a batch that began beside its originals goes into a folder after all
                self.leave_halves();
                let moved_in = self.plan.place == Where::Beside && !p.as_os_str().is_empty();
                self.dests.push(p);
                if moved_in {
                    self.plan.place = Where::Folder;
                    self.name_again();
                }
            }
            Line::Begin { i, n, d, fresh } => set(&mut self.entries, i, &mut |e| {
                // seen free once is enough: from then on what is there is ours
                let was = e
                    .begun
                    .as_ref()
                    .is_some_and(|b| b.0 == n && b.1 == d && b.2);
                e.stem = n.clone();
                e.begun = Some((n.clone(), d, fresh || was));
            }),
            Line::Done { i, n, d, made } => {
                self.whole(i, &n, d);
                set(&mut self.entries, i, &mut |e| {
                    e.state = State::Done;
                    (e.stem, e.dest) = (n.clone(), d);
                    (e.lost, e.hints) = (made.lost.clone(), made.hints.clone());
                    (e.made, e.pair, e.known) =
                        (made.folder.clone(), made.pair.clone(), made.known);
                    (e.sums, e.from) = (made.sums.clone(), made.from.clone());
                    e.begun = None;
                });
            }
            Line::Fail { i, c, m } => set(&mut self.entries, i, &mut |e| {
                e.state = State::Failed {
                    code: c,
                    detail: m.clone(),
                };
                e.begun = None;
            }),
            Line::Set { i, e: new } => set(&mut self.entries, i, &mut |e| *e = new.clone()),
            Line::Counts { counts } => self.counts = counts,
            Line::Ran { ms, left, clean } => {
                self.ran += Duration::from_millis(ms);
                for p in left {
                    // spoiled notes must not have anything else deleted
                    if crate::halves::is_ours(&p) && !self.parts.contains(&p) {
                        self.parts.push(p);
                    }
                }
                self.parts.retain(|p| !clean.contains(p));
            }
            Line::Hold { end } => {
                self.ended |= end;
                self.swap(&State::Pending, &State::Left);
            }
            Line::Take => {
                self.ended = false;
                self.swap(&State::Left, &State::Pending);
            }
            Line::Plan { plan } => self.plan = plan,
            Line::Ask { i } => set(&mut self.entries, i, &mut |e| e.asked = true),
            Line::Cleared { i } => set(&mut self.entries, i, &mut |e| e.cleared = true),
            Line::Move { i, went } => set(&mut self.entries, i, &mut |e| {
                e.fate = Fate::Moving;
                e.went.truncate(went);
            }),
            Line::Went { i, p } => set(&mut self.entries, i, &mut |e| e.went.push(p.clone())),
            Line::Moved { i } => set(&mut self.entries, i, &mut |e| e.fate = Fate::Moved),
            Line::Stay { i, why, detail } => set(&mut self.entries, i, &mut |e| {
                e.fate = Fate::Stayed {
                    why: why.clone(),
                    detail: detail.clone(),
                }
            }),
        }
    }

    /// What is still to be made gets the name that fits the place where it goes now.
    fn name_again(&mut self) {
        for i in 0..self.entries.len() {
            let Some(e) = self.entries.get(i) else { break };
            if !matches!(e.state, State::Pending | State::Left) {
                continue;
            }
            let (e, mut n) = (e.clone(), 0);
            let new = loop {
                n += 1;
                let s = numbered(&self.base(&e), n);
                if self.taken.insert(self.key_of(&e, &s)) {
                    break s;
                }
            };
            if let Some(e) = self.entries.get_mut(i) {
                e.stem = new;
            }
        }
    }

    fn swap(&mut self, from: &State, to: &State) {
        for e in self.entries.iter_mut().filter(|e| e.state == *from) {
            e.state = to.clone();
        }
    }

    fn tally(&self) -> Tally {
        tally(&self.entries, self.plan.which)
    }

    fn rows(&self) -> Rows<'_> {
        Rows {
            which: self.plan.which,
            dirs: &self.dirs,
            entries: &self.entries,
        }
    }
}

/// Lists for the windows, before and after a batch has begun.
struct Rows<'a> {
    which: Which,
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
    /// Before a batch begins, the choice is only a wish: nothing is marked yet.
    fn wanted(&self, e: &Entry) -> bool {
        !passed_over(e, self.which)
    }
    fn skips(&self, f: &Filter, from: usize, most: usize) -> Page<SkipRow> {
        let row = |i: usize, e: &Entry| {
            let (why, maker) = match (&e.state, e.way) {
                (State::Failed { code, detail }, _) if *code == Code::Coming => {
                    ("coming", detail.clone())
                }
                _ if self.wanted(e) => return None,
                (_, Some(Way::Samsung)) => ("iphone", String::new()),
                _ => ("samsung", String::new()),
            };
            let movie = e.movie.as_ref();
            Some(SkipRow {
                i: i as u32,
                name: e.file.name.to_string_lossy().into_owned(),
                movie: movie.map(|m| m.name.to_string_lossy().into_owned()),
                folder: self.folder(e),
                why,
                maker,
            })
        };
        page(self.entries, from, most, row, |r| {
            (f.has(&[r.why]) && f.finds(&r.name, &r.folder), false)
        })
    }
    fn folder(&self, e: &Entry) -> String {
        let d = self.dirs.get(e.file.dir as usize);
        d.map_or_else(String::new, |d| crate::shown(&d.path))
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
            let shown = matches!(e.state, State::Done | State::Pending)
                && self.wanted(e)
                && !e.hints.is_empty();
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
            let shown = matches!(e.state, State::Done | State::Pending | State::Left)
                && self.wanted(e)
                && !e.lost.is_empty();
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

/// Convertible, but not in the direction the user chose.
fn passed_over(e: &Entry, which: Which) -> bool {
    e.state == State::Skipped || e.state == State::Pending && !which.takes(e.way)
}

pub(crate) fn tally(list: &[Entry], which: Which) -> Tally {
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
            if let State::Failed { code, detail } = &e.state
                && *code == Code::Coming
            {
                *t.makers.entry(detail.clone()).or_default() += 1;
            }
            continue;
        }
        if e.way == Some(Way::Samsung) {
            t.from_iphone += 1;
        } else {
            t.from_samsung += 1;
        }
        if passed_over(e, which) {
            t.skipped += 1;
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
            State::Fine | State::Skipped => {}
        }
        match (e.keep_original(), e.shared) {
            (true, _) => {}
            (false, true) => t.shared += 1,
            (false, false) => t.movable += 1,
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
    /// Which direction the user wants. Nothing is lost by changing it: no need to look again.
    pub fn choose(&mut self, which: Which) {
        self.which = which;
    }
    pub fn tally(&self) -> Tally {
        tally(&self.entries, self.which)
    }
    /// The files of `movable`: their folders, how many bytes and how many files in each.
    pub fn going(&self) -> Vec<(PathBuf, u64, u64)> {
        let mut by: BTreeMap<u32, (u64, u64)> = BTreeMap::new();
        for e in &self.entries {
            let goes = e.state == State::Pending && !passed_over(e, self.which);
            if !goes || e.keep_original() || e.shared {
                continue;
            }
            for f in std::iter::once(&e.file).chain(&e.movie) {
                let d = by.entry(f.dir).or_default();
                *d = (d.0 + f.stamp.0, d.1 + 1);
            }
        }
        by.into_iter()
            .filter_map(|(i, (bytes, n))| Some((self.dirs.get(i as usize)?.path.clone(), bytes, n)))
            .collect()
    }
    pub fn skips(&self, f: &Filter, from: usize, most: usize) -> Page<SkipRow> {
        self.rows().skips(f, from, most)
    }
    fn rows(&self) -> Rows<'_> {
        Rows {
            which: self.which,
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
        let ready = self
            .entries
            .iter()
            .filter(|e| e.state == State::Pending && self.which.takes(e.way));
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
