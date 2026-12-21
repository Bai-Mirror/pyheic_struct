//! The few EXIF fields this library needs, and the Apple maker note that pairs a photo with its movie.
use crate::bmff::{arr, bytes, put, tail};
use crate::error::{Error, Result};

const BAD: Error = Error::Damaged("EXIF");
const APPLE: &[u8] = b"Apple iOS\0\0\x01MM";
const EXIF_IFD: u16 = 0x8769;
const GPS_IFD: u16 = 0x8825;
const MAKER_NOTE: u16 = 0x927c;
/// ContentIdentifier inside Apple's maker note.
const APPLE_ID: u16 = 0x0011;

#[derive(Clone, Copy)]
struct Order {
    little: bool,
}
impl Order {
    fn of(tiff: &[u8]) -> Result<Self> {
        match tiff.get(..4) {
            Some(b"II*\0") => Ok(Self { little: true }),
            Some(b"MM\0*") => Ok(Self { little: false }),
            _ => Err(BAD),
        }
    }
    fn u16(self, d: &[u8], at: usize) -> Result<u16> {
        let b = arr(d, at).map_err(|_| BAD)?;
        Ok(if self.little {
            u16::from_le_bytes(b)
        } else {
            u16::from_be_bytes(b)
        })
    }
    fn u32(self, d: &[u8], at: usize) -> Result<u32> {
        let b = arr(d, at).map_err(|_| BAD)?;
        Ok(if self.little {
            u32::from_le_bytes(b)
        } else {
            u32::from_be_bytes(b)
        })
    }
    fn b16(self, v: u16) -> [u8; 2] {
        if self.little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    }
    fn b32(self, v: u32) -> [u8; 4] {
        if self.little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        }
    }
}

struct Entry {
    tag: u16,
    /// The 12 bytes as stored.
    raw: [u8; 12],
    /// Where the value is, relative to the start of the data the offsets refer to.
    at: usize,
    len: usize,
}

struct Ifd {
    entries: Vec<Entry>,
    next: [u8; 4],
}

fn ifd(o: Order, d: &[u8], at: usize) -> Result<Ifd> {
    let n = usize::from(o.u16(d, at)?);
    let mut entries = Vec::new();
    for i in 0..n {
        let p = at + 2 + 12 * i;
        let raw: [u8; 12] = arr(d, p).map_err(|_| BAD)?;
        let unit = match o.u16(&raw, 2)? {
            3 | 8 => 2usize,
            4 | 9 | 11 | 13 => 4,
            5 | 10 | 12 | 16 | 17 | 18 => 8,
            _ => 1,
        };
        let len = (o.u32(&raw, 4)? as usize).saturating_mul(unit);
        let at = if len <= 4 {
            p + 8
        } else {
            o.u32(&raw, 8)? as usize
        };
        entries.push(Entry {
            tag: o.u16(&raw, 0)?,
            raw,
            at,
            len,
        });
    }
    // some writers leave out the link to the next directory
    let next = arr(d, at + 2 + 12 * n).unwrap_or([0; 4]);
    Ok(Ifd { entries, next })
}

fn text(d: &[u8], e: Option<&Entry>) -> Option<String> {
    let e = e?;
    let b = bytes(d, e.at, e.len.min(256)).ok()?;
    let b = b.split(|c| *c == 0).next()?;
    let s = String::from_utf8_lossy(b).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn get(i: &Ifd, tag: u16) -> Option<&Entry> {
    i.entries.iter().find(|e| e.tag == tag)
}

#[derive(Debug, Default)]
pub(crate) struct Exif {
    pub make: Option<String>,
    pub model: Option<String>,
    pub content_id: Option<String>,
    /// Whole numbers in the Apple maker note.
    pub apple_ints: Vec<(u16, i32)>,
    pub has_time: bool,
    pub has_position: bool,
    /// When the picture was taken, in milliseconds since 1970. Needs a time zone in the photo.
    pub taken_ms: Option<i64>,
    /// The directory with the camera settings is broken.
    pub unreadable: bool,
    /// Length of a maker note that is not Apple's.
    pub other_note: Option<usize>,
}

fn apple_ifd(note: &[u8]) -> Option<Ifd> {
    if !note.starts_with(APPLE) {
        return None;
    }
    ifd(Order { little: false }, note, APPLE.len()).ok()
}

pub(crate) fn read(tiff: &[u8]) -> Result<Exif> {
    let o = Order::of(tiff)?;
    let first = ifd(o, tiff, o.u32(tiff, 4)? as usize)?;
    let mut x = Exif {
        make: text(tiff, get(&first, 0x010f)),
        model: text(tiff, get(&first, 0x0110)),
        ..Exif::default()
    };
    // a broken position is no reason to give up on the rest
    if let Some(Ok(g)) = get(&first, GPS_IFD).map(|g| ifd(o, tiff, o.u32(&g.raw, 8)? as usize)) {
        x.has_position = get(&g, 2).is_some() && get(&g, 4).is_some();
    }
    let Some(p) = get(&first, EXIF_IFD) else {
        return Ok(x);
    };
    let Ok(sub) = ifd(o, tiff, o.u32(&p.raw, 8)? as usize) else {
        x.unreadable = true;
        return Ok(x);
    };
    x.has_time = text(tiff, get(&sub, 0x9003))
        .and_then(|t| millis(&t, Some("+00:00".into()), None))
        .is_some();
    x.taken_ms = text(tiff, get(&sub, 0x9003)).and_then(|t| {
        millis(
            &t,
            text(tiff, get(&sub, 0x9011)).or_else(|| text(tiff, get(&sub, 0x9010))),
            text(tiff, get(&sub, 0x9291)),
        )
    });
    if let Some(e) = get(&sub, MAKER_NOTE) {
        if let Ok(note) = bytes(tiff, e.at, e.len) {
            x.content_id = apple_ifd(note).and_then(|i| text(note, get(&i, APPLE_ID)));
            for e in apple_ifd(note).iter().flat_map(|i| &i.entries) {
                // type 9, one value, stored in place
                if e.raw.get(2..8) == Some(&[0, 9, 0, 0, 0, 1]) {
                    x.apple_ints
                        .push((e.tag, i32::from_be_bytes(arr(&e.raw, 8)?)));
                }
            }
            if !note.starts_with(APPLE) {
                x.other_note = Some(note.len());
            }
        }
    }
    Ok(x)
}

/// "2026:01:02 03:04:05" with "+08:00" and fractional digits. Without a zone the moment is unknown.
fn millis(t: &str, offset: Option<String>, frac: Option<String>) -> Option<i64> {
    let n: Vec<i64> = t
        .split([':', ' '])
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [y, m, d, h, min, s] = n.try_into().ok()?;
    let sane = (1970..=9999).contains(&y)
        && (1..=12).contains(&m)
        && (1..=31).contains(&d)
        && (0..24).contains(&h)
        && (0..60).contains(&min)
        && (0..=60).contains(&s);
    if !sane {
        return None;
    }
    let (y2, m2) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y2 + y2 / 4 - y2 / 100 + y2 / 400 + (153 * m2 + 2) / 5 + d - 1 - 719_468;
    let shift = offset.and_then(|o| {
        let sign = if o.starts_with('-') { -1 } else { 1 };
        let (a, b) = o.trim_start_matches(['+', '-']).split_once(':')?;
        let (a, b) = (a.parse::<i64>().ok()?, b.parse::<i64>().ok()?);
        ((0..=24).contains(&a) && (0..60).contains(&b)).then_some(sign * (a * 60 + b))
    })?;
    let ms = frac
        .map(|f| f.chars().chain("000".chars()).take(3).collect::<String>())
        .and_then(|f| f.parse::<i64>().ok())
        .unwrap_or(0);
    Some((((days * 24 + h) * 60 + min - shift) * 60 + s) * 1000 + ms)
}

type Value = (u8, u16, Vec<u8>);

/// All values of EXIF data, without the maker note and without the pointer that moves. Out-of-line values at or
/// behind `limit` read as empty.
fn values(tiff: &[u8], limit: usize) -> Result<Vec<Value>> {
    let o = Order::of(tiff)?;
    let first = ifd(o, tiff, o.u32(tiff, 4)? as usize)?;
    let thumb = o.u32(&first.next, 0)?;
    let pointer = |tag| get(&first, tag).map(|e| o.u32(&e.raw, 8)).transpose();
    let (sub, gps) = (pointer(EXIF_IFD)?, pointer(GPS_IFD)?);
    let mut out = vec![(9, 0, thumb.to_be_bytes().to_vec())];
    let mut dirs = vec![(0, first)];
    if let Some(at) = sub {
        dirs.push((1, ifd(o, tiff, at as usize)?));
    }
    // Directories that never move and are not needed here may be broken; then only their pointers count.
    for (name, at) in [(2, gps.unwrap_or(0)), (3, thumb)] {
        if let (true, Ok(d)) = (
            (1..limit).contains(&(at as usize)),
            ifd(o, tiff, at as usize),
        ) {
            dirs.push((name, d));
        }
    }
    for (name, dir) in &dirs {
        for e in &dir.entries {
            if matches!(e.tag, EXIF_IFD | MAKER_NOTE) {
                continue;
            }
            let there = e.len <= 4 || e.at < limit;
            let v = bytes(tiff, e.at, e.len).ok().filter(|_| there);
            out.push((*name, e.tag, [&e.raw[2..8], v.unwrap_or(&[])].concat()));
        }
    }
    out.sort();
    Ok(out)
}

/// Every value of the original EXIF data must read the same, and an Apple maker note must keep its entries.
/// `time_added`: the original had no time and got one.
pub(crate) fn same_values(old: &[u8], new: &[u8], time_added: bool) -> Result<bool> {
    if old == new {
        return Ok(true);
    }
    let list = |t: &[u8]| -> Result<Vec<Value>> {
        let mut v = values(t, old.len())?;
        v.retain(|x| !(time_added && x.0 == 1 && TIME_TAGS.contains(&x.1)));
        Ok(v)
    };
    Ok(list(old)? == list(new)? && {
        let (a, b) = (apple_values(old)?, apple_values(new)?);
        a.is_none() || a == b
    })
}

/// Entries of the Apple maker note, without the identifier.
fn apple_values(tiff: &[u8]) -> Result<Option<Vec<Value>>> {
    let o = Order::of(tiff)?;
    let first = ifd(o, tiff, o.u32(tiff, 4)? as usize)?;
    let Some(p) = get(&first, EXIF_IFD) else {
        return Ok(None);
    };
    let sub = ifd(o, tiff, o.u32(&p.raw, 8)? as usize)?;
    let note = get(&sub, MAKER_NOTE).and_then(|e| bytes(tiff, e.at, e.len).ok());
    let Some((note, dir)) = note.and_then(|n| Some((n, apple_ifd(n)?))) else {
        return Ok(None);
    };
    let mut out = Vec::new();
    for e in &dir.entries {
        if e.tag != APPLE_ID {
            let v = bytes(note, e.at, e.len).unwrap_or(&[]);
            out.push((0, e.tag, [&e.raw[2..8], v].concat()));
        }
    }
    out.sort();
    Ok(Some(out))
}

/// DateTimeOriginal, OffsetTimeOriginal, SubSecTimeOriginal.
const TIME_TAGS: [u16; 3] = [0x9003, 0x9011, 0x9291];

/// Values for [`TIME_TAGS`], in UTC. `None` outside the years EXIF can express.
fn time_texts(ms: i64) -> Option<[String; 3]> {
    let (s, frac) = (ms.div_euclid(1000), ms.rem_euclid(1000));
    let (days, t) = (s.div_euclid(86_400), s.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (
        doy - (153 * mp + 2) / 5 + 1,
        if mp < 10 { mp + 3 } else { mp - 9 },
    );
    let y = yoe + era * 400 + i64::from(m <= 2);
    (1970..=9999).contains(&y).then(|| {
        [
            format!(
                "{y:04}:{m:02}:{d:02} {:02}:{:02}:{:02}",
                t / 3600,
                t / 60 % 60,
                t % 60
            ),
            "+00:00".into(),
            format!("{frac:03}"),
        ]
    })
}

/// Can this moment be written into EXIF data?
pub(crate) fn can_write_time(ms: i64) -> bool {
    ms > 0 && time_texts(ms).is_some()
}

fn pad(d: &mut Vec<u8>) {
    if d.len() % 2 == 1 {
        d.push(0);
    }
}

fn write_ifd(o: Order, list: &mut [(u16, [u8; 12])], next: [u8; 4]) -> Result<Vec<u8>> {
    list.sort_by_key(|e| e.0);
    let n = u16::try_from(list.len()).map_err(|_| BAD)?;
    let mut d = o.b16(n).to_vec();
    for (_, raw) in list {
        d.extend(*raw);
    }
    d.extend(next);
    Ok(d)
}

fn entry(o: Order, tag: u16, kind: u16, count: u32, value: u32) -> (u16, [u8; 12]) {
    let mut r = [0; 12];
    let all = [&o.b16(tag)[..], &o.b16(kind), &o.b32(count), &o.b32(value)].concat();
    r.copy_from_slice(&all);
    (tag, r)
}

/// An Apple maker note with the identifier set. Other Apple entries are kept: some control HDR display.
fn apple_note(old: Option<&[u8]>, id: &str) -> Result<Vec<u8>> {
    let o = Order { little: false };
    let id = [id.as_bytes(), &[0]].concat();
    let mut list = Vec::new();
    let mut rest: &[u8] = &[];
    let mut next = [0; 4];
    let mut grow = 0u32;
    let mut end = APPLE.len() + 2;
    if let Some((note, dir)) = old.and_then(|n| Some((n, apple_ifd(n)?))) {
        if let Some(e) = get(&dir, APPLE_ID).filter(|e| e.len == id.len()) {
            let mut n = note.to_vec();
            put(&mut n, e.at, &id).map_err(|_| BAD)?;
            return Ok(n);
        }
        next = dir.next;
        end += 12 * dir.entries.len() + 4;
        rest = tail(note, end).unwrap_or(&[]);
        let had = usize::from(get(&dir, APPLE_ID).is_some());
        grow = 12 * (1 - had as u32);
        for e in dir.entries.iter().filter(|e| e.tag != APPLE_ID) {
            let mut raw = e.raw;
            if e.len > 4 {
                let at = o.u32(&raw, 8)?.checked_add(grow).ok_or(BAD)?;
                put(&mut raw, 8, &at.to_be_bytes())?;
            }
            list.push((e.tag, raw));
        }
    } else {
        end += 4;
        grow += 12;
    }
    let mut body = rest.to_vec();
    pad(&mut body);
    let at = u32::try_from(end + body.len()).map_err(|_| BAD)? + grow;
    list.push(entry(o, APPLE_ID, 2, id.len() as u32, at));
    let mut out = APPLE.to_vec();
    out.extend(write_ifd(o, &mut list, next)?);
    out.extend(body);
    out.extend(id);
    pad(&mut out);
    Ok(out)
}

/// Return EXIF data whose Apple maker note carries `id`. Existing values keep their offsets.
/// `time_ms` is only given if the photo has no time of its own.
pub(crate) fn set_content_id(
    tiff: Option<&[u8]>,
    id: &str,
    time_ms: Option<i64>,
) -> Result<Vec<u8>> {
    const EMPTY: &[u8] = b"MM\0*\0\0\0\x08\0\0\0\0\0\0";
    let mut t = tiff.unwrap_or(EMPTY).to_vec();
    let o = Order::of(&t)?;
    let first = ifd(o, &t, o.u32(&t, 4)? as usize)?;
    let pointer = get(&first, EXIF_IFD);
    let sub = match pointer {
        Some(e) => ifd(o, &t, o.u32(&e.raw, 8)? as usize)?,
        None => Ifd {
            entries: Vec::new(),
            next: [0; 4],
        },
    };
    let old = get(&sub, MAKER_NOTE);
    let old_note = old.and_then(|e| bytes(&t, e.at, e.len).ok());
    let note = apple_note(old_note, id)?;
    let time = time_ms.and_then(time_texts);
    if let Some(e) = old.filter(|e| time.is_none() && e.len == note.len() && e.len > 4) {
        put(&mut t, e.at, &note)?;
        return Ok(t);
    }
    pad(&mut t);
    let note_at = u32::try_from(t.len()).map_err(|_| Error::TooLarge)?;
    let note_len = note.len() as u32;
    t.extend(note);
    let keep = |i: &Ifd, not: u16| -> Vec<(u16, [u8; 12])> {
        i.entries
            .iter()
            .filter(|e| e.tag != not)
            .map(|e| (e.tag, e.raw))
            .collect()
    };
    let mut list = keep(&sub, MAKER_NOTE);
    list.push(entry(o, MAKER_NOTE, 7, note_len, note_at));
    if let Some(texts) = time {
        list.retain(|e| !TIME_TAGS.contains(&e.0));
        for (tag, text) in TIME_TAGS.into_iter().zip(texts) {
            let v = [text.as_bytes(), &[0]].concat();
            let at = u32::try_from(t.len()).map_err(|_| Error::TooLarge)?;
            let mut e = entry(o, tag, 2, v.len() as u32, at);
            if v.len() <= 4 {
                put(&mut e.1, 8, &v)?;
            } else {
                t.extend(v);
                pad(&mut t);
            }
            list.push(e);
        }
    }
    let sub_at = u32::try_from(t.len()).map_err(|_| Error::TooLarge)?;
    t.extend(write_ifd(o, &mut list, sub.next)?);
    match pointer {
        Some(e) => put(&mut t, e.at, &o.b32(sub_at))?,
        None => {
            let mut list = keep(&first, EXIF_IFD);
            list.push(entry(o, EXIF_IFD, 4, 1, sub_at));
            let at = u32::try_from(t.len()).map_err(|_| Error::TooLarge)?;
            t.extend(write_ifd(o, &mut list, first.next)?);
            put(&mut t, 4, &o.b32(at))?;
        }
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;
    const A: &str = "6BE98191-AE1F-42CB-8B43-000000000001";
    const B: &str = "6BE98191-AE1F-42CB-8B43-000000000002";

    #[test]
    fn identifier_from_nothing_then_replaced_in_place() {
        let a = set_content_id(None, A, None).unwrap();
        assert_eq!(read(&a).unwrap().content_id.as_deref(), Some(A));
        let b = set_content_id(Some(&a), B, None).unwrap();
        assert_eq!(read(&b).unwrap().content_id.as_deref(), Some(B));
        assert_eq!(a.len(), b.len());
    }

    #[test]
    fn other_apple_entries_survive() {
        // one long entry (0x0040, 8 bytes) and one short (0x0021)
        let o = Order { little: false };
        let mut list = vec![entry(o, 0x40, 7, 8, 44), entry(o, 0x21, 9, 1, 77)];
        let mut note = APPLE.to_vec();
        note.extend(write_ifd(o, &mut list, [0; 4]).unwrap());
        assert_eq!(note.len(), 44);
        note.extend(b"HDRstuff");
        let n = apple_note(Some(&note), A).unwrap();
        let i = apple_ifd(&n).unwrap();
        assert_eq!(text(&n, get(&i, APPLE_ID)).as_deref(), Some(A));
        assert_eq!(text(&n, get(&i, 0x40)).as_deref(), Some("HDRstuff"));
        assert_eq!(get(&i, 0x21).unwrap().raw[8..], [0, 0, 0, 77]);
    }

    #[test]
    fn missing_time_is_filled_in() {
        for ms in [1, 951_782_400_000, 1_693_475_235_561, 253_402_300_799_999] {
            let t = set_content_id(None, A, Some(ms)).unwrap();
            let x = read(&t).unwrap();
            assert_eq!((x.taken_ms, x.content_id.as_deref()), (Some(ms), Some(A)));
        }
        assert!(
            !can_write_time(253_402_300_800_000) && !can_write_time(0) && !can_write_time(i64::MIN)
        );
    }

    #[test]
    fn time_with_offset() {
        let f = |a: &str, b: &str, c: &str| millis(a, Some(b.into()), Some(c.into()));
        assert_eq!(
            f("2023:08:31 17:47:15", "+08:00", "561"),
            Some(1_693_475_235_561)
        );
        assert_eq!(f("1970:01:01 00:00:00", "+00:00", ""), Some(0));
        assert_eq!(f("0000:00:00 00:00:00", "+00:00", "0"), None);
        assert_eq!(f("2023:08:31 17:47:15", "?", "x"), None);
        assert_eq!(millis("2023:08:31 17:47:15", None, None), None);
    }
}
