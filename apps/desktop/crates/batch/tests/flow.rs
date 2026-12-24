//! What 1.1 added: one direction only, three places for results, and originals that go to the trash.
//! Neither the real trash nor the real Photos library is ever touched: both are stood in for.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use stillmoves_batch::*;
use util::play::*;
use util::*;

// ---- which ones ----

#[test]
fn one_direction_leaves_the_other_alone() {
    for (which, results, skipped, why) in [
        (Which::Iphone, vec!["a.HEIC", "a.MOV"], "b.HEIC", "iphone"),
        (Which::Samsung, vec!["b.heic"], "a.heic", "samsung"),
    ] {
        let p = Place::new("one");
        p.put("a.heic", &samsung(1));
        live(&p, "b", 2);
        let before = tree(&p.src);
        // the overview says the same as the batch
        let mut f = p.look();
        assert_eq!((f.tally().total, f.tally().skipped), (2, 0));
        f.choose(which);
        let t = f.tally();
        assert_eq!(
            (t.total, t.skipped, t.from_samsung, t.from_iphone),
            (1, 1, 1, 1)
        );
        assert_eq!(f.skips(&all(), 0, 9).rows[0].name, skipped);
        assert_eq!(f.first(9).len(), 1);
        let j = p.job(Plan {
            which,
            trash: true,
            ..Plan::default()
        });
        assert_eq!(j.tally().skipped, 1);
        let bin = Bin::new(&p);
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        assert_eq!(p.files(&p.out()), results);
        let rows = j.skips(&all(), 0, 9).rows;
        assert_eq!((&*rows[0].name, rows[0].why), (skipped, why));
        assert_eq!(rows[0].movie.is_some(), which == Which::Iphone);
        let t = j.tally();
        assert_eq!(
            (t.total, t.done, t.skipped, t.pending, t.left),
            (1, 1, 1, 0, 0)
        );
        // going on, giving up and trying again do not make work of it
        j.hold(false).unwrap();
        j.take().unwrap();
        j.retry(&all(), &Control::default()).unwrap();
        assert_eq!((j.tally().pending, j.tally().skipped), (0, 1));
        assert!(j.closed());
        // and its files are untouched, although originals were to be moved
        let after = tree(&p.src);
        let kept: Vec<_> = after
            .iter()
            .filter(|(k, _)| before.get(*k) == Some(after.get(*k).unwrap()))
            .collect();
        assert_eq!(kept.len(), if which == Which::Iphone { 2 } else { 1 });
        assert!(p.src.join(skipped).is_file());
        // still so after the program was closed
        drop(j);
        let j = Job::open(&p.state()).unwrap().unwrap();
        assert_eq!(j.tally().skipped, 1);
    }
}

#[test]
fn a_photo_repaired_later_obeys_the_choice_too() {
    let p = Place::new("later");
    p.put("a.heic", &samsung(1));
    p.put("b.HEIC", &still(2));
    let j = p.job(Plan {
        which: Which::Iphone,
        ..Plan::default()
    });
    p.put("b.MOV", &movie(2));
    assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 0);
    assert_eq!((j.tally().skipped, j.tally().pending), (1, 1));
}

#[test]
fn makers_are_named_only_if_the_photo_does() {
    let clip = Clip {
        id: None,
        still: None,
        qt: false,
        ..Clip::default()
    }
    .build();
    let google = |e: Option<&[u8]>| {
        let mut d = jpeg(e, Some(&motion_xmp("image/jpeg", clip.len(), 5)), false);
        d.extend(&clip);
        d
    };
    let p = Place::new("makers");
    p.put("1.jpg", &google(Some(&exif("Xiaomi", None))));
    p.put("2.jpg", &google(Some(&exif("Xiaomi", None))));
    p.put("3.jpg", &google(None));
    let f = p.look();
    let t = f.tally();
    let want = [(String::new(), 1), ("Xiaomi".to_string(), 2)];
    assert_eq!(t.makers, BTreeMap::from(want));
    let r = f.skips(&all(), 0, 9).rows;
    assert_eq!((r.len(), r[0].why, &*r[0].maker), (3, "coming", "Xiaomi"));
}

// ---- beside the originals ----

#[test]
fn beside_originals_nothing_is_replaced_and_pairs_share_a_name() {
    let p = Place::new("beside");
    p.put("d/a.heic", &samsung(1));
    live(&p, "d/b", 2);
    // Somebody else's files under exactly these names. For "a" only one half is taken: the pair moves on together.
    p.put("d/a-照样.MOV", b"mine");
    p.put("d/b-照样.HEIC", b"mine, too");
    // two originals that want one name
    p.put("d/a.jpg", &samsung_jpeg(3, &[]));
    let before = tree(&p.src);
    let j = p.job(beside());
    assert_eq!(j.tally().total, 3);
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let after = tree(&p.src);
    for (k, v) in &before {
        assert!(k == Path::new("d") || after.get(k) == Some(v), "{k:?}");
    }
    let new: Vec<String> = after
        .keys()
        .filter(|k| !before.contains_key(*k))
        .map(|k| k.to_string_lossy().replace('\\', "/"))
        .collect();
    // no notes, no folder, nothing hidden
    let mut iphone: Vec<&String> = new.iter().filter(|n| n.starts_with("d/a-照样 (")).collect();
    assert_eq!((new.len(), iphone.len()), (5, 4), "{new:?}");
    iphone.sort();
    for pair in iphone.chunks(2) {
        let stem = |s: &str| s.rsplit_once('.').unwrap().0.to_string();
        assert_eq!(stem(pair[0]), stem(pair[1]), "{new:?}");
    }
    assert!(new.contains(&"d/b-照样 (2).heic".to_string()), "{new:?}");
    assert!(!p.out().exists() && !Path::new(books::RESULTS).exists());

    // looked at again: results are neither converted back nor counted as something else
    let f = p.look();
    let (t, c) = (f.tally(), &f.counts);
    assert_eq!((t.from_samsung, t.from_iphone, c.made), (2, 1, 7));
    // converted again: the results are recognised
    let j = p.job(beside());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert_eq!((j.tally().done, j.tally().known), (3, 3));
    assert_eq!(tree(&p.src).len(), after.len());
    // chosen by itself, a result is an ordinary photo
    let f = look(&[p.src.join("d/b-照样 (2).heic")]);
    assert_eq!(f.tally().total, 1);
}

#[test]
fn beside_originals_a_killed_run_goes_on() {
    let p = Place::new("beside-kill");
    for i in 0..4 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let j = p.job(beside());
    let c = Control::default();
    c.stop();
    assert_eq!(j.run(&c, &mut |_| {}), Stop::Paused);
    drop(j);
    // what a kill leaves: a temporary file, begun and not finished
    let line = "{\"t\":\"begin\",\"i\":0,\"n\":\"0-照样\",\"d\":0,\"fresh\":true}\n";
    let mut t = fs::read(p.state().join("batch.jsonl")).unwrap();
    t.extend(line.as_bytes());
    fs::write(p.state().join("batch.jsonl"), t).unwrap();
    p.put(".stillmoves-1-1.part", b"half");
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!(j.plan(), beside());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert_eq!((j.tally().done, j.tally().known), (4, 0));
    assert_eq!(p.originals().len(), 12);
    assert!(!p.src.join(".stillmoves-1-1.part").exists());
    // the rest can still go into a folder
    p.put("x.heic", &samsung(9));
    let j = p.job(beside());
    j.set_dest(&p.out()).unwrap();
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert!(p.files(&p.out()).len() >= 2);
}

// ---- originals ----

#[test]
fn nobody_asked_so_nothing_moves() {
    let p = Place::new("asked");
    p.put("a.heic", &samsung(1));
    live(&p, "b", 2);
    let before = tree(&p.src);
    for plan in [Plan::default(), beside(), library()] {
        let j = p.job(plan);
        let bin = Bin::new(&p);
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        assert!(bin.names().is_empty() && j.tally().stayed == 0);
        assert!(j.stays(&all(), 0, 9).rows.is_empty());
        for (k, v) in &before {
            assert_eq!(tree(&p.src).get(k), Some(v));
        }
    }
}

#[test]
fn only_checked_complete_and_unchanged_ones_go() {
    let p = Place::new("move");
    p.put("old.heic", &samsung(1));
    let j = p.job(Plan::default());
    work(&j, &Shelf::default(), &Bin::new(&p));
    drop(j);
    // now a batch with one of everything
    p.put("good.heic", &samsung(2));
    live(&p, "pair", 3);
    p.put("sound.jpg", &lossy(4));
    p.put("changed.heic", &samsung(5));
    let mut cut = samsung(6);
    cut.truncate(cut.len() - 40);
    p.put("cut.heic", &cut);
    // two photos with one movie
    p.put("s1.HEIC", &still(7));
    let mut twin = still(7);
    twin.extend([0, 0, 0, 8, b'f', b'r', b'e', b'e']);
    p.put("s2.HEIC", &twin);
    p.put("s1.MOV", &movie(7));
    p.put("plain.jpg", &plain(8));
    let j = p.job(trash());
    let m = j.tally().movable;
    // changed after the look, and after converting
    let mut bin = Bin::new(&p);
    let c = p.src.join("changed.heic");
    let once = AtomicBool::new(false);
    bin.asked = Some(Box::new(move |_| {
        if !once.swap(true, Ordering::SeqCst) {
            write(&c, b"edited meanwhile");
        }
    }));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(bin.names(), ["good.heic", "pair.HEIC", "pair.MOV"]);
    let w = why(&j);
    let has = |n: &str, r: &str| assert_eq!(w.get(n).map(String::as_str), Some(r), "{n} {w:?}");
    has("old.heic", "known");
    has("sound.jpg", "lost");
    has("changed.heic", "changed");
    has("s1.HEIC", "shared");
    has("s2.HEIC", "shared");
    let t = j.tally();
    assert_eq!((t.moved, t.stayed, t.to_move), (2, 5, 0), "{t:?}");
    assert_eq!(t.moved + t.stayed, t.done);
    assert!(m >= t.moved);
    assert!(j.closed());
    for n in [
        "old.heic",
        "sound.jpg",
        "changed.heic",
        "cut.heic",
        "s1.HEIC",
        "s2.HEIC",
        "s1.MOV",
        "plain.jpg",
    ] {
        assert!(p.src.join(n).is_file(), "{n}");
    }
    // the same after closing and opening
    drop(j);
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!(j.tally(), t);
}

#[test]
fn a_result_that_cannot_be_read_back_keeps_its_original() {
    let p = Place::new("unread");
    p.put("a.heic", &samsung(1));
    live(&p, "b", 2);
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    let out = p.out();
    // one byte of each new file turns after converting, size and date stay
    bin.asked = Some(Box::new(move |_| {
        for n in ["a.MOV", "b.heic"] {
            let f = out.join(n);
            let mut d = fs::read(&f).unwrap();
            let i = d.len() / 2;
            d[i] = 0x5a;
            d[i + 1] = 0xa5;
            fs::write(&f, d).unwrap();
        }
    }));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert!(bin.names().is_empty());
    assert_eq!(p.originals(), ["a.heic", "b.HEIC", "b.MOV"]);
    assert_eq!(
        j.tally().stay_by,
        BTreeMap::from([("unread".to_string(), 2)])
    );
}

#[test]
fn changed_since_the_look_means_it_stays() {
    let p = Place::new("stamp");
    p.put("a.heic", &samsung(1));
    live(&p, "b", 2);
    let j = p.job(trash());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    // same content, another date; and only the movie of the pair
    let touch = |n: &str| {
        let f = fs::File::options().write(true).open(p.src.join(n)).unwrap();
        f.set_modified(std::time::SystemTime::now()).unwrap();
    };
    touch("a.heic");
    touch("b.HEIC");
    let before = tree(&p.src);
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    // the movie did not even leave for a moment
    assert!(bin.names().is_empty());
    assert_eq!(tree(&p.src), before);
    assert_eq!(
        j.tally().stay_by,
        BTreeMap::from([("changed".to_string(), 2)])
    );
}

#[test]
fn without_a_trash_nothing_moves() {
    let p = Place::new("none");
    p.put("a.heic", &samsung(1));
    live(&p, "b", 2);
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    bin.none = true;
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.originals(), ["a.heic", "b.HEIC", "b.MOV"]);
    assert_eq!(
        j.tally().stay_by,
        BTreeMap::from([("no_trash".to_string(), 2)])
    );
    assert!(j.closed());

    // a disk that says so only when it is tried
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    (bin.refuses, bin.says) = ("", NO_TRASH);
    fs::remove_dir_all(p.out()).unwrap();
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.originals(), ["a.heic", "b.HEIC", "b.MOV"]);
    assert_eq!(j.tally().stay_by.get("no_trash"), Some(&2));
}

#[test]
fn both_halves_or_none() {
    // the photo is refused after the movie has gone: the movie comes back
    let p = Place::new("half");
    live(&p, "b", 2);
    let before = tree(&p.src);
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    bin.refuses = ".HEIC";
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(tree(&p.src), before);
    assert_eq!(
        j.tally().stay_by,
        BTreeMap::from([("refused".to_string(), 1)])
    );
    drop(j);

    // it cannot be put back: then it is said, with the file that is still there
    let p = Place::new("half2");
    live(&p, "b", 2);
    let j = p.job(trash());
    let bin = tear(&p, "b.HEIC", None);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.originals(), ["b.HEIC"]);
    let r = &j.stays(&all(), 0, 9).rows[0];
    assert_eq!(r.why, "split");
    assert_eq!(
        PathBuf::from(&r.detail).canonicalize().unwrap(), // Windows writes the same path in two ways
        p.src.canonicalize().unwrap().join("b.HEIC")
    );
    assert_eq!(j.tally().moved, 0);

    // somebody put another file in the movie's place meanwhile: it is not overwritten
    let p = Place::new("half3");
    live(&p, "b", 2);
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    bin.refuses = ".HEIC";
    bin.after = Some(Box::new(|f| fs::write(f, b"new here").unwrap()));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(fs::read(p.src.join("b.MOV")).unwrap(), b"new here");
    assert_eq!(j.tally().stay_by.get("split"), Some(&1));
}

/// The movie of the only pair is in the trash and the photo is not, and it is said which is where.
fn torn(j: &Job) {
    let r = &j.stays(&all(), 0, 9).rows[0];
    assert!(r.why == "split" && r.detail.ends_with("b.HEIC"), "{r:?}");
    assert!(!r.detail.contains("b.MOV") && r.went.len() == 1, "{r:?}");
    assert!(r.went[0].ends_with("b.MOV"), "{r:?}");
}

#[test]
fn killed_while_moving() {
    // after the movie, before the photo: it may have gone and be back again, so it stays, and both are named
    let p = Place::new("kill1");
    live(&p, "b", 2);
    let j = p.job(trash());
    let bin = tear(&p, "b.HEIC", Some(p.freeze()));
    work(&j, &Shelf::default(), &bin);
    drop(j);
    assert_eq!(p.originals(), ["b.HEIC"]);
    let j = p.thawed();
    assert!(!j.closed());
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert!(bin.names().is_empty() && j.closed());
    torn(&j);

    // the user does not go on with it: the same is said
    let p = Place::new("kill1b");
    live(&p, "b", 2);
    p.put("c.heic", &samsung(3));
    let j = p.job(trash());
    let bin = tear(&p, "b.HEIC", Some(p.freeze()));
    work(&j, &Shelf::default(), &bin);
    // as if killed right there: the next one was not touched yet
    p.put("c.heic", &samsung(3));
    drop(j);
    let j = p.thawed();
    let bin = Bin::new(&p);
    j.hold(true).unwrap();
    assert!(j.settle(&bin) && bin.names().is_empty());
    assert_eq!(p.originals(), ["b.HEIC", "c.heic"]);
    torn(&j);

    // killed before anything had gone: whole, so it stays, whether the user gives up or goes on
    for on in [false, true] {
        let p = Place::new("kill1c");
        live(&p, "b", 2);
        let j = p.job(trash());
        let mut bin = Bin::new(&p);
        // nothing goes, so that everything is as it was at that moment
        (bin.before, bin.refuses) = (Some(p.freeze()), "b.MOV");
        j.work(&Control::default(), &Shelf::default(), &bin, &mut |_, _| {});
        drop(j);
        let j = p.thawed();
        let bin = Bin::new(&p);
        if on {
            j.work(&Control::default(), &Shelf::default(), &bin, &mut |_, _| {});
        } else {
            j.hold(true).unwrap();
            j.settle(&bin);
        }
        assert_eq!(p.originals(), ["b.HEIC", "b.MOV"]);
        let t = j.tally();
        assert_eq!((t.moved, t.stay_by.get("unclear")), (0, Some(&1)));
        assert!(bin.names().is_empty() && j.closed());
    }

    // after both, before that was written down: it counts, and nothing is moved again
    let p = Place::new("kill2");
    live(&p, "b", 2);
    let j = p.job(trash());
    let bin = Bin::new(&p);
    work(&j, &Shelf::default(), &bin);
    drop(j);
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, &text[..text.find("{\"t\":\"moved\"").unwrap()]).unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!(j.tally().to_move, 1);
    // that disk has no trash any more, which no longer matters
    let mut bin = Bin::new(&p);
    bin.none = true;
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!((j.tally().moved, bin.names().len()), (1, 0));

    // killed before the movie went, and then it goes after all: whatever is there then has not been touched
    let p = Place::new("kill3");
    live(&p, "b", 2);
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    bin.before = Some(p.freeze());
    bin.refuses = "";
    work(&j, &Shelf::default(), &bin);
    drop(j);
    let j = p.thawed();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert!(bin.names().is_empty());
    assert_eq!(
        (j.tally().moved, j.tally().stay_by.get("unclear")),
        (0, Some(&1))
    );

    // killed in between, and the other half is not the same file any more: the user may have edited it, or it went
    // and something else is there now. Nobody can say, so that is said, and nothing is moved
    let p = Place::new("kill4");
    live(&p, "b", 2);
    let j = p.job(trash());
    let bin = tear(&p, "b.HEIC", Some(p.freeze()));
    work(&j, &Shelf::default(), &bin);
    drop(j);
    p.put("b.HEIC", b"edited");
    let j = p.thawed();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
    assert!(bin.names().is_empty());
    assert_eq!(j.tally().vanished, 1);
    assert!(j.stays(&all(), 0, 9).rows[0].detail.ends_with("b.HEIC"));
}

#[test]
fn pause_give_up_and_an_unplugged_disk() {
    let p = Place::new("pause");
    for i in 0..4 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let j = p.job(trash());
    let c = std::sync::Arc::new(Control::default());
    let mut bin = Bin::new(&p);
    let stop = c.clone();
    bin.after = Some(Box::new(move |_| stop.stop()));
    assert_eq!(
        j.work(&c, &Shelf::default(), &bin, &mut |_, _| {}),
        Stop::Paused
    );
    let t = j.tally();
    assert_eq!(
        (t.moved, t.to_move, t.stay_by.get("waiting")),
        (1, 3, Some(&3))
    );
    assert!(!j.closed());
    drop(j);
    // the folder with the originals is away: nobody concludes that they are in the trash
    let j = Job::open(&p.state()).unwrap().unwrap();
    let away = p.top.join("away");
    fs::rename(&p.src, &away).unwrap();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::SourceGone);
    assert_eq!((j.tally().moved, j.tally().to_move), (1, 3));
    fs::rename(&away, &p.src).unwrap();
    // the user has had enough: the others stay for good, until they say otherwise
    j.hold(true).unwrap();
    assert!(j.closed());
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert!(bin.names().is_empty());
    assert_eq!(j.tally().stay_by.get("stopped"), Some(&3));
    j.take().unwrap();
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!((j.tally().moved, bin.names().len()), (4, 3));
}

/// "Stop here" holds: what is tried again afterwards is converted, and its original stays like the others.
#[test]
fn after_stopping_here_nothing_moves_when_tried_again() {
    let p = Place::new("ended");
    for i in 0..4 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    for i in [8, 9] {
        let s = samsung(i);
        p.put(&format!("{i}.heic"), &s[..s.len() * 2 / 3]);
    }
    let j = p.job(trash());
    let c = std::sync::Arc::new(Control::default());
    let mut bin = Bin::new(&p);
    let stop = c.clone();
    bin.after = Some(Box::new(move |_| stop.stop()));
    j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
    assert_eq!(
        (j.tally().moved, j.tally().to_move, j.ended()),
        (1, 3, false)
    );
    j.hold(true).unwrap();
    assert!(j.ended());

    let bin = Bin::new(&p);
    let again = |j: &Job| j.retry(&all(), &Control::default()).unwrap();
    p.put("8.heic", &samsung(8));
    assert_eq!(again(&j), 1);
    // paused at once, and what is tried next is still broken: that does not undo it either
    let c = Control::default();
    c.stop();
    j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
    assert_eq!((again(&j), j.ended(), j.tally().pending), (0, true, 1));
    drop(j);
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!((j.ended(), j.tally().pending), (true, 1));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    p.put("9.heic", &samsung(9));
    assert_eq!(again(&j), 1);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    let t = j.tally();
    assert_eq!((t.done, t.failed, t.moved, t.to_move), (6, 0, 1, 0));
    assert_eq!(t.stay_by.get("stopped"), Some(&5));
    assert_eq!((bin.names().len(), p.originals().len()), (0, 5));
    // only if they say so
    j.take().unwrap();
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!((j.tally().moved, j.ended()), (6, false));
}

/// Tries the only broken one again, and pauses while Photos is taking it: nothing is left to do then.
fn paused_at_the_very_end(j: &Job, p: &Place, bin: &Bin) {
    p.put("8.heic", &samsung(8));
    assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 1);
    let c = std::sync::Arc::new(Control::default());
    let stop = c.clone();
    let shelf = Shelf {
        during: Some(Box::new(move |_| stop.stop())),
        ..Shelf::default()
    };
    assert_eq!(j.work(&c, &shelf, bin, &mut |_, _| {}), Stop::Paused);
    assert_eq!((shelf.names().len(), j.tally().pending), (1, 0));
}

/// Going on after a pause is not a word about the originals: once stopped here, they stay until the user asks for
/// the rest.
#[test]
fn going_on_does_not_undo_that_the_user_stopped_here() {
    for (again, early) in [(false, false), (true, false), (false, true), (true, true)] {
        let p = Place::new(&format!("goes-on-{again}-{early}"));
        for i in 0..3 {
            p.put(&format!("{i}.heic"), &samsung(i));
        }
        let s = samsung(8);
        p.put("8.heic", &s[..s.len() * 2 / 3]);
        let mut j = p.job(Plan {
            trash: true,
            ..library()
        });
        let (c, bin) = (Control::default(), Bin::new(&p));
        if early {
            // stopped before anything was converted
            c.stop();
            j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
        } else {
            // everything is in Photos, and the first original was about to move
            j.run(&c, &mut |_| {});
            j.hand_over(&c, &Shelf::default(), &mut |_| {});
            assert_eq!(j.tally().to_move, 3);
        }
        j.hold(true).unwrap();
        paused_at_the_very_end(&j, &p, &bin);
        if again {
            drop(j);
            j = Job::open(&p.state()).unwrap().unwrap();
        }
        let left = if early { 3 } else { 0 };
        for _ in 0..2 {
            j.go_on().unwrap();
            assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
            assert_eq!((j.ended(), j.tally().left), (true, left));
            assert_eq!((bin.names().len(), p.originals().len()), (0, 4));
        }
        // only this undoes it
        j.take().unwrap();
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        assert_eq!(
            (bin.names().len(), j.tally().moved, j.ended()),
            (4, 4, false)
        );
    }
}

/// Paused, one tried again, and paused once more when that one was done: going on means the others too.
#[test]
fn going_on_takes_what_had_to_wait_for_those_tried_again() {
    let p = Place::new("waited");
    for i in 0..3 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let s = samsung(8);
    p.put("8.heic", &s[..s.len() * 2 / 3]);
    let j = p.job(library());
    let (c, bin) = (Control::default(), Bin::new(&p));
    c.stop();
    j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
    paused_at_the_very_end(&j, &p, &bin);
    assert_eq!((j.ended(), j.tally().left), (false, 3));
    j.go_on().unwrap();
    assert_eq!(j.tally().pending, 3);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!((j.tally().done, j.tally().left), (4, 0));
    // and nothing is taken early while there is still something to do
    let p = Place::new("waits");
    for i in 0..3 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    p.put("8.heic", &s[..s.len() * 2 / 3]);
    let j = p.job(trash());
    j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
    p.put("8.heic", &samsung(8));
    assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 1);
    j.go_on().unwrap();
    assert_eq!((j.tally().pending, j.tally().left), (1, 3));
}

#[test]
fn stopped_while_converting_nothing_has_moved_yet() {
    let p = Place::new("early");
    for i in 0..30 {
        p.put(&format!("{i:02}.heic"), &samsung(i));
    }
    let j = p.job(trash());
    let c = Control::default();
    let bin = Bin::new(&p);
    c.stop();
    assert_eq!(
        j.work(&c, &Shelf::default(), &bin, &mut |_, _| {}),
        Stop::Paused
    );
    assert_eq!(p.originals().len(), 30);
    c.clear();
    assert_eq!(
        j.work(&c, &Shelf::default(), &bin, &mut |_, _| {}),
        Stop::Finished
    );
    assert_eq!((bin.names().len(), j.tally().moved), (30, 30));
}

// ---- Photos ----

#[test]
fn into_photos_and_nothing_left_behind() {
    let p = Place::new("lib");
    p.put("d/a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let j = p.job(Plan {
        trash: true,
        ..library()
    });
    let shelf = Shelf::default();
    // originals go after Photos has everything
    let mut bin = Bin::new(&p);
    let out = p.out();
    bin.before = Some(Box::new(move |_| assert!(out.exists())));
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!(shelf.names(), ["a.HEIC", "b.HEIC"]);
    assert!(
        shelf
            .got
            .lock()
            .unwrap()
            .iter()
            .all(|x| x.1.as_deref() == Some("照样"))
    );
    assert!(!p.out().exists(), "{:?}", p.files(&p.out()));
    let t = j.tally();
    assert_eq!((t.imported, t.moved, t.not_in_photos), (2, 2, 0));
    assert!(j.closed() && j.dests().iter().all(|d| !d.exists()));
    drop(j);

    // again, with one new photo: the old ones are not added a second time, and their originals stay
    for i in 0..3 {
        p.put(&format!("again{i}.heic"), &samsung(i + 1));
    }
    let j = p.job(Plan {
        trash: true,
        ..library()
    });
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!(shelf.names(), ["a.HEIC", "again2.HEIC", "b.HEIC"]);
    assert_eq!(bin.names(), ["again2.heic"]);
    assert_eq!(j.tally().stay_by.get("photos_before"), Some(&2));
    assert_eq!(j.tally().photos_before, 2);
    assert!(!p.out().exists());
}

#[test]
fn what_is_for_samsung_stays_in_the_folder_and_so_does_what_was_there() {
    let p = Place::new("lib-mix");
    p.put("old.heic", &samsung(1));
    let j = p.job(Plan::default());
    work(&j, &Shelf::default(), &Bin::new(&p));
    drop(j);
    p.put("new.heic", &samsung(2));
    live(&p, "s", 3);
    let j = p.job(library());
    let shelf = Shelf::default();
    assert_eq!(work(&j, &shelf, &Bin::new(&p)), Stop::Finished);
    // the folder batch from before wanted its files there
    assert_eq!(p.files(&p.out()), ["old.HEIC", "old.MOV", "s.heic"]);
    assert_eq!(shelf.names(), ["new.HEIC", "old.HEIC"]);
    assert_eq!(j.dests(), [p.out()]);
}

#[test]
fn photos_says_no() {
    // to one of them
    let p = Place::new("lib-no");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let plan = Plan {
        trash: true,
        ..library()
    };
    let j = p.job(plan.clone());
    let mut shelf = Shelf {
        refuses: "b",
        ..Shelf::default()
    };
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!(p.files(&p.out()), ["b.HEIC", "b.MOV"]);
    assert_eq!(bin.names(), ["a.heic"]);
    let t = j.tally();
    assert_eq!(
        (t.not_in_photos, t.moved, t.stay_by.get("not_in_photos")),
        (1, 1, Some(&1))
    );
    assert!(!j.closed());
    // and later yes
    shelf.refuses = "";
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!(
        (j.tally().moved, j.closed(), p.out().exists()),
        (2, true, false)
    );
    drop(j);

    // to everything
    let p = Place::new("lib-denied");
    p.put("a.heic", &samsung(1));
    let j = p.job(plan);
    let shelf = Shelf::default();
    shelf.closed.store(true, Ordering::SeqCst);
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &shelf, &bin), Stop::PhotosDenied);
    assert!(bin.names().is_empty() && !j.closed());
    assert_eq!(p.files(&p.out()), ["a.HEIC", "a.MOV"]);
    // then the folder will do
    j.keep_in_folder().unwrap();
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!((bin.names().len(), p.files(&p.out()).len()), (1, 2));
}

#[test]
fn killed_while_photos_was_taking_one() {
    let p = Place::new("lib-kill");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let j = p.job(Plan {
        trash: true,
        ..library()
    });
    let shelf = Shelf {
        // everything as it is while Photos has the first one in its hands
        during: Some(p.freeze()),
        refuses: "x",
        ..Shelf::default()
    };
    let c = Control::default();
    // the files have to be as they were, too: nothing is cleared or moved in this run
    let mut bin = Bin::new(&p);
    bin.none = true;
    let copy = p.top.join("copy");
    j.run(&c, &mut |_| {});
    copy_all(&p.out(), &copy);
    j.work(&c, &shelf, &bin, &mut |_, _| {});
    drop(j);
    let _ = fs::remove_dir_all(p.out());
    fs::rename(&copy, p.out()).unwrap();

    let j = p.thawed();
    let t = j.tally();
    assert_eq!((t.unsure, t.unsure_name.as_deref()), (1, Some("a")));
    let shelf = Shelf::default();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    // not offered again, files and original kept, and the reason is given
    assert_eq!(shelf.names(), ["b.HEIC"]);
    assert_eq!(bin.names(), ["b.heic"]);
    assert_eq!(p.files(&p.out()), ["a.HEIC", "a.MOV"]);
    assert_eq!(why(&j).get("a.heic").map(String::as_str), Some("unsure"));
}

fn copy_all(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for e in fs::read_dir(from).unwrap() {
        let p = e.unwrap().path();
        if p.is_file() {
            fs::copy(&p, to.join(p.file_name().unwrap())).unwrap();
        }
    }
}

#[test]
fn photos_has_it_but_the_program_died_before_moving_and_clearing() {
    let p = Place::new("lib-late");
    p.put("a.heic", &samsung(1));
    let j = p.job(Plan {
        trash: true,
        ..library()
    });
    j.run(&Control::default(), &mut |_| {});
    let shelf = Shelf::default();
    let h = j.hand_over(&Control::default(), &shelf, &mut |_| {});
    assert_eq!((h.done, h.refused, h.error), (1, 0, None));
    drop(j);
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert!(!j.closed());
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!((shelf.names().len(), bin.names().len()), (1, 1));
    assert!(!p.out().exists());
}

// ---- 1.0 ----

/// A journal as 1.0 wrote it: version 2, without anything that is new since.
fn as_1_0(state: &Path) {
    let p = state.join("batch.jsonl");
    let text = fs::read_to_string(&p).unwrap();
    let mut out = String::new();
    for l in text.lines() {
        let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
        let o = v.as_object_mut().unwrap();
        if o["t"] == "job" {
            o["v"] = 2.into();
            assert!(o.remove("plan").is_some());
            o["counts"].as_object_mut().unwrap().remove("made").unwrap();
        }
        if let Some(e) = o.get_mut("e") {
            for k in ["shared", "asked", "cleared", "fate"] {
                assert!(e.as_object_mut().unwrap().remove(k).is_some());
            }
        }
        out.push_str(&serde_json::to_string(&v).unwrap());
        out.push('\n');
    }
    fs::write(p, out).unwrap();
}

#[test]
fn a_batch_of_1_0_goes_on_as_1_0_would() {
    let p = Place::new("v2");
    p.put("a.heic", &samsung(1));
    live(&p, "b", 2);
    let before = tree(&p.src);
    drop(p.job(Plan::default()));
    as_1_0(&p.state());
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!(j.plan(), Plan::default());
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.files(&p.out()), ["a.HEIC", "a.MOV", "b.heic"]);
    assert_eq!(tree(&p.src), before);
    assert!(bin.names().is_empty() && j.closed());
    drop(j);
    assert_eq!(Job::open(&p.state()).unwrap().unwrap().tally().done, 2);
    // a version nobody knows yet is not opened, and not destroyed either
    let f = p.state().join("batch.jsonl");
    let t = fs::read_to_string(&f)
        .unwrap()
        .replacen("\"v\":2", "\"v\":4", 1);
    fs::write(&f, &t).unwrap();
    assert!(Job::open(&p.state()).unwrap().is_none());
    assert_eq!(fs::read_to_string(&f).unwrap(), t);
}

#[test]
fn gone_without_a_trace_stops_everything() {
    // whether the system calls it a success or an error: the file is not where it was, nor where it should be
    for tells in [true, false] {
        let p = Place::new("gone");
        for i in 0..4 {
            p.put(&format!("{i}.heic"), &samsung(i));
        }
        let j = p.job(trash());
        let mut bin = Bin::new(&p);
        (bin.eats, bin.tells) = ("1.heic", true);
        bin.after = None;
        if !tells {
            // everything else still says where it went
            bin.eats = "-";
            bin.before = Some(Box::new(|f| {
                if name(f) == "1.heic" {
                    fs::remove_file(f).unwrap();
                }
            }));
            (bin.refuses, bin.says) = ("1.heic", "0x80004005");
        }
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
        // the next ones were not touched
        assert_eq!(p.originals(), ["2.heic", "3.heic"]);
        let t = j.tally();
        assert_eq!((t.moved, t.stay_by.get("vanished")), (1, Some(&1)));
        // it is not counted among those that are still there
        assert_eq!((t.vanished, t.stayed), (1, 2));
        let r = &j.stays(&all(), 0, 9).rows;
        let r = r.iter().find(|r| r.why == "vanished").unwrap();
        assert!(r.detail.ends_with("1.heic"), "{}", r.detail);
        assert!(r.made.len() == 2 && r.made.iter().all(|f| Path::new(f).is_file()));
        drop(j);
        // nor later, however often the user goes on, also after a restart
        let j = Job::open(&p.state()).unwrap().unwrap();
        assert!(!j.closed());
        let bin = Bin::new(&p);
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
        j.settle(&bin);
        j.hold(true).unwrap();
        j.take().unwrap();
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
        assert!(bin.names().is_empty());
        assert_eq!(j.tally().stay_by.get("vanished"), Some(&1));
    }

    // killed right after a file went and before anybody had looked where it is: nobody knows, so it is not claimed
    let p = Place::new("gone2");
    live(&p, "b", 2);
    p.put("c.heic", &samsung(3));
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    let freeze = p.freeze();
    bin.after = Some(Box::new(move |f| {
        if name(f) == "b.MOV" {
            freeze(f);
        }
    }));
    bin.refuses = ".heic";
    let dir = bin.dir.clone();
    bin.before = Some(Box::new(move |f| {
        if name(f) == "b.HEIC" {
            fs::remove_dir_all(&dir).unwrap();
            fs::create_dir_all(&dir).unwrap();
            panic!("killed");
        }
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        work(&j, &Shelf::default(), &bin)
    }));
    drop(j);
    let j = p.thawed();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
    assert!(bin.names().is_empty());
    let r = &j.stays(&all(), 0, 9).rows[0];
    assert!(r.why == "vanished" && r.detail.ends_with("b.MOV"), "{r:?}");

    // the very last one: it is still told after a restart, until the user is done with it
    let p = Place::new("gone3");
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    bin.eats = "a.heic";
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
    assert!(!j.closed());
    j.hold(true).unwrap();
    assert!(j.closed());

    // the disk is pulled out in the middle: not lost, but nobody can tell whether it went, so it stays when it is back
    let p = Place::new("gone4");
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    let (from, to) = (p.src.clone(), p.top.join("pulled"));
    let away = to.clone();
    bin.before = Some(Box::new(move |_| fs::rename(&from, &to).unwrap()));
    (bin.refuses, bin.says) = ("a.heic", "gone");
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::SourceGone);
    fs::rename(&away, &p.src).unwrap();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert!(j.tally().moved == 0 && bin.names().is_empty());
    assert_eq!(said(&j), ("unclear".into(), 0));
}

/// Killed right after `last` went, before anybody noted where. The trash is emptied then.
fn killed_after(p: &Place, last: &'static str) -> Job {
    killed_with(p, last, trash())
}
fn killed_with(p: &Place, last: &'static str, plan: Plan) -> Job {
    let j = p.job(plan);
    let mut bin = Bin::new(p);
    bin.after = Some(Box::new({
        let freeze = p.freeze();
        move |f| {
            if name(f) == last {
                freeze(f);
                panic!("killed");
            }
        }
    }));
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        work(&j, &Shelf::default(), &bin)
    }));
    drop(j);
    p.thawed()
}

#[test]
fn a_cut_off_move_is_looked_at_before_anything_is_said() {
    // gone, and nobody knows where: found out by looking alone, and still known the next time
    let p = Place::new("check1");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let j = killed_after(&p, "a.heic");
    let t = j.tally();
    assert_eq!((t.vanished, t.cut, t.to_move), (0, 1, 2));
    j.check();
    let t = j.tally();
    assert_eq!((t.vanished, t.cut, t.to_move, t.moved), (1, 0, 1, 0));
    assert!(p.thawed().tally().vanished == 1 && !j.closed());
    assert_eq!(p.originals(), ["b.heic"]);

    // the movie is known to be in the trash and the photo is still there: nothing moves without the user
    let p = Place::new("check2");
    live(&p, "b", 2);
    let j = p.job(trash());
    let bin = tear(&p, "b.HEIC", Some(p.freeze()));
    work(&j, &Shelf::default(), &bin);
    drop(j);
    let j = p.thawed();
    j.check();
    let t = j.tally();
    assert_eq!((t.vanished, t.cut, t.to_move), (0, 1, 1));
    assert_eq!(p.originals(), ["b.HEIC"]);

    // its disk is away: that says nothing yet
    let p = Place::new("check3");
    p.put("a.heic", &samsung(1));
    let j = killed_after(&p, "a.heic");
    let away = p.top.join("away");
    fs::rename(&p.src, &away).unwrap();
    j.check();
    assert_eq!((j.tally().vanished, j.tally().cut), (0, 1));
    fs::rename(&away, &p.src).unwrap();
    j.check();
    assert_eq!((j.tally().vanished, j.tally().cut), (1, 0));

    // both went and both were noted, only the last line is missing
    let p = Place::new("check4");
    live(&p, "b", 2);
    let j = p.job(trash());
    work(&j, &Shelf::default(), &Bin::new(&p));
    drop(j);
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, &text[..text.find("{\"t\":\"moved\"").unwrap()]).unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    j.check();
    assert_eq!((j.tally().moved, j.tally().cut, j.closed()), (1, 0, true));
}

#[test]
fn letting_go_of_a_batch_says_what_nobody_knew() {
    // gone without a note
    let p = Place::new("let1");
    p.put("a.heic", &samsung(1));
    let j = killed_after(&p, "a.heic");
    assert_eq!(j.let_go(&Bin::new(&p)), Some(false));
    assert_eq!(j.tally().vanished, 1);
    // the second time it is no news
    assert_eq!(j.let_go(&Bin::new(&p)), Some(true));

    // the photo does not follow its movie
    let p = Place::new("let2");
    live(&p, "b", 2);
    let j = p.job(trash());
    work(&j, &Shelf::default(), &tear(&p, "b.HEIC", Some(p.freeze())));
    drop(j);
    let j = p.thawed();
    let bin = Bin::new(&p);
    assert_eq!(j.let_go(&bin), Some(false));
    assert!(bin.names().is_empty());
    torn(&j);

    // the disk is away, and nobody will come back to it: not counted as kept
    let p = Place::new("let3");
    p.put("a.heic", &samsung(1));
    let j = killed_after(&p, "a.heic");
    fs::rename(&p.src, p.top.join("away")).unwrap();
    assert_eq!(j.let_go(&Bin::new(&p)), Some(false));
    assert_eq!((j.tally().vanished, j.tally().stayed), (1, 0));

    // nothing was going on
    let p = Place::new("let4");
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    let bin = Bin::new(&p);
    assert!(j.let_go(&bin) == Some(true) && bin.names().is_empty());
}

#[test]
fn a_full_bin_pushes_nothing_out() {
    let p = Place::new("full");
    live(&p, "b", 2);
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    // the photo or the movie alone would fit, but not both
    let (a, m, s) = (samsung(1).len(), movie(2).len(), still(2).len());
    bin.limit = (a + m.max(s)) as u64;
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(bin.names(), ["a.heic"]);
    assert_eq!(p.originals(), ["b.HEIC", "b.MOV"]);
    assert_eq!(j.tally().stay_by.get("bin_full"), Some(&1));
    drop(j);

    let p = Place::new("off");
    live(&p, "b", 2);
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    bin.off = true;
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(p.originals(), ["b.HEIC", "b.MOV"]);
    assert_eq!(j.tally().stay_by.get("bin_off"), Some(&1));
}

#[test]
fn if_one_path_is_too_long_neither_is_moved() {
    for long in ["b.HEIC", "b.MOV"] {
        let p = Place::new("long");
        live(&p, "b", 2);
        p.put("a.heic", &samsung(1));
        let j = p.job(trash());
        let mut bin = Bin::new(&p);
        bin.long = long;
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        assert_eq!(bin.names(), ["a.heic"]);
        assert_eq!(p.originals(), ["b.HEIC", "b.MOV"]);
        assert_eq!(why(&j).get("b.HEIC").map(String::as_str), Some("path_long"));
    }
}

/// The trash may remember how full it is, but not from one run to the next: a lot can happen in between.
#[test]
fn the_trash_is_told_when_moving_begins() {
    let p = Place::new("begin");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    let c = std::sync::Arc::new(Control::default());
    let stop = c.clone();
    bin.after = Some(Box::new(move |_| stop.stop()));
    let begun = |b: &Bin| b.begun.load(std::sync::atomic::Ordering::SeqCst);
    let said = j.work(&c, &Shelf::default(), &bin, &mut |_, _| {});
    assert_eq!((said, begun(&bin)), (Stop::Paused, 1));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!((bin.names().len(), begun(&bin)), (2, 2));
}

#[test]
fn a_renamed_folder_does_not_hold_up_the_rest() {
    let p = Place::new("renamed");
    p.put("1/a.heic", &samsung(1));
    p.put("2/b.heic", &samsung(2));
    p.put("3/c.heic", &samsung(3));
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    let (from, to) = (p.src.join("2"), p.src.join("other"));
    bin.after = Some(Box::new(move |f| {
        if name(f) == "a.heic" {
            fs::rename(&from, &to).unwrap();
        }
    }));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(bin.names(), ["a.heic", "c.heic"]);
    assert_eq!(j.tally().stay_by, BTreeMap::from([("gone".to_string(), 1)]));
    assert!(p.src.join("other/b.heic").is_file());
}

#[test]
fn one_of_two_disks_is_away() {
    let p = Place::new("disks");
    p.put("1/a.heic", &samsung(1));
    p.put("2/b.heic", &samsung(2));
    p.put("3/c.heic", &samsung(3));
    let f = look(&["1", "2", "3"].map(|d| p.src.join(d)));
    let source = f.source();
    let j = Job::begin_with(&p.state(), f, &source, &p.out(), trash()).unwrap();
    let mut bin = Bin::new(&p);
    let (from, to) = (p.src.join("2"), p.top.join("away"));
    let back = (to.clone(), from.clone());
    bin.after = Some(Box::new(move |f| {
        if name(f) == "a.heic" {
            fs::rename(&from, &to).unwrap();
        }
    }));
    // the others are done, and that one waits
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::SourceGone);
    assert_eq!(bin.names(), ["a.heic", "c.heic"]);
    assert_eq!(j.tally().stay_by.get("waiting"), Some(&1));
    fs::rename(back.0, back.1).unwrap();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!((j.tally().moved, bin.names()), (3, vec!["b.heic".into()]));
}

#[test]
fn full_beside_originals_then_somewhere_else() {
    let p = Place::new("elsewhere");
    for i in 0..3 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let plan = Plan {
        place: Where::Beside,
        suffix: "-照样".into(),
        ..Plan::default()
    };
    let j = p.job(plan);
    // one is done beside its original, then the user chooses a folder for the others
    let c = Control::default();
    c.stop();
    assert_eq!(
        j.work(&c, &Shelf::default(), &Bin::new(&p), &mut |_, _| {}),
        Stop::Paused
    );
    j.set_dest(&p.out()).unwrap();
    for again in [false, true] {
        let j = Job::open(&p.state()).unwrap().unwrap();
        assert_eq!(j.plan().place, Where::Folder, "{again}");
    }
    assert_eq!(work(&j, &Shelf::default(), &Bin::new(&p)), Stop::Finished);
    assert_eq!(j.dests(), [p.out()]);
    // names that fit the new place, and nothing beside originals
    let made = p.files(&p.out());
    assert!(made.iter().any(|n| n.ends_with("0.HEIC")), "{made:?}");
    assert!(!made.iter().any(|n| n.contains("照样")), "{made:?}");
    assert_eq!(p.originals(), ["0.heic", "1.heic", "2.heic"]);
}

#[test]
fn another_language_is_no_reason_for_a_second_copy() {
    let p = Place::new("language");
    p.put("a.heic", &samsung(1));
    let plan = |s: &str| Plan {
        place: Where::Beside,
        suffix: s.into(),
        ..Plan::default()
    };
    let j = p.job(plan("-照样"));
    assert_eq!(work(&j, &Shelf::default(), &Bin::new(&p)), Stop::Finished);
    let before = tree(&p.src);
    assert_eq!(before.len(), 3);
    drop(j);
    let j = p.job(plan("-stillmoves"));
    assert_eq!(work(&j, &Shelf::default(), &Bin::new(&p)), Stop::Finished);
    assert_eq!(tree(&p.src), before);
    assert_eq!((j.tally().done, j.tally().known), (1, 1));
}

/// Somebody's file has half of the name, so the result was named "(2)". Only half of a pair being there does not
/// mean that there is no "(2)".
#[test]
fn another_language_finds_a_numbered_result() {
    for taken in ["a-照样.MOV", "a-照样.HEIC"] {
        let p = Place::new("language-numbered");
        p.put("a.heic", &samsung(1));
        p.put(taken, b"somebody's");
        let plan = |s: &str| Plan {
            place: Where::Beside,
            suffix: s.into(),
            ..Plan::default()
        };
        let job = |s: &str| {
            let f = look(&[p.src.join("a.heic")]);
            let source = f.source();
            Job::begin_with(&p.state(), f, &source, &p.out(), plan(s)).unwrap()
        };
        let j = job("-照样");
        assert_eq!(work(&j, &Shelf::default(), &Bin::new(&p)), Stop::Finished);
        let before = tree(&p.src);
        assert_eq!(before.len(), 4, "{taken}");
        assert!(p.src.join("a-照样 (2).HEIC").is_file(), "{taken}");
        drop(j);
        let j = job("-stillmoves");
        assert_eq!(work(&j, &Shelf::default(), &Bin::new(&p)), Stop::Finished);
        assert_eq!(tree(&p.src), before, "{taken}");
        assert_eq!((j.tally().done, j.tally().known), (1, 1), "{taken}");
    }
}

/// Only Windows has trouble with these names.
#[test]
#[cfg(not(windows))]
fn a_dot_at_the_end_is_an_ordinary_name_here() {
    let p = Place::new("dots");
    p.put("1./a.heic", &samsung(1));
    p.put("1/a.heic", &samsung(2));
    p.put("2 /b.heic", &samsung(3));
    let j = p.job(trash());
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!((j.tally().done, bin.names().len()), (3, 3));
}

/// A folder in the network, as Windows writes it for itself: `\\?\UNC\server\…`. Files are opened that way, but
/// the user sees `\\server\…`, which other programs take as well.
#[test]
#[cfg(windows)]
fn network_names_are_shown_as_people_write_them() {
    let p = Place::new("network");
    p.put("a.heic", &samsung(1));
    live(&p, "b", 2);
    p.put("c.jpg", &lossy(3));
    p.put("d.heic", &samsung(4)[..3000]);
    // this computer as if it were another one; not every account may do that
    let local = p.src.to_string_lossy().replacen(':', "$", 1);
    let Ok(root) = fs::canonicalize(format!(r"\\localhost\{local}")) else {
        return println!("this account cannot reach its own disk through the network");
    };
    // as text: a path only starts with whole parts, and here the share belongs to the first one
    let text = root.to_string_lossy();
    assert!(text.starts_with(r"\\?\UNC\localhost\"), "{text}");
    let f = look(&[root]);
    let source = f.source();
    let j = Job::begin_with(&p.state(), f, &source, &p.out(), trash()).unwrap();
    let mut bin = Bin::new(&p);
    bin.none = true;
    let mut seen = Vec::new();
    let c = Control::default();
    let stop = j.work(&c, &Shelf::default(), &bin, &mut |l, _| {
        seen.push(l.current.clone());
    });
    assert_eq!((stop, j.tally().done), (Stop::Finished, 3));
    seen.extend(j.stays(&all(), 0, 9).rows.into_iter().map(|r| r.folder));
    seen.extend(j.problems(&all(), 0, 9).rows.into_iter().map(|r| r.folder));
    seen.extend(j.losses(&all(), 0, 9).rows.into_iter().map(|r| r.folder));
    seen.push(shown(&j.path_of(0).unwrap()));
    seen.retain(|s| !s.is_empty());
    assert!(seen.len() > 5, "{seen:?}");
    for s in &seen {
        assert!(s.starts_with(r"\\localhost\"), "{s}");
        assert!(Path::new(s).exists(), "{s}");
    }
}

/// What the user is told before starting, `movable` and what stays for certain, is everything there is to convert,
/// and it is what happens.
#[test]
fn the_numbers_before_are_those_after() {
    type Fill = fn(&Place);
    // moved, stay because something is lost, stay only because the movie is shared
    let cases: [(&str, Fill, [u64; 3]); 5] = [
        ("shared", |p| sharing(p, "s", 1, false), [0, 0, 2]),
        ("lossy", |p| drop(p.put("l.jpg", &lossy(2))), [0, 1, 0]),
        ("shared and lossy", |p| sharing(p, "b", 3, true), [0, 2, 0]),
        ("none", |p| live(p, "a", 4), [1, 0, 0]),
        (
            "all",
            |p| {
                sharing(p, "s", 1, false);
                p.put("l.jpg", &lossy(2));
                sharing(p, "b", 3, true);
                live(p, "a", 4);
                p.put("c.heic", &samsung(5));
            },
            [2, 3, 2],
        ),
    ];
    for (name, fill, [go, keep, shared]) in cases {
        let p = Place::new(&format!("numbers-{}", name.replace(' ', "-")));
        fill(&p);
        let t = p.look().tally();
        assert_eq!((t.movable, t.keep, t.shared), (go, keep, shared), "{name}");
        assert_eq!(t.movable + t.keep + t.shared, t.total, "{name}");
        let going = p.look().going();
        let sizes: std::collections::HashMap<PathBuf, u64> = p
            .files(&p.src)
            .iter()
            .map(|f| p.src.join(f))
            .map(|f| (f.clone(), f.metadata().unwrap().len()))
            .collect();
        let j = p.job(trash());
        let bin = Bin::new(&p);
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        let t = j.tally();
        let why = |w: &str| t.stay_by.get(w).copied().unwrap_or(0);
        assert_eq!((t.moved, t.stayed), (go, keep + shared), "{name}: {t:?}");
        assert_eq!((why("lost"), why("shared")), (keep, shared), "{name}");
        // what is compared with the room in the trash is what went there
        let got = bin.got.lock().unwrap().clone();
        let size: u64 = got.iter().map(|f| sizes[f]).sum();
        let sum = going.iter().fold((0, 0), |a, g| (a.0 + g.1, a.1 + g.2));
        assert_eq!(sum, (size, got.len() as u64), "{name}");
        assert_eq!((t.movable, t.keep, t.shared), (go, keep, shared), "{name}");
    }
}

/// The move was cut off, and since then there is another file where the original was. That is not the original, so
/// it must not pass for one that never moved.
#[test]
fn another_file_in_its_place_is_not_the_original() {
    let other = |p: &Place, f: &str| fs::write(p.src.join(f), "another").unwrap();
    // gone without a note, alone or with its movie
    for (k, (last, photo)) in [("a.heic", "a.heic"), ("b.MOV", "b.HEIC")]
        .into_iter()
        .enumerate()
    {
        for reopened in [false, true] {
            let p = Place::new(&format!("other-{k}-{reopened}"));
            match last {
                "a.heic" => drop(p.put("a.heic", &samsung(1))),
                _ => live(&p, "b", 2),
            }
            let j = killed_after(&p, last);
            other(&p, last);
            if reopened {
                j.check();
            } else {
                assert_eq!(j.let_go(&Bin::new(&p)), Some(false), "{last}");
            }
            j.hold(true).unwrap();
            let rows = j.stays(&all(), 0, 9).rows;
            assert_eq!(rows.len(), 1);
            assert_eq!((&*rows[0].name, &*rows[0].why), (photo, "altered"));
            assert_eq!((j.tally().vanished, j.tally().stayed), (1, 0));
            assert!(rows[0].detail.ends_with(last), "{}", rows[0].detail);
            assert_eq!(fs::read(p.src.join(last)).unwrap(), b"another");
        }
    }

    // it is known that the movie went, and since then there is one again: the user may have put it back. Both or
    // none, so the photo stays with it
    for give_up in [false, true] {
        let p = Place::new(&format!("other-half-{give_up}"));
        live(&p, "b", 2);
        let j = p.job(trash());
        work(&j, &Shelf::default(), &tear(&p, "b.HEIC", Some(p.freeze())));
        drop(j);
        other(&p, "b.MOV");
        let (j, bin) = (p.thawed(), Bin::new(&p));
        j.check();
        assert_eq!(j.tally().cut, 1);
        if give_up {
            // that has to be seen once
            assert_eq!(j.let_go(&bin), Some(false));
        } else {
            assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        }
        assert!(bin.names().is_empty());
        assert_eq!(p.originals(), ["b.HEIC", "b.MOV"]);
        let r = &j.stays(&all(), 0, 9).rows[0];
        assert!(r.why == "swapped" && r.detail.ends_with("b.MOV"), "{r:?}");
        assert_eq!((j.tally().vanished, j.tally().stayed), (0, 1));
    }

    // nothing is where the movie was: the photo stays all the same
    let p = Place::new("other-none");
    live(&p, "b", 2);
    let j = p.job(trash());
    work(&j, &Shelf::default(), &tear(&p, "b.HEIC", Some(p.freeze())));
    drop(j);
    let (j, bin) = (p.thawed(), Bin::new(&p));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert!(j.tally().moved == 0 && bin.names().is_empty());
    torn(&j);

    // the movie went, and then the photo is another file: it is said where the movie is
    let p = Place::new("other-photo");
    live(&p, "b", 2);
    fs::hard_link(p.src.join("b.MOV"), p.top.join("kept")).unwrap();
    let j = p.job(trash());
    work(&j, &Shelf::default(), &tear(&p, "b.HEIC", Some(p.freeze())));
    drop(j);
    other(&p, "b.HEIC");
    let j = p.thawed();
    j.check();
    let r = &j.stays(&all(), 0, 9).rows[0];
    assert!(r.why == "altered" && r.detail.ends_with("b.HEIC"), "{r:?}");
    assert!(r.went.len() == 1 && r.went[0].ends_with("b.MOV"), "{r:?}");
    // once the user has put it back, it is not said any more that it is in the trash
    fs::rename(p.top.join("kept"), p.src.join("b.MOV")).unwrap();
    let r = &j.stays(&all(), 0, 9).rows[0];
    assert!(r.why == "altered" && r.went.is_empty(), "{r:?}");

    // the system does not say where it put it, and there is another file in its place by then
    let p = Place::new("other-silent");
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    bin.tells = false;
    bin.after = Some(Box::new(|f| fs::write(f, "another").unwrap()));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Vanished);
    assert_eq!(j.stays(&all(), 0, 9).rows[0].why, "altered");

    // the photo is changed while its movie goes, and that cannot come back: the photo is there, and it is named
    let p = Place::new("other-meanwhile");
    live(&p, "b", 2);
    let j = p.job(trash());
    let mut bin = Bin::new(&p);
    let (movie, photo) = (p.src.join("b.MOV"), p.src.join("b.HEIC"));
    bin.after = Some(Box::new(move |_| {
        fs::write(&movie, "another").unwrap();
        fs::write(&photo, "edited").unwrap();
    }));
    work(&j, &Shelf::default(), &bin);
    let r = &j.stays(&all(), 0, 9).rows[0];
    assert_eq!(r.why, "split");
    assert!(
        r.detail.ends_with("b.HEIC") && !r.detail.contains("b.MOV"),
        "{r:?}"
    );

    // the photo is refused, and its movie cannot come back, because something else is there: that is not named
    {
        let p = Place::new("other-refused");
        live(&p, "b", 2);
        let j = p.job(trash());
        let mut bin = Bin::new(&p);
        let place = p.src.join("b.MOV");
        bin.before = Some(Box::new(move |f| {
            if name(f) == "b.HEIC" {
                fs::write(&place, "another").unwrap();
            }
        }));
        bin.refuses = "b.HEIC";
        work(&j, &Shelf::default(), &bin);
        let rows = j.stays(&all(), 0, 9).rows;
        assert_eq!(rows[0].why, "split");
        assert!(rows[0].detail.ends_with("b.HEIC") && !rows[0].detail.contains("b.MOV"));
    }

    // changed before its turn came: it never moved, as before
    let p = Place::new("other-never");
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    j.run(&Control::default(), &mut |_| {});
    other(&p, "a.heic");
    let bin = Bin::new(&p);
    work(&j, &Shelf::default(), &bin);
    assert_eq!(why(&j).get("a.heic").map(|w| &**w), Some("changed"));
    assert!(bin.names().is_empty());
}

/// Nobody may look into the folder: that says nothing about the originals in it. It waits until that is possible
/// again, like for a disk that is away.
#[cfg(unix)]
#[test]
fn what_cannot_be_looked_at_is_not_judged() {
    let begun = |p: &Place, half: bool| {
        live(p, "b", 2);
        let j = p.job(trash());
        let mut bin = tear(p, "b.HEIC", Some(p.freeze()));
        if !half {
            // it was written down, and then nothing had gone yet
            bin = Bin::new(p);
            (bin.before, bin.refuses) = (Some(p.freeze()), "b.MOV");
        }
        work(&j, &Shelf::default(), &bin);
    };
    for half in [false, true] {
        let p = Place::new(&format!("shut-{half}"));
        begun(&p, half);
        p.shut(true);
        for _ in 0..2 {
            let (j, bin) = (p.thawed(), Bin::new(&p));
            j.check();
            assert_eq!(work(&j, &Shelf::default(), &bin), Stop::SourceDenied);
            let t = j.tally();
            assert_eq!((t.vanished, t.cut, t.to_move), (0, 1, 1), "{half}");
            assert!(bin.names().is_empty() && !j.closed());
        }
        p.shut(false);
        let (j, bin) = (p.thawed(), Bin::new(&p));
        j.check();
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        assert!(j.tally().moved == 0 && bin.names().is_empty());
        match half {
            true => torn(&j),
            false => assert_eq!(said(&j), ("unclear".into(), 0)),
        }

        // the user need not wait for that: it is said that nobody could look, and then it is over
        let p = Place::new(&format!("shut-leave-{half}"));
        begun(&p, half);
        p.shut(true);
        let j = p.thawed();
        assert_eq!(j.let_go(&Bin::new(&p)), Some(false));
        j.hold(true).unwrap();
        let r = &j.stays(&all(), 0, 9).rows[0];
        assert!(r.why == "unseen" && r.detail.ends_with("b.HEIC"), "{r:?}");
        // what is known to be in the trash is not among those that could not be seen
        assert_eq!(r.detail.contains("b.MOV"), !half);
        assert_eq!(r.went.len(), usize::from(half));
        assert_eq!((j.tally().vanished, j.tally().stayed), (1, 0));
        assert!(j.closed());
    }

    // not begun yet: it is not called changed either
    let p = Place::new("shut-before");
    p.put("a.heic", &samsung(1));
    let j = p.job(trash());
    j.run(&Control::default(), &mut |_| {});
    p.shut(true);
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::SourceDenied);
    assert_eq!((j.tally().to_move, j.tally().cut), (1, 0));
    p.shut(false);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!(j.tally().moved, 1);

    // while they are moving: right after the movie, or while the system is asked to move the first one
    for refused in [false, true] {
        let p = Place::new(&format!("shut-moving-{refused}"));
        live(&p, "b", 2);
        let j = p.job(trash());
        let mut bin = Bin::new(&p);
        let src = p.src.clone();
        let shut: Hook = Box::new(move |_| {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&src, fs::Permissions::from_mode(0o000)).unwrap();
        });
        if refused {
            (bin.before, bin.refuses) = (Some(shut), "b.MOV");
        } else {
            bin.after = Some(shut);
        }
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::SourceDenied);
        assert_eq!((j.tally().vanished, j.tally().cut), (0, 1), "{refused}");
        p.shut(false);
        let bin = Bin::new(&p);
        assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
        assert!(j.tally().moved == 0 && bin.names().is_empty());
        match refused {
            false => torn(&j),
            true => assert_eq!(said(&j), ("unclear".into(), 0)),
        }
    }
}

/// The user puts back what the trash took last.
fn put_back(p: &Place, f: &str) {
    let from = p.top.join("trash");
    let mut all = fs::read_dir(&from).unwrap().map(|f| f.unwrap().path());
    let it = all.find(|x| name(x).ends_with(f)).unwrap();
    fs::rename(it, p.src.join(f)).unwrap();
}
/// Another file with the size and the date of this one.
fn forge(f: &Path) {
    let time = fs::metadata(f).unwrap().modified().unwrap();
    let mut d = fs::read(f).unwrap();
    *d.last_mut().unwrap() ^= 1;
    fs::write(f, d).unwrap();
    let f = fs::File::options().write(true).open(f).unwrap();
    f.set_modified(time).unwrap();
}
/// Why the first original stays, and how many are not accounted for.
fn said(j: &Job) -> (String, u64) {
    let r = j.stays(&all(), 0, 9).rows.remove(0);
    (r.why, j.tally().vanished)
}
/// Notes as 1.1.0 wrote them.
fn as_1_1_0(p: &Place) {
    let log = p.top.join("frozen").join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    let lines = text.lines().map(|l| {
        let mut l: serde_json::Value = serde_json::from_str(l).unwrap();
        l.as_object_mut().unwrap().remove("from");
        if let Some(e) = l.get_mut("e").and_then(|e| e.as_object_mut()) {
            e.remove("from");
        }
        format!("{l}\n")
    });
    let new: String = lines.collect();
    assert!(text.contains("\"from\"") && !new.contains("\"from\""));
    fs::write(&log, new).unwrap();
}

/// Killed right after a file went, before that was noted, and then the user put it back: that is what is said, and
/// nothing moves because of it.
#[test]
fn what_was_put_back_is_not_missing_any_more() {
    let plans = [
        trash(),
        Plan {
            trash: true,
            ..beside()
        },
    ];
    for (k, last) in ["a.heic", "b.MOV"].into_iter().enumerate() {
        for (n, plan) in plans.iter().enumerate() {
            for old in [false, true] {
                let p = Place::new(&format!("back-{k}-{n}-{old}"));
                match last {
                    "a.heic" => drop(p.put("a.heic", &samsung(1))),
                    _ => live(&p, "b", 2),
                }
                p.put("c.heic", &samsung(3));
                let before = p.originals();
                drop(killed_with(&p, last, plan.clone()));
                if old {
                    as_1_1_0(&p);
                }
                let j = p.thawed();
                j.check();
                assert_eq!(said(&j), ("vanished".into(), 1), "{last}");
                assert!(!j.recheck(), "nothing is new");
                put_back(&p, last);
                // beside originals, 1.1.0 noted nothing that the content could be compared with
                if old && n == 1 {
                    assert!(!j.recheck());
                    assert_eq!(said(&j), ("vanished".into(), 1));
                    continue;
                }
                assert!(j.recheck());
                assert_eq!(said(&j), ("back".into(), 0), "{last}");
                assert_eq!((j.tally().stayed, j.tally().to_move), (2, 1));
                assert!(
                    p.originals()
                        .iter()
                        .filter(|f| before.contains(f))
                        .eq(&before)
                );
                // nothing more to say, and it is still known in the next window
                assert!(!j.recheck());
                drop(j);
                let j = p.thawed();
                assert_eq!(said(&j), ("back".into(), 0));
                // when the user goes on, the others move, but never this one
                let bin = Bin::new(&p);
                assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
                assert_eq!(bin.names(), ["c.heic"]);
                assert!(p.src.join(last).is_file() && j.closed());
            }
        }
    }
}

/// Something is there again, but it is not what went, or nobody can tell.
#[test]
fn it_is_not_called_back_unless_it_is_the_same() {
    let gone = |n: &str| {
        let p = Place::new(n);
        live(&p, "b", 2);
        let j = killed_after(&p, "b.MOV");
        j.check();
        (p, j)
    };
    let (p, j) = gone("not-back-other");
    fs::write(p.src.join("b.MOV"), "another").unwrap();
    assert!(j.recheck());
    assert_eq!(said(&j), ("altered".into(), 1));
    // the right one after all
    fs::remove_file(p.src.join("b.MOV")).unwrap();
    assert!(j.recheck());
    assert_eq!(said(&j), ("vanished".into(), 1));
    put_back(&p, "b.MOV");
    assert!(j.recheck());
    assert_eq!(said(&j), ("back".into(), 0));

    // size and date are right, the content is not
    let (p, j) = gone("not-back-forged");
    put_back(&p, "b.MOV");
    forge(&p.src.join("b.MOV"));
    assert!(j.recheck());
    assert_eq!(said(&j), ("altered".into(), 1));
    assert!(!j.recheck());
    // the same, and only the notes of 1.1.0: then nothing new is said
    let p = Place::new("not-back-forged-old");
    live(&p, "b", 2);
    drop(killed_after(&p, "b.MOV"));
    as_1_1_0(&p);
    let j = p.thawed();
    j.check();
    put_back(&p, "b.MOV");
    forge(&p.src.join("b.MOV"));
    assert!(!j.recheck());
    assert_eq!(said(&j), ("vanished".into(), 1));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let (p, j) = gone("not-back-shut");
        put_back(&p, "b.MOV");
        // it can be seen, but not read
        let f = p.src.join("b.MOV");
        fs::set_permissions(&f, fs::Permissions::from_mode(0o000)).unwrap();
        assert!(!j.recheck());
        assert_eq!(said(&j), ("vanished".into(), 1));
        fs::set_permissions(&f, fs::Permissions::from_mode(0o644)).unwrap();
        // it cannot even be seen
        p.shut(true);
        assert!(!j.recheck());
        assert_eq!(said(&j), ("vanished".into(), 1));
        p.shut(false);
        assert!(j.recheck());
        assert_eq!(said(&j), ("back".into(), 0));
    }
}

/// One of the two is known to be in the trash: it is back only when both are.
#[test]
fn a_pair_is_back_only_when_both_are() {
    let p = Place::new("back-half");
    live(&p, "b", 2);
    let j = killed_after(&p, "b.HEIC");
    j.check();
    assert_eq!(said(&j), ("vanished".into(), 1));
    put_back(&p, "b.HEIC");
    assert!(j.recheck());
    let r = &j.stays(&all(), 0, 9).rows[0];
    assert!(r.why == "split" && r.detail.ends_with("b.HEIC"), "{r:?}");
    assert!(!r.detail.contains("b.MOV") && j.tally().vanished == 0);
    put_back(&p, "b.MOV");
    assert!(j.recheck());
    assert_eq!(said(&j), ("back".into(), 0));

    // both are there, but the movie is not the one that went
    let p = Place::new("back-half-other");
    live(&p, "b", 2);
    let j = killed_after(&p, "b.HEIC");
    j.check();
    put_back(&p, "b.HEIC");
    fs::write(p.src.join("b.MOV"), "another").unwrap();
    assert!(j.recheck());
    assert_eq!(said(&j), ("swapped".into(), 0));
}

/// Only one folder of several cannot be looked into: that is the one that the user is told of.
#[cfg(unix)]
#[test]
fn the_folder_that_cannot_be_looked_into_is_named() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("which-folder");
    fs::create_dir_all(p.src.join("two/deep")).unwrap();
    p.put("a.heic", &samsung(1));
    p.put("two/deep/b.heic", &samsung(2));
    let j = p.job(trash());
    j.run(&Control::default(), &mut |_| {});
    let two = p.src.join("two");
    let may = |yes: bool| {
        let mode = if yes { 0o755 } else { 0o000 };
        fs::set_permissions(&two, fs::Permissions::from_mode(mode)).unwrap();
    };
    may(false);
    let bin = Bin::new(&p);
    let stop = work(&j, &Shelf::default(), &bin);
    let shut = j.shut();
    may(true);
    assert_eq!((stop, shut), (Stop::SourceDenied, Some(two.clone())));
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert_eq!((j.shut(), j.tally().moved), (None, 2));
}

/// Killed when all of it had gone and that was noted, only not the last line. Then its folder cannot be looked into,
/// and the user stops here: it is known where it is, and nothing is said to be missing without saying what.
#[cfg(unix)]
#[test]
fn what_is_noted_to_have_gone_is_not_uncertain() {
    let p = Place::new("all-noted");
    live(&p, "b", 2);
    let j = p.job(trash());
    assert_eq!(work(&j, &Shelf::default(), &Bin::new(&p)), Stop::Finished);
    drop(j);
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    fs::write(&log, &text[..text.find("{\"t\":\"moved\"").unwrap()]).unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!((j.tally().moved, j.tally().cut), (0, 1));
    p.shut(true);
    assert!(j.let_go(&Bin::new(&p)).is_some());
    p.shut(false);
    let t = j.tally();
    assert_eq!((t.moved, t.vanished, t.cut), (1, 0, 0), "{:?}", t.stay_by);
}
