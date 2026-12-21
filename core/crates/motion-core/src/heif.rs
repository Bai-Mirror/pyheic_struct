//! The HEIC `meta` box: item list, locations and references, with item ids that can be moved around.
use crate::bmff::*;
use crate::error::{Error, Result};
use crate::source::{Output, View};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Larger `meta` boxes than this are not photos.
const META_MAX: u64 = 64 << 20;
/// A 200-megapixel photo in 512-pixel tiles has about 800 items.
const ITEMS_MAX: usize = 20_000;

#[derive(Clone)]
pub(crate) struct Item {
    pub id: u32,
    pub kind: Kind,
    /// Only for `mime` items.
    pub content_type: Vec<u8>,
    /// Body of the `infe` box.
    raw: Vec<u8>,
}

impl Item {
    fn parse(raw: &[u8]) -> Result<Self> {
        let v = u8_at(raw, 0)?;
        let (id, at) = match v {
            0..=2 => (u32::from(u16_at(raw, 4)?), 8),
            3 => (u32_at(raw, 4)?, 10),
            _ => return Err(Error::Unsupported("infe version")),
        };
        let (mut kind, mut content_type) = ([0; 4], Vec::new());
        if v >= 2 {
            kind = arr(raw, at)?;
            if &kind == b"mime" {
                let mut parts = tail(raw, at + 4)?.split(|b| *b == 0);
                parts.next();
                content_type = parts.next().unwrap_or_default().to_vec();
            }
        }
        Ok(Self {
            id,
            kind,
            content_type,
            raw: raw.to_vec(),
        })
    }
    pub fn new(id: u32, kind: &Kind, content_type: &str) -> Result<Self> {
        let mut raw = vec![2, 0, 0, 1, 0, 0, 0, 0];
        raw.extend(kind);
        raw.push(0);
        if !content_type.is_empty() {
            raw.extend(content_type.as_bytes());
            raw.push(0);
        }
        let mut it = Self {
            id: 0,
            kind: *kind,
            content_type: content_type.into(),
            raw,
        };
        it.set_id(id)?;
        Ok(it)
    }
    fn set_id(&mut self, id: u32) -> Result<()> {
        self.id = id;
        let v = u8_at(&self.raw, 0)?;
        if v == 3 {
            return put(&mut self.raw, 4, &id.to_be_bytes());
        }
        if let Ok(id) = u16::try_from(id) {
            return put(&mut self.raw, 4, &id.to_be_bytes());
        }
        if v < 2 {
            return Err(Error::Unsupported("32-bit item id in an old item list"));
        }
        let mut raw = vec![3];
        raw.extend(bytes(&self.raw, 1, 3)?);
        raw.extend(id.to_be_bytes());
        raw.extend(tail(&self.raw, 6)?);
        self.raw = raw;
        Ok(())
    }
    pub fn is_xmp(&self) -> bool {
        &self.kind == b"mime" && self.content_type == b"application/rdf+xml"
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pos {
    /// Offset in the original file.
    File(u64),
    /// Offset in `idat` or in another item; unaffected by moving boxes.
    Inner(u64),
    /// Offset in the newly added `mdat`.
    New(u64),
}

#[derive(Clone, Debug)]
pub(crate) struct Extent {
    index: u64,
    pub pos: Pos,
    pub len: u64,
}

#[derive(Clone)]
pub(crate) struct Loc {
    method: u8,
    data_ref: u16,
    pub extents: Vec<Extent>,
}

#[derive(Clone)]
pub(crate) struct Ref {
    pub kind: Kind,
    pub from: u32,
    pub to: Vec<u32>,
}

#[derive(Clone)]
enum Child {
    Iinf,
    Iloc,
    Iref,
    Idat,
    /// A whole box kept as it is, apart from item ids in `iprp` and `grpl`.
    Raw(Kind, Vec<u8>),
}

#[derive(Clone)]
pub(crate) struct Meta {
    full: [u8; 4],
    order: Vec<Child>,
    iinf_version: u8,
    iloc_version: u8,
    index_size: usize,
    iref_version: u8,
    pub primary: u32,
    pub items: Vec<Item>,
    pub locs: BTreeMap<u32, Loc>,
    pub refs: Vec<Ref>,
    pub idat: Vec<u8>,
}

impl Meta {
    pub fn parse(file: View<'_>, at: BoxAt) -> Result<Self> {
        if at.end - at.body > META_MAX {
            return Err(Error::Unsupported("very large meta box"));
        }
        let d = file.read(at.body, at.end - at.body)?;
        let mut m = Meta {
            full: arr(&d, 0)?,
            order: Vec::new(),
            iinf_version: 0,
            iloc_version: 0,
            index_size: 0,
            iref_version: 0,
            primary: 0,
            items: Vec::new(),
            locs: BTreeMap::new(),
            refs: Vec::new(),
            idat: Vec::new(),
        };
        let mut seen = HashSet::new();
        for b in boxes(tail(&d, 4)?)? {
            let single = matches!(&b.kind, b"iinf" | b"iloc" | b"iref" | b"idat" | b"pitm");
            if single && !seen.insert(b.kind) {
                return Err(Error::Damaged("duplicate box in meta"));
            }
            let child = match &b.kind {
                b"iinf" => {
                    m.parse_iinf(b.body)?;
                    Child::Iinf
                }
                b"iloc" => {
                    m.parse_iloc(b.body, file.len())?;
                    Child::Iloc
                }
                b"iref" => {
                    m.parse_iref(b.body)?;
                    Child::Iref
                }
                b"idat" => {
                    m.idat = b.body.to_vec();
                    Child::Idat
                }
                _ => {
                    if &b.kind == b"pitm" {
                        m.primary = if u8_at(b.body, 0)? == 0 {
                            u32::from(u16_at(b.body, 4)?)
                        } else {
                            u32_at(b.body, 4)?
                        };
                    }
                    // written again with a plain 32-bit length, which the renaming code relies on
                    Child::Raw(b.kind, make(&b.kind, &[b.body])?)
                }
            };
            m.order.push(child);
        }
        for k in [b"iinf", b"iloc", b"pitm"] {
            if !seen.contains(k) {
                return Err(Error::Damaged("meta has no item list"));
            }
        }
        if m.item(m.primary).is_none() || !m.locs.contains_key(&m.primary) {
            return Err(Error::Damaged("the main image is not in the item list"));
        }
        for l in m.locs.values() {
            for e in &l.extents {
                let end = match e.pos {
                    Pos::Inner(o) if l.method == 1 => o.checked_add(e.len),
                    _ => continue,
                };
                if end.is_none_or(|n| n > m.idat.len() as u64) {
                    return Err(Error::Damaged("item data outside idat"));
                }
            }
        }
        Ok(m)
    }

    fn parse_iinf(&mut self, d: &[u8]) -> Result<()> {
        self.iinf_version = u8_at(d, 0)?;
        let (count, at) = if self.iinf_version == 0 {
            (u32::from(u16_at(d, 4)?), 6)
        } else {
            (u32_at(d, 4)?, 8)
        };
        let mut ids = HashSet::new();
        for b in boxes(tail(d, at)?)? {
            if &b.kind != b"infe" {
                return Err(Error::Unsupported("unknown box in the item list"));
            }
            let it = Item::parse(b.body)?;
            if !ids.insert(it.id) {
                return Err(Error::Damaged("duplicate item id"));
            }
            self.items.push(it);
            if self.items.len() > ITEMS_MAX {
                return Err(Error::Unsupported("too many items"));
            }
        }
        if self.items.len() as u64 != u64::from(count) {
            return Err(Error::Damaged("item count is wrong"));
        }
        Ok(())
    }

    fn parse_iloc(&mut self, d: &[u8], file_len: u64) -> Result<()> {
        let v = u8_at(d, 0)?;
        if v > 2 {
            return Err(Error::Unsupported("iloc version"));
        }
        self.iloc_version = v;
        let (a, b) = (u8_at(d, 4)?, u8_at(d, 5)?);
        let (off_size, len_size) = (usize::from(a >> 4), usize::from(a & 15));
        let (base_size, index) = (usize::from(b >> 4), usize::from(b & 15));
        let index_size = if v == 0 { 0 } else { index };
        if [off_size, len_size, base_size, index_size]
            .iter()
            .any(|n| ![0, 4, 8].contains(n))
        {
            return Err(Error::Damaged("iloc field width"));
        }
        if len_size == 0 {
            return Err(Error::Unsupported("items without a stored length"));
        }
        self.index_size = index_size;
        let id_size = if v < 2 { 2 } else { 4 };
        let mut r = Rd::new(d, 6);
        let count = r.uint(id_size)?;
        let mut total = 0u64;
        for _ in 0..count {
            let id = r.uint(id_size)? as u32;
            let method = if v == 0 { 0 } else { (r.u16()? & 15) as u8 };
            let data_ref = r.u16()?;
            let base = r.uint(base_size)?;
            let n = r.u16()?;
            if method > 2 {
                return Err(Error::Unsupported("iloc construction method"));
            }
            let mut extents = Vec::new();
            for _ in 0..n {
                let index = r.uint(index_size)?;
                let off = base
                    .checked_add(r.uint(off_size)?)
                    .ok_or(Error::Damaged("item offset"))?;
                let len = r.uint(len_size)?;
                if method == 0 {
                    if data_ref != 0 {
                        return Err(Error::Unsupported("item data in another file"));
                    }
                    if off.checked_add(len).is_none_or(|e| e > file_len) {
                        return Err(Error::Truncated);
                    }
                }
                total = total.saturating_add(len);
                extents.push(Extent {
                    index,
                    pos: if method == 0 {
                        Pos::File(off)
                    } else {
                        Pos::Inner(off)
                    },
                    len,
                });
            }
            let l = Loc {
                method,
                data_ref,
                extents,
            };
            if self.locs.insert(id, l).is_some() {
                return Err(Error::Damaged("duplicate item location"));
            }
        }
        // Guards against tiny files that describe endless overlapping data.
        if total > file_len.saturating_mul(4) {
            return Err(Error::Damaged("item data overlaps too much"));
        }
        Ok(())
    }

    fn parse_iref(&mut self, d: &[u8]) -> Result<()> {
        self.iref_version = u8_at(d, 0)?;
        let w = match self.iref_version {
            0 => 2,
            1 => 4,
            _ => return Err(Error::Unsupported("iref version")),
        };
        for b in boxes(tail(d, 4)?)? {
            let mut r = Rd::new(b.body, 0);
            let from = r.uint(w)? as u32;
            let n = r.u16()?;
            let to = (0..n)
                .map(|_| r.uint(w).map(|x| x as u32))
                .collect::<Result<_>>()?;
            self.refs.push(Ref {
                kind: b.kind,
                from,
                to,
            });
            if self.refs.len() > 4 * ITEMS_MAX {
                return Err(Error::Unsupported("too many items"));
            }
        }
        Ok(())
    }

    pub fn item(&self, id: u32) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// The first item of a kind that describes the main image. Items that describe nothing apply to the whole file.
    fn main_item(&self, wanted: impl Fn(&Item) -> bool) -> Option<u32> {
        let mut about: HashMap<u32, bool> = HashMap::new();
        for r in self.refs.iter().filter(|r| &r.kind == b"cdsc") {
            *about.entry(r.from).or_default() |= r.to.contains(&self.primary);
        }
        self.items
            .iter()
            .find(|i| wanted(i) && about.get(&i.id).copied().unwrap_or(true))
            .map(|i| i.id)
    }

    pub fn main_exif(&self) -> Option<u32> {
        self.main_item(|i| &i.kind == b"Exif")
    }

    pub fn main_xmp(&self) -> Option<u32> {
        self.main_item(Item::is_xmp)
    }

    pub fn read_item(&self, file: View<'_>, id: u32) -> Result<Vec<u8>> {
        let l = self
            .locs
            .get(&id)
            .ok_or(Error::Damaged("item without a location"))?;
        if l.extents.len() > 1024 {
            return Err(Error::Unsupported("metadata in too many fragments"));
        }
        let mut out = Vec::new();
        for e in &l.extents {
            match e.pos {
                Pos::File(o) => out.extend(file.read(o, e.len)?),
                Pos::Inner(o) if l.method == 1 => {
                    out.extend(bytes(&self.idat, o as usize, e.len as usize)?)
                }
                _ => return Err(Error::Unsupported("metadata built from other items")),
            }
        }
        Ok(out)
    }

    pub fn free_id(&self) -> Result<u32> {
        let ids = self.items.iter().map(|i| i.id);
        ids.chain(self.locs.keys().copied())
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::Unsupported("no free item id"))
    }

    pub fn describe_primary(&mut self, id: u32) {
        let primary = self.primary;
        self.refs.insert(
            0,
            Ref {
                kind: *b"cdsc",
                from: id,
                to: vec![primary],
            },
        );
    }

    /// Rename items everywhere they are mentioned.
    pub fn rename(&mut self, map: &BTreeMap<u32, u32>) -> Result<()> {
        let new = |id: u32| map.get(&id).copied().unwrap_or(id);
        for i in &mut self.items {
            if map.contains_key(&i.id) {
                i.set_id(new(i.id))?;
            }
        }
        self.locs = std::mem::take(&mut self.locs)
            .into_iter()
            .map(|(k, v)| (new(k), v))
            .collect();
        for r in &mut self.refs {
            r.from = new(r.from);
            r.to.iter_mut().for_each(|t| *t = new(*t));
        }
        for c in &mut self.order {
            match c {
                Child::Raw(kind, raw) if kind == b"iprp" => *raw = rename_iprp(raw, map)?,
                Child::Raw(kind, raw) if kind == b"grpl" => rename_grpl(raw, map)?,
                _ => {}
            }
        }
        Ok(())
    }

    /// Files edited by other tools may list `mime` items with decreasing numbers, which readers complain about.
    /// Hands the same numbers out again in increasing order, keeps the list order, and returns the renames.
    pub fn sort_mime_ids(&mut self) -> Result<BTreeMap<u32, u32>> {
        let old: Vec<u32> = self
            .items
            .iter()
            .filter(|i| &i.kind == b"mime")
            .map(|i| i.id)
            .collect();
        let mut new = old.clone();
        new.sort_unstable();
        let map: BTreeMap<u32, u32> = old.into_iter().zip(new).filter(|(a, b)| a != b).collect();
        if !map.is_empty() {
            self.rename(&map)?;
        }
        Ok(map)
    }

    /// Point an item at data in the new `mdat`. Returns file ranges that nobody uses any more.
    pub fn move_item(&mut self, id: u32, at: u64, len: u64) -> Vec<(u64, u64)> {
        let new = Loc {
            method: 0,
            data_ref: 0,
            extents: vec![Extent {
                index: 0,
                pos: Pos::New(at),
                len,
            }],
        };
        let Some(old) = self.locs.insert(id, new) else {
            return Vec::new();
        };
        let mut unused = Vec::new();
        for e in &old.extents {
            let shared = |other: &Extent| match (e.pos, other.pos) {
                (Pos::File(a), Pos::File(b)) | (Pos::Inner(a), Pos::Inner(b)) => {
                    a < b.saturating_add(other.len) && b < a.saturating_add(e.len)
                }
                _ => false,
            };
            if self.locs.values().any(|l| l.extents.iter().any(shared)) {
                continue;
            }
            match e.pos {
                Pos::File(o) => unused.push((o, o + e.len)),
                Pos::Inner(o) if old.method == 1 => {
                    let r = o as usize..(o + e.len) as usize;
                    if let Some(s) = self.idat.get_mut(r) {
                        s.fill(0);
                    }
                }
                _ => {}
            }
        }
        unused
    }

    /// `at(offset, length)` gives new file positions. The size of the result does not depend on it.
    pub fn build(&self, wide: bool, at: &dyn Fn(Pos, u64) -> Result<u64>) -> Result<Vec<u8>> {
        let mut parts = vec![self.full.to_vec()];
        let mut have_iref = false;
        for c in &self.order {
            parts.push(match c {
                Child::Raw(_, d) => d.clone(),
                Child::Idat => make(b"idat", &[&self.idat])?,
                Child::Iinf => self.build_iinf()?,
                Child::Iloc => self.build_iloc(wide, at)?,
                Child::Iref => {
                    have_iref = true;
                    self.build_iref(self.iref_version)?
                }
            });
        }
        if !have_iref && !self.refs.is_empty() {
            let big = self.refs.iter().any(|r| r.from.max(max_of(&r.to)) > 0xffff);
            parts.push(self.build_iref(u8::from(big))?);
        }
        make(
            b"meta",
            &parts.iter().map(Vec::as_slice).collect::<Vec<_>>(),
        )
    }

    fn build_iinf(&self) -> Result<Vec<u8>> {
        let n = self.items.len();
        let mut d = Vec::new();
        match u16::try_from(n) {
            Ok(n) if self.iinf_version == 0 => {
                d.extend([0; 4]);
                d.extend(n.to_be_bytes());
            }
            _ => {
                d.extend([1, 0, 0, 0]);
                d.extend((n as u32).to_be_bytes());
            }
        }
        for i in &self.items {
            d.extend(make(b"infe", &[&i.raw])?);
        }
        make(b"iinf", &[&d])
    }

    fn build_iloc(&self, wide: bool, at: &dyn Fn(Pos, u64) -> Result<u64>) -> Result<Vec<u8>> {
        let mut v = self.iloc_version;
        if self.locs.values().any(|l| l.method != 0) {
            v = v.max(1);
        }
        if self.locs.keys().any(|k| *k > 0xffff) || self.locs.len() > 0xffff {
            v = 2;
        }
        let w = if wide { 8 } else { 4 };
        let num = |d: &mut Vec<u8>, x: u64, n: usize| -> Result<()> {
            if n < 8 && x >> (8 * n) != 0 {
                return Err(Error::TooLarge);
            }
            d.extend(tail(&x.to_be_bytes(), 8 - n)?);
            Ok(())
        };
        let ids = if v < 2 { 2 } else { 4 };
        let mut d = vec![v, 0, 0, 0, (w * 16 + w) as u8, self.index_size as u8];
        num(&mut d, self.locs.len() as u64, ids)?;
        for (id, l) in &self.locs {
            num(&mut d, u64::from(*id), ids)?;
            if v > 0 {
                num(&mut d, u64::from(l.method), 2)?;
            }
            num(&mut d, u64::from(l.data_ref), 2)?;
            num(&mut d, l.extents.len() as u64, 2)?;
            for e in &l.extents {
                num(&mut d, e.index, self.index_size)?;
                num(&mut d, at(e.pos, e.len)?, w)?;
                num(&mut d, e.len, w)?;
            }
        }
        make(b"iloc", &[&d])
    }

    fn build_iref(&self, version: u8) -> Result<Vec<u8>> {
        let mut d = vec![version, 0, 0, 0];
        let id = |b: &mut Vec<u8>, x: u32| -> Result<()> {
            if version == 1 {
                b.extend(x.to_be_bytes());
            } else {
                b.extend(short_id(x)?);
            }
            Ok(())
        };
        for r in &self.refs {
            let mut b = Vec::new();
            id(&mut b, r.from)?;
            b.extend((r.to.len() as u16).to_be_bytes());
            for t in &r.to {
                id(&mut b, *t)?;
            }
            d.extend(make(&r.kind, &[&b])?);
        }
        make(b"iref", &[&d])
    }
}

fn short_id(id: u32) -> Result<[u8; 2]> {
    u16::try_from(id)
        .map(u16::to_be_bytes)
        .map_err(|_| Error::Unsupported("32-bit item id in a 16-bit list"))
}

fn max_of(v: &[u32]) -> u32 {
    v.iter().copied().max().unwrap_or(0)
}

/// `ipma` lists item ids in increasing order, so renamed entries have to be sorted again.
fn rename_iprp(raw: &[u8], map: &BTreeMap<u32, u32>) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    for b in boxes(tail(raw, 8)?)? {
        if &b.kind != b"ipma" {
            out.extend(b.whole);
            continue;
        }
        let v = u8_at(b.body, 0)?;
        let wide = u8_at(b.body, 3)? & 1 == 1;
        let w = if v == 0 { 2 } else { 4 };
        let mut r = Rd::new(b.body, 4);
        let n = r.u32()?;
        let mut list = Vec::new();
        for _ in 0..n {
            let id = r.uint(w)? as u32;
            let c = r.take(1)?;
            let k = usize::from(u8_at(c, 0)?) * if wide { 2 } else { 1 };
            let rest = [c, r.take(k)?].concat();
            list.push((map.get(&id).copied().unwrap_or(id), rest));
        }
        if !list.iter().any(|(id, _)| map.values().any(|x| x == id)) {
            out.extend(b.whole);
            continue;
        }
        list.sort_by_key(|x| x.0);
        let mut d = bytes(b.body, 0, 8)?.to_vec();
        for (id, rest) in list {
            if v == 0 {
                d.extend(short_id(id)?);
            } else {
                d.extend(id.to_be_bytes());
            }
            d.extend(rest);
        }
        out.extend(make(b"ipma", &[&d])?);
    }
    make(b"iprp", &[&out])
}

fn rename_grpl(raw: &mut [u8], map: &BTreeMap<u32, u32>) -> Result<()> {
    let mut edits = Vec::new();
    for b in boxes(tail(raw, 8)?)? {
        let head = b.whole.len() - b.body.len();
        let n = u32_at(b.body, 8)? as usize;
        for i in 0..n {
            let at = 12 + 4 * i;
            if let Some(new) = map.get(&u32_at(b.body, at)?) {
                edits.push((8 + b.start + head + at, *new));
            }
        }
    }
    for (at, id) in edits {
        put(raw, at, &id.to_be_bytes())?;
    }
    Ok(())
}

/// A HEIC file with its parts located.
pub(crate) struct Heic<'a> {
    pub file: View<'a>,
    pub top: Vec<BoxAt>,
    pub meta: Meta,
}

impl<'a> Heic<'a> {
    pub fn parse(file: View<'a>, top: Vec<BoxAt>) -> Result<Self> {
        let mut metas = top.iter().filter(|b| &b.kind == b"meta");
        let meta_at = *metas
            .next()
            .ok_or(Error::Damaged("no meta box in a HEIC file"))?;
        if metas.next().is_some() {
            return Err(Error::Unsupported("more than one meta box"));
        }
        let meta = Meta::parse(file, meta_at)?;
        Ok(Self { file, top, meta })
    }

    /// Write the file again with a changed `meta`, `added` in a new `mdat` at the end, and `blank` ranges zeroed.
    pub fn rewrite(
        &self,
        meta: &Meta,
        added: Vec<u8>,
        mut blank: Vec<(u64, u64)>,
        drop: &dyn Fn(&BoxAt) -> bool,
    ) -> Result<Output<'a>> {
        // an image sequence has a second index with absolute offsets, which nothing here corrects
        if self
            .top
            .iter()
            .any(|b| matches!(&b.kind, b"moov" | b"moof" | b"mfra" | b"sidx"))
        {
            return Err(Error::Unsupported("image sequence"));
        }
        blank.sort_unstable();
        let wide = self.file.len() + added.len() as u64 + (1 << 24) > u64::from(u32::MAX);
        let meta_len = meta.build(wide, &|_, _| Ok(0))?.len() as u64;
        let mut lay = Layout::default();
        for b in &self.top {
            if &b.kind == b"meta" {
                lay.reserve(meta_len);
            } else if !drop(b) {
                lay.keep(*b);
            }
        }
        let added_at = lay.reserve(8 + added.len() as u64) + 8;
        let at = |p: Pos, len: u64| match p {
            Pos::New(o) => Ok(added_at + o),
            Pos::Inner(o) => Ok(o),
            Pos::File(_) if len == 0 => Ok(0),
            Pos::File(o) => lay
                .map(o, len)
                .ok_or(Error::Unsupported("item data in an unexpected place")),
        };
        let mut out = Output::default();
        for b in &self.top {
            if &b.kind == b"meta" {
                out.data(meta.build(wide, &at)?);
            } else if !drop(b) {
                copy_box(&mut out, self.file, *b, &blank)?;
            }
        }
        if !added.is_empty() {
            out.data(head(b"mdat", added.len() as u64)?);
            out.data(added);
        }
        Ok(out)
    }

    /// Compare with a converted file, looking only at the two files: every picture item must have the same
    /// bytes, properties and references, and every description except the main picture's must still exist.
    pub fn same_picture(&self, new: &Heic<'_>) -> Result<()> {
        const BAD: Error = Error::SelfCheck("picture data differs");
        let (a, b) = (&self.meta, &new.meta);
        let text = |i: &Item| matches!(&i.kind, b"mime" | b"Exif");
        let list = |m: &Meta| -> Vec<(u32, Kind)> {
            m.items
                .iter()
                .filter(|i| !text(i))
                .map(|i| (i.id, i.kind))
                .collect()
        };
        if a.primary != b.primary || list(a) != list(b) {
            return Err(BAD);
        }
        let (pa, pb) = (a.properties()?, b.properties()?);
        if pa.0 != pb.0 {
            return Err(Error::SelfCheck("picture properties differ"));
        }
        let pictures: HashSet<u32> = list(a).into_iter().map(|i| i.0).collect();
        for id in &pictures {
            if pa.1.get(id) != pb.1.get(id) {
                return Err(Error::SelfCheck("picture properties differ"));
            }
            match (a.locs.get(id), b.locs.get(id)) {
                (None, None) => {}
                (Some(x), Some(y)) if self.same_data(x, new, y)? => {}
                _ => return Err(BAD),
            }
        }
        let refs = |m: &Meta| -> Vec<(Kind, u32, Vec<u32>)> {
            m.refs
                .iter()
                .filter(|r| pictures.contains(&r.from))
                .map(|r| (r.kind, r.from, r.to.clone()))
                .collect()
        };
        // descriptions may have new numbers: compare what they say and which picture they describe
        let mut left = Vec::new();
        let mut renamed: HashMap<u32, u32> = HashMap::new();
        let main = (a.main_exif(), a.main_xmp(), b.main_exif(), b.main_xmp());
        let told = |m: &Meta| -> HashMap<u32, Vec<(Kind, Vec<u32>)>> {
            let mut h: HashMap<u32, Vec<_>> = HashMap::new();
            for r in &m.refs {
                h.entry(r.from).or_default().push((r.kind, r.to.clone()));
            }
            h
        };
        let (ta, tb) = (told(a), told(b));
        for i in b.items.iter().filter(|i| text(i)) {
            if Some(i.id) != main.2 && Some(i.id) != main.3 {
                left.push((i, tb.get(&i.id), new.meta.read_item(new.file, i.id)?));
            }
        }
        for i in a.items.iter().filter(|i| text(i)) {
            if Some(i.id) == main.0 || Some(i.id) == main.1 {
                continue;
            }
            let mut data = self.meta.read_item(self.file, i.id)?;
            if i.is_xmp() {
                if let Ok(Some(clean)) = crate::xmp::strip(&data) {
                    data = clean;
                }
            }
            let at = left.iter().position(|(n, refs, d)| {
                n.kind == i.kind
                    && n.content_type == i.content_type
                    && *refs == ta.get(&i.id)
                    && *d == data
            });
            let (n, ..) = left.swap_remove(at.ok_or(Error::SelfCheck("a description is missing"))?);
            renamed.insert(i.id, n.id);
        }
        if !left.is_empty() {
            return Err(Error::SelfCheck("unexpected description"));
        }
        for (x, y) in [(main.0, main.2), (main.1, main.3)] {
            match (x, y) {
                (Some(x), Some(y)) => renamed.insert(x, y),
                (Some(_), None) => return Err(Error::SelfCheck("a description is missing")),
                (None, _) => None,
            };
        }
        let new_id = |id: &u32| renamed.get(id).copied().unwrap_or(*id);
        // everything that mentions a description must follow its new number
        for (x, y) in &renamed {
            if pa.1.get(x) != pb.1.get(y) {
                return Err(Error::SelfCheck("description properties differ"));
            }
        }
        let expected: Vec<_> = refs(a)
            .into_iter()
            .map(|(k, from, to)| (k, from, to.iter().map(new_id).collect()))
            .collect();
        if expected != refs(b) {
            return Err(Error::SelfCheck("picture references differ"));
        }
        let mut groups = a.groups()?;
        for g in &mut groups {
            g.1.iter_mut().for_each(|id| *id = new_id(id));
        }
        if groups != b.groups()? {
            return Err(Error::SelfCheck("picture groups differ"));
        }
        Ok(())
    }

    fn same_data(&self, x: &Loc, new: &Heic<'_>, y: &Loc) -> Result<bool> {
        if x.method != y.method || x.extents.len() != y.extents.len() {
            return Ok(false);
        }
        for (p, q) in x.extents.iter().zip(&y.extents) {
            let same = p.len == q.len
                && match (p.pos, q.pos) {
                    (Pos::File(i), Pos::File(j)) => self.file.same(i, &new.file, j, p.len)?,
                    (Pos::Inner(i), Pos::Inner(j)) if x.method == 1 => {
                        let r = |o: u64| o as usize..(o + p.len) as usize;
                        self.meta.idat.get(r(i)) == new.meta.idat.get(r(j))
                    }
                    (Pos::Inner(i), Pos::Inner(j)) => i == j,
                    _ => false,
                };
            if !same {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

type Properties = (Vec<Vec<u8>>, HashMap<u32, Vec<Vec<u8>>>);

/// Type, members, and the rest of a group box.
type Group = (Kind, Vec<u32>, Vec<u8>);

impl Meta {
    fn groups(&self) -> Result<Vec<Group>> {
        let mut out = Vec::new();
        for c in &self.order {
            let Child::Raw(kind, raw) = c else { continue };
            if kind != b"grpl" {
                continue;
            }
            for b in boxes(tail(raw, 8)?)? {
                let mut r = Rd::new(b.body, 8);
                let ids = (0..r.u32()?).map(|_| r.u32()).collect::<Result<_>>()?;
                let rest = [bytes(b.body, 0, 8)?, tail(b.body, r.at)?].concat();
                out.push((b.kind, ids, rest));
            }
        }
        Ok(out)
    }

    /// Property boxes, and for each item the raw list of properties it uses.
    fn properties(&self) -> Result<Properties> {
        let mut out: Properties = Default::default();
        for c in &self.order {
            let Child::Raw(kind, raw) = c else { continue };
            if kind != b"iprp" {
                continue;
            }
            for b in boxes(tail(raw, 8)?)? {
                if &b.kind != b"ipma" {
                    out.0.push([&b.kind[..], b.body].concat());
                    continue;
                }
                let (w, wide) = (u8_at(b.body, 0)?, u8_at(b.body, 3)? & 1);
                let mut r = Rd::new(b.body, 4);
                for _ in 0..r.u32()? {
                    let id = r.uint(if w == 0 { 2 } else { 4 })? as u32;
                    let n = r.uint(1)? as usize * (1 + usize::from(wide));
                    let list = [&[wide], r.take(n)?].concat();
                    out.1.entry(id).or_default().push(list);
                }
            }
        }
        Ok(out)
    }
}
