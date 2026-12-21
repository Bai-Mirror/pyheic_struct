//! Two small lists that outlive a batch: which originals have results in a new folder, and which Live Photos
//! Photos already has. Lines are only ever added; one that a crash cut off is skipped.
use crate::job::Note;
use crate::{lock, names};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

/// In every new folder. Hidden, and never touched by the clean-up.
pub const RESULTS: &str = ".stillmoves-results";
pub const IMPORTED: &str = ".stillmoves-imported";

/// The content of an original, whatever it is called: SHA-256 of the photo, or of photo and movie.
pub(crate) fn key(files: &[&Path]) -> std::io::Result<String> {
    let mut all = Sha256::new();
    let mut buf = vec![0; 1 << 18];
    for p in files {
        let mut one = Sha256::new();
        let mut f = File::open(p)?;
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                break;
            }
            one.update(buf.get(..n).unwrap_or(&[]));
        }
        all.update(one.finalize());
    }
    Ok(all.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn append(path: &Path, line: &str, durable: bool) -> std::io::Result<()> {
    let mut f = OpenOptions::new().append(true).create(true).open(path)?;
    let len = f.metadata()?.len();
    // A newline first, too: a line that a crash cut off must not swallow this one.
    if let Err(e) = f.write_all(format!("\n{line}\n").as_bytes()) {
        let _ = f.set_len(len);
        return Err(e);
    }
    if durable { f.sync_data() } else { Ok(()) }
}

/// A finished result below the new folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Made {
    k: String,
    /// Folder and name without ending.
    #[serde(with = "names::os")]
    pub folder: PathBuf,
    #[serde(with = "names::os")]
    pub stem: std::ffi::OsString,
    sizes: Vec<u64>,
    pub pair: Option<String>,
    pub lost: Vec<Note>,
}

fn sizes(files: &[PathBuf]) -> Option<Vec<u64>> {
    let size = |p: &PathBuf| fs::metadata(p).ok().filter(|m| m.is_file()).map(|m| m.len());
    files.iter().map(size).collect()
}

/// The results in one new folder, by the content of their originals.
#[derive(Default)]
pub(crate) struct Results {
    path: PathBuf,
    state: Mutex<(HashMap<String, Made>, HashSet<String>)>,
    changed: Condvar,
}

impl Results {
    pub fn load(root: &Path) -> Self {
        let path = root.join(RESULTS);
        let text = fs::read(&path).unwrap_or_default();
        let lines = text.split(|b| *b == b'\n');
        let map = lines
            .filter_map(|l| serde_json::from_slice::<Made>(l).ok())
            .map(|m| (m.k.clone(), m))
            .collect();
        Self {
            path,
            state: Mutex::new((map, HashSet::new())),
            changed: Condvar::new(),
        }
    }

    /// Waits while another worker converts the same content.
    pub fn claim(&self, key: &str) -> Claim<'_> {
        let mut s = lock(&self.state);
        while s.1.contains(key) {
            s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
        }
        s.1.insert(key.to_string());
        Claim {
            all: self,
            key: key.to_string(),
        }
    }
}

pub(crate) struct Claim<'a> {
    all: &'a Results,
    key: String,
}

impl Claim<'_> {
    /// The result from before, if its files are still there. `files` names them for a folder and a stem.
    pub fn found(&self, files: &dyn Fn(&Made) -> Vec<PathBuf>) -> Option<Made> {
        let m = lock(&self.all.state).0.get(&self.key).cloned()?;
        (sizes(&files(&m))? == m.sizes).then_some(m)
    }
    pub fn note(
        &self,
        files: &[PathBuf],
        folder: &Path,
        stem: &std::ffi::OsStr,
        pair: Option<String>,
        lost: &[Note],
    ) {
        let Some(sizes) = sizes(files) else { return };
        let m = Made {
            k: self.key.clone(),
            folder: folder.into(),
            stem: stem.into(),
            sizes,
            pair,
            lost: lost.to_vec(),
        };
        let mut s = lock(&self.all.state);
        if s.0.get(&self.key) != Some(&m) {
            // without this line the result is still recognised by its name
            if let Ok(t) = serde_json::to_string(&m) {
                let _ = append(&self.all.path, &t, false);
            }
            s.0.insert(self.key.clone(), m);
        }
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        lock(&self.all.state).1.remove(&self.key);
        self.all.changed.notify_all();
    }
}

/// Live Photos that were handed to Photos, by their pairing identifier, which comes from the original's content.
///
/// `?` is written before Photos is asked and `+` or `-` after it answered. A `?` alone means the program died in
/// between: Photos may have it or not, and saying so is better than storing it twice.
#[derive(Default)]
pub(crate) struct Imported {
    book: PathBuf,
    pub done: HashSet<String>,
    pub unsure: HashSet<String>,
}

impl Imported {
    pub fn load(book: PathBuf) -> Self {
        let mut s = Self {
            book: book.clone(),
            ..Self::default()
        };
        s.read(&book);
        s
    }
    /// Also what a new folder remembers itself, in case the program's own book was lost. The other way round, too:
    /// what is learned here goes into the program's book, because the folder may be the next to disappear.
    pub fn learn(&mut self, folder: &Path) {
        let (done, unsure) = (self.done.clone(), self.unsure.clone());
        self.read(&folder.join(IMPORTED));
        for (mark, now, was) in [('+', &self.done, &done), ('?', &self.unsure, &unsure)] {
            for id in now.difference(was) {
                let _ = append(&self.book, &format!("{mark}{id}"), false);
            }
        }
    }
    fn read(&mut self, path: &Path) {
        let text = fs::read_to_string(path).unwrap_or_default();
        for l in text.lines() {
            let mut c = l.chars();
            let (mark, id) = (c.next(), c.as_str());
            if id.len() != 36 {
                continue;
            }
            self.apply(mark, id);
        }
    }
    fn apply(&mut self, mark: Option<char>, id: &str) {
        match mark {
            Some('+') => {
                self.unsure.remove(id);
                self.done.insert(id.into());
            }
            Some('?') if !self.done.contains(id) => {
                self.unsure.insert(id.into());
            }
            Some('-') => {
                self.unsure.remove(id);
            }
            _ => {}
        }
    }
    pub fn mark(&mut self, mark: char, id: &str, folder: &Path) -> std::io::Result<()> {
        let line = format!("{mark}{id}");
        append(&self.book, &line, mark != '-')?;
        // a folder that cannot be written to any more is no reason to stop
        let _ = append(&folder.join(IMPORTED), &line, false);
        self.apply(Some(mark), id);
        Ok(())
    }
    pub fn knows(&self, id: &str) -> bool {
        self.done.contains(id) || self.unsure.contains(id)
    }
}
