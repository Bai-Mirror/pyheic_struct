//! One file that takes the system minutes until it says that it cannot be read, while its disk is there. Wherever that
//! is, and whatever is asked about it: it comes to the same as if the system had said so at once, nobody waits twice
//! for the same, and the others are done.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;
use std::sync::{Arc, Mutex};
use stillmoves_batch::*;
use util::play::*;
use util::*;

struct Played;
impl Drop for Played {
    fn drop(&mut self) {
        unhook();
        apart(vec![]);
    }
}

/// Which question about which file. Temporary files have a new name each time, so they are all meant.
type Bad = (String, String);
fn which(p: &Place, what: &str, f: &Path) -> Bad {
    let f = f.strip_prefix(&p.top).unwrap_or(f);
    let f = f.to_string_lossy().replace('\\', "/");
    let f = match f.rsplit_once('/') {
        Some((up, n)) if n.ends_with(".part") && !n.contains("-1-") => format!("{up}/*.part"),
        _ => f,
    };
    (what.into(), f)
}

const N: u32 = 5;
#[derive(Debug, Clone, Copy, PartialEq)]
enum Case {
    /// The same originals had been converted to the same folder before, by another batch; the book there is lost or not.
    Again {
        book: bool,
    },
    /// What a program that was killed has left.
    Killed,
    /// The rest goes elsewhere, and the old folder is to be cleaned.
    Elsewhere,
    Beside,
    Photos,
    /// A move was cut off.
    Moving,
}

/// Everything up to where the bad file is met.
fn begin(p: &Place, case: Case) {
    for k in 0..N {
        match k {
            0 => live(p, "l0", 50),
            1 => p
                .put("sub/p1.heic", &samsung(1))
                .components()
                .for_each(drop),
            _ => p
                .put(&format!("p{k}.heic"), &samsung(k))
                .components()
                .for_each(drop),
        }
    }
    let go = |j: &Job| assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    match case {
        Case::Again { book } => {
            go(&p.job(Plan::default()));
            fs::remove_dir_all(p.state()).unwrap();
            if !book {
                fs::remove_file(p.out().join(".stillmoves-results")).unwrap();
            }
        }
        Case::Killed | Case::Elsewhere => {
            let j = p.job(trash());
            go(&j);
            drop(j);
            // 2 to 4 were begun and are not finished
            let log = p.state().join("batch.jsonl");
            let text = fs::read_to_string(&log).unwrap();
            let done = |l: &&str| l.contains("\"t\":\"done\"");
            let early = |l: &&str| ["l0", "p1"].iter().any(|n| l.contains(n));
            let keep = text.lines().filter(|l| !done(l) || early(l));
            let keep: Vec<&str> = keep.filter(|l| !l.contains("\"t\":\"ran\"")).collect();
            fs::write(&log, keep.join("\n") + "\n").unwrap();
            for k in 2..N {
                fs::remove_file(p.out().join(format!("p{k}.HEIC"))).unwrap();
                fs::write(p.out().join(format!(".stillmoves-1-{k}.part")), "x").unwrap();
            }
            if case == Case::Elsewhere {
                let j = Job::open(&p.state()).unwrap().unwrap();
                j.set_dest(&p.top.join("else")).unwrap();
            }
        }
        Case::Beside => drop(p.job(Plan {
            trash: true,
            ..beside()
        })),
        Case::Photos => drop(p.job(Plan {
            trash: true,
            ..library()
        })),
        Case::Moving => {
            let j = p.job(trash());
            go(&j);
            drop(j);
            let i = r#"{"t":"move","i":1}"#;
            let log = p.state().join("batch.jsonl");
            let text = fs::read_to_string(&log).unwrap();
            let i = match text.contains(r#""t":"done""#) {
                true => i,
                false => panic!("{text}"),
            };
            fs::write(&log, text + i + "\n").unwrap();
        }
    }
}

/// What the user has in the end, and is told.
#[derive(Debug, PartialEq)]
struct End {
    stop: Vec<Stop>,
    said: Vec<(u64, u64, u64, u64, u64)>,
    stays: BTreeMap<String, String>,
    problems: Vec<(String, Code)>,
    halves: usize,
    /// Folders with temporary files that are known to be there.
    parts: usize,
    files: BTreeMap<std::path::PathBuf, Vec<u8>>,
    photos: Vec<String>,
    bin: Vec<String>,
}

/// From the first look to the third time that the user goes on. `long`: `None` if nothing is bad.
fn go(
    case: Case,
    bad: &BTreeSet<Bad>,
    long: Option<bool>,
    one: bool,
    asked: &Mutex<BTreeSet<Bad>>,
) -> End {
    UNSYNCED.store(true, std::sync::atomic::Ordering::Relaxed);
    let p = Place::new(&format!("slow-{case:?}").replace([' ', ':', '{', '}'], ""));
    begin(&p, case);
    let _played = Played;
    apart(match one {
        true => vec![p.top.clone()],
        false => vec![
            p.src.clone(),
            p.out(),
            p.top.join("else"),
            p.top.join("trash"),
        ],
    });
    let waits: Arc<Mutex<BTreeMap<Bad, u32>>> = Arc::default();
    let seen: Arc<Mutex<BTreeSet<Bad>>> = Arc::default();
    let hook = {
        let q = Place {
            top: p.top.clone(),
            src: p.src.clone(),
        };
        let (bad, waits, seen) = (bad.clone(), waits.clone(), seen.clone());
        // this one is only for the names, and must not clean up
        let q = std::mem::ManuallyDrop::new(q);
        move |what: &str, f: &Path| {
            let w = which(&q, what, f);
            seen.lock().unwrap().insert(w.clone());
            let Some(long) = long.filter(|_| {
                // what is not there cannot be bad
                bad.contains(&w) && f.parent().is_some_and(Path::exists)
            }) else {
                return Play::Go;
            };
            let one = (what.to_string(), f.to_string_lossy().into_owned());
            *waits.lock().unwrap().entry(one).or_default() += 1;
            Play::Fails { done: false, long }
        }
    };
    util::play::hook(hook);
    let (bin, shelf) = (Bin::new(&p), Shelf::default());
    let (mut stop, mut said, mut j) = (vec![], vec![], None);
    for round in 0..3 {
        let job = match j.take() {
            Some(j) => j,
            None if matches!(case, Case::Again { .. }) => p.job(Plan::default()),
            None => Job::open(&p.state()).unwrap().unwrap(),
        };
        waits.lock().unwrap().clear();
        stop.push(work(&job, &shelf, &bin));
        for (w, n) in waits.lock().unwrap().iter() {
            // the trash may be asked about each of two files, and first whether there is room
            let most = if w.0 == "other" { 2 } else { 1 };
            assert!(
                long != Some(true) || *n <= most,
                "{case:?} {bad:?}: {w:?} {n} times"
            );
        }
        {
            let _one = sweeping();
            job.sweep();
        }
        job.recheck();
        let t = job.tally();
        said.push((t.done, t.failed, t.pending, t.moved, t.imported));
        // once in the same window, then in a new one
        j = (round == 0).then_some(job);
    }
    let j = j.unwrap_or_else(|| Job::open(&p.state()).unwrap().unwrap());
    let one = sweeping();
    j.sweep();
    drop(one);
    let rows = j.problems(&all(), 0, 99).rows;
    let parts = j.part_files().len();
    unhook();
    asked
        .lock()
        .unwrap()
        .extend(seen.lock().unwrap().iter().cloned());
    let mut files: BTreeMap<_, _> = tree(&p.top).into_iter().map(|(f, d)| (f, d.0)).collect();
    files.retain(|f, _| {
        let own = ["state", "trash"].iter().any(|s| f.starts_with(s));
        // what is noted there, and in which order, does not matter
        !own && !name(f).starts_with(".stillmoves-results") && !name(f).ends_with(".part")
    });
    // Nothing is bad any more. If everything is done, no temporary file stays, also none that could not be deleted.
    if long.is_some() {
        let _one = sweeping();
        // it was asked a moment ago, and that counts for a while
        let j = Job::open(&p.state()).unwrap().unwrap();
        j.sweep();
        let left: Vec<_> = tree(&p.top)
            .into_keys()
            .filter(|f| name(f).ends_with(".part"))
            .collect();
        let over = j.tally().pending == 0;
        assert!(
            !over || left.is_empty() && j.part_files().is_empty(),
            "{case:?} {bad:?}: {left:?}"
        );
    }
    End {
        stop,
        said,
        stays: why(&j),
        problems: rows.into_iter().map(|r| (r.name, r.code)).collect(),
        halves: j.half_files().len(),
        parts,
        files,
        photos: shelf.names(),
        bin: bin.names(),
    }
}

fn all_of(case: Case) {
    let asked = Mutex::default();
    let none = BTreeSet::new();
    let good = go(case, &none, None, true, &asked);
    assert_eq!(good.stop, [Stop::Finished; 3], "{case:?}");
    let asked = asked.into_inner().unwrap();
    let mut wrong = Vec::new();
    let mut tried = 0;
    // each question about each file, and then everything about it
    let mut sets: Vec<BTreeSet<Bad>> = asked.iter().map(|b| [b.clone()].into()).collect();
    let files: BTreeSet<&String> = asked.iter().map(|b| &b.1).collect();
    sets.extend(
        files
            .iter()
            .map(|f| asked.iter().filter(|b| b.1 == **f && b.0 != "other"))
            .map(|all| all.cloned().collect()),
    );
    // a folder with everything in it
    for sub in ["in/sub", "in (converted)/sub", "else/sub"] {
        let all = asked.iter().filter(|b| b.1.starts_with(sub));
        sets.push(all.filter(|b| b.0 != "other").cloned().collect());
    }
    sets.retain(|s| !s.is_empty());
    // also if the new files are on another disk
    let two: Vec<_> = sets.iter().filter(|s| s.len() > 1).cloned().collect();
    let sets = sets.into_iter().map(|s| (s, true));
    for (bad, one) in sets.chain(two.into_iter().map(|s| (s, false))) {
        let (what, f) = bad.first().cloned().unwrap();
        // these are the disk, and not a file on it
        let disk = ["in", "in (converted)", "else", ""].contains(&&*f);
        // nobody hears how that ended, and these are answers of the trash, see below
        let other = bad.len() == 1 && ["close", "other"].contains(&&*what);
        if disk || other || f.starts_with("trash/") {
            continue;
        }
        tried += 1;
        let nobody = Mutex::default();
        let (quick, slow) = (
            go(case, &bad, Some(false), one, &nobody),
            go(case, &bad, Some(true), one, &nobody),
        );
        let last = *slow.stop.last().unwrap();
        let (done, _, pending, moved, imported) = *slow.said.last().unwrap();
        let least = u64::from(N) - 1;
        // the mark of the new folder is what makes it that folder
        let mark = f.ends_with(".stillmoves-folder");
        let every = f.ends_with("*.part");
        // without its own notes the program does nothing
        let own = f.starts_with("state/");
        let rest = mark || every || own || {
            let end = matches!(last, Stop::Finished | Stop::DestUnread | Stop::SourceDenied);
            let photos = case != Case::Photos || imported >= least - 1;
            // one of them is for Samsung; and nothing is moved before Photos has everything
            let moves = matches!(case, Case::Again { .. })
                || case == Case::Photos && last == Stop::DestUnread
                // the one that was cut off stays
                || moved + u64::from(case == Case::Moving) >= least;
            end && pending == 0 && done >= least && photos && moves
        };
        // what Photos has is not known without its book: nothing goes there, and then no original goes either
        let mute = f.ends_with(".stillmoves-imported")
            && bad.iter().any(|b| ["meta", "open"].contains(&&*b.0));
        let rest = match mute {
            true => {
                last == Stop::BookUnread && (done, pending, moved, imported) == (N.into(), 0, 0, 0)
            }
            false => rest,
        };
        if quick != slow || !rest {
            let short =
                |e: &End| format!("{:?} {:?} {:?} {:?}", e.stop, e.said, e.stays, e.problems);
            let files = |a: &End, b: &End| {
                let a = a.files.iter().filter(|(f, d)| b.files.get(*f) != Some(d));
                a.map(|(f, _)| f.display().to_string()).collect::<Vec<_>>()
            };
            wrong.push(format!(
                "one disk: {one}, {bad:?}\n  at once: {} {:?}\n  late:    {} {:?}",
                short(&quick),
                files(&quick, &slow),
                short(&slow),
                files(&slow, &quick)
            ));
        }
    }
    assert!(tried > 20, "{tried}");
    assert!(
        wrong.is_empty(),
        "{case:?}: {} of {tried}\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

#[test]
fn a_folder_that_was_used_before() {
    all_of(Case::Again { book: true });
}
#[test]
fn a_folder_whose_book_is_lost() {
    all_of(Case::Again { book: false });
}
#[test]
fn after_the_program_was_killed() {
    all_of(Case::Killed);
}
#[test]
fn after_the_rest_went_elsewhere() {
    all_of(Case::Elsewhere);
}
#[test]
fn beside_the_originals() {
    all_of(Case::Beside);
}
#[test]
fn on_the_way_to_photos() {
    all_of(Case::Photos);
}
#[test]
fn after_a_move_was_cut_off() {
    all_of(Case::Moving);
}

/// The trash takes minutes to say that it does not want a file: that is its answer, and the others go.
#[test]
fn the_trash_refuses_late() {
    for (step, when) in [("no room", 0), ("refuses", 1)] {
        let mut ends = Vec::new();
        for late in [false, true] {
            let p = Place::new("slow-trash");
            for k in 0..N {
                p.put(&format!("p{k}.heic"), &samsung(k));
            }
            let j = p.job(trash());
            let _played = Played;
            apart(vec![p.top.clone()]);
            let mut bin = Bin::new(&p);
            if when == 0 {
                bin.long = "p1.heic";
            } else {
                bin.refuses = "p1.heic";
            }
            util::play::hook(
                move |what, f| match what == "other" && name(f) == "p1.heic" {
                    true if late => Play::Slow,
                    _ => Play::Go,
                },
            );
            let end = work(&j, &Shelf::default(), &bin);
            assert_eq!(p.originals(), ["p1.heic"], "{step}, {late}");
            ends.push((end, why(&j), j.tally()));
        }
        assert_eq!(ends[0].0, Stop::Finished, "{step}");
        assert_eq!(ends[0], ends[1], "{step}");
    }
}
