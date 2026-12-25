//! A disk that does not answer: whoever waits for it says so, and for what.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;
use stillmoves_batch::*;
use util::play::*;
use util::*;

/// One test at a time: what is waited for is known for the whole program.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The disk of this folder. Every question about it waits until it is let go.
struct Dead {
    open: Arc<(Mutex<bool>, Condvar)>,
    asked: Receiver<PathBuf>,
}
impl Dead {
    fn new(folder: &Path) -> Self {
        // what the test before has waited for
        later(Duration::from_secs(2));
        let open = Arc::new((Mutex::new(false), Condvar::new()));
        let (tell, asked) = channel();
        let (o, folder, tell) = (open.clone(), folder.to_path_buf(), Mutex::new(tell));
        let hook = move |p: &Path| {
            if !p.starts_with(&folder) || *o.0.lock().unwrap() {
                return;
            }
            let _ = tell.lock().unwrap().send(p.to_path_buf());
            let g = o.0.lock().unwrap();
            let max = Duration::from_secs(20);
            drop(o.1.wait_timeout_while(g, max, |open| !*open).unwrap());
        };
        *ASKED.lock().unwrap() = Some(Arc::new(hook));
        Self { open, asked }
    }
    /// Somebody waits for it, and is told of after a few seconds, but not before.
    fn silent(&self) -> Wait {
        self.asked.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(waits(), None, "too early");
        later(Duration::from_secs(30));
        waits().expect("nobody says what is waited for")
    }
    fn answer(&self) {
        *self.open.0.lock().unwrap() = true;
        self.open.1.notify_all();
    }
}
/// If a test fails, whoever still waits must not hold it up.
struct Free<'a>(&'a Dead);
impl Drop for Free<'_> {
    fn drop(&mut self) {
        self.0.answer();
    }
}
impl Drop for Dead {
    fn drop(&mut self) {
        self.answer();
        *ASKED.lock().unwrap() = None;
    }
}

/// Runs this while the disk of `folder` does not answer. What it waits for is said, and not any more afterwards.
fn waited<T: Send>(folder: &Path, f: impl FnOnce() -> T + Send) -> T {
    let dead = Dead::new(folder);
    std::thread::scope(|s| {
        let _free = Free(&dead);
        let work = s.spawn(f);
        let w = dead.silent();
        let there = |p: &PathBuf| p.starts_with(folder);
        assert!(w.folders.iter().any(there), "{w:?} is not {folder:?}");
        assert!((30..40).contains(&w.secs), "{w:?}");
        assert!(!work.is_finished());
        dead.answer();
        let r = work.join().unwrap();
        assert_eq!(waits(), None, "it is over");
        r
    })
}

#[test]
fn every_step_says_what_it_waits_for() {
    let _alone = alone();
    let p = Place::new("silent");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    live(&p, "c", 3);
    let looked = waited(&p.src, || p.look());
    assert_eq!(looked.tally().total, 3);

    let j = p.job(trash());
    let bin = Bin::new(&p);
    // where the new files go, and then the originals
    let c = Control::default();
    c.stop();
    waited(&p.out(), || j.run(&c, &mut |_| {}));
    waited(&p.src, || {
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    });
    // before originals move, the new files are read again
    waited(&p.out(), || {
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    });
    assert_eq!((j.tally().moved, p.originals().len()), (3, 0));
    drop(j);
    // opening asks no disk, so there is nothing to wait for; what Photos has is looked up after that
    let j = Job::open(&p.state()).unwrap().unwrap();
    waited(&p.out(), || j.look_around());
}

/// Files are only moved once their disk has answered, and nothing is given up or forgotten because it was silent.
#[test]
fn moving_waits_for_the_originals() {
    let _alone = alone();
    let p = Place::new("silent-move");
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let bin = Bin::new(&p);
    waited(&p.src, || {
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    });
    assert_eq!(bin.names(), ["a.heic"]);
}

/// A trash that looks whether anybody would be told if it did not come back.
struct Slow<'a>(&'a Bin, Mutex<Vec<Option<Wait>>>);
impl Slow<'_> {
    fn look(&self) {
        later(Duration::from_secs(3600));
        self.1.lock().unwrap().push(waits());
    }
}
impl Trash for Slow<'_> {
    fn begin(&self) {
        self.0.begin();
    }
    fn room(&self, files: &[&Path]) -> Room {
        self.look();
        self.0.room(files)
    }
    fn put(&self, file: &Path) -> Result<Option<PathBuf>, String> {
        self.look();
        self.0.put(file)
    }
}
#[test]
fn the_trash_may_be_silent_too() {
    let _alone = alone();
    let p = Place::new("silent-trash");
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let bin = Bin::new(&p);
    let slow = Slow(&bin, Mutex::default());
    let (c, photos) = (Control::default(), Shelf::default());
    let end = j.work(&c, &photos, &slow, &mut |_, _| {});
    assert_eq!((end, bin.names()), (Stop::Finished, vec!["a.heic".into()]));
    let said = slow.1.into_inner().unwrap();
    assert!(said.len() > 1, "{said:?}");
    for w in said {
        assert_eq!(
            w.expect("nobody says it").folders,
            std::slice::from_ref(&p.src)
        );
    }
}

/// Each question to a disk that is away takes until the system gives up. The next one belongs to the same wait.
#[test]
fn one_question_after_the_other_is_one_wait() {
    let _alone = alone();
    let p = Place::new("silent-row");
    let dead = Dead::new(&p.src);
    let ask = |n: &str| dest::is_marked(&p.src.join(n));
    std::thread::scope(|s| {
        let _free = Free(&dead);
        s.spawn(|| ask("a"));
        assert!((30..32).contains(&dead.silent().secs));
        dead.answer();
    });
    assert_eq!(waits(), None);
    *dead.open.0.lock().unwrap() = false;
    std::thread::scope(|s| {
        let _free = Free(&dead);
        s.spawn(|| ask("b"));
        dead.asked.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(waits(), None, "it may be there again");
        later(Duration::from_secs(2));
        assert!((32..35).contains(&waits().unwrap().secs), "{:?}", waits());
        dead.answer();
    });
    // it has answered in time now
    ask("c");
    assert_eq!(waits(), None);
}

/// Nobody is told of what does not hold up anything, or was given up when the window was closed.
#[test]
fn what_holds_up_nobody_is_not_told() {
    let _alone = alone();
    let p = Place::new("silent-quiet");
    let dead = Dead::new(&p.src);
    let wait = || {
        dead.asked.recv_timeout(Duration::from_secs(20)).unwrap();
        later(Duration::from_secs(30));
    };
    std::thread::scope(|s| {
        let _free = Free(&dead);
        s.spawn(|| {
            let _quiet = quietly();
            dest::is_marked(&p.src)
        });
        wait();
        assert_eq!(waits(), None);
        s.spawn(|| {
            let _reads = reading();
            dest::is_marked(&p.src)
        });
        wait();
        assert!(waits().is_some());
        assert!(put_down(Duration::ZERO));
        pick_up();
        assert_eq!(waits(), None);
        // but whoever cannot begin again before that is over can be told
        assert_eq!(still_waits().unwrap().folders, std::slice::from_ref(&p.src));
        dead.answer();
    });
}

/// The notes say that these are still to be converted, and that work on them had begun.
fn undone(p: &Place, stems: &[&str]) -> Job {
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    let ids: Vec<String> = (0..j.tally().total as u32)
        .filter(|i| {
            let path = j.path_of(*i).unwrap();
            stems.contains(&path.file_stem().unwrap().to_str().unwrap())
        })
        .map(|i| format!("\"i\":{i},"))
        .collect();
    assert_eq!(ids.len(), stems.len());
    drop(j);
    let ended = |l: &&str| {
        let done = l.contains("\"t\":\"done\"") && ids.iter().any(|i| l.contains(i));
        !done && !l.contains("\"t\":\"ran\"")
    };
    let text: Vec<&str> = text.lines().filter(ended).collect();
    fs::write(&log, text.join("\n") + "\n").unwrap();
    Job::open(&p.state()).unwrap().unwrap()
}

/// The user went elsewhere because a disk does not answer. All that is there now goes to Photos before anybody asks
/// that disk again; then the rest goes, and nothing goes twice.
#[test]
fn photos_does_not_wait_for_the_place_of_before() {
    let _alone = alone();
    let p = Place::new("silent-before");
    apart(vec![p.out()]);
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    p.put("c.heic", &samsung(3));
    let j = p.job(Plan {
        trash: true,
        ..library()
    });
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    drop(j);
    let j = undone(&p, &["b"]);
    let to = p.top.join("elsewhere");
    j.set_dest(&to).unwrap();
    let dead = Dead::new(&p.out());
    let (tell, got) = channel();
    let tell = Mutex::new(tell);
    let shelf = Shelf {
        during: Some(Box::new(move |f| {
            tell.lock().unwrap().send(f.to_path_buf()).unwrap();
        })),
        ..Shelf::default()
    };
    let bin = Bin::new(&p);
    std::thread::scope(|s| {
        let _free = Free(&dead);
        // converting alone does not ask it at all
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
        assert!(dead.asked.try_recv().is_err(), "it was asked");
        let all = s.spawn(|| work(&j, &shelf, &bin));
        let first = got.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(first.starts_with(&to), "{first:?}");
        let w = dead.silent();
        assert!(w.folders.iter().any(|f| f.starts_with(p.out())), "{w:?}");
        assert_eq!((shelf.names().len(), bin.names().len()), (1, 0));
        dead.answer();
        assert_eq!(all.join().unwrap(), Stop::Finished);
    });
    apart(vec![]);
    assert_eq!(shelf.names(), ["a.HEIC", "b.HEIC", "c.HEIC"]);
    assert!(p.originals().is_empty());
}

/// It is the same with originals: first go those whose new files are where the user went.
#[test]
fn moving_does_not_wait_for_the_place_of_before() {
    let _alone = alone();
    let p = Place::new("silent-moves");
    for (n, k) in [("a", 1), ("b", 2), ("c", 3)] {
        p.put(&format!("{n}.heic"), &samsung(k));
    }
    let j = p.job(trash());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    drop(j);
    let j = undone(&p, &["b"]);
    j.set_dest(&p.top.join("elsewhere")).unwrap();
    let dead = Dead::new(&p.out());
    let bin = Bin::new(&p);
    std::thread::scope(|s| {
        let _free = Free(&dead);
        let all = s.spawn(|| work(&j, &Shelf::default(), &bin));
        dead.silent();
        assert_eq!(bin.names(), ["b.heic"]);
        dead.answer();
        assert_eq!(all.join().unwrap(), Stop::Finished);
    });
    assert!(p.originals().is_empty());
}

/// The disk of the first place was away when the batch was opened, and the program's own book is lost. Once it is
/// back, that place says what Photos has already.
#[test]
fn a_place_that_comes_back_says_what_photos_has() {
    let _alone = alone();
    let p = Place::new("silent-book");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let j = p.job(library());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let a = j.to_import().into_iter().next().unwrap();
    j.importing(&a).unwrap();
    j.import_ended(&a, true).unwrap();
    drop(j);
    fs::remove_file(p.state().join("imported.txt")).unwrap();
    let away = p.top.join("away");
    fs::rename(p.out(), &away).unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    j.set_dest(&p.top.join("elsewhere")).unwrap();
    fs::rename(&away, p.out()).unwrap();
    let shelf = Shelf::default();
    assert_eq!(work(&j, &shelf, &Bin::new(&p)), Stop::Finished);
    assert_eq!(shelf.names(), ["b.HEIC"]);
    assert_eq!(j.tally().imported, 2);
}

/// Work that stopped halfway, whose place is cleaned while the rest goes elsewhere.
fn left(p: &Place) -> (Job, PathBuf) {
    p.put("a.heic", &samsung(1));
    let j = p.job(Plan::default());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    drop(j);
    fs::remove_file(p.out().join("a.HEIC")).unwrap();
    let part = p.out().join(".stillmoves-1-1.part");
    fs::write(&part, b"half").unwrap();
    let j = undone(p, &["a"]);
    j.set_dest(&p.top.join("elsewhere")).unwrap();
    (j, part)
}

/// The window was closed while the old place was cleaned: that thread touches nothing any more. A new one does,
/// but not before the old one has come back, or both would hang.
#[test]
fn cleaning_ends_with_the_window_and_is_tried_again() {
    let _alone = alone();
    let p = Place::new("silent-sweep");
    let (j, part) = left(&p);
    let dead = Dead::new(&p.out());
    std::thread::scope(|s| {
        let _free = Free(&dead);
        let old = s.spawn(|| j.sweep());
        dead.asked.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(put_down(Duration::ZERO));
        pick_up();
        assert_eq!(j.half_files(), [p.out()]);
        assert!(!j.sweep(), "nothing new");
        assert!(dead.asked.try_recv().is_err(), "a second one waits");
        dead.answer();
        old.join().unwrap();
    });
    assert!(part.exists() && p.out().join("a.MOV").exists());
    assert_eq!(j.half_files(), [p.out()]);
    // now it answers
    assert!(j.sweep() && j.half_files().is_empty());
    assert!(!part.exists() && p.out().join("a.MOV").exists());
}

/// The page is drawn while the place of before is cleaned for the first time, and says that something may be left. When
/// that is over, the window is told. As long as nothing changes, it is not told again.
#[test]
fn what_the_page_said_while_cleaning_is_taken_back() {
    let _alone = alone();
    let p = Place::new("silent-first");
    let (j, part) = left(&p);
    let dead = Dead::new(&p.out());
    std::thread::scope(|s| {
        let _free = Free(&dead);
        assert!(j.half_files().is_empty());
        let first = s.spawn(|| j.sweep());
        dead.asked.recv_timeout(Duration::from_secs(20)).unwrap();
        assert_eq!(j.half_files(), [p.out()], "what the page says now");
        assert!(!first.is_finished());
        dead.answer();
        assert!(first.join().unwrap(), "nobody tells the window");
    });
    assert!(j.half_files().is_empty() && !part.exists());
    for _ in 0..3 {
        assert!(!j.sweep(), "nothing is new");
    }
    // the same if it is not there: said once
    let p = Place::new("silent-first-away");
    let (j, _) = left(&p);
    let away = p.top.join("away");
    fs::create_dir(&away).unwrap();
    fs::rename(p.out(), away.join("out")).unwrap();
    fs::write(p.out(), "in the way").unwrap();
    assert!(j.sweep() && j.half_files() == [p.out()]);
    for _ in 0..3 {
        assert!(!j.sweep(), "nothing is new");
    }
}

/// What that thread finds out later does not count either, not even that the place is gone.
#[test]
fn a_late_look_at_the_old_place_does_not_count() {
    let _alone = alone();
    let p = Place::new("silent-late-sweep");
    let (j, _) = left(&p);
    let dead = Dead::new(&p.out());
    std::thread::scope(|s| {
        let _free = Free(&dead);
        let old = s.spawn(|| j.sweep());
        dead.asked.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(put_down(Duration::ZERO));
        pick_up();
        fs::remove_dir_all(p.out()).unwrap();
        dead.answer();
        old.join().unwrap();
    });
    assert_eq!(j.half_files(), [p.out()]);
    assert!(j.sweep() && j.half_files().is_empty());
}

/// A temporary file of somebody who is at work there looks like one that was left.
#[test]
fn nothing_is_cleaned_where_somebody_works() {
    let _alone = alone();
    let p = Place::new("silent-turf");
    let (j, part) = left(&p);
    let f = p.look();
    let source = f.source();
    let state = p.top.join("state 2");
    let other = Job::begin_with(&state, f, &source, &p.out(), Plan::default()).unwrap();
    let dead = Dead::new(&p.src);
    std::thread::scope(|s| {
        let _free = Free(&dead);
        let work = s.spawn(|| other.run(&Control::default(), &mut |_| {}));
        dead.asked.recv_timeout(Duration::from_secs(20)).unwrap();
        j.sweep();
        assert!(part.exists(), "cleaned while it is needed");
        assert_eq!(j.half_files(), [p.out()]);
        dead.answer();
        assert_eq!(work.join().unwrap(), Stop::Finished);
    });
    j.sweep();
    assert!(!part.exists() && j.half_files().is_empty());
}

/// Whoever still reads after the window was closed may come to the next question. That holds up a new beginning, too.
#[test]
fn who_goes_on_reading_is_still_waited_for() {
    let _alone = alone();
    let p = Place::new("silent-later");
    let dead = Dead::new(&p.src);
    let ((tell, begun), (go, closed)) = (channel(), channel::<()>());
    std::thread::scope(|s| {
        let _free = Free(&dead);
        s.spawn(|| {
            let _reads = reading();
            tell.send(()).unwrap();
            let closed = closed;
            closed.recv().unwrap();
            dest::is_marked(&p.src)
        });
        begun.recv().unwrap();
        assert!(put_down(Duration::ZERO));
        pick_up();
        go.send(()).unwrap();
        dead.asked.recv_timeout(Duration::from_secs(20)).unwrap();
        later(Duration::from_secs(30));
        assert_eq!((waits(), still_waits().is_some()), (None, true));
        dead.answer();
    });
}
