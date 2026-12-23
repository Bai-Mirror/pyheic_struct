//! How full a bin is, without asking Windows before every single file: it looks at everything in the bin to
//! answer, which takes longer the more is in there.
//!
//! So what this program has moved since the last answer is added to that answer. This is only believed while there
//! is plenty of room, for a short while and for a few files. It never makes the answer "full": then, or if it
//! gets close, or if anything went wrong, Windows is asked. Only numbers here, so that it can be tested
//! everywhere.
use crate::Room;
use crate::rules::{EACH, Rules};
use std::time::{Duration, Instant};

const GIB: u64 = 1 << 30;
/// Others may put something in there meanwhile, so Windows is asked again after so long or so many files. This
/// begins with the answer and not with the question: with a very full bin the question alone takes seconds, and
/// what it says would be too old before it could be used once.
const LONG: Duration = Duration::from_secs(2);
const MANY: u32 = 100;
/// Windows may have counted at any moment since it was asked. So what is believed is never older than this and
/// [`LONG`] together, twelve seconds, and in these others would have to put in more than what is kept free, 1 GiB
/// or a tenth of the bin. An answer that took longer is good for the one question only.
const SLOW: Duration = Duration::from_secs(10);

struct Known {
    /// What was in there, and what has gone there since.
    used: u64,
    files: u32,
    /// When the answer came.
    when: Instant,
}

/// What is known about one bin.
#[derive(Default)]
pub struct Count(Option<Known>);

impl Count {
    /// Would these files fit? `most` as in [`Rules::room`]; `clock` says what time it is; `ask` asks Windows how
    /// much is in there, and has nothing to say if there is no bin.
    pub fn room(
        &mut self,
        rules: &Rules,
        most: u64,
        files: &[u64],
        clock: impl Fn() -> Instant,
        ask: impl FnOnce() -> Option<u64>,
    ) -> Room {
        let began = clock();
        if let Some(used) = self.plenty(rules.cap().min(most), files, began) {
            return rules.room(used, files, most);
        }
        self.0 = None;
        let Some(used) = ask() else {
            return Room::None;
        };
        let when = clock();
        let took = when.checked_duration_since(began);
        self.0 = took.filter(|t| *t <= SLOW).map(|_| Known {
            used,
            files: 0,
            when,
        });
        rules.room(used, files, most)
    }

    /// What must be in there by now, if that is certain enough and leaves plenty of room.
    fn plenty(&self, cap: u64, files: &[u64], now: Instant) -> Option<u64> {
        let k = self.0.as_ref()?;
        let fresh = now.checked_duration_since(k.when)? < LONG && k.files < MANY;
        let all = files.iter().try_fold(k.used, |a, b| a.checked_add(*b))?;
        let free = (cap / 10).max(GIB);
        (fresh && all.checked_add(free)? <= cap).then_some(k.used)
    }

    /// This program has moved a file there.
    pub fn moved(&mut self, size: u64) {
        if let Some(k) = &mut self.0 {
            k.used = k.used.saturating_add(size).saturating_add(EACH);
            k.files = k.files.saturating_add(1);
        }
    }

    /// Something went wrong, or a new batch begins: the next answer comes from Windows.
    pub fn forget(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::cases;
    const MIB: u64 = 1 << 20;

    fn rules(cap: u64) -> Rules {
        Rules {
            cap: Some((cap / MIB) as u32),
            disk: 1000 * GIB,
            ..Rules::default()
        }
    }

    /// A bin that counts how often it is asked, and a clock.
    struct Real {
        count: Count,
        used: u64,
        asked: u32,
        now: Instant,
        /// How long Windows takes to answer. It has counted at the very beginning.
        slow: Duration,
        /// How many bytes others put in there every millisecond.
        others: u64,
    }
    impl Real {
        fn new(used: u64) -> Self {
            Self {
                count: Count::default(),
                used,
                asked: 0,
                now: Instant::now(),
                slow: Duration::ZERO,
                others: 0,
            }
        }
        fn room(&mut self, r: &Rules, files: &[u64]) -> Room {
            self.room_below(r, u64::MAX, files)
        }
        fn room_below(&mut self, r: &Rules, most: u64, files: &[u64]) -> Room {
            let (used, asked) = (self.used, &mut self.asked);
            let (now, slow) = (std::cell::Cell::new(self.now), self.slow);
            let room = self.count.room(
                r,
                most,
                files,
                || now.get(),
                || {
                    *asked += 1;
                    now.set(now.get() + slow);
                    Some(used)
                },
            );
            self.passes(now.get() - self.now);
            room
        }
        /// Time goes by, and others are not idle.
        fn passes(&mut self, t: Duration) {
            self.now += t;
            self.used += self.others * t.as_millis() as u64;
        }
        fn moved(&mut self, size: u64) {
            self.used += size;
            self.count.moved(size);
        }
    }

    #[test]
    fn with_plenty_of_room_it_is_asked_once() {
        let (r, mut b) = (rules(50 * GIB), Real::new(5 * GIB));
        for _ in 0..MANY {
            // the pair first, then each of the two
            assert_eq!(b.room(&r, &[4 * MIB, 2 * MIB]), Room::Yes);
            assert_eq!(b.room(&r, &[4 * MIB]), Room::Yes);
        }
        assert_eq!(b.asked, 1);
        // switched off meanwhile: that is looked at every time
        let off = Rules { off: true, ..r };
        assert_eq!((b.room(&off, &[MIB]), b.asked), (Room::Off, 1));
    }

    #[test]
    fn close_to_the_limit_it_is_asked_every_time() {
        // a tenth of 50 is more than 1, so 45 is where it ends
        let r = rules(50 * GIB);
        let mut b = Real::new(45 * GIB - 8 * MIB);
        assert_eq!(b.room(&r, &[8 * MIB]), Room::Yes);
        assert_eq!((b.room(&r, &[8 * MIB]), b.asked), (Room::Yes, 1));
        assert_eq!((b.room(&r, &[8 * MIB + 1]), b.asked), (Room::Yes, 2));
        b.moved(8 * MIB);
        for n in 3..6 {
            assert_eq!((b.room(&r, &[1]), b.asked), (Room::Yes, n));
        }
        // a small bin: 1 GiB stays free, not a tenth
        let r = rules(4 * GIB);
        let mut b = Real::new(3 * GIB);
        assert_eq!((b.room(&r, &[0]), b.asked), (Room::Yes, 1));
        assert_eq!((b.room(&r, &[0]), b.asked), (Room::Yes, 1));
        assert_eq!((b.room(&r, &[1]), b.asked), (Room::Yes, 2));
        // and one that is smaller than that never goes by what it remembers
        let r = rules(GIB / 2);
        let mut b = Real::new(0);
        for n in 1..4 {
            assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, n));
        }
    }

    /// It was emptied: what is remembered says that it is full, and that is not believed.
    #[test]
    fn only_windows_says_that_it_is_full() {
        let (r, mut b) = (rules(50 * GIB), Real::new(49 * GIB));
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Full, 1));
        b.used = 0;
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 2));
    }

    #[test]
    fn old_answers_do_not_count() {
        let (r, mut b) = (rules(50 * GIB), Real::new(0));
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 1));
        b.now += LONG - Duration::from_millis(1);
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 1));
        b.now += Duration::from_millis(1);
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 2));
        // a clock that goes backwards
        b.now -= Duration::from_secs(1);
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 3));
        for _ in 1..MANY {
            b.moved(MIB);
        }
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 3));
        b.moved(MIB);
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 4));
        // something went wrong
        b.count.forget();
        b.moved(MIB);
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 5));
        // the disk has gone, and it is not taken for one that was there
        let none = b.count.room(&r, u64::MAX, &[MIB], || b.now + LONG, || None);
        assert_eq!(none, Room::None);
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 6));
    }

    /// Another program fills the bin while this one moves files: nothing is pushed out as long as that program
    /// needs more than two seconds for what is kept free.
    #[test]
    fn others_may_use_it_too() {
        for cap in [4 * GIB, 50 * GIB] {
            let (r, mut b) = (rules(cap), Real::new(0));
            let free = (cap / 10).max(GIB);
            let mut moved = 0;
            loop {
                b.now += Duration::from_millis(100);
                b.used += free / 101;
                match b.room(&r, &[8 * MIB]) {
                    Room::Yes => b.moved(8 * MIB),
                    other => break assert_eq!(other, Room::Full),
                }
                moved += 1;
                assert!(b.used <= cap, "{} of {cap} after {moved}", b.used);
            }
            assert!(b.asked > 2 && b.used > cap - free, "{} {}", b.asked, b.used);
        }
    }

    /// A photo and its movie forty times, a tenth of a second each. Windows is asked when an answer is two seconds
    /// old, however long it took to come; but if that was too long, it is asked about everything again.
    #[test]
    fn slow_answers_help_as_long_as_they_are_not_too_old() {
        // each time about both together, and then about each of them
        for (ms, asked) in [
            (0, 2),
            (100, 2),
            (1900, 2),
            (3000, 2),
            (9000, 2),
            (10_000, 2),
        ]
        .into_iter()
        .chain([(10_001, 120), (11_000, 120)])
        {
            let (r, mut b) = (rules(50 * GIB), Real::new(5 * GIB));
            b.slow = Duration::from_millis(ms);
            for _ in 0..40 {
                assert_eq!(b.room(&r, &[4 * MIB, 2 * MIB]), Room::Yes);
                for size in [4 * MIB, 2 * MIB] {
                    assert_eq!(b.room(&r, &[size]), Room::Yes);
                    b.passes(Duration::from_millis(50));
                    b.moved(size);
                }
            }
            assert_eq!(b.asked, asked, "{ms} ms");
        }
        // a clock that goes backwards while Windows is asked
        let (r, mut b) = (rules(50 * GIB), Real::new(0));
        let ticks = std::cell::Cell::new(b.now + LONG);
        let clock = || ticks.replace(b.now);
        assert_eq!(
            b.count.room(&r, u64::MAX, &[MIB], clock, || Some(0)),
            Room::Yes
        );
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 1));
    }

    /// Others fill the bin while Windows is asked and while its answer is used, as fast as they can without needing
    /// more than what is kept free. Wherever this program does not ask, there really is room.
    #[test]
    fn others_may_use_it_while_windows_is_asked() {
        for cap in [4 * GIB, 50 * GIB] {
            for ms in [100, 1900, 3000, 9000, 10_000] {
                let mut trusted = 0;
                // it matters how full the bin is when an answer comes
                for part in 0..200 {
                    let (r, mut b) = (rules(cap), Real::new(cap / 200 * part));
                    b.slow = Duration::from_millis(ms);
                    let free = (cap / 10).max(GIB);
                    b.others = free / (ms + LONG.as_millis() as u64);
                    loop {
                        let asked = b.asked;
                        if b.room(&r, &[8 * MIB]) != Room::Yes {
                            break;
                        }
                        if b.asked == asked {
                            trusted += 1;
                            assert!(b.used + 8 * MIB <= cap, "{} of {cap}, {ms} ms", b.used);
                        }
                        b.moved(8 * MIB);
                        b.passes(Duration::from_millis(50));
                    }
                }
                assert!(trusted > 1000, "{trusted} {cap} {ms}");
            }
        }
    }

    /// The numbers that are tried with a real bin: there it has to be asked once in a while only.
    #[test]
    fn the_large_disk_of_the_build_machine_has_plenty_of_room() {
        for disk in [cases::LARGE_MIB - 1024, cases::LARGE_MIB] {
            let r = Rules {
                cap: Some(cases::LARGE_CAP),
                disk: disk * MIB,
                ..Rules::default()
            };
            let mut b = Real::new(0);
            for _ in 0..cases::PAIRS {
                assert_eq!(b.room(&r, &cases::PAIR.map(|m| m * MIB)), Room::Yes);
                for m in cases::PAIR {
                    assert_eq!(b.room(&r, &[m * MIB]), Room::Yes);
                    b.moved(m * MIB);
                }
            }
            assert_eq!(b.asked, 1);
        }
    }

    #[test]
    fn a_limit_that_shrinks_counts_at_once() {
        let mut b = Real::new(5 * GIB);
        assert_eq!(b.room(&rules(50 * GIB), &[MIB]), Room::Yes);
        assert_eq!(b.room(&rules(5 * GIB), &[MIB]), Room::Full);
        assert_eq!(b.asked, 2);
        // the smallest that was seen since the program started
        let r = rules(50 * GIB);
        assert_eq!((b.room(&r, &[MIB]), b.asked), (Room::Yes, 2));
        assert_eq!(b.room_below(&r, 5 * GIB, &[MIB]), Room::Full);
        assert_eq!(b.asked, 3);
    }

    #[test]
    fn numbers_that_are_too_large_are_not_plenty() {
        let r = Rules {
            disk: u64::MAX,
            percent: vec![100],
            cap: Some(u32::MAX),
            ..Rules::default()
        };
        let mut b = Real::new(1);
        assert_eq!(b.room(&r, &[1]), Room::Yes);
        assert_eq!(b.room(&r, &[u64::MAX]), Room::Full);
        assert_eq!(b.room(&r, &[u64::MAX, u64::MAX]), Room::Full);
        assert_eq!(b.asked, 3);
        b.count.moved(u64::MAX);
        assert_eq!((b.room(&r, &[1]), b.asked), (Room::Yes, 4));
        let mut b = Real::new(u64::MAX);
        assert_eq!((b.room(&r, &[1]), b.asked), (Room::Full, 1));
        assert_eq!((b.room(&r, &[1]), b.asked), (Room::Full, 2));
    }

    /// Where it does without asking, the rules with what it remembers would say yes, whatever the size.
    #[test]
    fn plenty_is_always_enough() {
        let now = Instant::now();
        for cap in [0, 1, GIB, 2 * GIB, 9 * GIB, 11 * GIB, 900 * GIB] {
            let r = rules(cap);
            for part in 0..=100 {
                let used = cap / 100 * part;
                let k = Known {
                    used,
                    files: 0,
                    when: now,
                };
                let sizes = [3 * MIB, 5 * MIB];
                if Count(Some(k)).plenty(cap, &sizes, now).is_some() {
                    assert_eq!(r.room(used, &sizes, u64::MAX), Room::Yes, "{used} {cap}");
                }
            }
        }
    }
}
