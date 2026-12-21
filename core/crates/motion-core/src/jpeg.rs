//! JPEG segments. Picture data is never touched; only APP1 segments are replaced or added.
use crate::bmff::{arr, put, tail, u16_at};
use crate::error::{Error, Result};
use crate::source::{Output, View};

pub(crate) const EXIF: &[u8] = b"Exif\0\0";
pub(crate) const XMP: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const MPF: &[u8] = b"MPF\0";

#[derive(Clone, Copy)]
pub(crate) struct Segment {
    marker: u8,
    start: u64,
    end: u64,
}

pub(crate) struct Jpeg<'a> {
    file: View<'a>,
    /// Segments before the first scan.
    segments: Vec<Segment>,
    /// End of the main picture.
    pub end: u64,
}

struct Bytes<'a> {
    v: View<'a>,
    at: u64,
    buf: Vec<u8>,
    base: u64,
}
impl Bytes<'_> {
    fn next(&mut self) -> Result<u8> {
        if self.at >= self.base + self.buf.len() as u64 || self.at < self.base {
            let n = self.v.len().saturating_sub(self.at).min(1 << 16);
            if n == 0 {
                return Err(Error::Truncated);
            }
            self.buf = self.v.read(self.at, n)?;
            self.base = self.at;
        }
        let b = self.buf.get((self.at - self.base) as usize).copied();
        self.at += 1;
        b.ok_or(Error::Truncated)
    }
}

impl<'a> Jpeg<'a> {
    pub fn parse(file: View<'a>) -> Result<Self> {
        let mut r = Bytes {
            v: file,
            at: 2,
            buf: Vec::new(),
            base: 0,
        };
        let mut j = Jpeg {
            file,
            segments: Vec::new(),
            end: 0,
        };
        let mut scan = false;
        loop {
            // between segments there must be a marker; inside a scan, skip picture data up to one
            let mut b = r.next()?;
            if b != 0xff {
                if scan {
                    continue;
                }
                return Err(Error::Damaged("JPEG segments"));
            }
            while b == 0xff {
                b = r.next()?;
            }
            match b {
                0 | 0xd0..=0xd7 if scan => continue,
                0 => return Err(Error::Damaged("JPEG segments")),
                0xd9 => {
                    j.end = r.at;
                    if !scan {
                        return Err(Error::Damaged("JPEG without a picture"));
                    }
                    return Ok(j);
                }
                0x01 | 0xd0..=0xd8 => continue,
                _ => {}
            }
            let start = r.at - 2;
            let len = (u64::from(r.next()?) << 8) | u64::from(r.next()?);
            let end = start + 2 + len;
            if len < 2 {
                return Err(Error::Damaged("JPEG segments"));
            }
            if end > file.len() {
                return Err(Error::Truncated);
            }
            if !scan && b != 0xda {
                j.segments.push(Segment {
                    marker: b,
                    start,
                    end,
                });
            }
            scan |= b == 0xda;
            r.at = end;
        }
    }

    /// The first segment with this marker whose content starts with `name`, and the content after the name.
    fn find(&self, marker: u8, name: &[u8]) -> Result<Option<(Segment, Vec<u8>)>> {
        for s in self.segments.iter().filter(|s| s.marker == marker) {
            let d = self.file.read(s.start + 4, s.end - s.start - 4)?;
            if d.starts_with(name) {
                return Ok(Some((*s, tail(&d, name.len())?.to_vec())));
            }
        }
        Ok(None)
    }

    pub fn exif(&self) -> Result<Option<Vec<u8>>> {
        Ok(self.find(0xe1, EXIF)?.map(|x| x.1))
    }
    pub fn xmp(&self) -> Result<Option<Vec<u8>>> {
        Ok(self.find(0xe1, XMP)?.map(|x| x.1))
    }

    /// Copy the file up to `until` with new EXIF and/or XMP content.
    pub fn rewrite(
        &self,
        until: u64,
        exif: Option<&[u8]>,
        xmp: Option<&[u8]>,
    ) -> Result<Output<'a>> {
        // (start, end, replacement); a new segment goes after JFIF, EXIF first
        let mut edits: Vec<(u64, u64, Vec<u8>)> = Vec::new();
        let first = self
            .segments
            .iter()
            .take_while(|s| s.marker == 0xe0)
            .map(|s| s.end)
            .last()
            .unwrap_or(2);
        let exif_end = self.find(0xe1, EXIF)?.map(|(s, _)| s.end);
        for (name, new, missing) in [(EXIF, exif, first), (XMP, xmp, exif_end.unwrap_or(first))] {
            let Some(new) = new else { continue };
            let size = u16::try_from(new.len() + name.len() + 2)
                .map_err(|_| Error::Unsupported("photo details too large for a JPEG segment"))?;
            let seg = [&[0xff, 0xe1], &size.to_be_bytes()[..], name, new].concat();
            match self.find(0xe1, name)? {
                Some((s, _)) => edits.push((s.start, s.end, seg)),
                None => edits.push((missing, missing, seg)),
            }
        }
        // stable: a new EXIF segment stays in front of a new XMP segment at the same place
        edits.sort_by_key(|e| e.0);
        let moved = |at: u64| -> i64 {
            edits
                .iter()
                .filter(|e| e.1 <= at)
                .map(|e| e.2.len() as i64 - (e.1 - e.0) as i64)
                .sum()
        };
        // The index holds absolute sizes and distances; work out each one from where things really end up.
        // (Whether the file grew does not tell: the changes around the index can cancel each other out.)
        if let Some(m) = self.pictures()? {
            let mut seg = self
                .file
                .read(m.segment.start, m.segment.end - m.segment.start)?;
            let base = m.base as i64 + moved(m.base);
            for p in &m.list {
                match p.at {
                    None => {
                        let end = self.end as i64 + moved(self.end);
                        // only correct the size if it was right before
                        let old = self.end as i64 - i64::from(p.size);
                        m.set(&mut seg, p.entry + 4, end - old)?;
                    }
                    Some(at) => {
                        let mut h = [0; 2];
                        self.file.fill(at, &mut h)?;
                        if h != [0xff, 0xd8] {
                            return Err(Error::Unsupported("photo with a wrong HDR picture index"));
                        }
                        m.set(&mut seg, p.entry + 8, at as i64 + moved(at) - base)?;
                        m.set(&mut seg, p.entry + 4, self.fitting(p, until)?.into())?;
                    }
                }
            }
            edits.push((m.segment.start, m.segment.end, seg));
            edits.sort_by_key(|e| e.0);
        }
        let (mut out, mut p) = (Output::default(), 0);
        for (s, e, d) in edits {
            out.copy(self.file.sub(p, s)?);
            out.data(d);
            p = e;
        }
        out.copy(self.file.sub(p, until)?);
        Ok(out)
    }

    /// The multi-picture index, used for HDR gain maps.
    pub fn pictures(&self) -> Result<Option<Pictures>> {
        const BAD: Error = Error::Damaged("multi-picture index");
        let Some((segment, d)) = self.find(0xe2, MPF)? else {
            return Ok(None);
        };
        let little = match d.get(..4) {
            Some(b"II*\0") => true,
            Some(b"MM\0*") => false,
            _ => return Err(BAD),
        };
        let g32 = |at: usize| -> Result<u32> {
            let b = arr(&d, at).map_err(|_| BAD)?;
            Ok(if little {
                u32::from_le_bytes(b)
            } else {
                u32::from_be_bytes(b)
            })
        };
        let g16 = |at: usize| -> Result<u16> {
            let x = u16_at(&d, at).map_err(|_| BAD)?;
            Ok(if little { x.swap_bytes() } else { x })
        };
        let mut m = Pictures {
            segment,
            base: segment.start + 8,
            little,
            list: Vec::new(),
        };
        let dir = g32(4)? as usize;
        for i in 0..usize::from(g16(dir)?) {
            let e = dir + 2 + 12 * i;
            if g16(e)? != 0xb002 {
                continue;
            }
            let (n, at) = (g32(e + 4)? as usize / 16, g32(e + 8)? as usize);
            for k in 0..n {
                let entry = at + 16 * k;
                let (size, off) = (g32(entry + 4)?, u64::from(g32(entry + 8)?));
                if off == 0 && k > 0 {
                    continue;
                }
                m.list.push(Picture {
                    entry,
                    size,
                    at: (off > 0).then_some(m.base + off),
                });
            }
        }
        Ok(Some(m))
    }

    /// Size of a picture in the index. If the index claims more than there is before `until`, the picture's own
    /// end decides.
    fn fitting(&self, p: &Picture, until: u64) -> Result<u32> {
        const WRONG: Error = Error::Unsupported("photo with a wrong HDR picture index");
        let at = p.at.unwrap_or(0);
        if at + u64::from(p.size) <= until {
            return Ok(p.size);
        }
        let v = self.file.sub(at, until).map_err(|_| WRONG)?;
        let j = Jpeg::parse(v).map_err(|_| WRONG)?;
        u32::try_from(j.end).map_err(|_| WRONG)
    }

    /// Does the index claim more than there is?
    pub fn index_too_long(&self, until: u64) -> bool {
        let m = self.pictures().ok().flatten();
        m.iter()
            .flat_map(|m| &m.list)
            .any(|p| p.at.is_some_and(|at| at + u64::from(p.size) > until))
    }

    /// End of the last picture according to the index.
    pub fn pictures_end(&self) -> u64 {
        let m = self.pictures().ok().flatten();
        let ends = m.iter().flat_map(|m| &m.list);
        ends.filter_map(|p| Some(p.at? + u64::from(p.size)))
            .fold(self.end, u64::max)
    }

    /// Compare with a converted file, looking only at the two files. `until` is where the pictures end here.
    pub fn same_picture(&self, until: u64, new: &Jpeg<'_>, new_until: u64) -> Result<()> {
        const BAD: Error = Error::SelfCheck("picture data differs");
        let same = |a: u64, a_end: u64, b: u64, b_end: u64| -> Result<bool> {
            Ok(a_end.checked_sub(a) == b_end.checked_sub(b)
                && a <= a_end
                && self.file.same(a, &new.file, b, a_end - a)?)
        };
        let others = |j: &Jpeg| -> Result<Vec<Segment>> {
            let mut v = Vec::new();
            for s in &j.segments {
                let d = j.file.read(s.start + 4, (s.end - s.start - 4).min(40))?;
                let ours = s.marker == 0xe1 && (d.starts_with(EXIF) || d.starts_with(XMP));
                if !ours && !(s.marker == 0xe2 && d.starts_with(MPF)) {
                    v.push(*s);
                }
            }
            Ok(v)
        };
        let (a, b) = (others(self)?, others(new)?);
        if a.len() != b.len() {
            return Err(BAD);
        }
        for (x, y) in a.iter().zip(&b) {
            if !same(x.start, x.end, y.start, y.end)? {
                return Err(BAD);
            }
        }
        let scan = |j: &Jpeg| j.segments.last().map_or(2, |s| s.end);
        if !same(scan(self), self.end, scan(new), new.end)?
            || !same(self.end, until, new.end, new_until)?
        {
            return Err(BAD);
        }
        let list = |j: &Jpeg| Ok::<_, Error>(j.pictures()?.map_or(Vec::new(), |m| m.list));
        let (a, b) = (list(self)?, list(new)?);
        const INDEX: Error = Error::SelfCheck("HDR picture index is wrong");
        if a.len() != b.len() {
            return Err(INDEX);
        }
        for (x, y) in a.iter().zip(&b) {
            let ok = match (x.at, y.at) {
                (None, None) => {
                    u64::from(x.size).abs_diff(self.end) == u64::from(y.size).abs_diff(new.end)
                }
                (Some(p), Some(q)) if self.fitting(x, until)? == y.size => {
                    let mut h = [0; 2];
                    new.file.fill(q, &mut h)?;
                    h == [0xff, 0xd8] && self.file.same(p, &new.file, q, y.size.into())?
                }
                _ => false,
            };
            if !ok {
                return Err(INDEX);
            }
        }
        Ok(())
    }
}

pub(crate) struct Pictures {
    segment: Segment,
    /// Distances count from here.
    base: u64,
    little: bool,
    list: Vec<Picture>,
}

struct Picture {
    /// Place of the 16-byte entry in the index.
    entry: usize,
    size: u32,
    /// Place in the file; `None` for the main picture.
    at: Option<u64>,
}

impl Pictures {
    fn set(&self, segment: &mut [u8], at: usize, v: i64) -> Result<()> {
        let v = u32::try_from(v).map_err(|_| Error::Damaged("multi-picture index"))?;
        let b = if self.little {
            v.to_le_bytes()
        } else {
            v.to_be_bytes()
        };
        put(segment, 8 + at, &b)
    }
}
