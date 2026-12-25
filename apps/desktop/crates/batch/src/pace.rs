//! How many files to work on at once.
//!
//! A solid-state disk gets faster with several files at a time, a spinning or slow USB disk gets slower. No
//! system tells reliably which one it is, so this measures: one step up, and back again if that did not help.
use crate::lock;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

const STEPS: [usize; 5] = [1, 2, 3, 4, 6];
/// Long enough for several files even on a slow disk.
const WINDOW: Duration = Duration::from_millis(700);
const HOLD: u32 = 20;

#[derive(Debug)]
pub struct Pace {
    top: usize,
    step: usize,
    best: f64,
    rising: bool,
    hold: u32,
    since: Instant,
    last: u64,
}

impl Pace {
    pub fn new(now: Instant) -> Self {
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get());
        let top = STEPS.iter().rposition(|s| *s <= cores).unwrap_or(0);
        Self {
            top,
            step: 0,
            best: 0.0,
            rising: true,
            hold: 0,
            since: now,
            last: 0,
        }
    }
    pub fn most() -> usize {
        STEPS.iter().copied().max().unwrap_or(1)
    }
    pub fn width(&self) -> usize {
        STEPS.get(self.step).copied().unwrap_or(1)
    }
    /// `work`: any steadily growing measure, here bytes. Returns true if the width changed.
    pub fn tick(&mut self, now: Instant, work: u64) -> bool {
        let took = now.saturating_duration_since(self.since);
        if took < WINDOW || work == self.last {
            return false;
        }
        let rate = (work - self.last) as f64 / took.as_secs_f64();
        (self.since, self.last) = (now, work);
        let before = self.step;
        if self.hold > 0 {
            self.hold -= 1;
            if self.hold == 0 {
                // look again, conditions change: measure here, then try one more
                self.rising = true;
                self.best = 0.0;
            }
        } else if self.rising && rate > self.best * 1.12 {
            self.best = rate;
            if self.step < self.top {
                self.step += 1;
            } else {
                self.hold = HOLD;
            }
        } else {
            // the last step was not worth it
            self.step = self.step.saturating_sub(usize::from(self.best > 0.0));
            self.rising = false;
            self.hold = HOLD;
        }
        self.step != before
    }
}

/// Lets at most `width` workers through at a time.
pub(crate) struct Gate {
    state: Mutex<(usize, usize, bool)>,
    changed: Condvar,
}

impl Gate {
    pub fn new(width: usize) -> Self {
        Self {
            state: Mutex::new((width, 0, false)),
            changed: Condvar::new(),
        }
    }
    pub fn set(&self, width: usize) {
        lock(&self.state).0 = width;
        self.changed.notify_all();
    }
    /// There is work again.
    pub fn open(&self) {
        lock(&self.state).2 = false;
    }
    /// No more work will be handed out.
    pub fn close(&self) {
        lock(&self.state).2 = true;
        self.changed.notify_all();
    }
    /// `None` after [`Gate::close`].
    pub fn enter(&self) -> Option<Pass<'_>> {
        let mut s = lock(&self.state);
        loop {
            if s.2 {
                return None;
            }
            if s.1 < s.0 {
                s.1 += 1;
                return Some(Pass(self));
            }
            s = self.changed.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }
}

pub(crate) struct Pass<'a>(&'a Gate);
impl Drop for Pass<'_> {
    fn drop(&mut self) {
        lock(&self.0.state).1 -= 1;
        self.0.changed.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run against a disk whose speed depends on the width; returns the average width while holding.
    fn settle(speed: impl Fn(usize) -> f64) -> f64 {
        let mut now = Instant::now();
        let mut p = Pace::new(now);
        let (mut work, mut sum) = (0.0, 0);
        for i in 0..200 {
            work += speed(p.width());
            now += Duration::from_secs(1);
            p.tick(now, work as u64);
            sum += if i >= 100 { p.width() } else { 0 };
        }
        sum as f64 / 100.0
    }

    #[test]
    fn slow_disks_get_one_file_at_a_time() {
        let spinning = settle(|w| [0.0, 100.0, 70.0, 50.0, 40.0, 0.0, 25.0][w] * 1e6);
        assert!(spinning < 1.2, "{spinning}");
    }

    #[test]
    fn fast_disks_get_more() {
        if std::thread::available_parallelism().unwrap().get() < 4 {
            return;
        }
        let solid = settle(|w| w as f64 * 100.0e6);
        assert!(solid >= 3.5, "{solid}");
        let middling = settle(|w| [0.0, 100.0, 180.0, 185.0, 186.0, 0.0, 186.0][w] * 1e6);
        assert!((1.8..2.5).contains(&middling), "{middling}");
    }
}
