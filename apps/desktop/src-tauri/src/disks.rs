//! Every place in this program that asks a disk, and who says so. A Mac keeps a program that ends while a disk does
//! not answer, and does not open it again. So whatever may wait for a disk is `reading()`, or else happens while the
//! window stays anyway. These tests read the source, because what is forgotten cannot be called by a test.
use std::collections::BTreeSet;
use std::path::Path;

/// What asks a disk by itself.
const DIRECT: &[&str] = &[
    "fs::",
    "File::",
    "OpenOptions",
    ".exists()",
    ".try_exists()",
    ".is_dir()",
    ".is_file()",
    ".is_symlink()",
    "metadata()",
    ".canonicalize()",
    ".read_dir()",
    ".read_link()",
    "Path::exists",
    "Path::is_dir",
    "Path::is_file",
    "dunce::",
    "mac::reveal(",
    "reveal_item_in_dir(",
    "open_path(",
];

/// The parts of `stillmoves-batch` and `stillmoves-trash` that ask the disks of the user.
const ASKS: &[&str] = &[
    // of a batch
    "a_result",
    "check",
    "clear_out",
    "forget",
    "hand_over",
    "import_ended",
    "importing",
    "intact",
    "let_go",
    "look_again",
    "look_around",
    "look_at_moves",
    "noted",
    "open",
    "recheck",
    "retry",
    "run",
    "settle",
    "stays",
    "sweep",
    "tidy",
    "any_to_import",
    "to_import",
    "work",
    // everything else
    "free_space",
    "has",
    "in_cloud",
    "inside",
    "is_marked",
    "partner",
    "propose",
    "put",
    "room",
    "scan",
    "space",
    "writable",
];

/// The parts that only know what they have in memory, or write the notes of this program.
const KNOWS: &[&str] = &[
    // of a batch, or of what was found
    "base",
    "bases",
    "begin_with",
    "choose",
    "closed",
    "counts",
    "create",
    "dest",
    "dests",
    "ended",
    "first",
    "go_on",
    "half_files",
    "unsure_files",
    "part_files",
    "going",
    "hints",
    "hold",
    "home",
    "keep_in_folder",
    "keep_original",
    "key_of",
    "losses",
    "path",
    "path_of",
    "plan",
    "problems",
    "rel",
    "rename",
    "room_for_notes",
    "roots",
    "set_dest",
    "shut",
    "skips",
    "source",
    "stay_ids",
    "take",
    "tally",
    "tell",
    "times",
    // names, numbers, signs, pens
    "asked",
    "at_it",
    "begin",
    "claim",
    "clear",
    "close",
    "common_parent",
    "core_fault",
    "deserialize",
    "ends_badly",
    "enter",
    "fault",
    "key",
    "knows",
    "most",
    "name",
    "new",
    "numbered",
    "of",
    "pen",
    "pick_up",
    "plain",
    "put_down",
    "reading",
    "safe",
    "safe_path",
    "serialize",
    "set",
    "later",
    "quietly",
    "shown",
    "still_waits",
    "waits",
    "stale",
    "stop",
    "stopped",
    "takes",
    "tick",
    "time",
    "width",
    "with_ext",
    "without_number",
    // nobody outside of that crate gets at the book of imports
    "found",
    "learn",
    "load",
    "mark",
    "note",
];

/// These ask, and leave it to whoever calls them to say so. With a dot: a method. So a call of theirs counts like one of [`ASKS`].
const BELOW: &[&str] = &[
    "app.rs bins",
    "app.rs .look_again",
    "app.rs halted",
    "app.rs last_time",
    "app.rs left",
    "app.rs look",
    "app.rs looks",
    "app.rs look_again",
    "app.rs news",
    "app.rs opened",
    "app.rs rested",
    "app.rs stays",
    "spot.rs .find_out",
    "spot.rs folder_of",
    "spot.rs trouble",
    "spot.rs writable",
];

/// Who asks without `reading()`, what, and why that is right.
const FREE: &[(&str, &[&str], &str)] = &[
    (
        "app.rs begins",
        &["noted"],
        "the program's own notes, before there is a window",
    ),
    ("app.rs reopened", &["last_time"], "only for the tests"),
    (
        "app.rs .work",
        &["work", "rested"],
        "`Stage::Working`: the window stays until it is over",
    ),
    (
        "app.rs .retry",
        &["retry"],
        "`Stage::Working`: the window stays until it is over",
    ),
    (
        "app.rs .reset",
        &["left"],
        "`leave_with` says so, around it",
    ),
    (
        "app.rs .stop_here",
        &["halted"],
        "`leave_with` says so, around it",
    ),
    (
        "app.rs .import",
        &["hand_over"],
        "`handed.running`: the window stays until it is over",
    ),
    (
        "leaving.rs take",
        &["File::"],
        "the program's own lock, before there is a window",
    ),
    (
        "main.rs dialog",
        &["open"],
        "the system's own dialog, which waits for the user",
    ),
    (
        "main.rs main",
        &["fs::"],
        "the program's own folder, before there is a window",
    ),
    ("settings.rs load", &["fs::"], "the program's own settings"),
    ("settings.rs .save", &["fs::"], "the program's own settings"),
    (
        "system.rs .room",
        &["room"],
        "only a batch at work asks this",
    ),
    ("system.rs .put", &["put"], "only a batch at work does this"),
];

/// Without the tests and remarks.
fn code(text: &str) -> String {
    let text = text.split("\n#[cfg(test)]\nmod tests {").next().unwrap();
    let lines = text.lines().filter(|l| !l.trim_start().starts_with("//"));
    lines.collect::<Vec<_>>().join("\n")
}
fn word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// Every function by name, each up to the next one. A nested one ends the outer one. A method gets a dot before its
/// name.
fn functions(code: &str) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    for l in code.lines() {
        let l = l.trim();
        let named = l.split_once("fn ").filter(|(before, _)| {
            let mut words = before.split_whitespace();
            words.all(|w| w.starts_with("pub") || ["const", "async", "unsafe"].contains(&w))
        });
        if let Some((_, rest)) = named {
            let name: String = rest.chars().take_while(|c| word(*c)).collect();
            all.push((name.clone(), rest[name.len()..].into()));
        } else if let Some((_, body)) = all.last_mut() {
            body.push('\n');
            body.push_str(l);
        }
    }
    for (name, body) in &mut all {
        let asked = body.split(')').next().unwrap();
        if asked.split(|c| !word(c)).any(|w| w == "self") {
            name.insert(0, '.');
        }
    }
    all
}

/// Where `name` is called in `body`, or handed on as `Job::name`. A bare name counts only if it is `near`: a function
/// of this file, or one that it imports. What `App` does under the same name is looked at by itself, so that counts
/// only if it is `below`.
fn calls(body: &str, name: &str, near: bool, below: bool) -> Vec<usize> {
    let all = body.match_indices(name).filter(|(at, _)| {
        let (before, after) = (&body[..*at], &body[at + name.len()..]);
        if before.ends_with(word) || after.starts_with(word) || before.ends_with("File::") {
            return false;
        }
        let of_app = ["self.", "me.", "a."].iter().any(|o| {
            before
                .strip_suffix(o)
                .is_some_and(|b| !b.ends_with(|c| word(c) || c == '.'))
        });
        let called = after.starts_with('(');
        if of_app || before.ends_with("state::<Arc<App>>().") {
            return below && called;
        }
        let bare = !before.ends_with(['.', ':']);
        called && (near || !bare) || before.ends_with("Job::")
    });
    all.map(|(at, _)| at).collect()
}

/// Is it said before this, by the same thread?
fn said(body: &str, at: usize) -> bool {
    let before = &body[..at];
    let said = ["reading()", "beside("].map(|s| before.rfind(s));
    let said = said.into_iter().flatten().max();
    said.is_some() && said > before.rfind("thread::spawn(")
}

/// The files of the program itself.
fn files() -> Vec<(String, String)> {
    let main = include_str!("main.rs");
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut all = Vec::new();
    for f in std::fs::read_dir(dir).unwrap() {
        let p = f.unwrap().path();
        assert!(p.is_file(), "look into {p:?} as well");
        let name = p.file_stem().unwrap().to_str().unwrap();
        if !main.contains(&format!("#[cfg(test)]\nmod {name};")) {
            let text = std::fs::read_to_string(&p).unwrap().replace("\r\n", "\n");
            all.push((format!("{name}.rs"), code(&text)));
        }
    }
    assert!(all.len() > 7);
    all
}

/// Who asks a disk and does not say so, and what they ask.
fn silent(files: &[(String, String)]) -> BTreeSet<(String, String)> {
    asking(files, said)
}
fn asking(files: &[(String, String)], fine: fn(&str, usize) -> bool) -> BTreeSet<(String, String)> {
    let below: Vec<(&str, &str)> = BELOW.iter().filter_map(|b| b.split_once(' ')).collect();
    let mut all = BTreeSet::new();
    for (file, code) in files {
        let imports = code.split("fn ").next().unwrap();
        let imports: BTreeSet<&str> = imports.split(|c| !word(c)).collect();
        for (f, body) in functions(code) {
            let direct = DIRECT.iter().flat_map(|d| {
                let at = body.match_indices(d).map(|(at, _)| at);
                at.map(move |at| (*d, at))
            });
            let mut names: BTreeSet<&str> = ASKS.iter().copied().collect();
            names.extend(below.iter().map(|(_, n)| n.trim_start_matches('.')));
            let others = names.into_iter().flat_map(|n| {
                let near = imports.contains(n) || below.contains(&(file, n));
                let at = calls(
                    &body,
                    n,
                    near,
                    below.iter().any(|(_, b)| b.strip_prefix('.') == Some(n)),
                );
                at.into_iter().map(move |at| (n, at))
            });
            for (what, at) in direct.chain(others) {
                if !fine(&body, at) {
                    all.insert((format!("{file} {f}"), what.to_string()));
                }
            }
        }
    }
    all
}

/// The one that a new way to a disk runs into. Say `let _reads = reading();` before it, on the same thread.
#[test]
fn whoever_asks_a_disk_says_so() {
    let mut silent = silent(&files());
    // these say it for their callers
    let below: BTreeSet<_> = silent.iter().map(|(f, _)| f.clone()).collect();
    for b in BELOW {
        assert!(below.contains(*b), "{b} asks nothing any more");
    }
    silent.retain(|(f, _)| !BELOW.contains(&&**f));
    for (f, what, why) in FREE {
        for w in *what {
            let known = silent.remove(&(f.to_string(), w.to_string()));
            assert!(known, "{f} does not need this any more: {w}, {why}");
        }
    }
    // and this one says it for whatever it is given
    let app = code(include_str!("app.rs"));
    let all = functions(&app);
    let (_, beside) = all.iter().find(|(n, _)| n == "beside").unwrap();
    assert!(said(beside, beside.find("work();").unwrap()));
    assert!(silent.is_empty(), "without `reading()`: {silent:#?}");
}

/// These run on the main thread, or in the middle of anything: if one of them waited for a disk, the window would stand
/// still. They may only have others ask.
const QUICK: &[&str] = &[
    "app.rs .back",
    "app.rs .cancel_scan",
    "app.rs .dragged",
    "app.rs .fill",
    "app.rs .hide",
    "app.rs .know_place",
    "app.rs .leave",
    "app.rs .open",
    "app.rs .pause",
    "app.rs .place",
    "app.rs .relang",
    "app.rs .rescan",
    "app.rs .set_dest",
    "app.rs .set_plan",
    "app.rs .show_again",
    "app.rs .shown_spot",
    "app.rs .snapshot",
    "app.rs .start",
    "app.rs .told",
    "main.rs events",
    "main.rs state",
    "spot.rs .again",
    "spot.rs .ask",
    "spot.rs .known",
    "spot.rs .view",
];
#[test]
fn the_window_never_waits_for_a_disk() {
    let elsewhere = |body: &str, at: usize| {
        let before = &body[..at];
        ["beside(", "thread::spawn(", "within("]
            .iter()
            .any(|s| before.contains(s))
    };
    let files = files();
    let all = asking(&files, elsewhere);
    let slow: Vec<_> = all.iter().filter(|(f, _)| QUICK.contains(&&**f)).collect();
    assert!(slow.is_empty(), "{slow:#?}");
    let there: BTreeSet<String> = files
        .iter()
        .flat_map(|(file, code)| {
            functions(code)
                .into_iter()
                .map(move |f| format!("{file} {}", f.0))
        })
        .collect();
    for f in QUICK {
        assert!(there.contains(*f), "{f} is not there any more");
    }
    // what the user clicked is looked at before anything is locked for it
    let app = code(include_str!("app.rs"));
    let all = functions(&app);
    let (_, import) = all.iter().find(|(n, _)| n == ".import").unwrap();
    let (before, _) = import.split_once("job.any_to_import()").unwrap();
    assert!(before.contains(".and_then(|g| ready(&g));") && !before.contains("let Some(mut g)"));
}

/// Whatever is new in the crates below has to be put into one of the two lists.
#[test]
fn it_is_known_what_asks_a_disk() {
    let mut all = BTreeSet::new();
    for text in [
        include_str!("../../crates/batch/src/after.rs"),
        include_str!("../../crates/batch/src/ask.rs"),
        include_str!("../../crates/batch/src/books.rs"),
        include_str!("../../crates/batch/src/dest.rs"),
        include_str!("../../crates/batch/src/disk.rs"),
        include_str!("../../crates/batch/src/halves.rs"),
        include_str!("../../crates/batch/src/job.rs"),
        include_str!("../../crates/batch/src/lib.rs"),
        include_str!("../../crates/batch/src/names.rs"),
        include_str!("../../crates/batch/src/pace.rs"),
        include_str!("../../crates/batch/src/pen.rs"),
        include_str!("../../crates/batch/src/plan.rs"),
        include_str!("../../crates/batch/src/run.rs"),
        include_str!("../../crates/batch/src/scan.rs"),
        include_str!("../../crates/trash/src/lib.rs"),
    ] {
        for l in code(&text.replace("\r\n", "\n")).lines() {
            if let Some(rest) = l.trim().strip_prefix("pub fn ") {
                all.insert(rest.chars().take_while(|c| word(*c)).collect::<String>());
            }
        }
    }
    let known: BTreeSet<String> = ASKS.iter().chain(KNOWS).map(|n| n.to_string()).collect();
    assert_eq!(known.len(), ASKS.len() + KNOWS.len(), "in both lists");
    let new: Vec<_> = all.difference(&known).collect();
    let gone: Vec<_> = known.difference(&all).collect();
    assert!(new.is_empty() && gone.is_empty(), "{new:?} {gone:?}");
}

/// The check itself: what it has to find, and what not.
#[test]
fn the_check_sees_what_is_missing() {
    let found = |body: &str| {
        let text = format!("impl App {{\n    pub fn f(&self) {{\n{body}\n    }}\n}}");
        let all = silent(&[("app.rs".into(), code(&text))]);
        all.into_iter().map(|(_, w)| w).collect::<Vec<_>>()
    };
    let none: Vec<String> = vec![];
    assert_eq!(found("p.is_dir()"), [".is_dir()"]);
    assert_eq!(found("let _reads = reading();\np.is_dir()"), none);
    // too late, or on another thread
    assert_eq!(found("p.is_dir();\nlet _r = reading();"), [".is_dir()"]);
    let other = "let _r = reading();\nstd::thread::spawn(|| j.to_import());";
    assert_eq!(found(other), ["to_import"]);
    assert_eq!(found("std::thread::spawn(|| { reading(); scan(r) })"), none);
    // handed on, and through one that leaves it to its caller
    assert_eq!(found("look(s, c, Job::look_again)"), ["look", "look_again"]);
    assert_eq!(found("self.look_again()"), ["look_again"]);
    assert_eq!(found("beside(b, move || me.look_again())"), none);
    // says so itself
    assert_eq!(found("self.set_dest(p); a.stays(f)"), none);
    assert_eq!(found("stays(&self.stage, f)"), ["stays"]);
    assert_eq!(
        found("self.place(p); // p.is_dir()\n// p.exists()"),
        [".is_dir()"]
    );
}
