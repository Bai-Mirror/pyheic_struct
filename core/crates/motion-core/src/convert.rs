//! The two conversions.
use crate::bmff::{head, tail};
use crate::error::{Error, Result};
use crate::heif::{Item, Meta};
use crate::inspect::{
    BAD_EXIF, Container, Image, Kind, Photo, container, inspect_source, open, tiff_start,
};
use crate::mp4::Movie;
use crate::notice::Report;
use crate::source::{Output, Source, View};
use crate::{ident, jpeg, sef, tiff, xmp};
use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Default)]
pub struct ToIphone {
    /// A UUID. Default: derived from the photo's content.
    pub content_id: Option<String>,
    /// Moment of the still picture in the clip. Default: as recorded in the photo; if nothing is
    /// recorded, the movie gets no still-image-time track.
    pub still_time_us: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct ToSamsung {
    /// Combine photo and movie even if their identifiers differ or are missing.
    pub allow_mismatch: bool,
    /// Moment of the still picture in the clip. Default: as recorded in the movie.
    pub still_time_us: Option<u64>,
}

/// Both halves of a Live Photo, ready to be written.
pub struct IphonePlan<'a> {
    pub still: Output<'a>,
    pub video: Output<'a>,
    pub content_id: String,
    pub still_time_us: Option<u64>,
    pub container: Container,
    pub report: Report,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IphonePair {
    pub still: Vec<u8>,
    pub video: Vec<u8>,
    pub content_id: String,
    pub still_time_us: Option<u64>,
    /// Tells whether `still` is a HEIC or a JPEG file.
    pub container: Container,
    pub report: Report,
}

pub struct SamsungPlan<'a> {
    pub photo: Output<'a>,
    pub still_time_us: Option<u64>,
    pub container: Container,
    pub report: Report,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SamsungPhoto {
    pub photo: Vec<u8>,
    pub still_time_us: Option<u64>,
    pub container: Container,
    pub report: Report,
}

pub fn to_iphone(photo: &[u8], options: &ToIphone) -> Result<IphonePair> {
    let p = draft_iphone(&photo, options)?;
    let (still, video) = (p.still.to_vec()?, p.video.to_vec()?);
    check_iphone(
        &photo,
        &still.as_slice(),
        &video.as_slice(),
        &p.content_id,
        p.still_time_us,
    )?;
    Ok(IphonePair {
        still,
        video,
        content_id: p.content_id,
        still_time_us: p.still_time_us,
        container: p.container,
        report: p.report,
    })
}

pub fn to_samsung(still: &[u8], video: &[u8], options: &ToSamsung) -> Result<SamsungPhoto> {
    let p = draft_samsung(&still, &video, options)?;
    let photo = p.photo.to_vec()?;
    check_samsung(&still, &video, &photo.as_slice(), p.still_time_us)?;
    Ok(SamsungPhoto {
        photo,
        still_time_us: p.still_time_us,
        container: p.container,
        report: p.report,
    })
}

pub fn plan_iphone<'a>(photo: &'a dyn Source, options: &ToIphone) -> Result<IphonePlan<'a>> {
    let p = draft_iphone(photo, options)?;
    check_iphone(photo, &p.still, &p.video, &p.content_id, p.still_time_us)?;
    Ok(p)
}

pub fn plan_samsung<'a>(
    still: &'a dyn Source,
    video: &'a dyn Source,
    options: &ToSamsung,
) -> Result<SamsungPlan<'a>> {
    let p = draft_samsung(still, video, options)?;
    check_samsung(still, video, &p.photo, p.still_time_us)?;
    Ok(p)
}

/// What a conversion would leave out, without making anything: the same report as [`plan_iphone`] or, with the
/// movie of a Live Photo, [`plan_samsung`]. The results are not checked, and clips are not read beyond their
/// index, so it is quick enough for a whole folder. Fails where the conversion would fail before writing.
pub fn forecast(photo: &dyn Source, movie: Option<&dyn Source>) -> Result<Report> {
    match movie {
        // with an identifier given, the photo's content does not have to be read for one
        None => {
            let any = ToIphone {
                content_id: Some("00000000-0000-8000-8000-000000000000".into()),
                ..ToIphone::default()
            };
            draft_iphone(photo, &any).map(|p| p.report)
        }
        Some(movie) => draft_samsung(photo, movie, &ToSamsung::default()).map(|p| p.report),
    }
}

const REREAD: Error = Error::SelfCheck("the result cannot be read back");

/// Read a finished pair back and compare it with the original. Knows nothing about how it was made.
pub(crate) fn check_iphone(
    photo: &dyn Source,
    still: &dyn Source,
    video: &dyn Source,
    id: &str,
    still_us: Option<u64>,
) -> Result<()> {
    let old = open(View::new(photo))?.ok_or(REREAD)?;
    let new = open(View::new(still)).ok().flatten().ok_or(REREAD)?;
    let time = borrowed_time(&old)?;
    same_still(&old, &new, time.is_some())?;
    if time.is_some() && new.facts.taken_ms != time {
        return Err(Error::SelfCheck("capture time"));
    }
    if new.clip.is_some() || new.motion.marked || new.facts.content_id.as_deref() != Some(id) {
        return Err(Error::SelfCheck("photo identifier"));
    }
    let movie = Movie::parse(View::new(video)).map_err(|_| REREAD)?;
    old.movie()?.ok_or(REREAD)?.same_media(&movie)?;
    let f = movie.facts()?;
    let near = match (f.still_us, still_us) {
        // stored in units of the clip's time scale; a moment after the end is moved to the end
        (Some(a), Some(b)) => a.abs_diff(b) <= 2_000 || a.abs_diff(f.duration_us) <= 2_000,
        (a, b) => a == b,
    };
    if f.content_id.as_deref() != Some(id) || !near {
        return Err(Error::SelfCheck("movie identifier"));
    }
    Ok(())
}

/// Read a finished motion photo back and compare it with the originals.
pub(crate) fn check_samsung(
    still: &dyn Source,
    video: &dyn Source,
    photo: &dyn Source,
    still_us: Option<u64>,
) -> Result<()> {
    let old = open(View::new(still))?.ok_or(REREAD)?;
    let new = open(View::new(photo)).ok().flatten().ok_or(REREAD)?;
    same_still(&old, &new, false)?;
    // HEIC: the trailer only points at the clip
    if matches!(new.image, Image::Heic(_)) && new.pointer != new.clip {
        return Err(Error::SelfCheck("Samsung's pointer to the clip"));
    }
    if !new.motion.marked || new.motion.still_us != still_us {
        return Err(Error::SelfCheck("motion photo marking"));
    }
    // the length in the XMP runs from the start of the clip to the end of the file
    let real = new.clip.and_then(|c| new.file.len().checked_sub(c.offset));
    if new.motion.length.is_none() || new.motion.length != real {
        return Err(Error::SelfCheck("clip length in the photo's description"));
    }
    if !sef::same_blocks(old.file, &old.extras, new.file, &new.extras)? {
        return Err(Error::SelfCheck("Samsung data is missing"));
    }
    let clip = new.movie().ok().flatten().ok_or(REREAD)?;
    Movie::parse(View::new(video))?.same_media(&clip)?;
    let info = inspect_source(photo);
    // broken EXIF was there before, and only matters on the way to an iPhone
    let fine = info.issue.is_none() || old.bad_exif && info.issue == Some(BAD_EXIF);
    if !matches!(info.kind, Kind::SamsungHeic | Kind::SamsungJpeg) || !fine {
        return Err(Error::SelfCheck("motion photo marking"));
    }
    Ok(())
}

fn same_still(old: &Photo<'_>, new: &Photo<'_>, time_added: bool) -> Result<()> {
    match (&old.image, &new.image) {
        (Image::Heic(a), Image::Heic(b)) => a.same_picture(b)?,
        (Image::Jpeg(a), Image::Jpeg(b)) => a.same_picture(old.until, b, new.until)?,
        _ => return Err(REREAD),
    }
    if let Some(a) = &old.exif {
        let b = new.exif.as_deref().ok_or(REREAD)?;
        if !tiff::same_values(a, b, time_added)? {
            return Err(Error::SelfCheck("photo details differ"));
        }
    }
    if !xmp::same_content(old.xmp.as_deref(), new.xmp.as_deref())? {
        return Err(Error::SelfCheck("photo description (XMP) differs"));
    }
    Ok(())
}

/// Remove motion photo markers. Unreadable XMP only matters if it could contain such markers.
fn clean(x: &[u8]) -> Result<Option<Vec<u8>>> {
    xmp::strip(x).or_else(|e| {
        let marked = [&b"MotionPhoto"[..], b"MicroVideo"]
            .iter()
            .any(|w| x.windows(w.len()).any(|y| y == *w));
        if marked { Err(e) } else { Ok(None) }
    })
}

/// Changes to a HEIC index together with the data they need.
struct Edit {
    meta: Meta,
    added: Vec<u8>,
    blank: Vec<(u64, u64)>,
}

impl Edit {
    fn new(meta: &Meta) -> Self {
        Self {
            meta: meta.clone(),
            added: Vec::new(),
            blank: Vec::new(),
        }
    }
    fn set(&mut self, id: u32, data: Vec<u8>) {
        let at = self.added.len() as u64;
        self.blank
            .extend(self.meta.move_item(id, at, data.len() as u64));
        self.added.extend(data);
    }
}

pub(crate) fn draft_iphone<'a>(src: &'a dyn Source, options: &ToIphone) -> Result<IphonePlan<'a>> {
    let file = View::new(src);
    let p = open(file)?.ok_or(Error::UnknownFormat)?;
    let movie = p.movie()?.ok_or(if p.motion.marked {
        Error::VideoMissing
    } else {
        Error::NotMotionPhoto
    })?;
    let id = match &options.content_id {
        Some(id) => ident::check(id)?,
        None => ident::from_content(file)?,
    };
    let facts = movie.facts()?;
    let still_us = options
        .still_time_us
        .or(p.motion.still_us)
        .or(facts.still_us)
        .map(|t| t.min(facts.duration_us));
    movie.check_formats(true)?;
    let mut report = Report::default();
    if p.bad_exif {
        return Err(BAD_EXIF);
    }
    let time = borrowed_time(&p)?;
    let mut list = Vec::new();
    for x in &p.extras {
        list.push((x.name.clone(), x.size(), x.value(file)?));
    }
    report.samsung_entries(&list, p.facts.has_time || time.is_some());
    unlisted(&p, &mut report);
    movie.report_replaced(&mut report)?;
    if let Some(n) = p.facts.other_note {
        // Samsung's note holds camera internals; nobody else's has been looked at
        let make = p.facts.make.as_deref().unwrap_or("");
        let samsung = make.eq_ignore_ascii_case("samsung");
        report.drop(
            "maker_note",
            format!("maker note of the camera ({n} bytes)"),
            !samsung,
        );
    }
    if time.is_some() {
        report.hint(
            "time_from_samsung_data",
            "the photo had no time of its own; it got the one from Samsung's extra data, in UTC",
        );
    } else {
        time_hint(&p, &mut report);
    }
    index_hint(&p, &mut report);
    Ok(IphonePlan {
        still: still_for_iphone(&p, &id, time)?,
        video: movie.to_quicktime(&id, still_us)?,
        content_id: id,
        still_time_us: still_us,
        container: container(file)?,
        report,
    })
}

/// The time in Samsung's trailer, if the photo has none in its EXIF data.
fn borrowed_time(p: &Photo<'_>) -> Result<Option<i64>> {
    if p.facts.has_time {
        return Ok(None);
    }
    let Some(b) = p.extras.iter().find(|b| b.name == "Image_UTC_Data") else {
        return Ok(None);
    };
    let v = b.value(p.file)?;
    let ms = std::str::from_utf8(&v).ok().and_then(|t| t.parse().ok());
    Ok(ms.filter(|ms| plausible(*ms, SystemTime::now()) && tiff::can_write_time(*ms)))
}

/// Can a photo have been taken then? Milliseconds since 1970: anything before 2000 is another unit or garbage,
/// and so is the future. Two days are allowed for clocks and time zones, and a device whose own clock is far
/// behind counts as being in 2027.
fn plausible(ms: i64, now: SystemTime) -> bool {
    const FIRST: i64 = 946_684_800_000;
    const AT_LEAST: i64 = 1_798_761_600_000;
    let now = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let now = i64::try_from(now.as_millis()).unwrap_or(i64::MAX);
    (FIRST..=now.max(AT_LEAST).saturating_add(2 * 86_400_000)).contains(&ms)
}

fn time_hint(p: &Photo<'_>, report: &mut Report) {
    if !p.facts.has_time {
        report.hint(
            "no_capture_time",
            "the photo does not say when it was taken; phones will use the date of the file or import",
        );
    }
}

fn android_hint(x: &[u8], report: &mut Report) {
    if !xmp::android_accepts(x) {
        report.hint(
            "android_mark_unusual",
            "the photo's own description has an unusual form; Android's media library may list the result as an ordinary photo",
        );
    }
}

fn index_hint(p: &Photo<'_>, report: &mut Report) {
    if let Image::Jpeg(j) = &p.image {
        if j.index_too_long(p.until) {
            report.hint(
                "hdr_index_corrected",
                "the photo's index gave a wrong size for its HDR picture; the picture itself is unchanged",
            );
            // the old size may be the only trace of real damage
            report.drop(
                "hdr_index",
                "the recorded size of the HDR picture, which did not match the picture",
                true,
            );
        }
    }
}

fn unlisted(p: &Photo<'_>, report: &mut Report) {
    if p.unlisted > 0 {
        report.drop(
            "samsung_other",
            format!("data without a name ({} bytes)", p.unlisted),
            true,
        );
    }
}

fn still_for_iphone<'a>(p: &Photo<'a>, id: &str, time: Option<i64>) -> Result<Output<'a>> {
    let h = match &p.image {
        Image::Jpeg(j) => {
            let exif = tiff::set_content_id(p.exif.as_deref(), id, time)?;
            let xmp = j.xmp()?.map(|x| clean(&x)).transpose()?.flatten();
            return j.rewrite(p.until, Some(&exif), xmp.as_deref());
        }
        Image::Heic(h) => h,
    };
    let mut e = Edit::new(&h.meta);
    let renamed = e.meta.sort_mime_ids()?;
    match h.meta.main_exif() {
        Some(item) => {
            let d = h.meta.read_item(p.file, item)?;
            let at = tiff_start(&d)?;
            let new = tiff::set_content_id(Some(tail(&d, at)?), id, time)?;
            e.set(item, [d.get(..at).unwrap_or(&[]), &new].concat());
        }
        None => {
            let item = e.meta.free_id()?;
            e.meta.items.push(Item::new(item, b"Exif", "")?);
            e.meta.describe_primary(item);
            let new = tiff::set_content_id(None, id, time)?;
            e.set(item, [&6u32.to_be_bytes()[..], jpeg::EXIF, &new].concat());
        }
    }
    for item in h.meta.items.iter().filter(|i| i.is_xmp()) {
        if let Some(x) = clean(&h.meta.read_item(p.file, item.id)?)? {
            e.set(renamed.get(&item.id).copied().unwrap_or(item.id), x);
        }
    }
    h.rewrite(&e.meta, e.added, e.blank, &|b| &b.kind == b"mpvd")
}

pub(crate) fn draft_samsung<'a>(
    still: &'a dyn Source,
    video: &'a dyn Source,
    options: &ToSamsung,
) -> Result<SamsungPlan<'a>> {
    let file = View::new(still);
    let p = open(file)?.ok_or(Error::UnknownFormat)?;
    if p.clip.is_some() {
        return Err(Error::AlreadyMotionPhoto);
    }
    let video = View::new(video);
    if container(video)? != Container::Movie {
        return Err(Error::UnknownFormat);
    }
    let movie = Movie::parse(video)?;
    let facts = movie.facts()?;
    if !options.allow_mismatch {
        match (&p.facts.content_id, &facts.content_id) {
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => {}
            (Some(_), Some(_)) => return Err(Error::PairMismatch),
            _ => return Err(Error::PairIdMissing),
        }
    }
    movie.check_formats(false)?;
    let still_us = options
        .still_time_us
        .or(facts.still_us)
        .map(|t| t.min(facts.duration_us));
    let mut report = Report::default();
    movie.report_losses(&p.facts, &mut report)?;
    time_hint(&p, &mut report);
    index_hint(&p, &mut report);
    unlisted(&p, &mut report);
    let clip = movie.to_mp4()?;
    let photo = match &p.image {
        Image::Jpeg(j) => {
            let (before, after) = sef::build(file, &p.extras, p.facts.taken_ms, clip.size())?;
            let len = clip.size() + after.len() as u64;
            let x = xmp::mark(j.xmp()?.as_deref(), "image/jpeg", 0, still_us, len)?;
            android_hint(&x, &mut report);
            let mut out = j.rewrite(p.until, None, Some(&x))?;
            out.append(before);
            out.append(clip);
            out.data(after);
            out
        }
        Image::Heic(h) => {
            let (before, after) = sef::build(file, &p.extras, p.facts.taken_ms, 12)?;
            let sefd = before.size() + 12 + after.len() as u64;
            let len = clip.size() + 8 + sefd;
            let old = h
                .meta
                .main_xmp()
                .map(|i| h.meta.read_item(p.file, i))
                .transpose()?;
            let x = xmp::mark(old.as_deref(), "image/heic", 8, still_us, len)?;
            android_hint(&x, &mut report);
            let mut e = Edit::new(&h.meta);
            let item = first_metadata_item(&mut e.meta)?;
            let sorted = e.meta.sort_mime_ids()?;
            e.set(sorted.get(&item).copied().unwrap_or(item), x);
            let mut out = h.rewrite(&e.meta, e.added, e.blank, &|_| false)?;
            let small = |n: u64| u32::try_from(n).map_err(|_| Error::TooLarge);
            let at = small(out.size() + 8)?;
            let size = small(clip.size())?;
            out.data(head(b"mpvd", len)?);
            out.append(clip);
            out.data(head(b"sefd", sefd)?);
            out.append(before);
            out.data([&b"mpv2"[..], &at.to_be_bytes(), &size.to_be_bytes(), &after].concat());
            out
        }
    };
    Ok(SamsungPlan {
        photo,
        still_time_us: still_us,
        container: container(file)?,
        report,
    })
}

/// Google Photos reads only the first `mime` item of the list, whichever picture it describes, so the main
/// picture's XMP has to be that item. It also has to keep that item's number, because readers expect numbers
/// in increasing order. Returns the item to fill.
fn first_metadata_item(m: &mut Meta) -> Result<u32> {
    const XMP: &str = "application/rdf+xml";
    let mut names = BTreeMap::new();
    let main = m.main_xmp();
    let Some(at) = m.items.iter().position(|i| &i.kind == b"mime") else {
        let id = m.free_id()?;
        m.items.push(Item::new(id, b"mime", XMP)?);
        m.describe_primary(id);
        return Ok(id);
    };
    let first = m.items.get(at).map_or(0, |i| i.id);
    match main {
        Some(id) if id == first => {}
        Some(id) => {
            // trade places
            names.extend([(first, id), (id, first)]);
            m.rename(&names)?;
            if let Some(other) = m.items.iter().position(|i| i.id == first) {
                m.items.swap(at, other);
            }
        }
        None => {
            names.insert(first, m.free_id()?);
            m.rename(&names)?;
            let moved = m.items.remove(at);
            m.items.push(moved);
            m.items.insert(at, Item::new(first, b"mime", XMP)?);
            m.describe_primary(first);
        }
    }
    Ok(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_wrong_clip_length_in_the_description_is_caught() {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../examples/");
        let read = |n: &str| std::fs::read(format!("{dir}{n}")).unwrap();
        let (still, video) = (read("apple.HEIC"), read("apple.MOV"));
        let done = to_samsung(&still, &video, &ToSamsung::default()).unwrap();
        let check =
            |d: &[u8]| check_samsung(&still.as_slice(), &video.as_slice(), &d, done.still_time_us);
        assert_eq!(check(&done.photo), Ok(()));
        let key = b"Item:Semantic=\"MotionPhoto\" Item:Length=\"";
        let at = done
            .photo
            .windows(key.len())
            .rposition(|w| w == key)
            .unwrap()
            + key.len();
        for i in 0..6 {
            let mut bad = done.photo.clone();
            bad[at + i] = if bad[at + i] == b'1' { b'2' } else { b'1' };
            let e = check(&bad).unwrap_err();
            assert_eq!(
                e,
                Error::SelfCheck("clip length in the photo's description")
            );
        }
    }

    #[test]
    fn capture_times_outside_reason_are_not_used() {
        let at = |ms: u64| UNIX_EPOCH + Duration::from_millis(ms);
        let now = 1_830_000_000_000;
        let day = 86_400_000;
        assert!(plausible(now as i64 + day, at(now)));
        assert!(!plausible(now as i64 + 3 * day, at(now)));
        // seconds, and nonsense
        assert!(!plausible(1_693_475_235, at(now)) && !plausible(i64::MAX, at(now)));
        // a clock that was never set
        assert!(plausible(1_790_000_000_000, at(0)) && !plausible(now as i64, at(0)));
    }
}
