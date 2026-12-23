//! Where the program is: from an empty window over looking and converting to the result.
use crate::settings::Settings;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use stillmoves_batch::{
    Control, Counts, Filter, Found, HintRow, Job, Live, LossRow, Page, Progress, Row, ScanEnd,
    Stop, Tally, dest, free_space, scan,
};
use tauri::{AppHandle, Emitter, Manager};

pub enum Stage {
    Empty,
    /// The unfinished batch before it, in case the user changes their mind.
    Scanning(Option<Arc<Job>>),
    Review(Arc<Found>),
    Working(Arc<Job>),
    Stopped(Arc<Job>, Stop),
    /// Left over from last time.
    Resume(Arc<Job>),
    Finished(Arc<Job>),
}

impl Stage {
    fn name(&self) -> &'static str {
        match self {
            Stage::Empty => "empty",
            Stage::Scanning(_) => "scanning",
            Stage::Review(_) => "review",
            Stage::Working(_) => "working",
            Stage::Stopped(..) => "stopped",
            Stage::Resume(_) => "resume",
            Stage::Finished(_) => "finished",
        }
    }
    fn job(&self) -> Option<&Arc<Job>> {
        match self {
            Stage::Working(j) | Stage::Stopped(j, _) | Stage::Resume(j) | Stage::Finished(j) => {
                Some(j)
            }
            _ => None,
        }
    }
}

/// The three lists the page can show.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum List {
    Problems,
    Losses,
    Hints,
}

#[derive(Clone, Default, Serialize)]
pub struct Import {
    pub running: bool,
    pub done: u64,
    pub total: u64,
    /// Photos did not take these.
    pub refused: u64,
    /// Not handed over, because the files are not what was written.
    pub spoiled: u64,
    /// `denied`, `notes` (nothing can be written down), or what Photos said.
    pub error: Option<String>,
}

#[derive(Clone, Serialize)]
pub struct Place {
    pub path: String,
    pub parent: Option<String>,
    pub need: u64,
    pub free: Option<u64>,
    /// `none`: there is no good default. `denied`: cannot be written to.
    pub problem: Option<&'static str>,
}

#[derive(Clone, Serialize)]
pub struct Snapshot {
    stage: &'static str,
    scan: Progress,
    counts: Counts,
    tally: Tally,
    first: Vec<(String, u64, stillmoves_batch::Way)>,
    scan_ms: u64,
    ran_ms: u64,
    live: Live,
    stop: Option<Stop>,
    dest: Option<Place>,
    dests: Vec<String>,
    source: String,
    import: Import,
    closing: bool,
    settings: Settings,
    zh: bool,
    os: &'static str,
    version: &'static str,
}

pub struct App {
    pub handle: AppHandle,
    pub dir: PathBuf,
    pub settings: Mutex<Settings>,
    pub stage: Mutex<Stage>,
    live: Mutex<Live>,
    progress: Mutex<Progress>,
    /// Folder the user picked for this batch; the new folder is made inside.
    parent: Mutex<Option<PathBuf>>,
    /// The user has said where, or need not.
    placed: AtomicBool,
    import: Mutex<Import>,
    control: Control,
    /// Counts scans and runs, so that a late thread does not touch what came after it.
    turn: AtomicU64,
    pub closing: AtomicBool,
    pub focused: AtomicBool,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Shared = Arc<App>;

fn show(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

impl App {
    pub fn new(handle: AppHandle, dir: PathBuf, settings: Settings) -> Shared {
        let stage = match Job::open(&dir) {
            Ok(Some(j)) if !j.closed() => Stage::Resume(Arc::new(j)),
            Ok(Some(j)) => {
                j.forget();
                Stage::Empty
            }
            _ => Stage::Empty,
        };
        Arc::new(Self {
            handle,
            dir,
            settings: Mutex::new(settings),
            stage: Mutex::new(stage),
            live: Mutex::default(),
            progress: Mutex::default(),
            parent: Mutex::default(),
            placed: AtomicBool::new(false),
            import: Mutex::default(),
            control: Control::default(),
            turn: AtomicU64::new(0),
            closing: AtomicBool::new(false),
            focused: AtomicBool::new(true),
        })
    }

    pub fn zh(&self) -> bool {
        lock(&self.settings).chinese()
    }
    pub fn say(&self, zh: &str, en: &str) -> String {
        if self.zh() { zh } else { en }.to_string()
    }
    fn suffix(&self) -> &'static str {
        let [zh, en] = dest::ENDINGS;
        if self.zh() { zh } else { en }
    }

    pub fn snapshot(&self) -> Snapshot {
        let settings = lock(&self.settings).clone();
        let (stage, job, found, stop) = {
            let g = lock(&self.stage);
            let found = match &*g {
                Stage::Review(f) => Some(f.clone()),
                _ => None,
            };
            let stop = match &*g {
                Stage::Stopped(_, s) => Some(*s),
                _ => None,
            };
            (g.name(), g.job().cloned(), found, stop)
        };
        let mut s = Snapshot {
            stage,
            scan: lock(&self.progress).clone(),
            counts: Counts::default(),
            tally: Tally::default(),
            first: Vec::new(),
            scan_ms: 0,
            ran_ms: 0,
            live: lock(&self.live).clone(),
            stop,
            dest: None,
            dests: Vec::new(),
            source: String::new(),
            import: lock(&self.import).clone(),
            closing: self.closing.load(Ordering::SeqCst),
            zh: settings.chinese(),
            settings,
            os: if cfg!(target_os = "macos") {
                "mac"
            } else {
                "win"
            },
            version: env!("CARGO_PKG_VERSION"),
        };
        if let Some(j) = &job {
            s.counts = j.counts();
            s.tally = j.tally();
            let (ran, scan) = j.times();
            (s.ran_ms, s.scan_ms) = (ran.as_millis() as u64, scan.as_millis() as u64);
            s.dests = j.dests().iter().map(|p| show(p)).collect();
            s.source = show(&j.source());
        } else if let Some(f) = &found {
            s.counts = f.counts.clone();
            s.tally = f.tally();
            s.scan_ms = f.took.as_millis() as u64;
            s.source = show(&f.source());
            if s.tally.total <= 8 {
                s.first = f.first(8);
            }
            let asked = self.placed.load(Ordering::SeqCst) || !s.settings.ask_dest;
            let parent = lock(&self.parent).clone();
            s.dest = asked.then(|| self.place(parent.as_deref()));
        }
        s
    }

    pub fn told(&self) {
        let s = self.snapshot();
        crate::menu::update(self, s.stage, &s.tally);
        #[cfg(any(target_os = "macos", windows))]
        self.dock(&s);
        let _ = self.handle.emit("state", s);
    }

    /// Progress in the Dock or the task bar.
    fn dock(&self, s: &Snapshot) {
        use tauri::window::{ProgressBarState, ProgressBarStatus};
        let Some(w) = self.handle.get_webview_window("main") else {
            return;
        };
        let (status, value) = match s.stage {
            "working" => {
                let all = s.live.total.max(1);
                let done = (s.live.done + s.live.failed) * 100 / all;
                (ProgressBarStatus::Normal, Some(done))
            }
            _ => (ProgressBarStatus::None, None),
        };
        let _ = w.set_progress_bar(ProgressBarState {
            status: Some(status),
            progress: value,
        });
    }

    fn set(&self, s: Stage) {
        *lock(&self.stage) = s;
        self.told();
    }

    // ---- looking ----

    pub fn begin(self: &Arc<Self>, roots: Vec<PathBuf>) {
        if roots.is_empty() {
            return;
        }
        {
            let mut g = lock(&self.stage);
            let before = match &*g {
                Stage::Working(_) | Stage::Scanning(_) => return,
                Stage::Stopped(j, _) | Stage::Resume(j) => Some(j.clone()),
                _ => None,
            };
            if lock(&self.import).running {
                return;
            }
            *g = Stage::Scanning(before);
        }
        let turn = self.turn.fetch_add(1, Ordering::SeqCst) + 1;
        self.control.clear();
        *lock(&self.progress) = Progress::default();
        *lock(&self.import) = Import::default();
        *lock(&self.parent) = None;
        self.placed.store(false, Ordering::SeqCst);
        self.told();
        let me = self.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let end = scan(&roots, &me.control, &mut |p| {
                *lock(&me.progress) = p.clone();
                if last.elapsed() > Duration::from_millis(150) {
                    last = Instant::now();
                    me.told();
                }
            });
            if me.turn.load(Ordering::SeqCst) != turn {
                return;
            }
            let before = match &mut *lock(&me.stage) {
                Stage::Scanning(b) => b.take(),
                _ => None,
            };
            match (end, before) {
                (ScanEnd::Done(f), before) => {
                    if let Some(j) = before {
                        j.tidy();
                    }
                    me.set(Stage::Review(Arc::from(f)));
                }
                (ScanEnd::Stopped, Some(j)) => me.set(Stage::Stopped(j, Stop::Paused)),
                (ScanEnd::Stopped, None) => me.set(Stage::Empty),
            }
            me.leave_if_closing();
        });
    }

    pub fn cancel_scan(&self) {
        if matches!(&*lock(&self.stage), Stage::Scanning(_)) {
            self.control.stop();
        }
    }

    pub fn rescan(self: &Arc<Self>) {
        let roots = match &*lock(&self.stage) {
            Stage::Review(f) => f.roots.clone(),
            _ => return,
        };
        self.begin(roots);
    }

    /// Back to the empty window. Files that were made stay.
    pub fn reset(&self) {
        let old = {
            let mut g = lock(&self.stage);
            if matches!(&*g, Stage::Working(_) | Stage::Scanning(_)) || lock(&self.import).running {
                return;
            }
            std::mem::replace(&mut *g, Stage::Empty)
        };
        if let Some(j) = old.job() {
            j.tidy();
            let _ = j.hold(true);
        }
        *lock(&self.import) = Import::default();
        self.told();
    }

    // ---- where to ----

    /// What the new folder would be if made inside `parent`, or in the default place.
    pub fn place(&self, parent: Option<&Path>) -> Place {
        let (source, base, roots, need) = match &*lock(&self.stage) {
            Stage::Review(f) => (
                f.source(),
                f.base.clone(),
                f.roots.clone(),
                f.tally().bytes_left,
            ),
            s => match s.job() {
                Some(j) => (
                    j.source(),
                    Some(j.source()),
                    j.roots(),
                    j.tally().bytes_left,
                ),
                None => (PathBuf::new(), None, vec![], 0),
            },
        };
        let pictures = self.handle.path().picture_dir().ok();
        let (path, problem) = match parent {
            Some(p) => {
                let ok = p.is_dir() && writable(p);
                (
                    dest::inside(p, &source, self.suffix()),
                    (!ok).then_some("denied"),
                )
            }
            None => {
                let base = base.as_deref();
                match dest::propose(base, &roots, pictures.as_deref(), self.suffix()) {
                    Some(p) => (p, None),
                    None => (PathBuf::new(), Some("none")),
                }
            }
        };
        Place {
            free: free_space(&path),
            path: show(&path),
            parent: parent.map(show),
            need,
            problem,
        }
    }

    pub fn set_dest(&self, parent: Option<PathBuf>) -> bool {
        let p = self.place(parent.as_deref());
        if p.problem.is_some() {
            return false;
        }
        let job = lock(&self.stage).job().cloned();
        if job.is_some_and(|j| j.set_dest(Path::new(&p.path)).is_err()) {
            return false;
        }
        *lock(&self.parent) = parent;
        self.placed.store(true, Ordering::SeqCst);
        self.told();
        true
    }

    // ---- converting ----

    pub fn start(self: &Arc<Self>) -> Result<(), String> {
        let place = {
            let parent = lock(&self.parent).clone();
            self.place(parent.as_deref())
        };
        let mut g = lock(&self.stage);
        let job = match &*g {
            Stage::Review(f) => {
                if place.problem.is_some() || f.tally().total == 0 {
                    return Err("place".into());
                }
                let source = f.source();
                let new = Job::create(&self.dir, (**f).clone(), &source, Path::new(&place.path));
                Arc::new(new.map_err(|e| e.to_string())?)
            }
            Stage::Stopped(j, _) | Stage::Resume(j) => {
                if j.tally().pending == 0 {
                    j.take().map_err(|e| e.to_string())?;
                }
                j.clone()
            }
            _ => return Ok(()),
        };
        *g = Stage::Working(job.clone());
        drop(g);
        self.work(job);
        Ok(())
    }

    fn work(self: &Arc<Self>, job: Arc<Job>) {
        self.control.clear();
        let t = job.tally();
        *lock(&self.live) = Live {
            done: t.done,
            failed: t.failed,
            total: t.total,
            bytes_left: t.bytes_left,
            ..Live::default()
        };
        self.told();
        let me = self.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let stop = job.run(&me.control, &mut |l| {
                *lock(&me.live) = l.clone();
                if last.elapsed() > Duration::from_millis(250) {
                    last = Instant::now();
                    me.told();
                }
            });
            let end = match stop {
                Stop::Finished => Stage::Finished(job.clone()),
                s => Stage::Stopped(job.clone(), s),
            };
            me.set(end);
            if me.leave_if_closing() {
                return;
            }
            if stop != Stop::Paused {
                me.call_user(stop, &job);
            }
            let auto = lock(&me.settings).import;
            if stop == Stop::Finished && auto && cfg!(target_os = "macos") {
                me.import();
            }
        });
    }

    pub fn pause(&self) {
        if matches!(&*lock(&self.stage), Stage::Working(_)) {
            self.control.stop();
        }
    }

    /// Show the result as it is now.
    pub fn stop_here(&self) {
        let mut g = lock(&self.stage);
        let job = match &*g {
            Stage::Stopped(j, _) | Stage::Resume(j) => j.clone(),
            _ => return,
        };
        job.tidy();
        let _ = job.hold(true);
        *g = Stage::Finished(job);
        drop(g);
        self.told();
    }

    /// Go on with what was left when the user stopped, or tried others only.
    pub fn rest(self: &Arc<Self>) {
        let mut g = lock(&self.stage);
        let job = match &*g {
            Stage::Finished(j) if j.tally().left > 0 && !lock(&self.import).running => j.clone(),
            _ => return,
        };
        if job.take().is_err() {
            return;
        }
        *g = Stage::Working(job.clone());
        drop(g);
        self.work(job);
    }

    /// `None`: not now. Otherwise how many are solved; the work on them has begun.
    pub fn retry(self: &Arc<Self>, f: &Filter) -> Option<u64> {
        let (job, back) = {
            let mut g = lock(&self.stage);
            let (j, back) = match &*g {
                Stage::Finished(j) => (j.clone(), Stage::Finished(j.clone())),
                Stage::Stopped(j, s) => (j.clone(), Stage::Stopped(j.clone(), *s)),
                _ => return None,
            };
            if lock(&self.import).running {
                return None;
            }
            // nothing else may happen to the batch meanwhile
            *g = Stage::Working(j.clone());
            (j, back)
        };
        self.control.clear();
        let t = job.tally();
        *lock(&self.live) = Live {
            done: t.done,
            failed: t.failed,
            total: t.total,
            ..Live::default()
        };
        self.told();
        let n = job.retry(f, &self.control).unwrap_or(0);
        if n == 0 {
            self.set(back);
            self.leave_if_closing();
            return Some(0);
        }
        self.work(job);
        Some(n)
    }

    fn call_user(&self, stop: Stop, job: &Job) {
        if self.focused.load(Ordering::SeqCst) || !lock(&self.settings).notify {
            return;
        }
        let t = job.tally();
        let (title, body) = match (stop, t.failed) {
            (Stop::Finished, 0) => (
                self.say("都转好了", "All done"),
                self.say(
                    &format!("{} 张都转好了，原片没动。", t.done),
                    &format!("{} converted. The originals are untouched.", t.done),
                ),
            ),
            (Stop::Finished, n) => (
                self.say("转完了", "Finished"),
                self.say(
                    &format!("转好 {} 张，{n} 张没转成。原片都还在。", t.done),
                    &format!(
                        "{} converted, {n} not. The originals are all there.",
                        t.done
                    ),
                ),
            ),
            _ => (
                self.say("先停下了", "Stopped for now"),
                self.say(
                    "转好的都在，原片没动。打开照样看看怎么接着转。",
                    "Everything converted so far is safe. Open Still Moves to go on.",
                ),
            ),
        };
        #[cfg(target_os = "macos")]
        crate::mac::notify(&title, &body);
        #[cfg(not(target_os = "macos"))]
        {
            use tauri_plugin_notification::NotificationExt;
            let n = self.handle.notification().builder();
            let _ = n.title(title).body(body).show();
        }
    }

    // ---- lists ----

    pub fn problems(&self, f: &Filter, from: usize) -> Option<Page<Row>> {
        let g = lock(&self.stage);
        match &*g {
            Stage::Review(x) => Some(x.problems(f, from, PAGE)),
            s => Some(s.job()?.problems(f, from, PAGE)),
        }
    }
    pub fn losses(&self, f: &Filter, from: usize) -> Option<Page<LossRow>> {
        let g = lock(&self.stage);
        match &*g {
            Stage::Review(x) => Some(x.losses(f, from, PAGE)),
            s => Some(s.job()?.losses(f, from, PAGE)),
        }
    }
    pub fn hints(&self, f: &Filter, from: usize) -> Option<Page<HintRow>> {
        let g = lock(&self.stage);
        match &*g {
            Stage::Review(x) => Some(x.hints(f, from, PAGE)),
            s => Some(s.job()?.hints(f, from, PAGE)),
        }
    }
    pub fn path_of(&self, i: u32) -> Option<PathBuf> {
        let g = lock(&self.stage);
        match &*g {
            Stage::Review(x) => x.path_of(i),
            s => s.job()?.path_of(i),
        }
    }
    /// The paths of everything that matches, one per line.
    pub fn paths(&self, list: List, f: &Filter) -> (u64, String) {
        fn ids<T>(p: Page<T>, i: impl Fn(&T) -> u32) -> Vec<u32> {
            p.rows.iter().map(i).collect()
        }
        let g = lock(&self.stage);
        let all = usize::MAX;
        let ids = match (&*g, g.job(), list) {
            (Stage::Review(x), _, List::Problems) => ids(x.problems(f, 0, all), |r| r.i),
            (Stage::Review(x), _, List::Losses) => ids(x.losses(f, 0, all), |r| r.i),
            (Stage::Review(x), _, List::Hints) => ids(x.hints(f, 0, all), |r| r.i),
            (_, Some(j), List::Problems) => ids(j.problems(f, 0, all), |r| r.i),
            (_, Some(j), List::Losses) => ids(j.losses(f, 0, all), |r| r.i),
            (_, Some(j), List::Hints) => ids(j.hints(f, 0, all), |r| r.i),
            _ => vec![],
        };
        let path = |i: &u32| match &*g {
            Stage::Review(x) => x.path_of(*i),
            s => s.job()?.path_of(*i),
        };
        let list: Vec<String> = ids.iter().filter_map(path).map(|p| show(&p)).collect();
        (list.len() as u64, list.join("\n"))
    }
    pub fn new_folder(&self) -> Option<PathBuf> {
        let g = lock(&self.stage);
        let j = g.job()?;
        let there = |p: &PathBuf| p.is_dir();
        j.dests().into_iter().rev().find(there)
    }

    // ---- Photos ----

    #[cfg(not(target_os = "macos"))]
    pub fn import(self: &Arc<Self>) {}

    /// Photo and movie of every new Live Photo, added as one. Remembers what is in, so doing it twice adds nothing.
    #[cfg(target_os = "macos")]
    pub fn import(self: &Arc<Self>) {
        let job = match &*lock(&self.stage) {
            Stage::Finished(j) => j.clone(),
            _ => return,
        };
        let list = job.to_import();
        let mut state = lock(&self.import);
        if state.running || list.is_empty() {
            return;
        }
        *state = Import {
            running: true,
            total: list.len() as u64,
            ..Import::default()
        };
        drop(state);
        self.control.clear();
        self.told();
        let me = self.clone();
        std::thread::spawn(move || {
            let mut error = None;
            if !stillmoves_photos::allowed() {
                error = Some("denied".to_string());
            } else {
                // One at a time, each written down before and after: a crash leaves at most one in doubt, and
                // one that Photos refuses does not hold up the others.
                let mut in_a_row = 0;
                let mut last = Instant::now();
                for x in &list {
                    if me.control.stopped() {
                        break;
                    }
                    if !x.intact() {
                        let mut g = lock(&me.import);
                        g.done += 1;
                        g.spoiled += 1;
                        continue;
                    }
                    if job.importing(x).is_err() {
                        error = Some("notes".to_string());
                        break;
                    }
                    let r = stillmoves_photos::add(&[(&x.photo, &x.movie)]);
                    let noted = job.import_ended(x, r.is_ok());
                    {
                        let mut g = lock(&me.import);
                        g.done += 1;
                        g.refused += u64::from(r.is_err());
                    }
                    in_a_row = if r.is_ok() { 0 } else { in_a_row + 1 };
                    if let Err(e) = r {
                        error = Some(e);
                    }
                    if noted.is_err() {
                        error = Some("notes".to_string());
                    }
                    // Photos is not taking anything at all
                    if in_a_row >= 5 || noted.is_err() {
                        break;
                    }
                    if last.elapsed() > Duration::from_millis(200) {
                        last = Instant::now();
                        me.told();
                    }
                }
            }
            {
                let mut g = lock(&me.import);
                g.running = false;
                g.error = error;
            }
            me.told();
            me.leave_if_closing();
        });
    }

    // ---- the end ----

    /// Stop first if something is going on. True if the program may end right away.
    pub fn leave(&self) -> bool {
        let busy = matches!(&*lock(&self.stage), Stage::Working(_) | Stage::Scanning(_))
            || lock(&self.import).running;
        if busy {
            self.closing.store(true, Ordering::SeqCst);
            self.control.stop();
            self.told();
        }
        !busy
    }
    fn leave_if_closing(&self) -> bool {
        let c = self.closing.load(Ordering::SeqCst);
        if c {
            self.handle.exit(0);
        }
        c
    }
}

const PAGE: usize = 200;

/// Asking is enough on the Mac. On Windows only trying tells, with an empty folder that is gone at once.
fn writable(p: &Path) -> bool {
    #[cfg(unix)]
    {
        std::fs::metadata(p).is_ok() && dest::writable(p)
    }
    #[cfg(not(unix))]
    {
        let t = p.join(format!(".stillmoves-test-{}", std::process::id()));
        std::fs::create_dir(&t).is_ok() && std::fs::remove_dir(&t).is_ok()
    }
}

#[derive(Deserialize)]
pub struct Change {
    pub ask_dest: Option<bool>,
    pub notify: Option<bool>,
    pub import: Option<bool>,
    pub theme: Option<String>,
    pub lang: Option<String>,
}
