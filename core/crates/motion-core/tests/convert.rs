mod common;
use common::*;
use motion_core::*;

fn example(n: &str) -> Vec<u8> {
    std::fs::read(format!(
        "{}/../../../examples/{n}",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
}

/// Every item except EXIF and XMP must be the same bytes; items may have been renumbered.
fn same_picture(old: &[u8], new: &[u8]) {
    let (a, b) = (read(old), read(new));
    for (id, (kind, data)) in &a.items {
        if kind != b"Exif" && kind != b"mime" {
            assert_eq!(&b.items[id].0, kind);
            assert!(&b.items[id].1 == data, "item {id} changed");
        }
    }
}

fn av(d: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    samples(d).into_iter().filter(|t| &t.0 != b"meta").collect()
}

fn clip_of(d: &[u8]) -> Vec<u8> {
    let v = inspect(d).video.unwrap();
    d[v.offset as usize..(v.offset + v.length) as usize].to_vec()
}

fn text(d: &[u8]) -> String {
    String::from_utf8_lossy(d).into_owned()
}

fn has(d: &[u8], what: &[u8]) -> bool {
    d.windows(what.len()).any(|w| w == what)
}

/// All storage variants worth testing.
fn photos() -> Vec<Photo> {
    let mut v = Vec::new();
    let xmps = [
        vec![],
        vec![(false, GAIN_XMP.to_vec())],
        vec![(true, MAIN_XMP.to_vec())],
        vec![(false, GAIN_XMP.to_vec()), (true, MAIN_XMP.to_vec())],
        vec![(true, MAIN_XMP.to_vec()), (false, GAIN_XMP.to_vec())],
    ];
    for iloc_version in 0..3 {
        for (offset_size, length_size, base_size, index_size) in [
            (4, 4, 0, 0),
            (4, 4, 4, 0),
            (8, 8, 0, 4),
            (8, 4, 8, 8),
            (4, 8, 8, 0),
        ] {
            for xmp in &xmps {
                for bits in 0..16 {
                    for mdat in 0..3 {
                        let wide = bits & 1 == 1 && iloc_version == 2;
                        v.push(Photo {
                            iloc_version,
                            offset_size,
                            length_size,
                            base_size,
                            index_size,
                            first_id: if wide { 70_000 } else { 0 },
                            meta_last: bits & 2 != 0,
                            mdat,
                            in_idat: bits & 4 != 0 && iloc_version > 0,
                            split: bits & 8 != 0,
                            xmp: xmp.clone(),
                            ..Photo::default()
                        });
                    }
                }
            }
        }
    }
    v
}

fn clips() -> Vec<Clip> {
    let mut v = Vec::new();
    for bits in 0..16 {
        for mdat in 0..3 {
            v.push(Clip {
                moov_first: bits & 1 != 0,
                co64: bits & 2 != 0,
                sound: bits & 4 != 0,
                qt: bits & 8 != 0,
                mdat,
                ..Clip::default()
            });
        }
    }
    v
}

#[test]
fn iphone_to_samsung_in_every_storage_variant() {
    let movie = Clip::default().build();
    for p in photos() {
        let still = p.build();
        let out = to_samsung(&still, &movie, &ToSamsung::default())
            .unwrap()
            .photo;
        same_picture(&still, &out);
        let i = inspect(&out);
        assert_eq!((i.kind, i.issue), (Kind::SamsungHeic, None));
        assert_eq!(i.still_time_us, Some(500_000));

        // the first mime item is the main picture's, marked, and nothing else is
        let r = read(&out);
        let mimes: Vec<u32> = r
            .order
            .iter()
            .copied()
            .filter(|i| &r.items[i].0 == b"mime")
            .collect();
        let main = 3 + p.first_id;
        let about = |id: u32| {
            r.refs
                .iter()
                .filter(|x| x.1 == id && &x.0 == b"cdsc")
                .map(|x| x.2.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(about(mimes[0]), [[main]]);
        assert!(text(&r.items[&mimes[0]].1).contains("GCamera:MotionPhoto=\"1\""));
        assert!(r.order.windows(2).all(|w| w[0] < w[1]), "{:?}", r.order);
        let had_main = p.xmp.iter().any(|x| x.0);
        let had_gain = p.xmp.iter().any(|x| !x.0);
        assert_eq!(mimes.len(), 1 + usize::from(had_gain));
        assert_eq!(
            text(&r.items[&mimes[0]].1).contains("Rating=\"5\""),
            had_main
        );
        if had_gain {
            assert_eq!(r.items[&mimes[1]].1, GAIN_XMP);
            assert_eq!(about(mimes[1]), [[4 + p.first_id]]);
        }
        // Samsung's pointer: "mpv2", offset, length
        let at = out
            .windows(20)
            .rposition(|w| w == b"MotionPhoto_Datampv2")
            .unwrap()
            + 20;
        let n = |i: usize| u32::from_be_bytes(out[at + i..at + i + 4].try_into().unwrap()) as u64;
        assert_eq!(
            i.video,
            Some(Span {
                offset: n(0),
                length: n(4)
            })
        );
        assert_eq!(&out[n(0) as usize + 4..][..4], b"ftyp");
    }
}

#[test]
fn samsung_to_iphone_in_every_storage_variant() {
    for mut p in photos() {
        p.exif = Some(exif("samsung", None));
        let mark = motion_xmp("image/heic", 1234, 750_000);
        if let Some(x) = p.xmp.iter_mut().find(|x| x.0) {
            x.1 = mark;
        } else {
            p.xmp.push((true, mark));
        }
        // a file that runs "until the end" cannot be followed by a clip
        if p.mdat == 2 {
            p.mdat = 0;
        }
        let src = samsung_heic(
            &p,
            &Clip {
                still: None,
                id: None,
                qt: false,
                ..Clip::default()
            },
        );
        let i = inspect(&src);
        assert_eq!(
            (i.kind, i.still_time_us),
            (Kind::SamsungHeic, Some(750_000))
        );
        let out = to_iphone(&src, &ToIphone::default()).unwrap();
        same_picture(&src, &out.still);
        assert_eq!(av(&clip_of(&src)), av(&out.video));
        for word in [&b"MotionPhoto"[..], b"Directory", b"mpvd", b"sefd"] {
            assert!(!has(&out.still, word), "{}", text(word));
        }
        let i = inspect(&out.still);
        assert_eq!((i.kind, i.issue), (Kind::IphoneStill, None));
        assert_eq!(i.content_id.as_ref(), Some(&out.content_id));
        assert_eq!(i.make.as_deref(), Some("samsung"));
        let v = inspect_video(&out.video).unwrap();
        assert_eq!(
            (v.content_id, v.still_time_us),
            (Some(out.content_id), Some(750_000))
        );
        // time and position are still in the EXIF item
        let r = read(&out.still);
        let e = &r.items.values().find(|i| &i.0 == b"Exif").unwrap().1;
        assert!(has(
            e,
            b"2026:01:02 03:04:05\0\x01\0\x01\0\x02\0\x02\0\0\0N\0"
        ));
        if p.xmp.iter().any(|x| !x.0) {
            let g = r.items.iter().find(|i| i.1.1 == GAIN_XMP).unwrap().0;
            assert!(r.refs.iter().any(|x| x.1 == *g && x.2 == [4 + p.first_id]));
        }
    }
}

#[test]
fn clips_in_every_layout_both_ways() {
    let still = Photo::default().build();
    for c in clips() {
        let movie = c.build();
        let out = to_samsung(&still, &movie, &ToSamsung::default())
            .unwrap()
            .photo;
        let clip = clip_of(&out);
        assert_eq!(
            samples(&clip),
            av(&movie),
            "only picture and sound, unchanged"
        );
        assert_eq!(&clip[4..12], b"ftypmp42");

        // back again, from a file made without the library
        let src = samsung_heic(&Photo::default(), &c);
        let pair = to_iphone(&src, &ToIphone::default()).unwrap();
        assert_eq!(av(&pair.video), av(&movie));
        assert_eq!(pair.still_time_us, Some(500_000));
        // exactly one still-image-time track with Apple's sample
        let meta: Vec<_> = samples(&pair.video)
            .into_iter()
            .filter(|t| &t.0 == b"meta")
            .collect();
        assert_eq!(meta, [(*b"meta", b"\0\0\0\x09\0\0\0\x01\xff".to_vec())]);
        assert_eq!(text(&pair.video).matches("content.identifier").count(), 1);
        assert!(text(&pair.video).contains("Maker"));
    }
}

#[test]
fn jpeg_both_ways_keeps_the_gain_map() {
    for gain in [false, true] {
        for with_xmp in [false, true] {
            for with_exif in [false, true] {
                let c = Clip {
                    still: None,
                    id: None,
                    qt: false,
                    ..Clip::default()
                };
                let e = exif("samsung", None);
                let x = motion_xmp("image/jpeg", 5, 250_000);
                let pic = jpeg(with_exif.then_some(&e), with_xmp.then_some(&x), gain);
                let src = [&pic[..], &samsung_trailer(&c.build())].concat();
                let i = inspect(&src);
                assert_eq!((i.kind, i.issue), (Kind::SamsungJpeg, None));
                assert_eq!(clip_of(&src), c.build());
                let p = to_iphone(&src, &ToIphone::default()).unwrap();
                assert_eq!(p.container, Container::Jpeg);
                assert_eq!(p.still_time_us, with_xmp.then_some(250_000));
                assert_eq!(av(&p.video), av(&c.build()));
                assert!(!has(&p.still, b"MotionPhoto") && !has(&p.still, b"SEFT"));
                check_jpeg(&pic, &p.still, gain);

                let back = to_samsung(&p.still, &p.video, &ToSamsung::default())
                    .unwrap()
                    .photo;
                assert_eq!(inspect(&back).kind, Kind::SamsungJpeg);
                assert_eq!(av(&clip_of(&back)), av(&c.build()));
                check_jpeg(&pic, &back, gain);
                // Google counts from the end of the file
                let t = text(&back);
                let at = t.rfind("Item:Length=\"").unwrap() + 13;
                let n: usize = t[at..].split('"').next().unwrap().parse().unwrap();
                assert_eq!(&back[back.len() - n + 4..][..4], b"ftyp");
            }
        }
    }
}

fn check_jpeg(old: &[u8], new: &[u8], gain: bool) {
    let pic = |d: &[u8]| {
        let a = d.windows(2).position(|w| w == [0xff, 0xdb]).unwrap();
        let end = [1, 2, 3, 0xff, 0xd9];
        let b = d[a..].windows(5).position(|w| w == end).unwrap() + 5;
        (d[a..a + b].to_vec(), a + b)
    };
    let ((p, _), (q, end)) = (pic(old), pic(new));
    assert_eq!(p, q);
    if gain {
        // follow the index to the second picture
        let m = new.windows(4).position(|w| w == b"MPF\0").unwrap() + 4;
        let n = |i: usize| u32::from_be_bytes(new[m + i..m + i + 4].try_into().unwrap()) as usize;
        assert_eq!(n(30), end, "size of the main picture");
        assert_eq!(m + n(50), end, "place of the gain map");
        assert_eq!(new[end..end + 2], [0xff, 0xd8]);
        assert_eq!(new[end + n(46) - 2..end + n(46)], [0xff, 0xd9]);
    }
}

#[test]
fn google_style_files_without_samsung_trailer() {
    let c = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    }
    .build();
    let x = motion_xmp("image/jpeg", c.len(), -1);
    let j = [jpeg(Some(&exif("Google", None)), Some(&x), true), c.clone()].concat();
    let i = inspect(&j);
    assert_eq!((i.kind, i.still_time_us), (Kind::AndroidJpeg, None));
    let p = to_iphone(&j, &ToIphone::default()).unwrap();
    assert_eq!(p.still_time_us, None);
    assert_eq!(samples(&p.video), av(&c));

    let p = Photo {
        exif: None,
        xmp: vec![(true, x)],
        ..Photo::default()
    };
    let h = [p.build(), bx(b"mpvd", &c)].concat();
    assert_eq!(inspect(&h).kind, Kind::AndroidHeic);
    let out = to_iphone(
        &h,
        &ToIphone {
            still_time_us: Some(9_999_999),
            ..ToIphone::default()
        },
    )
    .unwrap();
    // a photo without any EXIF gets some; the time is limited to the clip
    assert_eq!(inspect(&out.still).content_id, Some(out.content_id));
    assert!(inspect_video(&out.video).unwrap().still_time_us.unwrap() < 2_000_000);
}

#[test]
fn old_heic_with_the_clip_in_a_plain_trailer() {
    let c = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    }
    .build();
    let d = [
        Photo {
            exif: None,
            ..Photo::default()
        }
        .build(),
        samsung_trailer(&c),
    ]
    .concat();
    assert_eq!(inspect(&d).kind, Kind::SamsungHeic);
    let p = to_iphone(&d, &ToIphone::default()).unwrap();
    assert_eq!(samples(&p.video), av(&c));
    assert!(!has(&p.still, b"SEFT"));
    same_picture(&d[..d.len() - samsung_trailer(&c).len()], &p.still);
}

#[test]
fn incomplete_plain_and_clipless_files_are_told_apart() {
    let code = |d: &[u8]| to_iphone(d, &ToIphone::default()).unwrap_err().code();
    let sam = example("samsung.heic");
    let i = inspect(&sam);
    let v = i.video.unwrap();
    // cut inside the picture, inside the clip, and inside the trailer
    for n in [
        20_000,
        v.offset as usize + 5_000,
        sam.len() - 1,
        sam.len() - 60,
    ] {
        let i = inspect(&sam[..n]);
        assert_eq!(
            (i.kind, i.issue),
            (Kind::Damaged, Some(Error::Truncated)),
            "{n}"
        );
        assert_eq!(code(&sam[..n]), "truncated");
    }
    // cut exactly before the clip: a healthy photo that says it had one
    let n = v.offset as usize - 8;
    let i = inspect(&sam[..n]);
    assert_eq!(
        (i.kind, i.issue),
        (Kind::Ordinary, Some(Error::VideoMissing))
    );
    assert_eq!(code(&sam[..n]), "video_missing");
    // never was one
    let p = Photo {
        exif: Some(exif("samsung", None)),
        ..Photo::default()
    }
    .build();
    assert_eq!(
        (inspect(&p).kind, inspect(&p).issue),
        (Kind::Ordinary, None)
    );
    assert_eq!(code(&p), "not_motion_photo");
    assert_eq!(code(b"hello, this is not a photo"), "unknown_format");
    assert_eq!(code(b""), "unknown_format");
    // a good box around a clip that lost its index
    let mut d = Photo::default().build();
    let c = Clip::default().build();
    d.extend(bx(b"mpvd", &c[..kids(&c)[2].2]));
    assert_eq!(code(&d), "damaged");
    // JPEG: cut in the picture, in the clip, before the clip
    let c = Clip {
        qt: false,
        ..Clip::default()
    }
    .build();
    let pic = jpeg(None, Some(&motion_xmp("image/jpeg", c.len(), 1)), false);
    let j = [&pic[..], &samsung_trailer(&c)].concat();
    assert_eq!(code(&j[..pic.len() - 3]), "truncated");
    assert_eq!(code(&j[..pic.len() + 700]), "truncated");
    assert_eq!(code(&pic), "video_missing");
}

#[test]
fn pairs_that_do_not_belong_together() {
    let still = Photo::default().build();
    let other = "AAAAAAAA-2222-3333-4444-555555555555".to_string();
    let any = ToSamsung {
        allow_mismatch: true,
        ..ToSamsung::default()
    };
    for (id, code) in [(Some(other), "pair_mismatch"), (None, "pair_id_missing")] {
        let m = Clip {
            id,
            ..Clip::default()
        }
        .build();
        assert_eq!(
            to_samsung(&still, &m, &ToSamsung::default())
                .unwrap_err()
                .code(),
            code
        );
        to_samsung(&still, &m, &any).unwrap();
    }
    let m = Clip::default().build();
    let done = to_samsung(&still, &m, &any).unwrap().photo;
    assert_eq!(
        to_samsung(&done, &m, &any).unwrap_err().code(),
        "already_motion_photo"
    );
    assert_eq!(
        to_samsung(&m, &m, &any).unwrap_err().code(),
        "unknown_format"
    );
    assert_eq!(
        to_samsung(&still, &still, &any).unwrap_err().code(),
        "unknown_format"
    );
    let bad = ToIphone {
        content_id: Some("x".into()),
        ..ToIphone::default()
    };
    assert_eq!(
        to_iphone(&done, &bad).unwrap_err().code(),
        "invalid_content_id"
    );
}

#[test]
fn features_that_cannot_be_rewritten_are_refused() {
    let m = Clip::default().build();
    let run = |d: &[u8]| to_samsung(d, &m, &ToSamsung::default()).unwrap_err().code();
    let good = Photo::default().build();
    let at = |what: &[u8]| good.windows(what.len()).position(|w| w == what).unwrap();
    let iloc = at(b"iloc") + 4;
    // first entry: id, method, data reference
    for (off, val) in [(0, 3), (iloc + 11, 3), (iloc + 13, 1), (iloc + 4, 0x40)] {
        let mut d = good.clone();
        let p = if off == 0 { iloc } else { off };
        d[p] = val;
        assert_eq!(run(&d), "unsupported", "{off}");
    }
    let mut d = good.clone();
    d[iloc + 4] = 0x35;
    assert_eq!(run(&d), "damaged");
}

#[test]
fn examples_and_repeatability() {
    let sam = example("samsung.heic");
    let a = to_iphone(&sam, &ToIphone::default()).unwrap();
    assert_eq!(a, to_iphone(&sam, &ToIphone::default()).unwrap());
    same_picture(&sam, &a.still);
    assert_eq!(av(&clip_of(&sam)), av(&a.video));
    let (h, m) = (example("apple.HEIC"), example("apple.MOV"));
    let b = to_samsung(&h, &m, &ToSamsung::default()).unwrap().photo;
    same_picture(&h, &b);
    assert_eq!(samples(&clip_of(&b)), av(&m));
    // there and back: still the same picture and clip
    let c = to_iphone(&b, &ToIphone::default()).unwrap();
    same_picture(&h, &c.still);
    assert_eq!(av(&c.video), av(&m));
}

#[test]
fn quick_look_agrees_with_the_full_one() {
    let quick = |d: &[u8]| {
        let h = &d[..d.len().min(QUICK_HEAD)];
        inspect_quick(h, &d[d.len().saturating_sub(QUICK_TAIL)..], d.len() as u64)
    };
    let c = Clip {
        qt: false,
        ..Clip::default()
    };
    let j = [jpeg(None, None, true), samsung_trailer(&c.build())].concat();
    let sam = example("samsung.heic");
    for d in [&sam, &j] {
        let (q, i) = (quick(d), inspect(d));
        assert_eq!((q.kind, q.video), (Some(i.kind), i.video));
    }
    // works from the ends alone
    let q = inspect_quick(&sam[..64], &sam[sam.len() - 200..], sam.len() as u64);
    assert_eq!(q.kind, Some(Kind::SamsungHeic));
    assert_eq!(
        quick(&Photo::default().build()).kind,
        Some(Kind::IphoneStill)
    );
    assert_eq!(quick(&jpeg(None, None, false)).kind, Some(Kind::Ordinary));
    assert_eq!(
        quick(b"\x89PNG\r\n\x1a\n00000000").kind,
        Some(Kind::Ordinary)
    );
    // never a wrong "ordinary" for a cut file
    assert_eq!(quick(&sam[..sam.len() - 9]).kind, None);
    assert_eq!(quick(&j[..j.len() - 9]).kind, None);
}

#[test]
fn files_are_written_whole_and_never_replaced() {
    let dir = std::env::temp_dir().join(format!("stillmoves-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = |n: &str| dir.join(n);
    let sam = example("samsung.heic");
    std::fs::write(p("a.heic"), &sam).unwrap();
    let o = ToIphone::default();
    let w = to_iphone_file(&p("a.heic"), &p("a.HEIC.out"), &p("a.MOV"), &o).unwrap();
    let m = to_iphone(&sam, &o).unwrap();
    assert_eq!(
        (w.outcome, w.content_id),
        (Outcome::Written, Some(m.content_id))
    );
    assert_eq!(std::fs::read(p("a.HEIC.out")).unwrap(), m.still);
    assert_eq!(std::fs::read(p("a.MOV")).unwrap(), m.video);
    // the second output is taken by another file: neither file may appear
    std::fs::write(p("other.MOV"), b"mine").unwrap();

    let e = to_iphone_file(&p("a.heic"), &p("new"), &p("other.MOV"), &o).unwrap_err();
    assert_eq!(e, Error::OutputExists);
    assert!(!p("new").exists());
    // both outputs have the same name
    assert_eq!(
        to_iphone_file(&p("a.heic"), &p("x"), &p("x"), &o).unwrap_err(),
        Error::OutputExists
    );
    assert!(!p("x").exists());
    to_samsung_file(
        &p("a.HEIC.out"),
        &p("a.MOV"),
        &p("b.heic"),
        &ToSamsung::default(),
    )
    .unwrap();
    assert_eq!(inspect_file(&p("b.heic")).unwrap().kind, Kind::SamsungHeic);
    assert_eq!(std::fs::read(p("a.heic")).unwrap(), sam);
    let mut left: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    left.sort();
    assert_eq!(
        left,
        ["a.HEIC.out", "a.MOV", "a.heic", "b.heic", "other.MOV"]
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---- Findings of the independent review of 2026-12-21, in its order ----

fn codes(list: &[Notice]) -> Vec<(&str, bool)> {
    list.iter().map(|n| (n.code, n.important)).collect()
}

#[test]
fn review_1_lost_samsung_data_is_reported_and_kept_where_possible() {
    let clip = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    }
    .build();
    let extra: Vec<(u16, &str, &[u8])> = vec![
        (0x0a01, "Image_UTC_Data", b"1767323045000"),
        (0x0101, "SoundShot_000", &[1; 5000]),
        (0x0ab1, "DualShot_DepthMap_1", &[2; 25000]),
        (0x0ba1, "PhotoEditor_Re_Edit_Data", b"{}"),
        (0x0c81, "Watermark_Info", b"w"),
        (0x0fff, "Something_New", b"?"),
    ];
    let want = [
        ("samsung_note", false),
        ("samsung_sound", true),
        ("samsung_depth", true),
        ("samsung_edit", true),
        ("samsung_note", false),
        ("samsung_other", true),
    ];
    let with = |blocks: &[(u16, &'static str, Vec<u8>)]| {
        let mut all = extra.clone();
        all.extend(blocks.iter().map(|b| (b.0, b.1, &b.2[..])));
        trailer(&all)
    };
    // JPEG
    let e = exif("samsung", None);
    let pic = jpeg(Some(&e), None, true);
    let j = [
        &pic[..],
        &with(&[(0x0a30, "MotionPhoto_Data", clip.clone())]),
    ]
    .concat();
    let r = to_iphone(&j, &ToIphone::default()).unwrap().report;
    assert_eq!(codes(&r.dropped), want);
    assert!(!r.lossless_enough());
    assert_eq!(r.dropped[2].detail, "DualShot_DepthMap_1 (25000 bytes)");
    // HEIC
    let mut h = Photo {
        exif: Some(e),
        ..Photo::default()
    }
    .build();
    let at = h.len() as u32 + 8;
    let p = [&b"mpv2"[..], &be(&[at, clip.len() as u32])].concat();
    let sefd = bx(b"sefd", &with(&[(0x0a30, "MotionPhoto_Data", p)]));
    h.extend(bx(b"mpvd", &[clip.clone(), sefd].concat()));
    let r = to_iphone(&h, &ToIphone::default()).unwrap().report;
    assert_eq!(codes(&r.dropped), want);
    // only trivial entries: no reason to keep the original
    let plain = [
        &pic[..],
        &trailer(&[
            (0x0a01, "Image_UTC_Data", b"1"),
            (0x0a30, "MotionPhoto_Data", &clip),
        ]),
    ]
    .concat();
    let r = to_iphone(&plain, &ToIphone::default()).unwrap().report;
    assert_eq!(
        (codes(&r.dropped), r.lossless_enough()),
        (vec![("samsung_note", false)], true)
    );

    // towards Samsung the same entries simply stay
    let any = ToSamsung {
        allow_mismatch: true,
        ..ToSamsung::default()
    };
    for still in [
        [&pic[..], &with(&[])].concat(),
        [Photo::default().build(), with(&[])].concat(),
    ] {
        let out = to_samsung(&still, &Clip::default().build(), &any).unwrap();
        for (_, name, value) in &extra {
            assert!(
                has(&out.photo, &[name.as_bytes(), value].concat()),
                "{name}"
            );
        }
        assert!(
            !out.report
                .dropped
                .iter()
                .any(|d| d.code.starts_with("samsung"))
        );
    }
}

#[test]
fn review_1_replaced_maker_note_is_reported() {
    // turn the Apple note of the sample into somebody else's
    let foreign = |make: &str| {
        let mut e = exif(make, Some(ID));
        let at = e.windows(9).position(|w| w == b"Apple iOS").unwrap();
        e[at..at + 9].copy_from_slice(b"\x07\0\x01\0\x07\0\x04\0\0");
        e
    };
    let clip = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    };
    for (make, important) in [("samsung", false), ("Google", true)] {
        let d = samsung_heic(
            &Photo {
                exif: Some(foreign(make)),
                ..Photo::default()
            },
            &clip,
        );
        let r = to_iphone(&d, &ToIphone::default()).unwrap().report;
        assert_eq!(codes(&r.dropped), [("maker_note", important)]);
    }
}

#[test]
fn review_2_gain_map_index_is_right_when_changes_cancel_out() {
    // EXIF, MPF, XMP in this order; vary the XMP so that at some length it shrinks by what EXIF grows
    let clip = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    }
    .build();
    let e = exif("samsung", None);
    let mut cancelled = false;
    for n in 0..200 {
        let x = format!(
            "<r:RDF xmlns:r=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><r:Description xmlns:G=\"http://ns.google.com/photos/1.0/camera/\" G:MotionPhoto=\"1\" G:MotionPhotoPresentationTimestampUs=\"{}5\"/></r:RDF>",
            "0".repeat(n)
        );
        let first = jpeg(Some(&e), None, true);
        // put the XMP segment behind the index and correct the index by hand
        let m = first.windows(4).position(|w| w == b"MPF\0").unwrap() + 4;
        let end = m - 8 + 2 + u16::from_be_bytes([first[m - 6], first[m - 5]]) as usize;
        let body = [b"http://ns.adobe.com/xap/1.0/\0", x.as_bytes()].concat();
        let seg = [
            &[0xff, 0xe1][..],
            &(body.len() as u16 + 2).to_be_bytes(),
            &body,
        ]
        .concat();
        let mut d = [&first[..end], &seg, &first[end..]].concat();
        for at in [30, 50] {
            let v =
                u32::from_be_bytes(d[m + at..m + at + 4].try_into().unwrap()) + seg.len() as u32;
            d[m + at..m + at + 4].copy_from_slice(&v.to_be_bytes());
        }
        let out = to_iphone(
            &[&d[..], &samsung_trailer(&clip)].concat(),
            &ToIphone::default(),
        )
        .unwrap();
        check_jpeg(&d, &out.still, true);
        cancelled |= out.still.len() == d.len();
    }
    assert!(cancelled, "the interesting case was not among them");
}

#[test]
fn review_3_image_sequences_are_refused() {
    let c = Clip::default().build();
    let seq = [
        Photo::default().build(),
        bx(b"moov", part(&c, b"moov").unwrap()),
    ]
    .concat();
    let e = to_samsung(&seq, &c, &ToSamsung::default()).unwrap_err();
    assert_eq!(e, Error::Unsupported("image sequence"));
    let both = [seq, bx(b"mpvd", &c)].concat();
    let e = to_iphone(&both, &ToIphone::default()).unwrap_err();
    assert_eq!(e, Error::Unsupported("image sequence"));
}

#[test]
fn review_4_property_and_group_lists_with_64_bit_length() {
    let m = Clip::default().build();
    let make = |big_lists| {
        let xmp = vec![(false, GAIN_XMP.to_vec())];
        let p = Photo {
            big_lists,
            xmp,
            ..Photo::default()
        };
        to_samsung(&p.build(), &m, &ToSamsung::default())
            .unwrap()
            .photo
    };
    // the result is the same as from an ordinary file, so nothing was shifted
    assert!(make(true) == make(false));
    let d = make(true);
    let meta = &part(&d, b"meta").unwrap()[4..];
    let iprp = part(meta, b"iprp").unwrap();
    assert!(part(iprp, b"ipco").is_some() && part(iprp, b"ipma").is_some());
    // the group named the gain map's XMP (6), which now has number 7
    let altr = part(part(meta, b"grpl").unwrap(), b"altr").unwrap();
    assert_eq!(altr, be(&[0, 900, 2, 3, 7]));
}

#[test]
fn review_5_hdr_jpeg_cut_in_its_second_picture() {
    let d = jpeg(Some(&exif("Apple", Some(ID))), None, true);
    let main = d
        .windows(5)
        .position(|w| w == [1, 2, 3, 0xff, 0xd9])
        .unwrap()
        + 5;
    let any = ToSamsung::default();
    let m = Clip::default().build();
    assert_eq!(inspect(&d).issue, None);
    for n in main..d.len() {
        let i = inspect(&d[..n]);
        assert_eq!(
            (i.kind, i.issue),
            (Kind::Damaged, Some(Error::Truncated)),
            "{n}"
        );
        assert_eq!(to_samsung(&d[..n], &m, &any).unwrap_err(), Error::Truncated);
    }
    // a Google-style file cut inside its clip
    let c = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    }
    .build();
    let x = motion_xmp("image/jpeg", c.len(), -1);
    let g = [jpeg(None, Some(&x), true), c].concat();
    assert_eq!(inspect(&g).kind, Kind::AndroidJpeg);
    assert_eq!(inspect(&g[..g.len() - 100]).issue, Some(Error::Truncated));
}

#[test]
fn review_6_interrupted_conversions_are_recognised() {
    let dir = std::env::temp_dir().join(format!("stillmoves-resume-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = |n: &str| dir.join(n);
    std::fs::write(p("a.heic"), example("samsung.heic")).unwrap();
    let o = ToIphone::default();
    let run = || to_iphone_file(&p("a.heic"), &p("o.HEIC"), &p("o.MOV"), &o).map(|s| s.outcome);
    assert_eq!(run(), Ok(Outcome::Written));
    assert_eq!(run(), Ok(Outcome::AlreadyDone));
    // what an interruption between the two names leaves
    let still = std::fs::read(p("o.HEIC")).unwrap();
    std::fs::remove_file(p("o.HEIC")).unwrap();
    std::fs::write(p(".stillmoves-1-1.part"), &still[..100]).unwrap();
    assert_eq!(run(), Ok(Outcome::Resumed));
    assert_eq!(std::fs::read(p("o.HEIC")).unwrap(), still);
    // empty or incomplete files under the real name are not mistaken for a result, and not touched
    for left in [&still[..0], &still[..still.len() - 1]] {
        std::fs::write(p("o.HEIC"), left).unwrap();
        assert_eq!(run(), Err(Error::OutputExists));
        assert_eq!(std::fs::read(p("o.HEIC")).unwrap(), left);
    }
    let hour = std::time::Duration::from_secs(3600);
    assert_eq!(remove_leftovers(&dir, hour), Ok(0));
    assert_eq!(remove_leftovers(&dir, std::time::Duration::ZERO), Ok(1));
    assert!(p("a.heic").exists() && p("o.MOV").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `lpcm` as AVFoundation writes it.
fn lpcm(rate: f64, bits: u32, flags: u32) -> Vec<u8> {
    let mut b = vec![
        0, 0, 0, 0, 0, 0, 0, 1, 0, 2, 0, 0, 0, 0, 0, 0, 0, 3, 0, 16, 0xff, 0xfe, 0, 0,
    ];
    b.extend(be(&[0x10000, 72]));
    b.extend(rate.to_bits().to_be_bytes());
    b.extend(be(&[2, 0x7f00_0000, bits, flags, bits / 4, 1]));
    bx(b"lpcm", &b)
}

#[test]
fn review_7_sound_that_would_fall_silent_is_refused() {
    let still = Photo::default().build();
    let run = |entry: Vec<u8>| {
        let m = Clip {
            sound_entry: Some(entry),
            ..Clip::default()
        }
        .build();
        to_samsung(&still, &m, &ToSamsung::default()).map(|p| clip_of(&p.photo))
    };
    const NO: Error = Error::Unsupported("sound format the other phone cannot play");
    for (rate, bits, flags) in [
        (48000., 24, 12),
        (96000., 16, 12),
        (48000., 32, 9),
        (f64::NAN, 16, 12),
    ] {
        assert_eq!(run(lpcm(rate, bits, flags)), Err(NO), "{rate} {bits}");
    }
    let c = run(lpcm(44100., 16, 12)).unwrap();
    let at = c.windows(4).position(|w| w == b"sowt").unwrap();
    assert_eq!(
        c[at + 4..][..28],
        [
            0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0, 16, 0, 0, 0, 0, 0xac, 0x44, 0,
            0
        ]
    );
    assert!(
        run(lpcm(48000., 16, 14))
            .unwrap()
            .windows(4)
            .any(|w| w == b"twos")
    );
}

#[test]
fn review_8_video_an_iphone_cannot_play_is_refused() {
    let make = |k: &[u8; 4]| {
        let c = Clip {
            video_kind: *k,
            still: None,
            id: None,
            qt: false,
            ..Clip::default()
        };
        to_iphone(&samsung_heic(&Photo::default(), &c), &ToIphone::default()).map(|_| ())
    };
    const NO: Error = Error::Unsupported("video format the other phone cannot play");
    assert_eq!((make(b"hvc1"), make(b"avc1")), (Ok(()), Ok(())));
    assert_eq!((make(b"hev1"), make(b"av01")), (Err(NO), Err(NO)));
}

#[test]
fn review_9_many_items_take_linear_time() {
    let many = |n: u32| {
        let infe = |id: u32, kind: &[u8]| {
            bx(
                b"infe",
                &[&[3, 0, 0, 0][..], &be(&[id]), &[0, 0], kind].concat(),
            )
        };
        let mut iinf = [&[1, 0, 0, 0][..], &be(&[n]), &infe(1, b"hvc1\0")].concat();
        let mut iref = vec![1, 0, 0, 0];
        for id in 2..=n {
            iinf.extend(infe(id, b"mime\0application/rdf+xml\0"));
            iref.extend(bx(b"cdsc", &[be(&[id]), vec![0, 1], be(&[id])].concat()));
        }
        let iloc = [
            &[2, 0, 0, 0, 0x44, 0][..],
            &be(&[1, 1]),
            &[0; 4],
            &[0, 1],
            &be(&[8, 8]),
        ]
        .concat();
        let meta = [
            vec![0; 4],
            bx(b"pitm", &[0, 0, 0, 0, 0, 1]),
            bx(b"iinf", &iinf),
            bx(b"iref", &iref),
            bx(b"iloc", &iloc),
        ];
        [
            bx(b"ftyp", b"heic\0\0\0\0mif1heic"),
            bx(b"meta", &meta.concat()),
        ]
        .concat()
    };
    let start = std::time::Instant::now();
    let d = many(20_000);
    assert_eq!(inspect(&d).issue, None);
    let _ = to_samsung(
        &d,
        &Clip::default().build(),
        &ToSamsung {
            allow_mismatch: true,
            ..ToSamsung::default()
        },
    );
    assert_eq!(
        inspect(&many(80_000)).issue,
        Some(Error::Unsupported("too many items"))
    );
    // XMP with very many list entries, and with very many attributes
    let li = "<rdf:li><Container:Item Item:Semantic=\"MotionPhoto\"/></rdf:li>".repeat(60_000);
    let x = String::from_utf8(motion_xmp("image/heic", 1, 1))
        .unwrap()
        .replace("<rdf:Seq>", &format!("<rdf:Seq>{li}"));
    let a: String = (0..100_000).map(|i| format!(" x:a{i}=\"1\"")).collect();
    let y = String::from_utf8(motion_xmp("image/heic", 1, 1))
        .unwrap()
        .replace("<rdf:Seq>", &format!("<rdf:Seq{a}>"));
    let clip = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    };
    let conv = |x: String| {
        let p = Photo {
            xmp: vec![(true, x.into_bytes())],
            ..Photo::default()
        };
        to_iphone(&samsung_heic(&p, &clip), &ToIphone::default())
    };
    assert!(conv(x).is_ok());
    assert_eq!(conv(y).unwrap_err().code(), "unsupported");
    assert!(start.elapsed().as_secs_f32() < 2.0, "{:?}", start.elapsed());
}

#[test]
fn review_extra_movie_details_and_missing_time() {
    let keys = vec![
        "com.apple.quicktime.location.ISO6709",
        "com.apple.quicktime.creationdate",
        "com.apple.quicktime.live-photo.vitality-score",
        "my.own.note",
    ];
    let m = Clip {
        keys,
        ..Clip::default()
    }
    .build();
    let r = to_samsung(&Photo::default().build(), &m, &ToSamsung::default())
        .unwrap()
        .report;
    // "make" is in every sample clip. The sample photo has camera and time, but only half a position.
    let want = [
        ("movie_device", false),
        ("movie_location", true),
        ("movie_time", false),
        ("movie_tag", false),
        ("movie_tag", true),
        ("movie_track", false),
    ];
    assert_eq!((codes(&r.dropped), r.hints.len()), (want.to_vec(), 0));
    let bare = Photo {
        exif: None,
        ..Photo::default()
    }
    .build();
    let any = ToSamsung {
        allow_mismatch: true,
        ..ToSamsung::default()
    };
    let r = to_samsung(&bare, &m, &any).unwrap().report;
    assert_eq!(codes(&r.hints), [("no_capture_time", false)]);
    assert!(codes(&r.dropped).contains(&("movie_time", true)));
}

#[test]
fn a_source_that_changes_during_the_conversion_is_caught() {
    use std::cell::Cell;
    /// Returns other picture bytes from the `n`th read of the middle of the file on.
    struct Moody(Vec<u8>, Cell<u32>);
    impl Source for Moody {
        fn size(&self) -> u64 {
            self.0.len() as u64
        }
        fn read_at(&self, at: u64, buf: &mut [u8]) -> Result<()> {
            (&self.0[..]).read_at(at, buf)?;
            if buf.len() > 900 {
                self.1.set(self.1.get() + 1);
                if self.1.get() == 4 {
                    buf[500] ^= 1;
                }
            }
            Ok(())
        }
    }
    let clip = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    };
    let s = Moody(samsung_heic(&Photo::default(), &clip), Cell::new(0));
    // the first plan reads each large part several times; one flipped bit in one of them must be noticed
    let e = plan_iphone(&s, &ToIphone::default())
        .map(|_| ())
        .unwrap_err();
    assert_eq!(e.code(), "self_check", "{e}");
}

#[test]
fn samsung_edit_record_matters_only_if_the_photo_was_edited() {
    let clip = Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    }
    .build();
    let pic = jpeg(Some(&exif("samsung", None)), None, false);
    let run = |edit: &[u8]| {
        let t = trailer(&[
            (0x0ba1, "PhotoEditor_Re_Edit_Data", edit),
            (0x0ba1, "Original_Path_Hash_Key", b"0123abcd/42"),
            (0x0a30, "MotionPhoto_Data", &clip),
        ]);
        let r = to_iphone(&[&pic[..], &t].concat(), &ToIphone::default())
            .unwrap()
            .report;
        // both are always listed; the path fingerprint matters exactly if the photo may have been edited
        assert_eq!(r.dropped.len(), 2);
        assert_eq!(codes(&r.dropped)[1], codes(&r.dropped)[0]);
        assert_eq!(codes(&r.dropped)[0].0, "samsung_edit");
        assert_eq!(r.lossless_enough(), !r.dropped[0].important);
        r.dropped[0].important
    };
    assert!(!run(
        br#"{"originalPath":"\/data\/x.heic","isNotReEdit":true,"sepVersion":"140100"}"#
    ));
    assert!(run(
        br#"{"originalPath":"\/data\/x.heic","isNotReEdit":false}"#
    ));
    assert!(run(br#"{"originalPath":"\/data\/x.heic"}"#));
    assert!(run(br#"{"isNotReEdit":true"#));
    assert!(run(b""));
    // any other field, even an empty one, may describe an edit
    assert!(run(
        br#"{"clipInfoValue":"{}","isNotReEdit":true,"filterValue":"warm"}"#
    ));
    // the fingerprint without a record
    let t = trailer(&[
        (0x0ba1, "Original_Path_Hash_Key", b"0123abcd/42"),
        (0x0a30, "MotionPhoto_Data", &clip),
    ]);
    let r = to_iphone(&[&pic[..], &t].concat(), &ToIphone::default())
        .unwrap()
        .report;
    assert_eq!(codes(&r.dropped), [("samsung_edit", true)]);
}

// ---- Second round ----

fn plain_clip() -> Clip {
    Clip {
        still: None,
        id: None,
        qt: false,
        ..Clip::default()
    }
}

#[test]
fn round2_1_two_clips_are_refused() {
    const TWO: Error = Error::Unsupported("photo with more than one clip");
    let c = plain_clip();
    let one = samsung_heic(&Photo::default(), &c);
    let second = [one, bx(b"mpvd", &c.build())].concat();
    assert_eq!(to_iphone(&second, &ToIphone::default()).unwrap_err(), TWO);
    assert_eq!(inspect(&second).issue, Some(TWO));
    // two different clips in the trailer of a JPEG
    let pic = jpeg(None, None, false);
    let other = Clip {
        sound: false,
        ..c.clone()
    }
    .build();
    let t = trailer(&[
        (0x0a30, "MotionPhoto_Data", &c.build()),
        (0x0a30, "MotionPhoto_Data", &other),
    ]);
    assert_eq!(
        to_iphone(&[pic, t].concat(), &ToIphone::default()).unwrap_err(),
        TWO
    );
}

#[test]
fn round2_1_everything_left_out_of_a_movie_is_listed() {
    let keys = |list: &[&str]| {
        let mut k = be(&[0, list.len() as u32]);
        let mut v = Vec::new();
        for (i, n) in list.iter().enumerate() {
            k.extend([&be(&[n.len() as u32 + 8])[..], b"mdta", n.as_bytes()].concat());
            v.extend(bx(
                &(i as u32 + 1).to_be_bytes(),
                &bx(b"data", &be(&[1, 0, 0])),
            ));
        }
        let h = bx(b"hdlr", &[&[0; 8], &b"mdta"[..], &[0; 14]].concat());
        bx(
            b"meta",
            &[h, bx(b"keys", &k), bx(b"ilst", &v), bx(b"zzzz", b"?")].concat(),
        )
    };
    let lens = [
        "com.apple.quicktime.camera.lens_model",
        "com.apple.quicktime.camera.focal_length.35mm_equivalent",
        "com.apple.quicktime.camera.lens_irisfnumber",
    ];
    let itunes = bx(
        b"meta",
        &[
            vec![0; 4],
            bx(b"hdlr", &[&[0; 8], &b"mdir"[..], &[0; 13]].concat()),
            bx(b"ilst", &bx(b"\xa9nam", b"title")),
        ]
        .concat(),
    );
    let udta = bx(b"udta", &[bx(b"\xa9cmt", b"note"), itunes].concat());
    let track_boxes = [bx(b"tapt", b""), keys(&lens), udta].concat();
    let m = Clip {
        track_boxes,
        ..Clip::default()
    }
    .build();
    let r = to_samsung(&Photo::default().build(), &m, &ToSamsung::default())
        .unwrap()
        .report;
    let got: Vec<_> = r
        .dropped
        .iter()
        .map(|d| (d.code, d.detail.as_str(), d.important))
        .collect();
    let v = |s: &str| format!("vide track 1: {s}");
    let want = [
        (
            "movie_device",
            "com.apple.quicktime.make".to_string(),
            false,
        ),
        ("movie_layout", v("tapt"), false),
        ("movie_lens", v(lens[0]), false),
        ("movie_lens", v(lens[1]), false),
        ("movie_lens", v(lens[2]), false),
        ("movie_tag", v("zzzz"), true),
        ("movie_tag", v("\u{a9}nam"), true),
        ("movie_tag", v("\u{a9}cmt"), true),
        (
            "movie_track",
            "meta track 3: com.apple.quicktime.still-image-time".into(),
            false,
        ),
    ];
    let mut want: Vec<_> = want.iter().map(|w| (w.0, w.1.as_str(), w.2)).collect();
    let mut got = got;
    want.sort();
    got.sort();
    assert_eq!(got, want);
}

#[test]
fn round2_1_unknown_boxes_stay_in_the_clip() {
    let c = Clip::default().build();
    let padded = [
        &c[..],
        &bx(b"free", b"HIDDEN-1"),
        &bx(b"wide", b"HIDDEN-2"),
        &bx(b"what", b"HIDDEN-3"),
    ]
    .concat();
    let out = to_samsung(&Photo::default().build(), &padded, &ToSamsung::default())
        .unwrap()
        .photo;
    let back = to_iphone(&out, &ToIphone::default()).unwrap().video;
    for d in [&out, &back] {
        for w in [b"HIDDEN-1", b"HIDDEN-2", b"HIDDEN-3"] {
            assert!(has(d, w), "{}", text(w));
        }
    }
}

/// AAC as QuickTime describes it: version 1, decoder setup inside `wave`, channel layout behind it.
fn quicktime_aac(rate_field: u32) -> Vec<u8> {
    let mut b = vec![
        0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 0, 0, 2, 0, 16, 0xff, 0xfe, 0, 0,
    ];
    b.extend(be(&[rate_field, 1024, 0, 0, 2]));
    let esds = bx(b"esds", b"\0\0\0\0decoder setup");
    b.extend(bx(
        b"wave",
        &[bx(b"frma", b"mp4a"), esds, bx(&[0; 4], b"")].concat(),
    ));
    b.extend(bx(b"chan", b"layout"));
    bx(b"mp4a", &b)
}

#[test]
fn round2_2_high_rate_aac_is_refused_and_layouts_are_kept() {
    let run = |entry| {
        let m = Clip {
            sound_entry: Some(entry),
            ..Clip::default()
        }
        .build();
        to_samsung(&Photo::default().build(), &m, &ToSamsung::default()).map(|p| clip_of(&p.photo))
    };
    let c = run(quicktime_aac(48_000 << 16)).unwrap();
    let at = c.windows(4).position(|w| w == b"mp4a").unwrap();
    assert_eq!(c[at + 12..at + 14], [0, 0], "plain version");
    assert!(
        has(&c[at..at + 90], b"esds\0\0\0\0decoder setup") && has(&c[at..at + 90], b"chanlayout")
    );
    assert!(!has(&c, b"wave"));
    let e = run(quicktime_aac(0)).unwrap_err();
    assert_eq!(
        e,
        Error::Unsupported("sound format the other phone cannot play")
    );
}

#[test]
fn round2_3_names_are_compared_whole() {
    let keys = vec![
        "com.apple.quicktime.description",
        "com.apple.quicktime.title",
        "com.apple.quicktime.comment",
        "com.apple.quicktime.keywords",
        "com.vendor.xyz.usernote",
        "com.vendor.modelnotes",
        "com.vendor.birthday",
    ];
    let m = Clip {
        keys,
        ..Clip::default()
    }
    .build();
    let r = to_samsung(&Photo::default().build(), &m, &ToSamsung::default())
        .unwrap()
        .report;
    let tags = codes(&r.dropped)
        .into_iter()
        .filter(|c| *c == ("movie_tag", true))
        .count();
    assert_eq!(tags, 7);
}

#[test]
fn round2_4_the_only_time_is_moved_into_exif() {
    let c = plain_clip().build();
    let run = |exif: Option<&[u8]>, stamp: &[u8]| {
        let t = trailer(&[
            (0x0a01, "Image_UTC_Data", stamp),
            (0x0a30, "MotionPhoto_Data", &c),
        ]);
        to_iphone(&[jpeg(exif, None, true), t].concat(), &ToIphone::default()).unwrap()
    };
    // EXIF with a camera name but no date
    let mut bare = exif("samsung", None);
    let at = bare
        .windows(19)
        .position(|w| w == b"2026:01:02 03:04:05")
        .unwrap();
    bare[at..at + 19].copy_from_slice(b"0000:00:00 00:00:00");
    for e in [None, Some(&bare[..])] {
        let p = run(e, b"1693475235561");
        assert!(has(&p.still, b"2023:08:31 09:47:15\0") && has(&p.still, b"+00:00\0"));
        assert_eq!(codes(&p.report.hints), [("time_from_samsung_data", false)]);
        assert_eq!(codes(&p.report.dropped), [("samsung_note", false)]);
        // what cannot be understood is a loss
        for odd in [
            &b"yesterday"[..],
            b"1735783445",
            b"0",
            b"-5",
            b"4102444800000",
        ] {
            let p = run(e, odd);
            assert_eq!(codes(&p.report.hints), [("no_capture_time", false)]);
            assert_eq!(codes(&p.report.dropped), [("samsung_note", true)]);
        }
    }
    // a photo with its own time keeps it
    let p = run(Some(&exif("samsung", None)), b"1693475235561");
    assert!(has(&p.still, b"2026:01:02 03:04:05\0") && !has(&p.still, b"2023:08:31"));
    assert!(p.report.hints.is_empty() && p.report.lossless_enough());
}

#[test]
fn round2_6_good_photos_with_small_flaws_are_converted() {
    // position directory out of reach
    let mut e = exif("samsung", None);
    let at = e.windows(2).position(|w| w == [0x25, 0x88]).unwrap() + 8;
    e[at..at + 4].copy_from_slice(&0x00ff_ffffu32.to_le_bytes());
    let c = plain_clip();
    let d = samsung_heic(
        &Photo {
            exif: Some(e.clone()),
            ..Photo::default()
        },
        &c,
    );
    let i = inspect(&d);
    assert_eq!((i.make.as_deref(), i.issue), (Some("samsung"), None));
    let p = to_iphone(&d, &ToIphone::default()).unwrap();
    let r = read(&p.still);
    let new = &r.items.values().find(|i| &i.0 == b"Exif").unwrap().1;
    assert!(
        has(new, &[0x25, 0x88, 4, 0, 1, 0, 0, 0, 0xff, 0xff, 0xff, 0]),
        "pointer kept as it was"
    );

    // the directory that must hold the identifier out of reach: same reason before and during
    let at = e.windows(2).position(|w| w == [0x69, 0x87]).unwrap() + 8;
    e[at..at + 4].copy_from_slice(&0x00ff_ffffu32.to_le_bytes());
    let photo = Photo {
        exif: Some(e),
        ..Photo::default()
    };
    let d = samsung_heic(&photo, &c);
    let why = to_iphone(&d, &ToIphone::default()).unwrap_err();
    assert_eq!((why.code(), inspect(&d).issue), ("unsupported", Some(why)));
    // towards Samsung nothing has to be written there
    let any = ToSamsung {
        allow_mismatch: true,
        ..ToSamsung::default()
    };
    to_samsung(&photo.build(), &Clip::default().build(), &any).unwrap();

    // index claims a longer gain map than there is, trailer behind it
    let pic = jpeg(Some(&exif("samsung", None)), None, true);
    let m = pic.windows(4).position(|w| w == b"MPF\0").unwrap() + 4 + 46;
    for more in [500, 10_000_000] {
        let mut long = pic.clone();
        let n = u32::from_be_bytes(long[m..m + 4].try_into().unwrap()) + more;
        long[m..m + 4].copy_from_slice(&n.to_be_bytes());
        let p = to_iphone(
            &[long, samsung_trailer(&c.build())].concat(),
            &ToIphone::default(),
        )
        .unwrap();
        check_jpeg(&pic, &p.still, true);
        assert_eq!(codes(&p.report.hints), [("hdr_index_corrected", false)]);
        assert!(codes(&p.report.dropped).contains(&("hdr_index", true)));
        assert!(!p.report.lossless_enough());
        assert_eq!(inspect(&p.still).issue, None);
    }
}

#[test]
fn round2_5_apple_maker_note_entries_survive() {
    // a photo whose Apple note has HDR settings but no identifier yet
    let mut e = exif("Apple", Some(ID));
    let at = e.windows(9).position(|w| w == b"Apple iOS").unwrap();
    // turn the identifier entry into another one: tag 0x0040
    e[at + 16..at + 18].copy_from_slice(&[0, 0x40]);
    let photo = Photo {
        exif: Some(e),
        ..Photo::default()
    };
    let d = samsung_heic(&photo, &plain_clip());
    let p = to_iphone(&d, &ToIphone::default()).unwrap();
    let r = read(&p.still);
    let new = &r.items.values().find(|i| &i.0 == b"Exif").unwrap().1;
    let at = new.windows(9).rposition(|w| w == b"Apple iOS").unwrap();
    assert_eq!(
        new[at + 14..at + 18],
        [0, 2, 0, 0x11],
        "two entries, in order"
    );
    let n = u32::from_be_bytes(new[at + 36..at + 40].try_into().unwrap()) as usize;
    assert_eq!(new[at + 28..at + 30], [0, 0x40]);
    assert_eq!(&new[at + n..at + n + 36], ID.as_bytes());
    assert_eq!(inspect(&p.still).content_id, Some(p.content_id));
}

#[test]
fn round2_1_repeated_maker_note_entries_are_compared_by_value() {
    // the photo's note gets one number: tag 74 = 2, in place of the identifier
    let mut e = exif("Apple", Some(ID));
    let at = e.windows(9).position(|w| w == b"Apple iOS").unwrap() + 16;
    e[at..at + 12].copy_from_slice(&[0, 74, 0, 9, 0, 0, 0, 1, 0, 0, 0, 2]);
    let still = Photo {
        exif: Some(e),
        ..Photo::default()
    }
    .build();
    let run = |name: &str, value: u32| {
        let k = [
            &be(&[0, 1, name.len() as u32 + 8])[..],
            b"mdta",
            name.as_bytes(),
        ]
        .concat();
        let v = bx(&[0, 0, 0, 1], &bx(b"data", &be(&[21, 0, value])));
        let h = bx(b"hdlr", &[&[0; 8], &b"mdta"[..], &[0; 14]].concat());
        let track_boxes = bx(b"meta", &[h, bx(b"keys", &k), bx(b"ilst", &v)].concat());
        let m = Clip {
            track_boxes,
            still: None,
            ..Clip::default()
        }
        .build();
        let any = ToSamsung {
            allow_mismatch: true,
            ..ToSamsung::default()
        };
        let d = to_samsung(&still, &m, &any).unwrap().report.dropped;
        assert_eq!(d.len(), 2);
        (d[1].code, d[1].important)
    };
    assert_eq!(
        run("com.apple.quicktime.apple-maker-note.74", 2),
        ("movie_tag", false)
    );
    assert_eq!(
        run("com.apple.quicktime.apple-maker-note.74", 3),
        ("movie_tag", true)
    );
    assert_eq!(
        run("com.apple.quicktime.apple-maker-note.75", 2),
        ("movie_tag", true)
    );
}

/// Counts what is read.
struct Meter<'a>(&'a [u8], std::cell::Cell<u64>);
impl Source for Meter<'_> {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        self.1.set(self.1.get() + buf.len() as u64);
        self.0.read_at(offset, buf)
    }
}

#[test]
fn the_forecast_is_the_report_of_the_conversion() {
    let clip = Clip {
        id: None,
        still: None,
        qt: false,
        ..Clip::default()
    };
    let c = clip.build();
    let mut singles = vec![
        example("samsung.heic"),
        samsung_heic(&Photo::default(), &Clip::default()),
    ];
    for exif_data in [None, Some(exif("samsung", None))] {
        for (name, value) in [
            ("Image_UTC_Data", &b"garbage"[..]),
            ("Image_UTC_Data", b"1735689600000"),
            ("SoundShot_Meta_Info", b"zz"),
            ("Something_New", b"zz"),
        ] {
            let mut d = jpeg(exif_data.as_deref(), None, true);
            d.extend(b"UNLISTED");
            d.extend(trailer(&[
                (1, name, value),
                (0x0a30, "MotionPhoto_Data", &c),
            ]));
            singles.push(d);
        }
    }
    for d in &singles {
        let real = to_iphone(d, &ToIphone::default()).unwrap().report;
        assert_eq!(forecast(&d.as_slice(), None).unwrap(), real);
    }
    let keys = vec![
        "com.apple.quicktime.location.ISO6709",
        "com.apple.quicktime.creationdate",
        "com.apple.quicktime.model",
        "com.apple.quicktime.camera.lens_model",
        "made.up",
    ];
    let movie = Clip {
        keys,
        ..Clip::default()
    }
    .build();
    for still in [Photo::default().build(), example("apple.HEIC")] {
        let m = if still.len() > 20_000 {
            example("apple.MOV")
        } else {
            movie.clone()
        };
        let real = to_samsung(&still, &m, &ToSamsung::default())
            .unwrap()
            .report;
        assert_eq!(
            forecast(&still.as_slice(), Some(&m.as_slice())).unwrap(),
            real
        );
    }
    // what cannot be converted has no forecast either
    let plain = Photo::default().build();
    assert_eq!(
        forecast(&plain.as_slice(), None),
        Err(Error::NotMotionPhoto)
    );
    // neither the clip nor, in a HEIC, the picture is read
    let d = example("samsung.heic");
    let m = Meter(&d, 0.into());
    forecast(&m, None).unwrap();
    assert!(
        m.1.get() < d.len() as u64 / 4,
        "{} of {}",
        m.1.get(),
        d.len()
    );
}
