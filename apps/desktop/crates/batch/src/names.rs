//! File names: storing any of them exactly, comparing them the way file systems do, and making new ones.
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use unicode_normalization::UnicodeNormalization;

/// Names are usually text. Those that are not are kept as raw units, so the file can still be found again.
#[derive(Serialize, Deserialize)]
#[serde(untagged)]
enum Stored {
    Text(String),
    Bytes { b: Vec<u8> },
    Wide { w: Vec<u16> },
}

fn store(s: &OsStr) -> Stored {
    if let Some(t) = s.to_str() {
        return Stored::Text(t.to_string());
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        Stored::Bytes {
            b: s.as_bytes().to_vec(),
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        Stored::Wide {
            w: s.encode_wide().collect(),
        }
    }
}

fn restore(s: Stored) -> OsString {
    match s {
        Stored::Text(t) => t.into(),
        #[cfg(unix)]
        Stored::Bytes { b } => {
            use std::os::unix::ffi::OsStringExt;
            OsString::from_vec(b)
        }
        #[cfg(windows)]
        Stored::Wide { w } => {
            use std::os::windows::ffi::OsStringExt;
            OsString::from_wide(&w)
        }
        // written by another system; there the path means nothing anyway
        #[cfg(unix)]
        Stored::Wide { w } => String::from_utf16_lossy(&w).into(),
        #[cfg(windows)]
        Stored::Bytes { b } => String::from_utf8_lossy(&b).into_owned().into(),
    }
}

/// For `#[serde(with = "names::os")]`.
pub mod os {
    use super::*;
    pub fn serialize<S: Serializer, T: AsRef<OsStr>>(v: &T, s: S) -> Result<S::Ok, S::Error> {
        store(v.as_ref()).serialize(s)
    }
    pub fn deserialize<'de, D: Deserializer<'de>, T: From<OsString>>(d: D) -> Result<T, D::Error> {
        Ok(T::from(restore(Stored::deserialize(d)?)))
    }
}

/// The same for a list of paths.
pub mod list {
    use super::*;
    pub fn serialize<S: Serializer>(v: &[PathBuf], s: S) -> Result<S::Ok, S::Error> {
        s.collect_seq(v.iter().map(|p| store(p.as_os_str())))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<PathBuf>, D::Error> {
        let v = Vec::<Stored>::deserialize(d)?;
        Ok(v.into_iter().map(|s| restore(s).into()).collect())
    }
}

/// Two results with the same key could not live in one folder on some file system.
pub fn key(rel: &Path, stem: &OsStr) -> String {
    let s = rel.join(stem);
    s.to_string_lossy().nfc().collect::<String>().to_lowercase()
}

/// `name (2)`, shortened if the file system would refuse the length.
pub fn numbered(stem: &OsStr, n: u32) -> OsString {
    if n < 2 {
        return stem.to_os_string();
    }
    let end = format!(" ({n})");
    let Some(t) = stem.to_str() else {
        let mut s = stem.to_os_string();
        s.push(end);
        return s;
    };
    let mut keep = t.len();
    // 255 units per name; 5 more for the extension
    while keep > 0 && (keep + end.len() + 5 > 255 || !t.is_char_boundary(keep)) {
        keep -= 1;
    }
    format!("{}{end}", t.get(..keep).unwrap_or(t).trim_end()).into()
}

/// The name again, without ` (2)`.
pub fn without_number(stem: &str) -> &str {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    match stem.strip_suffix(')').and_then(|s| s.rsplit_once(" (")) {
        Some((base, n)) if digits(n) => base,
        _ => stem,
    }
}

/// Characters that Windows and memory cards refuse. Only used after the original name was refused.
pub fn safe(name: &OsStr) -> OsString {
    let t: String = name
        .to_string_lossy()
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' | '\u{fffd}' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let t = t.trim_end_matches([' ', '.']);
    if t.is_empty() {
        return "_".into();
    }
    // names Windows keeps for devices
    let base = t.split('.').next().unwrap_or(t).to_ascii_uppercase();
    let device = matches!(&*base, "CON" | "PRN" | "AUX" | "NUL")
        || base.len() == 4
            && (base.starts_with("COM") || base.starts_with("LPT"))
            && base.ends_with(|c: char| c.is_ascii_digit());
    if device {
        format!("_{t}").into()
    } else {
        t.into()
    }
}

pub fn safe_path(rel: &Path) -> PathBuf {
    rel.iter().map(safe).collect()
}

/// `folder/stem.ext`, for stems that contain dots themselves.
pub fn with_ext(folder: &Path, stem: &OsStr, ext: &str) -> PathBuf {
    let mut n = stem.to_os_string();
    n.push(".");
    n.push(ext);
    folder.join(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_lengths() {
        let n = |s: &str, k| numbered(s.as_ref(), k).into_string().unwrap();
        assert_eq!(n("a.b", 1), "a.b");
        assert_eq!(n("a.b", 2), "a.b (2)");
        let long = "照".repeat(83); // 249 bytes
        let got = n(&long, 12);
        assert!(got.len() + 5 <= 255 && got.ends_with(" (12)"), "{got}");
        assert_eq!(
            with_ext(Path::new("x"), "a.b".as_ref(), "HEIC"),
            Path::new("x/a.b.HEIC")
        );
    }

    #[test]
    fn keys_follow_file_systems() {
        let k = |a: &str, b: &str| key(Path::new(a), b.as_ref());
        assert_eq!(k("DCIM", "Été"), k("dcim", "e\u{301}te\u{301}"));
        assert_ne!(k("a", "b"), k("b", "b"));
    }

    #[test]
    fn names_for_other_systems() {
        let s = |t: &str| safe(t.as_ref()).into_string().unwrap();
        assert_eq!(s("12:30 \"x\"?"), "12_30 _x__");
        assert_eq!(s("folder. "), "folder");
        assert_eq!(s("con"), "_con");
        assert_eq!(s("COM1.heic"), "_COM1.heic");
        assert_eq!(s("comet"), "comet");
        assert_eq!(s("..."), "_");
    }

    #[test]
    fn stored_exactly() {
        #[derive(Serialize, Deserialize)]
        struct T(#[serde(with = "os")] OsString);
        let mut all: Vec<OsString> = vec!["妈妈 \"x\"\n😀.heic".into(), r"C:\a\b".into()];
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            all.push(OsString::from_vec(vec![b'a', 0xff, b'/']));
        }
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            all.push(OsString::from_wide(&[0x61, 0xd800]));
        }
        for n in all {
            let j = serde_json::to_string(&T(n.clone())).unwrap();
            assert!(!j.contains('\n'));
            assert_eq!(serde_json::from_str::<T>(&j).unwrap().0, n);
        }
    }
}
