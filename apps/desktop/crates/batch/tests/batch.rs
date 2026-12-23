#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use stillmoves_batch::*;
use util::*;

fn look(roots: &[&Path]) -> Found {
    let roots: Vec<PathBuf> = roots.iter().map(|r| r.to_path_buf()).collect();
    match scan(&roots, &Control::default(), &mut |_| {}) {
        ScanEnd::Done(f) => *f,
        ScanEnd::Stopped => panic!("stopped"),
    }
}

/// A place with originals (`in`), a state folder, and a proposal for the new folder.
struct Place {
    top: PathBuf,
    src: PathBuf,
}
impl Place {
    fn new(name: &str) -> Self {
        let top = temp(name);
        let src = top.join("in");
        fs::create_dir(&src).unwrap();
        Self { top, src }
    }
    fn put(&self, name: &str, d: &[u8]) -> PathBuf {
        let p = self.src.join(name);
        write(&p, d);
        p
    }
    fn out(&self) -> PathBuf {
        self.top.join("in (converted)")
    }
    fn job(&self) -> Job {
        let f = look(&[&self.src]);
        let to = dest::propose(f.base.as_deref(), &f.roots, None, " (converted)").unwrap();
        assert_eq!(to, self.out());
        let source = f.source();
        Job::create(&self.top.join("state"), f, &source, &to).unwrap()
    }
    fn results(&self) -> Vec<String> {
        let t = tree(&self.out());
        let mut v: Vec<String> = t
            .keys()
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .filter(|p| p != dest::MARKER && p != books::RESULTS && p != books::IMPORTED)
            .collect();
        v.sort();
        v
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

fn run(j: &Job) -> Stop {
    j.run(&Control::default(), &mut |_| {})
}
fn codes(j: &Job) -> BTreeMap<String, Code> {
    let p = j.problems(&Filter::default(), 0, 1000);
    p.rows.into_iter().map(|r| (r.name, r.code)).collect()
}
fn all() -> Filter {
    Filter::default()
}

#[test]
fn both_directions_in_folders_with_dates_and_untouched_originals() {
    let p = Place::new("both");
    p.put("a.heic", &samsung(1));
    p.put("DCIM/Camera/b.jpg", &samsung_jpeg(2, &[]));
    p.put("DCIM/IMG_1.HEIC", &still(3));
    // the movie is found by its number, although its name and folder say otherwise
    p.put("elsewhere/zzz.MOV", &movie(3));
    p.put("plain.jpg", &plain(4));
    p.put("plain.heic", &plain_heic(5));
    p.put("notes.txt", b"hello");
    p.put("empty.jpg", b"");
    let before = tree(&p.src);
    let j = p.job();
    let t = j.tally();
    assert_eq!((t.total, t.to_iphone, t.to_samsung, t.before), (3, 2, 1, 1));
    let c = j.counts();
    assert_eq!((c.files, c.plain, c.others), (8, 2, 1));
    assert_eq!(run(&j), Stop::Finished);
    assert!(j.closed());
    assert_eq!(
        p.results(),
        [
            "DCIM",
            "DCIM/Camera",
            "DCIM/Camera/b.JPG",
            "DCIM/Camera/b.MOV",
            "DCIM/IMG_1.heic",
            "a.HEIC",
            "a.MOV"
        ]
    );
    let after = tree(&p.src);
    assert!(before == after, "originals changed");
    let made = tree(&p.out());
    let date = |k: &str| made[Path::new(k)].1;
    let old = |k: &str| before[Path::new(k)].1;
    assert_eq!(date("a.HEIC"), old("a.heic"));
    assert_eq!(date("a.MOV"), old("a.heic"));
    assert_eq!(date("DCIM/IMG_1.heic"), old("DCIM/IMG_1.HEIC"));
    // what came out is what the converter makes of it
    let i = motion_core::inspect_file(&p.out().join("a.HEIC")).unwrap();
    let v = motion_core::inspect_video_file(&p.out().join("a.MOV")).unwrap();
    assert!(i.content_id.is_some() && i.content_id == v.content_id);
}

#[test]
fn doing_it_again_changes_nothing() {
    let p = Place::new("again");
    p.put("a.heic", &samsung(1));
    p.put("x/IMG_1.HEIC", &still(3));
    p.put("x/IMG_1.MOV", &movie(3));
    assert_eq!(run(&p.job()), Stop::Finished);
    let first = tree(&p.out());
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(j.tally().done, 2);
    assert!(first == tree(&p.out()));
    // results are recognised by the folder and not looked at, even from above
    let f = look(&[&p.top]);
    assert_eq!((f.counts.ours, f.tally().total), (1, 2));
}

#[test]
fn names_never_collide_and_nothing_is_replaced() {
    let p = Place::new("names");
    p.put("a.heic", &samsung(1));
    p.put("a.jpg", &samsung_jpeg(2, &[]));
    p.put("a (2).heic", &samsung(3));
    p.put("b.heic", &samsung(4));
    let j = p.job();
    // the user puts files of their own into the new folder
    write(p.out().join("b.MOV"), b"my own movie");
    fs::remove_dir_all(p.out()).unwrap();
    fs::create_dir(p.out()).unwrap();
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(j.tally().done, 4);
    let names = p.results();
    assert_eq!(names.len(), 8, "{names:?}");
    for n in ["a.HEIC", "a (2).HEIC", "b.HEIC"] {
        assert!(names.iter().any(|x| x == n), "{n} {names:?}");
    }
    // now with a foreign file in the way
    fs::write(p.out().join("b.MOV"), b"my own movie").unwrap();
    fs::remove_file(p.out().join("b.HEIC")).unwrap();
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(fs::read(p.out().join("b.MOV")).unwrap(), b"my own movie");
    assert!(p.out().join("b (2).HEIC").is_file() && p.out().join("b (2).MOV").is_file());
    let twice = tree(&p.out());
    assert_eq!(run(&p.job()), Stop::Finished);
    assert!(twice == tree(&p.out()), "a third run found the same names");
}

#[test]
fn a_foreign_folder_with_the_same_name_is_left_alone() {
    let p = Place::new("foreign");
    p.put("a.heic", &samsung(1));
    write(p.out().join("holiday.txt"), b"mine");
    let f = look(&[&p.src]);
    let to = dest::propose(f.base.as_deref(), &f.roots, None, " (converted)").unwrap();
    assert_eq!(to, p.top.join("in (converted) 2"));
    // and if it appears after the question was answered
    let source = f.source();
    let j = Job::create(&p.top.join("state"), f, &source, &p.out()).unwrap();
    assert_eq!(run(&j), Stop::DestDenied);
    assert_eq!(p.results(), ["holiday.txt"]);
    assert_eq!(j.tally().pending, 1);
}

#[test]
fn single_files_and_several_folders() {
    let p = Place::new("roots");
    let a = p.put("one/a.heic", &samsung(1));
    let b = p.put("one/b.heic", &samsung(2));
    p.put("one/c.heic", &samsung(3));
    p.put("two/a.heic", &samsung(4));
    let f = look(&[&a, &b, &a]);
    assert_eq!(f.base, Some(p.src.join("one")));
    assert_eq!((f.tally().total, f.counts.files), (2, 2));
    // a folder and something inside it: counted once
    let f = look(&[&p.src.join("one"), &p.src.join("two"), &a]);
    assert_eq!((f.base.as_ref(), f.tally().total), (Some(&p.src), 4));
    let gone = look(&[&p.src.join("nothing here")]);
    assert_eq!(gone.problems(&all(), 0, 9).rows[0].code, Code::Missing);
}

#[test]
fn trouble_is_named() {
    let p = Place::new("trouble");
    let s = samsung(1);
    p.put("cut.heic", &s[..s.len() - 300]);
    let j = samsung_jpeg(2, &[]);
    p.put("cut.jpg", &j[..j.len() - 40]);
    p.put("alone.HEIC", &still(3));
    p.put("alone2.MOV", &movie(4));
    let mut lost = MAIN_XMP.to_vec();
    lost.clone_from(&motion_xmp("image/jpeg", 999, 5));
    p.put("sent.jpg", &jpeg(None, Some(&lost), false));
    p.put("strange.heic", &{
        let c = Clip {
            video_kind: *b"zzzz",
            id: None,
            still: None,
            ..Clip::default()
        };
        samsung_heic(
            &Photo {
                exif: None,
                ..Photo::default()
            },
            &c,
        )
    });
    fs::create_dir(p.src.join("My Photos.photoslibrary")).unwrap();
    p.put("My Photos.photoslibrary/originals/x.heic", &samsung(9));
    let j = p.job();
    run(&j);
    let c = codes(&j);
    assert_eq!(c["cut.heic"], Code::Broken);
    assert_eq!(c["cut.jpg"], Code::Broken);
    assert_eq!(c["alone.HEIC"], Code::Half);
    assert_eq!(c["alone2.MOV"], Code::Half);
    assert_eq!(c["sent.jpg"], Code::NoClip);
    assert_eq!(c["strange.heic"], Code::Unsupported);
    assert_eq!(c["My Photos.photoslibrary"], Code::Library);
    assert_eq!(c.len(), 7);
    let r = j.problems(
        &Filter {
            kinds: vec!["half".into()],
            text: "ALONE2".into(),
        },
        0,
        10,
    );
    assert_eq!((r.shown, r.all, r.retry), (1, 7, 1));
}

#[test]
fn retry_after_the_user_helped() {
    let p = Place::new("retry");
    p.put("d/alone.HEIC", &still(3));
    p.put("d/alone2.MOV", &movie(4));
    let s = samsung(1);
    p.put("cut.heic", &s[..s.len() - 300]);
    p.put("plain now.heic", &s[..s.len() - 300]);
    p.put("still cut.heic", &s[..s.len() - 300]);
    let j = p.job();
    assert_eq!(j.tally().before, 5);
    assert_eq!(run(&j), Stop::Finished);
    p.put("d/other name.mov", &movie(3));
    p.put("d/IMG_9.HEIC", &still(4));
    p.put("cut.heic", &s);
    p.put("plain now.heic", &plain_heic(1));
    assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 3);
    assert_eq!(run(&j), Stop::Finished);
    let t = j.tally();
    assert_eq!((t.total, t.done, t.before), (3, 3, 1));
    // the pair is named after its photo
    assert!(
        p.results().contains(&"d/IMG_9.heic".into()),
        "{:?}",
        p.results()
    );
    // the same after opening the journal again
    drop(j);
    let j = Job::open(&p.top.join("state")).unwrap().unwrap();
    assert_eq!(j.tally(), t);
}

#[test]
fn originals_that_change_or_vanish() {
    let p = Place::new("change");
    for (i, n) in ["a", "b", "c"].iter().enumerate() {
        p.put(&format!("{n}.heic"), &samsung(i as u32));
    }
    p.put("IMG.HEIC", &still(3));
    let m = p.put("IMG.MOV", &movie(3));
    let j = p.job();
    fs::write(p.src.join("a.heic"), samsung(77)).unwrap();
    fs::remove_file(p.src.join("b.heic")).unwrap();
    fs::write(&m, movie(3)).unwrap(); // same content, new date
    assert_eq!(run(&j), Stop::Finished);
    let c = codes(&j);
    assert_eq!(
        (c["a.heic"], c["b.heic"], c["IMG.HEIC"]),
        (Code::Changed, Code::Missing, Code::Changed)
    );
    assert_eq!(p.results(), ["c.HEIC", "c.MOV"]);
    // looked at again, they are fine
    assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 2);
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(codes(&j).len(), 1);
}

/// The photo grows while it is being converted, again and again.
#[test]
fn originals_that_change_during_the_work() {
    use std::sync::atomic::{AtomicBool, Ordering};
    let p = Place::new("busy");
    for i in 0..60 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let j = p.job();
    let stop = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut n = 1000;
            while !stop.load(Ordering::Relaxed) {
                n += 1;
                let _ = fs::write(p.src.join(format!("{}.heic", n % 60)), samsung(n));
            }
        });
        run(&j);
        stop.store(true, Ordering::Relaxed);
    });
    let t = j.tally();
    assert_eq!(t.done + t.failed, 60);
    assert!(
        codes(&j).values().all(|c| *c == Code::Changed),
        "{:?}",
        codes(&j)
    );
    // every pair is there completely or not at all, and matches
    let made = p.results();
    assert_eq!(made.len() as u64, 2 * t.done, "{made:?}");
    for n in made.iter().filter(|n| n.ends_with("HEIC")) {
        let h = p.out().join(n);
        let a = motion_core::inspect_file(&h).unwrap().content_id;
        let b = motion_core::inspect_video_file(&h.with_extension("MOV"))
            .unwrap()
            .content_id;
        assert!(a.is_some() && a == b);
    }
}

#[test]
fn pause_close_open_go_on() {
    let p = Place::new("pause");
    for i in 0..150 {
        p.put(&format!("{}/{i}.heic", i % 7), &samsung(i));
    }
    let whole = Place::new("pause-whole");
    for i in 0..150 {
        whole.put(&format!("{}/{i}.heic", i % 7), &samsung(i));
    }
    assert_eq!(run(&whole.job()), Stop::Finished);
    drop(p.job());
    let mut stops = 0;
    loop {
        let j = Job::open(&p.top.join("state")).unwrap().unwrap();
        let c = Control::default();
        let r = j.run(&c, &mut |_| c.stop());
        if r == Stop::Finished {
            break;
        }
        assert_eq!(r, Stop::Paused);
        stops += 1;
    }
    assert!(stops > 0);
    let names =
        |t: BTreeMap<PathBuf, (Vec<u8>, std::time::Duration)>| -> BTreeMap<PathBuf, Vec<u8>> {
            t.into_iter()
                .filter(|e| {
                    ![dest::MARKER, books::RESULTS]
                        .iter()
                        .any(|n| e.0 == Path::new(n))
                })
                .map(|(k, v)| (k, v.0))
                .collect()
        };
    assert!(names(tree(&p.out())) == names(tree(&whole.out())));
}

#[test]
fn a_journal_cut_anywhere_still_works() {
    let p = Place::new("journal");
    for i in 0..5 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    let bill = j.tally();
    drop(j);
    let want = tree(&p.out());
    let file = p.top.join("state/batch.jsonl");
    let full = fs::read(&file).unwrap();
    let ready = full.windows(9).position(|w| w == b"\"ready\"}\n").unwrap() + 9;
    for cut in (ready..full.len()).step_by(37) {
        // a torn end, and garbage after it as a power cut may leave it
        let mut t = full[..cut].to_vec();
        if cut % 2 == 0 {
            t.extend([0; 30]);
        }
        fs::write(&file, t).unwrap();
        let j = Job::open(&p.top.join("state")).unwrap().unwrap();
        assert_eq!(run(&j), Stop::Finished);
        // what this batch had finished before it was killed is not "converted before"; only an original whose
        // beginning is not on record either cannot be told apart
        let text = String::from_utf8_lossy(
            &full[..full[..cut].iter().rposition(|b| *b == b'\n').unwrap() + 1],
        )
        .into_owned();
        let noted = |i: usize| text.contains(&format!("\"begin\",\"i\":{i},"));
        let known = (0..5).filter(|i| !noted(*i)).count() as u64;
        assert_eq!(
            j.tally(),
            Tally {
                known,
                ..bill.clone()
            },
            "cut at {cut}"
        );
        assert!(want == tree(&p.out()), "cut at {cut}");
    }
    // the plan itself was never complete: nothing to go on with
    fs::write(&file, &full[..ready / 2]).unwrap();
    assert!(Job::open(&p.top.join("state")).unwrap().is_none());
}

#[test]
fn leftovers_of_a_killed_run_are_cleared_and_only_those() {
    let p = Place::new("left");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    assert_eq!(run(&p.job()), Stop::Finished);
    // as if killed between the two files of `a`, and in the middle of writing `b`
    let file = p.top.join("state/batch.jsonl");
    let full = String::from_utf8(fs::read(&file).unwrap()).unwrap();
    let keep: Vec<&str> = full
        .lines()
        .filter(|l| {
            !["\"done\"", "\"ran\""]
                .iter()
                .any(|w| l.contains(&format!("\"t\":{w}")))
        })
        .collect();
    let journal = keep.join("\n") + "\n";
    fs::write(&file, &journal).unwrap();
    let out = p.out();
    fs::remove_file(out.join("a.HEIC")).unwrap();
    fs::remove_file(out.join("b.HEIC")).unwrap();
    fs::remove_file(out.join(books::RESULTS)).unwrap();
    // `b.MOV` is now somebody else's
    fs::write(out.join("b.MOV"), movie(5)).unwrap();
    fs::write(out.join(".stillmoves-1-1.part"), b"half").unwrap();
    fs::write(out.join("mine.part"), b"mine").unwrap();
    let j = Job::open(&p.top.join("state")).unwrap().unwrap();
    j.tidy();
    assert_eq!(p.results(), ["b.MOV", "mine.part"]);
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(
        p.results(),
        [
            "a.HEIC",
            "a.MOV",
            "b (2).HEIC",
            "b (2).MOV",
            "b.MOV",
            "mine.part"
        ]
    );
}

#[test]
fn the_new_folder_disappears() {
    let p = Place::new("gone");
    for i in 0..4 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let j = p.job();
    // pause after the first few
    let c = Control::default();
    c.stop();
    assert_eq!(j.run(&c, &mut |_| {}), Stop::Paused);
    assert_eq!(j.tally().done, 0);
    // moved away once something is in it
    p.put("5.heic", &samsung(5));
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(j.retry(&all(), &c).unwrap(), 0);
    let f = look(&[&p.src]);
    let s = f.source();
    let j = Job::create(&p.top.join("state"), f, &s, &p.out()).unwrap();
    fs::remove_dir_all(p.out()).unwrap();
    fs::write(p.out(), b"now a file").unwrap();
    assert_eq!(run(&j), Stop::DestDenied);
    // elsewhere it goes on
    let to = p.top.join("elsewhere/new");
    assert!(j.set_dest(&to).is_ok());
    assert_eq!(run(&j), Stop::DestGone, "the folder above is not made up");
    fs::create_dir(p.top.join("elsewhere")).unwrap();
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(tree(&to).len(), 12, "5 pairs, marker and book");
    assert_eq!(j.dests(), [to]);
}

#[test]
fn the_originals_disappear() {
    let p = Place::new("unplugged");
    for i in 0..4 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let j = p.job();
    fs::rename(&p.src, p.top.join("away")).unwrap();
    assert_eq!(run(&j), Stop::SourceGone);
    assert_eq!((j.tally().pending, j.tally().failed), (4, 0));
    fs::rename(p.top.join("away"), &p.src).unwrap();
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(j.tally().done, 4);
}

#[test]
fn odd_names() {
    let p = Place::new("odd");
    let mut names: Vec<OsString> = vec![
        "妈妈的生日 🎂 (1)(2).heic".into(),
        " leading and trailing .heic".into(),
        "a.b.c.heic".into(),
        "e\u{301}te\u{301}.heic".into(),
        "-rf.heic".into(),
        "%20&#x3c;b&gt;.heic".into(),
        format!("{}.heic", "长".repeat(83)).into(),
    ];
    if cfg!(unix) {
        names.push("quote\"back\\slash\nline: * ?.heic".into());
        names.push("CON.heic".into());
    }
    for (i, n) in names.iter().enumerate() {
        write(p.src.join(n), &samsung(i as u32));
    }
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(j.tally().done, names.len() as u64, "{:?}", codes(&j));
    for n in &names {
        let mut stem = Path::new(n).file_stem().unwrap().to_os_string();
        stem.push(".MOV");
        assert!(p.out().join(&stem).is_file(), "{stem:?}");
    }
}

#[test]
fn what_gets_lost_is_forecast_and_reported() {
    let blocks: &[(&str, &[u8], bool)] = &[
        ("Image_UTC_Data", b"1735689600000", false),
        ("MCC_Data", b"310", false),
        ("Watermark_Info", b"x", false),
        ("Color_Display_P3", b"x", false),
        ("Camera_Capture_Mode_Info", b"1", false),
        ("SoundShot_Meta_Info", b"zz", true),
        ("DualShot_Depth_Map_1", b"zz", true),
        ("SingleShot_Meta_Data", b"zz", true),
        (
            "PhotoEditor_Re_Edit_Data",
            b"{\"originalPath\":\"/a\",\"isNotReEdit\":true}",
            false,
        ),
        (
            "PhotoEditor_Re_Edit_Data",
            b"{\"originalPath\":\"/a\"}",
            true,
        ),
        (
            "PhotoEditor_Re_Edit_Data",
            b"{\"isNotReEdit\":true,\"x\":1}",
            true,
        ),
        ("Original_Path_Hash_Key", b"abc", true),
        ("Something_New", b"abc", true),
    ];
    let p = Place::new("lost");
    for (i, (name, value, _)) in blocks.iter().enumerate() {
        p.put(
            &format!("{i:02}.jpg"),
            &samsung_jpeg(i as u32, &[(0x0b40, name, value)]),
        );
    }
    p.put(
        "both.jpg",
        &samsung_jpeg(
            99,
            &[
                (0x0b40, blocks[8].0, blocks[8].1),
                (0x0b41, "Original_Path_Hash_Key", b"a"),
            ],
        ),
    );
    let want = blocks.iter().filter(|b| b.2).count() as u64;
    let f = look(&[&p.src]);
    assert_eq!(f.tally().keep, want, "forecast");
    let kinds = f.tally().keep_by;
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    let t = j.tally();
    assert_eq!((t.done, t.keep), (14, want), "report");
    assert_eq!(
        t.keep_by, kinds,
        "the forecast says the same as the converter"
    );
    let keep = j.losses(
        &Filter {
            kinds: vec!["keep".into()],
            text: String::new(),
        },
        0,
        100,
    );
    assert_eq!(keep.shown, want);
    for r in keep.rows {
        assert!(blocks[r.name[..2].parse::<usize>().unwrap()].2, "{r:?}");
    }
    let sound = j.losses(
        &Filter {
            kinds: vec!["samsung_sound".into()],
            text: String::new(),
        },
        0,
        100,
    );
    assert_eq!(sound.shown, 1);
}

/// An XMP packet with a container directory of a shape that Android's media library does not read.
fn odd_xmp() -> Vec<u8> {
    br#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:Container="http://ns.google.com/photos/1.0/container/" xmlns:Item="http://ns.google.com/photos/1.0/container/item/"><Container:Directory><rdf:Seq><!-- odd --><rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="image/heic" Item:Semantic="Primary" Item:Length="0"/></rdf:li></rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>"#.to_vec()
}

#[test]
fn hints_are_shown_and_are_no_reason_to_keep_the_original() {
    let p = Place::new("hints");
    // an unusual description and no time: two hints
    let photo = Photo {
        exif: Some(exif("Apple", Some(&uuid(1)))),
        xmp: vec![(true, odd_xmp())],
        ..Photo::default()
    };
    p.put("odd.HEIC", &photo.build());
    p.put("odd.MOV", &movie(1));
    p.put("usual.HEIC", &still(2));
    p.put("usual.MOV", &movie(2));
    // the time comes from Samsung's own data
    let clip = Clip {
        id: None,
        still: None,
        qt: false,
        ..Clip::default()
    }
    .build();
    let mut d = jpeg(None, None, false);
    d.extend(trailer(&[
        (1, "Image_UTC_Data", b"1693475235123"),
        (0x0a30, "MotionPhoto_Data", &clip),
    ]));
    p.put("time.jpg", &d);
    // something is lost here, and there is a hint
    p.put(
        "sound.jpg",
        &samsung_jpeg(3, &[(1, "SoundShot_Meta_Info", b"zz")]),
    );
    let only = |k: &str| Filter {
        kinds: vec![k.into()],
        text: String::new(),
    };
    let codes = |rows: Vec<stillmoves_batch::HintRow>| -> Vec<(String, Vec<String>)> {
        assert!(
            rows.iter()
                .flat_map(|r| &r.notes)
                .all(|n| !n.important && !n.detail.is_empty())
        );
        rows.into_iter()
            .map(|r| (r.name, r.notes.into_iter().map(|n| n.code).collect()))
            .collect()
    };

    let f = look(&[&p.src]);
    let (before, listed) = (f.tally(), codes(f.hints(&all(), 0, 99).rows));
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    let t = j.tally();
    assert_eq!((t.done, t.failed, t.before), (4, 0, 0));
    assert_eq!(
        (&before.hint_by, before.hinted),
        (&t.hint_by, t.hinted),
        "the forecast says the same"
    );
    assert_eq!(listed, codes(j.hints(&all(), 0, 99).rows));
    assert_eq!(
        t.hint_by.get("android_mark_unusual"),
        Some(&1),
        "{listed:?}"
    );
    assert_eq!(
        t.hint_by.get("time_from_samsung_data"),
        Some(&1),
        "{listed:?}"
    );
    assert_eq!(
        codes(j.hints(&only("android_mark_unusual"), 0, 99).rows)[0].0,
        "odd.HEIC"
    );

    // only the lost sound counts
    assert_eq!((before.keep, t.keep), (1, 1));
    assert_eq!(t.keep_by.keys().collect::<Vec<_>>(), ["samsung_sound"]);
    let keep: Vec<String> = j
        .losses(&only("keep"), 0, 99)
        .rows
        .into_iter()
        .map(|r| r.name)
        .collect();
    assert_eq!(keep, ["sound.jpg"]);
    for r in j.losses(&all(), 0, 99).rows {
        assert!(
            r.notes.iter().all(|n| !t.hint_by.contains_key(&n.code)),
            "{r:?}"
        );
    }

    // hints survive the journal, and are known again for results that are there already
    drop(j);
    assert_eq!(
        Job::open(&p.top.join("state"))
            .unwrap()
            .unwrap()
            .tally()
            .hint_by,
        t.hint_by
    );
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(
        (j.tally().known, &j.tally().hint_by, j.tally().keep),
        (4, &t.hint_by, 1)
    );

    // notes from before there were hints: still read, and the scan supplies them
    drop(j);
    let without = |file: &Path| {
        let text = fs::read_to_string(file).unwrap();
        let mut n = 0;
        let lines = text.lines().filter(|l| !l.is_empty()).map(|l| {
            let mut v: serde_json::Value = serde_json::from_str(l).unwrap();
            n += usize::from(v.as_object_mut().unwrap().remove("hints").is_some());
            if let Some(e) = v.get_mut("e").and_then(|e| e.as_object_mut()) {
                n += usize::from(e.remove("hints").is_some());
            }
            v.to_string() + "\n"
        });
        let new: String = lines.collect();
        assert!(n >= 4, "{file:?}");
        fs::write(file, new).unwrap();
    };
    without(&p.top.join("state/batch.jsonl"));
    without(&p.out().join(books::RESULTS));
    let old = Job::open(&p.top.join("state")).unwrap().unwrap().tally();
    assert_eq!((old.done, old.keep, old.hinted), (4, 1, 0));
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!((j.tally().known, j.tally().hint_by), (4, t.hint_by));
}

#[test]
fn copies_are_paired_with_their_own_movie() {
    let p = Place::new("copies");
    // the same number with other content: edited copies
    let other = |n: u32| {
        Photo {
            exif: Some(exif("Apple", Some(&uuid(1)))),
            xmp: vec![(true, tag(n))],
            ..Photo::default()
        }
        .build()
    };
    let other_movie = |k: &'static str| {
        Clip {
            id: Some(uuid(1)),
            keys: vec![k],
            ..Clip::default()
        }
        .build()
    };
    p.put("x/IMG_1.HEIC", &other(1));
    p.put("x/IMG_1.MOV", &other_movie("a"));
    p.put("y/IMG_1.HEIC", &other(2));
    p.put("y/IMG_1.MOV", &other_movie("b"));
    p.put("x/IMG_E1.HEIC", &other(3));
    p.put("x/IMG_E1.MOV", &other_movie("c"));
    // numbers in another case still match
    p.put(
        "z/a.HEIC",
        &Photo {
            exif: Some(exif("Apple", Some("ABCDEFAB-2222-4333-8444-555555555555"))),
            ..Photo::default()
        }
        .build(),
    );
    p.put(
        "z/a.MOV",
        &Clip {
            id: Some("abcdefab-2222-4333-8444-555555555555".into()),
            ..Clip::default()
        }
        .build(),
    );
    // already came from a Samsung phone
    p.put(
        "done/s.HEIC",
        &Photo {
            exif: Some(exif("samsung", Some(&uuid(9)))),
            ..Photo::default()
        }
        .build(),
    );
    p.put("done/s.MOV", &movie(9));
    // an ordinary movie
    p.put(
        "trip.mov",
        &Clip {
            id: None,
            ..Clip::default()
        }
        .build(),
    );
    let j = p.job();
    assert_eq!(
        (j.tally().to_samsung, j.counts().live, j.counts().videos),
        (4, 1, 1)
    );
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(
        p.results().iter().filter(|n| n.ends_with(".heic")).count(),
        4
    );
}

#[test]
fn imports_are_remembered() {
    let p = Place::new("import");
    p.put("a.heic", &samsung(1));
    p.put("b.heic", &samsung(2));
    p.put("x.HEIC", &still(3));
    p.put("x.MOV", &movie(3));
    let j = p.job();
    assert!(j.to_import().is_empty());
    run(&j);
    let l = j.to_import();
    assert_eq!(l.len(), 2);
    j.importing(&l[0]).unwrap();
    j.import_ended(&l[0], true).unwrap();
    drop(j);
    let j = Job::open(&p.top.join("state")).unwrap().unwrap();
    assert_eq!((j.to_import().len(), j.tally().imported), (1, 1));
}

#[cfg(unix)]
mod unix {
    use super::*;
    use std::os::unix::fs::{PermissionsExt, symlink};

    fn mode(p: &Path, m: u32) {
        fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
    }

    #[test]
    fn links_are_not_followed() {
        let p = Place::new("links");
        p.put("d/a.heic", &samsung(1));
        symlink(&p.src, p.src.join("d/loop")).unwrap();
        symlink(p.src.join("d"), p.src.join("same")).unwrap();
        symlink(p.src.join("d/a.heic"), p.src.join("b.heic")).unwrap();
        symlink("nowhere", p.src.join("broken")).unwrap();
        let f = look(&[&p.src]);
        assert_eq!((f.counts.links, f.tally().total), (4, 1));
        // chosen by the user, a link does count
        let l = p.top.join("link");
        symlink(&p.src, &l).unwrap();
        assert_eq!(look(&[&l]).roots, vec![p.src.clone()]);
    }

    #[test]
    fn pipes_do_not_block() {
        let p = Place::new("pipe");
        p.put("a.heic", &samsung(1));
        let ok = std::process::Command::new("mkfifo")
            .arg(p.src.join("x.heic"))
            .status();
        assert!(ok.unwrap().success());
        assert_eq!(look(&[&p.src]).counts.others, 1);
    }

    #[test]
    fn permissions() {
        let p = Place::new("perm");
        let a = p.put("a.heic", &samsung(1));
        p.put("ok.heic", &samsung(2));
        p.put("late.heic", &samsung(3));
        p.put("closed/deep/x.heic", &samsung(4));
        mode(&a, 0);
        mode(&p.src.join("closed"), 0);
        let j = p.job();
        mode(&p.src.join("late.heic"), 0);
        assert_eq!(run(&j), Stop::Finished);
        let c = codes(&j);
        assert_eq!(
            (c["a.heic"], c["closed"], c["late.heic"]),
            (Code::Denied, Code::Denied, Code::Denied)
        );
        assert_eq!(p.results(), ["ok.HEIC", "ok.MOV"]);
        assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 0);
        mode(&a, 0o600);
        mode(&p.src.join("late.heic"), 0o600);
        mode(&p.src.join("closed"), 0o700);
        assert_eq!(j.retry(&all(), &Control::default()).unwrap(), 3);
        assert_eq!(run(&j), Stop::Finished);
        assert_eq!((j.tally().done, codes(&j).len()), (4, 0));
        assert!(p.out().join("closed/deep/x.HEIC").is_file());
        let t = j.tally();
        drop(j);
        assert_eq!(Job::open(&p.top.join("state")).unwrap().unwrap().tally(), t);
    }

    #[test]
    fn the_new_place_is_read_only() {
        let p = Place::new("ro");
        p.put("a.heic", &samsung(1));
        p.put("sub/b.heic", &samsung(2));
        let f = look(&[&p.src]);
        mode(&p.top, 0o500);
        let ask = dest::propose(f.base.as_deref(), &f.roots, None, "x");
        let pictures = temp("ro-pictures");
        let there = dest::propose(f.base.as_deref(), &f.roots, Some(&pictures), "x");
        // never among the originals
        let inside = dest::propose(f.base.as_deref(), &f.roots, Some(&p.src), "x");
        mode(&p.top, 0o700);
        assert_eq!(
            (ask, there, inside),
            (None, Some(pictures.join("inx")), None)
        );
        fs::remove_dir_all(pictures).unwrap();
        let j = p.job();
        mode(&p.top, 0o500);
        let r = run(&j);
        mode(&p.top, 0o700);
        assert_eq!((r, j.tally().pending), (Stop::DestDenied, 2));
        // only one folder is closed
        fs::create_dir(p.out()).unwrap();
        mode(&p.out(), 0o500);
        assert_eq!(run(&j), Stop::DestDenied);
        mode(&p.out(), 0o700);
        let j2 = j;
        fs::create_dir(p.out().join("sub")).unwrap();
        mode(&p.out().join("sub"), 0o500);
        // not empty and without a marker now, so it is no longer ours; make it so again
        fs::remove_dir(p.out().join("sub")).unwrap();
        assert_eq!(run(&j2), Stop::Finished);
        mode(&p.out().join("sub"), 0o500);
        p.put("sub/c.heic", &samsung(5));
        let j = p.job();
        assert_eq!(run(&j), Stop::Finished);
        mode(&p.out().join("sub"), 0o700);
        assert_eq!(codes(&j)["c.heic"], Code::DestRefused);
        assert_eq!(j.tally().done, 2);
    }

    /// Other systems have other limits; on macOS this path is known to work.
    fn too_deep(p: &Path) {
        if cfg!(target_os = "macos") {
            panic!("{} bytes", p.as_os_str().len());
        }
    }

    #[test]
    fn paths_too_long() {
        let p = Place::new("long");
        // the originals just fit, the new folder's longer name does not
        let mut d = p.src.clone();
        let part = "d".repeat(200);
        while d.as_os_str().len() + 201 < 1000 {
            d.push(&part);
        }
        let room = 1016usize.saturating_sub(d.as_os_str().len() + 6);
        d.push("e".repeat(room.min(250)));
        if fs::create_dir_all(&d).is_err() {
            return too_deep(&d);
        }
        let f = d.join("a");
        if fs::write(&f, samsung(1)).is_err() {
            return too_deep(&f);
        }
        p.put("short.heic", &samsung(2));
        let j = p.job();
        assert_eq!(run(&j), Stop::Finished);
        if cfg!(target_os = "macos") {
            assert_eq!(codes(&j).get("a"), Some(&Code::TooLong), "{:?}", codes(&j));
        }
        assert!(p.out().join("short.HEIC").is_file());
    }
}
