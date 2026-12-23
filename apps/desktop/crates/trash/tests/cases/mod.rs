//! What is tried with the real Recycle Bin (`windows_bin.rs`), and what has to come out. The same table is worked
//! out with the plain rules in `src/rules.rs`, on every system, so that a wrong number shows before a Windows
//! machine has to find it.
#![allow(dead_code)]

/// The disk that desktop.yml makes has 1024 MiB. Partition table and file system take a little of that.
pub const DISK_MIB: [u64; 4] = [1000, 1010, 1022, 1024];

/// The second disk that desktop.yml makes only looks large: its file grows with what is on it. With a bin of this
/// size there is plenty of room, so Windows is not asked before every file (see `src/count.rs`).
pub const LARGE_MIB: u64 = 64 * 1024;
pub const LARGE_CAP: u32 = 32 * 1024;
/// So many photos with their movies go there one after the other.
pub const PAIRS: usize = 40;
/// Their sizes, in MiB.
pub const PAIR: [u64; 2] = [1, 2];

pub struct Case {
    pub name: &'static str,
    /// `MaxCapacity`, in MiB.
    pub cap: Option<u32>,
    /// `NukeOnDelete`.
    pub nuke: bool,
    /// The policy `NoRecycleFiles`.
    pub never: bool,
    /// The policy `RecycleBinSize`.
    pub percent: Option<u32>,
    /// In MiB, and in one go.
    pub files: &'static [u64],
    /// How many times in a row this fits, before the answer is `then`.
    pub fits: usize,
    pub then: &'static str,
}

const PLAIN: Case = Case {
    name: "",
    cap: Some(100),
    nuke: false,
    never: false,
    percent: None,
    files: &[],
    fits: 0,
    then: "Full",
};

// A twentieth of the size and 1 MiB are kept free, see `Rules::room`.
pub const CASES: [Case; 9] = [
    Case {
        // 30 + 6 of 100, then 66, then 96, then 126
        name: "ordinary files go there and can be found",
        files: &[30],
        fits: 3,
        ..PLAIN
    },
    Case {
        // 8 + 1.2 of 4
        name: "larger than the bin: Windows would delete it for good",
        cap: Some(4),
        files: &[8],
        ..PLAIN
    },
    Case {
        name: "set to delete at once",
        nuke: true,
        files: &[8],
        then: "Off",
        ..PLAIN
    },
    Case {
        // 5 + 2 of 20, then 12, then 17, then 22
        name: "nearly full: what went before is not pushed out",
        cap: Some(20),
        files: &[5],
        fits: 3,
        ..PLAIN
    },
    Case {
        // 10 + 2 of 20 would fit, 20 + 2 does not
        name: "photo and movie count together",
        cap: Some(20),
        files: &[10, 10],
        ..PLAIN
    },
    Case {
        // 5 % of the disk: 50 to 51.2. 20 + 3.6, then 43.6, then 63.6
        name: "a new computer: the size is not set",
        cap: None,
        files: &[20],
        fits: 2,
        ..PLAIN
    },
    Case {
        name: "the policy that nothing goes there",
        never: true,
        files: &[12],
        then: "Off",
        ..PLAIN
    },
    Case {
        // 1 % of the disk: 10 to 10.24. 12 + 1.5
        name: "the policy that it holds 1 percent",
        percent: Some(1),
        files: &[12],
        ..PLAIN
    },
    Case {
        // 10 % of the disk: 100 to 102.4, and the 100 of the disk itself. 40 + 6, then 86, then 126
        name: "the policy that it holds 10 percent",
        percent: Some(10),
        files: &[40],
        fits: 2,
        ..PLAIN
    },
];
