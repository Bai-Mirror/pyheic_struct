//! The real Recycle Bin of Windows, on a disk that was made for this and is thrown away afterwards. Only for the
//! build machine (see desktop.yml): nothing runs unless `STILLMOVES_REAL_BIN` names that disk, such as `S:\`, and
//! the disk has the file `stillmoves-test-disk.txt`. It is never the disk of the system.
#![cfg(windows)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use stillmoves_trash::{Room, put, room};

const MIB: usize = 1 << 20;
const BIN: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Explorer\BitBucket\Volume";
const POLICY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Policies\Explorer";

fn disk() -> PathBuf {
    let d = std::env::var("STILLMOVES_REAL_BIN").expect("only on the build machine");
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
    fn new() -> Self {
        let disk = disk();
        let (_, out) = run("mountvol", &[&disk.to_string_lossy()[..2], "/L"]);
        let id = &out[out.find('{').expect("a disk")..=out.find('}').unwrap()];
        let b = Self {
            key: format!(r"{BIN}\{id}"),
            disk,
        };
        b.empty();
        b
    }
    /// Only the bin of the test disk.
    fn empty(&self) {
        let letter = &self.disk.to_string_lossy()[..1];
        let c =
            format!("Clear-RecycleBin -DriveLetter {letter} -Force -ErrorAction SilentlyContinue");
        run("powershell", &["-NoProfile", "-Command", &c]);
    }
    fn set(&self, cap: Option<u32>, nuke: u32) {
        number(&self.key, "NukeOnDelete", Some(nuke));
        number(&self.key, "MaxCapacity", cap);
    }
    fn file(&self, name: &str, mib: usize) -> PathBuf {
        let p = self.disk.join(name);
        let b = name.as_bytes()[0];
        fs::write(&p, vec![b; mib * MIB]).unwrap();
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
    let disk = disk();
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
    let b = Bin::new();

    println!("--- an ordinary file goes there and can be found");
    b.set(Some(100), 0);
    let f = b.file("a.heic", 2);
    let (said, to) = send(&[&f]);
    assert_eq!((said.as_str(), to.len()), ("Yes", 1));
    assert!(!f.exists());
    assert!(to[0].to_string_lossy().contains("$Recycle.Bin"), "{to:?}");
    assert_eq!(fs::read(&to[0]).unwrap(), vec![b'a'; 2 * MIB]);

    println!("--- larger than the bin: Windows would delete it for good");
    b.empty();
    b.set(Some(4), 0);
    let f = b.file("big.mov", 8);
    let (said, to) = send(&[&f]);
    assert_eq!((said.as_str(), to.len()), ("Full", 0));
    assert_eq!(fs::read(&f).unwrap().len(), 8 * MIB);

    println!("--- set to delete at once");
    b.set(Some(100), 1);
    let (said, to) = send(&[&f]);
    assert_eq!((said.as_str(), to.len()), ("Off", 0));
    assert!(f.exists());

    println!("--- nearly full: what went before is not pushed out");
    b.set(Some(20), 0);
    let mut went = Vec::new();
    let left = loop {
        let n = went.len();
        assert!(n < 5, "never full");
        let f = b.file(&format!("{n}.heic"), 5);
        let (said, to) = send(&[&f]);
        if said != "Yes" {
            assert_eq!(said, "Full");
            break f;
        }
        went.extend(to);
    };
    assert!(left.exists() && !went.is_empty());
    for (n, f) in went.iter().enumerate() {
        let want = b'0' + n as u8;
        assert_eq!(fs::read(f).unwrap(), vec![want; 5 * MIB], "{f:?}");
    }

    println!("--- photo and movie count together");
    b.empty();
    b.set(Some(20), 0);
    let (m, p) = (b.file("m.mov", 10), b.file("p.heic", 10));
    let (said, _) = send(&[&m, &p]);
    assert_eq!(said, "Full");
    assert!(m.exists() && p.exists());

    println!("--- a new computer: the size is not set");
    b.empty();
    b.set(None, 0);
    let f = b.file("new.heic", 1);
    let (said, to) = send(&[&f]);
    assert_eq!((said.as_str(), to.len()), ("Yes", 1));
    assert!(to[0].is_file());
    println!("Windows now says: {}", run("reg", &["query", &b.key]).1);

    println!("--- policies");
    b.empty();
    b.set(Some(100), 0);
    let f = b.file("policy.heic", 8);
    number(POLICY, "NoRecycleFiles", Some(1));
    let off = send(&[&f]);
    number(POLICY, "NoRecycleFiles", None);
    number(POLICY, "RecycleBinSize", Some(1));
    let small = send(&[&f]);
    number(POLICY, "RecycleBinSize", None);
    assert_eq!((off.0.as_str(), small.0.as_str()), ("Off", "Full"));
    assert!(f.exists());
    b.empty();
}
