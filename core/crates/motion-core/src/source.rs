//! Random-access input, and output described as a list of new bytes and copied ranges.
use crate::error::{Error, Result};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

pub trait Source {
    fn size(&self) -> u64;
    /// Fill `buf` from `offset`. Must fail with [`Error::Truncated`] rather than return short data.
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()>;
}

impl Source for &[u8] {
    fn size(&self) -> u64 {
        self.len() as u64
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let start = usize::try_from(offset).map_err(|_| Error::Truncated)?;
        let end = start.checked_add(buf.len()).ok_or(Error::Truncated)?;
        buf.copy_from_slice(self.get(start..end).ok_or(Error::Truncated)?);
        Ok(())
    }
}

/// A file read on demand. It must not change while it is in use.
pub struct FileSource {
    file: File,
    len: u64,
}

impl FileSource {
    pub fn open(path: &Path) -> Result<Self> {
        let file = File::open(path)?;
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(Error::Io("not a regular file".into()));
        }
        Ok(Self {
            file,
            len: meta.len(),
        })
    }
}

impl Source for FileSource {
    fn size(&self) -> u64 {
        self.len
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let mut f = &self.file;
        f.seek(SeekFrom::Start(offset))?;
        f.read_exact(buf)?;
        Ok(())
    }
}

/// A window onto a source. Offsets are relative to the window.
#[derive(Clone, Copy)]
pub(crate) struct View<'a> {
    src: &'a dyn Source,
    off: u64,
    len: u64,
}

impl<'a> View<'a> {
    pub fn new(src: &'a dyn Source) -> Self {
        Self {
            src,
            off: 0,
            len: src.size(),
        }
    }
    pub fn len(&self) -> u64 {
        self.len
    }
    pub fn sub(&self, start: u64, end: u64) -> Result<View<'a>> {
        if start > end || end > self.len {
            return Err(Error::Truncated);
        }
        Ok(View {
            src: self.src,
            off: self.off + start,
            len: end - start,
        })
    }
    pub fn fill(&self, off: u64, buf: &mut [u8]) -> Result<()> {
        let end = off.checked_add(buf.len() as u64).ok_or(Error::Truncated)?;
        if end > self.len {
            return Err(Error::Truncated);
        }
        self.src.read_at(self.off + off, buf)
    }
    pub fn read(&self, off: u64, len: u64) -> Result<Vec<u8>> {
        // checked against the real size first, so a lying length field cannot cause a huge allocation
        if off.checked_add(len).is_none_or(|e| e > self.len) {
            return Err(Error::Truncated);
        }
        let mut v = vec![0; usize::try_from(len).map_err(|_| Error::TooLarge)?];
        self.fill(off, &mut v)?;
        Ok(v)
    }
    /// Compare two equally long ranges.
    pub fn same(&self, off: u64, other: &View<'_>, other_off: u64, len: u64) -> Result<bool> {
        let (mut a, mut b) = (vec![0u8; 65536], vec![0u8; 65536]);
        let mut done = 0;
        while done < len {
            let n = (len - done).min(65536) as usize;
            let (Some(x), Some(y)) = (a.get_mut(..n), b.get_mut(..n)) else {
                return Ok(false);
            };
            self.fill(off + done, x)?;
            other.fill(other_off + done, y)?;
            if x != y {
                return Ok(false);
            }
            done += n as u64;
        }
        Ok(true)
    }
}

enum Piece<'a> {
    Data(Vec<u8>),
    Copy(View<'a>),
}

/// A finished file that has not been written yet.
#[derive(Default)]
pub struct Output<'a> {
    pieces: Vec<(u64, Piece<'a>)>,
    len: u64,
}

impl<'a> Output<'a> {
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub(crate) fn data(&mut self, d: Vec<u8>) {
        if !d.is_empty() {
            let n = d.len() as u64;
            self.pieces.push((self.len, Piece::Data(d)));
            self.len += n;
        }
    }
    pub(crate) fn copy(&mut self, v: View<'a>) {
        if v.len > 0 {
            self.pieces.push((self.len, Piece::Copy(v)));
            self.len += v.len;
        }
    }
    pub(crate) fn append(&mut self, other: Output<'a>) {
        for (_, p) in other.pieces {
            match p {
                Piece::Data(d) => self.data(d),
                Piece::Copy(v) => self.copy(v),
            }
        }
    }
    pub fn write_to(&self, w: &mut dyn Write) -> Result<()> {
        let mut buf = vec![0u8; 1 << 18];
        for (_, p) in &self.pieces {
            match p {
                Piece::Data(d) => w.write_all(d)?,
                Piece::Copy(v) => {
                    let mut done = 0;
                    while done < v.len {
                        let n = (v.len - done).min(buf.len() as u64) as usize;
                        let part = buf.get_mut(..n).ok_or(Error::TooLarge)?;
                        v.fill(done, part)?;
                        w.write_all(part)?;
                        done += n as u64;
                    }
                }
            }
        }
        Ok(())
    }
    pub fn to_vec(&self) -> Result<Vec<u8>> {
        let mut v = Vec::with_capacity(usize::try_from(self.len).map_err(|_| Error::TooLarge)?);
        self.write_to(&mut v)?;
        Ok(v)
    }
}

/// A planned file can be read back before it is written; the self-check relies on this.
impl Source for Output<'_> {
    fn size(&self) -> u64 {
        self.len
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let mut i = self.pieces.partition_point(|(s, _)| *s <= offset);
        i = i.saturating_sub(1);
        let (mut pos, mut rest) = (offset, buf);
        while !rest.is_empty() {
            let (start, piece) = self.pieces.get(i).ok_or(Error::Truncated)?;
            let inner = pos - start;
            let len = match piece {
                Piece::Data(d) => d.len() as u64,
                Piece::Copy(v) => v.len,
            };
            let avail = len.checked_sub(inner).ok_or(Error::Truncated)?;
            let n = avail.min(rest.len() as u64) as usize;
            let (now, later) = rest.split_at_mut_checked(n).ok_or(Error::Truncated)?;
            match piece {
                Piece::Data(d) => {
                    let s = inner as usize;
                    now.copy_from_slice(d.get(s..s + n).ok_or(Error::Truncated)?);
                }
                Piece::Copy(v) => v.fill(inner, now)?,
            }
            rest = later;
            pos += n as u64;
            i += 1;
        }
        Ok(())
    }
}
