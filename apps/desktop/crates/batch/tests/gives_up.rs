//! A network folder that is gone: the system gives up on every question, each time after minutes. Here it says so at
//! once, but as if it had taken that long. However many steps are left, nobody waits more than once; what the last
//! step did or did not do is found out when the disk is back.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{ThreadId, current};
use std::time::Duration;
use stillmoves_batch::*;
use util::play::*;
use util::*;

/// What the disk with the new files can do.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    /// Everything.
    Good,
    /// Names are given with a second name for the same file, as on Windows.
    Links,
    /// Not even that, as on a memory card.
    Plain,
}
#[derive(Default)]
struct State {
    asked: usize,
    /// Reads and writes. There are hundreds, one after the other, so only some of them count.
    bulk: usize,
    /// How many failed after a long time, by who asked.
    waits: HashMap<ThreadId, u32>,
    /// The folder itself was asked, to find out whether it is only one file.
    folder: u32,
    /// The first question that failed.
    what: String,
}
/// The disk of one folder. From one question on it is away, or only that question fails.
struct Disk(Arc<Mutex<State>>);
impl Disk {
    fn new(folder: &Path, at: usize, done: bool, long: bool, kind: Kind) -> Self {
        let state = Arc::new(Mutex::new(State::default()));
        let (s, folder) = (state.clone(), folder.to_path_buf());
        let play = move |what: &str, p: &Path| {
            let cannot = match kind {
                Kind::Good => false,
                Kind::Links => what == "rename new",
                Kind::Plain => what == "rename new" || what == "link",
            };
            if cannot {
                let long = false;
                return Play::Fails { done: false, long };
            }
            if !p.starts_with(&folder) {
                return Play::Go;
            }
            let mut s = s.lock().unwrap();
            // these only differ in how a file gets its name
            let same = kind != Kind::Good && !matches!(what, "link" | "rename" | "remove");
            if s.asked < at && same {
                return Play::Go;
            }
            if s.asked < at && matches!(what, "read" | "seek" | "write" | "close") {
                s.bulk += 1;
                if s.bulk % 9 != 1 {
                    return Play::Go;
                }
            }
            s.asked += 1;
            if s.asked < at || !long && s.asked > at {
                return Play::Go;
            }
            if s.what.is_empty() {
                s.what = format!("{what} {}", name(p));
            }
            if long && p == folder && !s.waits.is_empty() {
                s.folder += 1;
            } else if long {
                *s.waits.entry(current().id()).or_default() += 1;
            }
            // only the first one may have reached it
            let done = done && s.asked == at;
            Play::Fails { done, long }
        };
        hook(play);
        Self(state)
    }
    fn count(folder: &Path, f: impl FnOnce()) -> usize {
        let d = Self::new(folder, usize::MAX, false, true, Kind::Good);
        f();
        d.0.lock().unwrap().asked
    }
    fn what(&self) -> String {
        self.0.lock().unwrap().what.clone()
    }
    /// Nobody waited twice, and only those who were at work already. And one of them for the folder itself.
    fn once(&self, most: usize, say: &str) {
        let s = self.0.lock().unwrap();
        assert!(s.waits.values().all(|n| *n == 1), "{say}: {:?}", s.waits);
        assert!(s.waits.len() <= most, "{say}: {:?}", s.waits);
        assert!(s.folder <= 1, "{say}: {} for the folder", s.folder);
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        // also after a test has failed
        unhook();
    }
}

/// These folders are on disks of their own.
struct Apart;
impl Apart {
    fn new(p: &Place) -> Self {
        apart(vec![p.src.clone(), p.out(), p.top.join("elsewhere")]);
        Self
    }
}
impl Drop for Apart {
    fn drop(&mut self) {
        apart(vec![]);
    }
}

const PHOTOS: [&str; 3] = ["a.heic", "b.heic", "c.heic"];
fn batch(name: &str, plan: Plan) -> (Place, Apart, Job) {
    let p = Place::new(name);
    let apart = Apart::new(&p);
    for (k, f) in (1..).zip(PHOTOS) {
        p.put(f, &samsung(k));
    }
    let j = p.job(plan);
    (p, apart, j)
}

/// What each original has to become.
fn pairs() -> Vec<(Vec<u8>, Vec<u8>)> {
    let to = motion_core::ToIphone::default();
    let all = (1..=3).map(|k| motion_core::to_iphone(&samsung(k), &to).unwrap());
    all.map(|x| (x.still, x.video)).collect()
}

/// Nothing is lost, nothing is overwritten, no photo is with the movie of another one, and no original went whose new
/// files are not there and complete.
fn sound(p: &Place, bin: &Bin, want: &[(Vec<u8>, Vec<u8>)], in_photos: &[String], say: &str) {
    let mut whole = BTreeSet::new();
    let files: BTreeMap<_, _> = match p.out().exists() {
        true => tree(&p.out()),
        false => BTreeMap::new(),
    };
    for (f, (d, _)) in &files {
        if f.extension().is_some_and(|e| e == "HEIC") {
            let k = want.iter().position(|w| w.0 == *d);
            let k = k.unwrap_or_else(|| panic!("{say}: {f:?} is damaged"));
            let movie = files.get(&f.with_extension("MOV"));
            assert!(movie.is_some_and(|m| m.0 == want[k].1), "{say}: {f:?}");
            whole.insert(k);
        }
        if f.extension().is_some_and(|e| e == "MOV") {
            assert!(want.iter().any(|w| w.1 == *d), "{say}: {f:?} is damaged");
        }
    }
    let gone: Vec<Vec<u8>> = tree(&bin.dir).into_values().map(|x| x.0).collect();
    for (k, f) in PHOTOS.iter().enumerate() {
        let d = samsung(k as u32 + 1);
        let here = fs::read(p.src.join(f)).ok();
        assert!(here.iter().all(|h| *h == d), "{say}: {f} is another file");
        let went = gone.iter().filter(|g| **g == d).count();
        assert_eq!(usize::from(here.is_some()) + went, 1, "{say}: {f} is lost");
        let photo = format!("{}.HEIC", &f[..1]);
        let safe = whole.contains(&k) || in_photos.contains(&photo);
        assert!(here.is_some() || safe, "{say}: {f} went too early");
    }
}
fn parts(p: &Place) -> usize {
    let all = tree(&p.out()).into_keys();
    all.filter(|f| f.to_string_lossy().ends_with(".part"))
        .count()
}

/// How many threads may be at work when it happens: those who convert, or the one that does the rest.
fn most() -> usize {
    Pace::most()
}

/// The disk with the new files goes away at every possible moment, whether that last step was done or not. Nobody
/// waits twice. Then it is back, and everything comes to its end as if nothing had been.
#[test]
fn nobody_waits_twice_for_the_new_folder() {
    let want = pairs();
    for kind in [Kind::Good, Kind::Links, Kind::Plain] {
        let mut seen = BTreeSet::new();
        for done in [false, true] {
            for at in 1.. {
                let (p, _apart, j) = batch("gives-up", trash());
                let bin = Bin::new(&p);
                let disk = Disk::new(&p.out(), at, done, true, kind);
                let end = work(&j, &Shelf::default(), &bin);
                let what = disk.what();
                let say = format!("{kind:?}, {at}, {what}, done: {done}");
                if what.is_empty() {
                    assert_eq!(end, Stop::Finished, "{say}");
                    break;
                }
                disk.once(most(), &say);
                sound(&p, &bin, &want, &[], &say);
                // the last steps of all may be only notes
                let t = j.tally();
                let over = t.moved == 3 && end == Stop::Finished;
                let known = matches!(end, Stop::DestGone | Stop::DestUnread);
                assert!(over || known, "{say}: {end:?}");
                assert_eq!(t.failed, 0, "{say}");
                assert_eq!(t.moved as usize, bin.names().len(), "{say}");
                seen.insert(what.split(' ').next().unwrap().to_string());
                drop((disk, j));
                // the disk is back
                let disk = Disk::new(&p.out(), usize::MAX, false, true, kind);
                let j = Job::open(&p.state()).unwrap().unwrap();
                assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished, "{say}");
                drop(disk);
                let t = j.tally();
                assert_eq!((t.done, t.failed, t.moved), (3, 0, 3), "{say}");
                assert_eq!((t.known, parts(&p)), (0, 0), "{say}");
                let all: Vec<String> = p.files(&p.out());
                let six = ["a.HEIC", "a.MOV", "b.HEIC", "b.MOV", "c.HEIC", "c.MOV"];
                assert_eq!(all, six, "{say}");
                sound(&p, &bin, &want, &[], &say);
            }
        }
        // how a new file gets its name on a disk that can do everything
        let given = if as_windows() { "link" } else { "rename" };
        let steps: &[&str] = match kind {
            Kind::Good => &[
                "meta", "open", "write", "sync", "read", given, "date", "remove", "make",
            ],
            Kind::Links => &["link", "remove"],
            Kind::Plain => &["rename", "remove"],
        };
        for step in steps {
            assert!(seen.contains(*step), "{kind:?}: {step} is not in {seen:?}");
        }
    }
}

/// The same with the disk of the originals. An original that may have gone is not said to be in the trash.
#[test]
fn nobody_waits_twice_for_the_originals() {
    let want = pairs();
    let mut trashed = 0;
    for done in [false, true] {
        for at in 1.. {
            let (p, _apart, j) = batch("gives-up-src", trash());
            let bin = Bin::new(&p);
            let disk = Disk::new(&p.src, at, done, true, Kind::Good);
            let end = work(&j, &Shelf::default(), &bin);
            let what = disk.what();
            let say = format!("{at}, {what}, done: {done}");
            if what.is_empty() {
                assert_eq!(end, Stop::Finished, "{say}");
                break;
            }
            disk.once(most(), &say);
            sound(&p, &bin, &want, &[], &say);
            // after the last one has gone, nothing more is needed
            let over = end == Stop::Finished && j.tally().moved == 3;
            assert!(over || end == Stop::SourceGone, "{say}: {end:?}");
            assert_eq!(j.tally().failed, 0, "{say}");
            assert!(j.tally().moved as usize <= bin.names().len(), "{say}");
            // whether the user stops here, that is one wait as well
            drop(disk);
            let disk = Disk::new(&p.src, 1, false, true, Kind::Good);
            std::thread::sleep(Duration::from_millis(if at % 50 == 0 { 1100 } else { 0 }));
            j.look_again();
            j.look_at_moves();
            disk.once(1, &say);
            drop((disk, j));
            let j = Job::open(&p.state()).unwrap().unwrap();
            j.check();
            let end = work(&j, &Shelf::default(), &bin);
            sound(&p, &bin, &want, &[], &say);
            let lost =
                done && what.starts_with("other") && bin.names().len() > j.tally().moved as usize;
            if lost {
                trashed += 1;
                assert_eq!((end, j.tally().vanished), (Stop::Vanished, 1), "{say}");
            } else {
                assert_eq!(end, Stop::Finished, "{say}");
            }
        }
    }
    assert_eq!(trashed, 3, "the trash took one and said that it did not");
}

/// The photo and the MOV of one original. Whatever the last step did: neither is lost, they are not said to be apart
/// while nobody can look, and if they are, that is said as soon as somebody can.
#[test]
fn a_pair_is_not_said_to_be_apart_by_mistake() {
    let mut apart = 0;
    for refuses in ["-", ".HEIC"] {
        for (done, long) in [(false, true), (true, true), (true, false)] {
            for at in 1.. {
                let p = Place::new("gives-up-pair");
                let _disks = Apart::new(&p);
                let both = [("a.HEIC", still(1)), ("a.MOV", movie(1))];
                for (f, d) in &both {
                    p.put(f, d);
                }
                let j = p.job(trash());
                let bin = Bin {
                    refuses,
                    ..Bin::new(&p)
                };
                // only what comes after the conversion
                assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
                let disk = Disk::new(&p.src, at, done, long, Kind::Good);
                let end = work(&j, &Shelf::default(), &bin);
                let what = disk.what();
                let say = format!("{refuses}, {at}, {what}, done: {done}, long: {long}");
                if what.is_empty() {
                    break;
                }
                let split = |j: &Job| j.tally().stay_by.contains_key("split");
                let whole = || {
                    let gone: Vec<Vec<u8>> = tree(&bin.dir).into_values().map(|x| x.0).collect();
                    let here = both.iter().map(|(f, d)| {
                        let here = p.src.join(f).exists();
                        let went = gone.iter().filter(|g| *g == d).count();
                        assert_eq!(usize::from(here) + went, 1, "{say}: {f}");
                        here
                    });
                    let here: Vec<bool> = here.collect();
                    here[0] == here[1]
                };
                whole();
                if long {
                    disk.once(1, &say);
                    assert!(!split(&j), "{say}: nobody could look");
                    assert!(end == Stop::SourceGone || end == Stop::Finished, "{say}");
                }
                drop((disk, j));
                let j = Job::open(&p.state()).unwrap().unwrap();
                j.check();
                work(&j, &Shelf::default(), &bin);
                let t = j.tally();
                assert!(
                    whole() || split(&j) || t.vanished == 1,
                    "{say}: not said, {t:?}"
                );
                assert!(!whole() || !split(&j), "{say}: they are together");
                apart += u32::from(!whole());
                let new = p.files(&p.out());
                assert_eq!(new.len(), 1, "{say}: {new:?}");
            }
        }
    }
    assert!(apart > 0, "nothing was ever apart");
}

/// One step fails at once, although it may have been done. That is an ordinary error, and the disk is asked again;
/// but whatever comes of it, nothing is lost, and nothing goes that is not safe.
#[test]
fn a_step_that_fails_may_have_been_done() {
    let want = pairs();
    for (kind, src) in [
        (Kind::Good, false),
        (Kind::Links, false),
        (Kind::Plain, false),
        (Kind::Good, true),
    ] {
        for at in 1.. {
            let (p, _apart, j) = batch("fails-once", trash());
            let bin = Bin::new(&p);
            let place = if src { p.src.clone() } else { p.out() };
            let disk = Disk::new(&place, at, true, false, kind);
            work(&j, &Shelf::default(), &bin);
            let what = disk.what();
            if what.is_empty() {
                break;
            }
            let say = format!("{kind:?}, {at}, {what}");
            sound(&p, &bin, &want, &[], &say);
            drop(j);
            let j = Job::open(&p.state()).unwrap().unwrap();
            j.check();
            j.retry(&all(), &Control::default()).unwrap();
            work(&j, &Shelf::default(), &bin);
            sound(&p, &bin, &want, &[], &say);
            assert!(j.tally().moved as usize <= bin.names().len(), "{say}");
        }
    }
}

/// On the way to Photos: nothing goes there twice, and what Photos has is only cleared away when it is really gone.
#[test]
fn nobody_waits_twice_on_the_way_to_photos() {
    let want = pairs();
    for done in [false, true] {
        for at in 1.. {
            let plan = Plan {
                trash: true,
                ..library()
            };
            let (p, _apart, j) = batch("gives-up-photos", plan);
            let (bin, shelf) = (Bin::new(&p), Shelf::default());
            let disk = Disk::new(&p.out(), at, done, true, Kind::Good);
            let end = work(&j, &shelf, &bin);
            let what = disk.what();
            let say = format!("{at}, {what}, done: {done}");
            if what.is_empty() {
                assert_eq!(end, Stop::Finished, "{say}");
                break;
            }
            disk.once(most(), &say);
            sound(&p, &bin, &want, &shelf.names(), &say);
            drop((disk, j));
            let j = Job::open(&p.state()).unwrap().unwrap();
            assert_eq!(work(&j, &shelf, &bin), Stop::Finished, "{say}");
            assert_eq!(shelf.names(), ["a.HEIC", "b.HEIC", "c.HEIC"], "{say}");
            assert_eq!(bin.names(), PHOTOS, "{say}");
            assert!(
                p.files(&p.out()).is_empty(),
                "{say}: {:?}",
                p.files(&p.out())
            );
        }
    }
}

/// What only takes long is not given up, and neither is a refusal or a name that is not there. That is so for closing a
/// file as well, although nobody hears how that ended: the folder answers.
#[test]
fn slow_is_not_away() {
    for only in ["", "close"] {
        for bad in ["", ".heic", ".HEIC", ".MOV", ".part"] {
            let say = format!("{only} {bad}");
            let (p, _apart, j) = batch("slow", trash());
            let hook = play(move |what, f, _| {
                match what.starts_with(only) && f.to_string_lossy().ends_with(bad) {
                    true => Play::Slow,
                    false => Play::Go,
                }
            });
            let bin = Bin::new(&p);
            let end = work(&j, &Shelf::default(), &bin);
            drop(hook);
            assert_eq!((end, counts(&j)), (Stop::Finished, (3, 0, 0, 3)), "{say}");
            sound(&p, &bin, &pairs(), &[], &say);
        }
    }
}

/// Everything else that asks one disk again and again: opening a batch, looking at originals, cleaning, leaving.
#[test]
fn whoever_looks_waits_once() {
    let (p, _apart, j) = batch("gives-up-looks", trash());
    // leaving cleans, too
    let _one = sweeping();
    let c = Control::default();
    assert_eq!(j.run(&c, &mut |_| {}), Stop::Finished);
    drop(j);
    // all three were begun and are not finished
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    let open = |l: &&str| !l.contains("\"t\":\"done\"") && !l.contains("\"t\":\"ran\"");
    let text: Vec<&str> = text.lines().filter(open).collect();
    fs::write(&log, text.join("\n") + "\n").unwrap();
    for f in ["a.HEIC", "b.HEIC", "c.HEIC"] {
        fs::remove_file(p.out().join(f)).unwrap();
    }
    for k in 0..5 {
        fs::write(p.out().join(format!(".stillmoves-1-{k}.part")), "x").unwrap();
    }
    let new = || Job::open(&p.state()).unwrap().unwrap();
    new().set_dest(&p.top.join("elsewhere")).unwrap();
    let bin = Bin::new(&p);
    let look = |f: &dyn Fn(), place: &Path, say: &str| {
        // whenever it goes away
        let n = Disk::count(place, f);
        assert!(n > 0, "{say}");
        let d = Disk::new(place, 1, false, true, Kind::Good);
        f();
        d.once(1, say);
    };
    // the window shows nothing before the batch is opened
    for place in [&p.out(), &p.src, &p.top.join("elsewhere")] {
        assert_eq!(Disk::count(place, || drop(new())), 0, "{place:?}");
    }
    look(
        &|| {
            new().let_go(&bin);
        },
        &p.out(),
        "let go",
    );
    look(&|| drop(p.look()), &p.src, "scan");
    // at every moment while the old place is cleaned
    let parts = || fs::read_dir(p.out()).unwrap().count();
    let mut at = 0;
    loop {
        for k in 0..5 {
            fs::write(p.out().join(format!(".stillmoves-1-{k}.part")), "x").unwrap();
        }
        let j = new();
        at += 1;
        let d = Disk::new(&p.out(), at, true, true, Kind::Good);
        j.sweep();
        let what = d.what();
        if what.is_empty() {
            assert!(j.half_files().is_empty());
            break;
        }
        d.once(1, &what);
        drop(d);
        assert_eq!(j.half_files(), [p.out()], "{at} {what}");
        for m in ["a.MOV", "b.MOV", "c.MOV"] {
            assert!(p.out().join(m).exists(), "{at} {what}");
        }
    }
    assert!(at > 20, "{at}");
    assert_eq!(
        parts(),
        5,
        "three movies and two notes: {:?}",
        tree(&p.out()).keys()
    );
}

/// What Photos has got is noted in the program's own book and in the new folder. The first one may be lost.
fn some_in_photos(name: &str, lost: bool) -> (Place, Apart) {
    let plan = Plan {
        trash: true,
        ..library()
    };
    let (p, apart, j) = batch(name, plan);
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let a = j.to_import().into_iter().next().unwrap();
    j.importing(&a).unwrap();
    j.import_ended(&a, true).unwrap();
    drop(j);
    if lost {
        fs::remove_file(p.state().join("imported.txt")).unwrap();
    }
    (p, apart)
}
const BOOK: &str = ".stillmoves-imported";

/// As long as the folder cannot say what Photos has, nothing goes there: Photos would have it twice. Nobody waits for
/// that before the batch is on the page, and then once.
#[test]
fn a_book_that_cannot_be_read_is_not_an_empty_one() {
    for step in ["open", "read"] {
        for long in [false, true] {
            let say = format!("{step}, {long}");
            let (p, _apart) = some_in_photos("mute-book", true);
            let n = Arc::new(AtomicUsize::new(0));
            let hook = {
                let n = n.clone();
                play(move |what, f, _| {
                    if name(f) != BOOK || what != step {
                        return Play::Go;
                    }
                    n.fetch_add(1, Ordering::SeqCst);
                    Play::Fails { done: false, long }
                })
            };
            let (shelf, bin) = (Shelf::default(), Bin::new(&p));
            let j = Job::open(&p.state()).unwrap().unwrap();
            assert_eq!(n.load(Ordering::SeqCst), 0, "{say}");
            assert_eq!(work(&j, &shelf, &bin), Stop::BookUnread, "{say}");
            assert_eq!(n.load(Ordering::SeqCst), 1, "{say}");
            assert_eq!(j.shut(), Some(p.out().join(BOOK)), "{say}");
            assert!(shelf.names().is_empty() && bin.names().is_empty(), "{say}");
            drop(hook);
            assert_eq!(work(&j, &shelf, &bin), Stop::Finished, "{say}");
            assert_eq!(shelf.names(), ["b.HEIC", "c.HEIC"], "{say}");
            assert_eq!(j.tally().imported, 3, "{say}");
        }
    }
}

/// The disk is fine, and only the book in the new folder cannot be read. The page names that file, and what it says
/// one can do works: repair it, or take it away. Then what Photos has may only be added again if the program's own book
/// is lost, too.
#[test]
fn a_book_that_is_repaired_or_taken_away() {
    let mut ways = vec!["a folder"];
    if cfg!(unix) {
        ways.extend(["not read", "only written"]);
    }
    for way in ways {
        for lost in [true, false] {
            for repair in [true, false] {
                let say = format!("{way}, lost {lost}, repaired {repair}");
                let (p, _apart) = some_in_photos("bad-book", lost);
                let (book, aside) = (p.out().join(BOOK), p.top.join("aside"));
                let mode = |_m: u32| {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        fs::set_permissions(&book, fs::Permissions::from_mode(_m)).unwrap();
                    }
                };
                match way {
                    "a folder" => {
                        fs::rename(&book, &aside).unwrap();
                        fs::create_dir(&book).unwrap();
                    }
                    "not read" => mode(0),
                    _ => mode(0o200),
                }
                let (shelf, bin) = (Shelf::default(), Bin::new(&p));
                let j = Job::open(&p.state()).unwrap().unwrap();
                for _ in 0..2 {
                    assert_eq!(work(&j, &shelf, &bin), Stop::BookUnread, "{say}");
                    assert_eq!(j.shut(), Some(book.clone()), "{say}");
                }
                assert!(shelf.names().is_empty() && bin.names().is_empty(), "{say}");
                match (way, repair) {
                    ("a folder", true) => {
                        fs::remove_dir(&book).unwrap();
                        fs::rename(&aside, &book).unwrap();
                    }
                    (_, true) => mode(0o644),
                    (_, false) => fs::rename(&book, p.top.join("taken away")).unwrap(),
                }
                assert_eq!(work(&j, &shelf, &bin), Stop::Finished, "{say}");
                let all = ["a.HEIC", "b.HEIC", "c.HEIC"];
                let twice = lost && !repair;
                assert_eq!(shelf.names(), all[usize::from(!twice)..], "{say}");
                // the first one was not asked for by this batch
                assert!(
                    bin.names().ends_with(&["b.heic".into(), "c.heic".into()]),
                    "{say}"
                );
            }
        }
    }
}

/// What was made for Photos stays in the folder after all: that needs no book.
#[test]
fn without_photos_nobody_needs_the_book() {
    let (p, _apart) = some_in_photos("keeps", true);
    let book = p.out().join(BOOK);
    fs::remove_file(&book).unwrap();
    fs::create_dir(&book).unwrap();
    let (shelf, bin) = (Shelf::default(), Bin::new(&p));
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!(work(&j, &shelf, &bin), Stop::BookUnread);
    j.keep_in_folder().unwrap();
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert!(shelf.names().is_empty() && p.out().join("a.HEIC").exists());
    // and adding them later says the same
    let h = j.hand_over(&Control::default(), &shelf, &mut |_| {});
    assert_eq!(h.error.as_deref(), Some("book"));
    assert_eq!(j.shut(), Some(book));
}

/// Photos took the first one, and it was cleared from its folder; the batch went elsewhere, and a copy of it is there.
/// The program's own book is lost, but the notes of the batch know it, whatever has become of the first folder.
#[test]
fn what_was_cleared_is_in_photos() {
    let p = Place::new("cleared-copy");
    let _apart = Apart::new(&p);
    let d = samsung(1);
    p.put("a.heic", &d);
    p.put("copy.heic", &d[..d.len() * 2 / 3]);
    let j = p.job(library());
    let (shelf, bin) = (Shelf::default(), Bin::new(&p));
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!((shelf.names().len(), p.out().exists()), (1, false));
    drop(j);
    fs::remove_file(p.state().join("imported.txt")).unwrap();
    p.put("copy.heic", &d);
    let j = Job::open(&p.state()).unwrap().unwrap();
    j.set_dest(&p.top.join("elsewhere")).unwrap();
    assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 1);
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!(shelf.names(), ["a.HEIC"]);
}

/// The batch was in another folder before, and only that knows, from another batch, that Photos has this one. If it is
/// on the same disk, it is asked first; if it cannot say it, nothing waits. On another disk that does not answer, it is
/// not asked at all then, but it is when the batch is opened.
#[test]
fn a_folder_without_a_copy_is_asked_as_well() {
    for (bad, one) in [("", true), ("book", true), ("disk", false), ("", false)] {
        let say = format!("{bad:?}, one disk: {one}");
        let p = Place::new("old-book");
        p.put("a.heic", &samsung(1));
        let to = p.top.join("elsewhere");
        let _apart = Apart::new(&p);
        if one {
            apart(vec![p.src.clone()]);
        }
        let j = p.job(library());
        j.set_dest(&to).unwrap();
        let c = Control::default();
        assert_eq!(j.run(&c, &mut |_| {}), Stop::Finished);
        let id = j.to_import()[0].pair.clone();
        fs::create_dir(p.out()).unwrap();
        fs::write(p.out().join(".stillmoves-folder"), "{}").unwrap();
        fs::write(p.out().join(BOOK), format!("+{id}\n")).unwrap();
        let old = p.out().join(BOOK);
        if bad == "book" {
            fs::remove_file(&old).unwrap();
            fs::create_dir(&old).unwrap();
        }
        let shelf = Shelf::default();
        if !one && bad.is_empty() {
            assert!(j.look_around(), "{say}");
        }
        let disk = (bad == "disk").then(|| Disk::new(&p.out(), 1, false, true, Kind::Good));
        let h = j.hand_over(&c, &shelf, &mut |_| {});
        if let Some(d) = disk {
            assert_eq!(d.what(), "", "{say}");
        }
        assert_eq!(h.error, None, "{say}");
        assert_eq!(shelf.names().len(), usize::from(!bad.is_empty()), "{say}");
    }
}

/// Whoever pauses while one folder is asked does not wait for the next one.
#[test]
fn after_a_pause_no_other_folder_is_asked() {
    let (p, _apart) = some_in_photos("pause-books", true);
    apart(vec![p.src.clone()]);
    let j = Job::open(&p.state()).unwrap().unwrap();
    j.set_dest(&p.top.join("elsewhere")).unwrap();
    fs::create_dir(p.top.join("elsewhere")).unwrap();
    let c = Arc::new(Control::default());
    let hook = {
        let c = c.clone();
        play(move |_, f, _| {
            assert!(!(c.stopped() && f.ends_with("elsewhere")));
            if name(f) == BOOK {
                c.stop();
            }
            Play::Go
        })
    };
    let shelf = Shelf::default();
    j.hand_over(&c, &shelf, &mut |_| {});
    drop(hook);
    assert!(c.stopped() && shelf.names().is_empty());
}

/// The disk is away for a moment when the work begins again, just when what was left there is to be cleaned, and back
/// for the rest of it. After that nobody would look for it.
#[test]
fn what_was_left_is_cleaned_once_the_disk_is_back() {
    let mut at = 0;
    loop {
        at += 1;
        // more of them would look there more than once
        let p = Place::new("back-at-once");
        let _apart = Apart::new(&p);
        p.put("a.heic", &samsung(1));
        let j = p.job(Plan::default());
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
        drop(j);
        let log = p.state().join("batch.jsonl");
        let text = fs::read_to_string(&log).unwrap();
        let open = |l: &&str| !l.contains("\"t\":\"done\"") && !l.contains("\"t\":\"ran\"");
        let text: Vec<&str> = text.lines().filter(open).collect();
        fs::write(&log, text.join("\n") + "\n").unwrap();
        let part = p.out().join(".stillmoves-1-1.part");
        fs::write(&part, "x").unwrap();
        let j = Job::open(&p.state()).unwrap().unwrap();
        let d = Disk::new(&p.out(), at, false, false, Kind::Good);
        j.run(&Control::default(), &mut |_| {});
        let what = d.what();
        drop(d);
        if j.tally().pending > 0 {
            j.run(&Control::default(), &mut |_| {});
        }
        assert!(!part.exists() || !j.part_files().is_empty(), "{at}: {what}");
        if what.is_empty() {
            break;
        }
    }
    assert!(at > 20, "{at}");
}

/// The same content is in two new folders, and the one that is asked later knows that Photos has it, or cannot say it.
#[test]
fn every_folder_with_a_copy_is_asked_what_photos_has() {
    for mute in [false, true] {
        let p = Place::new("two-books");
        let _apart = Apart::new(&p);
        let d = samsung(1);
        p.put("a.heic", &d);
        p.put("b.heic", &samsung(2));
        // broken for now
        p.put("copy.heic", &d[..d.len() * 2 / 3]);
        let j = p.job(library());
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
        let a = j.to_import().remove(0);
        j.importing(&a).unwrap();
        j.import_ended(&a, true).unwrap();
        drop(j);
        fs::remove_file(p.state().join("imported.txt")).unwrap();
        p.put("copy.heic", &d);
        let j = Job::open(&p.state()).unwrap().unwrap();
        j.set_dest(&p.top.join("elsewhere")).unwrap();
        assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 1);
        let out = p.out();
        let hook = play(
            move |what, f, _| match mute && what == "open" && *f == out.join(BOOK) {
                true => Play::Fails {
                    done: false,
                    long: false,
                },
                false => Play::Go,
            },
        );
        let (shelf, bin) = (Shelf::default(), Bin::new(&p));
        let end = work(&j, &shelf, &bin);
        assert_eq!(
            end,
            if mute {
                Stop::BookUnread
            } else {
                Stop::Finished
            }
        );
        drop(hook);
        assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
        assert_eq!(shelf.names(), ["b.HEIC"], "{mute}");
    }
}

/// Only a Mac has Photos. What goes into a folder never needs that file, and no disk is asked because of it.
#[test]
fn a_batch_for_a_folder_never_asks_what_photos_has() {
    for plan in [Plan::default(), trash(), beside()] {
        let (p, _apart, j) = batch("no-book", plan);
        drop(j);
        fs::create_dir(p.out()).unwrap();
        let hook = play(|_, f, _| {
            assert_ne!(name(f), BOOK);
            Play::Go
        });
        let j = Job::open(&p.state()).unwrap().unwrap();
        let end = work(&j, &Shelf::default(), &Bin::new(&p));
        assert_eq!((end, j.tally().done), (Stop::Finished, 3));
        drop(hook);
    }
}

/// The notes are spoiled, and name files that are not this program's own temporary ones. Those stay, and the page does
/// not speak of them.
#[test]
fn spoiled_notes_delete_nothing_else() {
    let (p, _apart, j) = batch("bad-notes", Plan::default());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    drop(j);
    let wrong = [
        "a.HEIC",
        "a.MOV",
        "mine.part",
        ".stillmoves-.part",
        ".stillmoves-1.part",
        ".stillmoves-1-.part",
        ".stillmoves--1.part",
        ".stillmoves-1-2-3.part",
        ".stillmoves-1-x.part",
        ".stillmoves-1-2.part.heic",
        "x.stillmoves-1-2.part",
        ".stillmoves-results",
    ];
    let right = ".stillmoves-1-2.part";
    let mut all: Vec<PathBuf> = wrong.iter().map(|n| p.out().join(n)).collect();
    all.push(p.src.join("b.heic"));
    for f in all.iter().filter(|f| !f.exists()) {
        fs::write(f, "mine").unwrap();
    }
    fs::write(p.out().join(right), "half").unwrap();
    let open = |left: &[PathBuf]| {
        let log = p.state().join("batch.jsonl");
        let line = serde_json::json!({ "t": "ran", "ms": 0, "left": left });
        let text = fs::read_to_string(&log).unwrap() + &line.to_string() + "\n";
        fs::write(&log, text).unwrap();
        Job::open(&p.state()).unwrap().unwrap()
    };
    let _one = sweeping();
    let j = open(&all);
    assert!(j.part_files().is_empty());
    j.sweep();
    assert!(all.iter().all(|f| f.exists()));
    drop(j);
    let j = open(&[p.out().join(right)]);
    assert_eq!(j.part_files(), [p.out()]);
    assert!(j.sweep() && j.part_files().is_empty());
    assert!(!p.out().join(right).exists() && all.iter().all(|f| f.exists()));
}

/// The program's own work goes on at once when the user tries again, and does not remember what was.
#[test]
fn a_new_try_asks_again() {
    let (p, _apart, j) = batch("tries-again", Plan::default());
    let run = |j: &Job| j.run(&Control::default(), &mut |_| {});
    let d = Disk::new(&p.out(), 1, false, true, Kind::Good);
    assert_eq!(run(&j), Stop::DestGone);
    drop(d);
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(run(&j), Stop::Finished);
}

/// What the system says to each question: the question, the file or folder, and how many were asked before.
fn play(f: impl Fn(&str, &Path, usize) -> Play + Send + Sync + 'static) -> Played {
    let n = AtomicUsize::new(0);
    let f = move |what: &str, p: &Path| f(what, p, n.fetch_add(1, Ordering::SeqCst));
    hook(f);
    Played
}
struct Played;
impl Drop for Played {
    fn drop(&mut self) {
        // also after a test has failed
        unhook();
    }
}
const LONG: Play = Play::Fails {
    done: false,
    long: true,
};
fn dozen(p: &Place) {
    for k in 1..=12 {
        p.put(&format!("{k:02}.heic"), &samsung(k));
    }
}
fn one_disk(p: &Place) -> Apart {
    let a = Apart::new(p);
    apart(vec![p.top.clone()]);
    a
}
fn counts(j: &Job) -> (u64, u64, u64, u64) {
    let t = j.tally();
    (t.done, t.failed, t.pending, t.moved)
}

/// A bad sector: the system tries for a long time before it says that one file cannot be read. The disk is fine, so
/// all the others are done, and only that one has failed. It is not said that the originals' folder is gone.
#[test]
fn a_file_that_fails_slowly_is_only_one_file() {
    for step in ["meta", "open", "read"] {
        for same in [false, true] {
            for bad in [
                &["04.heic"][..],
                &["01.heic", "04.heic", "05.heic", "12.heic"],
            ] {
                let say = format!("{step}, {same}, {bad:?}");
                let p = Place::new("bad-file");
                let _apart = if same { one_disk(&p) } else { Apart::new(&p) };
                dozen(&p);
                let j = p.job(trash());
                let bin = Bin::new(&p);
                let waits = Arc::new(AtomicUsize::new(0));
                let (n, src) = (waits.clone(), p.src.clone());
                let hook = play(move |what, f, _| {
                    let it = f.starts_with(&src) && bad.contains(&&*name(f));
                    if !it || what != step {
                        return Play::Go;
                    }
                    n.fetch_add(1, Ordering::SeqCst);
                    LONG
                });
                assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished, "{say}");
                let (b, n) = (bad.len() as u64, waits.load(Ordering::SeqCst));
                assert_eq!(counts(&j), (12 - b, b, 0, 12 - b), "{say}");
                assert_eq!(n, bad.len(), "{say}: asked again");
                assert_eq!(parts(&p), 0, "{say}");
                assert_eq!(p.files(&p.out()).len(), 2 * (12 - bad.len()), "{say}");
                let rows = j.problems(&all(), 0, 99).rows;
                assert!(
                    rows.iter().all(|r| r.code == Code::Other && r.retry),
                    "{say}"
                );
                let names: Vec<_> = rows.iter().map(|r| &*r.name).collect();
                assert_eq!(names, bad, "{say}");
                assert_eq!(p.originals(), bad, "{say}");
                drop(hook);
                // it can be read after all
                assert_eq!(j.retry(&all(), &Control::default()).unwrap(), b, "{say}");
                assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished, "{say}");
                assert_eq!(counts(&j), (12, 0, 0, 12), "{say}");
            }
        }
    }
}

/// Originals on two disks, and one does not answer: those on the other are done. Then it is back.
#[test]
fn the_disk_that_answers_is_done_first() {
    for lost in ["one", "two"] {
        let p = Place::new("two-disks");
        let _apart = Apart::new(&p);
        let roots = ["one", "two"].map(|r| p.src.join(r));
        apart(vec![roots[0].clone(), roots[1].clone(), p.out()]);
        for k in 1..=12 {
            let r = if k <= 6 { "one" } else { "two" };
            p.put(&format!("{r}/{k:02}.heic"), &samsung(k));
        }
        let f = look(&roots);
        let source = f.source();
        let j = Job::begin_with(&p.state(), f, &source, &p.out(), Plan::default()).unwrap();
        for _ in 0..2 {
            let disk = Disk::new(&p.src.join(lost), 1, false, true, Kind::Good);
            assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::SourceGone);
            disk.once(most(), lost);
            assert_eq!(counts(&j), (6, 0, 6, 0), "{lost}");
            assert_eq!(parts(&p), 0, "{lost}");
            drop(disk);
            std::thread::sleep(Duration::from_millis(1100));
        }
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
        assert_eq!(counts(&j), (12, 0, 0, 0), "{lost}");
    }
}

/// The user pauses while the system tries to read a bad file: nothing more is asked after that, also not whether the
/// folder is there. And the next time this file comes last.
#[test]
fn to_pause_waits_for_nothing_more() {
    for step in ["read", "close"] {
        pause_at(step);
    }
}
fn pause_at(step: &'static str) {
    let p = Place::new("bad-pause");
    let _apart = one_disk(&p);
    dozen(&p);
    let j = p.job(Plan::default());
    let c = Arc::new(Control::default());
    let after = Arc::new(Mutex::new(Vec::new()));
    let hook = {
        let (c, after, src) = (c.clone(), after.clone(), p.src.clone());
        play(move |what, f, _| {
            if c.stopped() && f == src {
                after.lock().unwrap().push(what.to_string());
            }
            if what == step && f == src.join("01.heic") {
                c.stop();
                return LONG;
            }
            Play::Go
        })
    };
    assert_eq!(j.run(&c, &mut |_| {}), Stop::Paused);
    assert!(after.lock().unwrap().is_empty(), "{after:?}");
    let (done, failed, ..) = counts(&j);
    assert!(done < 12 && failed == 0);
    drop(hook);
    c.clear();
    let order = Arc::new(Mutex::new(Vec::new()));
    let hook = {
        let (order, src) = (order.clone(), p.src.clone());
        play(move |_, f, _| {
            let mut o = order.lock().unwrap();
            if f.parent() == Some(&*src) && !o.contains(&name(f)) {
                o.push(name(f));
            }
            match name(f) == "01.heic" {
                true => LONG,
                false => Play::Go,
            }
        })
    };
    assert_eq!(j.run(&c, &mut |_| {}), Stop::Finished);
    assert_eq!(counts(&j), (11, 1, 0, 0));
    drop(hook);
    let order = order.lock().unwrap();
    assert_eq!(order.last().unwrap(), "01.heic", "{order:?}");
}

/// The folder of the originals is asked once whether it is there. If the system does not know it any more, or it
/// gives up on that as well, it is not the fault of a file.
#[test]
fn the_folder_is_asked_once() {
    for (long, step) in [
        (true, "meta"),
        (true, "list"),
        (true, "next"),
        (false, "meta"),
    ] {
        let p = Place::new("bad-root");
        let _apart = Apart::new(&p);
        dozen(&p);
        let j = p.job(Plan::default());
        let asked = Arc::new(AtomicUsize::new(0));
        let hook = {
            let (n, src) = (asked.clone(), p.src.clone());
            play(move |what, f, _| match () {
                () if f == src && what == step => {
                    n.fetch_add(1, Ordering::SeqCst);
                    Play::Fails { done: false, long }
                }
                () if what == "read" && f.starts_with(&src) => LONG,
                () => Play::Go,
            })
        };
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::SourceGone);
        assert_eq!(counts(&j), (0, 0, 12, 0));
        assert_eq!(asked.load(Ordering::SeqCst), 1, "{long}, {step}");
        drop(hook);
    }
}

/// One question of all fails, after a long time, and everything is on one disk that is there. At most one photo has
/// failed, or the folder itself did not answer; and nothing is lost.
#[test]
fn whatever_fails_slowly_costs_one_photo() {
    let want = pairs();
    let (mut failed, mut stayed) = (0, 0);
    for done in [false, true] {
        for at in 0.. {
            let (p, _apart, j) = batch("slow-once", trash());
            apart(vec![p.top.clone()]);
            let bin = Bin::new(&p);
            let what = Arc::new(Mutex::new((String::new(), 0, 0)));
            let hook = {
                let (w, state) = (what.clone(), p.state());
                play(move |what, f, _| {
                    let mut w = w.lock().unwrap();
                    if f.starts_with(&state) {
                        return Play::Go;
                    }
                    if matches!(what, "read" | "seek" | "write" | "close") {
                        w.2 += 1;
                        if w.2 % 9 != 1 {
                            return Play::Go;
                        }
                    }
                    w.1 += 1;
                    if w.1 != at + 1 {
                        return Play::Go;
                    }
                    w.0 = format!("{what} {}", f.display());
                    Play::Fails { done, long: true }
                })
            };
            let end = work(&j, &Shelf::default(), &bin);
            drop(hook);
            let what = what.lock().unwrap().0.clone();
            let say = format!("{at}, {what}, done: {done}, {end:?}");
            sound(&p, &bin, &want, &[], &say);
            if what.is_empty() {
                assert_eq!(end, Stop::Finished);
                break;
            }
            let t = j.tally();
            assert!(t.failed <= 1, "{say}");
            failed += t.failed;
            if end == Stop::Finished {
                assert_eq!(t.done + t.failed, 3, "{say}");
                // a temporary file that is not deleted is known, and deleted later, here or in a new window
                let left = usize::from(what.starts_with("remove") && !done && parts(&p) > 0);
                assert_eq!(parts(&p), left, "{say}");
                assert_eq!(j.part_files().len(), left, "{say}");
                stayed += left;
                if left > 0 && at % 2 == 0 {
                    let _one = sweeping();
                    assert!(j.sweep(), "{say}");
                    assert_eq!((parts(&p), j.part_files().len()), (0, 0), "{say}");
                }
            }
            drop(j);
            let j = Job::open(&p.state()).unwrap().unwrap();
            {
                let _one = sweeping();
                j.sweep();
            }
            if end == Stop::Finished {
                assert_eq!((parts(&p), j.part_files().len()), (0, 0), "{say}");
            }
            j.check();
            j.retry(&all(), &Control::default()).unwrap();
            let end = work(&j, &Shelf::default(), &bin);
            assert!(matches!(end, Stop::Finished | Stop::Vanished), "{say}");
            assert_eq!((j.tally().done, parts(&p)), (3, 0), "{say}");
            sound(&p, &bin, &want, &[], &say);
            let six = ["a.HEIC", "a.MOV", "b.HEIC", "b.MOV", "c.HEIC", "c.MOV"];
            assert_eq!(p.files(&p.out()), six, "{say}");
        }
    }
    assert!(failed > 5, "{failed}");
    // in one step they get their name, and nothing has to be deleted
    assert_eq!(stayed > 3, as_windows(), "{stayed}");
}

/// Another program has a temporary file open, or its disk is away when it is to be deleted. The photo is finished, and
/// the file is not forgotten: it goes as soon as that is possible, and with it the folder that was only for Photos.
#[test]
fn a_temporary_file_that_stays_is_not_forgotten() {
    for (case, plan) in [
        ("soon", trash()),
        ("later", trash()),
        ("new window", trash()),
        ("away", trash()),
        ("deleted", trash()),
        ("photos", library()),
        ("beside", beside()),
    ] {
        let p = Place::new("part-stays");
        let _apart = one_disk(&p);
        p.put("sub/a.heic", &samsung(1));
        let j = p.job(plan);
        let usb = p.top.join("usb");
        if case == "away" {
            fs::create_dir(&usb).unwrap();
            j.set_dest(&usb.join("new")).unwrap();
        }
        let (held, n) = (Arc::new(AtomicUsize::new(1)), Arc::new(AtomicUsize::new(0)));
        let hook = {
            let (held, n) = (held.clone(), n.clone());
            play(move |what, f, _| {
                let part = name(f).ends_with(".part");
                // as on Windows: a second name, and then the first one is deleted
                if what == "rename new" {
                    return Play::Fails {
                        done: false,
                        long: false,
                    };
                }
                let tries = match what == "remove" && part {
                    true => n.fetch_add(1, Ordering::SeqCst),
                    false => return Play::Go,
                };
                let held = held.load(Ordering::SeqCst) == 1;
                match held && (case != "soon" || tries < 2) {
                    true => Play::Fails {
                        done: false,
                        long: false,
                    },
                    false => Play::Go,
                }
            })
        };
        let (bin, shelf) = (Bin::new(&p), Shelf::default());
        assert_eq!(work(&j, &shelf, &bin), Stop::Finished, "{case}");
        let there = |p: &Place| parts_in(&p.top);
        let _one = sweeping();
        if case == "soon" {
            assert_eq!((there(&p), j.part_files().len()), (0, 0));
            continue;
        }
        assert_eq!((there(&p), j.part_files().len()), (2, 1), "{case}");
        j.sweep();
        assert_eq!((there(&p), j.part_files().len()), (2, 1), "{case}");
        held.store(0, Ordering::SeqCst);
        match case {
            "away" => {
                let gone = p.top.join("gone");
                fs::rename(&usb, &gone).unwrap();
                assert!(!j.sweep());
                assert_eq!((there(&p), j.part_files().len()), (2, 1));
                fs::rename(&gone, &usb).unwrap();
            }
            "deleted" => fs::remove_dir_all(p.out()).unwrap(),
            _ => {}
        }
        let j = match case {
            "new window" | "photos" => {
                drop(j);
                Job::open(&p.state()).unwrap().unwrap()
            }
            _ => j,
        };
        assert!(j.sweep(), "{case}");
        assert_eq!((there(&p), j.part_files().len()), (0, 0), "{case}");
        assert_eq!(
            p.out().exists(),
            !["photos", "beside", "away", "deleted"].contains(&case),
            "{case}"
        );
        // that is in the notes as well
        drop(j);
        let j = Job::open(&p.state()).unwrap().unwrap();
        assert!(j.part_files().is_empty(), "{case}");
        drop(hook);
    }
}

/// The disk is away in the very moment when a temporary file is to be deleted, and back in the next one. It is not found
/// then, but it is there.
#[test]
fn a_temporary_file_on_a_disk_that_was_away_for_a_moment_goes() {
    let p = Place::new("part-blink");
    let _apart = one_disk(&p);
    p.put("a.heic", &samsung(1));
    let j = p.job(Plan::default());
    let (usb, gone, n) = (
        p.top.join("usb"),
        p.top.join("gone"),
        Arc::new(AtomicUsize::new(0)),
    );
    fs::create_dir(&usb).unwrap();
    j.set_dest(&usb.join("new")).unwrap();
    let hook = {
        let (usb, gone, n) = (usb.clone(), gone.clone(), n.clone());
        play(move |what, f, _| {
            if what == "rename new" {
                return Play::Fails {
                    done: false,
                    long: false,
                };
            }
            if gone.exists() {
                fs::rename(&gone, &usb).unwrap();
            }
            let part = what == "remove" && name(f).ends_with(".part");
            if part && n.fetch_add(1, Ordering::SeqCst) < 2 {
                fs::rename(&usb, &gone).unwrap();
            }
            Play::Go
        })
    };
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    drop(hook);
    assert_eq!((n.load(Ordering::SeqCst), parts_in(&usb)), (4, 0));
    assert!(j.part_files().is_empty() && usb.join("new/a.HEIC").exists());
}
fn parts_in(folder: &Path) -> usize {
    let all = tree(folder).into_keys();
    all.filter(|f| name(f).ends_with(".part")).count()
}

/// What a killed program has left cannot be deleted when the work goes on. Everything is finished then, and it is still
/// known. Something else with such a name is not touched.
#[test]
fn what_a_killed_program_left_is_not_forgotten() {
    let (p, _apart, j) = batch("killed-part", trash());
    let c = Arc::new(Control::default());
    let hook = {
        let c = c.clone();
        play(move |what, _, _| {
            if what == "sync" {
                c.stop();
            }
            Play::Go
        })
    };
    assert_eq!(j.run(&c, &mut |_| {}), Stop::Paused);
    drop((hook, j));
    // it had begun with all of them
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    let ended = |l: &&str| {
        ["done", "ran"]
            .iter()
            .any(|t| l.contains(&format!("\"t\":\"{t}\"")))
    };
    let text = text
        .lines()
        .filter(|l| !ended(l))
        .collect::<Vec<_>>()
        .join("\n");
    fs::write(&log, text + "\n").unwrap();
    let (half, folder) = (
        p.out().join(".stillmoves-1-1.part"),
        p.out().join(".stillmoves-1-2.part"),
    );
    fs::write(&half, "half").unwrap();
    fs::create_dir(&folder).unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    let hook = {
        let half = half.clone();
        play(move |what, f, _| match what == "remove" && f == half {
            true => Play::Fails {
                done: false,
                long: false,
            },
            false => Play::Go,
        })
    };
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert!(half.exists());
    assert_eq!(j.part_files(), [p.out()]);
    drop((hook, j));
    let j = Job::open(&p.state()).unwrap().unwrap();
    let _one = sweeping();
    assert!(j.sweep() && j.part_files().is_empty());
    assert!(!half.exists() && folder.is_dir());
}

/// The same while folders are looked through, and while failed ones are looked at again.
#[test]
fn a_look_goes_on_after_a_bad_file() {
    let p = Place::new("bad-look");
    let _apart = one_disk(&p);
    dozen(&p);
    for k in 0..6 {
        live(&p, &format!("sub{k}/l"), 20 + k);
        p.put(&format!("sub{k}/copy.heic"), &samsung(1));
    }
    let clean = {
        let n = Arc::new(AtomicUsize::new(0));
        let (c, src) = (n.clone(), p.src.clone());
        let _hook = play(move |_, f, _| {
            c.fetch_add(usize::from(f.starts_with(&src)), Ordering::SeqCst);
            Play::Go
        });
        let c = p.look().counts;
        (c, n.load(Ordering::SeqCst))
    };
    assert_eq!(clean.0.twins, 6);
    let mut some = 0;
    for at in (0..clean.1).step_by(3) {
        let hit = Arc::new(Mutex::new(String::new()));
        let (h, src, n) = (hit.clone(), p.src.clone(), AtomicUsize::new(0));
        let hook = play(move |what, f, _| {
            if !f.starts_with(&src) || n.fetch_add(1, Ordering::SeqCst) != at {
                return Play::Go;
            }
            *h.lock().unwrap() = format!("{what} {}", f.display());
            LONG
        });
        let f = p.look();
        drop(hook);
        let hit = hit.lock().unwrap();
        if hit.ends_with(&*p.src.to_string_lossy()) {
            continue;
        }
        let rows = f.problems(&all(), 0, 999).rows;
        let bad: Vec<_> = rows.iter().map(|r| (&*r.name, r.code)).collect();
        // half of a pair that is not known makes the other half a problem as well
        assert!(bad.len() <= 2, "{at} {hit}: {bad:?}");
        some += usize::from(!bad.is_empty());
    }
    assert!(some > 10, "{some}");
}

/// Everybody who looks through a large folder knows it when the disk is given up.
#[test]
fn a_scan_does_not_wait_for_every_file() {
    let p = Place::new("dead-look");
    let _apart = Apart::new(&p);
    for k in 0..30 {
        p.put(&format!("{k}.heic"), &samsung(k));
        live(&p, &format!("sub{k}/l"), 100 + k);
        p.put(&format!("sub{k}/x.heic"), &samsung(k));
    }
    let n = Disk::count(&p.src, || drop(p.look()));
    let mut at = 1;
    while at < n {
        let d = Disk::new(&p.src, at, false, true, Kind::Good);
        drop(p.look());
        let waits: u32 = d.0.lock().unwrap().waits.values().sum();
        assert!(waits as usize <= most() + 3, "{at} of {n}: {waits}");
        at += n / 40;
    }
}

/// The first one that is tried again takes long and fails. The others are not said to have failed for that.
#[test]
fn to_try_again_goes_on_after_a_bad_file() {
    let p = Place::new("bad-retry");
    let _apart = one_disk(&p);
    dozen(&p);
    let j = p.job(Plan::default());
    let src = p.src.clone();
    let hook = play(
        move |what, f, _| match what == "read" && f.starts_with(&src) {
            true => Play::Fails {
                done: false,
                long: false,
            },
            false => Play::Go,
        },
    );
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert_eq!(counts(&j), (0, 12, 0, 0));
    drop(hook);
    let hook = play(|what, f, _| match what == "read" && name(f) == "01.heic" {
        true => LONG,
        false => Play::Go,
    });
    assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 11);
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert_eq!(counts(&j), (11, 1, 0, 0));
    drop(hook);
}

/// The disk says that it has written everything, and what can be read afterwards is something else. That is no
/// result, and its original stays.
#[test]
fn what_was_written_is_read_again() {
    for (n, ending) in [(0, ".HEIC"), (1, ".MOV")] {
        let (p, _apart, j) = batch("bad-write", trash());
        let bin = Bin::new(&p);
        let order = Arc::new(Mutex::new(Vec::new()));
        let hook = {
            let (order, out, k) = (order.clone(), p.out(), AtomicUsize::new(0));
            play(move |what, f, _| {
                let part = f.starts_with(&out) && name(f).ends_with(".part");
                if part && what == "sync" {
                    order.lock().unwrap().push(name(f));
                    // the first movie or the first photo of all
                    if k.fetch_add(1, Ordering::SeqCst) == 1 - n {
                        let mut d = fs::read(f).unwrap();
                        let i = d.len() / 2;
                        d[i] ^= 1;
                        fs::write(f, d).unwrap();
                    }
                }
                Play::Go
            })
        };
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        drop(hook);
        assert_eq!(counts(&j), (2, 1, 0, 2), "{ending}");
        assert_eq!((p.files(&p.out()).len(), parts(&p)), (4, 0), "{ending}");
        assert_eq!(p.originals().len(), 1);
        sound(&p, &bin, &pairs(), &[], ending);
    }
}

/// Everything is on the disk before it gets its name, and what could not be brought there gets none.
#[test]
fn it_is_on_the_disk_before_it_has_its_name() {
    let (p, _apart, j) = batch("synced", trash());
    let bin = Bin::new(&p);
    let hook = play(
        |what, f, _| match what == "sync" && name(f).ends_with(".part") {
            true => Play::Fails {
                done: true,
                long: false,
            },
            false => Play::Go,
        },
    );
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    drop(hook);
    assert_eq!(counts(&j), (0, 3, 0, 0));
    assert!(p.files(&p.out()).is_empty() && parts(&p) == 0);
}

/// A half result from before a crash is compared, and the disk goes away meanwhile. It is not taken for a file of
/// somebody else, so the new one does not get another name.
#[test]
fn a_half_result_keeps_its_name() {
    for at in 1.. {
        let (p, _apart, j) = batch("half-name", Plan::default());
        let run = |j: &Job| j.run(&Control::default(), &mut |_| {});
        assert_eq!(run(&j), Stop::Finished);
        drop(j);
        for f in ["a.HEIC", "b.HEIC", "c.HEIC", ".stillmoves-results"] {
            fs::remove_file(p.out().join(f)).unwrap();
        }
        fs::remove_dir_all(p.state()).unwrap();
        let j = p.job(Plan::default());
        let disk = Disk::new(&p.out(), at, false, true, Kind::Good);
        run(&j);
        let what = disk.what();
        drop(disk);
        if what.is_empty() {
            break;
        }
        drop(j);
        let j = Job::open(&p.state()).unwrap().unwrap();
        assert_eq!(run(&j), Stop::Finished, "{at} {what}");
        let six = ["a.HEIC", "a.MOV", "b.HEIC", "b.MOV", "c.HEIC", "c.MOV"];
        assert_eq!(p.files(&p.out()), six, "{at} {what}");
    }
}

/// The disk with the new files is pulled out just before a folder is made there. That folder is not made again in
/// the empty place: the new files would be where nobody looks for them.
#[test]
fn nothing_is_made_where_the_disk_was() {
    let p = Place::new("pulled");
    p.put("d/e/a.heic", &samsung(1));
    let j = p.job(trash());
    let (out, away) = (p.top.join("nas/out"), p.top.join("away"));
    fs::create_dir(p.top.join("nas")).unwrap();
    j.set_dest(&out).unwrap();
    let hook = {
        let (nas, out, away) = (p.top.join("nas"), out.clone(), away.clone());
        play(move |what, f, _| {
            if what == "make" && f.starts_with(out.join("d")) && nas.exists() {
                fs::rename(&nas, &away).unwrap();
            }
            Play::Go
        })
    };
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::DestGone);
    drop(hook);
    assert!(!p.top.join("nas").exists());
    assert_eq!(counts(&j), (0, 0, 1, 0));
    fs::rename(&away, p.top.join("nas")).unwrap();
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.files(&out), ["d/e/a.HEIC", "d/e/a.MOV"]);
}

/// To close a file or a folder may take minutes. If its folder does not answer after that, nothing more is asked.
#[test]
fn to_close_a_file_is_a_question_too() {
    for (step, ending) in [("folder", "in"), ("file", "a.heic")] {
        for there in [false, true] {
            let p = Place::new("closing");
            let _apart = Apart::new(&p);
            p.put("a.heic", &samsung(1));
            let asked = Arc::new(Mutex::new(Vec::new()));
            let hook = {
                let (a, src) = (asked.clone(), p.src.clone());
                play(move |what, f, _| {
                    if !f.starts_with(&src) {
                        return Play::Go;
                    }
                    let mut a = a.lock().unwrap();
                    let closed = a.contains(&format!("close {ending}"));
                    a.push(format!("{what} {}", name(f)));
                    match what == "close" && name(f) == ending || closed && f == src && !there {
                        true => LONG,
                        false => Play::Go,
                    }
                })
            };
            let found = p.look();
            drop(hook);
            let asked = asked.lock().unwrap();
            let i = asked.iter().position(|a| *a == format!("close {ending}"));
            let after = &asked[i.expect(step) + 1..];
            if there {
                assert!(found.problems(&all(), 0, 9).rows.is_empty(), "{step}");
                assert_eq!(found.tally().total, 1, "{step}");
            } else {
                assert_eq!(after, ["meta in"], "{step}: {asked:?}");
            }
        }
    }
}

/// Originals on several disks, two threads at work, and suddenly nothing answers. The user pauses while both wait: none
/// of them asks anything after that, also no other disk.
#[test]
fn after_a_pause_no_other_disk_is_asked() {
    let p = Place::new("pause-disks");
    let _apart = Apart::new(&p);
    let roots = ["one", "three", "two"].map(|r| p.src.join(r));
    for k in 0..60 {
        p.put(&format!("one/{k}.heic"), &samsung(k));
    }
    live(&p, "two/a", 1);
    live(&p, "three/a", 2);
    let mut disks = roots.to_vec();
    disks.push(p.out());
    apart(disks);
    let f = look(&roots);
    let source = f.source();
    let j = Job::begin_with(&p.state(), f, &source, &p.out(), Plan::default()).unwrap();
    let c = Arc::new(Control::default());
    let late = Arc::new(Mutex::new(Vec::new()));
    let wait = Arc::new(Mutex::new(BTreeSet::new()));
    let two = Arc::new(AtomicUsize::new(0));
    let hook = {
        let (c, late, wait, two) = (c.clone(), late.clone(), wait.clone(), two.clone());
        let src = p.src.clone();
        play(move |what, f, _| {
            if !f.starts_with(&src) {
                return Play::Go;
            }
            if two.load(Ordering::SeqCst) == 0 {
                // long enough to find out that two at a time are better
                std::thread::sleep(Duration::from_millis(u64::from(what == "open") * 9));
                return Play::Go;
            }
            if c.stopped() {
                late.lock().unwrap().push(format!("{what} {}", f.display()));
            }
            let all = {
                let mut w = wait.lock().unwrap();
                w.insert(format!("{:?}", current().id()));
                w.len()
            };
            if all == 2 {
                c.stop();
            }
            while !c.stopped() {
                std::thread::sleep(Duration::from_millis(1));
            }
            LONG
        })
    };
    let mut told = |l: &Live| {
        if l.width == 2 {
            two.store(1, Ordering::SeqCst);
        }
    };
    assert_eq!(j.run(&c, &mut told), Stop::Paused);
    drop(hook);
    assert_eq!(wait.lock().unwrap().len(), 2);
    let late = late.lock().unwrap();
    assert!(late.is_empty(), "{late:?}");
    let (done, failed, pending, _) = counts(&j);
    assert!(done > 0 && failed == 0 && pending > 2);
}

/// The user pauses while the folders are asked whether they are there: the next one is not asked any more.
#[test]
fn a_pause_counts_while_folders_are_asked() {
    let p = Place::new("pause-roots");
    let _apart = Apart::new(&p);
    let roots = ["one", "two", "three"].map(|r| p.src.join(r));
    for (r, k) in ["one", "two", "three"].into_iter().zip(0..) {
        p.put(&format!("{r}/a.heic"), &samsung(k));
    }
    let mut disks = roots.to_vec();
    disks.push(p.out());
    apart(disks);
    let f = look(&roots);
    let source = f.source();
    let j = Job::begin_with(&p.state(), f, &source, &p.out(), Plan::default()).unwrap();
    let c = Arc::new(Control::default());
    let asked = Arc::new(AtomicUsize::new(0));
    let hook = {
        let (c, asked, src) = (c.clone(), asked.clone(), p.src.clone());
        play(move |_, f, _| match f.starts_with(&src) {
            true => {
                if roots.contains(&f.to_path_buf()) {
                    asked.fetch_add(1, Ordering::SeqCst);
                    c.stop();
                }
                LONG
            }
            false => Play::Go,
        })
    };
    assert_eq!(j.run(&c, &mut |_| {}), Stop::Paused);
    drop(hook);
    assert_eq!(
        (asked.load(Ordering::SeqCst), counts(&j)),
        (1, (0, 0, 3, 0))
    );
}

/// The new folder does not answer any more, and the user pauses while it is asked whether it is there. That is a pause:
/// nobody says that the folder is gone.
#[test]
fn a_pause_while_the_new_folder_is_asked_is_a_pause() {
    for pause in [false, true] {
        let (p, _apart, j) = batch("pause-new", Plan::default());
        let c = Arc::new(Control::default());
        let hook = {
            let (c, out, bad) = (c.clone(), p.out(), AtomicUsize::new(0));
            play(move |what, f, _| {
                if what == "meta" && name(f) == "a.MOV" {
                    bad.store(1, Ordering::SeqCst);
                }
                if bad.load(Ordering::SeqCst) == 0 || !f.starts_with(&out) {
                    return Play::Go;
                }
                if pause && f == out {
                    c.stop();
                }
                LONG
            })
        };
        let want = if pause { Stop::Paused } else { Stop::DestGone };
        assert_eq!(j.run(&c, &mut |_| {}), want);
        drop(hook);
        assert_eq!(counts(&j), (0, 0, 3, 0));
    }
}

/// The same if they are asked before anything else, or because a file is not there.
#[test]
fn a_pause_counts_before_the_next_folder_is_asked() {
    for missing in [false, true] {
        let p = Place::new("pause-next");
        let _apart = Apart::new(&p);
        let roots = ["one", "two", "three"].map(|r| p.src.join(r));
        for (r, k) in ["one", "two", "three"].into_iter().zip(0..) {
            p.put(&format!("{r}/a.heic"), &samsung(k));
        }
        let mut disks = roots.to_vec();
        disks.push(p.out());
        apart(disks);
        let f = look(&roots);
        let source = f.source();
        let j = Job::begin_with(&p.state(), f, &source, &p.out(), Plan::default()).unwrap();
        let c = Arc::new(Control::default());
        if missing {
            for r in &roots {
                fs::remove_file(r.join("a.heic")).unwrap();
            }
        } else {
            let src = p.src.clone();
            let hook = play(move |_, f, _| match f.starts_with(&src) {
                true => LONG,
                false => Play::Go,
            });
            assert_eq!(j.run(&c, &mut |_| {}), Stop::SourceGone);
            drop(hook);
        }
        let asked = Arc::new(Mutex::new(Vec::new()));
        let hook = {
            let (c, asked) = (c.clone(), asked.clone());
            play(move |_, f, _| match roots.contains(&f.to_path_buf()) {
                true => {
                    asked.lock().unwrap().push(name(f));
                    c.stop();
                    LONG
                }
                false => Play::Go,
            })
        };
        assert_eq!(j.run(&c, &mut |_| {}), Stop::Paused, "{missing}");
        drop(hook);
        assert_eq!(asked.lock().unwrap().len(), 1, "{missing}: {asked:?}");
        assert_eq!(counts(&j), (0, 0, 3, 0), "{missing}");
    }
}

/// Whether a folder has results of this program in it cannot be read. So nothing in it is taken for an original, no
/// matter how long that took, and it is shown.
#[test]
fn a_folder_whose_mark_is_bad_is_not_searched() {
    for long in [false, true] {
        let p = Place::new("bad-mark");
        let _apart = one_disk(&p);
        p.put("a.heic", &samsung(1));
        p.put("old/b.heic", &samsung(2));
        p.put("old/.stillmoves-folder", b"");
        p.put("then/c.heic", &samsung(3));
        let hook = play(move |_, f, _| match name(f) == ".stillmoves-folder" {
            true if f.parent().is_some_and(|d| name(d) == "old") => {
                Play::Fails { done: false, long }
            }
            _ => Play::Go,
        });
        let found = p.look();
        drop(hook);
        assert_eq!(found.tally().total, 2, "{long}");
        assert_eq!(found.problems(&all(), 0, 9).rows.len(), 1, "{long}");
    }
}

/// A whole folder goes bad after everything was found, or after everything was converted. The rest is done all the same,
/// also what comes later on the list.
#[test]
fn a_bad_folder_is_not_a_bad_disk() {
    for converted in [false, true] {
        let mut ends = Vec::new();
        for long in [false, true] {
            let p = Place::new("bad-folder");
            let _apart = one_disk(&p);
            for (k, f) in ["a", "b/x", "b/y", "c/x", "d"].into_iter().zip(0..) {
                p.put(&format!("{k}.heic"), &samsung(f));
            }
            let j = p.job(trash());
            if converted {
                assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
            }
            let bad = p.src.join("b");
            let hook = play(move |_, f, _| match f.starts_with(&bad) {
                true => Play::Fails { done: false, long },
                false => Play::Go,
            });
            let bin = Bin::new(&p);
            let end = work(&j, &Shelf::default(), &bin);
            drop(hook);
            assert_eq!(p.originals().len(), 2, "{converted}, {long}: {end:?}");
            ends.push((end, counts(&j), why(&j)));
        }
        assert_eq!(ends[0], ends[1], "{converted}");
    }
}

/// One file in the new folder from an earlier batch takes long and cannot be read. The photo gets another name, as if
/// it had failed at once, and that file is left alone. That is found out once; and a folder that is away is still away.
#[test]
fn an_old_file_that_fails_slowly_holds_up_nobody() {
    for same in [false, true] {
        for (ending, step) in [
            ("HEIC", "read"),
            ("MOV", "read"),
            ("MOV", "open"),
            ("HEIC", "stat"),
        ] {
            for there in [true, false] {
                let say = format!("{same}, {ending}, {step}, {there}");
                let p = Place::new("bad-old");
                let _apart = if same { one_disk(&p) } else { Apart::new(&p) };
                dozen(&p);
                let j = p.job(Plan::default());
                assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
                drop(j);
                fs::remove_dir_all(p.state()).unwrap();
                let bad = p.out().join(format!("03.{ending}"));
                let old = fs::read(&bad).unwrap();
                let j = p.job(Plan::default());
                let waits = Arc::new(AtomicUsize::new(0));
                let hook = {
                    let (n, out, bad) = (waits.clone(), p.out(), bad.clone());
                    play(move |what, f, _| {
                        let away = !there && n.load(Ordering::SeqCst) > 0 && f.starts_with(&out);
                        if what == step && *f == bad || away {
                            n.fetch_add(1, Ordering::SeqCst);
                            return LONG;
                        }
                        Play::Go
                    })
                };
                let end = j.run(&Control::default(), &mut |_| {});
                drop(hook);
                let waits = waits.load(Ordering::SeqCst);
                if there {
                    assert_eq!((end, counts(&j)), (Stop::Finished, (12, 0, 0, 0)), "{say}");
                    assert_eq!(waits, 1, "{say}");
                    assert_eq!(p.files(&p.out()).len(), 26, "{say}");
                } else if !same {
                    assert_eq!(end, Stop::DestGone, "{say}");
                    assert!(waits <= most() + 1, "{say}: {waits}");
                    assert_eq!(counts(&j).1, 0, "{say}");
                }
                assert_eq!(fs::read(&bad).unwrap(), old, "{say}");
            }
        }
    }
}

/// Photos has them, so the new files are cleared away, and the disk is pulled out in the middle of that. The movie
/// that is left is not forgotten.
#[test]
fn what_is_left_when_clearing_is_cut_off_goes_later() {
    let (p, _apart, j) = batch("clear-cut", library());
    let (photo, away) = (p.out().join("b.HEIC"), p.top.join("away"));
    let made = Arc::new(AtomicUsize::new(0));
    let hook = {
        let (out, photo, away, made) = (p.out(), photo, away.clone(), made.clone());
        play(move |what, f, _| {
            if what == "remove" && *f == photo {
                made.store(1, Ordering::SeqCst);
            }
            if made.load(Ordering::SeqCst) == 1 && f == out.join("b.MOV") {
                made.store(2, Ordering::SeqCst);
                fs::rename(&out, &away).unwrap();
            }
            Play::Go
        })
    };
    let (shelf, bin) = (Shelf::default(), Bin::new(&p));
    work(&j, &shelf, &bin);
    drop(hook);
    assert_eq!(made.load(Ordering::SeqCst), 2);
    assert!(away.join("b.MOV").exists() && !away.join("b.HEIC").exists());
    fs::rename(&away, p.out()).unwrap();
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert!(p.files(&p.out()).is_empty(), "{:?}", p.files(&p.out()));
    assert_eq!(shelf.names(), ["a.HEIC", "b.HEIC", "c.HEIC"]);
}

/// The folder of the originals is there, but every time the new folder on the same disk is to be cleaned before it
/// goes on, the system gives up. That ends, too.
#[test]
fn it_does_not_go_round_for_ever() {
    let (p, _apart, j) = batch("rounds", Plan::default());
    apart(vec![p.top.clone()]);
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    drop(j);
    // all three were begun and are not finished
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    let open = |l: &&str| !l.contains("\"t\":\"done\"") && !l.contains("\"t\":\"ran\"");
    let text: Vec<&str> = text.lines().filter(open).collect();
    fs::write(&log, text.join("\n") + "\n").unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    let bad = Arc::new(AtomicUsize::new(0));
    let hook = {
        let (n, out) = (bad.clone(), p.out());
        play(move |what, f, _| {
            let n = |more| n.fetch_add(more, Ordering::SeqCst);
            match what {
                "read" if name(f) == "a.heic" => {
                    n(1);
                    LONG
                }
                "list" if f == out.join("") && n(0) > 0 => {
                    n(1);
                    LONG
                }
                _ => Play::Go,
            }
        })
    };
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::DestGone);
    drop(hook);
    assert_eq!(counts(&j), (0, 1, 2, 0));
    assert_eq!(bad.load(Ordering::SeqCst), 3);
    drop(j);
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert_eq!(counts(&j), (2, 1, 0, 0));
}
