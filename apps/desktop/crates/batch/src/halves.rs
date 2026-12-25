//! What an interrupted run left in a new folder: temporary files, and movies whose photo was never written. If the
//! rest of a batch goes somewhere else because that disk does not answer, nobody waits for it to be cleaned: that is
//! tried beside the work, and what could not be cleaned is told.
use crate::ask::asking;
use crate::job::{Entry, Inner, Job, State};
use crate::{Control, Where, dest, lock, names, reach, reading, stale};
use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// What cleaning came to.
enum Swept {
    /// Nothing of it is there any more.
    Clean,
    /// Only these movies are there, and they may be somebody's. They stay.
    Unsure(Vec<PathBuf>),
    Not,
}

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
    /// Where the work that is left goes. It begins with cleaning there.
    fn tidied(&self) -> Option<&PathBuf> {
        let left = self.entries.iter().any(|e| e.state == State::Pending);
        self.dests.last().filter(|_| left)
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
    /// had begun and was not finished. Nothing is locked while the disk is asked. False if something may still be there
    /// that nobody has noted, because the disk was away.
    pub fn tidy(&self) -> bool {
        let Ok(_pen) = crate::pen() else {
            return false;
        };
        let (now, old) = {
            let g = lock(&self.inner);
            let here = |h: &&Half| g.dests.last() == Some(&h.root);
            let old: Vec<Half> = g.halves.iter().filter(here).cloned().collect();
            (g.begun().collect::<Vec<_>>(), old)
        };
        let _work = self.at_work(None);
        let mut seen = BTreeSet::new();
        let mut kept = Vec::new();
        let mut all = true;
        for h in &now {
            all &= !matches!(clean(h, &mut seen, true, &mut kept), Swept::Not);
        }
        // the work goes on here, and once it is finished, nobody would look for these any more
        let _ = self.parts(kept, vec![]);
        // the batch has been elsewhere since, and somebody may have put something here
        for h in old {
            let end = clean(&h, &mut seen, false, &mut Vec::new());
            self.cleaned(&h, end);
        }
        all
    }

    /// The same where new files do not go any more, or not yet again. That disk may never answer, so this runs beside everything else,
    /// and only once at a time: a second thread would hang as well. True if there is something new to tell.
    pub fn sweep(&self) -> bool {
        static BUSY: AtomicBool = AtomicBool::new(false);
        struct Over;
        impl Drop for Over {
            fn drop(&mut self) {
                BUSY.store(false, Ordering::SeqCst);
            }
        }
        let list: Vec<Half> = {
            let unsure = lock(&self.unsure);
            let g = lock(&self.inner);
            // also here, if the page says that a movie was left: the user may have seen to it
            let told = |h: &Half| unsure.iter().any(|x| x.0 == *h);
            let tidied = g.tidied();
            let due = |h: &&Half| tidied != Some(&h.root) || told(h);
            g.halves.iter().filter(due).cloned().collect()
        };
        if list.is_empty() && lock(&self.inner).parts.is_empty() {
            return false;
        }
        let told = || (self.half_files(), self.unsure_files(), self.part_files());
        // From the first time on, the page may say that something is left, while this is still waiting. So whatever comes
        // of it is new.
        let first = !self.swept.swap(true, Ordering::SeqCst) && !list.is_empty();
        let before = told();
        if BUSY.swap(true, Ordering::SeqCst) {
            return first || before != told();
        }
        let _over = Over;
        let _reads = reading();
        let _work = self.at_work(None);
        for h in list {
            let folders: Vec<PathBuf> = h.folders.iter().map(|(f, _)| real(f)).collect();
            let Some(_turf) = Turf::sweep(folders) else {
                continue;
            };
            let end = clean(&h, &mut BTreeSet::new(), false, &mut Vec::new());
            if stale() {
                break;
            }
            self.cleaned(&h, end);
        }
        let mut turf = None;
        self.clean_parts(|folder| {
            turf = None;
            turf = Turf::sweep(vec![real(folder)]);
            turf.is_some() && !stale()
        });
        first || before != told()
    }

    /// Tries once more to delete temporary files that could not be deleted, where `may` allows it. Only the very ones
    /// that were noted.
    pub(crate) fn clean_parts(&self, mut may: impl FnMut(&Path) -> bool) {
        let (list, dests) = {
            let g = lock(&self.inner);
            (g.parts.clone(), g.dests.clone())
        };
        let mut clean = Vec::new();
        for p in list {
            let Some(folder) = p.parent() else { continue };
            // the new folder that it is in, or the one of its original
            let root = dests.iter().filter(|d| !d.as_os_str().is_empty());
            let root = root.rev().find(|d| p.starts_with(d));
            let root = root.map_or(folder, PathBuf::as_path);
            if !may(folder) {
                continue;
            }
            let file = || reach::meta(&p).is_ok_and(|m| m.is_file());
            let deleted = reach::is_dir(root) && file() && reach::remove(&p).is_ok();
            // if the whole folder is gone: deleted by the user, or is its disk away?
            let up = || reach::gone(root) && root.parent().is_some_and(reach::is_dir);
            // or only the folder in it
            let inner = || reach::is_dir(root) && reach::gone(folder);
            if deleted || reach::absent(&p) || inner() || up() {
                clean.push((p.clone(), folder.to_path_buf(), root.to_path_buf()));
            }
        }
        if clean.is_empty() {
            return;
        }
        let gone = clean.iter().map(|c| c.0.clone()).collect();
        if self.parts(vec![], gone).is_err() {
            return;
        }
        // It may have been all that kept a folder of files that Photos has now. Only empty ones go this way.
        let over = || {
            let t = self.tally();
            t.pending + t.left + t.failed == 0
        };
        if self.plan().place == Where::Library && over() {
            for (_, folder, root) in clean {
                for up in folder
                    .ancestors()
                    .take_while(|u| *u != root && u.starts_with(&root))
                {
                    if reach::remove_dir(up).is_err() {
                        break;
                    }
                }
                dest::remove_if_unused(&root);
            }
        }
    }

    /// Folders with such files.
    pub fn part_files(&self) -> Vec<PathBuf> {
        let g = lock(&self.inner);
        let all: BTreeSet<_> = g.parts.iter().filter_map(|p| p.parent()).collect();
        all.into_iter().map(PathBuf::from).collect()
    }

    fn cleaned(&self, h: &Half, end: Swept) {
        let mut unsure = lock(&self.unsure);
        unsure.retain(|x| x.0 != *h);
        match end {
            Swept::Clean => lock(&self.inner).halves.retain(|x| x != h),
            Swept::Unsure(files) => unsure.push((h.clone(), files)),
            Swept::Not => {}
        }
    }

    /// Folders where there may still be half a file, although no new files go there: cleaning them was tried, and is
    /// not done.
    pub fn half_files(&self) -> Vec<PathBuf> {
        if !self.swept.load(Ordering::SeqCst) {
            return vec![];
        }
        let unsure = lock(&self.unsure);
        let g = lock(&self.inner);
        let mut all: Vec<PathBuf> = Vec::new();
        let tidied = g.tidied();
        for h in g.halves.iter().filter(|h| tidied != Some(&h.root)) {
            if !unsure.iter().any(|x| x.0 == *h) && !all.iter().any(|p| p == h.place()) {
                all.push(h.place().into());
            }
        }
        all
    }

    /// Movies in such folders whose photo is not there: half a result, or one that the user has put there, maybe the
    /// only one. They stay.
    pub fn unsure_files(&self) -> Vec<PathBuf> {
        let unsure = lock(&self.unsure);
        let g = lock(&self.inner);
        let open = unsure.iter().filter(|x| g.halves.contains(&x.0));
        let mut all: Vec<PathBuf> = open.flat_map(|x| x.1.iter().cloned()).collect();
        all.sort();
        all.dedup();
        all
    }
}

/// `movies`: also movies without their photo. Only where the batch has been all the time. `kept`: temporary files that
/// could not be deleted.
fn clean(h: &Half, seen: &mut BTreeSet<PathBuf>, movies: bool, kept: &mut Vec<PathBuf>) -> Swept {
    if h.beside() {
        if !h.folders.iter().all(|(f, _)| reach::is_dir(f)) {
            return Swept::Not;
        }
    } else if !dest::is_marked(&h.root) {
        // deleted by the user, or is its disk away?
        return match reach::gone(&h.root) && h.root.parent().is_some_and(reach::is_dir) {
            true => Swept::Clean,
            false => Swept::Not,
        };
    }
    let mut all = true;
    let mut unsure = Vec::new();
    for (folder, files) in &h.folders {
        // asked first, because whoever has a pen cannot be told to end
        let temporary = || -> std::io::Result<Vec<PathBuf>> {
            let list = match reach::list(folder) {
                Err(_) if reach::absent(folder) => return Ok(vec![]),
                l => l?,
            };
            let mut all: Vec<_> = list.into_iter().map(|e| e.name).collect();
            all.retain(|n| {
                let n = n.to_string_lossy();
                n.starts_with(".stillmoves-") && n.ends_with(".part")
            });
            Ok(all.iter().map(|n| folder.join(n)).collect())
        };
        let Ok(some) = temporary() else {
            all = false;
            continue;
        };
        let Ok(_pen) = crate::pen() else {
            return Swept::Not;
        };
        if !some.is_empty() && seen.insert(folder.clone()) {
            for f in some {
                // as the converter does it: only files, and none from the future
                let old = |m: std::fs::Metadata| {
                    m.is_file() && m.modified().is_ok_and(|t| t.elapsed().is_ok())
                };
                let failed = match reach::meta(&f) {
                    Ok(m) => old(m) && reach::remove(&f).is_err(),
                    Err(_) => true,
                };
                // it was there a moment ago
                if failed && !reach::absent(&f) {
                    kept.push(f);
                }
            }
            all &= temporary().is_ok_and(|l| l.is_empty());
        }
        if let ([movie, photo], true) = (&**files, h.fresh)
            && reach::gone(photo)
            && made_here(movie)
        {
            if movies {
                all &= reach::remove(movie).is_ok();
            } else {
                unsure.push(movie.clone());
            }
        }
    }
    // what nobody could look at is not clean
    all &= !reach::silent(h.place());
    match all {
        true if unsure.is_empty() => Swept::Clean,
        true => Swept::Unsure(unsure),
        false => Swept::Not,
    }
}

/// Has this file a name that this program gives to temporary files: `.stillmoves-<number>-<number>.part`?
pub(crate) fn is_ours(p: &Path) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let name = p.file_name().and_then(OsStr::to_str);
    let name = name.and_then(|n| n.strip_prefix(".stillmoves-")?.strip_suffix(".part"));
    name.and_then(|n| n.split_once('-'))
        .is_some_and(|(a, b)| number(a) && number(b))
}

/// The converter's own identifiers are UUIDs of version 8; phones make version 4. So a movie that somebody else
/// put under this name is never touched.
fn made_here(movie: &Path) -> bool {
    let look = |f: reach::Source| motion_core::inspect_video_source(&f);
    reach::meta(movie).is_ok_and(|m| m.is_file())
        && reach::Source::open(movie).and_then(look).is_ok_and(|v| {
            v.content_id
                .is_some_and(|id| id.as_bytes().get(14) == Some(&b'8'))
        })
}

/// Where this really is, also if it is still to be made.
fn real(p: &Path) -> PathBuf {
    if let Ok(p) = reach::real(p) {
        return p;
    }
    match (p.parent().map(reach::real), p.file_name()) {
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
