//! Two small lists that outlive a batch: which originals have results in a new folder, and which Live Photos
//! Photos already has. Lines are only ever added; one that a crash cut off is skipped.
use crate::job::{Finished, Note};
use crate::reach::{self, Open};
use crate::{lock, names};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex};

/// In every new folder. Hidden, and never touched by the clean-up.
pub const RESULTS: &str = ".stillmoves-results";
pub const IMPORTED: &str = ".stillmoves-imported";

pub(crate) fn hex(d: impl AsRef<[u8]>) -> String {
    d.as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 of a file's content.
pub(crate) fn sum(p: &Path) -> std::io::Result<String> {
    let mut f = Open::old(p)?;
    let mut buf = vec![0; 1 << 18];
    let mut h = Sha256::new();
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(hex(h.finalize()));
        }
        h.update(buf.get(..n).unwrap_or(&[]));
    }
}

/// The content of an original, whatever it is called, from the sum of the photo, or those of photo and movie.
pub(crate) fn key(sums: &[String]) -> String {
    let mut all = Sha256::new();
    for s in sums {
        all.update(s);
    }
    hex(all.finalize())
}

/// What it shows to read files again.
pub(crate) enum Again {
    Same,
    Other,
    /// Nobody can read this one now, which says nothing about its content.
    Unread(PathBuf, std::io::Error),
}

/// Are these files, in this order, still what they were when they were written?
pub(crate) fn again(files: &[&Path], sums: &[String]) -> Again {
    if files.len() != sums.len() {
        return Again::Other;
    }
    for (p, s) in files.iter().zip(sums) {
        match sum(p) {
            Ok(x) if x == *s => {}
            Ok(_) => return Again::Other,
            Err(e) => return Again::Unread(p.to_path_buf(), e),
        }
    }
    Again::Same
}
pub(crate) fn intact(files: &[&Path], sums: &[String]) -> bool {
    matches!(again(files, sums), Again::Same)
}

fn append(path: &Path, line: &str, durable: bool) -> std::io::Result<()> {
    let _pen = crate::pen()?;
    let mut f = Open::with(path, OpenOptions::new().append(true).create(true))?;
    let len = f.ask("stat", std::fs::File::metadata)?.len();
    // A newline first, too: a line that a crash cut off must not swallow this one.
    if let Err(e) = f.write_all(format!("\n{line}\n").as_bytes()) {
        let _ = f.ask("cut", |f| f.set_len(len));
        return Err(e);
    }
    match durable {
        true => f.ask("sync", |f| reach::sync(f, false)),
        false => Ok(()),
    }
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
    /// Of every file, right after the converter had compared it with the original.
    pub sums: Vec<String>,
    pub pair: Option<String>,
    pub lost: Vec<Note>,
    #[serde(default)]
    pub hints: Vec<Note>,
}

/// What became of an earlier result.
pub(crate) enum Earlier {
    None,
    Good(Made),
    /// At least one of its files is there with other content. Those files.
    Spoiled(Vec<PathBuf>),
}

/// The results in one new folder, by the content of their originals.
#[derive(Default)]
pub(crate) struct Results {
    /// Beside originals there is no book: nothing of this program's own is put among them.
    path: Option<PathBuf>,
    state: Mutex<(HashMap<String, Made>, HashSet<String>)>,
    changed: Condvar,
}

impl Results {
    pub fn load(root: &Path) -> Self {
        if root.as_os_str().is_empty() {
            return Self::default();
        }
        let path = root.join(RESULTS);
        let text = reach::read(&path).unwrap_or_default();
        let lines = text.split(|b| *b == b'\n');
        let map = lines
            .filter_map(|l| serde_json::from_slice::<Made>(l).ok())
            .map(|m| (m.k.clone(), m))
            .collect();
        Self {
            path: Some(path),
            state: Mutex::new((map, HashSet::new())),
            changed: Condvar::new(),
        }
    }

    /// The key of the original that this result was made from.
    pub fn source(&self, folder: &Path, stem: &std::ffi::OsStr, sums: &[String]) -> Option<String> {
        let s = lock(&self.state);
        let mut all = s.0.values();
        let m = all.find(|m| m.folder == folder && m.stem == stem && m.sums == sums)?;
        Some(m.k.clone())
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
    /// The result from before, read again completely: a copy that broke off or a failing disk leaves files of the
    /// right size with the wrong content. `files` names them for a folder and a stem.
    pub fn found(&self, files: &dyn Fn(&Made) -> Vec<PathBuf>) -> Earlier {
        let Some(m) = lock(&self.all.state).0.get(&self.key).cloned() else {
            return Earlier::None;
        };
        let files = files(&m);
        let is_file = |f: &PathBuf| reach::is_file(f);
        let there: Vec<bool> = files.iter().map(is_file).collect();
        let list = files.iter().zip(&m.sums).zip(&there);
        let spoiled: Vec<PathBuf> = list
            .filter(|((f, s), there)| **there && !intact(&[f], std::slice::from_ref(s)))
            .map(|((f, _), _)| f.clone())
            .collect();
        if !spoiled.is_empty() {
            Earlier::Spoiled(spoiled)
        } else if files.len() == m.sums.len() && there.iter().all(|t| *t) {
            Earlier::Good(m)
        } else {
            Earlier::None
        }
    }
    pub fn note(&self, stem: &std::ffi::OsStr, made: &Finished) {
        let m = Made {
            k: self.key.clone(),
            folder: made.folder.clone(),
            stem: stem.into(),
            sums: made.sums.clone(),
            pair: made.pair.clone(),
            lost: made.lost.clone(),
            hints: made.hints.clone(),
        };
        let mut s = lock(&self.all.state);
        if s.0.get(&self.key) != Some(&m) {
            // without this line the result is still recognised by its name
            if let (Some(path), Ok(t)) = (&self.all.path, serde_json::to_string(&m)) {
                let _ = append(path, &t, false);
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
        let _own = reach::apart();
        let mut s = Self {
            book: book.clone(),
            ..Self::default()
        };
        s.take(&reach::read(&book).unwrap_or_default());
        s
    }
    /// What a new folder remembers. An error if that cannot be read: nobody may take that for an empty book, or Photos
    /// would get things twice. Read by itself: a `-` settles a `?` of this folder only. The same photo may have
    /// been cut off on its way from another folder, and only the program's own book knows that.
    pub fn inside(folder: &Path) -> std::io::Result<Self> {
        let mut here = Self::default();
        if folder.as_os_str().is_empty() {
            return Ok(here);
        }
        let book = folder.join(IMPORTED);
        match reach::read(&book) {
            Ok(text) => here.take(&text),
            Err(e) if reach::missing(&e) && reach::absent(&book) => {}
            Err(e) => return Err(e),
        }
        Ok(here)
    }
    /// Also what a new folder remembers itself, in case the program's own book was lost. The other way round, too:
    /// what is learned here goes into the program's book, because the folder may be the next to disappear.
    pub fn learn(&mut self, here: &Self) {
        let _own = reach::apart();
        for (mark, ids) in [('+', &here.done), ('?', &here.unsure)] {
            for id in ids {
                let known = match mark {
                    '+' => self.done.contains(id),
                    _ => self.knows(id),
                };
                if !known {
                    let _ = append(&self.book, &format!("{mark}{id}"), false);
                    self.apply(Some(mark), id);
                }
            }
        }
    }
    fn take(&mut self, text: &[u8]) {
        // line by line: one that is garbage costs itself and nothing else
        for l in text.split(|b| *b == b'\n') {
            let l = std::str::from_utf8(l).unwrap_or_default();
            let mut c = l.chars();
            let (mark, id) = (c.next(), c.as_str());
            if id.len() != 36 || !id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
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
    /// In the program's own book. The one in the folder is written by [`also`], while nothing is locked.
    pub fn mark(&mut self, mark: char, id: &str) -> std::io::Result<()> {
        let line = format!("{mark}{id}");
        let own = reach::apart();
        append(&self.book, &line, mark != '-')?;
        drop(own);
        self.apply(Some(mark), id);
        Ok(())
    }
    pub fn knows(&self, id: &str) -> bool {
        self.done.contains(id) || self.unsure.contains(id)
    }
}

/// A folder that cannot be written to any more is no reason to stop.
pub(crate) fn also(folder: &Path, mark: char, id: &str) {
    if !folder.as_os_str().is_empty() {
        let _ = append(&folder.join(IMPORTED), &format!("{mark}{id}"), false);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    /// Not there, in a folder that is: an empty book. If the folder is not there either, its disk may only be away,
    /// and then nobody knows.
    #[test]
    fn a_folder_that_is_away_has_no_empty_book() {
        // the samples and their folders are not there on Windows
        let top = std::env::temp_dir().join(format!("stillmoves-no-book-{}", std::process::id()));
        let folder = top.join("out");
        assert!(Imported::inside(&folder).is_err());
        std::fs::create_dir_all(&folder).unwrap();
        assert!(Imported::inside(&folder).unwrap().done.is_empty());
        let id = "01234567-89ab-8def-8123-456789abcdef";
        also(&folder, '+', id);
        assert!(Imported::inside(&folder).unwrap().knows(id));
        assert!(Imported::inside(Path::new("")).unwrap().done.is_empty());
        std::fs::remove_dir_all(&top).unwrap();
    }
}
