//! One program at a time, and how the next one gets its turn. The system may keep a program that has ended for up to
//! a minute, as long as a disk does not answer it. So the lock is not left to the system: what only reads gives it
//! away first, and never writes again.
use std::fs::File;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Held by the only program that writes the notes: two of them would spoil the journal.
pub struct Lock(Mutex<Option<File>>);

impl Lock {
    /// `None`: another one has it, and kept it for so long.
    pub fn take(dir: &Path, patience: Duration) -> std::io::Result<Option<Self>> {
        let f = File::create(dir.join("lock"))?;
        let began = Instant::now();
        while !matches!(fs4::fs_std::FileExt::try_lock_exclusive(&f), Ok(true)) {
            if began.elapsed() >= patience {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(Some(Self(Mutex::new(Some(f)))))
    }

    /// This program ends. Nothing in it writes any more, and the next one may begin. False if something is still
    /// being written after so long: then the system takes the lock away once all of this program is gone.
    pub fn give_away(&self, patience: Duration) -> bool {
        let mut f = crate::app::lock(&self.0);
        if f.is_some() && !stillmoves_batch::put_down(patience) {
            return false;
        }
        if let Some(f) = f.take() {
            let _ = fs4::fs_std::FileExt::unlock(&f);
        }
        true
    }
}

/// Why no window opens. True as well if the other program is a second copy that is in use.
pub fn still_there(chinese: bool) -> [&'static str; 2] {
    match chinese {
        true => [
            "照样上一次还没关完，稍等再打开。",
            "如果它的窗口还开着，用那个就行。",
        ],
        false => [
            "Still Moves has not finished closing from last time. Wait a moment, then open it again.",
            "If its window is still open, use that one.",
        ],
    }
}

/// Says so in a dialog of the system. Has to run on the main thread.
pub fn say_still_there(chinese: bool) {
    let [title, more] = still_there(chinese);
    #[cfg(target_os = "macos")]
    crate::mac::say(title, more, if chinese { "好" } else { "OK" });
    #[cfg(not(target_os = "macos"))]
    rfd::MessageDialog::new()
        .set_title(if chinese { "照样" } else { "Still Moves" })
        .set_description(format!("{title}\n{more}"))
        .set_level(rfd::MessageLevel::Info)
        .show();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Stage, reopened};
    use crate::pages::util::{play::*, samsung, tree};
    use std::path::PathBuf;
    use std::process::{Child, Command, Stdio};
    use stillmoves_batch::{Control, Job, LOOKING};

    const TOP: &str = "STILLMOVES_LEAVING_TOP";
    const STATE: &str = "STILLMOVES_LEAVING_STATE";
    const WHAT: &str = "STILLMOVES_LEAVING_WHAT";
    const SHORT: Duration = Duration::from_millis(300);

    fn until(f: &Path) {
        let began = Instant::now();
        while !f.exists() {
            assert!(began.elapsed() < Duration::from_secs(60), "{f:?}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn place(top: PathBuf) -> std::mem::ManuallyDrop<Place> {
        let src = top.join("in");
        // it belongs to the test
        std::mem::ManuallyDrop::new(Place { top, src })
    }

    /// The old program. Its window is closed while a disk does not answer, and it stays in memory until that does.
    #[test]
    #[ignore = "run by the tests below"]
    fn the_old_program() {
        let p = place(
            std::env::var_os(TOP)
                .expect("only for the tests below")
                .into(),
        );
        let state = PathBuf::from(std::env::var_os(STATE).unwrap());
        let what = std::env::var(WHAT).unwrap();
        let sign = |n: &str| p.top.join(n);
        let mine = Lock::take(&state, Duration::ZERO).unwrap().unwrap();
        // opened before the disk went silent, as in a window that was in use
        let before = Job::open(&state).unwrap().unwrap();
        let (reached, go) = (sign("reached"), sign("answers"));
        let stand = move || {
            std::fs::write(&reached, "").unwrap();
            until(&go);
        };
        let notes = state.clone();
        let t = match &*what {
            "reads" => std::thread::spawn(move || {
                LOOKING.set(Some(Box::new(stand)));
                // finds out how the last move ended, and would write that down
                drop(reopened(&notes));
            }),
            "moves" => {
                let mut bin = Bin::new(&p);
                bin.before = Some(Box::new(move |_| stand()));
                std::thread::spawn(move || {
                    let j = Job::open(&notes).unwrap().unwrap();
                    work(&j, &Shelf::default(), &bin);
                })
            }
            _ => panic!("{what}"),
        };
        until(&sign("reached"));
        let gave = mine.give_away(SHORT);
        std::fs::write(sign(if gave { "gave" } else { "kept" }), "").unwrap();
        t.join().unwrap();
        if gave {
            // whatever else still comes: all of it is refused
            assert!(before.take().is_err() && before.hold(true).is_err());
            let bin = Bin::new(&p);
            work(&before, &Shelf::default(), &bin);
            before.run(&Control::default(), &mut |_| {});
            let _ = before.clear_out();
            before.tidy();
            crate::settings::Settings::default().save(&state);
            let new = Job::begin_with(&state, p.look(), &p.src, &p.out(), trash());
            assert!(new.is_err());
            before.forget();
            assert!(bin.names().is_empty());
        }
        std::fs::write(sign("done"), "").unwrap();
    }

    fn old_program(p: &Place, state: &Path, what: &str) -> Child {
        let c = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "leaving::tests::the_old_program", "--ignored"])
            .env(TOP, &p.top)
            .env(STATE, state)
            .env(WHAT, what)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        until(&p.top.join("reached"));
        c
    }

    /// It only read: the next one opens at once, and nothing the old one does later reaches the disk.
    #[test]
    fn who_only_reads_makes_room_and_never_writes_again() {
        let (dir, p) = crate::pages::cut_off("leaving-reads", "a.heic");
        let mut old = old_program(&p, &dir, "reads");
        until(&p.top.join("gave"));
        assert!(old.try_wait().unwrap().is_none(), "still in memory");
        let next = Lock::take(&dir, Duration::ZERO).unwrap();
        assert!(next.is_some(), "the next one waits for the old one");
        // the next one works, and its notes grow
        let Stage::Resume(j) = reopened(&dir) else {
            panic!()
        };
        j.hold(true).unwrap();
        drop(j);
        let all = || {
            let mut t = tree(&p.top);
            t.retain(|k, _| {
                !["reached", "gave", "answers", "done"]
                    .iter()
                    .any(|n| k.ends_with(n))
            });
            t
        };
        let before = all();
        std::fs::write(p.top.join("answers"), "").unwrap();
        assert!(old.wait().unwrap().success());
        assert!(p.top.join("done").exists());
        assert!(before == all(), "the old one wrote");
        assert!(matches!(Job::open(&dir), Ok(Some(j)) if j.closed()));
    }

    /// It moves an original: that is finished and noted first, and until then nobody else gets at the notes.
    #[test]
    fn who_writes_keeps_the_lock() {
        let p = Place::new("leaving-moves");
        p.put("a.heic", &samsung(1));
        drop(p.job(trash()));
        let mut old = old_program(&p, &p.state(), "moves");
        until(&p.top.join("kept"));
        assert!(Lock::take(&p.state(), SHORT).unwrap().is_none());
        std::fs::write(p.top.join("answers"), "").unwrap();
        // and it is free as soon as the old one is gone
        assert!(old.wait().unwrap().success());
        assert!(Lock::take(&p.state(), Duration::ZERO).unwrap().is_some());
        let t = Job::open(&p.state()).unwrap().unwrap().tally();
        assert_eq!((t.moved, t.cut, t.to_move), (1, 0, 0));
    }

    #[test]
    fn it_says_why_no_window_opens() {
        let [zh, en] = [true, false].map(|c| still_there(c).join(" "));
        assert!(zh.contains("上一次还没关完，稍等再打开") && zh.contains("窗口还开着"));
        assert!(
            en.contains("not finished closing from last time")
                && en.contains("window is still open")
        );
    }
}
