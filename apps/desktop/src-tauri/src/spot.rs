//! Where new files can go. Whoever wants to know asks a disk, and that may take minutes, or for ever. So a thread of its
//! own asks, one for each question, and everybody else reads the last answer.
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};
use stillmoves_batch::{dest, free_space, quietly, reading, shown, stale};

use crate::app::lock;

/// How long somebody who has clicked waits for an answer.
pub const PATIENCE: Duration = Duration::from_secs(5);
/// So many threads may wait for disks because of clicks. Then the next ones have to come back before there is another.
const MOST: usize = 4;
/// The same for places for new files. More, so that a good one can still be chosen after several that do not answer.
const PLACES: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct Ask {
    pub source: PathBuf,
    pub base: Option<PathBuf>,
    pub roots: Vec<PathBuf>,
    /// The new folder is made inside this one. `None`: next to the originals, or where the system keeps pictures.
    pub parent: Option<PathBuf>,
    pub pictures: Option<PathBuf>,
    pub suffix: &'static str,
    /// No new folder: each file next to its original.
    pub beside: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Place {
    /// For the page. Not to be opened: `to` is the same place.
    pub path: String,
    #[serde(skip)]
    pub to: PathBuf,
    pub parent: Option<String>,
    pub need: u64,
    pub free: Option<u64>,
    /// `none`: there is no good default. `denied`: cannot be written to. `away`: cannot be found now. `waiting`: its
    /// disk has not answered yet. `crowded`: not asked yet, because too many others have not answered.
    pub problem: Option<&'static str>,
    /// The folder that has the problem.
    pub at: Option<String>,
}

impl Ask {
    fn answer(&self, to: PathBuf, problem: Option<(&'static str, &Path)>) -> Place {
        Place {
            path: shown(&to),
            to,
            parent: self.parent.as_deref().map(shown),
            need: 0,
            free: None,
            problem: problem.map(|p| p.0),
            at: problem.map(|p| shown(p.1)),
        }
    }
    /// Nobody has answered yet.
    fn waiting(&self) -> Place {
        let at = self.parent.as_deref().unwrap_or(&self.source);
        self.answer(PathBuf::new(), Some(("waiting", at)))
    }
    /// Nobody can be sent any more: too many wait already, the first of them for this one.
    fn crowded(&self, first: &Ask) -> Place {
        let at = first.parent.as_deref().unwrap_or(&first.source);
        self.answer(PathBuf::new(), Some(("crowded", at)))
    }
    /// Asks the disks.
    pub fn find_out(&self) -> Place {
        let mut p = if self.beside {
            // Windows would have to be tried out, and nothing is tried out among originals: there, a folder that
            // refuses shows itself photo by photo
            let bad = self.roots.iter().find_map(|r| {
                let r = folder_of(r);
                Some((trouble(r, cfg!(not(windows)))?, r))
            });
            let mut p = self.answer(PathBuf::new(), bad);
            p.free = free_space(&self.source);
            return p;
        } else if let Some(parent) = &self.parent {
            let to = dest::inside(parent, &self.source, self.suffix);
            self.answer(to, trouble(parent, true).map(|t| (t, &**parent)))
        } else {
            let base = self.base.as_deref();
            match dest::propose(base, &self.roots, self.pictures.as_deref(), self.suffix) {
                Some(to) => self.answer(to, None),
                None => {
                    let mut p = self.answer(PathBuf::new(), None);
                    p.problem = Some("none");
                    p
                }
            }
        };
        p.free = free_space(&p.to);
        p
    }
}

/// Why no new files can go into this folder.
fn trouble(p: &Path, write: bool) -> Option<&'static str> {
    match std::fs::metadata(p) {
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => Some("denied"),
        Err(_) => Some("away"),
        Ok(m) if !m.is_dir() => Some("away"),
        Ok(_) => (write && !writable(p)).then_some("denied"),
    }
}

fn folder_of(p: &Path) -> &Path {
    // what is away is no file either, and then it is the one to tell of
    if p.is_file() {
        p.parent().unwrap_or(p)
    } else {
        p
    }
}

/// Asking is enough on the Mac. On Windows only trying tells, with an empty folder that is gone at once.
fn writable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        dest::writable(p)
    }
    #[cfg(not(unix))]
    {
        let t = p.join(format!(".stillmoves-test-{}", std::process::id()));
        let pen = stillmoves_batch::pen();
        pen.is_ok() && std::fs::create_dir(&t).is_ok() && std::fs::remove_dir(&t).is_ok()
    }
}

struct Known {
    seen: Vec<(Ask, Place, Instant)>,
    busy: Vec<(u64, Ask)>,
    turn: u64,
}

pub struct Spots {
    known: Mutex<Known>,
    news: Condvar,
    look: Box<dyn Fn(&Ask) -> Place + Send + Sync>,
}

impl Spots {
    pub fn new(look: impl Fn(&Ask) -> Place + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self {
            known: Mutex::new(Known {
                seen: vec![],
                busy: vec![],
                turn: 0,
            }),
            news: Condvar::new(),
            look: Box::new(look),
        })
    }

    /// Other originals.
    pub fn anew(&self) {
        lock(&self.known).seen.clear();
    }

    /// The last answer. `None`: this was never asked.
    pub fn known(&self, a: &Ask) -> Option<Place> {
        let g = lock(&self.known);
        g.seen.iter().find(|s| s.0 == *a).map(|s| s.1.clone())
    }
    pub fn view(&self, a: &Ask) -> Place {
        let open = |p: &Place| matches!(p.problem, Some("waiting" | "crowded"));
        // what it waits for may be another one by now
        let known = self.known(a).filter(|p| !open(p));
        known.unwrap_or_else(|| lock(&self.known).unanswered(a))
    }

    /// Asks in a thread, unless one is asking this already. `told` runs if there is something new.
    pub fn send(self: &Arc<Self>, a: &Ask, told: impl FnOnce() + Send + 'static) -> Option<u64> {
        let mut g = lock(&self.known);
        if let Some(b) = g.busy.iter().find(|b| b.1 == *a) {
            return Some(b.0);
        }
        if g.busy.len() >= PLACES {
            return None;
        }
        g.turn += 1;
        let turn = g.turn;
        g.busy.push((turn, a.clone()));
        drop(g);
        let (me, a) = (self.clone(), a.clone());
        std::thread::spawn(move || {
            let _reads = reading();
            // the page says so in its own way
            let _quiet = quietly();
            let p = (me.look)(&a);
            let new = {
                let mut g = lock(&me.known);
                g.busy.retain(|b| b.0 != turn);
                // the window was closed meanwhile
                !stale() && g.keep(a, p)
            };
            me.news.notify_all();
            if new {
                told();
            }
        });
        Some(turn)
    }

    /// As it is now. Waits for that, but not longer than this: then it is `waiting` for everybody, until there is an
    /// answer.
    pub fn ask(
        self: &Arc<Self>,
        a: &Ask,
        patience: Duration,
        told: impl FnOnce() + Send + 'static,
    ) -> Place {
        let end = Instant::now() + patience;
        let turn = self.send(a, told);
        let mut g = lock(&self.known);
        while turn.is_none() || g.busy.iter().any(|b| Some(b.0) == turn) {
            let left = end.saturating_duration_since(Instant::now());
            if turn.is_none() || left.is_zero() {
                let p = g.unanswered(a);
                g.keep(a.clone(), p.clone());
                return p;
            }
            let r = self.news.wait_timeout(g, left);
            g = r.unwrap_or_else(|e| e.into_inner()).0;
        }
        drop(g);
        self.view(a)
    }

    /// Something was wrong there for a while. Is it still? Not asked as long as somebody waits for the answer.
    pub fn again(
        self: &Arc<Self>,
        a: &Ask,
        every: Duration,
        told: impl Fn() + Clone + Send + 'static,
    ) {
        let mut crowded = false;
        let due = {
            let g = lock(&self.known);
            let s = g.seen.iter().find(|s| s.0 == *a);
            crowded |= s.is_some_and(|s| s.1.problem == Some("crowded"));
            s.is_none_or(|s| s.1.problem.is_some() && s.2.elapsed() >= every)
        };
        if due && self.send(a, told.clone()).is_some() && crowded {
            // its turn has come
            let new = {
                let mut g = lock(&self.known);
                g.busy.iter().any(|b| b.1 == *a) && g.keep(a.clone(), a.waiting())
            };
            if new {
                told();
            }
        }
    }
}

impl Known {
    /// There is no answer: because nobody has come back yet, or because nobody could be sent.
    fn unanswered(&self, a: &Ask) -> Place {
        match self.busy.first() {
            Some((_, first))
                if self.busy.len() >= PLACES && !self.busy.iter().any(|b| b.1 == *a) =>
            {
                a.crowded(first)
            }
            _ => a.waiting(),
        }
    }
    /// True if that is new.
    fn keep(&mut self, a: Ask, p: Place) -> bool {
        let old = self.seen.iter().position(|s| s.0 == a);
        let old = old.map(|i| self.seen.swap_remove(i).1);
        // the room on a disk changes all the time
        let same = |o: Place| Place { free: p.free, ..o } == p;
        let new = !old.is_some_and(same);
        if self.seen.len() >= 16 {
            self.seen.remove(0);
        }
        self.seen.push((a, p, Instant::now()));
        new
    }
}

/// Something that the user has clicked asks a disk. `None`: no answer yet, or too many are waiting already. Then it goes
/// on beside the window.
pub fn within<T: Send + 'static>(
    patience: Duration,
    f: impl FnOnce() -> T + Send + 'static,
) -> Option<T> {
    static OUT: AtomicUsize = AtomicUsize::new(0);
    struct Out;
    impl Drop for Out {
        fn drop(&mut self) {
            OUT.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let n = OUT.fetch_add(1, Ordering::SeqCst);
    let out = Out;
    if n >= MOST {
        return None;
    }
    let (tell, answer) = channel();
    std::thread::spawn(move || {
        let _out = out;
        let _reads = reading();
        let _quiet = quietly();
        let _ = tell.send(f());
    });
    answer.recv_timeout(patience).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, Sender};

    fn ask(parent: &str) -> Ask {
        Ask {
            source: "/in".into(),
            base: None,
            roots: vec!["/in".into()],
            parent: Some(parent.into()),
            pictures: None,
            suffix: "",
            beside: false,
        }
    }
    /// A disk that answers when the test says so.
    fn slow() -> (Arc<Spots>, Sender<Option<&'static str>>, Receiver<()>) {
        let (say, answers) = channel::<Option<&'static str>>();
        let (tell, asked) = channel();
        let (answers, tell) = (Mutex::new(answers), Mutex::new(tell));
        let s = Spots::new(move |a: &Ask| {
            tell.lock().unwrap().send(()).unwrap();
            let r = answers.lock().unwrap().recv().unwrap();
            let p = a.parent.clone().unwrap();
            a.answer(p.join("new"), r.map(|r| (r, &*p)))
        });
        (s, say, asked)
    }
    const SHORT: Duration = Duration::from_millis(30);
    const LONG: Duration = Duration::from_secs(20);

    #[test]
    fn nobody_waits_longer_than_said_and_only_one_thread_does() {
        let (s, say, asked) = slow();
        let a = ask("/net");
        assert_eq!(s.view(&a).problem, Some("waiting"));
        let (tell, told) = channel();
        let t = tell.clone();
        let p = s.ask(&a, SHORT, move || t.send(1).unwrap());
        assert_eq!(
            (p.problem, p.at.as_deref()),
            (Some("waiting"), Some("/net"))
        );
        for _ in 0..5 {
            assert_eq!(s.ask(&a, SHORT, || ()).problem, Some("waiting"));
            s.again(&a, Duration::ZERO, || ());
        }
        assert!(asked.recv().is_ok() && asked.try_recv().is_err());

        // it answers: that is told without a click
        say.send(None).unwrap();
        assert_eq!(told.recv_timeout(LONG), Ok(1));
        assert_eq!(s.view(&a).problem, None);
        // nothing is wrong, so it is not asked again and again
        s.again(&a, Duration::ZERO, || ());
        assert!(asked.recv_timeout(SHORT).is_err());

        // gone, and back
        say.send(Some("away")).unwrap();
        assert_eq!(s.ask(&a, LONG, || ()).problem, Some("away"));
        say.send(None).unwrap();
        s.again(&a, Duration::ZERO, move || tell.send(2).unwrap());
        assert_eq!(told.recv_timeout(LONG), Ok(2));
        assert_eq!(s.view(&a).problem, None);
    }

    #[test]
    fn dead_disks_do_not_pile_up_threads() {
        let (s, say, asked) = slow();
        for i in 0..20 {
            s.ask(&ask(&format!("/net{i}")), Duration::ZERO, || ());
        }
        for _ in 0..PLACES {
            asked.recv_timeout(LONG).unwrap();
        }
        assert!(asked.recv_timeout(SHORT).is_err());
        for _ in 0..PLACES {
            say.send(None).unwrap();
        }
    }

    /// A few places that do not answer say nothing about the next one. Once there are too many, the page does not say
    /// that it waits for a place that nobody has looked at, and looks at it as soon as somebody has come back.
    #[test]
    fn a_good_place_is_not_taken_for_a_silent_one() {
        let (go, gate) = channel::<()>();
        let gate = Mutex::new(gate);
        let s = Spots::new(move |a: &Ask| {
            let p = a.parent.clone().unwrap();
            if p.starts_with("/net") {
                let _ = gate.lock().unwrap().recv_timeout(LONG);
            }
            a.answer(p.join("new"), None)
        });
        let silent = |i: usize| ask(&format!("/net/{i}"));
        for i in 0..PLACES - 1 {
            let p = s.ask(&silent(i), Duration::ZERO, || ());
            assert_eq!(p.problem, Some("waiting"));
            let good = ask(&format!("/good/{i}"));
            assert_eq!(s.ask(&good, LONG, || ()).problem, None, "after {i}");
        }
        s.ask(&silent(PLACES), Duration::ZERO, || ());
        let good = ask("/good");
        for p in [s.ask(&good, SHORT, || ()), s.view(&good)] {
            let at = (p.problem, p.at.as_deref());
            assert_eq!(at, (Some("crowded"), Some("/net/0")));
        }
        // the ones that were asked are still waited for
        assert_eq!(s.view(&silent(0)).problem, Some("waiting"));
        let (tell, told) = channel();
        let look = |tell: Sender<()>| {
            s.again(&good, Duration::ZERO, move || {
                let _ = tell.send(());
            })
        };
        look(tell.clone());
        assert!(told.recv_timeout(SHORT).is_err());
        go.send(()).unwrap();
        let began = Instant::now();
        while s.view(&good).problem.is_some() {
            assert!(began.elapsed() < LONG);
            look(tell.clone());
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(told.recv_timeout(LONG).is_ok(), "the page is not told");
        drop(go);
    }

    #[test]
    fn what_is_wrong_is_named() {
        let top = std::env::temp_dir().join(format!("stillmoves-spot-{}", std::process::id()));
        std::fs::create_dir_all(top.join("in")).unwrap();
        let mut a = ask("");
        a.source = top.join("in");
        a.roots = vec![top.join("in")];
        a.parent = Some(top.join("away"));
        let p = a.find_out();
        assert_eq!(
            (p.problem, p.at),
            (Some("away"), Some(shown(&top.join("away"))))
        );
        a.parent = Some(top.clone());
        let p = a.find_out();
        assert_eq!((p.problem, p.to), (None, top.join("in")));
        a.beside = true;
        assert_eq!(a.find_out().problem, None);
        a.roots.push(top.join("gone"));
        let p = a.find_out();
        assert_eq!(
            (p.problem, p.at),
            (Some("away"), Some(shown(&top.join("gone"))))
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |m| std::fs::set_permissions(top.join("in"), PermissionsExt::from_mode(m));
            a.roots.pop();
            mode(0o500).unwrap();
            assert_eq!(a.find_out().problem, Some("denied"));
            mode(0o700).unwrap();
        }
        std::fs::remove_dir_all(top).unwrap();
    }
}
