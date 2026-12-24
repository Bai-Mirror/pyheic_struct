//! What the user chose for a batch, before it began: which photos, where to, and what becomes of the originals.
use crate::job::Way;
use crate::names;
use serde::{Deserialize, Serialize};
use std::ffi::{OsStr, OsString};
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Which {
    /// Everything for iPhone: only what came from Samsung is converted.
    Iphone,
    /// Everything for Samsung.
    Samsung,
    /// Each for the other.
    #[default]
    Both,
}

impl Which {
    pub fn takes(self, way: Option<Way>) -> bool {
        match self {
            Which::Both => true,
            Which::Iphone => way == Some(Way::Iphone),
            Which::Samsung => way == Some(Way::Samsung),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Where {
    /// A folder of their own.
    #[default]
    Folder,
    /// Next to each original, under a name that says so.
    Beside,
    /// The Photos library. They are made in the new folder and leave it once Photos has them. What is for
    /// Samsung stays there, because Photos cannot take it.
    Library,
}

/// The defaults are what 1.0 did, and what its batches are read as.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Plan {
    pub which: Which,
    pub place: Where,
    /// Name of the album in Photos, if there is to be one.
    pub album: Option<String>,
    /// Move originals to the system's trash after everything else is done. Never remembered from batch to batch.
    pub trash: bool,
    /// What names get beside originals.
    pub suffix: String,
}

/// Both languages, so that results are recognised whatever the program spoke when it made them.
pub const SUFFIXES: [&str; 2] = ["-照样", "-stillmoves"];

/// `IMG_1` becomes `IMG_1-照样`, shortened if there is no room for that, a number and an ending.
pub(crate) fn suffixed(stem: &OsStr, suffix: &str) -> OsString {
    let mut s = stem.to_os_string();
    if let Some(t) = stem.to_str() {
        let mut keep = t.len();
        while keep > 0 && (keep + suffix.len() + 12 > 255 || !t.is_char_boundary(keep)) {
            keep -= 1;
        }
        s = t.get(..keep).unwrap_or(t).into();
    }
    s.push(suffix);
    s
}

/// What was added to the name of an original for the result beside it.
pub(crate) fn ending(original: &OsStr, stem: &OsStr, chosen: &str) -> Option<String> {
    let plain = Path::new(original).file_stem().unwrap_or_default();
    let stem = stem.to_string_lossy();
    let all = std::iter::once(chosen).chain(SUFFIXES);
    let mut all = all.filter(|s| !s.is_empty());
    let has = |s: &&str| stem.starts_with(&*suffixed(plain, s).to_string_lossy());
    all.find(has).map(String::from)
}

/// Was a file with this name made by this program beside an original? Such files are never converted back only
/// because their folder is looked through again.
pub(crate) fn made_beside(name: &OsStr) -> bool {
    let p = Path::new(name);
    let ending = p.extension().unwrap_or_default().to_ascii_lowercase();
    if !["heic", "jpg", "mov"].iter().any(|e| ending == *e) {
        return false;
    }
    let stem = p.file_stem().unwrap_or_default().to_string_lossy();
    let base = names::without_number(&stem);
    SUFFIXES.iter().any(|s| base.ends_with(s))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_beside() {
        let s = |t: &str| {
            suffixed(t.as_ref(), "-照样")
                .into_string()
                .unwrap_or_default()
        };
        assert_eq!(s("IMG.1"), "IMG.1-照样");
        let long = s(&"照".repeat(84));
        assert!(long.ends_with("-照样") && long.len() + 12 <= 255, "{long}");
        for n in [
            "IMG-照样.HEIC",
            "a-stillmoves.MOV",
            "a-照样 (2).jpg",
            "a-stillmoves (13).heic",
        ] {
            assert!(made_beside(n.as_ref()), "{n}");
        }
        for n in [
            "IMG.HEIC",
            "照样.HEIC",
            "a-照样b.jpg",
            "a-照样.txt",
            "a (2).jpg",
        ] {
            assert!(!made_beside(n.as_ref()), "{n}");
        }
    }

    #[test]
    fn an_empty_plan_is_what_1_0_did() {
        let p: Plan = serde_json::from_str("{}").unwrap_or_else(|_| unreachable!());
        assert_eq!(p, Plan::default());
        assert!(!p.trash && p.place == Where::Folder && p.which == Which::Both);
    }
}
