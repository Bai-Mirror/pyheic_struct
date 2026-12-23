//! Real small disks: full, pulled out, and with other file systems. macOS only, needs `hdiutil`.
//! Run with `cargo test -p stillmoves-batch --test disks -- --ignored --test-threads 1`.
#![cfg(target_os = "macos")]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod util;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use stillmoves_batch::*;
use util::*;

struct Disk {
    at: PathBuf,
    image: PathBuf,
}
fn sh(c: &str, a: &[&str]) -> bool {
    let o = Command::new(c).args(a).output().unwrap();
    if !o.status.success() {
        eprintln!("{c} {a:?}: {}", String::from_utf8_lossy(&o.stderr));
    }
    o.status.success()
}
impl Disk {
    fn new(top: &Path, name: &str, fs_: &str, size: &str) -> Self {
        let image = top.join(format!("{name}.dmg"));
        let at = top.join(name);
        fs::create_dir(&at).unwrap();
        let i = image.to_str().unwrap();
        assert!(sh(
            "hdiutil",
            &[
                "create", "-quiet", "-size", size, "-fs", fs_, "-volname", "SMTEST", i
            ]
        ));
        let d = Self { at, image };
        d.plug();
        d
    }
    fn plug(&self) {
        let (i, m) = (self.image.to_str().unwrap(), self.at.to_str().unwrap());
        assert!(sh(
            "hdiutil",
            &[
                "attach",
                "-quiet",
                "-nobrowse",
                "-owners",
                "off",
                "-mountpoint",
                m,
                i
            ]
        ));
    }
    fn pull(&self) {
        assert!(sh(
            "hdiutil",
            &["detach", "-quiet", "-force", self.at.to_str().unwrap()]
        ));
    }
}
impl Drop for Disk {
    fn drop(&mut self) {
        let _ = Command::new("hdiutil")
            .args(["detach", "-quiet", "-force"])
            .arg(&self.at)
            .output();
    }
}

fn job(top: &Path, src: &Path, to: &Path) -> Job {
    let ScanEnd::Done(f) = scan(&[src.to_path_buf()], &Control::default(), &mut |_| {}) else {
        panic!()
    };
    let s = f.source();
    Job::create(&top.join("state"), *f, &s, to).unwrap()
}
fn run(j: &Job) -> Stop {
    j.run(&Control::default(), &mut |_| {})
}
fn whole(out: &Path) -> usize {
    let mut n = 0;
    for (p, _) in tree(out) {
        let name = p.to_string_lossy().into_owned();
        if name.starts_with(".fseventsd") || name.contains("/._") || name.starts_with("._") {
            continue;
        }
        assert!(!name.ends_with(".part"), "{name}");
        if name.ends_with(".HEIC") {
            n += 1;
            let h = out.join(&p);
            let a = motion_core::inspect_file(&h).unwrap();
            let b = motion_core::inspect_video_file(&h.with_extension("MOV")).unwrap();
            assert!(a.issue.is_none() && a.content_id == b.content_id);
        }
    }
    n
}

#[test]
#[ignore]
fn full_disk_then_somewhere_else() {
    let top = temp("full");
    let src = top.join("in");
    // 40 photos of 200 KB for a disk of 5 MB
    for i in 0..40 {
        let mut d = Photo {
            exif: Some(exif("samsung", None)),
            xmp: vec![(true, [tag(i), vec![b' '; 200_000]].concat())],
            ..Photo::default()
        }
        .build();
        let c = Clip {
            id: None,
            still: None,
            qt: false,
            ..Clip::default()
        }
        .build();
        let at = d.len() as u32 + 8;
        let v = [&b"mpv2"[..], &be(&[at, c.len() as u32])].concat();
        d.extend(bx(
            b"mpvd",
            &[c, bx(b"sefd", &samsung_trailer(&v))].concat(),
        ));
        write(src.join(format!("{i}.heic")), &d);
    }
    let before = tree(&src);
    let disk = Disk::new(&top, "small", "HFS+", "5m");
    let j = job(&top, &src, &disk.at.join("new"));
    assert_eq!(run(&j), Stop::DiskFull);
    let t = j.tally();
    assert!(t.done > 5 && t.pending > 5 && t.failed == 0, "{t:?}");
    assert_eq!(whole(&disk.at.join("new")) as u64, t.done);
    // still full
    assert_eq!(run(&j), Stop::DiskFull);
    let other = top.join("other");
    j.set_dest(&other).unwrap();
    assert_eq!(run(&j), Stop::Finished);
    let t = j.tally();
    assert_eq!((t.done, t.failed), (40, 0));
    assert_eq!(whole(&disk.at.join("new")) + whole(&other), 40);
    assert_eq!(j.dests().len(), 2);
    assert!(before == tree(&src));
    drop(disk);
    fs::remove_dir_all(top).unwrap();
}

/// The journal's own disk is full: the run stops, and what is written stays readable.
#[test]
#[ignore]
fn no_space_for_the_journal() {
    let top = temp("nojournal");
    let src = top.join("in");
    for i in 0..300 {
        write(src.join(format!("{i}.heic")), &samsung(i));
    }
    let disk = Disk::new(&top, "small", "MS-DOS", "2m");
    let ScanEnd::Done(f) = scan(std::slice::from_ref(&src), &Control::default(), &mut |_| {})
    else {
        panic!()
    };
    let (s, state) = (f.source(), disk.at.join("state"));
    let j = Job::create(&state, *f, &s, &top.join("new")).unwrap();
    // fill the disk to the last block
    for size in [1 << 16, 4096, 512] {
        let mut n = 0;
        while fs::write(disk.at.join(format!("fill{size}-{n}")), vec![1; size]).is_ok() {
            n += 1;
        }
    }
    assert_eq!(run(&j), Stop::Journal);
    let done = j.tally().done;
    assert!(done < 300);
    drop(j);
    for e in fs::read_dir(&disk.at).unwrap().flatten() {
        if e.file_name().to_string_lossy().starts_with("fill") {
            fs::remove_file(e.path()).unwrap();
        }
    }
    let j = Job::open(&state).unwrap().unwrap();
    assert_eq!(j.tally().done, done);
    assert_eq!(run(&j), Stop::Finished);
    assert_eq!(whole(&top.join("new")), 300);
    drop(disk);
    fs::remove_dir_all(top).unwrap();
}

#[test]
#[ignore]
fn pulled_out_while_working() {
    for from_source in [false, true] {
        let top = temp("pulled");
        let disk = Disk::new(&top, "stick", "ExFAT", "20m");
        let (src, out) = if from_source {
            (disk.at.join("in"), top.join("new"))
        } else {
            (top.join("in"), disk.at.join("new"))
        };
        for i in 0..300 {
            write(src.join(format!("{i}.heic")), &samsung(i));
        }
        let j = job(&top, &src, &out);
        let mut pulled = false;
        let r = j.run(&Control::default(), &mut |l| {
            if l.done > 20 && !pulled {
                pulled = true;
                disk.pull();
            }
        });
        assert!(pulled);
        let want = if from_source {
            Stop::SourceGone
        } else {
            Stop::DestGone
        };
        let t = j.tally();
        assert_eq!(
            (r, t.failed),
            (want, 0),
            "{t:?} {:?}",
            j.problems(&Filter::default(), 0, 5)
        );
        // nothing was written to where the disk used to be
        assert_eq!(fs::read_dir(&disk.at).unwrap().count(), 0);
        assert_eq!(run(&j), want);
        drop(j);
        disk.plug();
        let j = Job::open(&top.join("state")).unwrap().unwrap();
        assert_eq!(run(&j), Stop::Finished);
        assert_eq!((j.tally().done, whole(&out)), (300, 300));
        drop(disk);
        fs::remove_dir_all(top).unwrap();
    }
}

#[test]
#[ignore]
fn memory_cards_and_names_they_refuse() {
    for kind in ["ExFAT", "MS-DOS"] {
        let top = temp("card");
        let src = top.join("in");
        for (i, n) in [
            "12:30 \"x\"?.heic",
            "a|b/c<d>.heic",
            "ok.heic",
            "OK.jpg",
            "dots...heic",
        ]
        .iter()
        .enumerate()
        {
            write(src.join(n), &samsung(i as u32));
        }
        let disk = Disk::new(&top, "card", kind, "40m");
        let out = disk.at.join("new");
        let j = job(&top, &src, &out);
        assert_eq!(run(&j), Stop::Finished);
        assert_eq!(
            j.tally().done,
            5,
            "{kind} {:?}",
            j.problems(&Filter::default(), 0, 9)
        );
        let first = tree(&out);
        assert_eq!(run(&job(&top, &src, &out)), Stop::Finished);
        assert_eq!(
            first.len(),
            tree(&out).len(),
            "{kind}: a second run made more files"
        );
        // a whole card as the source: no folder next to it, so not on it at all
        let ScanEnd::Done(f) = scan(
            std::slice::from_ref(&disk.at),
            &Control::default(),
            &mut |_| {},
        ) else {
            panic!()
        };
        assert_eq!(f.counts.ours, 1);
        drop(disk);
        fs::remove_dir_all(top).unwrap();
    }
}
