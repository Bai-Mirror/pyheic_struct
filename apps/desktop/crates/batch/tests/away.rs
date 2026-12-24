//! What 1.1.2 added: a disk that is away, or does not answer, is told from files that are not what they were.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
use std::collections::BTreeMap;
use std::fs;
use std::panic::{AssertUnwindSafe, catch_unwind};
use stillmoves_batch::*;
use util::play::*;
use util::*;

fn by(j: &Job, why: &str) -> u64 {
    j.tally().stay_by.get(why).copied().unwrap_or(0)
}

/// Where the new files are is gone after `last`, as if its disk had been pulled out.
fn pulled_after(p: &Place, last: &'static str) -> Bin {
    let mut bin = Bin::new(p);
    let (out, away) = (p.out(), p.top.join("away"));
    bin.after = Some(Box::new(move |f| {
        if name(f) == last {
            fs::rename(&out, &away).unwrap();
        }
    }));
    bin
}

/// 1.1.1 wrote that the new files were not right any more, and nothing could be done about the rest.
#[test]
fn originals_wait_until_their_new_files_can_be_read() {
    let p = Place::new("away");
    for (k, n) in ["a", "b", "c", "d", "e", "f"].into_iter().enumerate() {
        p.put(&format!("{n}.heic"), &samsung(k as u32));
    }
    live(&p, "g", 9);
    let j = p.job(trash());
    let bin = pulled_after(&p, "b.heic");
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::DestUnread);
    let rest = ["c.heic", "d.heic", "e.heic", "f.heic", "g.HEIC", "g.MOV"];
    assert_eq!(p.originals(), rest);
    let t = j.tally();
    assert_eq!((t.moved, t.to_move, by(&j, "unread")), (2, 5, 0));
    assert_eq!(j.shut(), Some(p.out()));
    assert!(!j.closed());

    // still away: nothing moves, and nothing is decided, also not by a new window
    let bin = Bin::new(&p);
    drop(j);
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::DestUnread);
    assert_eq!(p.originals(), rest);
    assert_eq!(j.tally().to_move, 5);

    // it is there again, and one file really is not what it was
    fs::rename(p.top.join("away"), p.out()).unwrap();
    let f = p.out().join("d.MOV");
    let mut d = fs::read(&f).unwrap();
    let i = d.len() / 2;
    d[i] ^= 0xff;
    fs::write(&f, d).unwrap();
    // and one is really not there any more
    fs::remove_file(p.out().join("e.HEIC")).unwrap();
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.originals(), ["d.heic", "e.heic"]);
    assert_eq!(
        j.tally().stay_by,
        BTreeMap::from([("unread".to_string(), 2)])
    );
    // what is not right stays so, however often it is asked
    j.take().unwrap();
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.originals(), ["d.heic", "e.heic"]);
}

/// The one whose move was cut off, and that the user has put back, stays also if the new files were away since.
#[test]
fn what_was_cut_off_stays_after_the_new_files_were_away() {
    let p = Place::new("away-cut");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    let freeze = p.freeze();
    bin.after = Some(Box::new(move |f| {
        freeze(f);
        panic!("killed");
    }));
    let died = catch_unwind(AssertUnwindSafe(|| work(&j, &Shelf::default(), &bin)));
    assert!(died.is_err());
    drop(j);
    p.put("a.heic", &samsung(1));
    // the date it had, as a trash gives it back
    let f = bin.dir.join("0 a.heic");
    let was = fs::metadata(&f).unwrap().modified().unwrap();
    let back = fs::File::options()
        .write(true)
        .open(p.src.join("a.heic"))
        .unwrap();
    back.set_modified(was).unwrap();

    let j = p.thawed();
    let away = p.top.join("away");
    fs::rename(p.out(), &away).unwrap();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::DestUnread);
    assert_eq!((by(&j, "unclear"), by(&j, "waiting")), (1, 1));
    fs::rename(&away, p.out()).unwrap();
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.originals(), ["a.heic"]);
    assert_eq!((by(&j, "unclear"), j.tally().moved), (1, 1));
}

/// Some files that nobody can read do not hold up the others, wherever they are in the list.
#[cfg(unix)]
#[test]
fn a_few_unreadable_ones_do_not_hold_up_the_rest() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("away-few");
    for k in 0..8 {
        p.put(&format!("{k}.heic"), &samsung(k));
    }
    let j = p.job(trash());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let shut = |yes: bool| {
        for k in 0..4 {
            let mode = if yes { 0 } else { 0o644 };
            let f = p.out().join(format!("{k}.MOV"));
            fs::set_permissions(f, fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    shut(true);
    let bin = Bin::new(&p);
    // three in a row are enough for one time …
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::DestUnread);
    assert_eq!((j.tally().moved, p.originals().len()), (0, 8));
    // … and the next time the others are first
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::DestUnread);
    assert_eq!(p.originals(), ["0.heic", "1.heic", "2.heic", "3.heic"]);
    shut(false);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert!(p.originals().is_empty());
}

/// On the way to Photos it is the same: nothing is called damaged that cannot be read, and nothing is asked twice.
#[test]
fn photos_gets_the_rest_once_the_new_files_can_be_read() {
    let p = Place::new("away-photos");
    for n in ["a", "b", "c"] {
        p.put(&format!("{n}.heic"), &samsung(n.as_bytes()[0].into()));
    }
    let j = p.job(Plan {
        trash: true,
        ..library()
    });
    let (out, away) = (p.out(), p.top.join("away"));
    let mut shelf = Shelf::default();
    let (from, to) = (out.clone(), away.clone());
    shelf.during = Some(Box::new(move |_| fs::rename(&from, &to).unwrap()));
    let bin = Bin::new(&p);
    let mut last = Handed::default();
    let stop = j.work(&Control::default(), &shelf, &bin, &mut |_, h| {
        last = h.clone()
    });
    assert_eq!(stop, Stop::DestUnread);
    assert_eq!((last.spoiled, last.refused, last.done), (0, 0, 1));
    assert_eq!((j.tally().imported, p.originals().len()), (1, 3));
    shelf.during = None;
    // nothing at all can be seen
    assert_eq!(work(&j, &shelf, &bin), Stop::DestUnread);
    fs::rename(&away, &out).unwrap();
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!(shelf.names().len(), 3);
    assert!(p.originals().is_empty());
}
