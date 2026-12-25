//! A trash, a Photos library and folders to play with. Nothing real is ever touched.
use super::*;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use stillmoves_batch::*;

pub type Hook = Box<dyn Fn(&Path) + Sync + Send>;

/// A folder that plays the trash.
pub struct Bin {
    pub dir: PathBuf,
    pub none: bool,
    /// So many bytes fit; more is not taken.
    pub limit: u64,
    pub off: bool,
    /// The paths of files with this ending are too long.
    pub long: &'static str,
    /// The file is gone for good, whatever the answer is.
    pub eats: &'static str,
    /// Says where files went, as macOS does.
    pub tells: bool,
    /// Refuses files with this ending.
    pub refuses: &'static str,
    pub says: &'static str,
    /// Just before a file goes, and just after.
    pub before: Option<Hook>,
    pub after: Option<Hook>,
    pub asked: Option<Hook>,
    pub got: Mutex<Vec<PathBuf>>,
    /// How many times it was told that files are about to be moved.
    pub begun: AtomicU32,
}
impl Bin {
    pub fn new(p: &Place) -> Self {
        let dir = p.top.join("trash");
        fs::create_dir_all(&dir).unwrap();
        Self {
            dir,
            none: false,
            limit: u64::MAX,
            off: false,
            long: "-",
            eats: "-",
            tells: true,
            refuses: "-",
            says: "no",
            before: None,
            after: None,
            asked: None,
            got: Mutex::default(),
            begun: AtomicU32::new(0),
        }
    }
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self.got.lock().unwrap().iter().map(|p| name(p)).collect();
        v.sort();
        v
    }
}
impl Bin {
    pub fn has(&self, f: &Path) -> bool {
        if let Some(h) = &self.asked {
            h(f);
        }
        !self.none
    }
}
impl Trash for Bin {
    fn begin(&self) {
        self.begun.fetch_add(1, Ordering::SeqCst);
    }
    fn room(&self, files: &[&Path]) -> Room {
        assert_ne!(self.begun.load(Ordering::SeqCst), 0, "asked too early");
        assert!(
            !files.is_empty(),
            "about nothing, Windows says that there is no bin"
        );
        if !files.iter().all(|f| self.has(f)) {
            return Room::None;
        }
        if files.iter().any(|f| name(f).ends_with(self.long)) {
            return Room::Long;
        }
        if self.off {
            return Room::Off;
        }
        let size = |p: &Path| fs::metadata(p).map_or(0, |m| m.len());
        let used = fs::read_dir(&self.dir).unwrap();
        let used: u64 = used.map(|f| size(&f.unwrap().path())).sum();
        match used + files.iter().map(|f| size(f)).sum::<u64>() <= self.limit {
            true => Room::Yes,
            false => Room::Full,
        }
    }
    fn put(&self, f: &Path) -> Result<Option<PathBuf>, String> {
        assert!(
            f.starts_with(self.dir.parent().unwrap().join("in")),
            "{f:?}"
        );
        if let Some(h) = &self.before {
            h(f);
        }
        if f.to_string_lossy().ends_with(self.refuses) {
            return Err(self.says.into());
        }
        if f.to_string_lossy().ends_with(self.eats) {
            fs::remove_file(f).unwrap();
            return match self.tells {
                true => Ok(Some(self.dir.join("not there"))),
                false => Err("0x80004005".into()),
            };
        }
        let to = self
            .dir
            .join(format!("{} {}", self.got.lock().unwrap().len(), name(f)));
        fs::rename(f, &to).unwrap();
        self.got.lock().unwrap().push(f.into());
        if let Some(h) = &self.after {
            h(f);
        }
        Ok(self.tells.then_some(to))
    }
}

/// A list that plays Photos.
#[derive(Default)]
pub struct Shelf {
    pub closed: AtomicBool,
    pub refuses: &'static str,
    pub during: Option<Hook>,
    pub got: Mutex<Vec<(String, Option<String>)>>,
}
impl Shelf {
    pub fn names(&self) -> Vec<String> {
        let mut v: Vec<String> = self
            .got
            .lock()
            .unwrap()
            .iter()
            .map(|x| x.0.clone())
            .collect();
        v.sort();
        v
    }
}
impl Photos for Shelf {
    fn allowed(&self, _: bool) -> bool {
        !self.closed.load(Ordering::SeqCst)
    }
    fn add(&self, photo: &Path, movie: &Path, album: Option<&str>) -> Result<(), String> {
        assert!(photo.is_file() && movie.is_file());
        assert_eq!(photo.file_stem(), movie.file_stem());
        if let Some(h) = &self.during {
            h(photo);
        }
        if !self.refuses.is_empty() && name(photo).starts_with(self.refuses) {
            return Err("PHPhotosErrorDomain 3302".into());
        }
        let l = (name(photo), album.map(String::from));
        self.got.lock().unwrap().push(l);
        Ok(())
    }
}

pub fn name(p: &Path) -> String {
    p.file_name().unwrap().to_string_lossy().into_owned()
}

pub struct Place {
    /// Hooks that are set after this one was made are about files in here, see [`hook`].
    pub top: PathBuf,
    pub src: PathBuf,
}
impl Place {
    pub fn new(n: &str) -> Self {
        let top = temp(&format!("f-{n}"));
        let src = top.join("in");
        fs::create_dir(&src).unwrap();
        HERE.set(Some(top.clone()));
        Self { top, src }
    }
    pub fn put(&self, name: &str, d: &[u8]) -> PathBuf {
        let p = self.src.join(name);
        write(&p, d);
        p
    }
    pub fn out(&self) -> PathBuf {
        self.top.join("in (converted)")
    }
    pub fn state(&self) -> PathBuf {
        self.top.join("state")
    }
    pub fn look(&self) -> Found {
        look(std::slice::from_ref(&self.src))
    }
    pub fn job(&self, plan: Plan) -> Job {
        let f = self.look();
        let source = f.source();
        Job::begin_with(&self.state(), f, &source, &self.out(), plan).unwrap()
    }
    /// Files the user sees, below `at`.
    pub fn files(&self, at: &Path) -> Vec<String> {
        if !at.exists() {
            return vec![];
        }
        let mut v: Vec<String> = tree(at)
            .keys()
            .filter(|p| at.join(p).is_file())
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .filter(|p| !p.starts_with(".stillmoves"))
            .collect();
        v.sort();
        v
    }
    pub fn originals(&self) -> Vec<String> {
        self.files(&self.src)
    }
    /// What a killed program would find: the notes as they are now, and the files as they are later.
    pub fn freeze(&self) -> Hook {
        let (from, to) = (self.state(), self.top.join("frozen"));
        Box::new(move |_| {
            // the first time only
            if !to.exists() {
                fs::create_dir(&to).unwrap();
                for f in ["batch.jsonl", "imported.txt"] {
                    let _ = fs::copy(from.join(f), to.join(f));
                }
            }
        })
    }
    pub fn thawed(&self) -> Job {
        Job::open(&self.top.join("frozen")).unwrap().unwrap()
    }
}
impl Place {
    /// May anybody look into the folder of the originals? Says what it was before.
    #[cfg(unix)]
    pub fn shut(&self, yes: bool) -> bool {
        use std::os::unix::fs::PermissionsExt;
        let Ok(m) = fs::metadata(&self.src) else {
            return false;
        };
        let mode = if yes { 0 } else { 0o755 };
        fs::set_permissions(&self.src, fs::Permissions::from_mode(mode)).unwrap();
        m.permissions().mode() & 0o777 == 0
    }
    #[cfg(not(unix))]
    pub fn shut(&self, _: bool) -> bool {
        false
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        self.shut(false);
        let _ = fs::remove_dir_all(&self.top);
    }
}

type Player = std::sync::Arc<dyn Fn(&str, &Path) -> Play + Send + Sync>;
static PLAYERS: Mutex<Vec<(PathBuf, Player)>> = Mutex::new(vec![]);
thread_local! {
    static HERE: std::cell::RefCell<Option<PathBuf>> = const { std::cell::RefCell::new(None) };
}
fn here() -> PathBuf {
    HERE.with_borrow(|t| t.clone().unwrap_or_default())
}
/// What the system says to questions about the last place that this test has made. Other tests go on meanwhile.
pub fn hook(f: impl Fn(&str, &Path) -> Play + Send + Sync + 'static) {
    UNSYNCED.store(true, Ordering::Relaxed);
    let top = here();
    let mut all = PLAYERS.lock().unwrap();
    all.retain(|x| x.0 != top);
    all.push((top, std::sync::Arc::new(f)));
    drop(all);
    *PLAYED.lock().unwrap() = Some(std::sync::Arc::new(|what: &str, p: &Path| {
        let all = PLAYERS.lock().unwrap();
        let f = all.iter().find(|x| p.starts_with(&x.0));
        let f = f.map(|x| x.1.clone());
        drop(all);
        f.map_or(Play::Go, |f| f(what, p))
    }));
}
/// Real disks again, also after a test has failed.
pub fn unhook() {
    let top = here();
    let mut all = PLAYERS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|x| x.0 != top);
}
/// These folders there are on disks of their own.
pub fn apart(folders: Vec<PathBuf>) {
    let top = here();
    let mut all = DISKS.lock().unwrap_or_else(|e| e.into_inner());
    all.retain(|d| !d.starts_with(&top));
    all.extend(folders);
}
/// Only one at a time cleans old folders, and whoever comes second does nothing.
pub fn sweeping() -> std::sync::MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn look(roots: &[PathBuf]) -> Found {
    match scan(roots, &Control::default(), &mut |_| {}) {
        ScanEnd::Done(f) => *f,
        ScanEnd::Stopped => panic!("stopped"),
    }
}
pub fn work(j: &Job, photos: &Shelf, bin: &Bin) -> Stop {
    j.work(&Control::default(), photos, bin, &mut |_, _| {})
}
pub fn all() -> Filter {
    Filter::default()
}
pub fn why(j: &Job) -> BTreeMap<String, String> {
    let p = j.stays(&all(), 0, 1000);
    p.rows.into_iter().map(|r| (r.name, r.why)).collect()
}
pub fn trash() -> Plan {
    Plan {
        trash: true,
        ..Plan::default()
    }
}
pub fn beside() -> Plan {
    Plan {
        place: Where::Beside,
        suffix: "-照样".into(),
        ..Plan::default()
    }
}
pub fn library() -> Plan {
    Plan {
        place: Where::Library,
        album: Some("照样".into()),
        ..Plan::default()
    }
}
/// Photo and movie of one Live Photo.
pub fn live(p: &Place, stem: &str, n: u32) {
    p.put(&format!("{stem}.HEIC"), &still(n));
    p.put(&format!("{stem}.MOV"), &movie(n));
}
/// Two photos with one movie. `lossy`: something that matters is lost as well.
pub fn sharing(p: &Place, stem: &str, n: u32, lossy: bool) {
    let mut twin = still(n);
    twin.extend([0, 0, 0, 8, b'f', b'r', b'e', b'e']);
    p.put(&format!("{stem}1.HEIC"), &still(n));
    p.put(&format!("{stem}2.HEIC"), &twin);
    let c = Clip {
        id: Some(uuid(n)),
        keys: if lossy { vec!["zzzz"] } else { vec![] },
        ..Clip::default()
    };
    p.put(&format!("{stem}1.MOV"), &c.build());
}
/// Loses a sound recording, which matters.
pub fn lossy(n: u32) -> Vec<u8> {
    samsung_jpeg(n, &[(0x0100, "SoundShot_Meta_Info", b"sound")])
}

/// The movie goes, and when it is the photo's turn, `then` happens, the trash is emptied and the photo is refused.
pub fn tear(p: &Place, photo: &'static str, then: Option<Hook>) -> Bin {
    let mut bin = Bin::new(p);
    let dir = bin.dir.clone();
    bin.before = Some(Box::new(move |f| {
        if name(f) == photo {
            if let Some(h) = &then {
                h(f);
            }
            fs::remove_dir_all(&dir).unwrap();
            fs::create_dir_all(&dir).unwrap();
        }
    }));
    bin.refuses = photo;
    bin
}
