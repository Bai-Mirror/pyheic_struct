//! Drives a batch without any window, for measuring and for killing it halfway (see `scripts/stress.py`).
//!   drive make FOLDER COUNT        synthetic files
//!   drive run FOLDER STATE NEW     begin, or go on with what STATE remembers
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
#[path = "../tests/util/mod.rs"]
mod util;
use std::path::{Path, PathBuf};
use std::time::Instant;
use stillmoves_batch::*;
use util::*;

/// Of 100 files: 70 plain, 17 Samsung, 2 of them losing something, 3 pairs, and 7 with something wrong.
fn make(root: &Path, count: u32) {
    let dir = |i: u32| root.join(format!("DCIM/{}/第 {} 天", i / 4000, i / 400 % 10));
    let mut i = 0;
    while i < count {
        let d = dir(i);
        let p = |e: &str| d.join(format!("IMG_{i:06}.{e}"));
        match i % 100 {
            0..60 => write(p("jpg"), &plain(i)),
            60..70 => write(p("heic"), &plain_heic(i)),
            70..80 => write(p("heic"), &samsung(i)),
            80..85 => write(
                p("jpg"),
                &samsung_jpeg(i, &[(0x0a01, "Image_UTC_Data", b"1735689600000")]),
            ),
            85 => write(
                p("jpg"),
                &samsung_jpeg(i, &[(0x0b00, "SoundShot_Meta_Info", b"sound")]),
            ),
            // the same name twice, with different endings
            86 => write(
                d.join(format!("IMG_{:06}.jpg", i - 10)),
                &samsung_jpeg(i, &[]),
            ),
            87 | 89 | 91 => {
                write(p("HEIC"), &still(i));
                // sometimes in another folder, under another name
                let m = if i % 1000 == 91 {
                    root.join(format!("movies/{i}.MOV"))
                } else {
                    p("MOV")
                };
                write(m, &movie(i));
                i += 1;
            }
            93 => write(p("HEIC"), &still(i)),
            94 => write(p("MOV"), &movie(i)),
            95 => {
                let s = samsung(i);
                write(p("heic"), &s[..s.len() * 2 / 3]);
            }
            96 => {
                let s = samsung_jpeg(i, &[]);
                write(p("jpg"), &s[..s.len() - 50]);
            }
            97 => write(p("heic"), &noise(5000, i)),
            98 => write(p("jpg"), b""),
            _ => write(p("pdf"), &noise(3000, i)),
        }
        i += 1;
    }
}

fn main() {
    let a: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    match a[0].to_str().unwrap() {
        "make" => make(&a[1], a[2].to_str().unwrap().parse().unwrap()),
        "run" => {
            let t = Instant::now();
            let j = match Job::open(&a[2]).unwrap() {
                Some(j) => j,
                None => {
                    let ScanEnd::Done(f) = scan(&a[1..2], &Control::default(), &mut |_| {}) else {
                        panic!()
                    };
                    let s = f.source();
                    eprintln!("looked at {} files in {:?}", f.counts.files, f.took);
                    Job::create(&a[2], *f, &s, &a[3]).unwrap()
                }
            };
            let mut width = 0;
            let r = j.run(&Control::default(), &mut |l| width = width.max(l.width));
            let c = j.counts();
            println!(
                "{{\"stop\":{},\"seconds\":{:.1},\"width\":{width},\"counts\":{},\"tally\":{}}}",
                serde_json::to_string(&r).unwrap(),
                t.elapsed().as_secs_f64(),
                serde_json::to_string(&c).unwrap(),
                serde_json::to_string(&j.tally()).unwrap()
            );
        }
        _ => panic!("make or run"),
    }
}
