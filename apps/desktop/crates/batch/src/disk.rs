//! What the operating system says about files, in the few words this program needs.
use crate::reach;
use motion_core::Error;
use serde::{Deserialize, Serialize};
use std::fs::Metadata;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Why a file was not converted. The words are stable: they are written to the journal and used by the windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    /// Photo without its movie, or the other way round.
    Half,
    /// A photo that once had a clip inside.
    NoClip,
    /// Cut off or damaged.
    Broken,
    /// Healthy, but not something the converter handles.
    Unsupported,
    /// A motion photo of another maker. Not tested on real phones yet, so left alone.
    Coming,
    /// The original, or a folder of originals, may not be read.
    Denied,
    /// Only a placeholder is on this computer.
    Cloud,
    /// In use by another program.
    Busy,
    /// The original is no longer where it was.
    Missing,
    /// The original changed after it was looked at.
    Changed,
    /// The path of the new file is too long.
    TooLong,
    /// The new place refuses this file or folder name, or this one folder.
    DestRefused,
    /// A name that ends with a dot or a space, here or on the way there: Windows would open another file.
    BadEnding,
    /// A photo library. It has its own rules and is left alone.
    Library,
    /// Anything else. The detail tells.
    Other,
}

impl Code {
    pub const ALL: [Code; 15] = [
        Code::Half,
        Code::NoClip,
        Code::Broken,
        Code::Denied,
        Code::Changed,
        Code::Missing,
        Code::Cloud,
        Code::Busy,
        Code::TooLong,
        Code::DestRefused,
        Code::BadEnding,
        Code::Coming,
        Code::Unsupported,
        Code::Library,
        Code::Other,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Code::Half => "half",
            Code::NoClip => "no_clip",
            Code::Broken => "broken",
            Code::Unsupported => "unsupported",
            Code::Coming => "coming",
            Code::Denied => "denied",
            Code::Cloud => "cloud",
            Code::Busy => "busy",
            Code::Missing => "missing",
            Code::Changed => "changed",
            Code::TooLong => "too_long",
            Code::DestRefused => "dest_refused",
            Code::BadEnding => "bad_ending",
            Code::Library => "library",
            Code::Other => "other",
        }
    }
    /// Can trying again help, once the user has done something about it?
    pub fn retry(self) -> bool {
        !matches!(
            self,
            Code::Unsupported
                | Code::Coming
                | Code::NoClip
                | Code::Library
                // with a better name, it is another file for this program
                | Code::BadEnding
        )
    }
}

/// What went wrong with one read or write.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Full,
    Denied,
    Missing,
    TooLong,
    BadName,
    Busy,
    /// The system has given up waiting for that disk, see `reach.rs`. It says nothing about files.
    Silent,
    Other,
}

#[cfg(unix)]
fn fault_of(n: i32) -> Fault {
    use rustix::io::Errno as E;
    match E::from_raw_os_error(n) {
        E::NOSPC | E::DQUOT => Fault::Full,
        E::ACCESS | E::PERM | E::ROFS => Fault::Denied,
        E::NOENT | E::NOTDIR | E::NXIO | E::NODEV | E::STALE => Fault::Missing,
        E::NAMETOOLONG => Fault::TooLong,
        E::INVAL | E::ILSEQ => Fault::BadName,
        E::BUSY | E::TXTBSY => Fault::Busy,
        _ => Fault::Other,
    }
}

/// Windows error numbers, kept apart so that they can be tested on any system.
#[cfg(any(windows, test))]
fn windows_fault(n: i32) -> Fault {
    match n {
        112 | 39 | 1295 => Fault::Full, // DISK_FULL, HANDLE_DISK_FULL, DISK_QUOTA_EXCEEDED
        5 | 19 | 1314 | 65 => Fault::Denied, // ACCESS_DENIED, WRITE_PROTECT, PRIVILEGE_NOT_HELD
        2 | 3 | 15 | 21 | 53 | 55 | 64 | 67 | 433 | 1006 | 1167 => Fault::Missing,
        206 | 111 => Fault::TooLong, // FILENAME_EXCED_RANGE, BUFFER_OVERFLOW
        123 | 1920 => Fault::BadName, // INVALID_NAME
        32 | 33 => Fault::Busy,      // SHARING_VIOLATION, LOCK_VIOLATION
        _ => Fault::Other,
    }
}

#[cfg(windows)]
fn fault_of(n: i32) -> Fault {
    windows_fault(n)
}

pub fn fault(e: &io::Error) -> Fault {
    match (e.raw_os_error(), e.kind()) {
        (Some(n), _) => fault_of(n),
        (_, io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded) => Fault::Full,
        (_, io::ErrorKind::PermissionDenied) => Fault::Denied,
        (_, io::ErrorKind::NotFound) => Fault::Missing,
        // not what the system itself calls a timeout, which may come at once and be about one file only
        (None, io::ErrorKind::TimedOut) => Fault::Silent,
        _ => Fault::Other,
    }
}

/// The converter passes system errors on as text. Rust always ends them with the number.
pub fn core_fault(e: &Error) -> Option<Fault> {
    let Error::Io(t) = e else { return None };
    let n = t.rsplit_once("(os error ")?.1.trim_end_matches(')');
    Some(n.parse().map_or(Fault::Other, fault_of))
}

/// Size and modification time: enough to notice that an original changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub struct Stamp(pub u64, pub i64, pub u32);

impl Stamp {
    pub fn of(m: &Metadata) -> Self {
        let (s, n) = match m.modified().map(|t| t.duration_since(UNIX_EPOCH)) {
            Ok(Ok(d)) => (d.as_secs() as i64, d.subsec_nanos()),
            Ok(Err(e)) => {
                let d = e.duration();
                // seconds rounded down, nanoseconds counted up, as everywhere else
                match d.subsec_nanos() {
                    0 => (-(d.as_secs() as i64), 0),
                    n => (-(d.as_secs() as i64) - 1, 1_000_000_000 - n),
                }
            }
            Err(_) => (0, 0),
        };
        Self(m.len(), s, n)
    }
    pub fn time(self) -> Option<SystemTime> {
        let whole = Duration::from_secs(self.1.unsigned_abs());
        let t = if self.1 < 0 {
            UNIX_EPOCH.checked_sub(whole)
        } else {
            UNIX_EPOCH.checked_add(whole)
        };
        t?.checked_add(Duration::from_nanos(self.2.into()))
    }
}

/// Is the content somewhere else, so that reading would start a download?
pub fn in_cloud(m: &Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000;
        m.st_flags() & SF_DATALESS != 0
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // OFFLINE, RECALL_ON_OPEN, RECALL_ON_DATA_ACCESS
        m.file_attributes() & (0x1000 | 0x4_0000 | 0x40_0000) != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = m;
        false
    }
}

/// Free space for a folder that may not exist yet.
pub fn free_space(path: &Path) -> Option<u64> {
    let _work = reach::begin(&reach::Lately::default());
    let there = path.ancestors().find(|p| reach::is_dir(p))?;
    reach::free(there).ok()
}

/// May new things be made in this folder? Only asks, changes nothing. Windows cannot tell without trying.
pub fn writable(folder: &Path) -> bool {
    #[cfg(unix)]
    {
        reach::may_write(folder).is_ok()
    }
    #[cfg(not(unix))]
    {
        reach::is_dir(folder)
    }
}

/// The deepest folder that contains all of these. Nothing if that would be a whole disk or computer.
pub fn common_parent(list: &[PathBuf]) -> Option<PathBuf> {
    let mut it = list.iter();
    let mut base = it.next()?.clone();
    for p in it {
        while !p.starts_with(&base) {
            if !base.pop() {
                return None;
            }
        }
    }
    base.file_name()?;
    Some(base)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_errors() {
        for (n, want) in [
            (112, Fault::Full),
            (39, Fault::Full),
            (5, Fault::Denied),
            (19, Fault::Denied),
            (3, Fault::Missing),
            (21, Fault::Missing),
            (1167, Fault::Missing),
            (206, Fault::TooLong),
            (123, Fault::BadName),
            (32, Fault::Busy),
            (9999, Fault::Other),
        ] {
            assert_eq!(windows_fault(n), want, "{n}");
        }
    }

    #[test]
    fn errors_from_the_converter() {
        #[cfg(unix)]
        let full = 28;
        #[cfg(windows)]
        let full = 112;
        let e = Error::from(io::Error::from_raw_os_error(full));
        assert_eq!(core_fault(&e), Some(Fault::Full));
        assert_eq!(core_fault(&Error::Io("odd".into())), None);
        assert_eq!(core_fault(&Error::Truncated), None);
    }

    #[test]
    fn times_before_1970() {
        let t = Stamp(0, -2, 250_000_000).time().unwrap();
        assert_eq!(
            UNIX_EPOCH.duration_since(t).unwrap(),
            Duration::from_millis(1750)
        );
    }

    #[test]
    fn common_folders() {
        let c = |v: &[&str]| common_parent(&v.iter().map(PathBuf::from).collect::<Vec<_>>());
        assert_eq!(c(&["/a/b"]), Some("/a/b".into()));
        assert_eq!(c(&["/a/b", "/a/c/d"]), Some("/a".into()));
        assert_eq!(c(&["/a/b", "/a/bc"]), Some("/a".into()));
        assert_eq!(c(&["/a", "/b"]), None);
        assert_eq!(c(&["/"]), None);
    }
}
