//! A program that is really killed while originals move: another process, ended by the system. Then the user puts
//! back what went, and a new window goes on. The trash is stood in for, as everywhere.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use stillmoves_batch::*;
use util::play::*;
use util::*;

const PLACE: &str = "STILLMOVES_KILL_PLACE";
const MOMENT: &str = "STILLMOVES_KILL_MOMENT";

/// The other process: goes on with the batch, and stands still at that moment until it is killed.
#[test]
#[ignore = "run by the tests below"]
fn the_other_process() {
    let top = PathBuf::from(std::env::var_os(PLACE).expect("only for the tests below"));
    let moment = std::env::var(MOMENT).unwrap();
    let (when, file) = moment.split_once(' ').unwrap();
    let file = file.to_string();
    let p = Place {
        src: top.join("in"),
        top,
    };
    let mut bin = Bin::new(&p);
    let ready = p.top.join("ready");
    let stand: Hook = Box::new(move |f| {
        if name(f) == file {
            fs::write(&ready, "").unwrap();
            loop {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
    });
    match when {
        "before" => bin.before = Some(stand),
        _ => bin.after = Some(stand),
    }
    let j = Job::open(&p.state()).unwrap().unwrap();
    work(&j, &Shelf::default(), &bin);
    panic!("nobody killed it");
}

fn kill(p: &Place, moment: &str) {
    let ready = p.top.join("ready");
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "the_other_process", "--ignored"])
        .env(PLACE, &p.top)
        .env(MOMENT, moment)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let began = Instant::now();
    while !ready.exists() {
        assert!(child.try_wait().unwrap().is_none(), "{moment}: ended");
        assert!(began.elapsed() < Duration::from_secs(60), "{moment}");
        std::thread::sleep(Duration::from_millis(5));
    }
    child.kill().unwrap();
    assert!(!child.wait().unwrap().success());
    fs::remove_file(ready).unwrap();
}

/// The user puts these back.
fn put_back(p: &Place, files: &[&str]) {
    for f in files {
        let mut all = fs::read_dir(p.top.join("trash")).unwrap();
        let it = all.find_map(|x| Some(x.unwrap().path()).filter(|x| name(x).ends_with(f)));
        fs::rename(it.unwrap(), p.src.join(f)).unwrap();
    }
}

fn open(p: &Place) -> Job {
    let j = Job::open(&p.state()).unwrap().unwrap();
    // what every new window does
    j.check();
    j.recheck();
    j
}

struct Case {
    /// When it is killed, and what is put back then.
    moment: &'static str,
    back: &'static [&'static str],
    /// Why it stays then, what is named as still there, and what as in the trash.
    why: &'static str,
    here: &'static [&'static str],
    went: &'static [&'static str],
}
const fn case(
    moment: &'static str,
    back: &'static [&'static str],
    why: &'static str,
    here: &'static [&'static str],
    went: &'static [&'static str],
) -> Case {
    Case {
        moment,
        back,
        why,
        here,
        went,
    }
}
/// One file, or photo and movie; the movie goes first.
const CASES: [Case; 9] = [
    case("before a.heic", &[], "unclear", &[], &[]),
    case("after a.heic", &["a.heic"], "unclear", &[], &[]),
    case("before b.MOV", &[], "unclear", &[], &[]),
    case("after b.MOV", &["b.MOV"], "unclear", &[], &[]),
    // the movie is noted to be in the trash, and the photo was to go
    case("before b.HEIC", &[], "split", &["b.HEIC"], &["b.MOV"]),
    case("before b.HEIC", &["b.MOV"], "unclear", &[], &[]),
    case(
        "after b.HEIC",
        &["b.HEIC"],
        "split",
        &["b.HEIC"],
        &["b.MOV"],
    ),
    case("after b.HEIC", &["b.HEIC", "b.MOV"], "unclear", &[], &[]),
    // the photo went, and nobody knows where: that is not the same as staying
    case("after b.HEIC", &["b.MOV"], "vanished", &["b.HEIC"], &[]),
];

/// The user goes on, or stops here and then goes on with the rest after all; at once, or after opening the window more
/// than once; and the program may be killed again. What was cut off never moves, and what is said of it stays the same.
#[test]
fn what_was_put_back_after_a_kill_stays() {
    for (k, c) in CASES.iter().enumerate() {
        for how in ["goes on", "stops here", "killed again"] {
            let what = format!("{}, {:?} back, {how}", c.moment, c.back);
            let p = Place::new(&format!("killed-{k}-{}", how.replace(' ', "-")));
            let single = c.moment.ends_with("a.heic");
            let first = if single { "a.heic" } else { "b.HEIC" };
            match single {
                true => drop(p.put("a.heic", &samsung(1))),
                false => live(&p, "b", 2),
            }
            p.put("c.heic", &samsung(3));
            p.put("d.heic", &samsung(4));
            drop(p.job(trash()));
            kill(&p, c.moment);
            put_back(&p, c.back);
            let mine = |p: &Place| {
                let mut all = p.originals();
                all.retain(|f| f.starts_with(['a', 'b']));
                all
            };
            let there = mine(&p);

            let lost = c.why == "vanished";
            // before anything is clicked: it is open, and looking again and again does not change that
            for _ in 0..3 {
                let j = open(&p);
                let t = j.tally();
                let rows = j.stays(&all(), 0, 9).rows;
                let said = rows.iter().any(|r| r.name == first && r.cut);
                assert_eq!(said, !lost, "{what}");
                assert_eq!((t.cut, t.vanished), (u64::from(!lost), u64::from(lost)));
                assert_eq!((t.moved, t.to_move), (0, 2 + u64::from(!lost)), "{what}");
            }
            let says = |j: &Job| {
                let rows = j.stays(&all(), 0, 9).rows;
                let r = rows.iter().find(|r| r.name == first).expect(&what);
                assert!(r.why == c.why && !r.cut, "{what}: {r:?}");
                let ends = |all: &[String], want: &[&str]| {
                    all.len() == want.len() && all.iter().zip(want).all(|(a, w)| a.ends_with(w))
                };
                let named: Vec<String> = r.detail.lines().map(String::from).collect();
                assert!(
                    ends(&named, c.here) && ends(&r.went, c.went),
                    "{what}: {r:?}"
                );
                assert_eq!(mine(&p), there, "{what}");
            };

            let mut others = vec!["c.heic", "d.heic"];
            let j = open(&p);
            let bin = Bin::new(&p);
            match how {
                "stops here" => {
                    assert!(j.let_go(&bin).is_some());
                    j.hold(true).unwrap();
                    assert!(j.closed() && bin.names().is_empty(), "{what}");
                    says(&j);
                    drop(j);
                    let j = open(&p);
                    says(&j);
                    // only this undoes it
                    j.take().unwrap();
                }
                "killed again" if !lost => {
                    drop(j);
                    kill(&p, "after c.heic");
                    put_back(&p, &["c.heic"]);
                    others = vec!["d.heic"];
                    says(&open(&p));
                }
                _ => {}
            }
            let j = open(&p);
            let bin = Bin::new(&p);
            if lost {
                assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
                assert!(bin.names().is_empty(), "{what}");
                says(&j);
                continue;
            }
            // the others go on: this one does not hold them up
            assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
            assert_eq!(bin.names(), others, "{what}");
            says(&j);
            assert!(j.closed(), "{what}");
            drop(j);
            // and once more, whatever is clicked
            let j = open(&p);
            says(&j);
            j.take().unwrap();
            let bin = Bin::new(&p);
            assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
            assert!(bin.names().is_empty(), "{what}");
            says(&j);
        }
    }
}
