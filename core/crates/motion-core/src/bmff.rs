//! ISO base media boxes, plus checked big-endian access.
use crate::error::{Error, Result};
use crate::source::{Output, View};

pub(crate) type Kind = [u8; 4];

pub(crate) const SHORT: Error = Error::Damaged("a box is shorter than its fields");

pub(crate) fn bytes(d: &[u8], at: usize, n: usize) -> Result<&[u8]> {
    at.checked_add(n).and_then(|e| d.get(at..e)).ok_or(SHORT)
}
pub(crate) fn tail(d: &[u8], at: usize) -> Result<&[u8]> {
    d.get(at..).ok_or(SHORT)
}
pub(crate) fn arr<const N: usize>(d: &[u8], at: usize) -> Result<[u8; N]> {
    bytes(d, at, N)?.try_into().map_err(|_| SHORT)
}
pub(crate) fn u8_at(d: &[u8], at: usize) -> Result<u8> {
    d.get(at).copied().ok_or(SHORT)
}
pub(crate) fn u16_at(d: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_be_bytes(arr(d, at)?))
}
pub(crate) fn u32_at(d: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_be_bytes(arr(d, at)?))
}
pub(crate) fn u64_at(d: &[u8], at: usize) -> Result<u64> {
    Ok(u64::from_be_bytes(arr(d, at)?))
}
pub(crate) fn put(d: &mut [u8], at: usize, v: &[u8]) -> Result<()> {
    let e = at.checked_add(v.len()).ok_or(SHORT)?;
    d.get_mut(at..e).ok_or(SHORT)?.copy_from_slice(v);
    Ok(())
}

/// Sequential reader.
pub(crate) struct Rd<'a> {
    pub d: &'a [u8],
    pub at: usize,
}
impl<'a> Rd<'a> {
    pub fn new(d: &'a [u8], at: usize) -> Self {
        Self { d, at }
    }
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let r = bytes(self.d, self.at, n)?;
        self.at += n;
        Ok(r)
    }
    /// Unsigned big-endian integer of 0 to 8 bytes.
    pub fn uint(&mut self, n: usize) -> Result<u64> {
        Ok(self
            .take(n)?
            .iter()
            .fold(0, |a, b| (a << 8) | u64::from(*b)))
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(self.uint(2)? as u16)
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(self.uint(4)? as u32)
    }
}

/// Where a box sits in its parent.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BoxAt {
    pub kind: Kind,
    pub start: u64,
    /// First byte after the header.
    pub body: u64,
    pub end: u64,
    /// The size field was 0: "until the end of the file".
    pub open: bool,
}

fn header(h: &[u8], start: u64, limit: u64) -> Result<BoxAt> {
    let size = u64::from(u32_at(h, 0).map_err(|_| Error::Truncated)?);
    let kind = arr(h, 4).map_err(|_| Error::Truncated)?;
    let (head, size, open) = match size {
        0 => (8, limit - start, true),
        1 => (16, u64_at(h, 8).map_err(|_| Error::Truncated)?, false),
        n => (8, n, false),
    };
    if size < head {
        return Err(Error::Damaged("a box is smaller than its own header"));
    }
    if size > limit - start {
        return Err(Error::Truncated);
    }
    Ok(BoxAt {
        kind,
        start,
        body: start + head,
        end: start + size,
        open,
    })
}

/// Boxes directly inside `v`. On failure the boxes before the bad spot are returned as well.
pub(crate) fn walk(v: View<'_>) -> (Vec<BoxAt>, Option<Error>) {
    let (mut out, mut p) = (Vec::new(), 0);
    while p < v.len() {
        let mut h = [0u8; 16];
        let n = (v.len() - p).min(16) as usize;
        let r = match h.get_mut(..n) {
            Some(b) => v.fill(p, b).and_then(|()| header(b, p, v.len())),
            None => Err(Error::Truncated),
        };
        match r {
            Ok(b) => {
                p = b.end;
                out.push(b);
            }
            Err(e) => return (out, Some(e)),
        }
    }
    (out, None)
}

/// A box inside a slice already in memory.
#[derive(Clone, Copy)]
pub(crate) struct Mem<'a> {
    pub kind: Kind,
    /// Offset of the header in the slice that was parsed.
    pub start: usize,
    pub whole: &'a [u8],
    pub body: &'a [u8],
}

pub(crate) fn boxes(d: &[u8]) -> Result<Vec<Mem<'_>>> {
    let (mut out, mut p) = (Vec::new(), 0usize);
    while p < d.len() {
        let rest = tail(d, p)?;
        if rest.len() < 8 {
            // QuickTime ends some containers with a 32-bit zero
            if rest.iter().all(|b| *b == 0) {
                break;
            }
            return Err(SHORT);
        }
        let b = header(rest, 0, rest.len() as u64).map_err(|e| match e {
            Error::Truncated => Error::Damaged("a box is larger than its parent"),
            e => e,
        })?;
        let (body, end) = (b.body as usize, b.end as usize);
        out.push(Mem {
            kind: b.kind,
            start: p,
            whole: bytes(rest, 0, end)?,
            body: bytes(rest, body, end - body)?,
        });
        p += end;
    }
    Ok(out)
}

pub(crate) fn find<'a>(list: &[Mem<'a>], kind: &Kind) -> Option<Mem<'a>> {
    list.iter().find(|b| &b.kind == kind).copied()
}

pub(crate) fn make(kind: &Kind, parts: &[&[u8]]) -> Result<Vec<u8>> {
    let n = 8 + parts.iter().map(|p| p.len()).sum::<usize>();
    let mut v = Vec::with_capacity(n);
    v.extend(u32::try_from(n).map_err(|_| Error::TooLarge)?.to_be_bytes());
    v.extend(kind);
    for p in parts {
        v.extend(*p);
    }
    Ok(v)
}

/// Header for a box whose body is written separately.
pub(crate) fn head(kind: &Kind, body: u64) -> Result<Vec<u8>> {
    let n = u32::try_from(body + 8).map_err(|_| Error::TooLarge)?;
    Ok([&n.to_be_bytes()[..], kind].concat())
}

/// Where the kept top-level boxes of a file end up in the new file.
#[derive(Default)]
pub(crate) struct Layout {
    kept: Vec<(BoxAt, u64)>,
    pub len: u64,
}

impl Layout {
    pub fn keep(&mut self, b: BoxAt) {
        self.kept.push((b, self.len));
        self.len += b.end - b.start;
    }
    /// Room for something newly written; returns where it starts.
    pub fn reserve(&mut self, n: u64) -> u64 {
        let at = self.len;
        self.len += n;
        at
    }
    /// New position of a range that must lie inside one kept box.
    pub fn map(&self, off: u64, len: u64) -> Option<u64> {
        let end = off.checked_add(len)?;
        // kept boxes are in file order
        let i = self.kept.partition_point(|(b, _)| b.start <= off);
        let (b, at) = self.kept.get(i.checked_sub(1)?)?;
        (off >= b.body && end <= b.end).then(|| off - b.start + at)
    }
}

/// Copy a box, giving it a real size if it ran "until the end of the file", with `blank` ranges zeroed.
pub(crate) fn copy_box<'a>(
    out: &mut Output<'a>,
    v: View<'a>,
    b: BoxAt,
    blank: &[(u64, u64)],
) -> Result<()> {
    let mut p = b.start;
    if b.open {
        out.data(head(&b.kind, b.end - b.body)?);
        p = b.body;
    }
    for &(s, e) in blank {
        if s >= p && e <= b.end && s < e {
            out.copy(v.sub(p, s)?);
            out.data(vec![
                0;
                usize::try_from(e - s).map_err(|_| Error::TooLarge)?
            ]);
            p = e;
        }
    }
    out.copy(v.sub(p, b.end)?);
    Ok(())
}
