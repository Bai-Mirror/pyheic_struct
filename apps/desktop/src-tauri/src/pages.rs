//! What the window is told, in every way a batch can end, stop or be opened again, against what really became of the
//! files. The batches are real; only the trash and Photos are stood in for. With `STILLMOVES_PAGES=FILE` all of it
//! is written there, and `scripts/check-pages.mjs` looks whether the page says the same.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::large_enum_variant,
    clippy::type_complexity
)]
#[path = "../../crates/batch/tests/util/mod.rs"]
pub mod util;
use crate::app::{Snapshot, Stage, halted, left, news, onward, reopened as opened};
use crate::settings::Settings;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::Arc;
use stillmoves_batch::*;
use util::play::*;
use util::*;

/// How the program was left: with its window open after a run, or killed.
enum End {
    Ran(Job, Stop),
    Killed(PathBuf),
}

struct Run {
    p: Place,
    end: End,
    /// Every file that a trash has taken.
    took: Vec<PathBuf>,
    /// Photos whose files the user took away.
    user: Vec<&'static str>,
    /// The files that were there at first.
    before: Vec<String>,
}
impl Run {
    fn new(p: Place, before: Vec<String>, end: End, bin: Option<Bin>) -> Self {
        let took = bin.map_or(vec![], |b| b.got.lock().unwrap().clone());
        Self {
            p,
            end,
            took,
            user: vec![],
            before,
        }
    }
    /// Has anything gone that the user did not take away?
    fn lost(&self) -> bool {
        let all = photos(&self.before);
        let mut all = all.iter().filter(|(n, _)| !self.user.contains(&&***n));
        all.any(|(_, f)| matches!(at(self, f), At::Lost | At::Apart))
    }
}

fn all_kinds() -> Filter {
    Filter::default()
}
fn folder(trash: bool) -> Plan {
    Plan {
        trash,
        suffix: "-照样".into(),
        ..Plan::default()
    }
}

/// One of each: Samsung, Live Photo, one that loses something, one that is broken, one that stays an ordinary photo.
fn fill(p: &Place) {
    p.put("a.heic", &samsung(1));
    live(p, "b", 2);
    p.put("c.jpg", &lossy(3));
    p.put("d.heic", &samsung(4));
    p.put("plain.jpg", &plain(5));
    let s = samsung(6);
    p.put("broken.heic", &s[..s.len() * 2 / 3]);
}

/// Who may read and write it. These pages are only made on a Mac.
fn allow(_f: &std::path::Path, _mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(_f, fs::Permissions::from_mode(_mode)).unwrap();
    }
}

/// The file that notes what is in Photos is there, but cannot be read.
fn break_book(p: &Place, way: &str) {
    let book = p.out().join(".stillmoves-imported");
    match way {
        "a folder" => fs::create_dir(&book).unwrap(),
        _ => {
            fs::write(&book, "").unwrap();
            let mode = if way == "not read" { 0 } else { 0o200 };
            allow(&book, mode);
        }
    }
}
/// The user does what the page says.
fn repair_book(p: &Place) {
    let book = p.out().join(".stillmoves-imported");
    match fs::metadata(&book) {
        Ok(m) if m.is_dir() => fs::remove_dir(&book).unwrap(),
        Ok(_) => allow(&book, 0o644),
        Err(_) => {}
    }
}
const BOOK_WAYS: [&str; 3] = ["not read", "only written", "a folder"];

/// The same for a batch that went into a folder, when the user clicks “Import to Photos”.
fn added_later() -> Vec<Value> {
    let one = |way: &&str| {
        let p = Place::new("book-later");
        fill(&p);
        let before = p.originals();
        let j = p.job(folder(false));
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
        break_book(&p, way);
        let h = j.hand_over(&Control::default(), &Shelf::default(), &mut |_| {});
        assert_eq!(h.error.as_deref(), Some("book"));
        let r = Run::new(p, before, End::Killed(PathBuf::new()), None);
        let title = format!("the book cannot be read, {way} / added later");
        let stage = Stage::Finished(Arc::new(j));
        let mut now = page(&title, &r, &stage);
        now["state"]["import"] = json!(h);
        now["again"] = tried_again(&r, &stage);
        now
    };
    BOOK_WAYS.iter().map(one).collect()
}

type Make = Box<dyn Fn(&str) -> Run + Sync + Send>;

fn ran(p: Place, plan: Plan, shelf: &Shelf, bin: Bin) -> Run {
    let before = p.originals();
    let j = p.job(plan);
    let stop = work(&j, shelf, &bin);
    Run::new(p, before, End::Ran(j, stop), Some(bin))
}

/// The program dies at the moment when `bin` panics; whoever comes later finds the notes of then.
fn killed(p: Place, plan: Plan, bin: Bin) -> Run {
    let before = p.originals();
    let j = p.job(plan);
    let _ = catch_unwind(AssertUnwindSafe(|| work(&j, &Shelf::default(), &bin)));
    drop(j);
    let end = End::Killed(p.top.join("frozen"));
    Run::new(p, before, end, Some(bin))
}

fn die_after(p: &Place, last: &'static str) -> Bin {
    let mut bin = Bin::new(p);
    let freeze = p.freeze();
    bin.after = Some(Box::new(move |f| {
        if name(f) == last {
            freeze(f);
            panic!("killed");
        }
    }));
    bin
}
fn die_before(p: &Place, next: &'static str) -> Bin {
    let mut bin = Bin::new(p);
    let freeze = p.freeze();
    bin.before = Some(Box::new(move |f| {
        if name(f) == next {
            freeze(f);
            panic!("killed");
        }
    }));
    bin
}

fn runs() -> Vec<(String, Make)> {
    let mut all: Vec<(String, Make)> = Vec::new();
    let mut add = |n: &str, f: Make| all.push((n.into(), f));
    for trash in [false, true] {
        for (place, plan) in [
            ("folder", folder(trash)),
            ("beside", Plan { trash, ..beside() }),
            ("photos", Plan { trash, ..library() }),
        ] {
            let what = if trash { "move" } else { "keep" };
            let q = plan.clone();
            add(
                &format!("done {place} {what}"),
                Box::new(move |n| {
                    let p = Place::new(n);
                    fill(&p);
                    let bin = Bin::new(&p);
                    ran(p, q.clone(), &Shelf::default(), bin)
                }),
            );
            let q = plan.clone();
            add(
                &format!("paused before the first {place} {what}"),
                Box::new(move |n| {
                    let p = Place::new(n);
                    fill(&p);
                    let j = p.job(q.clone());
                    let c = Control::default();
                    c.stop();
                    let stop = j.work(&c, &Shelf::default(), &Bin::new(&p), &mut |_, _| {});
                    let before = p.originals();
                    Run::new(p, before, End::Ran(j, stop), None)
                }),
            );
        }
        let q = Plan { trash, ..library() };
        let r = q.clone();
        add(
            &format!("Photos says no {trash}"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let shelf = Shelf::default();
                shelf
                    .closed
                    .store(true, std::sync::atomic::Ordering::SeqCst);
                let bin = Bin::new(&p);
                ran(p, q.clone(), &shelf, bin)
            }),
        );
        add(
            &format!("Photos refuses one {trash}"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let shelf = Shelf {
                    refuses: "a",
                    ..Shelf::default()
                };
                let bin = Bin::new(&p);
                ran(p, r.clone(), &shelf, bin)
            }),
        );
        add(
            &format!("taken away by the user before converting {trash}"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let (j, before) = (p.job(folder(trash)), p.originals());
                fs::remove_file(p.src.join("a.heic")).unwrap();
                let bin = Bin::new(&p);
                let stop = work(&j, &Shelf::default(), &bin);
                Run {
                    user: vec!["a.heic"],
                    ..Run::new(p, before, End::Ran(j, stop), Some(bin))
                }
            }),
        );
    }
    add(
        "one is lost, then others are tried again and paused",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let (j, before) = (p.job(folder(true)), p.originals());
            let (from, to) = (p.src.join("a.heic"), p.top.join("a.heic"));
            fs::rename(&from, &to).unwrap();
            let mut bin = Bin::new(&p);
            bin.eats = "d.heic";
            assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
            fs::rename(&to, &from).unwrap();
            assert_eq!(j.retry(&all_kinds(), &Control::default()).unwrap(), 1);
            let c = Control::default();
            c.stop();
            let stop = j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
            Run::new(p, before, End::Ran(j, stop), Some(bin))
        }),
    );
    add(
        "beside, and an earlier batch was made in the other language",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let before = p.originals();
            let first = p.job(Plan {
                suffix: "-照样".into(),
                ..beside()
            });
            assert_eq!(
                work(&first, &Shelf::default(), &Bin::new(&p)),
                Stop::Finished
            );
            drop(first);
            let bin = Bin::new(&p);
            let j = p.job(Plan {
                suffix: "-stillmoves".into(),
                ..beside()
            });
            let stop = work(&j, &Shelf::default(), &bin);
            assert!(j.tally().known > 0);
            // what is said of the names is what they are
            let made: Vec<String> = p
                .originals()
                .into_iter()
                .filter(|f| !before.contains(f))
                .collect();
            for e in ["-照样", "-stillmoves"] {
                assert_eq!(
                    j.tally().endings.contains(e),
                    made.iter().any(|f| f.contains(e)),
                    "{e}: {made:?}"
                );
            }
            Run::new(p, before, End::Ran(j, stop), Some(bin))
        }),
    );
    // ---- while originals move ----
    let change: Vec<(&str, fn(&mut Bin))> = vec![
        ("no trash", |b| b.none = true),
        ("bin off", |b| b.off = true),
        ("bin full", |b| b.limit = 0),
        ("path too long", |b| b.long = "b.MOV"),
        ("path of a single file too long", |b| b.long = "a.heic"),
        ("one refused", |b| b.refuses = "a.heic"),
        ("photo refused, movie comes back", |b| b.refuses = "b.HEIC"),
        ("lost, first", |b| b.eats = "a.heic"),
        ("lost, movie", |b| b.eats = "b.MOV"),
        ("lost, photo", |b| b.eats = "b.HEIC"),
        ("lost, last", |b| b.eats = "d.heic"),
        ("lost, and an error", |b| {
            (b.eats, b.tells) = ("a.heic", false)
        }),
    ];
    for (n, set) in change {
        add(
            n,
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let mut bin = Bin::new(&p);
                set(&mut bin);
                ran(p, folder(true), &Shelf::default(), bin)
            }),
        );
    }
    for only in ["a.heic", "b.MOV"] {
        add(
            &format!("the only one is lost {only}"),
            Box::new(move |n| {
                let p = Place::new(n);
                match only {
                    "a.heic" => drop(p.put("a.heic", &samsung(1))),
                    _ => live(&p, "b", 2),
                }
                let mut bin = Bin::new(&p);
                bin.eats = only;
                ran(p, folder(true), &Shelf::default(), bin)
            }),
        );
    }
    add(
        "photo and movie apart",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let bin = tear(&p, "b.HEIC", None);
            ran(p, folder(true), &Shelf::default(), bin)
        }),
    );
    add(
        "photo and movie apart, then paused",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let (j, before) = (p.job(folder(true)), p.originals());
            let c = Arc::new(Control::default());
            let stop = c.clone();
            let bin = tear(&p, "b.HEIC", Some(Box::new(move |_| stop.stop())));
            let stop = j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
            Run::new(p, before, End::Ran(j, stop), Some(bin))
        }),
    );
    add(
        "taken away by the user while moving",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let mut bin = Bin::new(&p);
            let d = p.src.join("d.heic");
            bin.after = Some(Box::new(move |_| drop(fs::remove_file(&d))));
            let mut r = ran(p, folder(true), &Shelf::default(), bin);
            r.user = vec!["d.heic"];
            r
        }),
    );
    add(
        "disk pulled out while moving",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let mut bin = Bin::new(&p);
            let (from, to) = (p.src.clone(), p.top.join("away"));
            bin.before = Some(Box::new(move |f| {
                if name(f) == "b.MOV" {
                    fs::rename(&from, &to).unwrap();
                }
            }));
            (bin.refuses, bin.says) = ("b.MOV", "gone");
            ran(p, folder(true), &Shelf::default(), bin)
        }),
    );
    add(
        "paused while moving",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let (j, before) = (p.job(folder(true)), p.originals());
            let c = Arc::new(Control::default());
            let mut bin = Bin::new(&p);
            let stop = c.clone();
            bin.after = Some(Box::new(move |_| stop.stop()));
            let stop = j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
            Run::new(p, before, End::Ran(j, stop), Some(bin))
        }),
    );
    add(
        "one was taken away before, then paused while moving",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let (j, before) = (p.job(folder(true)), p.originals());
            fs::remove_file(p.src.join("a.heic")).unwrap();
            let c = Arc::new(Control::default());
            let mut bin = Bin::new(&p);
            let stop = c.clone();
            bin.after = Some(Box::new(move |_| stop.stop()));
            let stop = j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
            Run {
                user: vec!["a.heic"],
                ..Run::new(p, before, End::Ran(j, stop), Some(bin))
            }
        }),
    );
    // ---- nothing can be noted ----
    // full once this one has gone; then “Stop Here”, which cannot be noted either, and later there is room again
    for (what, last, only, here) in [
        ("photo gone", "a.heic", true, false),
        ("photo gone, stop here not noted", "a.heic", true, true),
        ("movie gone, stop here not noted", "b.MOV", false, true),
    ] {
        add(
            what,
            Box::new(move |n| {
                let p = Place::new(n);
                match only {
                    true => drop(p.put("a.heic", &samsung(1))),
                    false => fill(&p),
                }
                let (j, before) = (Arc::new(p.job(folder(true))), p.originals());
                let bin = full_after(&j, &p, last);
                let s = match here {
                    true => Stop::Unnoted,
                    false => Stop::Journal,
                };
                if here {
                    let mut off = Bin::new(&p);
                    off.off = true;
                    assert!(matches!(halted(j.clone(), &off), Stage::Stopped(_, x) if x == s));
                }
                j.room_for_notes(usize::MAX);
                let j = Arc::try_unwrap(j).unwrap_or_else(|_| panic!("still used"));
                Run::new(p, before, End::Ran(j, s), Some(bin))
            }),
        );
    }
    for last in ["a.heic", "b.MOV"] {
        add(
            &format!("{last} gone without a note, and another file in its place"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let (j, before) = (Arc::new(p.job(folder(true))), p.originals());
                let bin = full_after(&j, &p, last);
                j.room_for_notes(usize::MAX);
                fs::write(p.src.join(last), OTHER).unwrap();
                let j = Arc::try_unwrap(j).unwrap_or_else(|_| panic!("still used"));
                Run::new(p, before, End::Ran(j, Stop::Journal), Some(bin))
            }),
        );
    }
    for tried in [false, true] {
        add(
            &format!("all done, stop here not noted, tried again: {tried}"),
            Box::new(move |n| {
                let p = Place::new(n);
                let (j, stop) = full_at_the_end(&p, tried);
                let before = p.originals();
                Run::new(p, before, End::Ran(j, stop), None)
            }),
        );
    }
    add(
        "one is lost, stop here not noted",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let (j, before) = (p.job(folder(true)), p.originals());
            let mut bin = Bin::new(&p);
            bin.eats = "a.heic";
            assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
            let (j, stop) = halted_full(j, &p);
            Run::new(p, before, End::Ran(j, stop), Some(bin))
        }),
    );
    for place in [folder(true), library()] {
        add(
            &format!("paused, stop here not noted, {:?}", place.place),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let (j, before) = (Arc::new(p.job(place.clone())), p.originals());
                let c = Control::default();
                c.stop();
                j.work(&c, &Shelf::default(), &Bin::new(&p), &mut |_, _| {});
                j.room_for_notes(0);
                let s = halted(j.clone(), &Bin::new(&p));
                assert!(matches!(s, Stage::Stopped(_, Stop::Unnoted)));
                drop(s);
                j.room_for_notes(usize::MAX);
                let j = Arc::try_unwrap(j).unwrap_or_else(|_| panic!("still used"));
                Run::new(p, before, End::Ran(j, Stop::Unnoted), None)
            }),
        );
    }
    // ---- what goes on is not what it seems ----
    add(
        "only one that loses something is left, paused",
        Box::new(|n| {
            let p = Place::new(n);
            p.put("c.jpg", &lossy(3));
            let (j, before) = (p.job(folder(true)), p.originals());
            let c = Control::default();
            c.stop();
            let stop = j.work(&c, &Shelf::default(), &Bin::new(&p), &mut |_, _| {});
            Run::new(p, before, End::Ran(j, stop), None)
        }),
    );
    add(
        "only Photos is left to do",
        Box::new(|n| {
            let p = Place::new(n);
            p.put("a.heic", &samsung(1));
            let shelf = Shelf::default();
            shelf
                .closed
                .store(true, std::sync::atomic::Ordering::SeqCst);
            let bin = Bin::new(&p);
            let plan = Plan {
                trash: true,
                ..library()
            };
            ran(p, plan, &shelf, bin)
        }),
    );
    add(
        "two were away, and others have not had their turn",
        Box::new(|n| {
            let p = Place::new(n);
            let gone =
                ["a.heic", "d.heic"].map(|f| p.put(f, &samsung(if f < "b" { 1 } else { 4 })));
            for k in 0..3 {
                p.put(&format!("x{k}.heic"), &samsung(10 + k));
            }
            let (j, before) = (p.job(library()), p.originals());
            gone.iter().for_each(|f| fs::remove_file(f).unwrap());
            // room for the short lines about those two, but not for one about a new file
            j.room_for_notes(100);
            let stop = work(&j, &Shelf::default(), &Bin::new(&p));
            j.room_for_notes(usize::MAX);
            let t = j.tally();
            assert_eq!((stop, t.failed, t.pending), (Stop::Journal, 2, 3));
            Run {
                user: vec!["a.heic", "d.heic"],
                ..Run::new(p, before, End::Ran(j, stop), None)
            }
        }),
    );
    for full in [false, true] {
        add(
            if full {
                "stopped here, one tried again, stop here not noted"
            } else {
                "stopped here, one tried again and paused, then another"
            },
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let s = samsung(4);
                p.put("d.heic", &s[..s.len() * 2 / 3]);
                let (mut j, before) = (p.job(folder(true)), p.originals());
                j.run(&Control::default(), &mut |_| {});
                j.hold(true).unwrap();
                let c = Control::default();
                c.stop();
                let mut stop = Stop::Finished;
                for (f, n) in [("d.heic", 4), ("broken.heic", 6)] {
                    p.put(f, &samsung(n));
                    let only = Filter {
                        text: f.into(),
                        ..all_kinds()
                    };
                    assert_eq!(j.retry(&only, &Control::default()).unwrap(), 1);
                    stop = j.work(&c, &Shelf::default(), &Bin::new(&p), &mut |_, _| {});
                }
                assert_eq!((j.tally().pending, j.tally().left), (1, 1));
                if full {
                    (j, stop) = halted_full(j, &p);
                    assert_eq!(stop, Stop::Unnoted);
                }
                Run::new(p, before, End::Ran(j, stop), None)
            }),
        );
    }
    // ---- killed ----
    for at in ["a.heic", "b.MOV", "b.HEIC", "d.heic"] {
        add(
            &format!("killed right after {at}"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let bin = die_after(&p, at);
                killed(p, folder(true), bin)
            }),
        );
        add(
            &format!("killed right before {at}"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let bin = die_before(&p, at);
                killed(p, folder(true), bin)
            }),
        );
    }
    add(
        "the only one, killed right after",
        Box::new(|n| {
            let p = Place::new(n);
            p.put("a.heic", &samsung(1));
            let bin = die_after(&p, "a.heic");
            killed(p, folder(true), bin)
        }),
    );
    add(
        "the only pair, killed between the two",
        Box::new(|n| {
            let p = Place::new(n);
            live(&p, "b", 2);
            let bin = die_before(&p, "b.HEIC");
            killed(p, folder(true), bin)
        }),
    );
    add(
        "killed between photo and movie, then the disk is away",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let bin = die_before(&p, "b.HEIC");
            let r = killed(p, folder(true), bin);
            fs::rename(&r.p.src, r.p.top.join("away")).unwrap();
            r
        }),
    );
    for (next, now) in [
        ("b.HEIC", "b.HEIC"),
        ("b.HEIC", "b.MOV"),
        ("a.heic", "a.heic"),
    ] {
        add(
            &format!("killed before {next}, then {now} is another file"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let bin = die_before(&p, next);
                let r = killed(p, folder(true), bin);
                fs::write(r.p.src.join(now), OTHER).unwrap();
                r
            }),
        );
    }
    // the window has said that it is not accounted for, and then the user puts it back, or something else
    for last in ["a.heic", "b.MOV"] {
        for same in [true, false] {
            let what = if same { "put back" } else { "another there" };
            add(
                &format!("killed right after {last}, seen, then {what}, new window"),
                Box::new(move |n| {
                    let (p, before, bin) = missing(n, last);
                    drop(p.thawed());
                    put_back(&p, last, same);
                    let end = End::Killed(p.top.join("frozen"));
                    Run::new(p, before, end, Some(bin))
                }),
            );
            add(
                &format!("killed right after {last}, seen, then {what}, same window"),
                Box::new(move |n| {
                    let (p, before, bin) = missing(n, last);
                    let j = p.thawed();
                    put_back(&p, last, same);
                    assert!(j.recheck());
                    // later windows look where this one keeps its notes
                    fs::remove_dir_all(p.state()).unwrap();
                    drop(j);
                    fs::rename(p.top.join("frozen"), p.state()).unwrap();
                    let j = Job::open(&p.state()).unwrap().unwrap();
                    let stop = if same { Stop::Paused } else { Stop::Vanished };
                    Run::new(p, before, End::Ran(j, stop), Some(bin))
                }),
            );
        }
    }
    // no window has been opened since, and the user has put back what went
    for (last, back) in [
        ("a.heic", vec!["a.heic"]),
        ("b.MOV", vec!["b.MOV"]),
        ("b.HEIC", vec!["b.HEIC"]),
        ("b.HEIC", vec!["b.HEIC", "b.MOV"]),
    ] {
        for on in ["", ", gone on", ", gone on, killed again"] {
            let files = back.clone();
            add(
                &format!(
                    "killed right after {last}, {} put back{on}",
                    back.join(" and ")
                ),
                Box::new(move |n| {
                    let p = Place::new(n);
                    fill(&p);
                    let bin = die_after(&p, last);
                    let mut r = killed(p, folder(true), bin);
                    for f in &files {
                        put_back(&r.p, f, true);
                    }
                    if on.is_empty() {
                        return r;
                    }
                    let _ = fs::remove_dir_all(r.p.state());
                    fs::rename(r.p.top.join("frozen"), r.p.state()).unwrap();
                    let j = Job::open(&r.p.state()).unwrap().unwrap();
                    let bin = match on.ends_with("again") {
                        true => die_before(&r.p, "d.heic"),
                        false => Bin::new(&r.p),
                    };
                    let stop = catch_unwind(AssertUnwindSafe(|| work(&j, &Shelf::default(), &bin)));
                    r.took.extend(bin.got.lock().unwrap().iter().cloned());
                    r.end = match stop {
                        Err(_) => End::Killed(r.p.top.join("frozen")),
                        Ok(stop) => End::Ran(j, stop),
                    };
                    r
                }),
            );
        }
    }
    #[cfg(unix)]
    for next in ["a.heic", "b.HEIC"] {
        add(
            &format!("killed before {next}, then nobody may look"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let bin = die_before(&p, next);
                let r = killed(p, folder(true), bin);
                r.p.shut(true);
                r
            }),
        );
    }
    #[cfg(unix)]
    for next in ["a.heic", "b.HEIC"] {
        add(
            &format!("killed before {next}, nobody may look, stopped here, tried again"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let bin = die_before(&p, next);
                let r = killed(p, folder(true), bin);
                r.p.shut(true);
                let bin = Bin::new(&r.p);
                let Stage::Resume(j) = opened(&r.p.state()) else {
                    panic!("nothing to go on with")
                };
                assert!(matches!(halted(j.clone(), &bin), Stage::Finished(_)));
                r.p.shut(false);
                r.p.put("broken.heic", &samsung(6));
                assert_eq!(j.retry(&all_kinds(), &Control::default()).unwrap(), 1);
                let stop = work(&j, &Shelf::default(), &bin);
                assert_eq!(stop, Stop::Vanished);
                assert!(j.tally().stay_by.contains_key("unseen"));
                r.p.shut(true);
                let Ok(j) = Arc::try_unwrap(j) else {
                    panic!("still in use")
                };
                Run {
                    end: End::Ran(j, stop),
                    ..r
                }
            }),
        );
    }
    #[cfg(unix)]
    add(
        "nobody may look any more after the movie",
        Box::new(|n| {
            let p = Place::new(n);
            fill(&p);
            let mut bin = Bin::new(&p);
            let src = p.src.clone();
            bin.after = Some(Box::new(move |f| {
                if name(f) == "b.MOV" {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&src, fs::Permissions::from_mode(0o000)).unwrap();
                }
            }));
            let r = ran(p, folder(true), &Shelf::default(), bin);
            assert!(matches!(&r.end, End::Ran(_, Stop::SourceDenied)));
            r
        }),
    );
    for (place, plan) in [
        ("", folder(true)),
        (
            " on the way to Photos",
            Plan {
                trash: true,
                ..library()
            },
        ),
    ] {
        add(
            &format!("the new files are away{place}"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                let (out, away) = (p.out(), p.top.join("results away"));
                let pull = move |f: &std::path::Path| {
                    if name(f).to_lowercase() == "a.heic" {
                        fs::rename(&out, &away).unwrap();
                    }
                };
                let (mut bin, mut shelf) = (Bin::new(&p), Shelf::default());
                match plan.place {
                    Where::Library => shelf.during = Some(Box::new(pull)),
                    _ => bin.after = Some(Box::new(pull)),
                }
                let r = ran(p, plan.clone(), &shelf, bin);
                assert!(matches!(&r.end, End::Ran(_, Stop::DestUnread)));
                r
            }),
        );
    }
    for way in BOOK_WAYS {
        // all for iPhone: no original can be moved before Photos has them, or they are left in the folder
        for (trash, all) in [(false, false), (true, false), (true, true)] {
            add(
                &format!("the book cannot be read, {way}, {trash}, all for iPhone {all}"),
                Box::new(move |n| {
                    let p = Place::new(n);
                    match all {
                        true => ["a.heic", "d.heic"]
                            .iter()
                            .zip([1, 4])
                            .for_each(|(f, k)| drop(p.put(f, &samsung(k)))),
                        false => fill(&p),
                    }
                    let before = p.originals();
                    let j = p.job(Plan { trash, ..library() });
                    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
                    break_book(&p, way);
                    let bin = Bin::new(&p);
                    let stop = work(&j, &Shelf::default(), &bin);
                    assert_eq!(stop, Stop::BookUnread);
                    Run::new(p, before, End::Ran(j, stop), Some(bin))
                }),
            );
        }
    }
    for paused in [false, true] {
        add(
            &format!("a temporary file stays, paused {paused}"),
            Box::new(move |n| {
                let p = Place::new(n);
                fill(&p);
                assert_eq!(
                    p.job(folder(true)).run(&Control::default(), &mut |_| {}),
                    Stop::Finished
                );
                // nothing deletes a folder as if it was a file
                let part = p.out().join(".stillmoves-1-1.part");
                fs::create_dir(&part).unwrap();
                let log = p.state().join("batch.jsonl");
                let line = json!({ "t": "ran", "ms": 0, "left": [part] });
                let text = fs::read_to_string(&log).unwrap() + &line.to_string() + "\n";
                fs::write(&log, text).unwrap();
                let j = Job::open(&p.state()).unwrap().unwrap();
                let (before, mut bin) = (p.originals(), Bin::new(&p));
                let c = Arc::new(Control::default());
                let stops = c.clone();
                bin.after = Some(Box::new(move |f| {
                    if paused && name(f) == "a.heic" {
                        stops.stop();
                    }
                }));
                let stop = j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
                j.sweep();
                assert_eq!(j.part_files(), [p.out()]);
                Run::new(p, before, End::Ran(j, stop), Some(bin))
            }),
        );
    }
    add(
        "the rest went elsewhere, and the old place is away",
        Box::new(|n| {
            let (j, p) = left_elsewhere(n);
            let before = p.originals();
            assert!(j.sweep() && j.half_files() == [p.out()]);
            let bin = Bin::new(&p);
            let stop = work(&j, &Shelf::default(), &bin);
            Run::new(p, before, End::Ran(j, stop), Some(bin))
        }),
    );
    add(
        "the rest went elsewhere, and a movie is left in the old place",
        Box::new(|n| {
            let (j, p) = left_elsewhere(n);
            let before = p.originals();
            fs::remove_file(p.out()).unwrap();
            fs::rename(p.top.join("results"), p.out()).unwrap();
            fs::remove_file(p.out().join("a.HEIC")).unwrap();
            let bin = Bin::new(&p);
            let stop = work(&j, &Shelf::default(), &bin);
            j.sweep();
            assert!(j.half_files().is_empty());
            assert_eq!(j.unsure_files(), [p.out().join("a.MOV")]);
            Run::new(p, before, End::Ran(j, stop), Some(bin))
        }),
    );
    add(
        "killed before the last note",
        Box::new(|n| {
            let p = Place::new(n);
            p.put("a.heic", &samsung(1));
            let bin = Bin::new(&p);
            let r = ran(p, folder(true), &Shelf::default(), bin);
            let log = r.p.state().join("batch.jsonl");
            let text = fs::read_to_string(&log).unwrap();
            fs::write(&log, &text[..text.find("{\"t\":\"moved\"").unwrap()]).unwrap();
            Run {
                end: End::Killed(r.p.state()),
                ..r
            }
        }),
    );
    all
}

/// Killed right after this one had gone, and the next window has found out that it is not accounted for.
fn missing(n: &str, last: &'static str) -> (Place, Vec<String>, Bin) {
    let p = Place::new(n);
    fill(&p);
    let bin = die_after(&p, last);
    let r = killed(p, folder(true), bin);
    let seen = opened(&r.p.top.join("frozen"));
    assert_eq!(seen.job().unwrap().tally().vanished, 1);
    let bin = Bin::new(&r.p);
    *bin.got.lock().unwrap() = r.took;
    (r.p, r.before, bin)
}
/// Out of the trash and back to where it was; or something else comes there.
fn put_back(p: &Place, f: &str, same: bool) {
    if !same {
        return fs::write(p.src.join(f), OTHER).unwrap();
    }
    let mut all = fs::read_dir(p.top.join("trash")).unwrap();
    let it = all.find_map(|x| Some(x.unwrap().path()).filter(|x| name(x).ends_with(f)));
    fs::rename(it.unwrap(), p.src.join(f)).unwrap();
}
pub fn bin(p: &Place) -> Bin {
    Bin::new(p)
}
/// A window that says that an original is not accounted for, and the user has just put that back.
pub fn put_back_since(n: &str, last: &'static str) -> (Stage, Place) {
    let (p, ..) = missing(n, last);
    let stage = opened(&p.top.join("frozen"));
    put_back(&p, last, true);
    (stage, p)
}

/// The same, and no window has been opened since: where its notes are.
pub fn put_back_unopened(n: &str, last: &'static str) -> (PathBuf, Place) {
    let (p, ..) = missing(n, last);
    put_back(&p, last, true);
    (p.top.join("frozen"), p)
}
/// The window shows the batch of last time before any disk of the user is asked, on Windows and on a Mac. What Photos has
/// is asked only after that, and only if the batch is on the way there, which never happens on Windows.
#[test]
fn opening_asks_no_disk() {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    for library in [false, true] {
        for over in [false, true] {
            let say = format!("library {library}, over {over}");
            let p = Place::new("opening");
            p.put("a.heic", &samsung(1));
            p.put("b.heic", &samsung(2));
            let j = p.job(Plan {
                place: if library {
                    Where::Library
                } else {
                    Where::Folder
                },
                ..folder(!over)
            });
            j.run(&Control::default(), &mut |_| {});
            if library {
                let most = if over { 2 } else { 1 };
                for x in j.to_import().iter().take(most) {
                    j.importing(x).unwrap();
                    j.import_ended(x, true).unwrap();
                }
            }
            assert_eq!(j.closed(), over, "{say}");
            drop(j);
            let asked: Arc<Mutex<Vec<String>>> = Arc::default();
            let list = asked.clone();
            let (src, out) = (p.src.clone(), p.out());
            // the server does not answer; a question would take minutes
            hook(move |what, f| {
                if f.starts_with(&src) || f.starts_with(&out) {
                    list.lock().unwrap().push(format!("{what} {}", name(f)));
                    let (done, long) = (false, true);
                    return Play::Fails { done, long };
                }
                Play::Go
            });
            let stage = Mutex::new(Stage::Opening);
            let (told, first) = (AtomicUsize::new(0), Mutex::new(0));
            crate::app::last_time(&p.state(), &stage, &|| {}, &|| {
                if told.fetch_add(1, Ordering::SeqCst) == 0 {
                    *first.lock().unwrap() = asked.lock().unwrap().len();
                }
            });
            unhook();
            assert_eq!(*first.lock().unwrap(), 0, "{say}: before it is shown");
            let shown = matches!(&*stage.lock().unwrap(), Stage::Resume(_));
            assert_eq!(shown, !over, "{say}");
            let asked = asked.lock().unwrap();
            // the folder comes first, and its file is not asked for if that does not answer
            assert!(!asked.iter().any(|a| a.contains("-imported")), "{asked:?}");
            assert_eq!(!asked.is_empty(), library && !over, "{say}: {asked:?}");
        }
    }
}

/// The program's own book is lost. The page finds out from the new folder what Photos has, after it is shown.
#[test]
fn what_photos_has_is_seen_after_opening() {
    let p = Place::new("opening-book");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let j = p.job(Plan {
        place: Where::Library,
        ..folder(true)
    });
    j.run(&Control::default(), &mut |_| {});
    let x = j.to_import().remove(0);
    j.importing(&x).unwrap();
    j.import_ended(&x, true).unwrap();
    drop(j);
    fs::remove_file(p.state().join("imported.txt")).unwrap();
    let stage = std::sync::Mutex::new(Stage::Opening);
    let seen = std::sync::Mutex::new(vec![]);
    crate::app::last_time(&p.state(), &stage, &|| {}, &|| {
        let j = stage.lock().unwrap().job().cloned();
        seen.lock().unwrap().push(j.unwrap().tally().imported);
    });
    assert_eq!(*seen.lock().unwrap(), [0, 1]);
}

/// Once all is converted into a folder, the page offers to add it to Photos. If the program's own book is lost, the new
/// folder is asked what Photos has. On the way to Photos, or before the end, nothing is asked.
#[test]
fn what_photos_has_is_seen_after_converting() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    for (library, stop) in [
        (false, Stop::Finished),
        (false, Stop::Paused),
        (true, Stop::Finished),
    ] {
        let p = Place::new("after-converting");
        p.put("a.heic", &samsung(1));
        p.put("b.heic", &samsung(2));
        let j = p.job(Plan {
            place: if library {
                Where::Library
            } else {
                Where::Folder
            },
            ..folder(false)
        });
        j.run(&Control::default(), &mut |_| {});
        let x = j.to_import().remove(0);
        j.importing(&x).unwrap();
        j.import_ended(&x, true).unwrap();
        drop(j);
        fs::remove_file(p.state().join("imported.txt")).unwrap();
        let j = Job::open(&p.state()).unwrap().unwrap();
        let (n, out) = (Arc::new(AtomicUsize::new(0)), p.out());
        let asked = n.clone();
        hook(move |_, f| {
            asked.fetch_add(usize::from(f.starts_with(&out)), Ordering::SeqCst);
            Play::Go
        });
        let new = crate::app::in_photos(&j, stop);
        unhook();
        let looks = !library && stop == Stop::Finished;
        assert_eq!((new, n.load(Ordering::SeqCst) > 0), (looks, looks));
        assert_eq!(j.tally().imported, u64::from(looks));
        assert!(!looks || !crate::app::in_photos(&j, stop), "nothing new");
    }
    // and that is done when the work has ended
    let app = include_str!("app.rs");
    let work = app.split("    fn work(self: &Arc<Self>").nth(1).unwrap();
    let work = work.split("\n    }\n").next().unwrap();
    assert!(work.contains("if in_photos(&job, stop) {"), "{work}");
}

/// Killed right after this one had gone; nobody has looked how that ended.
pub fn cut_off(n: &str, last: &'static str) -> (PathBuf, Place) {
    let p = Place::new(n);
    fill(&p);
    let bin = die_after(&p, last);
    let r = killed(p, folder(true), bin);
    (r.p.top.join("frozen"), r.p)
}

/// What is in a file that has come to be where an original was.
const OTHER: &[u8] = b"another";

/// Where the files of one photo are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum At {
    Here,
    Trash,
    Apart,
    /// Neither here nor in the trash.
    Lost,
}

fn photos(before: &[String]) -> BTreeMap<String, Vec<String>> {
    let mut all: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for f in before.iter().filter(|f| !f.contains("-照样")) {
        let shown = f.replace(".MOV", ".HEIC");
        all.entry(shown).or_default().push(f.clone());
    }
    all.remove("plain.jpg");
    all
}

fn at(r: &Run, files: &[String]) -> At {
    let one = |f: &String| {
        let here = |p: PathBuf| p.is_file() && fs::read(p).unwrap() != OTHER;
        if here(r.p.src.join(f)) || here(r.p.top.join("away").join(f)) {
            At::Here
        } else if r.took.iter().any(|t| name(t) == *f) {
            At::Trash
        } else {
            At::Lost
        }
    };
    let all: Vec<At> = files.iter().map(one).collect();
    match all.iter().all(|a| *a == all[0]) {
        true => all[0],
        false => At::Apart,
    }
}

/// Everything the page needs, and the truth.
fn page(title: &str, r: &Run, stage: &Stage) -> Value {
    let stop = match stage {
        Stage::Stopped(_, s) => Some(*s),
        _ => None,
    };
    let mut s = Snapshot::blank(stage.name(), stop, Plan::default(), Settings::default());
    let mut lists = json!({});
    let mut n: BTreeMap<&str, u64> = BTreeMap::new();
    if let Some(j) = stage.job() {
        s.fill(j);
        let (f, all) = (Filter::default(), usize::MAX);
        let stays = j.stays(&f, 0, all).rows;
        let problems = j.problems(&f, 0, all).rows;
        let t = j.tally();
        let (mut moved, mut quiet) = (0, 0);
        // only to see the truth
        let shut = r.p.shut(false);
        let hidden = shut || r.p.top.join("away").is_dir();
        for (photo, files) in photos(&r.before) {
            let at = at(r, &files);
            let other = |f: &String| fs::read(r.p.src.join(f)).is_ok_and(|b| b == OTHER);
            let other = files.iter().any(other);
            let user = r.user.contains(&&*photo);
            let key = match at {
                _ if user => "user",
                At::Here => "here",
                At::Trash => "trash",
                At::Apart => "apart",
                At::Lost => "lost",
            };
            *n.entry(key).or_default() += 1;
            let why = stays.iter().find(|x| x.name == photo).map(|x| &*x.why);
            let failed = problems.iter().any(|x| x.name == photo);
            let ok = match why {
                Some("vanished") => at != At::Here,
                Some("altered") => at != At::Here && other,
                Some("unseen") => hidden,
                Some("swapped") => at == At::Apart && other,
                Some("split") => at == At::Apart,
                Some("gone") => user,
                // cut off between photo and movie, or the disk is away; all else has been looked at by now
                Some("waiting") => {
                    at == At::Here || t.cut > 0 && (matches!(at, At::Apart | At::Trash) || hidden)
                }
                Some("failed") => at == At::Here || user,
                Some(_) => at == At::Here,
                None if failed => at == At::Here || user,
                None if at == At::Trash => {
                    moved += 1;
                    true
                }
                None => {
                    quiet += 1;
                    at == At::Here || user
                }
            };
            assert!(ok, "{title}: {photo} is {at:?}, but said to be {why:?}");
        }
        if shut {
            r.p.shut(true);
        }
        assert_eq!(moved, t.moved, "{title}");
        let still = t.pending + t.left + if j.plan().trash { 0 } else { t.done };
        assert_eq!(quiet, still, "{title}");
        lists = json!({
            "stays": stays,
            "problems": problems,
            "losses": j.losses(&f, 0, all).rows,
            "hints": j.hints(&f, 0, all).rows,
            "skips": j.skips(&f, 0, all).rows,
        });
    }
    json!({ "name": title, "state": s, "lists": lists, "truth": n })
}

/// As if killed while it converted, and then the user chose another place: the first one is away.
pub fn left_elsewhere(name: &str) -> (Job, Place) {
    let p = Place::new(name);
    fill(&p);
    let j = p.job(folder(true));
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    drop(j);
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    let ended = |l: &&str| {
        !["done", "ran"]
            .iter()
            .any(|t| l.contains(&format!("\"t\":\"{t}\"")))
    };
    let text = text.lines().filter(ended).collect::<Vec<_>>().join("\n");
    fs::write(&log, text + "\n").unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    fs::rename(p.out(), p.top.join("results")).unwrap();
    fs::write(p.out(), b"no folder").unwrap();
    j.set_dest(&p.top.join("elsewhere")).unwrap();
    (j, p)
}

/// The page while the work goes on. The files are changing meanwhile, so nothing is said of where they are.
fn working(title: &str, j: &Job, live: &Live) -> Value {
    let mut s = Snapshot::blank("working", None, Plan::default(), Settings::default());
    s.fill(j);
    let mut s = json!(s);
    s["live"] = json!(live);
    let (f, all) = (Filter::default(), usize::MAX);
    let lists =
        json!({ "stays": j.stays(&f, 0, all).rows, "problems": j.problems(&f, 0, all).rows });
    let step = json!(live.phase);
    json!({ "name": format!("{title} / at work: {step}"), "state": s, "lists": lists, "truth": {} })
}

/// The user clicks “Go On”: the pages while it goes on, one for each step of the work. `goes` in them, and what is
/// returned, is how many originals still went to the trash after that. Changes everything, so it comes last.
/// The second number is how many were converted then, or failed.
fn gone_on(title: &str, r: &Run, stage: &Stage) -> (Vec<Value>, [usize; 2]) {
    r.p.shut(false);
    let away = r.p.top.join("away");
    if away.is_dir() {
        fs::rename(away, &r.p.src).unwrap();
    }
    let away = r.p.top.join("results away");
    if away.is_dir() {
        fs::rename(away, r.p.out()).unwrap();
    }
    repair_book(&r.p);
    let j = stage.job().unwrap();
    let ended = j.ended();
    // what the program itself does then
    let Some(Ok(Stage::Working(_))) = onward(stage) else {
        panic!("{title}: cannot go on");
    };
    let bin = Bin::new(&r.p);
    let t = j.tally();
    let first = Live {
        done: t.done,
        failed: t.failed,
        total: t.total,
        bytes_left: t.bytes_left,
        ..Live::default()
    };
    let mut last = first.phase;
    let mut pages = vec![(working(title, j, &first), 0)];
    let c = Control::default();
    j.work(&c, &Shelf::default(), &bin, &mut |l, _| {
        if std::mem::replace(&mut last, l.phase) != l.phase {
            pages.push((working(title, j, l), photos(&bin.names()).len()));
        }
    });
    let all = photos(&bin.names()).len();
    // only the user can undo that they stopped here
    assert!(!ended || all == 0 && j.ended(), "{title}: {all} moved");
    let pages = pages.into_iter().map(|(mut p, before)| {
        p["goes"] = json!(all - before);
        p
    });
    let now = j.tally();
    let turns = now.done + now.failed - t.done - t.failed;
    (pages.collect(), [all, turns as usize])
}

/// Repairs what can be tried again. Their names.
fn repair(r: &Run, j: &Job) -> Vec<String> {
    let rows = j.problems(&all_kinds(), 0, usize::MAX).rows;
    let tried = rows.into_iter().filter(|x| x.retry).map(|x| x.name);
    let tried: Vec<String> = tried.collect();
    let away = r.p.top.join("away");
    if !tried.is_empty() {
        r.p.shut(false);
    }
    if !tried.is_empty() && away.is_dir() {
        fs::rename(away, &r.p.src).unwrap();
    }
    for f in &tried {
        let n = match &**f {
            "a.heic" => 1,
            "d.heic" => 4,
            "broken.heic" => 6,
            _ => panic!("how is {f} repaired?"),
        };
        r.p.put(f, &samsung(n));
    }
    tried
}

/// What really happens if the user now repairs what failed and tries it again: `moved` and `others` are photos whose
/// originals went to the trash then, of those tried again and of the rest. Changes everything, so it comes last.
fn tried_again(r: &Run, stage: &Stage) -> Value {
    let (Stage::Finished(j) | Stage::Stopped(j, _)) = stage else {
        return Value::Null;
    };
    let tried = repair(r, j);
    if tried.is_empty() {
        return Value::Null;
    }
    let solved = j.retry(&all_kinds(), &Control::default()).unwrap();
    assert_eq!(solved, tried.len() as u64);
    let bin = Bin::new(&r.p);
    work(j, &Shelf::default(), &bin);
    let went = photos(&bin.names());
    let moved = went.keys().filter(|f| tried.contains(f)).count();
    json!({ "moved": moved, "others": went.len() - moved })
}

fn went(page: &mut Value, [goes, turns]: [usize; 2]) {
    (page["goes"], page["turns"]) = (json!(goes), json!(turns));
}

/// One way to end, and everything that can be done after it.
fn follow(k: usize, title: &str, make: &Make) -> Vec<(&'static str, Value)> {
    let mut pages = Vec::new();
    for (then, step) in [
        "as it is",
        "stop here",
        "choose others",
        "drop others",
        "opened again",
        "opened again, stop here",
        "opened again, choose others",
        "opened again, drop others",
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = make(&format!("page-{k}-{then}"));
        let dir = match &r.end {
            End::Ran(..) => r.p.state(),
            End::Killed(d) => d.clone(),
        };
        let again = then >= 4;
        let bad = |j: &Job| {
            let t = j.tally();
            t.vanished > 0
                || ["split", "swapped"]
                    .iter()
                    .any(|k| t.stay_by.contains_key(*k))
        };
        // what the last window said, or the one that is open now
        let mut told = matches!(&r.end, End::Ran(j, _) if bad(j));
        let end = std::mem::replace(&mut r.end, End::Killed(dir.clone()));
        let stage = match end {
            End::Killed(_) if !again => continue,
            End::Ran(j, stop) if !again => match stop {
                Stop::Finished => Stage::Finished(Arc::new(j)),
                s => Stage::Stopped(Arc::new(j), s),
            },
            end => {
                drop(end);
                opened(&dir)
            }
        };
        told |= stage.job().is_some_and(|j| bad(j));
        let bin = Bin::new(&r.p);
        let fits = |s: &Stage| matches!(s, Stage::Stopped(..) | Stage::Resume(_));
        let stage = match then % 4 {
            0 => stage,
            1 if fits(&stage) => halted(stage.job().unwrap().clone(), &bin),
            2 => left(&stage, &bin),
            // the new ones are looked at if there is nothing to tell
            3 if fits(&stage) => match news(stage.job().unwrap(), &bin) {
                Some(s) => s,
                None => Stage::Empty,
            },
            _ => continue,
        };
        r.took.extend(bin.got.lock().unwrap().iter().cloned());
        let title = format!("{title} / {step}");
        let mut now = page(&title, &r, &stage);
        // nothing is closed while something is not accounted for that nobody was told
        if matches!(stage, Stage::Empty) {
            assert!(told || !r.lost(), "{title}: closed without a word");
        }
        now["again"] = tried_again(&r, &stage);
        pages.push((stage.name(), now));
    }
    let more = went_on(k, title, make, &mut |name, goes| {
        let page = pages.iter_mut().find(|(_, p)| p["name"] == *name);
        went(&mut page.unwrap().1, goes);
    });
    pages.extend(more);
    pages
}

/// The same ending once more, and then the work goes on: at once, in a new window, or after something was tried again
/// and that was paused, with and without a “Stop Here” before. `tell` hears what became of the pages that
/// [`follow`] has drawn already.
fn went_on(
    k: usize,
    title: &str,
    make: &Make,
    tell: &mut dyn FnMut(&str, [usize; 2]),
) -> Vec<(&'static str, Value)> {
    let mut pages = Vec::new();
    let mut n = 0;
    // what the first one shows: can something be tried again in its window, and does Photos get anything?
    let (mut open, mut library) = (true, true);
    for again in [false, true] {
        for (end, retry) in [(false, false), (false, true), (true, true)] {
            // paused before anything of it was done, or at the very end, while Photos takes the last one
            for late in [false, true] {
                if late && !(retry && library) || retry && !open {
                    continue;
                }
                n += 1;
                let mut r = make(&format!("on-{k}-{n}"));
                let old = std::mem::replace(&mut r.end, End::Killed(PathBuf::new()));
                let dir = match &old {
                    End::Ran(..) => r.p.state(),
                    End::Killed(d) => d.clone(),
                };
                let shut = r.p.shut(false);
                if shut {
                    r.p.shut(true);
                }
                open = matches!(old, End::Ran(..)) && !shut && !r.p.top.join("away").is_dir();
                let mut stage = match old {
                    End::Ran(j, Stop::Finished) => Stage::Finished(Arc::new(j)),
                    End::Ran(j, s) => Stage::Stopped(Arc::new(j), s),
                    End::Killed(_) if !again || retry => continue,
                    End::Killed(_) => Stage::Empty,
                };
                let mut name = format!(
                    "{title} / {}",
                    if again { "opened again" } else { "as it is" }
                );
                if retry {
                    let bin = Bin::new(&r.p);
                    let mut j = stage.job().unwrap().clone();
                    if end {
                        if matches!(stage, Stage::Stopped(..)) {
                            stage = halted(j, &bin);
                            j = stage.job().unwrap().clone();
                        } else {
                            j.hold(true).unwrap();
                        }
                        r.took.extend(bin.got.lock().unwrap().iter().cloned());
                    }
                    let tried = repair(&r, &j);
                    library = j.plan().place == Where::Library;
                    if tried.is_empty() || late && !library {
                        continue;
                    }
                    j.retry(&all_kinds(), &Control::default()).unwrap();
                    // the user put these back, or they were never lost
                    r.user.retain(|u| !tried.iter().any(|t| t == u));
                    let c = Arc::new(Control::default());
                    let stop = c.clone();
                    let shelf = Shelf {
                        during: Some(Box::new(move |_| stop.stop())),
                        ..Shelf::default()
                    };
                    if !late {
                        c.stop();
                    }
                    let bin = Bin::new(&r.p);
                    let s = j.work(&c, &shelf, &bin, &mut |_, _| {});
                    r.took.extend(bin.got.lock().unwrap().iter().cloned());
                    if s == Stop::Finished {
                        continue;
                    }
                    stage = Stage::Stopped(j, s);
                    name = format!(
                        "{title} / {}tried again, paused {}{}",
                        if end { "stop here, " } else { "" },
                        if late {
                            "while Photos takes one"
                        } else {
                            "at once"
                        },
                        if again { ", opened again" } else { "" },
                    );
                }
                if again {
                    drop(stage);
                    stage = opened(&dir);
                }
                let (Stage::Stopped(..) | Stage::Resume(_)) = &stage else {
                    continue;
                };
                let mut now = retry.then(|| page(&name, &r, &stage));
                let (more, goes) = gone_on(&name, &r, &stage);
                match &mut now {
                    Some(p) => went(p, goes),
                    None => tell(&name, goes),
                }
                pages.extend(now.map(|p| (stage.name(), p)));
                pages.extend(more.into_iter().map(|p| ("working", p)));
            }
        }
    }
    pages
}

/// Before anything is done, with moving chosen: what is found, and what a whole run then does with it.
fn reviews() -> Vec<Value> {
    type Fill = fn(&Place);
    let cases: [(&str, Fill); 7] = [
        ("only shared ones", |p| sharing(p, "s", 1, false)),
        ("only one that loses", |p| drop(p.put("l.jpg", &lossy(2)))),
        ("shared and losing", |p| sharing(p, "b", 3, true)),
        ("shared, and others that lose", |p| {
            sharing(p, "s", 1, false);
            sharing(p, "b", 3, true);
        }),
        ("only one to move", |p| drop(p.put("a.heic", &samsung(4)))),
        ("one of each", fill),
        ("everything", |p| {
            fill(p);
            sharing(p, "s", 7, false);
            sharing(p, "t", 8, true);
            p.put("e.heic", &samsung(9));
        }),
    ];
    let mut pages = Vec::new();
    for (k, (name, fill)) in cases.into_iter().enumerate() {
        let p = Place::new(&format!("review-{k}"));
        fill(&p);
        let f = p.look();
        let mut s = Snapshot::blank("review", None, folder(true), Settings::default());
        s.found(&f);
        let mut s = json!(s);
        s["bins"] = json!("all");
        s["dest"] = json!({ "path": "/x/in (converted)", "parent": null, "problem": null, "free": 1u64 << 40, "need": 1 << 20 });
        let (a, all) = (Filter::default(), usize::MAX);
        let lists = json!({
            "problems": f.problems(&a, 0, all).rows,
            "losses": f.losses(&a, 0, all).rows,
            "hints": f.hints(&a, 0, all).rows,
            "skips": f.skips(&a, 0, all).rows,
        });
        let j = p.job(folder(true));
        assert_eq!(
            work(&j, &Shelf::default(), &Bin::new(&p)),
            Stop::Finished,
            "{name}"
        );
        let t = j.tally();
        let then =
            json!({ "moved": t.moved, "stayed": t.stayed, "failed": t.failed, "by": t.stay_by });
        pages.push(json!({ "name": name, "state": s, "lists": lists, "truth": {}, "then": then }));
    }
    pages
}

#[test]
fn the_window_is_told_what_happened() {
    let runs = runs();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let one = || {
        let mut mine = Vec::new();
        loop {
            let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let Some((title, make)) = runs.get(k) else {
                break mine;
            };
            mine.push((k, follow(k, title, make)));
        }
    };
    let mut all: Vec<_> = std::thread::scope(|s| {
        let t: Vec<_> = (0..12).map(|_| s.spawn(one)).collect();
        t.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    all.sort_by_key(|(k, _)| *k);
    let mut stages: BTreeMap<&str, u32> = BTreeMap::new();
    let mut pages = Vec::new();
    for (stage, page) in all.into_iter().flat_map(|(_, v)| v) {
        *stages.entry(stage).or_default() += 1;
        if stage != "empty" {
            pages.push(page);
        }
    }
    println!("{} pages: {stages:?}", pages.len());
    pages.extend(reviews());
    pages.extend(added_later());
    if let Some(to) = std::env::var_os("STILLMOVES_PAGES") {
        fs::write(to, serde_json::to_vec(&pages).unwrap()).unwrap();
    }
}

// ---- the notes cannot be written ----

fn count(j: &Job) -> (u64, u64, u64) {
    let t = j.tally();
    (t.moved, t.to_move, t.vanished)
}

/// What the window shows after “Stop Here” if nothing can be noted, and then there is room again.
fn halted_full(j: Job, p: &Place) -> (Job, Stop) {
    j.room_for_notes(0);
    let stage = halted(Arc::new(j), &Bin::new(p));
    let (j, s) = match stage {
        Stage::Finished(j) => (j, Stop::Finished),
        Stage::Stopped(j, s) => (j, s),
        _ => panic!("neither"),
    };
    j.room_for_notes(usize::MAX);
    (
        Arc::try_unwrap(j).unwrap_or_else(|_| panic!("still used")),
        s,
    )
}

/// The disk with the notes is full once everything is converted; then “Stop Here”. If `tried`, the user had stopped
/// here before, and it is one that was tried again.
fn full_at_the_end(p: &Place, tried: bool) -> (Job, Stop) {
    p.put("a.heic", &samsung(1));
    live(p, "b", 2);
    let away = p.top.join("d.heic");
    let d = p.put("d.heic", &samsung(4));
    let j = p.job(folder(tried));
    if tried {
        fs::rename(&d, &away).unwrap();
        j.run(&Control::default(), &mut |_| {});
        j.hold(true).unwrap();
        fs::rename(&away, &d).unwrap();
        assert_eq!(j.retry(&all_kinds(), &Control::default()).unwrap(), 1);
    }
    let (c, bin) = (Control::default(), Bin::new(p));
    j.work(&c, &Shelf::default(), &bin, &mut |_, _| {
        if j.tally().pending == 0 {
            j.room_for_notes(0);
        }
    });
    assert_eq!((j.tally().done, j.tally().pending), (3, 0));
    halted_full(j, p)
}

/// Moves until `last` has gone; that cannot be written down any more.
fn full_after(j: &Arc<Job>, p: &Place, last: &'static str) -> Bin {
    let mut bin = Bin::new(p);
    let full = j.clone();
    bin.after = Some(Box::new(move |f| {
        if name(f) == last {
            full.room_for_notes(0);
        }
    }));
    assert_eq!(work(j, &Shelf::default(), &bin), Stop::Journal);
    bin.after = None;
    bin
}

/// An original has just gone to the trash, and then nothing can be noted, also not that the user stops here. Whatever
/// they do then, it is told in the end that nobody can say where that original is.
#[test]
fn what_went_without_a_note_is_not_forgotten_after_stop_here() {
    for (k, last) in ["a.heic", "b.MOV"].into_iter().enumerate() {
        for retry in [false, true] {
            let p = Place::new(&format!("no-note-{k}-{retry}"));
            match last {
                "a.heic" => drop(p.put("a.heic", &samsung(1))),
                _ => live(&p, "b", 2),
            }
            let s = samsung(6);
            p.put("broken.heic", &s[..s.len() * 2 / 3]);
            let j = Arc::new(p.job(folder(true)));
            full_after(&j, &p, last);
            let mut bin = Bin::new(&p);
            // it cannot follow its movie
            bin.off = true;
            let stage = halted(j.clone(), &bin);
            assert!(
                matches!(stage, Stage::Stopped(..)),
                "{last}: taken for done"
            );
            assert_eq!((j.ended(), j.tally().cut), (false, 1));

            // room again
            j.room_for_notes(usize::MAX);
            let told = |j: &Job| {
                let t = j.tally();
                t.vanished + t.stay_by.get("split").copied().unwrap_or(0)
            };
            if retry {
                p.put("broken.heic", &s);
                assert_eq!(j.retry(&all_kinds(), &Control::default()).unwrap(), 1);
                drop((stage, j));
                let stage = opened(&p.state());
                let j = stage.job().expect("forgotten");
                work(j, &Shelf::default(), &bin);
                assert_eq!(told(j), 1, "{last}");
            } else {
                let stage = halted(j, &bin);
                assert!(matches!(&stage, Stage::Finished(j) if j.ended() && told(j) == 1));
            }
        }
    }
}

/// The first original has moved, and then nothing can be noted any more. As long as “Stop Here” is not noted it does
/// not count, and the window does not look as if it did.
#[test]
fn stop_here_counts_only_when_it_is_noted() {
    let p = Place::new("no-stop");
    for i in 0..3 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let j = Arc::new(p.job(Plan {
        trash: true,
        ..library()
    }));
    let mut bin = Bin::new(&p);
    let full = j.clone();
    bin.asked = Some(Box::new(move |f| {
        if name(f) == "1.heic" {
            full.room_for_notes(0);
        }
    }));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Journal);
    assert_eq!(count(&j), (1, 2, 0));
    let made = p.files(&p.out());
    let bin = Bin::new(&p);
    let stage = halted(j.clone(), &bin);
    assert!(matches!(stage, Stage::Stopped(..)));
    assert_eq!((j.ended(), count(&j)), (false, (1, 2, 0)));
    assert_eq!((p.files(&p.out()), bin.names().len()), (made, 0));
    drop((stage, j));
    // so the next window says that they would still move, and that is what would happen
    let Stage::Resume(j) = opened(&p.state()) else {
        panic!("forgotten");
    };
    assert_eq!((j.ended(), count(&j)), (false, (1, 2, 0)));
    // now there is room, and it counts
    assert!(matches!(halted(j.clone(), &bin), Stage::Finished(_)));
    assert!(j.ended() && bin.names().is_empty());
    drop(j);
    assert!(matches!(opened(&p.state()), Stage::Empty));
}

/// The disk is nearly full: the short note that the user stopped here still fits, but not the longer one of what
/// became of an original. It must not be closed over that, whichever button it was.
#[test]
fn nothing_is_closed_while_it_is_open_what_became_of_an_original() {
    let p = Place::new("short-notes");
    p.put("a.heic", &samsung(1));
    let j = Arc::new(p.job(folder(true)));
    full_after(&j, &p, "a.heic");
    j.room_for_notes(30);
    let bin = Bin::new(&p);
    let unnoted = |s: &Stage| matches!(s, Stage::Stopped(j, Stop::Unnoted) if !j.ended());
    let mut stage = halted(j.clone(), &bin);
    for _ in 0..2 {
        assert!(unnoted(&stage));
        stage = left(&stage, &bin);
    }
    assert!(unnoted(&stage) && news(&j, &bin).is_some_and(|s| unnoted(&s)));
    // the short one would have fitted
    j.hold(true).unwrap();
}

/// A Live Photo whose movie went before the program was killed, and whose picture was changed since.
pub fn half_gone() -> (Stage, Arc<std::sync::atomic::AtomicU64>, Place) {
    let p = Place::new("half-gone");
    live(&p, "b", 2);
    let bin = die_before(&p, "b.HEIC");
    let r = killed(p, folder(true), bin);
    fs::write(r.p.src.join("b.HEIC"), OTHER).unwrap();
    let End::Killed(dir) = &r.end else {
        unreachable!()
    };
    (opened(dir), Arc::default(), r.p)
}

/// “Choose Others” that cannot be noted: that is said once, and then nobody is held up. The next window asks again
/// about that batch, and it is as it was.
#[test]
fn leaving_a_batch_that_cannot_be_noted() {
    let p = Place::new("leave");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let j = Arc::new(p.job(folder(true)));
    let c = Control::default();
    c.stop();
    let bin = Bin::new(&p);
    j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
    j.room_for_notes(0);
    let first = left(&Stage::Stopped(j.clone(), Stop::Paused), &bin);
    assert!(matches!(&first, Stage::Stopped(_, Stop::Unnoted)));
    assert!(matches!(left(&first, &bin), Stage::Empty));
    drop((first, j));
    let Stage::Resume(j) = opened(&p.state()) else {
        panic!("forgotten");
    };
    assert_eq!((j.ended(), j.tally().pending), (false, 2));
    // with room, once is enough
    assert!(matches!(left(&Stage::Resume(j), &bin), Stage::Empty));
    assert!(matches!(opened(&p.state()), Stage::Empty));
    // a batch that is all done has nothing to be noted
    let j = Arc::new(p.job(folder(false)));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    j.room_for_notes(0);
    assert!(matches!(left(&Stage::Finished(j), &bin), Stage::Empty));
}

/// Everything is done, and only the last line does not fit any more. Nothing would come back in the next window, so
/// nothing is open that “Stop Here” would have to note.
#[test]
fn a_batch_that_is_all_done_ends_without_a_note() {
    for tried in [false, true] {
        let p = Place::new(&format!("all-done-{tried}"));
        assert_eq!(full_at_the_end(&p, tried).1, Stop::Finished, "{tried}");
        assert!(matches!(opened(&p.state()), Stage::Empty));
    }
}
