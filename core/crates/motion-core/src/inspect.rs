//! What kind of photo is this, and where is its clip?
use crate::bmff::{BoxAt, SHORT, tail, u32_at, walk};
use crate::error::{Error, Result};
use crate::heif::Heic;
use crate::jpeg::Jpeg;
use crate::mp4::Movie;
use crate::source::{Source, View};
use crate::{sef, tiff, xmp};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    SamsungHeic,
    SamsungJpeg,
    /// A motion photo that follows Google's format without Samsung's trailer.
    AndroidHeic,
    AndroidJpeg,
    /// Taken by, or already prepared for, an iPhone. A Live Photo has [`Info::content_id`].
    IphoneStill,
    /// No clip, or not a photo at all.
    Ordinary,
    /// See [`Info::issue`]. An issue of [`Error::Unsupported`] does not make a file damaged.
    Damaged,
}

impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Kind::SamsungHeic => "samsung_heic",
            Kind::SamsungJpeg => "samsung_jpeg",
            Kind::AndroidHeic => "android_heic",
            Kind::AndroidJpeg => "android_jpeg",
            Kind::IphoneStill => "iphone_still",
            Kind::Ordinary => "ordinary",
            Kind::Damaged => "damaged",
        }
    }
    /// Can [`crate::to_iphone`] convert it?
    pub fn has_clip(self) -> bool {
        matches!(
            self,
            Kind::SamsungHeic | Kind::SamsungJpeg | Kind::AndroidHeic | Kind::AndroidJpeg
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum Container {
    Heic,
    Jpeg,
    Movie,
    Other,
}

impl Container {
    pub fn name(self) -> &'static str {
        match self {
            Container::Heic => "heic",
            Container::Jpeg => "jpeg",
            Container::Movie => "movie",
            Container::Other => "other",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub offset: u64,
    pub length: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Info {
    pub kind: Kind,
    pub container: Container,
    pub make: Option<String>,
    pub model: Option<String>,
    /// The clip as a playable MP4, inside the photo file.
    pub video: Option<Span>,
    /// Moment of the still picture, counted from the start of the clip.
    pub still_time_us: Option<u64>,
    /// Pairs an iPhone photo with its movie.
    pub content_id: Option<String>,
    /// Why the file is damaged, or [`Error::VideoMissing`] for a photo that lost its clip.
    pub issue: Option<Error>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoInfo {
    pub duration_us: u64,
    pub still_time_us: Option<u64>,
    pub content_id: Option<String>,
}

/// First guess from both ends of a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Quick {
    /// `None`: cannot tell from these bytes, use [`inspect`].
    pub kind: Option<Kind>,
    pub video: Option<Span>,
}

/// How much of the start and the end [`inspect_quick`] wants. Shorter input only makes `None` more likely.
pub const QUICK_HEAD: usize = 128 << 10;
pub const QUICK_TAIL: usize = 64 << 10;

/// The same words before and during a conversion.
pub(crate) const BAD_EXIF: Error =
    Error::Unsupported("the photo's EXIF data is broken; the pairing identifier has no place");

pub(crate) enum Image<'a> {
    Heic(Box<Heic<'a>>),
    Jpeg(Jpeg<'a>),
}

/// A photo taken apart.
pub(crate) struct Photo<'a> {
    pub file: View<'a>,
    pub image: Image<'a>,
    /// TIFF data of the main picture.
    pub exif: Option<Vec<u8>>,
    pub facts: tiff::Exif,
    pub motion: xmp::Motion,
    pub clip: Option<Span>,
    samsung: bool,
    /// The main picture's XMP.
    pub xmp: Option<Vec<u8>>,
    /// Where Samsung's trailer says the clip is.
    pub pointer: Option<Span>,
    /// There is EXIF data, but it cannot be read.
    pub bad_exif: bool,
    /// Samsung's trailer blocks other than the clip, and bytes in the trailer nobody lists.
    pub extras: Vec<sef::Block>,
    pub unlisted: u64,
    /// Where the picture data ends and Samsung's trailer or the clip begins.
    pub until: u64,
}

fn heic_brand(b: &[u8]) -> bool {
    matches!(
        b,
        b"heic" | b"heix" | b"heim" | b"heis" | b"hevc" | b"hevx" | b"mif1" | b"mif2" | b"msf1"
    )
}

pub(crate) fn container(file: View<'_>) -> Result<Container> {
    let n = file.len().min(64);
    let h = file.read(0, n)?;
    if h.starts_with(&[0xff, 0xd8, 0xff]) {
        return Ok(Container::Jpeg);
    }
    if h.get(4..8) != Some(b"ftyp") {
        return Ok(Container::Other);
    }
    let size = (u32_at(&h, 0)? as usize).clamp(8, h.len());
    let brands = h.get(8..size).unwrap_or(&[]);
    let photo = brands
        .chunks_exact(4)
        .enumerate()
        .any(|(i, b)| i != 1 && heic_brand(b));
    Ok(if photo {
        Container::Heic
    } else if brands.starts_with(b"avif") {
        Container::Other
    } else {
        Container::Movie
    })
}

/// EXIF in HEIC starts with the distance to the TIFF header.
pub(crate) fn tiff_start(item: &[u8]) -> Result<usize> {
    const BAD: Error = Error::Damaged("EXIF");
    let n = u32_at(item, 0).map_err(|_| BAD)? as usize;
    n.checked_add(4).filter(|n| *n <= item.len()).ok_or(BAD)
}

fn heic_parts(file: View<'_>) -> Result<(Vec<BoxAt>, Option<sef::Sef>, u64)> {
    let (top, err) = walk(file);
    let Some(err) = err else {
        return Ok((top, None, file.len()));
    };
    // older Samsung files put the trailer directly after the last box
    if let Ok(Some(s)) = sef::find(file) {
        if let (top, None) = walk(file.sub(0, s.start)?) {
            let until = s.start;
            return Ok((top, Some(s), until));
        }
    }
    Err(err)
}

fn holds(file: View<'_>, from: u64, what: &[u8]) -> Result<bool> {
    let (mut p, step) = (from, 1u64 << 20);
    while p < file.len() {
        let n = (file.len() - p).min(step + what.len() as u64);
        let d = file.read(p, n)?;
        let mut at = 0;
        // look for the first byte, then compare; much faster than comparing every window
        while let Some(i) = tail(&d, at)?.iter().position(|b| Some(b) == what.first()) {
            at += i;
            if tail(&d, at)?.starts_with(what) {
                return Ok(true);
            }
            at += 1;
        }
        p += step;
    }
    Ok(false)
}

/// Take a photo apart. `Ok(None)` if it is not a photo.
pub(crate) fn open(file: View<'_>) -> Result<Option<Photo<'_>>> {
    let (image, trailer, mut until) = match container(file)? {
        Container::Heic => {
            let (top, s, until) = heic_parts(file)?;
            (Image::Heic(Box::new(Heic::parse(file, top)?)), s, until)
        }
        Container::Jpeg => {
            let j = Jpeg::parse(file)?;
            let s = sef::find(file)?.filter(|s| s.start >= j.end);
            let until = s.as_ref().map_or(file.len(), |s| s.start);
            (Image::Jpeg(j), s, until)
        }
        _ => return Ok(None),
    };
    let (exif, xmp) = match &image {
        Image::Heic(h) => {
            let get = |id: Option<u32>| id.map(|i| h.meta.read_item(file, i)).transpose();
            let exif = get(h.meta.main_exif())?
                .and_then(|d| Some(tail(&d, tiff_start(&d).ok()?).ok()?.to_vec()));
            (exif, get(h.meta.main_xmp())?)
        }
        Image::Jpeg(j) => (j.exif()?, j.xmp()?),
    };
    let motion = xmp
        .as_deref()
        .and_then(|x| xmp::read(x).ok())
        .unwrap_or_default();
    let mut samsung = false;
    let mut clip = None;
    let mut pointer = None;
    let (mut extras, mut unlisted) = (Vec::new(), 0);
    let mut found = None;
    let has_trailer = trailer.is_some();
    if let Some(s) = trailer {
        (extras, unlisted, found) = (s.others, s.unlisted, s.clip);
    }
    if let Some(sef::Clip::Inline(o, n) | sef::Clip::Pointer(o, n)) = found {
        samsung = true;
        clip = Some(Span {
            offset: o,
            length: n,
        });
    }
    match &image {
        Image::Heic(h) => {
            let mut list = h.top.iter().filter(|b| &b.kind == b"mpvd");
            if let Some(b) = list.next() {
                if list.next().is_some() || clip.is_some() {
                    return Err(sef::TWO_CLIPS);
                }
                let (inner, err) = walk(file.sub(b.body, b.end)?);
                let end = inner.iter().find(|x| &x.kind == b"sefd");
                if let (Some(e), None) = (err, end) {
                    return Err(match e {
                        Error::Truncated => Error::Damaged("the clip does not fit its box"),
                        e => e,
                    });
                }
                samsung = end.is_some();
                if let Some(e) = end {
                    // whatever else is in there is lost with the box
                    let after = b.end - b.body - e.end;
                    match sef::find(file.sub(0, b.body + e.end)?) {
                        Ok(Some(s)) => {
                            let gap = s.start.saturating_sub(b.body + e.body);
                            extras.extend(s.others);
                            unlisted += s.unlisted + gap + after;
                            if let Some(sef::Clip::Pointer(offset, length)) = s.clip {
                                pointer = Some(Span { offset, length });
                            }
                        }
                        Err(e @ Error::Unsupported(_)) => return Err(e),
                        _ => unlisted += b.end - b.body - e.start,
                    }
                }
                let length = end.map_or(b.end - b.body, |x| x.start);
                clip = (length > 0).then_some(Span {
                    offset: b.body,
                    length,
                });
            }
        }
        // an HDR photo cut inside its second picture still shows a perfect first one
        // (With a trailer at its end the file is complete, whatever the index says.)
        Image::Jpeg(j) if !has_trailer && j.pictures_end() > file.len() => {
            return Err(Error::Truncated);
        }
        Image::Jpeg(j) if clip.is_none() && until == file.len() && until > j.end => {
            let at = motion
                .length
                .and_then(|n| file.len().checked_sub(n))
                .filter(|at| motion.marked && *at >= j.end);
            if let Some(at) = at {
                let mut h = [0; 8];
                if file.fill(at, &mut h).is_ok() && h.ends_with(b"ftyp") {
                    until = at;
                    clip = Some(Span {
                        offset: at,
                        length: file.len() - at,
                    });
                }
            }
            // a clip that does not reach as far as announced
            let mut h = [0; 8];
            let cut = clip.is_none()
                && motion.marked
                && file.fill(j.pictures_end(), &mut h).is_ok()
                && h.ends_with(b"ftyp");
            if cut || clip.is_none() && holds(file, j.end, sef::MOTION_NAME)? {
                return Err(Error::Truncated);
            }
        }
        Image::Jpeg(_) => {}
    }
    if let Some(c) = clip {
        let fits = c
            .offset
            .checked_add(c.length)
            .is_some_and(|e| e <= file.len());
        if !fits {
            return Err(Error::Damaged("the clip lies outside the file"));
        }
    }
    let facts = exif.as_deref().map(tiff::read);
    let bad_exif = match (&facts, &image) {
        (Some(f), _) => f.as_ref().map_or(true, |f| f.unreadable),
        (None, Image::Heic(h)) => h.meta.main_exif().is_some(),
        _ => false,
    };
    let facts = facts.and_then(|f| f.ok()).unwrap_or_default();
    Ok(Some(Photo {
        file,
        image,
        exif,
        facts,
        xmp,
        pointer,
        bad_exif,
        motion,
        clip,
        samsung,
        extras,
        unlisted,
        until,
    }))
}

impl<'a> Photo<'a> {
    pub fn movie(&self) -> Result<Option<Movie<'a>>> {
        let Some(c) = self.clip else { return Ok(None) };
        let v = self.file.sub(c.offset, c.offset + c.length)?;
        Movie::parse(v).map(Some).map_err(|e| match e {
            Error::Truncated => Error::Damaged("the clip is incomplete"),
            SHORT => Error::Damaged("the clip's index"),
            e => e,
        })
    }
}

pub fn inspect(photo: &[u8]) -> Info {
    inspect_source(&photo)
}

/// Never fails: problems are described in [`Info::issue`].
pub fn inspect_source(src: &dyn Source) -> Info {
    let file = View::new(src);
    let mut i = Info {
        kind: Kind::Ordinary,
        container: container(file).unwrap_or(Container::Other),
        make: None,
        model: None,
        video: None,
        still_time_us: None,
        content_id: None,
        issue: None,
    };
    let fail = |mut i: Info, e: Error| {
        // a healthy file this library cannot handle is not damaged
        if !matches!(e, Error::Unsupported(_)) {
            i.kind = Kind::Damaged;
        }
        i.issue = Some(e);
        i
    };
    let p = match open(file) {
        Ok(Some(p)) => p,
        Ok(None) => return i,
        Err(e) => return fail(i, e),
    };
    i.make = p.facts.make.clone();
    i.model = p.facts.model.clone();
    i.content_id = p.facts.content_id.clone();
    i.video = p.clip;
    let movie = match p.movie().and_then(|m| m.map(|m| m.facts()).transpose()) {
        Ok(m) => m,
        // the clip may still be fine for others, it just cannot be converted
        Err(e @ Error::Unsupported(_)) => {
            i.issue = Some(e);
            None
        }
        Err(e) => return fail(i, e),
    };
    i.kind = match (&p.image, p.clip.is_some(), p.samsung) {
        (Image::Heic(_), true, true) => Kind::SamsungHeic,
        (Image::Heic(_), true, false) => Kind::AndroidHeic,
        (Image::Jpeg(_), true, true) => Kind::SamsungJpeg,
        (Image::Jpeg(_), true, false) => Kind::AndroidJpeg,
        _ if i.content_id.is_some() || i.make.as_deref() == Some("Apple") => Kind::IphoneStill,
        _ => Kind::Ordinary,
    };
    if p.clip.is_some() {
        i.still_time_us = p.motion.still_us.or(movie.and_then(|m| m.still_us));
        if p.bad_exif && i.issue.is_none() {
            i.issue = Some(BAD_EXIF);
        }
    } else if p.motion.marked {
        i.issue = Some(Error::VideoMissing);
    }
    i
}

pub fn inspect_video(movie: &[u8]) -> Result<VideoInfo> {
    inspect_video_source(&movie)
}

/// Identifier and timing of a movie file, to find the partner of a Live Photo.
pub fn inspect_video_source(src: &dyn Source) -> Result<VideoInfo> {
    let file = View::new(src);
    if container(file)? != Container::Movie {
        return Err(Error::UnknownFormat);
    }
    let f = Movie::parse(file)?.facts()?;
    Ok(VideoInfo {
        duration_us: f.duration_us,
        still_time_us: f.still_us,
        content_id: f.content_id,
    })
}

/// Only the two ends of a file; anything between them reads as an error.
struct Ends<'a> {
    head: &'a [u8],
    tail: &'a [u8],
    total: u64,
}
impl Source for Ends<'_> {
    fn size(&self) -> u64 {
        self.total
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<()> {
        if self.head.read_at(offset, buf).is_ok() {
            return Ok(());
        }
        let from = self.total.saturating_sub(self.tail.len() as u64);
        self.tail
            .read_at(offset.checked_sub(from).ok_or(Error::Truncated)?, buf)
    }
}

/// Sort a photo library quickly: `head` and `tail` are the first and last bytes of a file of `total` bytes.
pub fn inspect_quick(head: &[u8], tail: &[u8], total: u64) -> Quick {
    let ends = Ends { head, tail, total };
    let file = View::new(&ends);
    let is = |kind, video| Quick { kind, video };
    let c = match container(file) {
        Ok(c) => c,
        Err(_) => return is(None, None),
    };
    if !matches!(c, Container::Heic | Container::Jpeg) {
        return is(Some(Kind::Ordinary), None);
    }
    match sef::find(file) {
        Ok(Some(s)) => {
            if let Some(sef::Clip::Inline(offset, length) | sef::Clip::Pointer(offset, length)) =
                s.clip
            {
                if offset.checked_add(length).is_none_or(|e| e > total) {
                    return is(None, None);
                }
                let kind = if c == Container::Heic {
                    Kind::SamsungHeic
                } else {
                    Kind::SamsungJpeg
                };
                return is(Some(kind), Some(Span { offset, length }));
            }
        }
        Ok(None) => {}
        Err(_) => return is(None, None),
    }
    let head = View::new(&ends.head);
    let has = |what: &[u8]| holds(head, 0, what).unwrap_or(false);
    if has(b"MotionPhoto") || has(b"MicroVideo") {
        return is(None, None);
    }
    if has(b"Apple iOS\0\0\x01MM") {
        return is(Some(Kind::IphoneStill), None);
    }
    if c == Container::Jpeg && ends.tail.ends_with(&[0xff, 0xd9]) {
        return is(Some(Kind::Ordinary), None);
    }
    is(None, None)
}
