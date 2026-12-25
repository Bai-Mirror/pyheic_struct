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

/// One new file that cannot be read does not hold up the others on the way to Photos.
#[cfg(unix)]
#[test]
fn photos_gets_all_that_can_be_read() {
    use std::os::unix::fs::PermissionsExt;
    // one of them, wherever it is in the list; and more than are tried in a row
    for (name, bad, first) in [("one", 0..1, 7), ("last", 7..8, 7), ("many", 0..4, 0)] {
        let p = Place::new(&format!("photos-{name}"));
        for k in 0..8 {
            p.put(&format!("{k}.heic"), &samsung(k));
        }
        let j = p.job(Plan {
            trash: true,
            ..library()
        });
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
        let shut = |mode| {
            for k in bad.clone() {
                let f = p.out().join(format!("{k}.MOV"));
                fs::set_permissions(f, fs::Permissions::from_mode(mode)).unwrap();
            }
        };
        shut(0);
        let (shelf, bin) = (Shelf::default(), Bin::new(&p));
        let mut last = Handed::default();
        let mut go = || {
            j.work(&Control::default(), &shelf, &bin, &mut |_, h| {
                last = h.clone();
            })
        };
        assert_eq!(go(), Stop::DestUnread, "{name}");
        assert_eq!(shelf.names().len(), first, "{name}");
        // the next time the others are first
        assert_eq!(go(), Stop::DestUnread, "{name}");
        assert_eq!(shelf.names().len(), 8 - bad.len(), "{name}");
        assert_eq!((last.spoiled, last.refused), (0, 0));
        assert_eq!(j.shut(), Some(p.out()));
        // nothing is moved before all is over
        assert_eq!(p.originals().len(), 8);
        shut(0o644);
        assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
        let mut names = shelf.names();
        names.dedup();
        assert_eq!((names.len(), shelf.names().len()), (8, 8), "each once");
        assert!(p.originals().is_empty());
    }
}

/// What was skipped because its folder does not answer is still to come, also if all that was tried there went to
/// Photos from another folder.
#[cfg(unix)]
#[test]
fn what_was_skipped_is_not_done() {
    use std::os::unix::fs::PermissionsExt;
    let p = Place::new("photos-skipped");
    for k in 0..7 {
        p.put(&format!("{k}.heic"), &samsung(k));
    }
    let j = p.job(library());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let of: Vec<String> = j.to_import().into_iter().map(|x| x.pair).collect();
    drop(j);
    // 0 to 3 are converted once more, elsewhere; 4 to 6 count as other copies of 0 to 2
    let log = p.state().join("batch.jsonl");
    let mut text = String::new();
    for l in fs::read_to_string(&log).unwrap().lines() {
        let id = |k: usize| l.contains(&format!("\"i\":{k},"));
        let done = l.contains("\"t\":\"done\"");
        if l.contains("\"t\":\"ran\"") || done && (0..4).any(id) {
            continue;
        }
        let mut l = l.to_string();
        for k in 0..3 {
            l = l.replace(&of[k + 4], &of[k]);
        }
        text += &(l + "\n");
    }
    fs::write(&log, text).unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    let to = p.top.join("elsewhere");
    j.set_dest(&to).unwrap();
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let shut = |mode| {
        for k in 0..3 {
            let f = to.join(format!("{k}.MOV"));
            fs::set_permissions(f, fs::Permissions::from_mode(mode)).unwrap();
        }
    };
    shut(0);
    let (shelf, bin) = (Shelf::default(), Bin::new(&p));
    assert_eq!(work(&j, &shelf, &bin), Stop::DestUnread);
    assert_eq!(shelf.names(), ["4.HEIC", "5.HEIC", "6.HEIC"]);
    shut(0o644);
    assert_eq!(work(&j, &shelf, &bin), Stop::Finished);
    assert_eq!(shelf.names(), ["3.HEIC", "4.HEIC", "5.HEIC", "6.HEIC"]);
}

/// Converted halfway, and what an interrupted conversion leaves: a temporary file, and a movie without its photo.
fn half_done(p: &Place) -> Job {
    for (k, n) in ["a", "b"].into_iter().enumerate() {
        p.put(&format!("{n}.heic"), &samsung(k as u32));
    }
    let j = p.job(Plan::default());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    drop(j);
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    let keep = text.lines().filter(|l| {
        !["\"done\"", "\"ran\""]
            .iter()
            .any(|w| l.contains(&format!("\"t\":{w}")))
    });
    fs::write(&log, keep.collect::<Vec<_>>().join("\n") + "\n").unwrap();
    for f in ["a.HEIC", "b.HEIC", "b.MOV", books::RESULTS] {
        fs::remove_file(p.out().join(f)).unwrap();
    }
    fs::write(p.out().join(".stillmoves-1-1.part"), b"half").unwrap();
    fs::write(p.out().join("mine.part"), b"mine").unwrap();
    Job::open(&p.state()).unwrap().unwrap()
}

/// Only one can clean at a time, in the whole program.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

/// 1.1.1 first cleaned the old place, and that took minutes if its disk was the reason to go elsewhere.
#[test]
fn elsewhere_begins_at_once_and_the_old_place_is_cleaned_later() {
    let _alone = alone();
    let p = Place::new("elsewhere");
    let j = half_done(&p);
    let there = |n: &str| p.out().join(n).exists();
    let to = p.top.join("elsewhere");
    j.set_dest(&to).unwrap();
    // nothing was touched there, and nothing is while the work goes on in the new place
    assert!(there(".stillmoves-1-1.part") && there("a.MOV"));
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert!(there(".stillmoves-1-1.part") && there("a.MOV"));
    assert!(j.half_files().is_empty(), "not tried yet");

    // its disk is away: it is said where something may be left, also in the next window
    let away = p.top.join("away");
    fs::rename(p.out(), &away).unwrap();
    fs::write(p.out(), b"no folder").unwrap();
    assert!(j.sweep());
    assert_eq!(j.half_files(), [p.out()]);
    drop(j);
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert!(j.sweep());
    assert_eq!(j.half_files(), [p.out()]);

    // and once it is back, only what is this program's own goes
    fs::remove_file(p.out()).unwrap();
    fs::rename(&away, p.out()).unwrap();
    assert!(j.sweep());
    assert!(j.half_files().is_empty() && !j.sweep());
    assert!(!there(".stillmoves-1-1.part") && there("mine.part"));
    // the photo is converted elsewhere by now, so this may just as well be a copy that the user has made
    assert!(there("a.MOV"));
    assert_eq!(j.unsure_files(), [p.out().join("a.MOV")]);
    assert_eq!(tree(&to).len(), 6);
    // the user decides
    fs::remove_file(p.out().join("a.MOV")).unwrap();
    assert!(j.sweep() && j.unsure_files().is_empty() && !j.sweep());
}

/// The movie of a result that the user copies to the old place, before its photo, is not half of anything.
#[test]
fn a_copy_of_a_result_is_not_cleaned() {
    let _alone = alone();
    let p = Place::new("copied");
    let j = half_done(&p);
    fs::remove_file(p.out().join("a.MOV")).unwrap();
    let to = p.top.join("elsewhere");
    j.set_dest(&to).unwrap();
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let copy = p.out().join("a.MOV");
    fs::copy(to.join("a.MOV"), &copy).unwrap();
    let was = fs::read(&copy).unwrap();
    assert!(j.sweep());
    assert_eq!(fs::read(&copy).unwrap(), was);
    assert_eq!(j.unsure_files(), std::slice::from_ref(&copy));
    // also in the next window, and when the batch is left
    drop(j);
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert_eq!(j.let_go(&Bin::new(&p)), Some(true));
    assert!(copy.is_file());
    // the photo comes as well: it is a pair, and nothing is left to say
    fs::copy(to.join("a.HEIC"), p.out().join("a.HEIC")).unwrap();
    assert!(j.sweep() && j.unsure_files().is_empty());
    assert!(copy.is_file());
}

/// A movie in a place that the batch has left is never deleted: it may be the only one of its kind. Here the user has
/// put one there from an earlier batch, of another photo with the same name.
#[test]
fn no_movie_is_deleted_where_the_batch_went_away() {
    let _alone = alone();
    // a complete result of something else
    let e = Place::new("earlier");
    e.put("a.heic", &samsung(77));
    let j = e.job(Plan::default());
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    let other = fs::read(e.out().join("a.MOV")).unwrap();
    let pair = fs::read(e.out().join("a.HEIC")).unwrap();
    for back in [false, true] {
        for photo in [false, true] {
            for done in [false, true] {
                let name = format!("theirs-{back}-{photo}-{done}");
                let p = Place::new(&name);
                let j = half_done(&p);
                let (movie, to) = (p.out().join("a.MOV"), p.top.join("elsewhere"));
                assert_ne!(fs::read(&movie).unwrap(), other);
                j.set_dest(&to).unwrap();
                if done {
                    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
                }
                fs::write(&movie, &other).unwrap();
                if photo {
                    fs::write(p.out().join("a.HEIC"), &pair).unwrap();
                }
                if back {
                    // the batch returns to that place
                    j.set_dest(&p.out()).unwrap();
                    j.tidy();
                } else {
                    assert!(j.sweep() || photo, "{name}");
                }
                assert!(!p.out().join(".stillmoves-1-1.part").exists(), "{name}");
                let listed: &[_] = if photo {
                    &[]
                } else {
                    std::slice::from_ref(&movie)
                };
                assert_eq!(j.unsure_files(), listed, "{name}");
                assert!(j.half_files().is_empty(), "{name}");
                // whatever comes next
                assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
                j.sweep();
                assert!(j.let_go(&Bin::new(&p)).is_some());
                assert_eq!(fs::read(&movie).unwrap(), other, "{name}");
                if photo {
                    assert_eq!(fs::read(p.out().join("a.HEIC")).unwrap(), pair, "{name}");
                } else {
                    // the user has seen to it: nothing is said any more
                    fs::remove_file(&movie).unwrap();
                    assert!(j.sweep() && j.unsure_files().is_empty(), "{name}");
                }
            }
        }
    }
}

/// What was not begun there is not spoken of.
#[test]
fn a_movie_that_was_there_before_is_not_listed() {
    let _alone = alone();
    let p = Place::new("before");
    drop(half_done(&p));
    let log = p.state().join("batch.jsonl");
    let text = fs::read_to_string(&log).unwrap();
    let old = text.replace("\"fresh\":true", "\"fresh\":false");
    assert_ne!(old, text);
    fs::write(&log, old).unwrap();
    let j = Job::open(&p.state()).unwrap().unwrap();
    j.set_dest(&p.top.join("elsewhere")).unwrap();
    j.sweep();
    assert!(j.half_files().is_empty() && j.unsure_files().is_empty());
    assert!(p.out().join("a.MOV").exists());
}

/// Where the batch has been all the time, half a result goes, as it always did.
#[test]
fn half_a_movie_goes_where_the_batch_stayed() {
    let p = Place::new("stayed");
    let j = half_done(&p);
    j.tidy();
    assert!(!p.out().join("a.MOV").exists());
    assert!(!p.out().join(".stillmoves-1-1.part").exists());
    assert!(j.unsure_files().is_empty());
}

/// Back in the first place, a complete result has the name that the half one had. It is not half any more.
#[test]
fn what_became_whole_is_not_cleaned() {
    let _alone = alone();
    let p = Place::new("whole");
    let j = half_done(&p);
    let to = p.top.join("elsewhere");
    j.set_dest(&to).unwrap();
    let c = Control::default();
    c.stop();
    assert_eq!(j.run(&c, &mut |_| {}), Stop::Paused);
    fs::remove_file(p.out().join("a.MOV")).unwrap();
    j.set_dest(&p.out()).unwrap();
    assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
    assert!(p.out().join("a.HEIC").is_file());
    // the user takes the photo out of there
    fs::remove_file(p.out().join("a.HEIC")).unwrap();
    j.set_dest(&to).unwrap();
    for j in [j, Job::open(&p.state()).unwrap().unwrap()] {
        j.sweep();
        assert!(p.out().join("a.MOV").is_file());
        assert!(j.half_files().is_empty());
    }
}

/// Leaving the batch cleans up, too, unless that was tried already.
#[test]
fn leaving_a_batch_cleans_the_old_place() {
    let _alone = alone();
    let p = Place::new("leave-half");
    let j = half_done(&p);
    j.set_dest(&p.top.join("elsewhere")).unwrap();
    assert_eq!(j.let_go(&Bin::new(&p)), Some(true));
    assert!(!p.out().join(".stillmoves-1-1.part").exists());
    assert!(p.out().join("a.MOV").exists());
}

/// The window asks for the new folders all the time, so nothing is asked of a disk then: what is gone is known from
/// when the work ended, or from the look right after the batch was opened.
#[test]
fn a_folder_that_photos_emptied_is_not_shown_any_more() {
    let p = Place::new("emptied");
    p.put("a.heic", &samsung(1));
    let j = p.job(library());
    assert_eq!(j.dests(), [p.out()]);
    let end = work(&j, &Shelf::default(), &Bin::new(&p));
    assert_eq!((end, p.out().exists()), (Stop::Finished, false));
    assert!(j.dests().is_empty());
    drop(j);
    let j = Job::open(&p.state()).unwrap().unwrap();
    assert!(j.look_around() && !j.look_around());
    assert!(j.dests().is_empty());
}

/// The batch goes elsewhere and comes back. While there is work left it begins with cleaning there, so nothing is
/// said about that place. After a crash with no work left nobody would clean it: then it is looked at like any other
/// place, and what is clean is not spoken of.
#[test]
fn back_in_a_place_that_is_clean() {
    let _alone = alone();
    let e = Place::new("back-other");
    e.put("a.heic", &samsung(77));
    assert_eq!(
        e.job(Plan::default()).run(&Control::default(), &mut |_| {}),
        Stop::Finished
    );
    let other = fs::read(e.out().join("a.MOV")).unwrap();
    for theirs in [false, true] {
        let p = Place::new("back-clean");
        let j = half_done(&p);
        let (movie, away) = (p.out().join("a.MOV"), p.top.join("away"));
        if theirs {
            fs::write(&movie, &other).unwrap();
        }
        j.set_dest(&p.top.join("elsewhere")).unwrap();
        fs::rename(p.out(), &away).unwrap();
        fs::write(p.out(), b"no folder").unwrap();
        assert!(j.sweep());
        assert_eq!(j.half_files(), [p.out()]);
        fs::remove_file(p.out()).unwrap();
        fs::rename(&away, p.out()).unwrap();
        j.set_dest(&p.out()).unwrap();
        assert!(j.half_files().is_empty(), "that is about to be cleaned");
        assert_eq!(j.run(&Control::default(), &mut |_| {}), Stop::Finished);
        assert!(j.half_files().is_empty());
        // what was cleaned is not in the notes
        drop(j);
        let j = Job::open(&p.state()).unwrap().unwrap();
        j.sweep();
        assert!(j.half_files().is_empty(), "{theirs}");
        let listed: &[_] = if theirs {
            std::slice::from_ref(&movie)
        } else {
            &[]
        };
        assert_eq!(j.unsure_files(), listed);
        assert!(!p.out().join(".stillmoves-1-1.part").exists() && movie.exists());
    }
}
