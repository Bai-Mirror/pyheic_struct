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
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{ThreadId, current};
use std::time::Duration;
use stillmoves_batch::*;
use util::play::*;
use util::*;

/// One test at a time: the disks are the same for the whole program.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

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
            if s.asked < at && matches!(what, "read" | "seek" | "write") {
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
            if long {
                *s.waits.entry(current().id()).or_default() += 1;
            }
            // only the first one may have reached it
            let done = done && s.asked == at;
            Play::Fails { done, long }
        };
        *PLAYED.lock().unwrap() = Some(Arc::new(play));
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
    /// Nobody waited twice, and only those who were at work already.
    fn once(&self, most: usize, say: &str) {
        let s = self.0.lock().unwrap();
        assert!(s.waits.values().all(|n| *n == 1), "{say}: {:?}", s.waits);
        assert!(s.waits.len() <= most, "{say}: {:?}", s.waits);
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        *PLAYED.lock().unwrap() = None;
    }
}

/// These folders are on disks of their own.
struct Apart;
impl Apart {
    fn new(p: &Place) -> Self {
        *DISKS.lock().unwrap() = vec![p.src.clone(), p.out(), p.top.join("elsewhere")];
        Self
    }
}
impl Drop for Apart {
    fn drop(&mut self) {
        DISKS.lock().unwrap().clear();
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
    let _alone = alone();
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
        let steps: &[&str] = match kind {
            Kind::Good => &[
                "meta", "open", "write", "sync", "read", "rename", "date", "remove", "make",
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
    let _alone = alone();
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
    let _alone = alone();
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
    let _alone = alone();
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
    let _alone = alone();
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

/// What only takes long is not given up, and neither is a refusal or a name that is not there.
#[test]
fn slow_is_not_away() {
    let _alone = alone();
    let (p, _apart, j) = batch("slow", trash());
    *PLAYED.lock().unwrap() = Some(Arc::new(|_, _| Play::Slow));
    let bin = Bin::new(&p);
    let end = work(&j, &Shelf::default(), &bin);
    *PLAYED.lock().unwrap() = None;
    assert_eq!((end, bin.names().len()), (Stop::Finished, 3));
    sound(&p, &bin, &pairs(), &[], "slow");
}

/// Everything else that asks one disk again and again: opening a batch, looking at originals, cleaning, leaving.
#[test]
fn whoever_looks_waits_once() {
    let _alone = alone();
    let (p, _apart, j) = batch("gives-up-looks", trash());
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
    look(&|| drop(new()), &p.out(), "open");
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

/// The program's own work goes on at once when the user tries again, and does not remember what was.
#[test]
fn a_new_try_asks_again() {
    let _alone = alone();
    let (p, _apart, j) = batch("tries-again", Plan::default());
    let run = |j: &Job| j.run(&Control::default(), &mut |_| {});
    let d = Disk::new(&p.out(), 1, false, true, Kind::Good);
    assert_eq!(run(&j), Stop::DestGone);
    drop(d);
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(run(&j), Stop::Finished);
}
