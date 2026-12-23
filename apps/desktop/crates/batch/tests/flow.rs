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
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use stillmoves_batch::*;
use util::*;

type Hook = Box<dyn Fn(&Path) + Sync + Send>;

/// A folder that plays the trash.
struct Bin {
    dir: PathBuf,
    none: bool,
    /// So many bytes fit; more is not taken.
    limit: u64,
    off: bool,
    /// The file is gone for good, whatever the answer is.
    eats: &'static str,
    /// Says where files went, as macOS does.
    tells: bool,
    /// Refuses files with this ending.
    refuses: &'static str,
    says: &'static str,
    /// Just before a file goes, and just after.
    before: Option<Hook>,
    after: Option<Hook>,
    asked: Option<Hook>,
    got: Mutex<Vec<PathBuf>>,
}
impl Bin {
    fn new(p: &Place) -> Self {
        let dir = p.top.join("trash");
        fs::create_dir_all(&dir).unwrap();
        Self {
            dir,
            none: false,
            limit: u64::MAX,
            off: false,
            eats: "-",
            tells: true,
            refuses: "-",
            says: "no",
            before: None,
            after: None,
            asked: None,
            got: Mutex::default(),
        }
    }
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.got.lock().unwrap().iter().map(|p| name(p)).collect();
        v.sort();
        v
    }
}
impl Bin {
    fn has(&self, f: &Path) -> bool {
        if let Some(h) = &self.asked {
            h(f);
        }
        !self.none
    }
}
impl Trash for Bin {
    fn room(&self, files: &[&Path]) -> Room {
        assert!(
            !files.is_empty(),
            "about nothing, Windows says that there is no bin"
        );
        if !files.iter().all(|f| self.has(f)) {
            return Room::None;
        }
        if self.off {
            return Room::Off;
        }
        let size = |p: &Path| fs::metadata(p).map_or(0, |m| m.len());
        let used = fs::read_dir(&self.dir).unwrap();
        let used: u64 = used.map(|f| size(&f.unwrap().path())).sum();
        match used + files.iter().map(|f| size(f)).sum::<u64>() <= self.limit {
            true => Room::Yes,
            false => Room::Full,
        }
    }
    fn put(&self, f: &Path) -> Result<Option<PathBuf>, String> {
        assert!(
            f.starts_with(self.dir.parent().unwrap().join("in")),
            "{f:?}"
        );
        if let Some(h) = &self.before {
            h(f);
        }
        if f.to_string_lossy().ends_with(self.refuses) {
            return Err(self.says.into());
        }
        if f.to_string_lossy().ends_with(self.eats) {
            fs::remove_file(f).unwrap();
            return match self.tells {
                true => Ok(Some(self.dir.join("not there"))),
                false => Err("0x80004005".into()),
            };
        }
        let to = self
            .dir
            .join(format!("{} {}", self.got.lock().unwrap().len(), name(f)));
        fs::rename(f, &to).unwrap();
        self.got.lock().unwrap().push(f.into());
        if let Some(h) = &self.after {
            h(f);
        }
        Ok(self.tells.then_some(to))
    }
}

/// A list that plays Photos.
#[derive(Default)]
struct Shelf {
    closed: AtomicBool,
    refuses: &'static str,
    during: Option<Hook>,
    got: Mutex<Vec<(String, Option<String>)>>,
}
impl Shelf {
    fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .got
            .lock()
            .unwrap()
            .iter()
            .map(|x| x.0.clone())
            .collect();
        v.sort();
        v
    }
}
impl Photos for Shelf {
    fn allowed(&self, _: bool) -> bool {
        !self.closed.load(Ordering::SeqCst)
    }
    fn add(&self, photo: &Path, movie: &Path, album: Option<&str>) -> Result<(), String> {
        assert!(photo.is_file() && movie.is_file());
        assert_eq!(photo.file_stem(), movie.file_stem());
        if let Some(h) = &self.during {
            h(photo);
        }
        if !self.refuses.is_empty() && name(photo).starts_with(self.refuses) {
            return Err("PHPhotosErrorDomain 3302".into());
        }
        let l = (name(photo), album.map(String::from));
        self.got.lock().unwrap().push(l);
        Ok(())
    }
}

fn name(p: &Path) -> String {
    p.file_name().unwrap().to_string_lossy().into_owned()
}

struct Place {
    top: PathBuf,
    src: PathBuf,
}
impl Place {
    fn new(n: &str) -> Self {
        let top = temp(&format!("f-{n}"));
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
    fn state(&self) -> PathBuf {
        self.top.join("state")
    }
    fn look(&self) -> Found {
        look(std::slice::from_ref(&self.src))
    }
    fn job(&self, plan: Plan) -> Job {
        let f = self.look();
        let source = f.source();
        Job::begin_with(&self.state(), f, &source, &self.out(), plan).unwrap()
    }
    /// Files the user sees, below `at`.
    fn files(&self, at: &Path) -> Vec<String> {
        if !at.exists() {
            return vec![];
        }
        let mut v: Vec<String> = tree(at)
            .keys()
            .filter(|p| at.join(p).is_file())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .filter(|p| !p.starts_with(".stillmoves"))
            .collect();
        v.sort();
        v
    }
    fn originals(&self) -> Vec<String> {
        self.files(&self.src)
    }
    /// What a killed program would find: the notes as they are now, and the files as they are later.
    fn freeze(&self) -> Hook {
        let (from, to) = (self.state(), self.top.join("frozen"));
        Box::new(move |_| {
            // the first time only
            if !to.exists() {
                fs::create_dir(&to).unwrap();
                for f in ["batch.jsonl", "imported.txt"] {
                    let _ = fs::copy(from.join(f), to.join(f));
                }
            }
        })
    }
    fn thawed(&self) -> Job {
        Job::open(&self.top.join("frozen")).unwrap().unwrap()
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.top);
    }
}

fn look(roots: &[PathBuf]) -> Found {
    match scan(roots, &Control::default(), &mut |_| {}) {
        ScanEnd::Done(f) => *f,
        ScanEnd::Stopped => panic!("stopped"),
    }
}
fn work(j: &Job, photos: &Shelf, bin: &Bin) -> Stop {
    j.work(&Control::default(), photos, bin, &mut |_, _| {})
}
fn all() -> Filter {
    Filter::default()
}
fn why(j: &Job) -> BTreeMap<String, String> {
    let p = j.stays(&all(), 0, 1000);
    p.rows.into_iter().map(|r| (r.name, r.why)).collect()
}
fn trash() -> Plan {
    Plan {
        trash: true,
        ..Plan::default()
    }
}
fn beside() -> Plan {
    Plan {
        place: Where::Beside,
        suffix: "-照样".into(),
        ..Plan::default()
    }
}
fn library() -> Plan {
    Plan {
        place: Where::Library,
        album: Some("照样".into()),
        ..Plan::default()
    }
}
/// Photo and movie of one Live Photo.
fn live(p: &Place, stem: &str, n: u32) {
    p.put(&format!("{stem}.HEIC"), &still(n));
    p.put(&format!("{stem}.MOV"), &movie(n));
}
/// Loses a sound recording, which matters.
fn lossy(n: u32) -> Vec<u8> {
    samsung_jpeg(n, &[(0x0100, "SoundShot_Meta_Info", b"sound")])
}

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

/// The movie goes, and when it is the photo's turn, `then` happens, the trash is emptied and the photo is refused.
fn tear(p: &Place, photo: &'static str, then: Option<Hook>) -> Bin {
    let mut bin = Bin::new(p);
    let dir = bin.dir.clone();
    bin.before = Some(Box::new(move |f| {
        if name(f) == photo {
            if let Some(h) = &then {
                h(f);
            }
            fs::remove_dir_all(&dir).unwrap();
            fs::create_dir_all(&dir).unwrap();
        }
    }));
    bin.refuses = photo;
    bin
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
        PathBuf::from(&r.detail),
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

#[test]
fn killed_while_moving() {
    // after the movie, before the photo: the photo follows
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
    assert_eq!(
        (j.tally().moved, bin.names()),
        (1, vec!["b.HEIC".to_string()])
    );

    // the user does not go on with it, but the pair is not left torn apart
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
    j.settle(&bin);
    assert_eq!(bin.names(), ["b.HEIC"]);
    assert_eq!(p.originals(), ["c.heic"]);

    // killed before anything had gone: whole, so it stays when the user gives up, and goes if they go on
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
            assert_eq!(bin.names().len(), 2);
            continue;
        }
        j.hold(true).unwrap();
        j.settle(&bin);
        assert_eq!(p.originals(), ["b.HEIC", "b.MOV"]);
        let t = j.tally();
        assert_eq!((t.moved, t.stay_by.get("stopped")), (0, Some(&1)));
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

    // written down, but not begun: everything is checked and done as usual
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
    assert_eq!(bin.names(), ["b.HEIC", "b.MOV"]);
    assert_eq!(j.tally().moved, 1);

    // killed in between, and the other half was edited since: said, not moved
    let p = Place::new("kill4");
    live(&p, "b", 2);
    let j = p.job(trash());
    let bin = tear(&p, "b.HEIC", Some(p.freeze()));
    work(&j, &Shelf::default(), &bin);
    drop(j);
    p.put("b.HEIC", b"edited");
    let j = p.thawed();
    let bin = Bin::new(&p);
    assert_eq!(work(&j, &Shelf::default(), &bin), Stop::Finished);
    assert!(bin.names().is_empty());
    assert_eq!(j.tally().stay_by.get("split"), Some(&1));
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

    // the disk is pulled out in the middle: not lost, and it goes on when it is back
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
    assert_eq!((j.tally().moved, bin.names().len()), (1, 1));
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
