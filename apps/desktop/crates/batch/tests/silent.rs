//! A disk that does not answer: whoever waits for it says so, and for what.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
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
    waited(&p.out(), || {
        assert!(Job::open(&p.state()).unwrap().is_some())
    });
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
        dead.answer();
    });
}
