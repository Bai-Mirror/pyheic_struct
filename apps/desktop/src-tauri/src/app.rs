//! Where the program is: from an empty window over looking and converting to the result.
use crate::gate::{self, Asked};
use crate::settings::Settings;
use crate::spot::{Ask, PATIENCE, Place, Spots, within};
use crate::system::{SystemPhotos, SystemTrash, photos};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use stillmoves_batch::{
    Control, Counts, Filter, Found, Handed, HintRow, Job, Live, Look, LossRow, Page, Phase, Photos,
    Plan, Progress, Row, SUFFIXES, ScanEnd, SkipRow, StayRow, Stop, Tally, Trash, Where, Which,
    dest, scan, shown,
};
#[cfg(target_os = "macos")]
use stillmoves_batch::{at_it, pick_up, put_down};
use stillmoves_batch::{quietly, reading, stale, still_waits, waits};
use stillmoves_trash::Space;
use tauri::{AppHandle, Emitter, Manager};

#[derive(Clone)]
pub enum Stage {
    Empty,
    /// There is a batch of last time, and it is not open yet: the disk with its new files may take long to answer.
    Opening,
    /// The unfinished batch before it and why it stopped, in case the user changes their mind.
    Scanning(Option<(Arc<Job>, Stop)>),
    Review(Arc<Found>),
    Working(Arc<Job>),
    Stopped(Arc<Job>, Stop),
    /// Left over from last time.
    Resume(Arc<Job>),
    Finished(Arc<Job>),
    /// The user is done with what was shown. The originals are looked at once more, which may take long; only that,
    /// so it may be given up at any time, and then everything is as it was.
    Leaving(Box<Stage>),
}

impl Stage {
    pub fn name(&self) -> &'static str {
        match self {
            Stage::Empty => "empty",
            Stage::Opening => "opening",
            Stage::Scanning(_) => "scanning",
            Stage::Review(_) => "review",
            Stage::Working(_) => "working",
            Stage::Stopped(..) => "stopped",
            Stage::Resume(_) => "resume",
            Stage::Finished(_) => "finished",
            Stage::Leaving(_) => "leaving",
        }
    }
    pub fn job(&self) -> Option<&Arc<Job>> {
        match self {
            Stage::Working(j) | Stage::Stopped(j, _) | Stage::Resume(j) | Stage::Finished(j) => {
                Some(j)
            }
            Stage::Leaving(s) => s.job(),
            _ => None,
        }
    }
}

/// The lists the page can show.
#[derive(Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum List {
    Problems,
    Losses,
    Hints,
    Skips,
    Stays,
}

/// What is held over the window.
#[derive(Clone, Copy, Serialize)]
struct Dragged {
    all: usize,
    folders: Option<usize>,
}

/// One of these folders has not answered for so many seconds.
#[derive(Clone, Serialize)]
struct Waiting {
    folders: Vec<String>,
    secs: u64,
}
/// Only while the page is about something that is held up by it.
fn waiting(stage: &str, importing: bool) -> Option<Waiting> {
    if !importing && !matches!(stage, "working" | "scanning" | "opening" | "leaving") {
        return None;
    }
    // the window was closed and opened again meanwhile: the batch can only be opened once that disk has answered
    let w = match stage {
        "opening" => still_waits(),
        _ => waits(),
    }?;
    Some(Waiting {
        folders: w.folders.iter().map(|p| shown(p)).collect(),
        secs: w.secs,
    })
}

/// Is there a trash where the originals are?
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Bins {
    #[default]
    None,
    /// Not for every folder that was chosen.
    Some,
    All,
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
    /// The user stopped here, so originals stay, also of what is tried again.
    ended: bool,
    dest: Option<Place>,
    dests: Vec<String>,
    /// Folders that new files do not go to any more, and that could not be cleaned.
    halves: Vec<String>,
    /// Movies there without their photo, which may be the user's.
    unsure: Vec<String>,
    /// Folders with temporary files of finished photos that could not be deleted.
    parts: Vec<String>,
    source: String,
    /// The folder that cannot be looked into, if that is why it stopped.
    shut: Option<String>,
    /// What was chosen, for this batch or for the one that is running.
    plan: Plan,
    /// Where new files really go: the library is not for what goes to Samsung, and not on Windows.
    place: Where,
    /// The choices are those of last time, and not the usual ones.
    last: bool,
    bins: Bins,
    /// `yes`, `no`, `unknown`, or `asking` while the system's question is on the screen.
    photos: &'static str,
    /// Goes up whenever the batch or a choice changes; `start` has to name the one that the user looked at.
    round: u64,
    import: Handed,
    /// A disk that should have answered by now holds up what the page is about.
    waiting: Option<Waiting>,
    closing: bool,
    settings: Settings,
    zh: bool,
    os: &'static str,
    version: &'static str,
}

impl Snapshot {
    pub fn blank(stage: &'static str, stop: Option<Stop>, plan: Plan, settings: Settings) -> Self {
        Self {
            stage,
            scan: Progress::default(),
            counts: Counts::default(),
            tally: Tally::default(),
            first: Vec::new(),
            scan_ms: 0,
            ran_ms: 0,
            live: Live::default(),
            stop,
            ended: false,
            dest: None,
            dests: Vec::new(),
            halves: Vec::new(),
            unsure: Vec::new(),
            parts: Vec::new(),
            source: String::new(),
            shut: None,
            plan,
            place: Where::Folder,
            last: false,
            bins: Bins::None,
            photos: "no",
            round: 0,
            import: Handed::default(),
            waiting: None,
            closing: false,
            zh: settings.chinese(),
            settings,
            os: if cfg!(target_os = "macos") {
                "mac"
            } else {
                "win"
            },
            version: env!("CARGO_PKG_VERSION"),
        }
    }
    /// What the batch's own books say.
    pub fn fill(&mut self, j: &Job) {
        self.counts = j.counts();
        self.tally = j.tally();
        self.ended = j.ended();
        let (ran, scan) = j.times();
        (self.ran_ms, self.scan_ms) = (ran.as_millis() as u64, scan.as_millis() as u64);
        self.plan = j.plan();
        self.place = self.plan.place;
        self.dests = j.dests().iter().map(|p| shown(p)).collect();
        self.halves = j.half_files().iter().map(|p| shown(p)).collect();
        self.unsure = j.unsure_files().iter().map(|p| shown(p)).collect();
        self.parts = j.part_files().iter().map(|p| shown(p)).collect();
        self.source = shown(&j.source());
        self.shut = j.shut().map(|p| shown(&p));
    }
    /// What was found, before anything is done with it.
    pub fn found(&mut self, f: &Found) {
        self.counts = f.counts.clone();
        self.tally = f.tally();
        self.scan_ms = f.took.as_millis() as u64;
        self.source = shown(&f.source());
        if self.tally.total <= 8 {
            self.first = f.first(8);
        }
        self.place = effective(&self.plan, &self.tally);
    }
}

/// What the window begins with. That may ask no disk but the one with the program's own notes, so that the window
/// always appears; [`last_time`] does the rest.
fn begins(dir: &Path) -> Stage {
    match Job::noted(dir) {
        true => Stage::Opening,
        false => Stage::Empty,
    }
}

/// The batch of last time, as its notes say it is. Looks at no original.
fn opened(dir: &Path) -> Stage {
    let Ok(Some(j)) = Job::open(dir) else {
        return Stage::Empty;
    };
    if j.closed() {
        j.forget();
        return Stage::Empty;
    }
    Stage::Resume(Arc::new(j))
}

/// Opens the batch of last time and shows it. Then, if the program was killed while an original was being moved, it
/// is found out how that ended, and whether what was missing is back. Any of this may take long, so it runs beside
/// the window, and the user may go on meanwhile: what is seen then counts only as in [`look_again`].
pub fn last_time(dir: &Path, stage: &Mutex<Stage>, changed: &dyn Fn(), told: &dyn Fn()) {
    let s = opened(dir);
    {
        let mut g = lock(stage);
        if !matches!(&*g, Stage::Opening) || stale() {
            return;
        }
        *g = s;
        changed();
    }
    told();
    for find in [Job::look_at_moves, Job::look_again] {
        if look(stage, changed, find) {
            told();
        }
    }
}

/// The window of last time once all of that is done.
#[cfg(test)]
pub fn reopened(dir: &Path) -> Stage {
    let stage = Mutex::new(begins(dir));
    last_time(dir, &stage, &|| {}, &|| {});
    std::mem::replace(&mut *lock(&stage), Stage::Empty)
}

/// Runs beside the window, unless something like it still does.
fn beside(busy: &Arc<AtomicBool>, work: impl FnOnce() + Send + 'static) {
    if !busy.swap(true, Ordering::SeqCst) {
        let busy = busy.clone();
        std::thread::spawn(move || {
            let reads = reading();
            work();
            drop(reads);
            busy.store(false, Ordering::SeqCst);
        });
    }
}

/// The stage, for a click on the page of this round. `None` if that page is out of date: going on may move other
/// originals than it said, once something that was missing is back.
fn current<'a>(
    stage: &'a Mutex<Stage>,
    round: &AtomicU64,
    asked: u64,
) -> Option<MutexGuard<'a, Stage>> {
    let g = lock(stage);
    (asked == round.load(Ordering::SeqCst)).then_some(g)
}

/// The disk of an original may take long to answer, and until then the window has to go on and to close. So the stage
/// is not locked while it is looked at.
fn stays(stage: &Mutex<Stage>, f: &Filter, from: usize) -> Option<Page<StayRow>> {
    let job = lock(stage).job()?.clone();
    Some(job.stays(f, from, PAGE))
}

/// It was open what had become of an original, and now it is not any more: what the window shows then. `None`: the same
/// as before.
fn cleared(s: &Stage) -> Option<Stage> {
    let (Stage::Stopped(j, Stop::Vanished | Stop::Paused) | Stage::Resume(j)) = s else {
        return None;
    };
    if j.closed() {
        return Some(Stage::Finished(j.clone()));
    }
    let still = matches!(s, Stage::Resume(_)) || j.tally().vanished > 0;
    (!still).then(|| Stage::Stopped(j.clone(), Stop::Paused))
}

/// The user may have put back what was missing. Looks and reads while nothing is locked, and says what is new only if
/// the batch still rests: if it goes on, that is because of what the user has seen, and that must not change what it
/// moves. True if the window has something new to show.
fn look_again(stage: &Mutex<Stage>, changed: &dyn Fn()) -> bool {
    look(stage, changed, Job::look_again)
}
fn look(stage: &Mutex<Stage>, changed: &dyn Fn(), find: fn(&Job) -> Look) -> bool {
    let rests = |s: &Stage| match s {
        Stage::Working(_) | Stage::Scanning(_) | Stage::Leaving(_) => None,
        s => s.job().cloned(),
    };
    let Some(job) = rests(&lock(stage)) else {
        return false;
    };
    // nobody waits for this
    let quiet = quietly();
    let seen = find(&job);
    drop(quiet);
    let mut g = lock(stage);
    if stale() || !rests(&g).is_some_and(|j| Arc::ptr_eq(&j, &job)) || !job.tell(seen) {
        return false;
    }
    let new = cleared(&g);
    let over = new.is_some() && job.closed();
    if let Some(s) = new {
        *g = s;
    }
    changed();
    drop(g);
    if over {
        let _ = job.clear_out();
    }
    true
}

/// What the window shows when the work has come to an end. What is missing may be back by then.
fn rested(j: &Arc<Job>, stop: Stop) -> Stage {
    let s = match stop {
        Stop::Finished => return Stage::Finished(j.clone()),
        s => Stage::Stopped(j.clone(), s),
    };
    if stop != Stop::Vanished || !j.recheck() {
        return s;
    }
    let new = cleared(&s).unwrap_or(s);
    if matches!(new, Stage::Finished(_)) {
        let _ = j.clear_out();
    }
    new
}

/// The user is done with a batch. That looks at originals and may take long, so the stage is not locked meanwhile, but
/// nothing else may happen to the batch either. False if it is not the time for it.
fn leave_with(
    stage: &Mutex<Stage>,
    changed: &dyn Fn(),
    fits: &dyn Fn(&Stage) -> bool,
    next: &dyn Fn(&Stage) -> Stage,
) -> bool {
    let old = {
        let mut g = lock(stage);
        if !fits(&g) {
            return false;
        }
        changed();
        let old = g.clone();
        *g = Stage::Leaving(Box::new(old.clone()));
        old
    };
    let new = next(&old);
    let mut g = lock(stage);
    // the window was closed meanwhile, and everything is as it was
    if stale() {
        return false;
    }
    *g = new;
    changed();
    true
}

fn all_done(n: u64) -> String {
    match n {
        1 => "1 张转好了。".into(),
        n => format!("{n} 张都转好了。"),
    }
}

/// What is known of an original of which nobody can say where it is, for the notification.
fn doubt(by: &BTreeMap<String, u64>, bin: &str) -> (String, String) {
    if by.contains_key("vanished") {
        (
            format!("有原片不在原处，也没法确认在{bin}里。"),
            format!("An original is not where it was and could not be found in the {bin}."),
        )
    } else if by.contains_key("altered") {
        (
            "有原片在原处的文件已经不是原来那个，可能被改过，也可能被换了。".into(),
            "The file in place of an original is not the same any more: it was edited, or replaced."
                .into(),
        )
    } else {
        (
            "有原片移到一半断了，后来看不到还在不在。".into(),
            "The move of an original was interrupted, and then its place could not be looked at."
                .into(),
        )
    }
}

/// The batch on the page, if something could not be cleaned that it had begun elsewhere.
fn left_over(stage: &Mutex<Stage>) -> Option<Arc<Job>> {
    let job = match &*lock(stage) {
        Stage::Leaving(_) => None,
        s => s.job().cloned(),
    }?;
    let halves = !job.half_files().is_empty() || !job.unsure_files().is_empty();
    let any = halves || !job.part_files().is_empty();
    any.then_some(job)
}

/// Nothing else can be begun now.
fn busy(s: &Stage) -> bool {
    matches!(
        s,
        Stage::Working(_) | Stage::Scanning(_) | Stage::Opening | Stage::Leaving(_)
    )
}

/// Is it time to tell the window how far the work is? A new step is always shown: its first photo may take long,
/// and nothing is told meanwhile.
fn due(before: Phase, now: Phase, since: Duration) -> bool {
    before != now || since > Duration::from_millis(250)
}

/// The user stops here: the result as it is now. That counts only once it is noted; if it cannot be, the batch stays
/// stopped as it was, and the window says so. Unless nothing is open any more: then there is nothing to note.
pub fn halted(j: Arc<Job>, trash: &dyn Trash) -> Stage {
    if j.let_go(trash).is_none() {
        return Stage::Stopped(j, Stop::Unnoted);
    }
    if j.hold(true).is_ok() {
        // what Photos has already need not lie around twice
        let _ = j.clear_out();
    } else if !j.closed() {
        return Stage::Stopped(j, Stop::Unnoted);
    }
    Stage::Finished(j)
}

/// New files are looked at: the batch that waits meanwhile, and why it stopped.
fn aside(old: &Stage) -> Option<(Arc<Job>, Stop)> {
    match old {
        Stage::Stopped(j, s) => Some((j.clone(), *s)),
        Stage::Resume(j) => Some((j.clone(), Stop::Paused)),
        _ => None,
    }
}
/// The user does not want the new files after all: everything is as it was.
fn back(before: Option<(Arc<Job>, Stop)>) -> Stage {
    before.map_or(Stage::Empty, |(j, s)| Stage::Stopped(j, s))
}

/// The user goes on to something else. If letting go of the old batch shows that an original is not accounted for,
/// or if that cannot be found out now, this has to be seen first.
pub fn news(j: &Arc<Job>, trash: &dyn Trash) -> Option<Stage> {
    (j.let_go(trash) != Some(true)).then(|| halted(j.clone(), trash))
}

/// After `Choose Others`. Whoever has seen the result already can always leave it. If it cannot be noted that this
/// batch is over, they are told once; who then still wants to leave may find it again in the next window. Only while
/// it is open what became of an original does the batch stay.
pub fn left(old: &Stage, trash: &dyn Trash) -> Stage {
    let Some(j) = old.job() else {
        return Stage::Empty;
    };
    let told = matches!(old, Stage::Stopped(_, Stop::Unnoted));
    match j.let_go(trash) {
        None => Stage::Stopped(j.clone(), Stop::Unnoted),
        Some(false) if !matches!(old, Stage::Finished(_)) => halted(j.clone(), trash),
        Some(_) if j.hold(true).is_ok() || told || j.closed() => Stage::Empty,
        Some(_) => Stage::Stopped(j.clone(), Stop::Unnoted),
    }
}

/// The user goes on with a batch that was stopped, in this window or an earlier one.
pub fn onward(old: &Stage) -> Option<std::io::Result<Stage>> {
    let (Stage::Stopped(j, _) | Stage::Resume(j)) = old else {
        return None;
    };
    Some(j.go_on().map(|()| Stage::Working(j.clone())))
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
    /// For the batch that is being looked at. Starts from the settings, but always with originals staying.
    plan: Mutex<Plan>,
    last: AtomicBool,
    /// See `Snapshot`. Only changed while `stage` is locked.
    round: AtomicU64,
    bins: Mutex<Bins>,
    /// What is known of places for new files.
    spots: Arc<Spots>,
    /// It is being looked whether there is anything for Photos.
    counting: Arc<AtomicBool>,
    /// What is held over the window is being told apart.
    sorting: Arc<AtomicBool>,
    /// Goes up with everything that comes over the window or leaves it.
    drags: Mutex<u64>,
    /// The batch of last time is being opened, or a thread is looking whether something was put back.
    looking: Mutex<Arc<AtomicBool>>,
    /// The system is asking the user about Photos.
    asking: AtomicBool,
    handed: Mutex<Handed>,
    /// Every work has its own: one that was given up must not go on when the next one begins.
    control: Mutex<Arc<Control>>,
    pub closing: AtomicBool,
    /// The window is closed, but a disk does not answer. See [`Self::hide`].
    #[cfg(target_os = "macos")]
    hidden: AtomicBool,
    /// Counts how often that changed.
    #[cfg(target_os = "macos")]
    hides: AtomicU64,
    pub focused: AtomicBool,
}

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

type Shared = Arc<App>;

impl App {
    pub fn new(handle: AppHandle, dir: PathBuf, settings: Settings) -> Shared {
        let stage = begins(&dir);
        Arc::new(Self {
            handle,
            dir,
            settings: Mutex::new(settings),
            stage: Mutex::new(stage),
            live: Mutex::default(),
            progress: Mutex::default(),
            parent: Mutex::default(),
            plan: Mutex::default(),
            last: AtomicBool::new(false),
            round: AtomicU64::new(0),
            bins: Mutex::default(),
            spots: Spots::new(Ask::find_out),
            counting: Arc::default(),
            sorting: Arc::default(),
            drags: Mutex::default(),
            looking: Mutex::default(),
            asking: AtomicBool::new(false),
            handed: Mutex::default(),
            control: Mutex::default(),
            closing: AtomicBool::new(false),
            #[cfg(target_os = "macos")]
            hidden: AtomicBool::new(false),
            #[cfg(target_os = "macos")]
            hides: AtomicU64::new(0),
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

    /// Everything the page shows. This runs on the main thread and in the middle of the work, so it asks no disk but
    /// that of the program itself.
    pub fn snapshot(&self) -> Snapshot {
        let (stage, job, found, stop, round, plan) = {
            let g = lock(&self.stage);
            let found = match &*g {
                Stage::Review(f) => Some(f.clone()),
                _ => None,
            };
            let stop = match &*g {
                Stage::Stopped(_, s) => Some(*s),
                _ => None,
            };
            let round = self.round.load(Ordering::SeqCst);
            let plan = lock(&self.plan).clone();
            (g.name(), g.job().cloned(), found, stop, round, plan)
        };
        let mut s = Snapshot {
            scan: lock(&self.progress).clone(),
            live: lock(&self.live).clone(),
            last: self.last.load(Ordering::SeqCst),
            bins: *lock(&self.bins),
            round,
            import: lock(&self.handed).clone(),
            closing: self.closing.load(Ordering::SeqCst),
            ..Snapshot::blank(stage, stop, plan, lock(&self.settings).clone())
        };
        if let Some(j) = &job {
            s.fill(j);
        } else if let Some(f) = &found {
            s.found(f);
            let parent = lock(&self.parent).clone();
            let ask = self.spot(f, parent, s.place);
            if self.spots.known(&ask).is_none() {
                self.spots.send(&ask, self.teller());
            }
            s.dest = Some(Place {
                need: s.tally.bytes_left,
                ..self.spots.view(&ask)
            });
        }
        s.waiting = self.held(stage);
        if s.place == Where::Library {
            s.photos = if self.asking.load(Ordering::SeqCst) {
                "asking"
            } else {
                photos(s.plan.album.is_some())
            };
        }
        s
    }

    /// What the page waits for.
    fn held(&self, stage: &str) -> Option<Waiting> {
        let imports = lock(&self.handed).running || self.counting.load(Ordering::SeqCst);
        waiting(stage, imports)
    }

    pub fn told(&self) {
        let s = self.snapshot();
        crate::menu::update(self, s.stage, &s.tally);
        #[cfg(any(target_os = "macos", windows))]
        self.dock(&s);
        let _ = self.handle.emit("state", s);
    }

    /// Tells the window later, from any thread.
    fn teller(&self) -> impl Fn() + Clone + Send + 'static {
        let h = self.handle.clone();
        move || h.state::<Arc<App>>().told()
    }

    /// Progress in the Dock or the task bar.
    fn dock(&self, s: &Snapshot) {
        use tauri::window::{ProgressBarState, ProgressBarStatus};
        let Some(w) = self.handle.get_webview_window("main") else {
            return;
        };
        let (status, value) = match s.stage {
            "working" => {
                let l = &s.live;
                let done = match l.phase {
                    Phase::Convert => (l.done + l.failed) * 100 / l.total.max(1),
                    _ => l.step * 100 / l.steps.max(1),
                };
                (ProgressBarStatus::Normal, Some(done))
            }
            _ => (ProgressBarStatus::None, None),
        };
        let _ = w.set_progress_bar(ProgressBarState {
            status: Some(status),
            progress: value,
        });
    }

    fn control(&self) -> Arc<Control> {
        lock(&self.control).clone()
    }
    fn new_control(&self) -> Arc<Control> {
        let c = Arc::<Control>::default();
        *lock(&self.control) = c.clone();
        c
    }

    fn changed(&self) {
        self.round.fetch_add(1, Ordering::SeqCst);
    }

    fn set(&self, s: Stage) {
        {
            let mut g = lock(&self.stage);
            *g = s;
            self.changed();
        }
        self.told();
    }

    /// Runs as long as the program does. Says when a disk does not answer, and when it does again. A place for new
    /// files that cannot be used is looked at again and again, so that the page changes by itself once its disk is
    /// there.
    pub fn watch(self: &Arc<Self>) {
        let me = self.clone();
        std::thread::spawn(move || {
            let mut waited = false;
            let mut n = 0_u64;
            loop {
                n += 1;
                std::thread::sleep(Duration::from_secs(1));
                // whoever waits for a disk cannot tell the window, neither that it does nor that it is over
                let stage = lock(&me.stage).name();
                let waits = me.held(stage).is_some();
                if waits || waited {
                    me.told();
                }
                waited = waits;
                if let Some(ask) = me.shown_spot() {
                    me.spots.again(&ask, Duration::from_secs(3), me.teller());
                }
                // the page says that something is left in an earlier place, and that disk may be there again
                if n.is_multiple_of(5)
                    && let Some(job) = left_over(&me.stage)
                {
                    me.sweep(&job);
                }
            }
        });
    }

    // ---- looking ----

    pub fn begin(self: &Arc<Self>, roots: Vec<PathBuf>) {
        if roots.is_empty() {
            return;
        }
        {
            let mut g = lock(&self.stage);
            if busy(&g) {
                return;
            }
            let before = aside(&g);
            if lock(&self.handed).running {
                return;
            }
            *g = Stage::Scanning(before);
            self.changed();
        }
        let control = self.new_control();
        *lock(&self.progress) = Progress::default();
        self.spots.anew();
        *lock(&self.handed) = Handed::default();
        *lock(&self.parent) = None;
        *lock(&self.plan) = self.usual();
        self.last.store(
            {
                let (s, d) = (lock(&self.settings), Settings::default());
                (s.which, s.place) != (d.which, d.place)
            },
            Ordering::SeqCst,
        );
        self.told();
        let me = self.clone();
        std::thread::spawn(move || {
            let _reads = reading();
            let mut last = Instant::now();
            let end = scan(&roots, &control, &mut |p| {
                if stale() {
                    return;
                }
                *lock(&me.progress) = p.clone();
                if last.elapsed() > Duration::from_millis(150) {
                    last = Instant::now();
                    me.told();
                }
            });
            // it stays where it is until this is over: the window may be closed before
            let before = match &*lock(&me.stage) {
                Stage::Scanning(b) if !stale() => b.clone(),
                _ => return,
            };
            let show = |s: Stage| {
                let mut g = lock(&me.stage);
                if !stale() {
                    *g = s;
                    me.changed();
                }
            };
            match (end, before) {
                (ScanEnd::Done(mut f), before) => {
                    if let Some(s) = before.and_then(|(j, _)| news(&j, &SystemTrash)) {
                        show(s);
                        me.told();
                        me.leave_if_closing();
                        return;
                    }
                    let there = bins(&f.roots);
                    if stale() {
                        return;
                    }
                    *lock(&me.bins) = there;
                    let plan = lock(&me.plan).clone();
                    f.choose(plan.which);
                    // so that the page can be complete at once
                    let ask = me.spot(&f, None, effective(&plan, &f.tally()));
                    me.spots.ask(&ask, Duration::from_secs(1), me.teller());
                    show(Stage::Review(Arc::from(f)));
                }
                (ScanEnd::Stopped, before) => show(back(before)),
            }
            me.told();
            me.leave_if_closing();
        });
    }

    /// Something is held over the window, or nothing any more. How many are folders and how many files is said once
    /// their disk has told; until then, how many there are.
    pub fn dragged(self: &Arc<Self>, paths: Vec<PathBuf>) {
        let mut drags = lock(&self.drags);
        *drags += 1;
        let turn = *drags;
        if paths.is_empty() {
            let _ = self.handle.emit("drag", None::<Dragged>);
            return;
        }
        let all = paths.len();
        let _ = self
            .handle
            .emit("drag", Some(Dragged { all, folders: None }));
        let me = self.clone();
        beside(&self.sorting.clone(), move || {
            let n = paths.iter().filter(|p| p.is_dir()).count();
            // or it would say that something is still held there
            let drags = lock(&me.drags);
            if *drags == turn && !stale() {
                let folders = Some(n);
                let _ = me.handle.emit("drag", Some(Dragged { all, folders }));
            }
        });
    }

    pub fn cancel_scan(&self) {
        if matches!(&*lock(&self.stage), Stage::Scanning(_)) {
            self.control().stop();
        }
    }

    pub fn rescan(self: &Arc<Self>) {
        let roots = match &*lock(&self.stage) {
            Stage::Review(f) => f.roots.clone(),
            _ => return,
        };
        self.begin(roots);
    }

    /// Back to the empty window, or to the result if there is something to tell. Files that were made stay.
    pub fn reset(self: &Arc<Self>) {
        let fits = |s: &Stage| !busy(s) && !lock(&self.handed).running;
        if !self.leave_with(&fits, &|s| left(s, &SystemTrash)) {
            return;
        }
        *lock(&self.handed) = Handed::default();
        self.told();
        self.leave_if_closing();
    }

    fn leave_with(&self, fits: &dyn Fn(&Stage) -> bool, next: &dyn Fn(&Stage) -> Stage) -> bool {
        let _reads = reading();
        // usually this is over before anybody could read that it goes on
        let (over, still) = channel::<()>();
        let told = self.teller();
        std::thread::spawn(move || {
            if still.recv_timeout(Duration::from_millis(400)) == Err(RecvTimeoutError::Timeout) {
                told();
            }
        });
        let done = leave_with(&self.stage, &|| self.changed(), fits, next);
        drop(over);
        done
    }

    // ---- what, where to, and what about the originals ----

    /// The choices of last time. Originals stay, whatever happened last time.
    fn usual(&self) -> Plan {
        let s = lock(&self.settings).clone();
        self.speak(Plan {
            which: s.which,
            place: s.place,
            album: s.album.then(String::new),
            ..Plan::default()
        })
    }
    /// Names that end up on files and in Photos, in the language of now.
    fn speak(&self, mut p: Plan) -> Plan {
        let [zh, en] = SUFFIXES;
        p.suffix = self.say(zh, en);
        if p.album.is_some() {
            p.album = Some(self.say("照样", "Still Moves"));
        }
        p
    }

    /// Whether the trash has room for what would move, for the last look before starting. Windows takes a moment to
    /// answer. `None`: nothing is about to start.
    pub fn space(&self) -> Option<&'static str> {
        let f = match &*lock(&self.stage) {
            Stage::Review(f) => f.clone(),
            _ => return None,
        };
        let space = within(PATIENCE, move || {
            let _reads = reading();
            stillmoves_trash::space(&f.going())
        });
        Some(match space {
            Some(Space::Enough) => "enough",
            Some(Space::Unknown) | None => "unknown",
            Some(Space::Tight) => "tight",
            Some(Space::Off) => "off",
        })
    }

    /// The names of new files follow the language.
    pub fn relang(&self) {
        let g = lock(&self.stage);
        if matches!(&*g, Stage::Review(_) | Stage::Scanning(_)) {
            let mut p = lock(&self.plan);
            *p = self.speak(p.clone());
            self.changed();
        }
    }

    /// One of the choices was changed. Returns the round after that.
    pub fn set_plan(self: &Arc<Self>, c: &Choice) -> u64 {
        let round = {
            let mut g = lock(&self.stage);
            let Stage::Review(f) = &mut *g else {
                return self.round.load(Ordering::SeqCst);
            };
            let mut p = lock(&self.plan);
            if let Some(w) = c.which {
                p.which = w;
                Arc::make_mut(f).choose(w);
            }
            if let Some(w) = c.place {
                p.place = w;
            }
            if let Some(a) = c.album {
                p.album = a.then(String::new);
            }
            if let Some(t) = c.trash {
                p.trash = t && *lock(&self.bins) != Bins::None;
            }
            *p = self.speak(p.clone());
            let mut s = lock(&self.settings);
            (s.which, s.place, s.album) = (p.which, p.place, p.album.is_some());
            s.save(&self.dir);
            self.changed();
            self.round.load(Ordering::SeqCst)
        };
        self.last.store(false, Ordering::SeqCst);
        self.know_place(Duration::from_millis(300));
        // right when Photos is chosen, not in the middle of the work
        if c.place == Some(Where::Library) || c.album.is_some() {
            self.ask_photos();
        }
        self.told();
        round
    }

    /// Lets the system ask the user, if it has not done so yet.
    fn ask_photos(self: &Arc<Self>) {
        let p = lock(&self.plan).clone();
        let album = p.album.is_some();
        if cfg!(not(target_os = "macos")) || p.place != Where::Library || photos(album) != "unknown"
        {
            return;
        }
        if self.asking.swap(true, Ordering::SeqCst) {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            SystemPhotos.allowed(album);
            me.asking.store(false, Ordering::SeqCst);
            me.told();
        });
    }
    /// Right after the program has begun.
    pub fn open(self: &Arc<Self>) {
        let me = self.clone();
        beside(&lock(&self.looking).clone(), move || {
            last_time(&me.dir, &me.stage, &|| me.changed(), &|| me.told());
        });
    }

    /// The user may have been in the system's settings meanwhile, or in the trash.
    pub fn back(self: &Arc<Self>) {
        let me = self.clone();
        beside(&lock(&self.looking).clone(), move || me.look_again());
        let photos = matches!(&*lock(&self.stage), Stage::Review(_))
            && lock(&self.plan).place == Where::Library;
        if photos {
            self.told();
        }
    }

    fn spot(&self, f: &Found, parent: Option<PathBuf>, to: Where) -> Ask {
        self.ask_for(f.source(), f.base.clone(), f.roots.clone(), parent, to)
    }
    fn ask_for(
        &self,
        source: PathBuf,
        base: Option<PathBuf>,
        roots: Vec<PathBuf>,
        parent: Option<PathBuf>,
        to: Where,
    ) -> Ask {
        let beside = to == Where::Beside;
        Ask {
            source,
            base,
            roots,
            parent: parent.filter(|_| !beside),
            pictures: self.handle.path().picture_dir().ok(),
            suffix: self.suffix(),
            beside,
        }
    }

    /// Where new files would go now, if the page shows that.
    fn shown_spot(&self) -> Option<Ask> {
        let f = match &*lock(&self.stage) {
            Stage::Review(f) => f.clone(),
            _ => return None,
        };
        let to = effective(&lock(&self.plan), &f.tally());
        let parent = lock(&self.parent).clone();
        Some(self.spot(&f, parent, to))
    }

    /// Asks whether new files can go where they would go now, unless that is known.
    fn know_place(&self, patience: Duration) {
        if let Some(ask) = self.shown_spot()
            && self.spots.known(&ask).is_none()
        {
            self.spots.ask(&ask, patience, self.teller());
        }
    }

    /// Where new files would go, for the batch of now: into a folder inside `parent` or in the default place.
    pub fn place(&self, parent: Option<PathBuf>) -> Place {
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
        let ask = self.ask_for(source, base, roots, parent, Where::Folder);
        Place {
            need,
            ..self.spots.ask(&ask, PATIENCE, self.teller())
        }
    }

    /// The round after that, or nothing if it cannot be there.
    pub fn set_dest(&self, parent: Option<PathBuf>) -> Option<u64> {
        let p = self.place(parent.clone());
        if p.problem.is_some() || stale() {
            return None;
        }
        let job = lock(&self.stage).job().cloned();
        if job.is_some_and(|j| j.set_dest(&p.to).is_err()) {
            return None;
        }
        let round = {
            let _g = lock(&self.stage);
            *lock(&self.parent) = parent;
            self.changed();
            self.round.load(Ordering::SeqCst)
        };
        self.told();
        Some(round)
    }

    // ---- converting ----

    /// Begin, or go on. Refuses with `changed`, `confirm`, `photos`, `place`, `away`, `waiting` or `crowded` if something has to be
    /// cleared up first; then nothing has begun.
    pub fn start(self: &Arc<Self>, asked: Asked) -> Result<(), String> {
        let mut place = None;
        let look = || {
            let g = lock(&self.stage);
            let trash = matches!(&*g, Stage::Review(_)) && lock(&self.plan).trash;
            let round = self.round.load(Ordering::SeqCst);
            (g, gate::Now { round, trash })
        };
        let passed = gate::pass(asked, look, || {
            let (f, plan, to) = match &*lock(&self.stage) {
                Stage::Review(f) => {
                    let p = lock(&self.plan).clone();
                    let to = effective(&p, &f.tally());
                    (f.clone(), p, to)
                }
                _ => return Ok(()),
            };
            // the system asks only if it never has
            if to == Where::Library && !self.may_add(plan.album.is_some()) {
                return Err("photos");
            }
            let parent = lock(&self.parent).clone();
            let ask = self.spot(&f, parent, to);
            // it may have changed since the page was drawn, and this is the last look
            let seen = self.spots.view(&ask);
            let now = self.spots.ask(&ask, PATIENCE, self.teller());
            fits(&seen, &now)?;
            place = Some(now);
            Ok(())
        });
        let mut g = passed.map_err(|e| {
            self.told();
            e.to_string()
        })?;
        let job = match &*g {
            Stage::Review(f) => {
                let place = place.filter(|p| p.problem.is_none() && f.tally().total > 0);
                let Some(place) = place else {
                    return Err("place".into());
                };
                let mut plan = lock(&self.plan).clone();
                plan.place = effective(&plan, &f.tally());
                let source = f.source();
                let new = Job::begin_with(&self.dir, (**f).clone(), &source, &place.to, plan);
                Arc::new(new.map_err(|e| e.to_string())?)
            }
            old => match onward(old) {
                Some(Ok(Stage::Working(j))) => j,
                Some(Err(e)) => return Err(e.to_string()),
                _ => return Ok(()),
            },
        };
        *g = Stage::Working(job.clone());
        drop(g);
        self.work(job);
        Ok(())
    }

    /// Waits for the answer if the system has to ask, and says so in the window meanwhile.
    fn may_add(&self, album: bool) -> bool {
        if photos(album) != "unknown" {
            return SystemPhotos.allowed(album);
        }
        let first = !self.asking.swap(true, Ordering::SeqCst);
        self.told();
        let ok = SystemPhotos.allowed(album);
        if first {
            self.asking.store(false, Ordering::SeqCst);
        }
        ok
    }

    fn work(self: &Arc<Self>, job: Arc<Job>) {
        let control = self.new_control();
        let t = job.tally();
        *lock(&self.live) = Live {
            done: t.done,
            failed: t.failed,
            total: t.total,
            bytes_left: t.bytes_left,
            ..Live::default()
        };
        self.told();
        self.sweep(&job);
        let me = self.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let mut told = |l: &Live, h: &Handed| {
                let before = std::mem::replace(&mut *lock(&me.live), l.clone()).phase;
                *lock(&me.handed) = h.clone();
                if due(before, l.phase, last.elapsed()) {
                    last = Instant::now();
                    me.told();
                }
            };
            let stop = job.work(&control, &SystemPhotos, &SystemTrash, &mut told);
            lock(&me.handed).running = false;
            // that disk may be back by now
            me.sweep(&job);
            let end = rested(&job, stop);
            let now = match &end {
                Stage::Stopped(_, s) => *s,
                _ => Stop::Finished,
            };
            me.set(end);
            if me.leave_if_closing() {
                return;
            }
            if stop != Stop::Paused {
                me.call_user(now, &job);
            }
        });
    }

    /// Clean where new files do not go any more. That disk may never answer, so nothing waits for it.
    fn sweep(self: &Arc<Self>, job: &Arc<Job>) {
        let (me, job) = (self.clone(), job.clone());
        std::thread::spawn(move || {
            let _reads = reading();
            let _quiet = quietly();
            if job.sweep() && !stale() {
                me.told();
            }
        });
    }

    pub fn pause(&self) {
        if matches!(&*lock(&self.stage), Stage::Working(_)) {
            self.control().stop();
        }
    }

    /// Show the result as it is now. False if it could not be noted that the user stopped here.
    pub fn stop_here(self: &Arc<Self>) -> bool {
        let fits = |s: &Stage| matches!(s, Stage::Stopped(..) | Stage::Resume(_));
        let next = |s: &Stage| {
            s.job()
                .map_or(Stage::Empty, |j| halted(j.clone(), &SystemTrash))
        };
        if !self.leave_with(&fits, &next) {
            return true;
        }
        let noted = !matches!(&*lock(&self.stage), Stage::Stopped(..));
        self.told();
        self.leave_if_closing();
        noted
    }

    /// Go on with what was left when the user stopped, or tried others only.
    pub fn rest(self: &Arc<Self>, round: u64) -> bool {
        let Some(mut g) = current(&self.stage, &self.round, round) else {
            return false;
        };
        let job = match &*g {
            Stage::Finished(j) if !lock(&self.handed).running => j.clone(),
            _ => return true,
        };
        let t = job.tally();
        if t.left == 0 && !t.stay_by.contains_key("stopped") {
            return true;
        }
        if job.take().is_err() {
            return true;
        }
        *g = Stage::Working(job.clone());
        drop(g);
        self.work(job);
        true
    }

    /// `None`: not now. Otherwise how many are solved; the work on them has begun.
    pub fn retry(self: &Arc<Self>, f: &Filter, round: u64) -> Option<u64> {
        let (job, back) = {
            let mut g = current(&self.stage, &self.round, round)?;
            let (j, back) = match &*g {
                Stage::Finished(j) => (j.clone(), Stage::Finished(j.clone())),
                Stage::Stopped(j, s) => (j.clone(), Stage::Stopped(j.clone(), *s)),
                _ => return None,
            };
            if lock(&self.handed).running {
                return None;
            }
            // nothing else may happen to the batch meanwhile
            *g = Stage::Working(j.clone());
            (j, back)
        };
        let control = self.new_control();
        let t = job.tally();
        *lock(&self.live) = Live {
            done: t.done,
            failed: t.failed,
            total: t.total,
            ..Live::default()
        };
        self.told();
        let n = job.retry(f, &control).unwrap_or(0);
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
        // gone before their turn: neither moved nor kept
        let missing = t.failed_by.get("missing").copied().unwrap_or(0);
        let absent = t.stay_by.get("gone").copied().unwrap_or(0) + missing;
        let kept = (t.stayed + t.failed).saturating_sub(absent);
        let bin = if cfg!(windows) {
            self.say("回收站", "Recycle Bin")
        } else {
            self.say("废纸篓", "Trash")
        };
        // says what became of the originals, not what usually becomes of them
        let originals = match (job.plan().trash, t.failed) {
            (true, _) => self.say(
                &format!("原片移到{bin} {} 张，留下 {kept} 张。", t.moved),
                &format!(
                    "{} {} moved to the {bin}, {kept} kept.",
                    t.moved,
                    if t.moved == 1 {
                        "original"
                    } else {
                        "originals"
                    }
                ),
            ),
            (false, 0) => self.say("原片没动。", "The originals are untouched."),
            (false, _) if missing > 0 => {
                self.say("照样没动过原片。", "The originals were not touched.")
            }
            (false, _) => self.say("原片都还在。", "The originals are all there."),
        };
        let (title, body) = match (stop, t.failed) {
            (Stop::Finished, 0) => (
                self.say(
                    if t.done == 1 {
                        "转好了"
                    } else {
                        "都转好了"
                    },
                    "All done",
                ),
                self.say(
                    &format!("{}{originals}", all_done(t.done)),
                    &format!("{} converted. {originals}", t.done),
                ),
            ),
            (Stop::Vanished, _) => (
                self.say("停下了，请来看一眼", "Stopped, please have a look"),
                {
                    let (zh, en) = doubt(&t.stay_by, &bin);
                    self.say(
                        &format!("{zh}新文件都在，后面的原片没有再动。"),
                        &format!(
                            "{en} The new files are all there, and no more originals are moved."
                        ),
                    )
                },
            ),
            (Stop::Finished, n) => (
                self.say("转完了", "Finished"),
                self.say(
                    &format!("转好 {} 张，{n} 张没转成。{originals}", t.done),
                    &format!("{} converted, {n} not. {originals}", t.done),
                ),
            ),
            // nobody can look whether they are all right
            (Stop::DestGone | Stop::DestUnread, _) => (
                self.say("先停下了", "Stopped for now"),
                self.say(
                    "放新文件的地方现在看不了。打开照样看看怎么接着来。",
                    "The place of the new files cannot be reached now. Open Still Moves to go on.",
                ),
            ),
            _ => (
                self.say("先停下了", "Stopped for now"),
                self.say(
                    "转好的都在。打开照样看看怎么接着转。",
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

    fn look_again(&self) {
        if look_again(&self.stage, &|| self.changed()) {
            self.told();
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
    pub fn skips(&self, f: &Filter, from: usize) -> Option<Page<SkipRow>> {
        let g = lock(&self.stage);
        match &*g {
            Stage::Review(x) => Some(x.skips(f, from, PAGE)),
            s => Some(s.job()?.skips(f, from, PAGE)),
        }
    }
    pub fn stays(&self, f: &Filter, from: usize) -> Option<Page<StayRow>> {
        let (h, f) = (self.handle.clone(), f.clone());
        within(PATIENCE, move || {
            let _reads = reading();
            let me = h.state::<Arc<App>>();
            if from == 0 {
                me.look_again();
            }
            stays(&me.stage, &f, from)
        })?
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
            (Stage::Review(x), _, List::Skips) => ids(x.skips(f, 0, all), |r| r.i),
            (_, Some(j), List::Skips) => ids(j.skips(f, 0, all), |r| r.i),
            (_, Some(j), List::Stays) => j.stay_ids(f),
            (_, Some(j), List::Problems) => ids(j.problems(f, 0, all), |r| r.i),
            (_, Some(j), List::Losses) => ids(j.losses(f, 0, all), |r| r.i),
            (_, Some(j), List::Hints) => ids(j.hints(f, 0, all), |r| r.i),
            _ => vec![],
        };
        let path = |i: &u32| match &*g {
            Stage::Review(x) => x.path_of(*i),
            s => s.job()?.path_of(*i),
        };
        let list: Vec<String> = ids.iter().filter_map(path).map(|p| shown(&p)).collect();
        (list.len() as u64, list.join("\n"))
    }
    pub fn new_folder(&self) -> Option<PathBuf> {
        let _reads = reading();
        // whatever its disk does, the window has to go on
        let j = lock(&self.stage).job()?.clone();
        let there = |p: &PathBuf| p.is_dir();
        // beside originals there is no folder to show, but a file in it
        j.dests().into_iter().rev().find(there).or(j.a_result())
    }

    // ---- Photos ----

    /// What was not handed to Photos yet, once more. After a batch that went into a folder, this only adds to
    /// Photos and changes nothing else. After one that was meant for Photos, it finishes that: clears out what
    /// Photos took, and moves originals if they were to be moved.
    pub fn import(self: &Arc<Self>, round: u64) {
        if cfg!(not(target_os = "macos")) {
            return;
        }
        let ready = |g: &Stage| match g {
            Stage::Finished(j) if !lock(&self.handed).running => Some(j.clone()),
            _ => None,
        };
        let job = current(&self.stage, &self.round, round).and_then(|g| ready(&g));
        let Some(job) = job else {
            return;
        };
        if self.counting.swap(true, Ordering::SeqCst) {
            return;
        }
        let nothing = {
            let _reads = reading();
            !job.any_to_import() || stale()
        };
        self.counting.store(false, Ordering::SeqCst);
        if nothing {
            return;
        }
        // the window went on meanwhile
        let Some(mut g) = current(&self.stage, &self.round, round) else {
            return;
        };
        if ready(&g).is_none() {
            return;
        }
        if job.plan().place == Where::Library {
            *g = Stage::Working(job.clone());
            drop(g);
            self.work(job);
            return;
        }
        lock(&self.handed).running = true;
        drop(g);
        let control = self.new_control();
        self.told();
        let me = self.clone();
        std::thread::spawn(move || {
            let mut last = Instant::now();
            let end = job.hand_over(&control, &SystemPhotos, &mut |h| {
                *lock(&me.handed) = Handed {
                    running: true,
                    ..h.clone()
                };
                if last.elapsed() > Duration::from_millis(200) {
                    last = Instant::now();
                    me.told();
                }
            });
            *lock(&me.handed) = end;
            me.told();
            me.leave_if_closing();
        });
    }

    /// Photos is out of the question after all: what was made for it stays in the new folder.
    pub fn keep_files(self: &Arc<Self>, round: u64) {
        let Some(mut g) = current(&self.stage, &self.round, round) else {
            return;
        };
        let job = match &*g {
            Stage::Stopped(j, _) => j.clone(),
            Stage::Finished(j) if !lock(&self.handed).running => j.clone(),
            _ => return,
        };
        if job.plan().place != Where::Library || job.keep_in_folder().is_err() {
            return;
        }
        *lock(&self.handed) = Handed::default();
        *g = Stage::Working(job.clone());
        drop(g);
        self.work(job);
    }

    // ---- the end ----

    /// Stop first if something is going on. True if the program may end right away.
    pub fn leave(&self) -> bool {
        // that the user is done with a batch is noted in a moment, or a disk does not answer
        let end = Instant::now() + Duration::from_secs(1);
        while matches!(&*lock(&self.stage), Stage::Leaving(_)) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
        let (busy, scans) = match &*lock(&self.stage) {
            Stage::Working(_) => (true, false),
            // only reads, and its disk may not answer for a long time
            Stage::Scanning(_) => (false, true),
            Stage::Leaving(_) => (false, false),
            _ => (lock(&self.handed).running, false),
        };
        if busy {
            self.closing.store(true, Ordering::SeqCst);
        }
        if busy || scans {
            self.control().stop();
            self.told();
        }
        !busy
    }
    fn leave_if_closing(self: &Arc<Self>) -> bool {
        let c = self.closing.load(Ordering::SeqCst);
        if c {
            self.end();
        }
        c
    }

    /// Nothing is left to do, so the program ends, whichever way it was closed.
    #[cfg(not(target_os = "macos"))]
    pub fn end(self: &Arc<Self>) {
        self.handle.exit(0);
    }
    #[cfg(target_os = "macos")]
    pub fn end(self: &Arc<Self>) {
        let me = self.clone();
        let _ = self.handle.run_on_main_thread(move || {
            if !me.hide() {
                me.handle.exit(0);
            }
        });
    }

    /// Windows ends a program although a disk does not answer it, and opens the next one meanwhile.
    #[cfg(not(target_os = "macos"))]
    pub fn hide(self: &Arc<Self>) -> bool {
        false
    }
    /// A Mac keeps a program that ends while a disk does not answer, and does not open it again until that disk does.
    /// So it does not end yet, but only puts its window away, and ends once the answer is there. If the user opens it
    /// before that, [`Self::show_again`]. Until then nothing is written, and who still reads has been given up. False:
    /// nobody waits for a disk, so it can end. On the main thread only.
    #[cfg(target_os = "macos")]
    pub fn hide(self: &Arc<Self>) -> bool {
        if self.hidden.load(Ordering::SeqCst) {
            return true;
        }
        if !put_down(Duration::from_secs(1)) {
            // like any work: the window stays until it is finished
            self.closing.store(true, Ordering::SeqCst);
            self.wait_to_end();
            return true;
        }
        if at_it().0 == 0 {
            return false;
        }
        self.hidden.store(true, Ordering::SeqCst);
        self.closing.store(false, Ordering::SeqCst);
        {
            let mut g = lock(&self.stage);
            if let Stage::Scanning(before) = &*g {
                *g = back(before.clone());
            }
            if let Stage::Leaving(before) = &*g {
                *g = (**before).clone();
            }
            // while the batch of last time is opened, there is nothing else to show
            if !matches!(&*g, Stage::Opening) {
                *lock(&self.looking) = Arc::default();
            }
            // clicks from before count no more either
            self.changed();
        }
        if let Some(w) = self.handle.get_webview_window("main") {
            // or an empty screen would be left
            if matches!(w.is_fullscreen(), Ok(true)) {
                let _ = w.set_fullscreen(false);
            }
            let _ = w.hide();
        }
        // the program that was in front before comes to the front
        let _ = self.handle.hide();
        self.wait_to_end();
        true
    }

    #[cfg(target_os = "macos")]
    fn wait_to_end(self: &Arc<Self>) {
        let turn = self.hides.fetch_add(1, Ordering::SeqCst) + 1;
        let me = self.clone();
        std::thread::spawn(move || {
            let current = move |a: &App| a.hides.load(Ordering::SeqCst) == turn;
            loop {
                std::thread::sleep(Duration::from_millis(50));
                if !current(&me) {
                    return;
                }
                let (reads, writes) = at_it();
                if writes == 0 && (reads == 0 || !me.hidden.load(Ordering::SeqCst)) {
                    break;
                }
            }
            let a = me.clone();
            let _ = me.handle.run_on_main_thread(move || {
                if !current(&a) {
                    return;
                }
                if a.hidden.swap(false, Ordering::SeqCst) {
                    a.handle.exit(0);
                } else if a.leave() {
                    a.end();
                }
            });
        });
    }

    /// The user opens the program while it waits without a window. It is as new: what a disk did not answer has been
    /// given up, and everything can be done. On the main thread only.
    #[cfg(target_os = "macos")]
    pub fn show_again(self: &Arc<Self>) {
        if !self.hidden.swap(false, Ordering::SeqCst) {
            return;
        }
        let turn = self.hides.fetch_add(1, Ordering::SeqCst) + 1;
        pick_up();
        let me = self.clone();
        std::thread::spawn(move || {
            // it may have been opened while nothing could be written
            while me.hides.load(Ordering::SeqCst) == turn
                && matches!(&*lock(&me.stage), Stage::Opening)
            {
                me.open();
                std::thread::sleep(Duration::from_millis(200));
            }
        });
        let me = self.clone();
        beside(&lock(&self.looking).clone(), move || {
            for find in [Job::look_at_moves, Job::look_again] {
                if look(&me.stage, &|| me.changed(), find) {
                    me.told();
                }
            }
        });
        let _ = self.handle.show();
        if let Some(w) = self.handle.get_webview_window("main") {
            // the page may still wait for an answer as well
            let _ = w.reload();
            let _ = w.unminimize();
            let _ = w.show();
        }
    }
}

const PAGE: usize = 200;

/// Photos takes only Live Photos, and only the Mac has it. Then a new folder it is; the choice itself is kept.
fn effective(p: &Plan, t: &Tally) -> Where {
    match p.place {
        Where::Library if cfg!(not(target_os = "macos")) || t.to_iphone == 0 => Where::Folder,
        w => w,
    }
}

/// May the work begin, if the page has shown `seen` and it is like this now?
fn fits(seen: &Place, now: &Place) -> Result<(), &'static str> {
    match now.problem {
        Some("waiting") => Err("waiting"),
        Some("crowded") => Err("crowded"),
        Some("away") => Err("away"),
        Some(_) => Err("place"),
        // the default is another one, because the first cannot be reached any more
        None if seen.to != now.to => Err("changed"),
        None => Ok(()),
    }
}

fn bins(roots: &[PathBuf]) -> Bins {
    let n = roots.iter().filter(|r| stillmoves_trash::has(r)).count();
    match n {
        0 => Bins::None,
        n if n == roots.len() => Bins::All,
        _ => Bins::Some,
    }
}

#[derive(Deserialize)]
pub struct Choice {
    pub which: Option<Which>,
    pub place: Option<Where>,
    pub album: Option<bool>,
    pub trash: Option<bool>,
}

#[derive(Deserialize)]
pub struct Change {
    pub notify: Option<bool>,
    pub theme: Option<String>,
    pub lang: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_step_is_shown_at_once() {
        let (none, long) = (Duration::ZERO, Duration::from_millis(251));
        let all = [Phase::Convert, Phase::Import, Phase::Move];
        for a in all {
            for b in all {
                assert_eq!(due(a, b, none), a != b, "{a:?} {b:?}");
                assert!(due(a, b, long));
            }
        }
    }

    /// Both the batch and the window go on while a disk does not answer.
    #[test]
    fn nothing_waits_for_the_place_of_an_original() {
        let (stage, looked, _place) = crate::pages::half_gone();
        let stage = Arc::new(Mutex::new(stage));
        let (s, n) = (stage.clone(), looked.clone());
        stillmoves_batch::LOOKING.set(Some(Box::new(move || {
            n.fetch_add(1, Ordering::SeqCst);
            let job = s.try_lock().expect("the window waits").job().cloned();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(job.unwrap().tally().total));
            let answer = rx.recv_timeout(Duration::from_secs(5));
            answer.expect("the batch waits");
        })));
        let all = Filter::default();
        let rows = stays(&stage, &all, 0).unwrap().rows;
        assert_eq!((rows.len(), rows[0].went.len()), (1, 1));
        assert_eq!(looked.load(Ordering::SeqCst), 1);
        // copying the paths looks at nothing
        let ids = lock(&stage).job().unwrap().stay_ids(&all);
        assert_eq!((ids, looked.load(Ordering::SeqCst)), (vec![rows[0].i], 1));
        stillmoves_batch::LOOKING.set(None);
    }

    /// What is waited for is known for the whole program, so nobody else may ask a disk meanwhile.
    fn in_a_program_of_its_own(test: &str) {
        let end = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("app::tests::{test}"), "--ignored"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&end.stdout);
        assert!(end.status.success(), "{text}");
        assert!(text.contains("1 passed"), "{text}");
    }

    /// A disk that does not answer is on every page that waits for it, and on no other.
    #[test]
    fn the_page_says_what_it_waits_for() {
        in_a_program_of_its_own("a_disk_is_silent");
    }
    #[test]
    #[ignore = "run by the test above"]
    fn a_disk_is_silent() {
        let folder = std::env::temp_dir().join("stillmoves-no-such-folder");
        let (tell, asked) = std::sync::mpsc::channel();
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let (f, both) = (folder.clone(), Mutex::new((tell, wait)));
        *lock(&stillmoves_batch::ASKED) = Some(Arc::new(move |p: &Path| {
            if p == f {
                let b = lock(&both);
                let _ = b.0.send(());
                let _ = b.1.recv_timeout(Duration::from_secs(20));
            }
        }));
        let f = folder.clone();
        let t = std::thread::spawn(move || stillmoves_batch::dest::is_marked(&f));
        asked.recv_timeout(Duration::from_secs(20)).unwrap();
        stillmoves_batch::later(Duration::from_secs(3600));
        let all = ["working", "scanning", "opening", "leaving"].map(|s| waiting(s, false));
        let others = ["empty", "review", "stopped", "finished", "resume"];
        let none = others.map(|s| waiting(s, false).is_none());
        let import = waiting("finished", true);
        *lock(&stillmoves_batch::ASKED) = None;
        let _ = go.send(());
        assert!(!t.join().unwrap());
        for w in all.into_iter().chain([import]) {
            let w = w.expect("nothing is said");
            assert_eq!(w.folders, [shown(&folder)]);
            assert!((3600..3700).contains(&w.secs), "{}", w.secs);
        }
        assert_eq!(none, [true; 5]);
    }

    /// The window is closed while disks do not answer, and opened again. Only in a program of its own: nobody else may
    /// be at work then.
    #[test]
    #[ignore = "run by the test below"]
    fn the_window_is_closed() {
        use stillmoves_batch::{ASKED, dest, later, pick_up, put_down};
        let folder = std::env::temp_dir().join("stillmoves-no-such-folder");
        let long = Duration::from_secs(20);
        let (tell, asked) = channel();
        let (go, gate) = channel::<()>();
        let (f, both, t) = (folder.clone(), Mutex::new(gate), tell.clone());
        let t = Mutex::new(t);
        *lock(&ASKED) = Some(Arc::new(move |p: &Path| {
            if p == f {
                let _ = lock(&t).send(());
                let _ = lock(&both).recv_timeout(long);
            }
        }));
        let f = folder.clone();
        let opens = std::thread::spawn(move || {
            let _reads = reading();
            dest::is_marked(&f)
        });
        asked.recv_timeout(long).unwrap();
        // and somebody asks whether new files can go somewhere
        let (say, answer) = channel::<()>();
        let (answer, tell) = (Mutex::new(answer), Mutex::new(tell));
        let spots = Spots::new(move |a: &Ask| {
            let _ = lock(&tell).send(());
            let _ = lock(&answer).recv_timeout(long);
            Place {
                problem: None,
                ..Spots::new(|_| unreachable!()).view(a)
            }
        });
        let place = Ask {
            source: folder.clone(),
            base: None,
            roots: vec![folder.clone()],
            parent: Some(folder.clone()),
            pictures: None,
            suffix: "",
            beside: false,
        };
        let (tell, told) = channel();
        spots.send(&place, move || {
            let _ = tell.send(());
        });
        asked.recv_timeout(long).unwrap();

        assert!(put_down(Duration::ZERO));
        pick_up();
        later(Duration::from_secs(60));
        // the batch cannot be opened before that disk has answered: the page says so
        let w = waiting("opening", false).expect("nothing is said");
        assert_eq!(w.folders, [shown(&folder)]);
        // nothing else waits for it any more
        for s in ["working", "scanning", "leaving", "finished"] {
            assert!(waiting(s, false).is_none(), "{s}");
        }
        // what comes now was asked before the window was closed, and is not taken
        drop(say);
        assert!(told.recv_timeout(long).is_err(), "told of a late answer");
        assert_eq!(spots.view(&place).problem, Some("waiting"));
        assert!(spots.known(&place).is_none());
        drop(go);
        opens.join().unwrap();
        assert!(waiting("opening", false).is_none());
    }
    #[test]
    fn a_window_that_is_opened_again_says_what_it_waits_for() {
        in_a_program_of_its_own("the_window_is_closed");
    }

    /// Nothing begins in a place that is not as the page has said.
    #[test]
    fn work_only_begins_where_the_page_said() {
        let at = |to: &str, problem| {
            let ask = Ask {
                source: "/in".into(),
                base: None,
                roots: vec![],
                parent: None,
                pictures: None,
                suffix: "",
                beside: false,
            };
            Place {
                to: to.into(),
                problem,
                ..Spots::new(|_| unreachable!()).view(&ask)
            }
        };
        let seen = at("/a", None);
        assert_eq!(fits(&seen, &at("/a", None)), Ok(()));
        assert_eq!(fits(&seen, &at("/b", None)), Err("changed"));
        for (problem, says) in [
            ("waiting", "waiting"),
            ("crowded", "crowded"),
            ("away", "away"),
            ("denied", "place"),
            ("none", "place"),
        ] {
            assert_eq!(fits(&seen, &at("/a", Some(problem))), Err(says));
        }
    }

    /// Cleaning is tried again as long as the page says that something is left.
    #[test]
    fn what_is_left_elsewhere_is_tried_again() {
        let (j, _p) = crate::pages::left_elsewhere("again-left");
        let j = Arc::new(j);
        assert!(left_over(&Mutex::new(Stage::Resume(j.clone()))).is_none());
        // its place cannot be looked into
        assert!(j.sweep() && !j.half_files().is_empty());
        let finished = Mutex::new(Stage::Resume(j.clone()));
        assert!(Arc::ptr_eq(&left_over(&finished).unwrap(), &j));
        let leaving = Stage::Leaving(Box::new(Stage::Resume(j)));
        assert!(left_over(&Mutex::new(leaving)).is_none());
        assert!(left_over(&Mutex::new(Stage::Empty)).is_none());
    }

    /// Whoever looks at an original now fails if the window or the batch is locked. Counts how often.
    fn nothing_locked(stage: &Arc<Mutex<Stage>>) -> Arc<AtomicU64> {
        let looked = Arc::new(AtomicU64::new(0));
        let (s, n) = (stage.clone(), looked.clone());
        stillmoves_batch::LOOKING.set(Some(Box::new(move || {
            n.fetch_add(1, Ordering::SeqCst);
            let job = s.try_lock().expect("the window waits").job().cloned();
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || tx.send(job.unwrap().tally().total));
            let answer = rx.recv_timeout(Duration::from_secs(5));
            answer.expect("the batch waits");
        })));
        looked
    }
    fn missing(s: &Mutex<Stage>) -> (u64, Option<u64>) {
        let t = lock(s).job().unwrap().tally();
        (t.vanished, t.stay_by.get("back").copied())
    }

    /// The user puts a missing original back: the window finds out by itself, waits for nothing meanwhile, and moves
    /// nothing because of it.
    #[test]
    fn what_is_back_is_seen_while_nothing_waits() {
        for (k, last) in ["a.heic", "b.MOV"].into_iter().enumerate() {
            for stopped in [false, true] {
                let (s, p) = crate::pages::put_back_since(&format!("seen-{k}-{stopped}"), last);
                let job = s.job().unwrap().clone();
                let s = match stopped {
                    true => Stage::Stopped(job.clone(), Stop::Vanished),
                    false => s,
                };
                let files = p.originals();
                let stage = Arc::new(Mutex::new(s));
                assert_eq!(missing(&stage), (1, None));
                let told = AtomicU64::new(0);
                let changed = || {
                    told.fetch_add(1, Ordering::SeqCst);
                };

                // while the work goes on, what the user has read stays true
                let rests = std::mem::replace(&mut *lock(&stage), Stage::Working(job.clone()));
                assert!(!look_again(&stage, &changed) && missing(&stage) == (1, None));
                *lock(&stage) = rests;

                let looked = nothing_locked(&stage);
                assert!(look_again(&stage, &changed), "{last}");
                assert!(looked.load(Ordering::SeqCst) > 0);
                assert_eq!(
                    (missing(&stage), told.load(Ordering::SeqCst)),
                    ((0, Some(1)), 1)
                );
                let now = match &*lock(&stage) {
                    Stage::Stopped(_, s) => Some(*s),
                    Stage::Resume(_) => None,
                    s => panic!("{}", s.name()),
                };
                assert_eq!(now, stopped.then_some(Stop::Paused));
                assert!(!look_again(&stage, &changed), "said twice");
                assert_eq!(p.originals(), files);
                stillmoves_batch::LOOKING.set(None);
            }
        }
    }

    /// “Stop Here” and “Choose Others” look as well, and see it, too.
    #[test]
    fn leaving_looks_again_while_nothing_waits() {
        for here in [true, false] {
            let (s, p) = crate::pages::put_back_since(&format!("leave-{here}"), "b.MOV");
            let job = s.job().unwrap().clone();
            let files = p.originals();
            let stage = Arc::new(Mutex::new(s));
            let looked = nothing_locked(&stage);
            let bin = crate::pages::bin(&p);
            let fits = |s: &Stage| matches!(s, Stage::Resume(_));
            let next = |s: &Stage| {
                // nothing else can be done to it meanwhile
                assert!(busy(&lock(&stage)) && lock(&stage).name() == "leaving");
                match here {
                    true => halted(job.clone(), &bin),
                    false => left(s, &bin),
                }
            };
            assert!(leave_with(&stage, &|| {}, &fits, &next));
            assert!(looked.load(Ordering::SeqCst) > 0);
            let t = job.tally();
            assert_eq!((t.vanished, t.stay_by.get("back")), (0, Some(&1)));
            assert!(job.ended() && p.originals() == files);
            assert!(!leave_with(&stage, &|| {}, &fits, &next), "twice");
            stillmoves_batch::LOOKING.set(None);
        }
    }

    /// Two have looked at the same time: only the first one's word counts, as something may have happened since.
    #[test]
    fn what_was_seen_too_early_is_not_written_down() {
        let (s, _p) = crate::pages::put_back_since("early", "a.heic");
        let job = s.job().unwrap();
        let (first, second) = (job.look_again(), job.look_again());
        assert!(job.tell(first));
        assert!(!job.tell(second));
    }

    /// The work stops because an original is missing, and by then it is back.
    #[test]
    fn work_ends_with_what_is_true_then() {
        let (s, p) = crate::pages::put_back_since("rested", "a.heic");
        let job = s.job().unwrap();
        let end = rested(job, Stop::Vanished);
        assert!(matches!(end, Stage::Stopped(_, Stop::Paused)));
        assert_eq!(job.tally().stay_by.get("back"), Some(&1));
        assert!(p.originals().contains(&"a.heic".into()));
        let end = rested(job, Stop::DiskFull);
        assert!(matches!(end, Stage::Stopped(_, Stop::DiskFull)));
    }

    /// Two looks at once, and the one that began first ends last: what it saw is not true any more.
    #[test]
    fn an_earlier_look_does_not_undo_a_later_one() {
        let (s, p) = crate::pages::put_back_since("turns", "a.heic");
        let job = s.job().unwrap();
        let early = job.look_again();
        // the user takes it away once more; a later look finds nothing new, as it was missing before
        std::fs::remove_file(p.src.join("a.heic")).unwrap();
        assert!(!job.tell(job.look_again()));
        assert!(!job.tell(early));
        assert_eq!(missing(&Mutex::new(s)), (1, None));
    }

    /// Runs `last_time` beside this thread while the first look at an original waits for a word from here. Says what
    /// the window has meanwhile, lets `f` do something, and then how it ends. The other number: how often it was told.
    fn slow(dir: &Path, f: &dyn Fn(&Mutex<Stage>)) -> (Stage, u64) {
        let (stage, round, told) = (
            Mutex::new(begins(dir)),
            AtomicU64::new(0),
            AtomicU64::new(0),
        );
        let (reached, wait) = channel();
        let (go, gate) = channel::<()>();
        std::thread::scope(|s| {
            s.spawn(|| {
                stillmoves_batch::LOOKING.set(Some(Box::new(move || {
                    let _ = reached.send(());
                    // after the first word the other end is gone, and nothing waits any more
                    let _ = gate.recv_timeout(Duration::from_secs(20));
                })));
                let up = |n: &AtomicU64| {
                    n.fetch_add(1, Ordering::SeqCst);
                };
                last_time(dir, &stage, &|| up(&round), &|| up(&told));
            });
            wait.recv_timeout(Duration::from_secs(20)).unwrap();
            assert_eq!(told.load(Ordering::SeqCst), 1, "shown before it looks");
            f(&stage);
            drop(go);
        });
        (stage.into_inner().unwrap(), told.into_inner())
    }

    /// The disk of the originals does not answer: the window has the batch of last time all the same, as its notes
    /// say it is, and changes when the answer comes.
    #[test]
    fn the_window_does_not_wait_for_the_originals() {
        let (dir, _p) = crate::pages::put_back_unopened("slow-back", "b.MOV");
        assert!(matches!(begins(&dir), Stage::Opening));
        let (end, told) = slow(&dir, &|s| {
            assert!(matches!(&*s.try_lock().unwrap(), Stage::Resume(_)));
            assert_eq!(missing(s), (1, None));
        });
        assert!(matches!(end, Stage::Resume(_)));
        assert_eq!((missing(&Mutex::new(end)), told), ((0, Some(1)), 2));

        // how the last move ended is found out beside the window as well
        let (dir, _p) = crate::pages::cut_off("slow-cut", "a.heic");
        let cut = |s: &Mutex<Stage>| lock(s).job().unwrap().tally().cut;
        let (end, told) = slow(&dir, &|s| assert_eq!((cut(s), missing(s)), (1, (0, None))));
        let end = Mutex::new(end);
        assert_eq!((cut(&end), missing(&end), told), (0, (1, None), 2));
    }

    /// The user went on before the answer came: it is not taken any more.
    #[test]
    fn a_late_answer_changes_nothing_at_work() {
        let (dir, _p) = crate::pages::put_back_unopened("slow-late", "a.heic");
        let (end, told) = slow(&dir, &|s| {
            let mut g = lock(s);
            let j = g.job().unwrap().clone();
            *g = Stage::Working(j);
        });
        assert!(matches!(end, Stage::Working(_)));
        assert_eq!((missing(&Mutex::new(end)), told), ((1, None), 1));
    }

    /// The disk with the new files does not even let the batch be opened. A pipe that nobody writes to is as slow.
    #[cfg(unix)]
    #[test]
    fn the_window_does_not_wait_for_the_new_files() {
        let (dir, p) = crate::pages::put_back_unopened("slow-open", "a.heic");
        let book = p.out().join(".stillmoves-imported");
        let _ = std::fs::remove_file(&book);
        let made = std::process::Command::new("mkfifo").arg(&book).status();
        assert!(made.unwrap().success());
        let stage = Mutex::new(begins(&dir));
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                last_time(&dir, &stage, &|| {}, &|| {});
                done.store(true, Ordering::SeqCst);
            });
            std::thread::sleep(Duration::from_millis(300));
            assert!(matches!(&*stage.try_lock().unwrap(), Stage::Opening));
            assert!(!done.load(Ordering::SeqCst));
            // both ends, so that this does not wait either; then it is closed, and that is the end of the file
            let open = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&book);
            std::thread::sleep(Duration::from_millis(100));
            drop(open.unwrap());
        });
        assert!(matches!(&*lock(&stage), Stage::Resume(_)));
        let _ = std::fs::remove_file(&book);
        assert!(matches!(begins(&p.top.join("nothing")), Stage::Empty));
    }

    #[test]
    fn what_runs_beside_the_window_holds_nobody_up_and_runs_once() {
        let busy = Arc::new(AtomicBool::new(false));
        let (go, gate) = channel::<()>();
        let (tell, told) = channel();
        let end = tell.clone();
        beside(&busy, move || {
            let let_go = gate.recv_timeout(Duration::from_secs(5)).is_ok();
            let _ = end.send(let_go);
        });
        beside(&busy, move || {
            let _ = tell.send(false);
        });
        go.send(()).expect("it was waited for");
        assert_eq!(told.recv(), Ok(true));
        assert!(told.recv().is_err(), "the second one ran too");
        for _ in 0..500 {
            if !busy.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("busy for ever");
    }

    /// A click on a page that is out of date does nothing: its number is not the one of now.
    #[test]
    fn a_click_on_an_old_page_does_not_count() {
        let (stage, round) = (Mutex::new(Stage::Empty), AtomicU64::new(7));
        for (asked, counts) in [(6, false), (7, true), (8, false)] {
            assert_eq!(current(&stage, &round, asked).is_some(), counts, "{asked}");
        }
        // something was put back, and with that the page of before is an old one
        let (s, _p) = crate::pages::put_back_since("old-page", "a.heic");
        let stage = Mutex::new(s);
        let changed = || {
            round.fetch_add(1, Ordering::SeqCst);
        };
        assert!(look_again(&stage, &changed));
        assert!(current(&stage, &round, 7).is_none() && current(&stage, &round, 8).is_some());
    }

    #[test]
    fn the_notification_says_what_is_known() {
        assert_eq!([1, 2].map(all_done), ["1 张转好了。", "2 张都转好了。"]);
        let say = |k: &str| doubt(&[(k.to_string(), 1)].into(), "回收站").0;
        assert!(say("vanished").contains("不在原处"));
        assert!(say("altered").contains("不是原来那个"));
        let unseen = say("unseen");
        assert!(unseen.contains("看不到") && !unseen.contains("不是原来那个"));
    }

    /// Looking at new files and then not wanting them changes nothing, also not what is said of the old batch.
    #[test]
    fn a_batch_comes_back_as_it_was() {
        let dir = std::env::temp_dir().join(format!("stillmoves-{}-back", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("in")).unwrap();
        let end = scan(&[dir.join("in")], &Control::default(), &mut |_| {});
        let ScanEnd::Done(f) = end else {
            panic!("stopped")
        };
        let j = Job::create(&dir.join("state"), *f, &dir.join("in"), &dir.join("out"));
        let j = Arc::new(j.unwrap());
        for s in [Stop::Unnoted, Stop::DiskFull, Stop::Paused] {
            let now = back(aside(&Stage::Stopped(j.clone(), s)));
            assert!(matches!(now, Stage::Stopped(_, x) if x == s), "{s:?}");
        }
        let now = back(aside(&Stage::Resume(j.clone())));
        assert!(matches!(now, Stage::Stopped(_, Stop::Paused)));
        assert!(matches!(back(aside(&Stage::Finished(j))), Stage::Empty));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
