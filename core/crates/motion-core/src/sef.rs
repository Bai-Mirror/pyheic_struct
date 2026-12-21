//! Samsung's trailer: data blocks, then a little-endian directory "SEFH … SEFT".
use crate::bmff::{arr, tail};
use crate::error::{Error, Result};
use crate::source::{Output, Source, View};

pub(crate) const MOTION: u16 = 0x0a30;
pub(crate) const MOTION_NAME: &[u8] = b"MotionPhoto_Data";
const UTC: u16 = 0x0a01;
pub(crate) const TWO_CLIPS: Error = Error::Unsupported("photo with more than one clip");

fn le32(d: &[u8], at: usize) -> Result<u32> {
    Ok(u32::from_le_bytes(arr(d, at)?))
}

#[derive(Debug, PartialEq)]
pub(crate) enum Clip {
    /// The clip itself, stored in the trailer (JPEG): offset, length.
    Inline(u64, u64),
    /// Only a pointer to a clip stored elsewhere (HEIC): offset, length.
    Pointer(u64, u64),
}

#[derive(Debug)]
pub(crate) struct Sef {
    /// First byte of the first data block.
    pub start: u64,
    pub clip: Option<Clip>,
    /// All other blocks.
    pub others: Vec<Block>,
    /// Bytes in the trailer that no directory entry mentions.
    pub unlisted: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct Block {
    code: u16,
    /// Empty if only the ends of the file are at hand.
    pub name: String,
    at: u64,
    len: u64,
}

impl Block {
    /// Length of the value, without the block's own header.
    pub fn size(&self) -> u64 {
        self.len.saturating_sub(8 + self.name.len() as u64)
    }
    /// The value, or nothing if it is too long to be a short record.
    pub fn value(&self, file: View<'_>) -> Result<Vec<u8>> {
        if self.size() > 1 << 16 {
            return Ok(Vec::new());
        }
        let end = self.at + self.len;
        file.read(end - self.size(), self.size())
    }
}

/// Look for a trailer at the end of `v`.
pub(crate) fn find(v: View<'_>) -> Result<Option<Sef>> {
    let Some(at) = v.len().checked_sub(8) else {
        return Ok(None);
    };
    let end = v.read(at, 8)?;
    if tail(&end, 4)? != b"SEFT" {
        return Ok(None);
    }
    const BAD: Error = Error::Damaged("Samsung trailer");
    let n = u64::from(le32(&end, 0)?);
    let dir_at = at.checked_sub(n).ok_or(BAD)?;
    if !(12..=1 << 20).contains(&n) {
        return Err(BAD);
    }
    let dir = v.read(dir_at, n)?;
    if !dir.starts_with(b"SEFH") {
        return Err(BAD);
    }
    let count = le32(&dir, 8)? as usize;
    let mut s = Sef {
        start: dir_at,
        clip: None,
        others: Vec::new(),
        unlisted: 0,
    };
    if count > 4096 {
        return Err(BAD);
    }
    let mut listed = 0u64;
    for i in 0..count {
        let e = 12 + 12 * i;
        let code = u16::from_le_bytes(arr(&dir, e + 2).map_err(|_| BAD)?);
        let back = u64::from(le32(&dir, e + 4).map_err(|_| BAD)?);
        let len = u64::from(le32(&dir, e + 8).map_err(|_| BAD)?);
        let from = dir_at.checked_sub(back).ok_or(BAD)?;
        if len < 8 || len > back {
            return Err(BAD);
        }
        s.start = s.start.min(from);
        listed = listed.saturating_add(len);
        if code != MOTION {
            s.others.push(Block {
                code,
                name: name(v, from, len).unwrap_or_default(),
                at: from,
                len,
            });
            continue;
        }
        let head = 8 + MOTION_NAME.len() as u64;
        let size = len.checked_sub(head).ok_or(BAD)?;
        let at = from + head;
        // when only the ends of a file are at hand, a long block is the clip itself
        let clip = if size == 12 {
            let p = v.read(at, 12)?;
            if !p.starts_with(b"mpv") {
                return Err(BAD);
            }
            let be = |i| arr(&p, i).map(u32::from_be_bytes).map(u64::from);
            Clip::Pointer(be(4)?, be(8)?)
        } else {
            Clip::Inline(at, size)
        };
        // the same block may be listed twice; two different ones would mean losing a clip
        if s.clip.as_ref().is_some_and(|c| *c != clip) {
            return Err(TWO_CLIPS);
        }
        s.clip = Some(clip);
    }
    s.unlisted = (dir_at - s.start).saturating_sub(listed);
    Ok(Some(s))
}

fn name(v: View<'_>, at: u64, len: u64) -> Result<String> {
    let n = u64::from(le32(&v.read(at, 8)?, 4)?).min(len.saturating_sub(8));
    let d = v.read(at + 8, n.min(256))?;
    Ok(String::from_utf8_lossy(&d).into_owned())
}

fn block(code: u16, name: &[u8]) -> Vec<u8> {
    let mut d = vec![0, 0];
    d.extend(code.to_le_bytes());
    d.extend((name.len() as u32).to_le_bytes());
    d.extend(name);
    d
}

/// What goes before and after the value of the motion photo block. Blocks the photo already had are kept.
/// `value_len` is the clip length for JPEG, or 12 for the pointer used in HEIC.
pub(crate) fn build<'a>(
    file: View<'a>,
    old: &[Block],
    taken_ms: Option<i64>,
    value_len: u64,
) -> Result<(Output<'a>, Vec<u8>)> {
    let mut before = Output::default();
    let mut list = Vec::new();
    for b in old {
        list.push((b.code, before.size(), b.len));
        before.copy(file.sub(b.at, b.at + b.len)?);
    }
    if let Some(ms) = taken_ms.filter(|t| *t >= 0 && !old.iter().any(|b| b.code == UTC)) {
        let mut d = block(UTC, b"Image_UTC_Data");
        d.extend(ms.to_string().as_bytes());
        list.push((UTC, before.size(), d.len() as u64));
        before.data(d);
    }
    let head = block(MOTION, MOTION_NAME);
    let (at, len) = (before.size(), head.len() as u64 + value_len);
    before.data(head);
    list.push((MOTION, at, len));
    let total = at + len;
    let mut dir = b"SEFH".to_vec();
    dir.extend(107u32.to_le_bytes());
    dir.extend((list.len() as u32).to_le_bytes());
    for (code, at, len) in list {
        dir.extend([0, 0]);
        dir.extend(code.to_le_bytes());
        for x in [total - at, len] {
            dir.extend(u32::try_from(x).map_err(|_| Error::TooLarge)?.to_le_bytes());
        }
    }
    let n = dir.len() as u32;
    dir.extend(n.to_le_bytes());
    dir.extend(b"SEFT");
    Ok((before, dir))
}

/// Are all blocks of one file, except the time stamp, in the other with the same content?
pub(crate) fn same_blocks(a: View<'_>, x: &[Block], b: View<'_>, y: &[Block]) -> Result<bool> {
    // a time stamp may have been added, nothing is ever reordered
    let mut rest = y.iter();
    for p in x {
        let Some(q) = rest.find(|q| q.code == p.code && q.name == p.name && q.len == p.len) else {
            return Ok(false);
        };
        if !a.same(p.at, &b, q.at, p.len)? {
            return Ok(false);
        }
    }
    Ok(true)
}
