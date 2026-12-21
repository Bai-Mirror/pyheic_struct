//! Cut and randomly damaged input must give an answer: no panic, no endless loop, no broken output.
mod common;
use common::*;
use motion_core::*;
use std::time::{Duration, Instant};

struct Dice(u64);
impl Dice {
    fn roll(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

/// Damage aimed at structure as well as at random places.
fn hurt(d: &mut Vec<u8>, r: &mut Dice) {
    for _ in 0..1 + r.roll(4) {
        if d.len() < 32 {
            return;
        }
        // most random positions fall into picture data, so aim at the parts with structure half of the time
        let names: [&[u8]; 14] = [
            b"meta", b"iloc", b"iinf", b"iref", b"moov", b"stco", b"stsz", b"stsc", b"SEFH",
            b"mpvd", b"Exif", b"xmpmeta", b"ipma", b"MPF\0",
        ];
        let mut at = r.roll(d.len());
        if r.roll(2) == 0 {
            let n = names[r.roll(names.len())];
            if let Some(p) = d.windows(n.len()).position(|w| w == n) {
                at = (p.saturating_sub(4) + r.roll(120)).min(d.len() - 1);
            }
        }
        match r.roll(7) {
            0 => d[at] = r.roll(256) as u8,
            1 => d[at] ^= 1 << r.roll(8),
            2 => {
                let v = [
                    0,
                    1,
                    7,
                    8,
                    0x7fff_ffff,
                    0x8000_0000,
                    0xffff_ffff,
                    d.len() as u32,
                ][r.roll(8)];
                let p = at.min(d.len() - 4);
                d[p..p + 4].copy_from_slice(&v.to_be_bytes());
            }
            3 => d.truncate(at),
            4 => {
                let n = (at + r.roll(64)).min(d.len());
                d.drain(at..n);
            }
            5 => {
                let n = (at + r.roll(64)).min(d.len());
                let part = d[at..n].to_vec();
                d.splice(at..at, part);
            }
            _ => {
                let n = (at + r.roll(16)).min(d.len());
                d[at..n].fill([0, 0xff][r.roll(2)]);
            }
        }
    }
}

fn round(cases: usize, seed: u64) {
    let example = |n: &str| {
        std::fs::read(format!(
            "{}/../../../examples/{n}",
            env!("CARGO_MANIFEST_DIR")
        ))
        .unwrap()
    };
    let clip = Clip {
        qt: false,
        still: None,
        id: None,
        ..Clip::default()
    };
    let mark = motion_xmp("image/heic", 99, 1000);
    let gain = || (false, GAIN_XMP.to_vec());
    let photo = Photo {
        xmp: vec![gain(), (true, mark.clone())],
        ..Photo::default()
    };
    let odd = Photo {
        iloc_version: 2,
        first_id: 70_000,
        split: true,
        in_idat: true,
        base_size: 8,
        ..photo.clone()
    };
    let sams = [
        samsung_heic(&photo, &clip),
        samsung_heic(
            &odd,
            &Clip {
                co64: true,
                moov_first: true,
                ..clip.clone()
            },
        ),
        [
            jpeg(Some(&exif("samsung", None)), Some(&mark), true),
            samsung_trailer(&clip.build()),
        ]
        .concat(),
        example("samsung.heic"),
    ];
    let stills = [
        Photo {
            xmp: vec![gain()],
            ..Photo::default()
        }
        .build(),
        Photo {
            xmp: vec![gain(), (true, MAIN_XMP.to_vec())],
            ..odd
        }
        .build(),
        jpeg(Some(&exif("Apple", Some(ID))), Some(MAIN_XMP), true),
        example("apple.HEIC"),
    ];
    let movies = [
        Clip::default().build(),
        Clip {
            co64: true,
            moov_first: true,
            ..Clip::default()
        }
        .build(),
        example("apple.MOV"),
    ];
    let any = ToSamsung {
        allow_mismatch: true,
        ..ToSamsung::default()
    };
    let mut r = Dice(seed);
    let (mut fine, mut refused, mut slowest) = (0, 0, Duration::ZERO);
    for i in 0..cases {
        let start = Instant::now();
        let good = if i % 2 == 0 {
            let mut d = sams[[0, 1, 2, 0, 1, 2, 0, 1, 2, 3][r.roll(10)]].clone();
            hurt(&mut d, &mut r);
            let info = inspect(&d);
            let _ = info.to_json();
            let k = r.roll(d.len() + 1).min(5000);
            let _ = inspect_quick(&d[..k], &d[d.len() - k..], d.len() as u64);
            let made = to_iphone(&d, &ToIphone::default());
            if let Ok(p) = &made {
                // what comes out must be sound even if what went in was not
                assert_eq!(
                    inspect(&p.still).content_id.as_ref(),
                    Some(&p.content_id),
                    "case {i}"
                );
                inspect_video(&p.video).unwrap();
            }
            made.is_ok()
        } else {
            let mut s = stills[[0, 1, 2, 0, 1, 2, 0, 1, 2, 3][r.roll(10)]].clone();
            let mut m = movies[[0, 1, 0, 1, 0, 1, 0, 1, 2][r.roll(9)]].clone();
            if r.roll(2) == 0 {
                hurt(&mut s, &mut r);
            } else {
                hurt(&mut m, &mut r);
            }
            let _ = inspect_video(&m);
            let made = to_samsung(&s, &m, &any);
            if let Ok(d) = &made {
                assert!(inspect(&d.photo).kind.has_clip(), "case {i}");
            }
            made.is_ok()
        };
        if good {
            fine += 1
        } else {
            refused += 1
        }
        slowest = slowest.max(start.elapsed());
    }
    println!("{cases} cases: {fine} converted, {refused} refused, slowest {slowest:?}");
    assert!(
        slowest < Duration::from_secs(5),
        "one case took {slowest:?}"
    );
    assert!(fine > cases / 20 && refused > cases / 20);
}

#[test]
fn random_damage() {
    round(20_000, 0x1234_5678_9abc_def1);
}

/// For longer runs: STILLMOVES_CASES=1000000 cargo test --release -- --ignored
#[test]
#[ignore]
fn random_damage_long() {
    let n = std::env::var("STILLMOVES_CASES")
        .ok()
        .and_then(|v| v.parse().ok());
    round(n.unwrap_or(300_000), 0x9e37_79b9_7f4a_7c15);
}

#[test]
fn every_cut_length() {
    let clip = Clip {
        qt: false,
        still: None,
        id: None,
        ..Clip::default()
    };
    let mark = (true, motion_xmp("image/heic", 99, 1000));
    let photo = Photo {
        xmp: vec![mark.clone()],
        exif: Some(exif("samsung", None)),
        ..Photo::default()
    };
    let whole = samsung_heic(&photo, &clip);
    let bare = photo.build().len();
    let free = bare + 108;
    for n in 0..whole.len() {
        let d = &whole[..n];
        let code = to_iphone(d, &ToIphone::default()).unwrap_err().code();
        let want: &[&str] = match n {
            0..12 => &["unknown_format"],
            _ if n == bare || n == free => &["video_missing"],
            // after the file type box alone the file looks healthy but empty
            _ => &["truncated", "damaged"],
        };
        assert!(want.contains(&code), "cut at {n}: {code}");
    }
}
