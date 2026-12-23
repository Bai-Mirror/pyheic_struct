//! Not tests: a place to build folders full of synthetic photos, shared by the tests and the examples.
#![allow(dead_code, clippy::indexing_slicing)]
#[path = "../../../../../../core/crates/motion-core/tests/common/mod.rs"]
mod common;
pub mod play;
pub use common::*;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

pub fn write(p: impl AsRef<Path>, d: &[u8]) {
    let p = p.as_ref();
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, d).unwrap();
    // every file gets a date of its own, long ago
    let n: u64 = p.to_string_lossy().bytes().map(u64::from).sum();
    let f = fs::File::options().write(true).open(p).unwrap();
    f.set_modified(UNIX_EPOCH + Duration::from_secs(1_500_000_000 + n * 1000))
        .unwrap();
}

/// Different pictures: the number ends up in the photo's text.
pub fn tag(n: u32) -> Vec<u8> {
    String::from_utf8_lossy(MAIN_XMP)
        .replace("Rating=\"5\"", &format!("Rating=\"5\" xmp:Label=\"n{n}\""))
        .into_bytes()
}
pub fn uuid(n: u32) -> String {
    format!("{n:08X}-2222-4333-8444-555555555555")
}
pub fn still(n: u32) -> Vec<u8> {
    Photo {
        exif: Some(exif("Apple", Some(&uuid(n)))),
        xmp: vec![(true, tag(n))],
        ..Photo::default()
    }
    .build()
}
pub fn movie(n: u32) -> Vec<u8> {
    Clip {
        id: Some(uuid(n)),
        ..Clip::default()
    }
    .build()
}
fn clip() -> Clip {
    Clip {
        id: None,
        still: None,
        qt: false,
        ..Clip::default()
    }
}
pub fn samsung(n: u32) -> Vec<u8> {
    let p = Photo {
        exif: Some(exif("samsung", None)),
        xmp: vec![(true, tag(n))],
        ..Photo::default()
    };
    samsung_heic(&p, &clip())
}
/// Samsung JPEG with more blocks behind the picture.
pub fn samsung_jpeg(n: u32, blocks: &[(u16, &str, &[u8])]) -> Vec<u8> {
    let c = clip().build();
    let mut d = jpeg(Some(&exif("samsung", None)), Some(&tag(n)), false);
    let mut all: Vec<(u16, &str, &[u8])> = blocks.to_vec();
    all.push((0x0a30, "MotionPhoto_Data", &c));
    d.extend(trailer(&all));
    d
}
pub fn plain(n: u32) -> Vec<u8> {
    jpeg(
        Some(&exif("samsung", None)),
        Some(&tag(n)),
        n.is_multiple_of(2),
    )
}
pub fn plain_heic(n: u32) -> Vec<u8> {
    Photo {
        exif: Some(exif("samsung", None)),
        xmp: vec![(true, tag(n))],
        ..Photo::default()
    }
    .build()
}

/// Everything below a folder: relative path to content and date.
pub fn tree(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, Duration)> {
    let mut out = BTreeMap::new();
    let mut todo = vec![root.to_path_buf()];
    while let Some(d) = todo.pop() {
        for e in fs::read_dir(&d).unwrap() {
            let e = e.unwrap();
            let m = e.path().symlink_metadata().unwrap();
            let rel = e.path().strip_prefix(root).unwrap().to_path_buf();
            if m.is_dir() {
                todo.push(e.path());
                out.insert(rel, Default::default());
            } else if m.is_file() {
                let t = m.modified().unwrap().duration_since(UNIX_EPOCH).unwrap();
                out.insert(rel, (fs::read(e.path()).unwrap_or_default(), t));
            } else {
                out.insert(rel, Default::default());
            }
        }
    }
    out
}

/// A new, empty folder below the system's temporary one (or `STILLMOVES_TEST_DIR`).
pub fn temp(name: &str) -> PathBuf {
    let base = std::env::var_os("STILLMOVES_TEST_DIR").map_or_else(std::env::temp_dir, Into::into);
    let p = base.join(format!("stillmoves-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p).unwrap();
    // the scan reports real paths
    dunce::canonicalize(p).unwrap()
}
