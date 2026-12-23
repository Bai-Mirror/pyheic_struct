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
mod util;
use crate::app::{Snapshot, Stage, halted, left, news, opened};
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
    // ---- while originals move ----
    let change: Vec<(&str, fn(&mut Bin))> = vec![
        ("no trash", |b| b.none = true),
        ("bin off", |b| b.off = true),
        ("bin full", |b| b.limit = 0),
        ("path too long", |b| b.long = "b.MOV"),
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
        if r.p.src.join(f).is_file() || r.p.top.join("away").join(f).is_file() {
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
        for (photo, files) in photos(&r.before) {
            let at = at(r, &files);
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
                Some("vanished") => at != At::Here || r.p.top.join("away").is_dir(),
                Some("split") => at == At::Apart,
                Some("gone") => user,
                // cut off between photo and movie, or the disk is away; all else has been looked at by now
                Some("waiting") => {
                    let away = r.p.top.join("away").is_dir();
                    at == At::Here || t.cut > 0 && (at == At::Apart || away)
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
fn gone_on(title: &str, r: &Run, j: &Job) -> (Vec<Value>, usize) {
    let away = r.p.top.join("away");
    if away.is_dir() {
        fs::rename(away, &r.p.src).unwrap();
    }
    let ended = j.ended();
    j.go_on().unwrap();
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
    (pages.collect(), all)
}

/// Repairs what can be tried again. Their names.
fn repair(r: &Run, j: &Job) -> Vec<String> {
    let rows = j.problems(&all_kinds(), 0, usize::MAX).rows;
    let tried = rows.into_iter().filter(|x| x.retry).map(|x| x.name);
    let tried: Vec<String> = tried.collect();
    let away = r.p.top.join("away");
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
            t.vanished > 0 || t.stay_by.contains_key("split")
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
        page.unwrap().1["goes"] = json!(goes);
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
    tell: &mut dyn FnMut(&str, usize),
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
                open = matches!(old, End::Ran(..)) && !r.p.top.join("away").is_dir();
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
                let (Stage::Stopped(j, _) | Stage::Resume(j)) = &stage else {
                    continue;
                };
                let mut now = retry.then(|| page(&name, &r, &stage));
                let (more, goes) = gone_on(&name, &r, j);
                match &mut now {
                    Some(p) => p["goes"] = json!(goes),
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
    if let Some(to) = std::env::var_os("STILLMOVES_PAGES") {
        fs::write(to, serde_json::to_vec(&pages).unwrap()).unwrap();
    }
}
