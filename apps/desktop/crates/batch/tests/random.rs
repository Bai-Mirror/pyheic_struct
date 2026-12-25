//! Many batches whose program is killed at any moment, and whose disks go away and come back meanwhile. Takes long, so
//! only by hand: `STILLMOVES_SEEDS=0..400 cargo test -p stillmoves-batch --test random -- --ignored many --nocapture`.
//! With `STILLMOVES_AS_WINDOWS=1`, new files get their names as on Windows; other tests know that as well.
//! With `STILLMOVES_LIES=1`, Photos sometimes says that it did not take what it took.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::print_stdout
)]
mod util;
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use stillmoves_batch::*;
use util::*;

const PLACE: &str = "STILLMOVES_RANDOM_PLACE";

struct Dice(AtomicU64);
impl Dice {
    fn new(seed: u64) -> Self {
        Self(AtomicU64::new(
            seed.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1,
        ))
    }
    fn below(&self, n: u64) -> u64 {
        let mut x = self.0.load(Ordering::SeqCst);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0.store(x, Ordering::SeqCst);
        (x >> 11) % n
    }
    fn wait(&self, micros: u64) {
        std::thread::sleep(Duration::from_micros(self.below(micros)));
    }
}

/// The originals, the new folder, the program's notes, the trash and Photos. The first two are on disks of their own.
struct Play {
    top: PathBuf,
    dice: Dice,
    lies: bool,
}
impl Play {
    fn new(top: PathBuf, seed: u64) -> Self {
        Self {
            top,
            dice: Dice::new(seed),
            lies: std::env::var_os("STILLMOVES_LIES").is_some(),
        }
    }
    fn src(&self) -> PathBuf {
        self.top.join("card").join("in")
    }
    fn out(&self) -> PathBuf {
        self.top.join("nas").join("out")
    }
    fn state(&self) -> PathBuf {
        self.top.join("state")
    }
    fn trash(&self) -> PathBuf {
        self.top.join("trash")
    }
    fn away(&self, disk: &str, away: bool) {
        let (here, gone) = (self.top.join(disk), self.top.join(format!("{disk} gone")));
        let (from, to) = if away { (&here, &gone) } else { (&gone, &here) };
        if from.exists() && fs::rename(from, to).is_err() {
            // the program has made it again while it was away
            let mut o = OpenOptions::new();
            let mut f = o
                .append(true)
                .create(true)
                .open(self.top.join("anew.txt"))
                .unwrap();
            f.write_all(b"x").unwrap();
            fs::remove_dir_all(to).unwrap();
            fs::rename(from, to).unwrap();
        }
    }
    fn got(&self) -> BTreeMap<String, u32> {
        let mut all = BTreeMap::new();
        let text = fs::read_to_string(self.top.join("photos.txt")).unwrap_or_default();
        for l in text.lines() {
            *all.entry(l.to_string()).or_default() += 1;
        }
        all
    }
}
impl Photos for Play {
    fn allowed(&self, _: bool) -> bool {
        true
    }
    fn add(&self, photo: &Path, movie: &Path, _: Option<&str>) -> Result<(), String> {
        let read = |p: &Path| fs::read(p).map_err(|e| e.to_string());
        self.dice.wait(8000);
        drop((read(photo)?, read(movie)?));
        let name = photo.file_name().unwrap().to_string_lossy();
        let mut o = OpenOptions::new();
        let mut f = o.append(true).create(true);
        f = f.write(true);
        let mut f = f.open(self.top.join("photos.txt")).unwrap();
        f.write_all(format!("{name}\n").as_bytes()).unwrap();
        self.dice.wait(8000);
        match self.lies && self.dice.below(8) == 0 {
            true => Err("PHPhotosErrorDomain -1".into()),
            false => Ok(()),
        }
    }
}
impl Trash for Play {
    fn begin(&self) {}
    fn room(&self, _: &[&Path]) -> Room {
        Room::Yes
    }
    fn put(&self, f: &Path) -> Result<Option<PathBuf>, String> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
        let name = f.file_name().unwrap().to_string_lossy();
        let to = self.trash().join(format!("{} {name}", now.as_nanos()));
        self.dice.wait(2000);
        fs::rename(f, &to).map_err(|e| e.to_string())?;
        self.dice.wait(2000);
        Ok(Some(to))
    }
}

fn life(p: &Play) -> Stop {
    let j = Job::open(&p.state()).unwrap().unwrap();
    j.check();
    j.recheck();
    // the program cleans before the work and after it
    j.sweep();
    let stop = j.work(&Control::default(), p, p, &mut |_, _| {});
    j.sweep();
    stop
}

#[test]
#[ignore = "run by the test below"]
fn one_life() {
    let top = PathBuf::from(std::env::var_os(PLACE).expect("only for the test below"));
    let seed = std::env::var("STILLMOVES_SEED").unwrap();
    life(&Play::new(top, seed.parse().unwrap()));
}

/// What is wrong in the end; and how many photos Photos has more than once.
fn round(seed: u64) -> (Vec<String>, u32) {
    let p = Play::new(temp(&format!("random-{seed}")), seed);
    let mut wrong = Vec::new();
    fs::create_dir_all(p.src()).unwrap();
    fs::create_dir_all(p.trash()).unwrap();
    fs::create_dir_all(p.top.join("nas")).unwrap();
    let mut files = Vec::new();
    for k in 1..=6 {
        files.push((format!("p{k}.heic"), samsung(k)));
    }
    files.push(("live.HEIC".into(), still(9)));
    files.push(("live.MOV".into(), movie(9)));
    for (f, d) in &files {
        write(p.src().join(f), d);
    }
    let library = p.dice.below(3) > 0;
    let plan = Plan {
        trash: p.dice.below(4) > 0,
        place: if library {
            Where::Library
        } else {
            Where::Folder
        },
        album: None,
        ..Plan::default()
    };
    let trash = plan.trash;
    let ScanEnd::Done(f) = scan(&[p.src()], &Control::default(), &mut |_| {}) else {
        panic!("stopped");
    };
    let source = f.source();
    drop(Job::begin_with(&p.state(), *f, &source, &p.out(), plan).unwrap());
    for life in 0..2 + p.dice.below(5) {
        let mut child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "one_life", "--ignored"])
            .env(PLACE, &p.top)
            .env("STILLMOVES_SEED", (seed * 100 + life).to_string())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let kills = p.dice.below(3) > 0;
        for _ in 0..p.dice.below(3) {
            p.dice.wait(150_000);
            let disk = if p.dice.below(3) > 0 { "nas" } else { "card" };
            p.away(disk, true);
            p.dice.wait(60_000);
            if p.dice.below(4) > 0 {
                p.away(disk, false);
            }
        }
        p.dice.wait(250_000);
        if kills {
            let _ = child.kill();
        }
        child.wait().unwrap();
        if p.dice.below(2) > 0 {
            p.away("nas", false);
            p.away("card", false);
        }
    }
    p.away("nas", false);
    p.away("card", false);
    let mut end = life(&p);
    for _ in 0..2 {
        let j = Job::open(&p.state()).unwrap().unwrap();
        let _ = j.retry(&Filter::default(), &Control::default());
        drop(j);
        end = life(&p);
    }
    let j = Job::open(&p.state()).unwrap().unwrap();
    let t = j.tally();
    if !matches!(end, Stop::Finished | Stop::Vanished) || t.failed + t.pending > 0 {
        wrong.push(format!("not over: {end:?} {t:?}"));
    }
    let bin = tree(&p.trash());
    let out = if p.out().exists() {
        tree(&p.out())
    } else {
        BTreeMap::new()
    };
    let got = p.got();
    let mut here = Vec::new();
    for (f, d) in &files {
        let there = fs::read(p.src().join(f)).ok();
        if there.as_ref().is_some_and(|t| t != d) {
            wrong.push(format!("{f} is another file"));
        }
        let went = bin.values().filter(|b| b.0 == *d).count();
        if usize::from(there.is_some()) + went != 1 {
            wrong.push(format!(
                "{f}: here {}, in the trash {went}",
                there.is_some()
            ));
        }
        here.push(there.is_some());
        // a pair becomes one photo
        let stem = f.split('.').next().unwrap();
        let ends: Vec<String> = out
            .keys()
            .filter_map(|o| o.to_str()?.strip_prefix(stem)?.strip_prefix('.'))
            .map(str::to_ascii_lowercase)
            .collect();
        let has = |e: &str| ends.iter().any(|x| x == e);
        let new = (has("heic") || has("jpg")) && (stem == "live" || has("mov"));
        if there.is_none() && !new && !got.contains_key(&format!("{stem}.HEIC")) {
            wrong.push(format!("{f} went, and there is nothing new of it"));
        }
    }
    let said: Vec<String> = j
        .stays(&Filter::default(), 0, 99)
        .rows
        .iter()
        .map(|r| format!("{} {}", r.name, r.why))
        .collect();
    if here[6] != here[7] && !said.iter().any(|s| s.starts_with("live")) {
        wrong.push(format!("the pair is apart, and nobody says so: {said:?}"));
    }
    for (f, (d, _)) in &out {
        let f = f.to_string_lossy();
        if f.ends_with(".part") {
            wrong.push(format!("{f} is left"));
        }
        let Some(k) = f.strip_prefix('p').and_then(|r| r.get(..1)) else {
            continue;
        };
        let new = motion_core::to_iphone(
            &samsung(k.parse().unwrap()),
            &motion_core::ToIphone::default(),
        )
        .unwrap();
        let photo = f.ends_with("HEIC");
        let want = if photo { new.still } else { new.video };
        if *d != want {
            wrong.push(format!("{f} is damaged"));
        }
        let other = format!(
            "{}.{}",
            &f[..f.len() - if photo { 5 } else { 4 }],
            if photo { "MOV" } else { "HEIC" }
        );
        if !out.contains_key(Path::new(&other)) {
            wrong.push(format!("{f} is alone"));
        }
    }
    if p.top.join("anew.txt").exists() {
        wrong.push("the disk was away, and its folder was made anew".into());
    }
    let twice: u32 = got.values().filter(|n| **n > 1).count() as u32;
    if twice > 0 {
        let book = fs::read_to_string(p.state().join("imported.txt")).unwrap_or_default();
        let book: Vec<&str> = book
            .lines()
            .filter(|l| !l.is_empty())
            .map(|l| &l[..9])
            .collect();
        println!("  {seed}: twice in Photos: {got:?}\n    {book:?}");
    }
    let refused = trash && t.vanished > 0;
    println!(
        "{seed}: library {library}, trash {trash}, {end:?}, moved {}, unsure {}, twice {twice}{}{}",
        t.moved,
        t.unsure,
        if refused { ", lost sight" } else { "" },
        if wrong.is_empty() {
            String::new()
        } else {
            format!(", WRONG {wrong:?}")
        },
    );
    drop(j);
    if wrong.is_empty() || std::env::var_os("STILLMOVES_KEEP").is_none() {
        fs::remove_dir_all(&p.top).unwrap();
    }
    (wrong, twice)
}

#[test]
#[ignore = "takes long; see above"]
fn many() {
    let seeds = std::env::var("STILLMOVES_SEEDS").unwrap_or("0..40".into());
    let (from, to) = seeds.split_once("..").unwrap();
    let (mut wrong, mut twice, mut n) = (0, 0, 0);
    for seed in from.parse::<u64>().unwrap()..to.parse().unwrap() {
        let r = round(seed);
        n += 1;
        wrong += u32::from(!r.0.is_empty());
        twice += u32::from(r.1 > 0);
    }
    println!("TOTAL {n} rounds, {wrong} wrong, {twice} with doubles in Photos");
    assert_eq!(wrong, 0);
    assert!(twice == 0 || std::env::var_os("STILLMOVES_LIES").is_some());
}
