//! The real Recycle Bin of Windows, on a disk that was made for this and is thrown away afterwards. Only for the
//! build machine (see desktop.yml): nothing runs unless `STILLMOVES_REAL_BIN` names that disk, such as `S:\`, and
//! the disk has the file `stillmoves-test-disk.txt`. It is never the disk of the system. The same goes for
//! `STILLMOVES_LARGE_BIN`, a second disk for the test that needs plenty of room.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
mod cases;
use cases::{CASES, Case, LARGE_CAP, PAIR, PAIRS};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use stillmoves_trash::{Room, asked, begin, put, room};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::Shell::{
    SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND, SHEmptyRecycleBinW, SHQUERYRBINFO,
    SHQueryRecycleBinW,
};
use windows_core::HSTRING;

const MIB: usize = 1 << 20;
const BIN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
const POLICY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

const SMALL: &str = "STILLMOVES_REAL_BIN";
const LARGE: &str = "STILLMOVES_LARGE_BIN";

fn disk(which: &str) -> PathBuf {
    let d = std::env::var(which).expect("only on the build machine");
    let letter = d.chars().next().unwrap().to_ascii_uppercase();
    assert!(d.len() == 3 && d.ends_with(":\\") && letter != 'C', "{d}");
    let d = PathBuf::from(d);
    assert!(
        d.join("stillmoves-test-disk.txt").is_file(),
        "not the disk that was made for this"
    );
    d
}

fn run(program: &str, args: &[&str]) -> (bool, String) {
    let o = Command::new(program).args(args).output().unwrap();
    let text =
        String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    (o.status.success(), text)
}

struct Bin {
    disk: PathBuf,
    key: String,
}
impl Bin {
    fn new(which: &str) -> Self {
        let disk = disk(which);
        let (_, out) = run("mountvol", &[&disk.to_string_lossy()[..2], "/L"]);
        let id = &out[out.find('{').expect("a disk")..=out.find('}').unwrap()];
        let b = Self {
            key: format!(r"{BIN}\{id}"),
            disk,
        };
        b.empty();
        b
    }
    /// How many bytes and files Windows says are in there.
    fn holds(&self) -> Result<(i64, i64), String> {
        let root = HSTRING::from(self.disk.as_os_str());
        let mut info = SHQUERYRBINFO {
            cbSize: size_of::<SHQUERYRBINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the name and the numbers live through the call.
        let asked = unsafe { SHQueryRecycleBinW(&root, &mut info) };
        asked.map_err(|e| e.to_string())?;
        // copied, because the fields may not be aligned
        Ok((info.i64Size, info.i64NumItems))
    }
    /// Only the bin of the test disk, whose name goes along both times. It has to be empty afterwards, or none of
    /// the numbers would be right.
    fn empty(&self) {
        let root = HSTRING::from(self.disk.as_os_str());
        let quiet = SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND;
        // SAFETY: the name lives through the call.
        let said = unsafe { SHEmptyRecycleBinW(None, &root, quiet) };
        // it also complains if there was nothing to empty, so what counts is what is in there
        let mut left = String::new();
        for _ in 0..50 {
            left = match self.holds() {
                Ok((0, 0)) => return,
                Ok((size, count)) => format!("{count} files, {size} bytes"),
                Err(e) => e,
            };
            std::thread::sleep(Duration::from_millis(100));
        }
        panic!("the bin is not empty: {left}; emptying said {said:?}");
    }
    fn set(&self, c: &Case) {
        number(&self.key, "NukeOnDelete", Some(c.nuke.into()));
        number(&self.key, "MaxCapacity", c.cap);
        number(POLICY, "NoRecycleFiles", c.never.then_some(1));
        number(POLICY, "RecycleBinSize", c.percent);
    }
    fn file(&self, name: &str, mib: u64) -> PathBuf {
        let p = self.disk.join(name);
        let b = name.as_bytes()[0];
        fs::write(&p, vec![b; mib as usize * MIB]).unwrap();
        p
    }
}

fn number(key: &str, name: &str, v: Option<u32>) {
    match v {
        Some(v) => {
            let v = v.to_string();
            let a = ["add", key, "/v", name, "/t", "REG_DWORD", "/d", &v, "/f"];
            let (ok, text) = run("reg", &a);
            assert!(ok, "{text}");
        }
        // there may be nothing to remove
        None => drop(run("reg", &["delete", key, "/v", name, "/f"])),
    }
}

/// In a new process, because Windows reads the settings only once in each. Says what became of the group, and
/// where its files are now.
fn send(files: &[&Path]) -> (String, Vec<PathBuf>) {
    let list: Vec<String> = files.iter().map(|f| f.to_string_lossy().into()).collect();
    let o = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "child", "--nocapture"])
        .env("STILLMOVES_BIN_FILES", list.join("|"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    println!("{text}");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let after = |mark: &str| -> Vec<String> {
        let hits = text.lines().filter_map(|l| l.split_once(mark));
        hits.map(|(_, r)| r.trim().to_string()).collect()
    };
    let to = after("NOW-AT ").into_iter().map(PathBuf::from).collect();
    (after("ROOM ").remove(0), to)
}

#[test]
#[ignore = "started by the others"]
fn child() {
    let Ok(list) = std::env::var("STILLMOVES_BIN_FILES") else {
        return;
    };
    let disk = disk(SMALL);
    let files: Vec<&Path> = list.split('|').map(Path::new).collect();
    assert!(files.iter().all(|f| f.starts_with(&disk)));
    let r = room(&files);
    println!("\nROOM {r:?}");
    if r != Room::Yes && files.len() > 1 {
        return; // one of the two alone might fit, which nobody may try
    }
    for f in files {
        match put(f) {
            Ok(to) => println!("NOW-AT {}", to.expect("a place").display()),
            Err(e) => {
                assert_ne!(r, Room::Yes, "{e}");
                println!("REFUSED {e}");
            }
        }
    }
}

/// One after the other: they share the disk and its settings.
#[test]
#[ignore = "uses the real Recycle Bin; only on the build machine"]
fn real_recycle_bin() {
    // SAFETY: once on this thread, which ends with the test.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
    let b = Bin::new(SMALL);
    for c in &CASES {
        println!("--- {}", c.name);
        b.empty();
        let mut went = Vec::new();
        for n in 0..=c.fits {
            // every time: after the first file, Windows writes down a size of its own if there is none
            b.set(c);
            // the first letter, which is also what is in it, tells the files apart
            let names =
                (0..c.files.len()).map(|k| format!("{}{k}.heic", char::from(b'a' + n as u8)));
            let files: Vec<PathBuf> = names.zip(c.files).map(|(f, m)| b.file(&f, *m)).collect();
            let list: Vec<&Path> = files.iter().map(PathBuf::as_path).collect();
            let (said, to) = send(&list);
            if n < c.fits {
                assert_eq!((said.as_str(), to.len()), ("Yes", list.len()), "{}", c.name);
                assert!(files.iter().all(|f| !f.exists()));
                went.extend(to);
                continue;
            }
            assert_eq!((said.as_str(), to.len()), (c.then, 0), "{}", c.name);
            for (f, m) in files.iter().zip(c.files) {
                assert_eq!(fs::metadata(f).unwrap().len(), m * MIB as u64);
                fs::remove_file(f).unwrap();
            }
        }
        // everything that went is still there, whole
        for (n, f) in went.iter().enumerate() {
            // `$RECYCLE.BIN` on some disks
            let place = f.to_string_lossy().to_lowercase();
            assert!(place.contains("$recycle.bin"), "{f:?}");
            let want = vec![b'a' + n as u8; c.files[0] as usize * MIB];
            assert!(fs::read(f).unwrap() == want, "{f:?}");
        }
        println!("Windows now says: {}", run("reg", &["query", &b.key]).1);
    }
    number(POLICY, "NoRecycleFiles", None);
    number(POLICY, "RecycleBinSize", None);
    b.empty();
    // desktop.yml looks for this line
    println!("\nall {} cases of the Recycle Bin were tried", CASES.len());
}

fn large(n: usize, k: usize) -> (String, Vec<u8>) {
    let name = format!("{n:02}.{}", ["HEIC", "MOV"][k]);
    // no two files are alike
    let mut all = vec![n as u8; PAIR[k] as usize * MIB];
    all[0] = k as u8;
    (name, all)
}

/// In a process of its own, as the program does it: everything one after the other, and then the bin is switched
/// off while what is known about it still counts.
#[test]
#[ignore = "started by the other"]
fn many() {
    let Ok(key) = std::env::var("STILLMOVES_BIN_KEY") else {
        return;
    };
    let disk = disk(LARGE);
    let pair = |n| [0, 1].map(|k| disk.join(large(n, k).0));
    begin();
    let before = asked();
    for n in 0..PAIRS {
        let files = pair(n);
        assert_eq!(room(&[&files[0], &files[1]]), Room::Yes, "{n}");
        // the movie first, as in the program
        for f in [&files[1], &files[0]] {
            let to = put(f).unwrap().expect("a place");
            println!("\nNOW-AT {}|{}", f.display(), to.display());
        }
    }
    println!("\nASKED {}", asked() - before);
    number(&key, "NukeOnDelete", Some(1));
    let files = pair(PAIRS);
    assert_eq!(room(&[&files[0], &files[1]]), Room::Off);
    for f in &files {
        assert!(put(f).is_err() && f.is_file());
    }
    println!("\nSTOPPED");
}

/// With plenty of room Windows is not asked before every file. Everything is still there afterwards.
#[test]
#[ignore = "uses the real Recycle Bin; only on the build machine"]
fn real_large_bin() {
    // SAFETY: once on this thread, which ends with the test.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
    let b = Bin::new(LARGE);
    number(&b.key, "NukeOnDelete", Some(0));
    number(&b.key, "MaxCapacity", Some(LARGE_CAP));
    for n in 0..=PAIRS {
        for k in [0, 1] {
            let (name, all) = large(n, k);
            fs::write(b.disk.join(name), all).unwrap();
        }
    }
    let o = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "many", "--nocapture"])
        .env("STILLMOVES_BIN_KEY", &b.key)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    println!("{text}");
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let after =
        |mark: &str| -> Vec<&str> { text.lines().filter_map(|l| l.strip_prefix(mark)).collect() };
    let went = after("NOW-AT ");
    assert_eq!((went.len(), after("STOPPED").len()), (2 * PAIRS, 1));
    for (i, l) in went.iter().enumerate() {
        let (from, to) = l.split_once('|').unwrap();
        let (name, all) = large(i / 2, 1 - i % 2);
        assert_eq!(Path::new(from), b.disk.join(name));
        assert!(!Path::new(from).exists(), "{from}");
        assert!(to.to_lowercase().contains("$recycle.bin"), "{to}");
        assert!(fs::read(to).unwrap() == all, "{to}");
    }
    let (size, count) = b.holds().unwrap();
    assert_eq!(count, 2 * PAIRS as i64);
    assert!(
        size >= (PAIRS * MIB) as i64 * PAIR.iter().sum::<u64>() as i64,
        "{size}"
    );
    // three times for every pair, if nothing was remembered
    let asked: usize = after("ASKED ")[0].trim().parse().unwrap();
    assert!((1..PAIRS).contains(&asked), "asked {asked} times");
    for k in [0, 1] {
        let (name, all) = large(PAIRS, k);
        assert!(fs::read(b.disk.join(name)).unwrap() == all);
    }
    number(&b.key, "NukeOnDelete", Some(0));
    b.empty();
    // desktop.yml looks for this line
    println!(
        "\nall {} files are in the large Recycle Bin, which was looked at {asked} times",
        went.len()
    );
}
