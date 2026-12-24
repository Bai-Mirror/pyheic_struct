//! Which disk has not answered for a while. No program can take back a question to a disk, and a network folder that
//! is not there any more may take minutes until the system gives up. So whoever asks says where, and the window can
//! tell the user what it waits for.
use crate::{lock, pen};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A disk that sleeps, or a slow network, needs a few seconds.
const PATIENCE: Duration = Duration::from_secs(5);
/// The least that a disk reads and writes in a second, in bytes.
const SLOW: u64 = 4 << 20;
/// One question after the other to a disk that is away: so soon after the last one, it is still the same wait.
const SOON: Duration = Duration::from_secs(1);

struct One {
    id: u64,
    /// See [`pen::turn`]. What was asked before the window was closed does not count any more.
    turn: u64,
    /// When this question was asked, or something came last.
    began: Instant,
    /// Since when this disk has said nothing.
    since: Instant,
    /// So long may it take.
    after: Duration,
    folders: Vec<PathBuf>,
}
struct Silent {
    since: Instant,
    ended: Instant,
    folders: Vec<PathBuf>,
}
struct All {
    next: u64,
    now: Vec<One>,
    /// Questions that took too long, and are over.
    last: Vec<Silent>,
}
static ALL: Mutex<All> = Mutex::new(All {
    next: 0,
    now: vec![],
    last: vec![],
});
thread_local! {
    static QUIET: Cell<bool> = const { Cell::new(false) };
}

/// Called with every question, so that a test can be a disk that does not answer.
#[cfg(any(test, feature = "testing"))]
pub static ASKED: Mutex<Option<Asked>> = Mutex::new(None);
#[cfg(any(test, feature = "testing"))]
type Asked = std::sync::Arc<dyn Fn(&Path) + Send + Sync>;

/// What is being waited for: one of these folders, for so many seconds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wait {
    pub folders: Vec<PathBuf>,
    pub secs: u64,
}

/// As long as this lives, a disk is asked.
#[must_use]
pub(crate) struct Asking(Option<u64>);

/// The disk of a folder, by its name alone: a drive or a share on Windows, and what is in `/Volumes` on the Mac.
fn disk(p: &Path) -> PathBuf {
    let most = if p.starts_with("/Volumes") { 3 } else { 1 };
    p.components().take(most).collect()
}
fn same(a: &[PathBuf], b: &[PathBuf]) -> bool {
    a.iter().any(|a| b.iter().any(|b| disk(a) == disk(b)))
}

/// Something small is asked about this folder, or something in it.
pub(crate) fn asking(folder: &Path) -> Asking {
    taking(&[folder], 0)
}
/// The same for the folder of this file.
pub(crate) fn near(file: &Path) -> Asking {
    asking(file.parent().unwrap_or(file))
}
/// So many bytes are read or written in these folders, and nobody hears how far that is.
pub(crate) fn taking(folders: &[&Path], bytes: u64) -> Asking {
    let id = (!QUIET.get()).then(|| {
        let mut folders: Vec<PathBuf> = folders.iter().map(PathBuf::from).collect();
        folders.dedup();
        let turn = pen::mine();
        let mut g = lock(&ALL);
        let now = Instant::now();
        g.last.retain(|s| now.duration_since(s.ended) < SOON);
        let before = g.last.iter().filter(|s| same(&s.folders, &folders));
        let before = before.map(|s| s.since).min();
        g.next += 1;
        let id = g.next;
        let patience = if before.is_some() { SOON } else { PATIENCE };
        g.now.push(One {
            id,
            turn,
            began: now,
            since: before.unwrap_or(now),
            after: patience + Duration::from_secs(bytes / SLOW),
            folders,
        });
        id
    });
    let me = Asking(id);
    #[cfg(any(test, feature = "testing"))]
    {
        let hook = lock(&ASKED).clone();
        if let Some(f) = hook {
            folders.iter().for_each(|p| f(p));
        }
    }
    me
}

impl Asking {
    /// Something has come: the disk is there.
    pub fn going(&self) {
        let mut g = lock(&ALL);
        if let Some(o) = g.now.iter_mut().find(|o| Some(o.id) == self.0) {
            o.began = Instant::now();
            (o.since, o.after) = (o.began, PATIENCE);
        }
    }
}
impl Drop for Asking {
    fn drop(&mut self) {
        let mut g = lock(&ALL);
        let Some(k) = g.now.iter().position(|o| Some(o.id) == self.0) else {
            return;
        };
        let o = g.now.swap_remove(k);
        let ended = Instant::now();
        g.last.retain(|s| !same(&s.folders, &o.folders));
        // an answer at last, or the system has given up: the next question shows which
        if ended.duration_since(o.began) >= o.after {
            g.last.push(Silent {
                since: o.since,
                ended,
                folders: o.folders,
            });
        }
    }
}

/// As long as this lives, nobody has to know what this thread waits for: nothing depends on it.
#[must_use]
pub struct Quiet(bool);
pub fn quietly() -> Quiet {
    Quiet(QUIET.replace(true))
}
impl Drop for Quiet {
    fn drop(&mut self) {
        QUIET.set(self.0);
    }
}

/// The disk that has been silent for the longest time, if there is one that should have answered by now.
pub fn waits() -> Option<Wait> {
    oldest(Some(pen::turn()))
}
/// The same, and also what was given up when the window was closed: that disk may still have to answer before anything
/// can be tried again.
pub fn still_waits() -> Option<Wait> {
    oldest(None)
}
fn oldest(turn: Option<u64>) -> Option<Wait> {
    let g = lock(&ALL);
    let mine = |o: &&One| turn.is_none_or(|t| o.turn == t);
    let late = |o: &&One| mine(o) && o.began.elapsed() >= o.after;
    let o = g.now.iter().filter(late).min_by_key(|o| o.since)?;
    Some(Wait {
        folders: o.folders.clone(),
        secs: o.since.elapsed().as_secs(),
    })
}

/// Lets time pass for everybody who asks now, and since the last answers.
#[cfg(any(test, feature = "testing"))]
pub fn later(by: Duration) {
    let mut g = lock(&ALL);
    let earlier = |t: &mut Instant| *t = t.checked_sub(by).unwrap_or(*t);
    for o in &mut g.now {
        earlier(&mut o.began);
        earlier(&mut o.since);
    }
    for s in &mut g.last {
        earlier(&mut s.ended);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disks_by_name() {
        let one = |p: &str| vec![PathBuf::from(p)];
        assert!(same(&one("/Volumes/NAS/a/b"), &one("/Volumes/NAS/c")));
        assert!(!same(&one("/Volumes/NAS/a"), &one("/Volumes/USB/a")));
        assert!(!same(&one("/Volumes/NAS/a"), &one("/Users/a")));
        #[cfg(windows)]
        {
            assert!(same(&one(r"\\nas\photos\a"), &one(r"\\nas\photos\b")));
            assert!(!same(&one(r"\\nas\photos\a"), &one(r"D:\photos")));
        }
        assert_eq!(disk(Path::new("/Volumes/NAS/a")), Path::new("/Volumes/NAS"));
    }

    /// What only takes long is not told, neither a large file nor one of which something comes all the time.
    #[test]
    fn a_slow_disk_is_not_a_silent_one() {
        // nobody else asks about this folder, but others are asking now
        let p = Path::new("/nowhere/at/all");
        let told = |a: &Asking| {
            let g = lock(&ALL);
            let o = g.now.iter().find(|o| Some(o.id) == a.0).unwrap();
            o.began.elapsed() >= o.after
        };
        let (small, large) = (asking(p), taking(&[p], 100 << 20));
        later(Duration::from_secs(20));
        assert_eq!((told(&small), told(&large)), (true, false));
        small.going();
        assert!(!told(&small));
        later(Duration::from_secs(20));
        assert_eq!((told(&small), told(&large)), (true, true));
        for (file, f) in [
            (include_str!("books.rs"), "fn sum("),
            (include_str!("scan.rs"), "\nfn walk("),
        ] {
            let body = file.split(f).nth(1).unwrap().split("\n}\n").next();
            assert!(body.unwrap().contains("asks.going()"), "{f}");
        }
    }

    /// Every function that asks a disk says so, or is only called by one that has.
    #[test]
    fn whoever_asks_a_disk_says_where() {
        let below = [
            // what a file system has told already, or no file of the user
            ("fn open(", "the program's own notes"),
            ("fn begin_with(", "the program's own notes"),
            ("fn forget(", "the program's own notes"),
            // the caller says it
            (
                "fn writable(",
                "of `dest_trouble`, and of who looks for a place",
            ),
            ("fn free_space(", "of who looks for a place"),
            ("fn propose(", "of who looks for a place"),
            ("fn inside(", "of `propose`, and of who looks for a place"),
            ("fn usable(", "of `prepare`, and of who looks for a place"),
            ("fn closer(", "of `look`"),
            ("fn same_time(", "of `finish`"),
            ("fn gone(", "of `clean`"),
            ("fn made_here(", "of `clean`"),
        ];
        let calls = [
            "fs::read",
            "fs::symlink_metadata",
            "fs::metadata",
            "fs::rename",
            "fs::remove",
            "fs::create_dir",
            "File::open",
            "FileSource::open",
            "OpenOptions::new",
            ".is_dir()",
            ".is_file()",
            "Path::is_dir",
            ".symlink_metadata()",
            "dunce::",
            "motion_core::to_",
            "motion_core::inspect_file",
            "motion_core::inspect_video_file",
            "remove_leftovers",
        ];
        let mut used = Vec::new();
        let mut silent = Vec::new();
        for file in [
            include_str!("after.rs"),
            include_str!("books.rs"),
            include_str!("dest.rs"),
            include_str!("disk.rs"),
            include_str!("halves.rs"),
            include_str!("job.rs"),
            include_str!("run.rs"),
            include_str!("scan.rs"),
        ] {
            let code = file.split("\nmod tests").next().unwrap();
            let lines = code.lines().filter(|l| !l.trim_start().starts_with("//"));
            let code = lines.collect::<Vec<_>>().join("\n");
            let mut at: Vec<usize> = code.match_indices("fn ").map(|m| m.0).collect();
            at.retain(|i| *i == 0 || code[..*i].ends_with([' ', '\n']));
            at.push(code.len());
            for w in at.windows(2) {
                let part = &code[w[0]..w[1]];
                let first = calls.iter().filter_map(|c| part.find(c)).min();
                let Some(first) = first else { continue };
                if let Some(b) = below.iter().find(|b| part.starts_with(b.0)) {
                    used.push(b.0);
                    continue;
                }
                let says = ["asking(", "near(", "taking("];
                if !says.iter().any(|s| part[..first].contains(s)) {
                    silent.push(part.lines().next().unwrap().to_string());
                }
            }
        }
        assert!(silent.is_empty(), "{silent:#?}");
        for b in below {
            assert!(used.contains(&b.0), "{} is not needed", b.0);
        }
    }
}
