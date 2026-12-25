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
pub(crate) const SLOW: u64 = 4 << 20;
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
#[cfg(test)]
thread_local! {
    /// A test that measures time has a clock of its own, so it does not matter what else goes on.
    static CLOCK: Cell<Option<Instant>> = const { Cell::new(None) };
}
fn now() -> Instant {
    #[cfg(test)]
    if let Some(t) = CLOCK.get() {
        return t;
    }
    Instant::now()
}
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
    #[cfg(any(test, feature = "testing"))]
    if let Some(d) = lock(&DISKS).iter().find(|d| p.starts_with(d)) {
        return d.clone();
    }
    let most = if p.starts_with("/Volumes") { 3 } else { 1 };
    p.components().take(most).collect()
}
pub(crate) fn same_disk(a: &Path, b: &Path) -> bool {
    disk(a) == disk(b)
}
/// Is this on the disk that the system runs from? Only a Mac shows that by its name.
pub(crate) fn own_disk(p: &Path) -> bool {
    cfg!(unix) && disk(p) == Path::new("/")
}
/// Folders that are disks of their own for a test.
#[cfg(any(test, feature = "testing"))]
pub static DISKS: Mutex<Vec<PathBuf>> = Mutex::new(vec![]);
fn same(a: &[PathBuf], b: &[PathBuf]) -> bool {
    a.iter().any(|a| b.iter().any(|b| same_disk(a, b)))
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
        let now = now();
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

impl Drop for Asking {
    fn drop(&mut self) {
        let mut g = lock(&ALL);
        let Some(k) = g.now.iter().position(|o| Some(o.id) == self.0) else {
            return;
        };
        let o = g.now.swap_remove(k);
        let ended = now();
        // says nothing about the other disk, if there were two
        for s in &mut g.last {
            s.folders
                .retain(|f| !same(std::slice::from_ref(f), &o.folders));
        }
        g.last.retain(|s| !s.folders.is_empty());
        // an answer at last, or the system has given up: the next question shows which
        if ended.duration_since(o.began) >= o.after {
            // whoever began to wait for it meanwhile is part of the same wait
            for n in g.now.iter_mut().filter(|n| same(&n.folders, &o.folders)) {
                n.since = n.since.min(o.since);
            }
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
    let now = now();
    let late = |o: &&One| mine(o) && now.duration_since(o.began) >= o.after;
    let o = g.now.iter().filter(late).min_by_key(|o| o.since)?;
    Some(Wait {
        folders: o.folders.clone(),
        secs: now.duration_since(o.since).as_secs(),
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

    /// The clock of this thread stands still, but for this. It is ahead of the others, so that they throw nothing
    /// away that this test still needs.
    struct Clock;
    impl Clock {
        fn new() -> Self {
            CLOCK.set(Some(Instant::now() + Duration::from_secs(3600)));
            Self
        }
        fn on(&self, secs: u64) {
            CLOCK.set(CLOCK.get().map(|t| t + Duration::from_secs(secs)));
        }
    }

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
            now().duration_since(o.began) >= o.after
        };
        let clock = Clock::new();
        let (small, large) = (asking(p), taking(&[p], 100 << 20));
        clock.on(20);
        assert_eq!((told(&small), told(&large)), (true, false));
    }

    /// Two folders were asked about at once. When one answers, the other is still as silent as it was; and who began
    /// to wait for that one later is part of the same wait.
    #[test]
    fn one_disk_does_not_answer_for_the_other() {
        let (nas, usb) = (
            Path::new("/Volumes/stillmoves-n/a"),
            Path::new("/Volumes/stillmoves-u/a"),
        );
        let since = |p: &Path| {
            let g = lock(&ALL);
            let all = g.now.iter().filter(|o| o.folders.contains(&p.into()));
            all.map(|o| o.since).min().unwrap()
        };
        let clock = Clock::new();
        let both = taking(&[usb, nas], 0);
        let began = since(nas);
        clock.on(100);
        let second = asking(nas);
        assert!(since(nas) == began);
        drop(both);
        assert!(since(nas) == began, "the second one began again");
        clock.on(100);
        drop(second);
        let quick = asking(usb);
        drop(quick);
        let next = asking(nas);
        assert!(since(nas) == began, "the count went back");
        drop(next);
        let after = asking(nas);
        assert!(since(nas) > began, "it has answered");
        drop(after);
        // the same wait, as long as one question follows the other at once
        let first = asking(nas);
        let began = since(nas);
        clock.on(60);
        drop(first);
        let next = asking(nas);
        assert!(since(nas) == began, "one after the other");
        clock.on(60);
        drop(next);
        clock.on(1);
        let late = asking(nas);
        assert!(since(nas) > began, "that is a new wait");
        drop(late);
    }

    /// Every function that asks a disk says so, or is only called by one that has.
    #[test]
    fn whoever_asks_a_disk_says_where() {
        let below = [
            ("fn open(", "the program's own notes"),
            ("fn begin_with(", "the program's own notes"),
            ("fn forget(", "the program's own notes"),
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
        // What the system has given up on is only left alone if every question goes the same way, so nobody else asks
        // by himself, but for the program's own notes.
        let own = [include_str!("job.rs"), include_str!("reach.rs")];
        for file in [
            include_str!("after.rs"),
            include_str!("books.rs"),
            include_str!("dest.rs"),
            include_str!("disk.rs"),
            include_str!("halves.rs"),
            include_str!("job.rs"),
            include_str!("reach.rs"),
            include_str!("run.rs"),
            include_str!("save.rs"),
            include_str!("scan.rs"),
        ] {
            let code = file.split("\nmod tests").next().unwrap();
            let lines = code.lines().filter(|l| !l.trim_start().starts_with("//"));
            // these say it themselves, and what they return is asked about nothing
            let mut code = lines.collect::<Vec<_>>().join("\n");
            for own in [
                "reach::is_dir",
                "reach::is_file",
                "m.is_dir()",
                "m.is_file()",
            ]
            .into_iter()
            .chain(["t.is_dir()", "t.is_file()", "meta.is_file()"])
            {
                code = code.replace(own, "");
            }
            for c in calls.iter().filter(|c| **c != "OpenOptions::new") {
                assert!(own.contains(&file) || !code.contains(c), "by itself: {c}");
            }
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
                let says = [
                    "asking(",
                    "near(",
                    "taking(",
                    "file(\"",
                    "folder(\"",
                    "Open::with(",
                    "Self::with(",
                ];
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
