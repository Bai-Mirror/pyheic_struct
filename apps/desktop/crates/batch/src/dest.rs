//! The new folder: one of its own, next to the originals and never among them.
use crate::books;
pub use crate::disk::writable;
use crate::disk::{Fault, fault};
use crate::reach::{self, Open};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// A folder with this file in it was made by this program. Scans pass over it, so results are never converted
/// back, and the same originals find their folder again next time.
pub const MARKER: &str = ".stillmoves-folder";

#[derive(Serialize, Deserialize)]
struct Mark {
    program: String,
    #[serde(with = "crate::names::os")]
    source: PathBuf,
}

pub fn is_marked(folder: &Path) -> bool {
    reach::meta(&folder.join(MARKER)).is_ok_and(|m| m.is_file())
}

/// The same for whoever has to know it for certain. A folder that may not be looked into says so itself.
pub(crate) fn marked(folder: &Path) -> std::io::Result<bool> {
    match reach::meta(&folder.join(MARKER)) {
        Ok(m) => Ok(m.is_file()),
        Err(e) if matches!(fault(&e), Fault::Other | Fault::Silent) => Err(e),
        Err(_) => Ok(false),
    }
}

/// Can `folder` hold the results for `source`: free, empty, or already used for the same originals?
fn usable(folder: &Path, source: &Path) -> bool {
    match reach::meta(folder) {
        Err(e) => fault(&e) == Fault::Missing,
        Ok(m) if !m.is_dir() => false,
        Ok(_) if is_marked(folder) => {
            let Ok(text) = reach::read(&folder.join(MARKER)) else {
                return false;
            };
            // an empty marker: the program was killed while making the folder
            text.is_empty()
                || serde_json::from_slice::<Mark>(&text).is_ok_and(|m| m.source == source)
        }
        Ok(_) => reach::list(folder).is_ok_and(|l| l.is_empty()),
    }
}

/// How new folders are called, in both languages. A folder made in one is found again in the other.
pub const ENDINGS: [&str; 2] = ["（转好的）", " (converted)"];

/// A folder inside `parent`: the one these originals already have, or a new one named after them, such as
/// `Camera（转好的）`, with a number if that is taken.
pub fn inside(parent: &Path, source: &Path, ending: &str) -> PathBuf {
    let _work = reach::begin(&reach::Lately::default());
    let name = source.file_name().unwrap_or("Still Moves".as_ref());
    // room for the ending and a number
    let mut base = name.to_os_string();
    if let Some(t) = name.to_str().filter(|t| t.len() > 200) {
        let cut = (0..=200).rev().find(|i| t.is_char_boundary(*i));
        base = t.get(..cut.unwrap_or(0)).unwrap_or(t).into();
    }
    let named = |ending: &str, n: u32| {
        let mut s: OsString = base.clone();
        s.push(ending);
        if n > 1 {
            s.push(format!(" {n}"));
        }
        parent.join(s)
    };
    for e in std::iter::once(ending).chain(ENDINGS) {
        let there = (1..999).map(|n| named(e, n));
        let mut there = there.take_while(|p| reach::meta(p).is_ok());
        if let Some(p) = there.find(|p| is_marked(p) && usable(p, source)) {
            return p;
        }
    }
    let mut free = (1..999).map(|n| named(ending, n));
    // nobody can say which of them is free
    free.find(|p| reach::silent(parent) || usable(p, source))
        .unwrap_or_else(|| named(ending, 999))
}

/// The default: next to the folder with the originals. If nothing can be made there (a memory card, a disk's
/// top level), in `fallback`, the user's Pictures folder. `None`: ask the user.
pub fn propose(
    source: Option<&Path>,
    roots: &[PathBuf],
    fallback: Option<&Path>,
    ending: &str,
) -> Option<PathBuf> {
    // Compared by where folders really are: Pictures may be a link to the very disk with the originals.
    let _work = reach::begin(&reach::Lately::default());
    let real = |p: &Path| reach::real(p).unwrap_or_else(|_| p.to_path_buf());
    let real_roots: Vec<PathBuf> = roots.iter().map(|r| real(r)).collect();
    let named = source.or(roots.first().map(PathBuf::as_path))?;
    let beside = source.and_then(Path::parent);
    [beside, fallback]
        .into_iter()
        .flatten()
        .filter(|p| writable(p))
        .filter_map(|parent| {
            let p = inside(parent, named, ending);
            let place = real(parent).join(p.file_name()?);
            if reach::silent(parent) {
                return None;
            }
            (!real_roots.iter().any(|r| place.starts_with(r))).then_some(p)
        })
        .next()
}

/// Take a new folder away again if there is nothing in it but this program's own notes.
pub(crate) fn remove_if_unused(folder: &Path) {
    let own = [MARKER, books::RESULTS, books::IMPORTED];
    let Ok(list) = reach::list(folder) else {
        return;
    };
    let names: Vec<_> = list.into_iter().map(|e| e.name).collect();
    let mine = |n: &OsString| own.iter().any(|o| n == *o);
    if is_marked(folder)
        && names.iter().all(mine)
        && let Ok(_pen) = crate::pen()
    {
        // the marker last: whatever is left is still known as this program's
        for n in own.iter().rev() {
            let _ = reach::remove(&folder.join(n));
        }
        let _ = reach::remove_dir(folder);
    }
}

/// Make the folder and its marker. The folder above it has to exist, so an unplugged disk is not replaced by
/// an ordinary folder of the same name.
pub(crate) fn prepare(folder: &Path, source: &Path) -> Result<(), Fault> {
    let _pen = crate::pen().map_err(|e| fault(&e))?;
    match reach::make(folder) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(fault(&e)),
    }
    let usable = usable(folder, source);
    if reach::silent(folder) {
        return Err(Fault::Silent);
    }
    if !usable {
        return Err(Fault::BadName);
    }
    let mark = Mark {
        program: "Still Moves".into(),
        source: source.into(),
    };
    let text = serde_json::to_vec(&mark).unwrap_or_default();
    let new = Open::with(
        &folder.join(MARKER),
        OpenOptions::new().write(true).create_new(true),
    );
    match new {
        Ok(mut f) => f.write_all(&text).map_err(|e| fault(&e)),
        // from an earlier run; a read-only disk is noticed with the first file
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(fault(&e)),
    }
}
