//! What an interrupted run left in a new folder: temporary files, and movies whose photo was never written. If the
//! rest of a batch goes somewhere else because that disk does not answer, nobody waits for it to be cleaned: that is
//! tried beside the work, and what could not be cleaned is told.
use crate::ask::asking;
use crate::job::{Entry, Inner, Job, State};
use crate::{Control, dest, lock, names, reading, stale};
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Where work on one photo had begun and was not finished.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Half {
    i: u32,
    stem: OsString,
    /// The new folder; empty: beside the original.
    pub root: PathBuf,
    /// Folders it may be in, with the names of its files there.
    folders: Vec<(PathBuf, Vec<PathBuf>)>,
    /// The names were free when it began, so a file with such a name is this program's.
    fresh: bool,
}

impl Half {
    fn beside(&self) -> bool {
        self.root.as_os_str().is_empty()
    }
    /// The folder to tell the user.
    fn place(&self) -> &Path {
        match self.folders.first() {
            Some((f, _)) if self.beside() => f,
            _ => &self.root,
        }
    }
}

impl Inner {
    /// What is known to have begun and is not finished.
    fn begun(&self) -> impl Iterator<Item = Half> {
        let all = (0..).zip(&self.entries);
        let open = all.filter(|(_, e)| matches!(e.state, State::Pending | State::Left));
        open.filter_map(|(i, e)| self.half(i, e))
    }
    fn half(&self, i: u32, e: &Entry) -> Option<Half> {
        let (stem, d, fresh) = e.begun.as_ref()?;
        let root = self.dests.get(*d as usize)?;
        let beside = root.as_os_str().is_empty();
        let rel = self.home(e, beside);
        let mut folders = vec![root.join(&rel)];
        if !beside {
            folders.push(root.join(names::safe_path(&rel)));
        }
        folders.dedup();
        let files = |f: PathBuf| {
            let files = e.results(&f, stem);
            (f, files)
        };
        Some(Half {
            i,
            stem: stem.clone(),
            root: root.clone(),
            folders: folders.into_iter().map(files).collect(),
            fresh: *fresh,
        })
    }
    /// The rest goes somewhere else.
    pub(crate) fn leave_halves(&mut self) {
        let new: Vec<Half> = self.begun().collect();
        self.halves.extend(new);
        for e in &mut self.entries {
            e.begun = None;
        }
    }
    /// This one is complete, in a place that the batch has come back to. Whatever is there now is not half.
    pub(crate) fn whole(&mut self, i: u32, stem: &OsStr, d: u16) {
        let root = self.dests.get(d as usize);
        self.halves
            .retain(|h| h.i != i || h.stem != stem || Some(&h.root) != root);
    }
}

impl Job {
    /// Remove what a killed run left behind where new files go now. Only looks into folders of its own where work
    /// had begun and was not finished. Nothing is locked while the disk is asked.
    pub fn tidy(&self) {
        let Ok(_pen) = crate::pen() else {
            return;
        };
        let (now, old) = {
            let g = lock(&self.inner);
            let here = |h: &&Half| g.dests.last() == Some(&h.root);
            let old: Vec<Half> = g.halves.iter().filter(here).cloned().collect();
            (g.begun().collect::<Vec<_>>(), old)
        };
        let mut seen = BTreeSet::new();
        for h in &now {
            clean(h, &mut seen);
        }
        let done: Vec<Half> = old.into_iter().filter(|h| clean(h, &mut seen)).collect();
        lock(&self.inner).halves.retain(|h| !done.contains(h));
    }

    /// The same where new files do not go any more. That disk may never answer, so this runs beside everything else,
    /// and only once at a time: a second thread would hang as well. True if something has changed.
    pub fn sweep(&self) -> bool {
        static BUSY: AtomicBool = AtomicBool::new(false);
        struct Over;
        impl Drop for Over {
            fn drop(&mut self) {
                BUSY.store(false, Ordering::SeqCst);
            }
        }
        let list: Vec<Half> = {
            let g = lock(&self.inner);
            let away = |h: &&Half| g.dests.last() != Some(&h.root);
            g.halves.iter().filter(away).cloned().collect()
        };
        if list.is_empty() {
            return false;
        }
        self.swept.store(true, Ordering::SeqCst);
        if BUSY.swap(true, Ordering::SeqCst) {
            return true;
        }
        let _over = Over;
        let _reads = reading();
        for h in list {
            let folders: Vec<PathBuf> = h.folders.iter().map(|(f, _)| real(f)).collect();
            let Some(_turf) = Turf::sweep(folders) else {
                continue;
            };
            if clean(&h, &mut BTreeSet::new()) {
                lock(&self.inner).halves.retain(|x| *x != h);
            }
            if stale() {
                break;
            }
        }
        true
    }

    /// Folders that new files do not go to any more, and where there may still be half a file: cleaning them was
    /// tried, and is not done.
    pub fn half_files(&self) -> Vec<PathBuf> {
        if !self.swept.load(Ordering::SeqCst) {
            return vec![];
        }
        let g = lock(&self.inner);
        let mut all: Vec<PathBuf> = Vec::new();
        for h in &g.halves {
            if !all.iter().any(|p| p == h.place()) {
                all.push(h.place().into());
            }
        }
        all
    }
}

/// True if nothing of it is there any more.
fn clean(h: &Half, seen: &mut BTreeSet<PathBuf>) -> bool {
    let _asks = asking(h.place());
    if h.beside() {
        if !h.folders.iter().all(|(f, _)| f.is_dir()) {
            return false;
        }
    } else if !dest::is_marked(&h.root) {
        // deleted by the user, or is its disk away?
        return gone(&h.root) && h.root.parent().is_some_and(Path::is_dir);
    }
    let mut all = true;
    for (folder, files) in &h.folders {
        // asked first, because whoever has a pen cannot be told to end
        let temporary = || -> std::io::Result<bool> {
            let list = match fs::read_dir(folder) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
                l => l?,
            };
            for e in list {
                let name = e?.file_name();
                let name = name.to_string_lossy();
                if name.starts_with(".stillmoves-") && name.ends_with(".part") {
                    return Ok(true);
                }
            }
            Ok(false)
        };
        let Ok(some) = temporary() else {
            all = false;
            continue;
        };
        let Ok(_pen) = crate::pen() else {
            return false;
        };
        if some && seen.insert(folder.clone()) {
            let _ = motion_core::remove_leftovers(folder, Duration::ZERO);
            all &= matches!(temporary(), Ok(false));
        }
        if let ([movie, photo], true) = (&**files, h.fresh)
            && photo.symlink_metadata().is_err()
            && made_here(movie)
        {
            all &= fs::remove_file(movie).is_ok();
        }
    }
    all
}

fn gone(p: &Path) -> bool {
    p.symlink_metadata()
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
}

/// The converter's own identifiers are UUIDs of version 8; phones make version 4. So a movie that somebody else
/// put under this name is never touched.
fn made_here(movie: &Path) -> bool {
    movie.symlink_metadata().is_ok_and(|m| m.is_file())
        && motion_core::inspect_video_file(movie).is_ok_and(|v| {
            v.content_id
                .is_some_and(|id| id.as_bytes().get(14) == Some(&b'8'))
        })
}

/// Where this really is, also if it is still to be made.
fn real(p: &Path) -> PathBuf {
    let _asks = asking(p);
    if let Ok(p) = dunce::canonicalize(p) {
        return p;
    }
    match (p.parent().map(dunce::canonicalize), p.file_name()) {
        (Some(Ok(up)), Some(name)) => up.join(name),
        _ => p.into(),
    }
}

/// Folders that are being written to, and the ones that are being cleaned. Never the same: a temporary file that
/// is still needed looks like one that was left behind.
struct Lands {
    used: Vec<PathBuf>,
    swept: Vec<PathBuf>,
}
static LANDS: Mutex<Lands> = Mutex::new(Lands {
    used: vec![],
    swept: vec![],
});
fn meet(a: &[PathBuf], b: &[PathBuf]) -> bool {
    let mut all = a.iter().flat_map(|a| b.iter().map(move |b| (a, b)));
    all.any(|(a, b)| a.starts_with(b) || b.starts_with(a))
}

pub(crate) struct Turf {
    used: Vec<PathBuf>,
    sweeps: bool,
}
impl Turf {
    /// New files go here. Waits until nobody cleans there. `None`: the user does not want to wait.
    pub fn work(folders: &[PathBuf], control: &Control) -> Option<Self> {
        let used: Vec<PathBuf> = folders.iter().map(|p| real(p)).collect();
        // who cleans there may wait for the disk
        let _asks = folders.first().map(|f| asking(f));
        loop {
            {
                let mut l = lock(&LANDS);
                if !meet(&used, &l.swept) {
                    l.used.extend(used.iter().cloned());
                    return Some(Self {
                        used,
                        sweeps: false,
                    });
                }
            }
            if control.stopped() {
                return None;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    /// `None`: new files go there now.
    fn sweep(folders: Vec<PathBuf>) -> Option<Self> {
        let mut l = lock(&LANDS);
        if meet(&folders, &l.used) {
            return None;
        }
        l.swept = folders;
        Some(Self {
            used: vec![],
            sweeps: true,
        })
    }
}
impl Drop for Turf {
    fn drop(&mut self) {
        let mut l = lock(&LANDS);
        if self.sweeps {
            l.swept.clear();
        }
        for p in &self.used {
            if let Some(i) = l.used.iter().position(|u| u == p) {
                l.used.swap_remove(i);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[allow(clippy::unwrap_used)]
    fn nobody_cleans_where_files_are_made() {
        let p = |s: &str| vec![PathBuf::from(s)];
        let c = Control::default();
        let work = Turf::work(&p("/nowhere/a"), &c).unwrap();
        assert!(Turf::sweep(p("/nowhere/a/sub")).is_none());
        let sweep = Turf::sweep(p("/nowhere/b/sub")).unwrap();
        // it would have to wait for that, and the user does not want to
        c.stop();
        assert!(Turf::work(&p("/nowhere/b"), &c).is_none());
        assert!(Turf::work(&p("/nowhere/c"), &c).is_some());
        drop((work, sweep));
        assert!(Turf::sweep(p("/nowhere/a/sub")).is_some());
        assert!(Turf::work(&p("/nowhere/b"), &c).is_some());
    }
}
