//! One test for each thing the independent review found (2026-12-22).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod util;
use std::fs;
use std::path::{Path, PathBuf};
use stillmoves_batch::*;
use util::*;

struct Place {
    top: PathBuf,
    src: PathBuf,
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}
impl Place {
    fn new(name: &str) -> Self {
        let top = temp(name);
        let src = top.join("in");
        fs::create_dir(&src).unwrap();
        Self { top, src }
    }
    fn put(&self, name: &str, d: &[u8]) {
        write(self.src.join(name), d);
    }
    fn job(&self) -> Job {
        self.job_in(" (converted)")
    }
    fn job_in(&self, ending: &str) -> Job {
        let f = look(&self.src);
        let to = dest::propose(f.base.as_deref(), &f.roots, None, ending).unwrap();
        let s = f.source();
        Job::create(&self.top.join("state"), f, &s, &to).unwrap()
    }
    fn out(&self) -> PathBuf {
        self.top.join("in (converted)")
    }
    fn results(&self) -> Vec<String> {
        let all = tree(&self.out());
        let names = all.keys().map(|p| p.to_string_lossy().replace('\\', "/"));
        names.filter(|p| !p.starts_with(".stillmoves")).collect()
    }
}
fn look(p: &Path) -> Found {
    match scan(&[p.to_path_buf()], &Control::default(), &mut |_| {}) {
        ScanEnd::Done(f) => *f,
        ScanEnd::Stopped => panic!(),
    }
}
fn run(j: &Job) -> Stop {
    j.run(&Control::default(), &mut |_| {})
}
fn import(j: &Job) -> usize {
    let l = j.to_import();
    for x in &l {
        j.importing(x).unwrap();
        j.import_ended(x, true).unwrap();
    }
    l.len()
}
fn kinds(k: &[&str]) -> Filter {
    Filter {
        kinds: k.iter().map(|k| k.to_string()).collect(),
        text: String::new(),
    }
}
fn clip() -> Vec<u8> {
    Clip { id: None, still: None, qt: false, ..Clip::default() }.build()
}
/// A motion photo in Google's format, without Samsung's trailer.
fn google(exif: Option<&[u8]>) -> Vec<u8> {
    let c = clip();
    let mut d = jpeg(exif, Some(&motion_xmp("image/jpeg", c.len(), 5)), false);
    d.extend(&c);
    d
}

#[test]
fn nothing_is_imported_twice() {
    let p = Place::new("r-import");
    for i in 0..3 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    // the same photo again under another name and in another folder
    p.put("copy/other name.heic", &samsung(0));
    let j = p.job();
    run(&j);
    assert_eq!(import(&j), 3);
    assert_eq!((j.to_import().len(), j.tally().imported), (0, 3));
    drop(j);

    p.put("new.heic", &samsung(9));
    let j = p.job();
    run(&j);
    let t = j.tally();
    assert_eq!((t.done, t.imported, j.to_import().len()), (4, 3, 1));
    drop(j);

    // the program's own notes are lost: the new folder remembers
    fs::remove_dir_all(p.top.join("state")).unwrap();
    let j = p.job();
    run(&j);
    assert_eq!((j.tally().imported, import(&j)), (3, 1));
    drop(j);

    // the new folder is lost: the program remembers
    fs::remove_dir_all(p.out()).unwrap();
    let j = p.job();
    run(&j);
    assert_eq!((j.tally().imported, j.to_import().len()), (4, 0));
}

#[test]
fn an_import_that_was_cut_off_is_not_repeated_silently() {
    let p = Place::new("r-cut");
    for i in 0..3 {
        p.put(&format!("{i}.heic"), &samsung(i));
    }
    let j = p.job();
    run(&j);
    let l = j.to_import();
    j.importing(&l[0]).unwrap(); // … and the program dies
    j.importing(&l[1]).unwrap();
    j.import_ended(&l[1], false).unwrap(); // Photos said no
    drop(j);
    let j = Job::open(&p.top.join("state")).unwrap().unwrap();
    let t = j.tally();
    assert_eq!((t.imported, t.unsure, t.unsure_name.as_deref()), (0, 1, Some("0")));
    let left: Vec<_> = j.to_import().into_iter().map(|x| x.photo).collect();
    assert_eq!(left, [p.out().join("1.HEIC"), p.out().join("2.HEIC")]);
}

#[test]
fn the_overview_says_what_the_result_says() {
    let p = Place::new("r-forecast");
    // an iPhone photo without a place whose movie has one
    let keys = vec![
        "com.apple.quicktime.location.ISO6709",
        "com.apple.quicktime.creationdate",
        "com.apple.quicktime.model",
        "com.apple.quicktime.camera.lens_model",
    ];
    p.put("i.HEIC", &still(1));
    p.put("i.MOV", &Clip { id: Some(uuid(1)), keys, ..Clip::default() }.build());
    // a Samsung photo without a time, whose own time stamp makes no sense
    let mut d = jpeg(None, None, false);
    d.extend(trailer(&[(1, "Image_UTC_Data", b"garbage"), (0x0a30, "MotionPhoto_Data", &clip())]));
    p.put("notime.jpg", &d);
    let mut d = jpeg(Some(&exif("samsung", None)), None, false);
    d.extend(b"UNLISTED DATA");
    d.extend(trailer(&[(0x0a30, "MotionPhoto_Data", &clip())]));
    p.put("gap.jpg", &d);
    p.put("sound.jpg", &samsung_jpeg(3, &[(1, "SoundShot_Meta_Info", b"zz")]));
    let before = look(&p.src).tally();
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    let after = j.tally();
    assert_eq!(after.done, 4);
    assert!(before.keep >= 3 && before.keep_by.contains_key("movie_location"), "{before:?}");
    assert_eq!((before.keep, &before.keep_by, before.minor), (after.keep, &after.keep_by, after.minor));
}

#[test]
fn other_makers_wait_and_samsung_does_not() {
    let p = Place::new("r-makers");
    p.put("mi.jpg", &google(Some(&exif("Xiaomi", None))));
    p.put("px.jpg", &google(Some(&exif("Google", None))));
    p.put("nobody.jpg", &google(None));
    // Samsung without its trailer, with its trailer but no name, and as usual
    p.put("s1.jpg", &google(Some(&exif("samsung", None))));
    let mut d = jpeg(None, None, false);
    d.extend(trailer(&[(0x0a30, "MotionPhoto_Data", &clip())]));
    p.put("s2.jpg", &d);
    p.put("s3.heic", &samsung(1));
    p.put("s4.heic", &samsung_heic(&Photo { exif: None, ..Photo::default() }, &Clip { id: None, still: None, qt: false, ..Clip::default() }));
    let j = p.job();
    let t = j.tally();
    assert_eq!((t.to_iphone, t.before_by.get("coming")), (4, Some(&3)));
    let row = &j.problems(&kinds(&["coming"]), 0, 9).rows[0];
    assert!(!row.retry);
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(p.results(), ["s1.JPG", "s1.MOV", "s2.JPG", "s2.MOV", "s3.HEIC", "s3.MOV", "s4.HEIC", "s4.MOV"]);
}

#[test]
fn what_was_converted_is_recognised_by_its_content() {
    let p = Place::new("r-again");
    p.put("a.jpg", &samsung_jpeg(1, &[]));
    p.put("i.HEIC", &still(4));
    p.put("i.MOV", &movie(4));
    assert_eq!(run(&p.job()), Stop::Finished);
    assert_eq!(p.results(), ["a.JPG", "a.MOV", "i.heic"]);
    // a new one that would take the first one's name, and the old ones renamed and moved
    p.put("a.heic", &samsung(2));
    p.put("moved/holiday.jpg", &samsung_jpeg(1, &[]));
    fs::remove_file(p.src.join("a.jpg")).unwrap();
    p.put("a.jpg", &samsung_jpeg(3, &[]));
    fs::rename(p.src.join("i.HEIC"), p.src.join("k.HEIC")).unwrap();
    let j = p.job();
    assert_eq!(run(&j), Stop::Finished);
    let t = j.tally();
    assert_eq!((t.done, t.known), (4, 2));
    let made = p.results();
    assert_eq!(made.len(), 7, "{made:?}");
    // without the book the names are enough, as long as they are the same
    fs::remove_file(p.out().join(books::RESULTS)).unwrap();
    let all = tree(&p.out()).len();
    fs::remove_dir_all(p.src.join("moved")).unwrap();
    fs::rename(p.src.join("k.HEIC"), p.src.join("i.HEIC")).unwrap();
    assert_eq!(run(&p.job()), Stop::Finished);
    assert_eq!(tree(&p.out()).len(), all + 1, "only the book itself is new");
}

#[test]
fn the_first_example_of_the_review() {
    let p = Place::new("r-sibling");
    p.put("a.jpg", &samsung_jpeg(1, &[]));
    run(&p.job());
    p.put("a.heic", &samsung(2));
    run(&p.job());
    let made = p.results();
    assert_eq!(made.len(), 4, "{made:?}");
    // also without the book
    fs::remove_file(p.out().join(books::RESULTS)).unwrap();
    run(&p.job());
    assert_eq!(p.results(), made);
}

#[test]
fn a_result_the_user_deleted_is_made_again() {
    let p = Place::new("r-deleted");
    p.put("a.heic", &samsung(1));
    run(&p.job());
    fs::remove_file(p.out().join("a.HEIC")).unwrap();
    let j = p.job();
    run(&j);
    assert_eq!((j.tally().known, p.results()), (0, vec!["a.HEIC".to_string(), "a.MOV".into()]));
}

#[test]
fn the_language_does_not_matter() {
    let p = Place::new("r-language");
    p.put("a.heic", &samsung(1));
    run(&p.job_in(dest::ENDINGS[0]));
    let j = p.job_in(dest::ENDINGS[1]);
    assert_eq!(j.dest(), p.top.join(format!("in{}", dest::ENDINGS[0])));
    run(&j);
    assert_eq!(j.tally().known, 1);
    assert!(!p.out().exists());
}

#[test]
fn trying_these_again_tries_only_these() {
    let p = Place::new("r-retry");
    for i in 0..200 {
        p.put(&format!("{i:03}.heic"), &samsung(i));
    }
    for ended in [true, false] {
        let j = p.job();
        let first = p.src.join("000.heic");
        let good = fs::read(&first).unwrap();
        fs::remove_file(&first).unwrap();
        let c = Control::default();
        assert_eq!(j.run(&c, &mut |_| c.stop()), Stop::Paused);
        if ended {
            j.hold(true).unwrap();
            assert!(j.closed());
        }
        let a = j.tally();
        assert_eq!(a.failed, 1);
        let waiting = a.left + a.pending;
        assert!(waiting > 0);
        // nothing solved: everything as it was
        assert_eq!(j.retry(&kinds(&["missing"]), &Control::default()).unwrap(), 0);
        assert_eq!((j.tally().left, j.tally().pending), (a.left, a.pending));
        write(&first, &good);
        assert_eq!(j.retry(&kinds(&["missing"]), &Control::default()).unwrap(), 1);
        drop(j);
        // also if the program was closed in between
        let j = Job::open(&p.top.join("state")).unwrap().unwrap();
        assert_eq!(run(&j), Stop::Finished);
        let b = j.tally();
        assert_eq!((b.done, b.failed, b.left, b.pending), (a.done + 1, 0, waiting, 0));
        // only a batch the user has ended is over with some left
        assert_eq!(j.closed(), ended);
        // "go on with the rest"
        j.take().unwrap();
        assert_eq!(run(&j), Stop::Finished);
        assert_eq!((j.tally().done, j.tally().left, j.closed()), (200, 0, true));
        fs::remove_dir_all(p.out()).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn pictures_may_be_a_link_to_the_originals() {
    let top = temp("r-link");
    let disk = top.join("disk");
    write(disk.join("a.heic"), &samsung(1));
    let pictures = top.join("Pictures");
    std::os::unix::fs::symlink(&disk, &pictures).unwrap();
    let f = look(&disk);
    assert_eq!(dest::propose(None, &f.roots, Some(&pictures), " x"), None);
    // a link elsewhere is fine
    fs::remove_file(&pictures).unwrap();
    fs::create_dir(top.join("other")).unwrap();
    std::os::unix::fs::symlink(top.join("other"), &pictures).unwrap();
    assert_eq!(dest::propose(None, &f.roots, Some(&pictures), " x"), Some(pictures.join("disk x")));
    fs::remove_dir_all(top).unwrap();
}
