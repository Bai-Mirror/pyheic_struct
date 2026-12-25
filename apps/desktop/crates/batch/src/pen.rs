//! Who may write. When the program ends while a disk does not answer, the system may keep it for another minute, and
//! until then nobody could open it again. So it gives its notes away before it ends, for the next one to use. From
//! then on it must not write, delete or move anything, whatever a thread that still waits for that disk does later.
//! A Mac does not open a program that hangs in its end. There it waits without a window instead, and may be [used
//! again](pick_up); but not by a thread that was waiting: what that one finds is out of date.
use crate::lock;
use std::cell::Cell;
use std::io::{Error, ErrorKind, Result};
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct State {
    /// How many are at it.
    writing: usize,
    over: bool,
    /// How many wait for a disk, or may do so.
    reading: usize,
    /// How often the pens were put down.
    turn: u64,
}
static STATE: Mutex<State> = Mutex::new(State {
    writing: 0,
    over: false,
    reading: 0,
    turn: 0,
});
thread_local! {
    /// The turn in which this thread began to read.
    static SINCE: Cell<Option<u64>> = const { Cell::new(None) };
}

/// As long as this lives, a disk is asked, and that may take long.
#[must_use]
pub struct Reading {
    first: bool,
    /// It is about this thread.
    _here: std::marker::PhantomData<*const ()>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        lock(&STATE).reading -= 1;
        if self.first {
            SINCE.set(None);
        }
    }
}

/// For everything outside of a conversion that looks at a disk.
pub fn reading() -> Reading {
    let mut s = lock(&STATE);
    s.reading += 1;
    let first = SINCE.get().is_none();
    if first {
        SINCE.set(Some(s.turn));
    }
    Reading {
        first,
        _here: std::marker::PhantomData,
    }
}
fn late(s: &State) -> bool {
    SINCE.get().is_some_and(|t| t != s.turn)
}

/// The pens were put down since this thread began to read. Nobody waits for it any more.
pub fn stale() -> bool {
    late(&lock(&STATE))
}

/// How often everything was given up that still waited for a disk.
pub(crate) fn turn() -> u64 {
    lock(&STATE).turn
}
/// The same when this thread began to read.
pub(crate) fn mine() -> u64 {
    SINCE.get().unwrap_or_else(turn)
}

/// How many read, and how many write.
pub fn at_it() -> (usize, usize) {
    let s = lock(&STATE);
    (s.reading, s.writing)
}

/// The program is used again after all. Who was reading before stays without a pen.
pub fn pick_up() {
    lock(&STATE).over = false;
}

/// As long as this lives, something is being written, or what belongs together is not complete.
#[must_use]
pub struct Pen(());

impl Drop for Pen {
    fn drop(&mut self) {
        lock(&STATE).writing -= 1;
    }
}

/// Everybody who changes a file has to ask first. May be asked again by who has one already.
pub fn pen() -> Result<Pen> {
    let mut s = lock(&STATE);
    if s.over || late(&s) {
        return Err(Error::new(ErrorKind::PermissionDenied, "the program ends"));
    }
    s.writing += 1;
    Ok(Pen(()))
}

/// Nobody in this program gets a pen any more. False if somebody still writes after so long: then nothing changes.
pub fn put_down(patience: Duration) -> bool {
    let began = Instant::now();
    loop {
        {
            let mut s = lock(&STATE);
            if s.writing == 0 {
                if !s.over {
                    s.turn += 1;
                }
                s.over = true;
                return true;
            }
        }
        if began.elapsed() >= patience {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    /// Every function that changes a file asks first, or is only called by one that has.
    #[test]
    fn nobody_writes_without_asking() {
        let below = [
            // of `Job::run`
            "fn attempt(",
            "fn finish(",
            "fn same_time(",
            // of `Job::moves`
            "fn put_back(",
            // only reads
            "fn old(",
        ];
        let calls = [
            "File::create",
            "OpenOptions::new",
            "fs::rename",
            "fs::remove",
            "fs::create_dir",
            "fs::write",
            ".set_len(",
            ".set_times(",
            "remove_leftovers",
        ];
        let mut asks = Vec::new();
        for file in [
            include_str!("after.rs"),
            include_str!("books.rs"),
            include_str!("dest.rs"),
            include_str!("disk.rs"),
            include_str!("halves.rs"),
            include_str!("job.rs"),
            include_str!("reach.rs"),
            include_str!("run.rs"),
            include_str!("save.rs"),
            include_str!("scan.rs"),
        ] {
            let code = file.split("#[cfg(test)]\nmod tests").next().unwrap();
            for part in code
                .split("\n    fn ")
                .flat_map(|p| p.split("\nfn "))
                .flat_map(|p| p.split(" fn "))
            {
                if calls.iter().any(|c| part.contains(c)) {
                    let name = format!("fn {}", part.lines().next().unwrap());
                    if !below.iter().any(|b| name.starts_with(b)) {
                        assert!(part.contains("pen()"), "{name}");
                        asks.push(name);
                    }
                }
            }
        }
        assert!(asks.len() > 7, "{asks:?}");
    }
}
