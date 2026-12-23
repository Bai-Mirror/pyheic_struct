//! Will the Recycle Bin of Windows take these files, without deleting them or what it holds already?
//!
//! Windows does not say so when asked: it deletes a file that is larger than the bin for good, although it has
//! just announced that it would recycle it (measured in <https://github.com/egoist/mygo/pull/629>), and it makes
//! room for new files by deleting the oldest. So this is worked out beforehand, and in case of doubt the answer
//! is no. Only numbers here, so that it can be tested everywhere.
use crate::{Room, Space};

const MIB: u64 = 1 << 20;

/// What the settings and policies say about the bin of one disk. What is not set is `None`.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    /// `NukeOnDelete`, for the disk or for a folder that was moved elsewhere, or the policy `NoRecycleFiles`.
    pub off: bool,
    /// `MaxCapacity` of the disk, in MiB.
    pub cap: Option<u32>,
    /// The same of folders that were moved elsewhere.
    pub folders: Vec<u32>,
    /// The policy `RecycleBinSize`: percent of the disk.
    pub percent: Vec<u32>,
    /// Bytes of the disk that this user may use.
    pub disk: u64,
}

impl Rules {
    /// The most that the bin holds, in bytes. Never more than Windows would say.
    pub fn cap(&self) -> u64 {
        let part = |p: u32| (self.disk / 100).saturating_mul(p.min(100).into());
        let set = self
            .cap
            .iter()
            .chain(&self.folders)
            .map(|m| u64::from(*m) * MIB);
        let policy = self.percent.iter().map(|p| part(*p));
        // Windows writes the size down only when something is deleted for the first time, so on a new computer it
        // is not there. It is then 10 % of the first 40 GB and 5 % of the rest
        // (https://devblogs.microsoft.com/oldnewthing/20140701-00/?p=603), but that "may change"; 5 % of
        // everything is never more than that.
        let usual = self.cap.is_none().then(|| part(5));
        set.chain(policy).chain(usual).min().unwrap_or(0)
    }

    /// `used`: what is in the bin now. `most`: the smallest size that was seen since this program started, because
    /// Windows keeps using the size that it read first.
    pub fn room(&self, used: u64, files: &[u64], most: u64) -> Room {
        if self.off {
            return Room::Off;
        }
        let cap = self.cap().min(most);
        // names and dates take room as well, and others delete files too
        let spare = cap / 20 + MIB;
        let sum = files.iter().fold(used, |a, b| a.saturating_add(*b));
        match sum.saturating_add(spare) <= cap {
            true => Room::Yes,
            false => Room::Full,
        }
    }
}

/// Names and dates take room as well, and disks give it out in pieces.
pub const EACH: u64 = 1 << 16;

impl Rules {
    /// Would a whole batch fit, as things are now? By the same rules as for each file, so nothing is called enough
    /// that would be refused one by one. `used`: `None` if Windows does not say.
    pub fn space(&self, used: Option<u64>, bytes: u64, files: u64, most: u64) -> Space {
        let all = bytes.saturating_add(files.saturating_mul(EACH));
        match (self.off, used) {
            (true, _) => Space::Off,
            (_, None) => Space::Unknown,
            (_, Some(used)) => match self.room(used, &[all], most) {
                Room::Yes => Space::Enough,
                _ => Space::Tight,
            },
        }
    }
}

#[cfg(test)]
#[path = "../tests/cases/mod.rs"]
pub mod cases;

#[cfg(test)]
mod tests {
    use super::*;
    const GB: u64 = 1 << 30;

    fn rules(cap: Option<u32>) -> Rules {
        Rules {
            cap,
            disk: 500 * GB,
            ..Rules::default()
        }
    }
    fn room(r: &Rules, used: u64, files: &[u64]) -> Room {
        r.room(used, files, u64::MAX)
    }

    #[test]
    fn a_file_larger_than_the_bin_stays() {
        let r = rules(Some(100));
        assert_eq!(room(&r, 0, &[50 * MIB]), Room::Yes);
        assert_eq!(room(&r, 0, &[101 * MIB]), Room::Full);
        // too close to call
        assert_eq!(room(&r, 0, &[100 * MIB]), Room::Full);
        assert_eq!(room(&rules(Some(0)), 0, &[1]), Room::Full);
    }

    #[test]
    fn nothing_is_pushed_out() {
        let r = rules(Some(100));
        assert_eq!(room(&r, 60 * MIB, &[20 * MIB]), Room::Yes);
        assert_eq!(room(&r, 80 * MIB, &[20 * MIB]), Room::Full);
        // photo and movie together
        assert_eq!(room(&r, 60 * MIB, &[20 * MIB, 20 * MIB]), Room::Full);
        assert_eq!(room(&r, u64::MAX, &[1]), Room::Full);
    }

    /// What the real one is asked to show has to be what these rules say, however large the disk turns out.
    #[test]
    fn the_cases_for_the_real_bin_are_right() {
        for disk in cases::DISK_MIB {
            for c in &cases::CASES {
                let r = Rules {
                    off: c.nuke || c.never,
                    cap: c.cap,
                    percent: c.percent.into_iter().collect(),
                    disk: disk * MIB,
                    ..Rules::default()
                };
                let files: Vec<u64> = c.files.iter().map(|m| m * MIB).collect();
                let once: u64 = files.iter().sum();
                for n in 0..=c.fits {
                    let said = format!("{:?}", room(&r, once * n as u64, &files));
                    let want = if n < c.fits { "Yes" } else { c.then };
                    assert_eq!(said, want, "{} on {disk} MiB, {n} before", c.name);
                }
            }
        }
        // each of the two alone would fit
        let c = cases::CASES.iter().find(|c| c.files.len() == 2).unwrap();
        assert_eq!(room(&rules(c.cap), 0, &[c.files[0] * MIB]), Room::Yes);
    }

    #[test]
    fn tight_is_only_said_when_it_is() {
        let r = rules(Some(100 * 1024));
        let space = |used, bytes, files| r.space(used, bytes, files, u64::MAX);
        // 94 GB free
        assert_eq!(space(Some(6 * GB), 2 * GB, 500), Space::Enough);
        assert_eq!(space(Some(0), 0, 0), Space::Enough);
        assert_eq!(space(Some(90 * GB), 6 * GB, 500), Space::Tight);
        // many small ones: names and dates count as well
        assert_eq!(space(Some(0), GB, 2_000_000), Space::Tight);
        assert_eq!(space(Some(0), u64::MAX, u64::MAX), Space::Tight);
        // Windows still goes by a smaller size
        assert_eq!(r.space(Some(0), 2 * GB, 1, GB), Space::Tight);
        assert_eq!(space(None, 1, 1), Space::Unknown);
        let off = Rules { off: true, ..r };
        assert_eq!(off.space(Some(0), 1, 1, u64::MAX), Space::Off);
        // of several disks, the worst is told
        let all = [Space::Unknown, Space::Off, Space::Enough, Space::Tight];
        assert_eq!(all.into_iter().max(), Some(Space::Off));
        assert!(Space::Tight > Space::Unknown && Space::Unknown > Space::Enough);
    }

    #[test]
    fn switched_off_means_nothing_moves() {
        let r = Rules {
            off: true,
            ..rules(Some(100))
        };
        assert_eq!(room(&r, 0, &[1]), Room::Off);
    }

    #[test]
    fn on_a_new_computer_the_size_is_not_set() {
        let r = rules(None);
        // 5 % of 500 GB, below the 10 % and 5 % that Windows takes
        assert_eq!(r.cap(), 500 * GB / 100 * 5);
        assert!(r.cap() < 40 * GB / 10 + 460 * GB / 20);
        assert_eq!(room(&r, 0, &[8 * MIB, 4 * MIB]), Room::Yes);
        assert_eq!(room(&r, 25 * GB, &[8 * MIB]), Room::Full);
        // the disk did not say how large it is
        assert_eq!(room(&Rules::default(), 0, &[1]), Room::Full);
    }

    #[test]
    fn the_smallest_limit_counts() {
        let folder = Rules {
            folders: vec![100],
            ..rules(Some(500))
        };
        assert_eq!(folder.cap(), 100 * MIB);
        let policy = |percent| Rules {
            percent: vec![percent],
            ..rules(Some(u32::MAX))
        };
        assert_eq!(policy(1).cap(), 500 * GB / 100);
        assert_eq!(policy(0).cap(), 0);
        assert!(policy(900).cap() <= 500 * GB);
        // enlarged while the program is running: Windows does not notice, and would delete
        let r = rules(Some(1000));
        assert_eq!(r.room(0, &[500 * MIB], u64::MAX), Room::Yes);
        assert_eq!(r.room(0, &[500 * MIB], 100 * MIB), Room::Full);
    }
}
