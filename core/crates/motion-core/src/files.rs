//! Conversions from file to file. Sources are read on demand, and existing files are never replaced.
//!
//! A result is written to a temporary file (`.stillmoves-….part`) in the destination folder, flushed to the
//! disk, read back and compared with the original, and only then gets its real name. So a file with its real
//! name is always complete, whatever happens. For a pair the movie is named first and the photo last: **if the
//! photo is there, the movie is too.** An interruption can leave `.part` files, or a complete movie without its
//! photo; converting again recognises that movie and finishes the pair.
use crate::convert::{
    ToIphone, ToSamsung, check_iphone, check_samsung, draft_iphone, draft_samsung,
};
use crate::error::{Error, Result};
use crate::inspect::{Info, VideoInfo, inspect_source, inspect_video_source};
use crate::notice::Report;
use crate::source::{FileSource, Output, Source, View};
use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// How the files of a successful conversion came to be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Written,
    /// An interrupted earlier conversion had written the movie; the photo was missing and is there now.
    Resumed,
    /// An earlier conversion had finished: the files were there already, byte for byte as they should be.
    AlreadyDone,
}

impl Outcome {
    pub fn name(self) -> &'static str {
        match self {
            Outcome::Written => "written",
            Outcome::Resumed => "resumed",
            Outcome::AlreadyDone => "already_done",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub outcome: Outcome,
    /// Only for iPhone pairs.
    pub content_id: Option<String>,
    pub still_time_us: Option<u64>,
    pub report: Report,
}

pub fn inspect_file(path: &Path) -> Result<Info> {
    Ok(inspect_source(&FileSource::open(path)?))
}

pub fn inspect_video_file(path: &Path) -> Result<VideoInfo> {
    inspect_video_source(&FileSource::open(path)?)
}

pub fn to_iphone_file(
    photo: &Path,
    still_out: &Path,
    video_out: &Path,
    options: &ToIphone,
) -> Result<Saved> {
    let src = FileSource::open(photo)?;
    let p = draft_iphone(&src, options)?;
    let outcome = save(&[(&p.video, video_out), (&p.still, still_out)], &|f| {
        let [video, still] = f else {
            return Err(Error::SelfCheck("files"));
        };
        check_iphone(&src, still, video, &p.content_id, p.still_time_us)
    })?;
    Ok(Saved {
        outcome,
        content_id: Some(p.content_id),
        still_time_us: p.still_time_us,
        report: p.report,
    })
}

pub fn to_samsung_file(
    still: &Path,
    video: &Path,
    out: &Path,
    options: &ToSamsung,
) -> Result<Saved> {
    let (s, v) = (FileSource::open(still)?, FileSource::open(video)?);
    let p = draft_samsung(&s, &v, options)?;
    let outcome = save(&[(&p.photo, out)], &|f| {
        let [photo] = f else {
            return Err(Error::SelfCheck("files"));
        };
        check_samsung(&s, &v, photo, p.still_time_us)
    })?;
    Ok(Saved {
        outcome,
        content_id: None,
        still_time_us: p.still_time_us,
        report: p.report,
    })
}

const PREFIX: &str = ".stillmoves-";
const SUFFIX: &str = ".part";

/// Delete temporary files left behind by interrupted conversions in `folder`. Pass an age that no running
/// conversion can have. Returns how many were deleted.
pub fn remove_leftovers(folder: &Path, older_than: Duration) -> Result<usize> {
    let mut n = 0;
    for e in fs::read_dir(folder)? {
        let e = e?;
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(PREFIX) || !name.ends_with(SUFFIX) {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        let age = meta.modified().ok().and_then(|t| t.elapsed().ok());
        if meta.is_file()
            && age.is_some_and(|a| a >= older_than)
            && fs::remove_file(e.path()).is_ok()
        {
            n += 1;
        }
    }
    Ok(n)
}

/// Files to delete unless everything worked.
#[derive(Default)]
struct Undo(Vec<PathBuf>);
impl Drop for Undo {
    fn drop(&mut self) {
        for p in &self.0 {
            let _ = fs::remove_file(p);
        }
    }
}

/// Is there already exactly this file?
fn existing(data: &Output<'_>, path: &Path) -> Result<Option<FileSource>> {
    if path.symlink_metadata().is_err() {
        return Ok(None);
    }
    let old = FileSource::open(path).map_err(|_| Error::OutputExists)?;
    let same = old.size() == data.size()
        && View::new(&old)
            .same(0, &View::new(data), 0, data.size())
            .unwrap_or(false);
    if same {
        Ok(Some(old))
    } else {
        Err(Error::OutputExists)
    }
}

type Check<'a> = &'a dyn Fn(&[FileSource]) -> Result<()>;

fn save(files: &[(&Output<'_>, &Path)], check: Check<'_>) -> Result<Outcome> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut temps = Undo::default();
    let mut names: Vec<Option<PathBuf>> = Vec::new();
    let mut ready = Vec::new();
    for (data, path) in files {
        if let Some(old) = existing(data, path)? {
            ready.push(old);
            names.push(None);
            continue;
        }
        let name = format!(
            "{PREFIX}{}-{}{SUFFIX}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let temp = path.with_file_name(name);
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)?;
        temps.0.push(temp.clone());
        data.write_to(&mut f)?;
        f.sync_all()?;
        ready.push(FileSource::open(&temp)?);
        names.push(Some(temp));
    }
    check(&ready)?;
    // Windows cannot rename open files
    drop(ready);
    let mut done = Undo::default();
    let mut kept = 0;
    for (temp, (_, path)) in names.iter().zip(files) {
        let Some(temp) = temp else {
            kept += 1;
            continue;
        };
        publish(temp, path)?;
        done.0.push(path.to_path_buf());
        sync_folder(path);
    }
    let outcome = match (kept, done.0.is_empty()) {
        (_, true) => Outcome::AlreadyDone,
        (0, _) => Outcome::Written,
        _ => Outcome::Resumed,
    };
    done.0.clear();
    Ok(outcome)
}

/// Give a finished file its name in one step, unless the name is taken.
fn publish(temp: &Path, path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        match renameat_with(CWD, temp, CWD, path, RenameFlags::NOREPLACE) {
            Ok(()) => return Ok(()),
            Err(rustix::io::Errno::EXIST) => return Err(Error::OutputExists),
            // this file system cannot do it
            Err(_) => {}
        }
    }
    match fs::hard_link(temp, path) {
        Ok(()) => {
            let _ = fs::remove_file(temp);
            return Ok(());
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Err(Error::OutputExists),
        Err(_) => {}
    }
    // Memory cards (FAT) know neither way. The name can only be taken between these two lines.
    if path.symlink_metadata().is_ok() {
        return Err(Error::OutputExists);
    }
    Ok(fs::rename(temp, path)?)
}

/// Make the new name survive a power cut, where the system offers a way.
fn sync_folder(path: &Path) {
    #[cfg(unix)]
    if let Some(dir) = path.parent() {
        let dir = if dir.as_os_str().is_empty() {
            Path::new(".")
        } else {
            dir
        };
        if let Ok(d) = fs::File::open(dir) {
            let _ = d.sync_all();
        }
    }
    #[cfg(not(unix))]
    let _ = path;
}
