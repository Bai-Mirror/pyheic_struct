//! Builds synthetic files, and reads results back with a second, deliberately simple parser that shares no
//! code with the library.
#![allow(dead_code)]
use std::collections::BTreeMap;

pub const ID: &str = "11111111-2222-3333-4444-555555555555";
pub const GAIN_XMP: &[u8] = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:H=\"http://ns.apple.com/HDRGainMap/1.0/\"><H:HDRGainMapVersion>131072</H:HDRGainMapVersion></rdf:Description></rdf:RDF></x:xmpmeta>";
pub const MAIN_XMP: &[u8] = b"<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"5\"/></rdf:RDF></x:xmpmeta>";

pub fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes()[..], kind, body].concat()
}
/// The same box with a 64-bit length.
pub fn bx64(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let n = body.len() as u64 + 16;
    [&1u32.to_be_bytes()[..], kind, &n.to_be_bytes(), body].concat()
}
pub fn be(v: &[u32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_be_bytes()).collect()
}
fn num(d: &mut Vec<u8>, v: u64, n: usize) {
    d.extend(&v.to_be_bytes()[8 - n..]);
}

/// Little-endian EXIF with camera, time, position and optionally an Apple maker note.
pub fn exif(make: &str, id: Option<&str>) -> Vec<u8> {
    let make = format!("{make}\0\0\0\0\0\0\0\0")[..8].to_string();
    let e = |t: u16, k: u16, n: u32, v: u32| {
        [
            &t.to_le_bytes()[..],
            &k.to_le_bytes(),
            &n.to_le_bytes(),
            &v.to_le_bytes(),
        ]
        .concat()
    };
    let note = id.map(|id| {
        let mut n = b"Apple iOS\0\0\x01MM\0\x01\0\x11\0\x02\0\0\0\x25\0\0\0\x20\0\0\0\0".to_vec();
        assert_eq!(n.len(), 32);
        n.extend(id.as_bytes());
        n.extend([0, 0]);
        n
    });
    let mut t = b"II*\0\x08\0\0\0".to_vec();
    // IFD0 at 8: 3 entries, 42 bytes; make text at 50
    t.extend(3u16.to_le_bytes());
    let sub = 58u32;
    let subs = 1 + u32::from(note.is_some());
    let time = sub + 2 + 12 * subs + 4;
    let gps = time + 20;
    let note_at = gps + 18;
    t.extend(e(0x010f, 2, 8, 50));
    t.extend(e(0x8769, 4, 1, sub));
    t.extend(e(0x8825, 4, 1, gps));
    t.extend([0; 4]);
    t.extend(make.as_bytes());
    t.extend((subs as u16).to_le_bytes());
    t.extend(e(0x9003, 2, 20, time));
    if let Some(n) = &note {
        t.extend(e(0x927c, 7, n.len() as u32, note_at));
    }
    t.extend([0; 4]);
    t.extend(b"2026:01:02 03:04:05\0");
    t.extend(1u16.to_le_bytes());
    t.extend(e(1, 2, 2, u32::from(b'N')));
    t.extend([0; 4]);
    t.extend(note.unwrap_or_default());
    t
}

#[derive(Clone)]
pub struct Photo {
    pub iloc_version: u8,
    pub offset_size: usize,
    pub length_size: usize,
    pub base_size: usize,
    pub index_size: usize,
    /// Added to every item number.
    pub first_id: u32,
    /// `meta` behind the picture data.
    pub meta_last: bool,
    /// 0: normal, 1: 64-bit length, 2: until the end of the file.
    pub mdat: u8,
    /// EXIF and XMP stored in `idat`.
    pub in_idat: bool,
    pub split: bool,
    /// `iprp` and `grpl` with 64-bit lengths.
    pub big_lists: bool,
    pub exif: Option<Vec<u8>>,
    /// XMP items in list order: (describes the main picture, content).
    pub xmp: Vec<(bool, Vec<u8>)>,
}

impl Default for Photo {
    fn default() -> Self {
        Self {
            iloc_version: 1,
            offset_size: 4,
            length_size: 4,
            base_size: 0,
            index_size: 0,
            first_id: 0,
            meta_last: false,
            mdat: 0,
            in_idat: false,
            split: false,
            big_lists: false,
            exif: Some(exif("Apple", Some(ID))),
            xmp: vec![],
        }
    }
}

pub fn noise(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x as u8
        })
        .collect()
}

impl Photo {
    /// Items: 1, 2 tiles; 3 main picture (grid in idat); 4 gain map; 5 EXIF; 6.. XMP.
    pub fn build(&self) -> Vec<u8> {
        let base = self.first_id;
        let wide = base + 20 > 0xffff;
        let mut items: Vec<(u32, &[u8; 4], Vec<u8>, bool)> = vec![
            (1, b"hvc1", noise(3000, 1), false),
            (2, b"hvc1", noise(2000, 2), false),
            (
                3,
                b"grid",
                vec![0, 0, 0, 1, 0, 64, 0, 64],
                self.iloc_version > 0,
            ),
            (4, b"hvc1", noise(1000, 3), false),
        ];
        let mut refs = vec![(*b"dimg", 3, vec![1, 2]), (*b"auxl", 4, vec![3])];
        if let Some(e) = &self.exif {
            let d = [&6u32.to_be_bytes()[..], b"Exif\0\0", e].concat();
            items.push((5, b"Exif", d, self.in_idat));
            refs.push((*b"cdsc", 5, vec![3]));
        }
        for (i, (main, x)) in self.xmp.iter().enumerate() {
            items.push((6 + i as u32, b"mime", x.clone(), self.in_idat));
            refs.push((*b"cdsc", 6 + i as u32, vec![if *main { 3 } else { 4 }]));
        }
        let mut iinf = if wide {
            [vec![1, 0, 0, 0], be(&[items.len() as u32])].concat()
        } else {
            [vec![0; 4], (items.len() as u16).to_be_bytes().to_vec()].concat()
        };
        for (id, kind, _, _) in &items {
            let mut b = vec![if wide { 3 } else { 2 }, 0, 0, 0];
            num(&mut b, u64::from(id + base), if wide { 4 } else { 2 });
            b.extend([0, 0]);
            b.extend(*kind);
            b.push(0);
            if *kind == b"mime" {
                b.extend(b"application/rdf+xml\0");
            }
            iinf.extend(bx(b"infe", &b));
        }
        let w = if wide { 4 } else { 2 };
        let mut iref = vec![u8::from(wide), 0, 0, 0];
        for (kind, from, to) in &refs {
            let mut b = Vec::new();
            num(&mut b, u64::from(from + base), w);
            num(&mut b, to.len() as u64, 2);
            for t in to {
                num(&mut b, u64::from(t + base), w);
            }
            iref.extend(bx(kind, &b));
        }
        let mut pitm = vec![u8::from(wide), 0, 0, 0];
        num(&mut pitm, u64::from(3 + base), w);
        // property list mentioning the tiles and the first XMP item, to see it renamed
        let mut ipma = vec![u8::from(wide), 0, 0, 0];
        let listed: Vec<u32> = items.iter().map(|i| i.0).filter(|i| *i != 5).collect();
        ipma.extend(be(&[listed.len() as u32]));
        for id in listed {
            num(&mut ipma, u64::from(id + base), w);
            ipma.extend([1, id as u8]);
        }
        let lists = [bx(b"ipco", &bx(b"free", &[])), bx(b"ipma", &ipma)].concat();
        let iprp = if self.big_lists {
            bx64(b"iprp", &lists)
        } else {
            bx(b"iprp", &lists)
        };
        let altr = bx(b"altr", &be(&[0, 900, 2, 3 + base, 6 + base]));
        let grpl = if self.big_lists {
            bx64(b"grpl", &altr)
        } else {
            bx(b"grpl", &altr)
        };

        let mut idat = Vec::new();
        let mut mdat = Vec::new();
        let mut places = Vec::new();
        for (id, _, d, inside) in &items {
            let at = if *inside {
                idat.extend(d);
                idat.len() - d.len()
            } else {
                mdat.extend(d);
                mdat.len() - d.len()
            };
            places.push((*id, *inside, at, d.len()));
        }
        let ftyp = bx(b"ftyp", b"heic\0\0\0\0mif1heic");
        let mdat = match self.mdat {
            1 => bx64(b"mdat", &mdat),
            2 => [&[0; 4], &b"mdat"[..], &mdat].concat(),
            _ => bx(b"mdat", &mdat),
        };
        let head = if self.mdat == 1 { 16 } else { 8 };
        let meta = |data_at: u64| {
            let v = self.iloc_version;
            let ids = if v < 2 { 2 } else { 4 };
            let mut l = vec![v, 0, 0, 0];
            l.push((self.offset_size << 4 | self.length_size) as u8);
            l.push((self.base_size << 4 | if v > 0 { self.index_size } else { 0 }) as u8);
            num(&mut l, places.len() as u64, ids);
            for (id, inside, at, len) in &places {
                num(&mut l, u64::from(id + base), ids);
                if v > 0 {
                    num(&mut l, u64::from(*inside), 2);
                }
                num(&mut l, 0, 2);
                let start = *at as u64 + if *inside { 0 } else { data_at };
                let b = if self.base_size > 0 { start } else { 0 };
                num(&mut l, b, self.base_size);
                let cut = if self.split && *len > 10 {
                    vec![7, len - 7]
                } else {
                    vec![*len]
                };
                num(&mut l, cut.len() as u64, 2);
                let mut p = start - b;
                for c in cut {
                    if v > 0 {
                        num(&mut l, 0, self.index_size);
                    }
                    num(&mut l, p, self.offset_size);
                    num(&mut l, c as u64, self.length_size);
                    p += c as u64;
                }
            }
            let hdlr = bx(b"hdlr", &[&[0; 8], &b"pict"[..], &[0; 13]].concat());
            let parts = [
                vec![0; 4],
                hdlr,
                bx(b"pitm", &pitm),
                bx(b"iinf", &iinf),
                bx(b"iref", &iref),
                iprp.clone(),
                grpl.clone(),
                bx(b"idat", &idat),
                bx(b"iloc", &l),
            ];
            bx(b"meta", &parts.concat())
        };
        if self.meta_last && self.mdat != 2 {
            [&ftyp[..], &mdat, &meta(ftyp.len() as u64 + head)].concat()
        } else {
            let n = meta(0).len() + ftyp.len();
            [&ftyp[..], &meta(n as u64 + head), &mdat].concat()
        }
    }
}

/// Independent reader: item number to (type, bytes), list order of the numbers, and references.
pub struct Read {
    pub items: BTreeMap<u32, ([u8; 4], Vec<u8>)>,
    pub order: Vec<u32>,
    pub refs: Vec<([u8; 4], u32, Vec<u32>)>,
}

fn n(d: &[u8], at: &mut usize, w: usize) -> u64 {
    let r = d[*at..*at + w]
        .iter()
        .fold(0, |a, b| a << 8 | u64::from(*b));
    *at += w;
    r
}

pub fn kids(d: &[u8]) -> Vec<([u8; 4], usize, usize)> {
    let (mut p, mut out) = (0, Vec::new());
    while p < d.len() {
        let mut at = p;
        let mut size = n(d, &mut at, 4) as usize;
        let kind = d[at..at + 4].try_into().unwrap();
        at += 4;
        if size == 1 {
            size = n(d, &mut at, 8) as usize;
        } else if size == 0 {
            size = d.len() - p;
        }
        assert!(
            size >= at - p && p + size <= d.len(),
            "bad box {kind:?} at {p}"
        );
        out.push((kind, at, p + size));
        p += size;
    }
    out
}

pub fn part<'a>(d: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    let k = kids(d).into_iter().find(|k| &k.0 == kind)?;
    Some(&d[k.1..k.2])
}

pub fn read(d: &[u8]) -> Read {
    let meta = &part(d, b"meta").unwrap()[4..];
    let iinf = part(meta, b"iinf").unwrap();
    let list = &iinf[if iinf[0] == 0 { 6 } else { 8 }..];
    let (mut order, mut kinds) = (Vec::new(), BTreeMap::new());
    for (_, a, b) in kids(list) {
        let e = &list[a..b];
        let mut at = 4;
        let id = n(e, &mut at, if e[0] == 3 { 4 } else { 2 }) as u32;
        order.push(id);
        kinds.insert(id, e[at + 2..at + 6].try_into().unwrap());
    }
    let l = part(meta, b"iloc").unwrap();
    let (v, os, ls, bs, is) = (l[0], l[4] >> 4, l[4] & 15, l[5] >> 4, l[5] & 15);
    let ids = if v < 2 { 2 } else { 4 };
    let mut at = 6;
    let mut items = BTreeMap::new();
    for _ in 0..n(l, &mut at, ids) {
        let id = n(l, &mut at, ids) as u32;
        let inside = v > 0 && n(l, &mut at, 2) == 1;
        at += 2;
        let base = n(l, &mut at, bs.into());
        let mut data = Vec::new();
        for _ in 0..n(l, &mut at, 2) {
            if v > 0 {
                at += usize::from(is);
            }
            let o = (base + n(l, &mut at, os.into())) as usize;
            let len = n(l, &mut at, ls.into()) as usize;
            let from = if inside {
                part(meta, b"idat").unwrap()
            } else {
                d
            };
            data.extend(&from[o..o + len]);
        }
        items.insert(id, (kinds[&id], data));
    }
    let r = part(meta, b"iref").unwrap();
    let w = if r[0] == 0 { 2 } else { 4 };
    let refs = kids(&r[4..])
        .into_iter()
        .map(|(k, a, _)| {
            let mut at = a + 4;
            let from = n(r, &mut at, w) as u32;
            let c = n(r, &mut at, 2);
            (k, from, (0..c).map(|_| n(r, &mut at, w) as u32).collect())
        })
        .collect();
    Read { items, order, refs }
}

#[derive(Clone)]
pub struct Clip {
    pub moov_first: bool,
    pub co64: bool,
    /// 0: normal, 1: 64-bit length, 2: until the end of the file (only if `moov` comes first).
    pub mdat: u8,
    pub sound: bool,
    pub id: Option<String>,
    /// Movie time of the still picture, in 1/600 s.
    pub still: Option<u32>,
    pub qt: bool,
    pub video_kind: [u8; 4],
    /// Complete `stsd` entry of the sound track.
    pub sound_entry: Option<Vec<u8>>,
    /// Extra keys in the movie's tag list.
    pub keys: Vec<&'static str>,
    /// More boxes for the picture track.
    pub track_boxes: Vec<u8>,
}
impl Default for Clip {
    fn default() -> Self {
        Self {
            moov_first: false,
            co64: false,
            mdat: 0,
            sound: true,
            id: Some(ID.into()),
            still: Some(300),
            qt: true,
            video_kind: *b"hvc1",
            sound_entry: None,
            keys: vec![],
            track_boxes: vec![],
        }
    }
}

fn full(kind: &[u8; 4], v: &[u32]) -> Vec<u8> {
    bx(kind, &[vec![0; 4], be(v)].concat())
}

impl Clip {
    pub fn build(&self) -> Vec<u8> {
        // picture, sound and metadata interleaved in chunks of two samples
        let mut data = Vec::new();
        let mut tracks: Vec<(&[u8; 4], Vec<u32>, Vec<u64>)> = vec![(b"vide", vec![], vec![])];
        if self.sound {
            tracks.push((b"soun", vec![], vec![]));
        }
        if self.still.is_some() {
            tracks.push((b"meta", vec![], vec![]));
        }
        for c in 0..5u32 {
            for (t, (kind, sizes, chunks)) in tracks.iter_mut().enumerate() {
                if *kind == b"meta" && c != 2 {
                    continue;
                }
                chunks.push(data.len() as u64);
                if *kind == b"meta" {
                    sizes.push(9);
                    data.extend(b"\0\0\0\x09\0\0\0\x01\xff");
                    continue;
                }
                for s in 0..2u32 {
                    let len = 50 + 13 * c + s + 100 * t as u32;
                    sizes.push(len);
                    data.extend(noise(len as usize, 77 + c * 10 + s + 1000 * t as u32));
                }
            }
        }
        let ftyp = if self.qt {
            [bx(b"ftyp", b"qt  \0\0\0\0qt  "), bx(b"wide", &[])].concat()
        } else {
            bx(b"ftyp", b"mp42\0\0\0\0isommp42")
        };
        let mdat = match self.mdat {
            1 => bx64(b"mdat", &data),
            2 if self.moov_first => [&[0; 4], &b"mdat"[..], &data].concat(),
            _ => bx(b"mdat", &data),
        };
        let head = if self.mdat == 1 { 16 } else { 8 };
        let moov = |at: u64| {
            let mut m = full(
                b"mvhd",
                &[[0, 0, 600, 1200].to_vec(), vec![0; 20], vec![9]].concat(),
            );
            for (i, (kind, sizes, chunks)) in tracks.iter().enumerate() {
                let stco = if self.co64 {
                    let mut b = [vec![0; 4], be(&[chunks.len() as u32])].concat();
                    chunks.iter().for_each(|c| b.extend((c + at).to_be_bytes()));
                    bx(b"co64", &b)
                } else {
                    let v = chunks.iter().map(|c| (c + at) as u32);
                    full(
                        b"stco",
                        &std::iter::once(chunks.len() as u32)
                            .chain(v)
                            .collect::<Vec<_>>(),
                    )
                };
                let per = if *kind == b"meta" { 1 } else { 2 };
                let entry = match *kind {
                    b"meta" => {
                        let keyd = bx(b"keyd", b"mdtacom.apple.quicktime.still-image-time");
                        let keys = bx(b"keys", &bx(&[0, 0, 0, 1], &keyd));
                        bx(b"mebx", &[&[0, 0, 0, 0, 0, 0, 0, 1][..], &keys].concat())
                    }
                    b"vide" => bx(&self.video_kind, &[0; 78]),
                    b"soun" if self.sound_entry.is_some() => self.sound_entry.clone().unwrap(),
                    _ => bx(b"mp4a", &[0; 28]),
                };
                let stbl = [
                    bx(b"stsd", &[be(&[0, 1]), entry].concat()),
                    full(b"stts", &[1, sizes.len() as u32, 40]),
                    full(b"stsc", &[1, 1, per, 1]),
                    full(
                        b"stsz",
                        &[vec![0, sizes.len() as u32], sizes.clone()].concat(),
                    ),
                    stco,
                ]
                .concat();
                let hdlr = bx(b"hdlr", &[&[0; 8], &kind[..], &[0; 13]].concat());
                let mdia = [
                    full(b"mdhd", &[0, 0, 600, 1200, 0]),
                    hdlr,
                    bx(b"minf", &bx(b"stbl", &stbl)),
                ]
                .concat();
                let mut t = full(
                    b"tkhd",
                    &[vec![0, 0, i as u32 + 1, 0, 1200], vec![0; 15]].concat(),
                );
                if let (b"meta", Some(s)) = (*kind, self.still) {
                    t.extend(bx(
                        b"edts",
                        &full(b"elst", &[2, s, u32::MAX, 1 << 16, 1, 0, 1 << 16]),
                    ));
                    t.extend(bx(b"tref", &bx(b"cdsc", &be(&[1]))));
                }
                t.extend(bx(b"mdia", &mdia));
                if *kind == b"vide" {
                    t.extend(&self.track_boxes);
                }
                m.extend(bx(b"trak", &t));
            }
            let key = b"com.apple.quicktime.content.identifier";
            let make = b"com.apple.quicktime.make";
            let n = 1 + u32::from(self.id.is_some()) + self.keys.len() as u32;
            let mut keys = be(&[0, n]);
            keys.extend([&be(&[make.len() as u32 + 8])[..], b"mdta", make].concat());
            let v = |n: u32, s: &str| {
                bx(
                    &n.to_be_bytes(),
                    &bx(b"data", &[&be(&[1, 0])[..], s.as_bytes()].concat()),
                )
            };
            let mut values = v(1, "Maker");
            if let Some(id) = &self.id {
                keys.extend([&be(&[key.len() as u32 + 8])[..], b"mdta", key].concat());
                values.extend(v(2, id));
            }
            for (i, k) in self.keys.iter().enumerate() {
                keys.extend([&be(&[k.len() as u32 + 8])[..], b"mdta", k.as_bytes()].concat());
                values.extend(v(n - self.keys.len() as u32 + 1 + i as u32, "x"));
            }
            let hdlr = bx(b"hdlr", &[&[0; 8], &b"mdta"[..], &[0; 14]].concat());
            m.extend(bx(
                b"meta",
                &[hdlr, bx(b"keys", &keys), bx(b"ilst", &values)].concat(),
            ));
            bx(b"moov", &m)
        };
        if self.moov_first {
            let at = ftyp.len() + moov(0).len() + head;
            [ftyp, moov(at as u64), mdat].concat()
        } else {
            let at = ftyp.len() + head;
            [ftyp, mdat, moov(at as u64)].concat()
        }
    }
}

/// Independent reader: for each track its handler and all sample bytes in order.
pub fn samples(d: &[u8]) -> Vec<([u8; 4], Vec<u8>)> {
    let moov = part(d, b"moov").unwrap();
    let mut out = Vec::new();
    for (k, a, b) in kids(moov) {
        if &k != b"trak" {
            continue;
        }
        let mdia = part(&moov[a..b], b"mdia").unwrap();
        let handler = part(mdia, b"hdlr").unwrap()[8..12].try_into().unwrap();
        let stbl = part(part(mdia, b"minf").unwrap(), b"stbl").unwrap();
        let table = |k| {
            let t = part(stbl, k)?;
            let w = if k == b"co64" { 8 } else { 4 };
            let mut at = 4;
            let c = n(t, &mut at, 4);
            Some(
                (0..c)
                    .map(|_| n(t, &mut at, w) as usize)
                    .collect::<Vec<_>>(),
            )
        };
        let chunks = table(b"stco").or_else(|| table(b"co64")).unwrap();
        let z = part(stbl, b"stsz").unwrap();
        let mut at = 4;
        let fixed = n(z, &mut at, 4) as usize;
        let count = n(z, &mut at, 4);
        let mut sizes = (0..count).map(|_| {
            if fixed > 0 {
                fixed
            } else {
                n(z, &mut at, 4) as usize
            }
        });
        let s = part(stbl, b"stsc").unwrap();
        let mut at = 4;
        let runs: Vec<(usize, usize)> = (0..n(s, &mut at, 4))
            .map(|_| {
                let r = (n(s, &mut at, 4) as usize, n(s, &mut at, 4) as usize);
                at += 4;
                r
            })
            .collect();
        let mut data = Vec::new();
        for (i, c) in chunks.iter().enumerate() {
            let per = runs.iter().rev().find(|r| r.0 <= i + 1).unwrap().1;
            let mut p = *c;
            for z in sizes.by_ref().take(per) {
                data.extend(&d[p..p + z]);
                p += z;
            }
        }
        out.push((handler, data));
    }
    out
}

pub fn samsung_trailer(value: &[u8]) -> Vec<u8> {
    let mut r = vec![0, 0, 0x30, 0x0a, 16, 0, 0, 0];
    r.extend(b"MotionPhoto_Data");
    r.extend(value);
    let n = (r.len() as u32).to_le_bytes();
    let mut h = b"SEFH\x6b\0\0\0\x01\0\0\0\0\0\x30\x0a".to_vec();
    h.extend(n);
    h.extend(n);
    r.extend(&h);
    r.extend((h.len() as u32).to_le_bytes());
    r.extend(b"SEFT");
    r
}

/// A Samsung HEIC made without the library.
pub fn samsung_heic(photo: &Photo, clip: &Clip) -> Vec<u8> {
    let mut d = photo.build();
    let c = clip.build();
    d.extend(bx(b"free", &[0xae; 100]));
    let at = d.len() as u32 + 8;
    let sefd = bx(
        b"sefd",
        &samsung_trailer(&[&b"mpv2"[..], &be(&[at, c.len() as u32])].concat()),
    );
    d.extend(bx(b"mpvd", &[c, sefd].concat()));
    d
}

pub fn motion_xmp(mime: &str, len: usize, us: i64) -> Vec<u8> {
    format!("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description rdf:about=\"\" xmlns:GCamera=\"http://ns.google.com/photos/1.0/camera/\" xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" GCamera:MotionPhoto=\"1\" GCamera:MotionPhotoPresentationTimestampUs=\"{us}\"><Container:Directory><rdf:Seq><rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Mime=\"{mime}\" Item:Semantic=\"Primary\"/></rdf:li><rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"{len}\"/></rdf:li></rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>").into_bytes()
}

/// JPEG with optional EXIF, XMP and an HDR gain map (second picture behind the first, found through MPF).
pub fn jpeg(exif: Option<&[u8]>, xmp: Option<&[u8]>, gain: bool) -> Vec<u8> {
    let seg = |m: u8, b: &[&[u8]]| {
        let b = b.concat();
        [&[0xff, m][..], &(b.len() as u16 + 2).to_be_bytes(), &b].concat()
    };
    let scan = [
        &seg(0xdb, &[&noise(65, 5)])[..],
        &seg(0xda, &[&[1, 1, 0, 0, 63, 0]]),
        b"\x12\xff\x00\x34\xff\xd0\x56\xff\x00\xff\xd1\x78",
        &seg(0xc4, &[&[0xff, 0xd9, 7]]),
        &seg(0xda, &[&[1, 1, 0, 0, 63, 0]]),
        &[1, 2, 3, 0xff, 0xd9],
    ]
    .concat();
    let mut d = vec![0xff, 0xd8];
    d.extend(seg(0xe0, &[b"JFIF\0\x01\x01\0\0\x01\0\x01\0\0"]));
    if let Some(e) = exif {
        d.extend(seg(0xe1, &[b"Exif\0\0", e]));
    }
    if let Some(x) = xmp {
        d.extend(seg(0xe1, &[b"http://ns.adobe.com/xap/1.0/\0", x]));
    }
    if gain {
        let g = [&[0xff, 0xd8][..], &scan].concat();
        let mpf_at = d.len() + 8;
        let mpf_len = 26 + 32;
        let first = d.len() + 8 + mpf_len + scan.len();
        let mut m = b"MM\0*\0\0\0\x08\0\x01\xb0\x02\0\x07\0\0\0\x20\0\0\0\x1a\0\0\0\0".to_vec();
        assert_eq!(m.len(), 26);
        m.extend(be(&[
            0x30000,
            first as u32,
            0,
            0,
            0,
            g.len() as u32,
            (first - mpf_at) as u32,
            0,
        ]));
        d.extend(seg(0xe2, &[b"MPF\0", &m]));
        d.extend(&scan);
        assert_eq!(d.len(), first);
        d.extend(g);
    } else {
        d.extend(scan);
    }
    d
}

/// Samsung trailer with several blocks: code, name, value.
pub fn trailer(blocks: &[(u16, &str, &[u8])]) -> Vec<u8> {
    let (mut d, mut list) = (Vec::new(), Vec::new());
    for (code, name, value) in blocks {
        let at = d.len();
        d.extend([0, 0]);
        d.extend(code.to_le_bytes());
        d.extend((name.len() as u32).to_le_bytes());
        d.extend(name.as_bytes());
        d.extend(*value);
        list.push((*code, at, d.len() - at));
    }
    let mut h = b"SEFH\x6b\0\0\0".to_vec();
    h.extend((list.len() as u32).to_le_bytes());
    for (code, at, len) in list {
        h.extend([0, 0]);
        h.extend(code.to_le_bytes());
        h.extend(((d.len() - at) as u32).to_le_bytes());
        h.extend((len as u32).to_le_bytes());
    }
    d.extend(&h);
    d.extend((h.len() as u32).to_le_bytes());
    d.extend(b"SEFT");
    d
}
