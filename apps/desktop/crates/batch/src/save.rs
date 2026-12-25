//! Gives new files their names. The converter plans what is to be written and checks the plan against the originals,
//! see [`motion_core::plan_iphone`]; here it is written to a temporary file (`.stillmoves-….part`), read back and
//! compared with the plan, and only then gets its real name, as [`motion_core::to_iphone_file`] does it. The
//! difference: a disk that the system has given up on is not asked again, and nothing is taken back there. What has
//! its real name is complete, and the photo comes last, so the next run can tell what there is.
use crate::reach::{self, Open, Source};
use motion_core::{Error, Outcome, Output, Report, Source as _, ToIphone, ToSamsung};
use sha2::{Digest, Sha256};
use std::cell::RefCell;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) struct Saved {
    pub outcome: Outcome,
    /// Only for iPhone pairs.
    pub content_id: Option<String>,
    pub report: Report,
    /// Of every file, as it was read back.
    pub sums: Vec<String>,
}

pub(crate) fn iphone(photo: &Path, [video, still]: [&Path; 2]) -> motion_core::Result<Saved> {
    let src = Source::open(photo)?;
    let p = motion_core::plan_iphone(&src, &ToIphone::default())?;
    let (outcome, sums) = save(&[(&p.video, video), (&p.still, still)])?;
    Ok(Saved {
        outcome,
        content_id: Some(p.content_id),
        report: p.report,
        sums,
    })
}

pub(crate) fn samsung(still: &Path, video: &Path, out: &Path) -> motion_core::Result<Saved> {
    let (s, v) = (Source::open(still)?, Source::open(video)?);
    let p = motion_core::plan_samsung(&s, &v, &ToSamsung::default())?;
    let (outcome, sums) = save(&[(&p.photo, out)])?;
    Ok(Saved {
        outcome,
        content_id: None,
        report: p.report,
        sums,
    })
}

/// Files to delete unless everything worked.
#[derive(Default)]
struct Undo(Vec<PathBuf>);
impl Drop for Undo {
    fn drop(&mut self) {
        for p in &self.0 {
            // not asked if its disk was given up: then it is cleaned later
            let _ = reach::remove(p);
        }
    }
}

/// Temporary files, and whether they have got their real name instead.
#[derive(Default)]
struct Temps(Vec<(PathBuf, bool)>);
impl Drop for Temps {
    fn drop(&mut self) {
        for (p, moved) in &self.0 {
            let Err(e) = reach::remove(p) else { continue };
            // it is also not found while its disk is away, and that may be back in a moment
            let missing = reach::missing(&e) && (*moved || reach::absent(p));
            // if its disk was given up, this photo is not finished, and that is known already
            if !missing && !reach::silent(p) {
                LEFT.with_borrow_mut(|l| l.push(p.clone()));
            }
        }
    }
}
thread_local! {
    static LEFT: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}
/// Temporary files that this thread could not delete. Another program may have them open, such as a virus scanner.
pub(crate) fn left() -> Vec<PathBuf> {
    LEFT.take()
}

const BLOCK: usize = 1 << 18;

/// The sum of this file if it is exactly what was planned.
fn compared(data: &Output<'_>, path: &Path) -> motion_core::Result<Option<String>> {
    let mut f = Open::old(path)?;
    let m = f.ask("stat", std::fs::File::metadata)?;
    if !m.is_file() || m.len() != data.size() {
        return Ok(None);
    }
    let (mut a, mut b) = (vec![0; BLOCK], vec![0; BLOCK]);
    let mut sum = Sha256::new();
    let mut at = 0;
    while at < data.size() {
        let n = (data.size() - at).min(BLOCK as u64) as usize;
        let (Some(a), Some(b)) = (a.get_mut(..n), b.get_mut(..n)) else {
            return Ok(None);
        };
        f.read_exact(a)?;
        data.read_at(at, b)?;
        if a != b {
            return Ok(None);
        }
        sum.update(a);
        at += n as u64;
    }
    // it must not have grown meanwhile
    let more = f.read(&mut [0])?;
    Ok((more == 0).then(|| crate::books::hex(sum.finalize())))
}

/// Is there already exactly this file? Whatever else is there keeps its name.
fn existing(data: &Output<'_>, path: &Path) -> motion_core::Result<Option<String>> {
    match reach::meta(path) {
        Err(e) if reach::silent(path) => return Err(e.into()),
        Err(_) => return Ok(None),
        Ok(_) => {}
    }
    match compared(data, path) {
        Ok(Some(s)) => Ok(Some(s)),
        Err(e) if reach::silent(path) => Err(e),
        _ => Err(Error::OutputExists),
    }
}

fn save(files: &[(&Output<'_>, &Path)]) -> motion_core::Result<(Outcome, Vec<String>)> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let mut temps = Temps::default();
    let mut names: Vec<Option<PathBuf>> = Vec::new();
    let mut sums = Vec::new();
    for (data, path) in files {
        if let Some(sum) = existing(data, path)? {
            sums.push(sum);
            names.push(None);
            continue;
        }
        let n = COUNT.fetch_add(1, Ordering::Relaxed);
        let temp = path.with_file_name(format!(".stillmoves-{}-{n}.part", std::process::id()));
        let _pen = crate::pen()?;
        // noted first: it may be there although the system says that it could not be made
        temps.0.push((temp.clone(), false));
        let mut f = Open::with(&temp, OpenOptions::new().write(true).create_new(true))?;
        data.write_to(&mut f as &mut dyn Write)?;
        f.ask("sync", |f| reach::sync(f, true))?;
        // Windows cannot rename open files
        drop(f);
        let same = compared(data, &temp)?;
        sums.push(same.ok_or(Error::SelfCheck("the result cannot be read back"))?);
        names.push(Some(temp));
    }
    let mut done = Undo::default();
    let (mut kept, mut new) = (0, 0);
    for (temp, (data, path)) in names.iter().zip(files) {
        let Some(temp) = temp else {
            kept += 1;
            continue;
        };
        match publish(temp, path) {
            Ok(moved) => {
                for t in temps.0.iter_mut().filter(|t| t.0 == *temp) {
                    t.1 = moved;
                }
                done.0.push(path.to_path_buf());
            }
            // It may have its name all the same: nothing had it before, and nobody else has this content.
            Err(e) => match existing(data, path) {
                Ok(Some(_)) => done.0.push(path.to_path_buf()),
                _ => return Err(e),
            },
        }
        new += 1;
        sync_folder(path);
        if reach::silent(path) {
            return Err(Error::Io("no answer".into()));
        }
    }
    done.0.clear();
    let outcome = match (kept, new) {
        (_, 0) => Outcome::AlreadyDone,
        (0, _) => Outcome::Written,
        _ => Outcome::Resumed,
    };
    Ok((outcome, sums))
}

type Way = fn(&Path, &Path) -> std::io::Result<()>;

/// Give a finished file its name in one step, unless the name is taken. False if it has the old one as well.
fn publish(temp: &Path, path: &Path) -> motion_core::Result<bool> {
    for (way, moves) in [(reach::rename_new as Way, true), (reach::link, false)] {
        match way(temp, path) {
            Ok(()) => return Ok(moves),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists || reach::silent(path) => {
                return Err(e.into());
            }
            // this file system cannot do it
            Err(_) => {}
        }
    }
    // Memory cards (FAT) know neither way. The name can only be taken between these two lines.
    match reach::meta(path) {
        Ok(_) => return Err(Error::OutputExists),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        Err(_) => {}
    }
    reach::rename(temp, path)?;
    Ok(true)
}

/// Make the new name survive a power cut, where the system offers a way.
fn sync_folder(path: &Path) {
    #[cfg(all(unix, any(test, feature = "testing")))]
    if reach::as_windows() {
        return;
    }
    #[cfg(unix)]
    if let Some(dir) = path.parent()
        && let Ok(d) = Open::old(dir)
    {
        let _ = d.ask("sync", |f| reach::sync(f, true));
    }
    #[cfg(not(unix))]
    let _ = path;
}

// the samples are not there on Windows
#[cfg(all(test, not(windows)))]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::reach::{Lately, Play, begin};
    use crate::util::{samsung, temp, write};
    use crate::{DISKS, PLAYED, lock};
    use std::sync::Arc;

    /// A disk that does not answer: what is there under that name is not known, so it is neither free nor somebody
    /// else's; and what may not have its name for good is not called done.
    #[test]
    fn no_answer_is_not_a_result() {
        // the last question is about the folder, and nobody asks that there
        if reach::as_windows() {
            return;
        }
        let dir = temp("save-silent");
        let photo = dir.join("a.heic");
        write(&photo, &samsung(1));
        let out = dir.join("out");
        std::fs::create_dir(&out).unwrap();
        let (video, still) = (out.join("a.MOV"), out.join("a.HEIC"));
        lock(&DISKS).push(out.clone());
        // nobody answers this question about this file, and nothing after it
        let silent = |step: &'static str, file: &Path, all: bool| {
            let _new = begin(&Lately::default());
            let file = file.to_path_buf();
            let (away, disk) = (std::sync::atomic::AtomicBool::new(false), out.clone());
            let play = move |what: &str, p: &Path| {
                if what == step && p == file {
                    away.store(true, Ordering::SeqCst);
                }
                match away.load(Ordering::SeqCst) && p.starts_with(&disk) {
                    true => Play::Fails {
                        done: true,
                        long: true,
                    },
                    false => Play::Go,
                }
            };
            *lock(&PLAYED) = Some(Arc::new(play));
            let src = Source::open(&photo).unwrap();
            let p = motion_core::plan_iphone(&src, &ToIphone::default()).unwrap();
            let r = match all {
                true => iphone(&photo, [&video, &still]).map(drop),
                false => existing(&p.video, &video).map(drop),
            };
            *lock(&PLAYED) = None;
            r
        };
        // the folder is brought to the disk when the movie has its name, and the second time when the photo has
        assert!(silent("sync", &out, true).is_err());
        assert!(video.exists() && !still.exists());
        assert!(silent("sync", &out, true).is_err());
        assert!(video.exists() && still.exists());
        assert!(silent("meta", &video, false).is_err());
        let r = silent("read", &video, false);
        assert!(matches!(r, Err(Error::Io(_))), "{r:?}");
        lock(&DISKS).retain(|d| *d != out);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
