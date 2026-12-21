//! The clip: MP4 as Samsung stores it, QuickTime movie as iPhone wants it. Sample bytes are never changed.
use crate::bmff::*;
use crate::error::{Error, Result};
use crate::notice::Report;
use crate::source::{Output, View};

const MOOV_MAX: u64 = 64 << 20;
const CONTENT_ID: &[u8] = b"com.apple.quicktime.content.identifier";
const STILL_TIME: &[u8] = b"com.apple.quicktime.still-image-time";

struct Track<'a> {
    whole: &'a [u8],
    id: u32,
    handler: Kind,
    stsd: &'a [u8],
    /// Offset and length of each chunk's samples.
    data: Vec<(u64, u64)>,
    /// Number of samples (picture frames, for a picture track).
    count: u32,
}

struct Header {
    timescale: u32,
    duration: u64,
}

fn mvhd(d: &[u8]) -> Result<Header> {
    let (timescale, duration) = match u8_at(d, 0)? {
        0 => (u32_at(d, 12)?, u64::from(u32_at(d, 16)?)),
        1 => (u32_at(d, 20)?, u64_at(d, 24)?),
        _ => return Err(Error::Unsupported("mvhd version")),
    };
    if timescale == 0 {
        return Err(Error::Damaged("movie time scale is zero"));
    }
    Ok(Header {
        timescale,
        duration,
    })
}

fn child<'a>(d: &'a [u8], kind: &Kind) -> Result<Mem<'a>> {
    find(&boxes(d)?, kind).ok_or(Error::Damaged("a track is missing a part"))
}

fn track<'a>(b: Mem<'a>, clip_len: u64) -> Result<Track<'a>> {
    const COUNT: Error = Error::Damaged("sample tables disagree");
    let tkhd = child(b.body, b"tkhd")?.body;
    let id = u32_at(tkhd, if u8_at(tkhd, 0)? == 1 { 20 } else { 12 })?;
    let mdia = child(b.body, b"mdia")?.body;
    let handler = arr(child(mdia, b"hdlr")?.body, 8)?;
    let stbl = child(child(mdia, b"minf")?.body, b"stbl")?.body;
    let list = boxes(stbl)?;
    if find(&list, b"saio").is_some() {
        return Err(Error::Unsupported("protected or auxiliary samples"));
    }
    let get = |k: &Kind| {
        find(&list, k)
            .map(|b| b.body)
            .ok_or(Error::Damaged("a track is missing a part"))
    };
    let stsd = get(b"stsd")?;
    let mut chunks = Vec::new();
    let (table, w) = match find(&list, b"stco") {
        Some(b) => (b.body, 4),
        None => (get(b"co64")?, 8),
    };
    let mut r = Rd::new(table, 4);
    for _ in 0..r.u32()? {
        chunks.push(r.uint(w)?);
    }
    let sizes = get(b"stsz")?;
    let (fixed, count) = (u64::from(u32_at(sizes, 4)?), u32_at(sizes, 8)?);
    let mut sizes = Rd::new(sizes, 12);
    let mut runs = Rd::new(get(b"stsc")?, 4);
    let mut run = Vec::new();
    for _ in 0..runs.u32()? {
        run.push((runs.u32()?, u64::from(runs.u32()?)));
        runs.u32()?;
    }
    let (mut used, mut data, mut k, mut per) = (0u64, Vec::new(), 0usize, 0u64);
    for (i, at) in chunks.iter().enumerate() {
        while let Some((first, n)) = run.get(k).filter(|r| u64::from(r.0) <= i as u64 + 1) {
            if *first == 0 {
                return Err(COUNT);
            }
            per = *n;
            k += 1;
        }
        // each sample in the table takes four bytes, so this loop is bounded by the file's size
        let n = per.min(u64::from(count) - used);
        let mut len = 0u64;
        if fixed > 0 {
            len = fixed.saturating_mul(n);
        } else {
            for _ in 0..n {
                len += sizes.uint(4)?;
            }
        }
        used += n;
        if at.checked_add(len).is_none_or(|e| e > clip_len) {
            return Err(Error::Truncated);
        }
        data.push((*at, len));
    }
    if used != u64::from(count) {
        return Err(COUNT);
    }
    // Guards against tiny files that describe endless overlapping data.
    if data.iter().map(|d| d.1).fold(0u64, u64::saturating_add) > clip_len.saturating_mul(4) {
        return Err(Error::Damaged("sample data overlaps too much"));
    }
    Ok(Track {
        whole: b.whole,
        id,
        handler,
        stsd,
        data,
        count,
    })
}

impl Track<'_> {
    /// A whole track that is left out.
    fn report(&self, place: &str, r: &mut Report) -> Result<()> {
        let mut names = Vec::new();
        for e in boxes(tail(self.stsd, 8)?)? {
            let keys = (&e.kind == b"mebx")
                .then(|| boxes(tail(e.body, 8).ok()?).ok())
                .flatten()
                .and_then(|l| boxes(find(&l, b"keys")?.body).ok());
            let Some(keys) = keys else {
                names.push(label(&e.kind));
                continue;
            };
            for k in keys {
                let k = boxes(k.body).ok().and_then(|l| find(&l, b"keyd"));
                names.push(k.map_or("unnamed".into(), |k| label(k.body)));
            }
        }
        let known = !names.is_empty() && names.iter().all(|n| TRACK_KEYS.contains(&n.as_str()));
        let what = format!("{place}{}", names.join(", "));
        r.drop("movie_track", what, !known);
        Ok(())
    }

    /// Time units per second.
    fn timescale(&self) -> Result<u32> {
        let body = boxes(self.whole)?.first().map_or(&[][..], |b| b.body);
        let d = child(child(body, b"mdia")?.body, b"mdhd")?.body;
        u32_at(d, if u8_at(d, 0)? == 1 { 20 } else { 12 })
    }

    fn is_still_time(&self) -> bool {
        &self.handler == b"meta" && self.stsd.windows(STILL_TIME.len()).any(|w| w == STILL_TIME)
    }

    /// All boxes of the track that must not change.
    fn tables(&self) -> Result<Vec<(Kind, &[u8])>> {
        let (mut out, mut open) = (Vec::new(), vec![self.whole]);
        while let Some(d) = open.pop() {
            for b in boxes(d)? {
                match &b.kind {
                    b"trak" | b"mdia" | b"minf" | b"stbl" => open.push(b.body),
                    b"tapt" | b"tref" | b"meta" | b"udta" | b"load" | b"stsd" | b"stco"
                    | b"co64" => {}
                    _ => out.push((b.kind, b.body)),
                }
            }
        }
        Ok(out)
    }

    /// Movie time of the first sample, from the edit list.
    fn first_sample_us(&self, movie: &Header) -> Result<u64> {
        let body = boxes(self.whole)?.first().map_or(&[][..], |b| b.body);
        let mut empty = 0u64;
        if let Some(e) = find(&boxes(body)?, b"edts") {
            let e = child(e.body, b"elst")?.body;
            let w = if u8_at(e, 0)? == 1 { 8 } else { 4 };
            let mut r = Rd::new(e, 4);
            for _ in 0..r.u32()? {
                let (len, at) = (r.uint(w)?, r.uint(w)?);
                r.u32()?;
                if at != if w == 8 { u64::MAX } else { 0xffff_ffff } {
                    break;
                }
                empty = empty.saturating_add(len);
            }
        }
        Ok(to_us(empty, movie.timescale))
    }
}

fn to_us(t: u64, scale: u32) -> u64 {
    let us = u128::from(t) * 1_000_000 / u128::from(scale.max(1));
    u64::try_from(us).unwrap_or(u64::MAX)
}

/// A clip with its boxes located. All offsets are relative to the start of the clip.
pub(crate) struct Movie<'a> {
    clip: View<'a>,
    top: Vec<BoxAt>,
    moov: Vec<u8>,
}

#[derive(Debug, Default)]
pub(crate) struct Facts {
    pub content_id: Option<String>,
    pub still_us: Option<u64>,
    pub duration_us: u64,
}

impl<'a> Movie<'a> {
    pub fn parse(clip: View<'a>) -> Result<Self> {
        let (top, err) = walk(clip);
        if let Some(e) = err {
            return Err(e);
        }
        if top.first().is_none_or(|b| &b.kind != b"ftyp") {
            return Err(Error::Damaged("the clip is not an MP4 or QuickTime file"));
        }
        if top.iter().any(|b| &b.kind == b"moof") {
            return Err(Error::Unsupported("fragmented clip"));
        }
        let mut list = top.iter().filter(|b| &b.kind == b"moov");
        // a recording that was cut off has its data but no index
        let at = list.next().ok_or(Error::Truncated)?;
        if list.next().is_some() {
            return Err(Error::Damaged("two indexes in one clip"));
        }
        if at.end - at.body > MOOV_MAX {
            return Err(Error::Unsupported("very large clip index"));
        }
        let moov = clip.read(at.body, at.end - at.body)?;
        let m = Self { clip, top, moov };
        let tracks = m.tracks()?;
        if !tracks
            .iter()
            .any(|t| &t.handler == b"vide" && !t.data.is_empty())
        {
            return Err(Error::Damaged("the clip has no picture track"));
        }
        m.header()?;
        Ok(m)
    }

    fn header(&self) -> Result<Header> {
        mvhd(child(&self.moov, b"mvhd")?.body)
    }

    fn tracks(&self) -> Result<Vec<Track<'_>>> {
        boxes(&self.moov)?
            .into_iter()
            .filter(|b| &b.kind == b"trak")
            .map(|b| track(b, self.clip.len()))
            .collect()
    }

    pub fn facts(&self) -> Result<Facts> {
        let h = self.header()?;
        let mut f = Facts {
            duration_us: to_us(h.duration, h.timescale),
            ..Facts::default()
        };
        if let Some(b) = find(&boxes(&self.moov)?, b"meta") {
            f.content_id = Tags::parse(b.body)?.and_then(|t| t.content_id());
        }
        if let Some(t) = self.tracks()?.iter().find(|t| t.is_still_time()) {
            f.still_us = Some(t.first_sample_us(&h)?);
        }
        Ok(f)
    }

    /// iPhone movie: the same tracks, plus the pairing identifier and the still-image-time track.
    pub fn to_quicktime(&self, id: &str, still_us: Option<u64>) -> Result<Output<'a>> {
        let h = self.header()?;
        let tracks = self.tracks()?;
        let new_id = tracks
            .iter()
            .map(|t| t.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .ok_or(Error::Unsupported("no free track id"))?;
        let video = tracks
            .iter()
            .find(|t| &t.handler == b"vide")
            .map_or(1, |t| t.id);
        let mut parts = Vec::new();
        let mut tags = None;
        let mut kept = tracks.iter();
        for b in boxes(&self.moov)? {
            match &b.kind {
                b"trak" => {
                    let t = kept.next().ok_or(SHORT)?;
                    if !t.is_still_time() {
                        parts.push(b.whole.to_vec());
                    }
                }
                b"meta" => {
                    if tags.is_some() {
                        return Err(Error::Unsupported("clip with two sets of tags"));
                    }
                    tags = Some(
                        Tags::parse(b.body)?
                            .ok_or(Error::Unsupported("unknown kind of clip tags"))?,
                    );
                }
                _ => parts.push(b.whole.to_vec()),
            }
        }
        let sample = [&9u32.to_be_bytes()[..], &1u32.to_be_bytes(), &[0xff]].concat();
        let mut still = None;
        if let Some(us) = still_us {
            let t = u128::from(us) * u128::from(h.timescale);
            let t = (t + 500_000) / 1_000_000;
            // stay inside the clip even if the photo was taken just after it ended
            let t = t.min(u128::from(h.duration.saturating_sub(1)));
            let t = u32::try_from(t).map_err(|_| Error::Unsupported("clip is too long"))?;
            still = Some(parts.len());
            parts.push(still_track(new_id, video, h.timescale, t)?);
            for p in parts.iter_mut().filter(|p| p.get(4..8) == Some(b"mvhd")) {
                let at = p.len() - 4;
                put(p, at, &(new_id.saturating_add(1)).to_be_bytes())?;
            }
        }
        parts.push(tags.unwrap_or_else(Tags::empty).with_content_id(id)?);
        // Keep the brand: calling Samsung's file "qt  " makes AVFoundation read its sound description by
        // QuickTime rules and the clip loses its sound.
        let old = self.top.first().ok_or(SHORT)?;
        let ftyp = make(
            b"ftyp",
            &[&self
                .clip
                .read(old.body, (old.end - old.body).min(1 << 16))?],
        )?;
        self.assemble(ftyp, parts, false, still.map(|i| (i, sample)))
    }

    /// Android clip: picture and sound tracks only.
    pub fn to_mp4(&self) -> Result<Output<'a>> {
        let mut parts = Vec::new();
        let tracks = self.tracks()?;
        let mut all = tracks.iter();
        for b in boxes(&self.moov)? {
            match &b.kind {
                // listed by `report_losses`
                b"meta" | b"udta" => {}
                b"trak" => {
                    let t = all.next().ok_or(SHORT)?;
                    if !matches!(&t.handler, b"vide" | b"soun") {
                        continue;
                    }
                    let inner: Vec<&[u8]> = boxes(b.body)?
                        .iter()
                        .filter(|c| !QT_ONLY.contains(&&c.kind))
                        .map(|c| c.whole)
                        .collect();
                    let sound = &t.handler == b"soun";
                    let new = make(b"trak", &inner)?;
                    parts.push(if sound { plain_sound(&new, 0)? } else { new });
                }
                _ => parts.push(b.whole.to_vec()),
            }
        }
        let ftyp = make(b"ftyp", &[b"mp42", &[0; 4], b"isommp42"])?;
        self.assemble(ftyp, parts, true, None)
    }

    /// New header, the media data as it was, and a new index with corrected chunk offsets.
    fn assemble(
        &self,
        ftyp: Vec<u8>,
        mut moov: Vec<Vec<u8>>,
        index_last: bool,
        extra: Option<(usize, Vec<u8>)>,
    ) -> Result<Output<'a>> {
        let moov_len = 8 + moov.iter().map(Vec::len).sum::<usize>() as u64;
        let is = |b: &BoxAt, k: &[&Kind]| k.contains(&&b.kind);
        // an empty `wide` is only a place holder in front of `mdat`
        let data =
            |b: &&BoxAt| !is(b, &[b"ftyp", b"moov"]) && !(is(b, &[b"wide"]) && b.end - b.body == 0);
        let mut lay = Layout::default();
        lay.reserve(ftyp.len() as u64);
        let first = !index_last
            && self
                .top
                .iter()
                .find(|b| is(b, &[b"moov", b"mdat"]))
                .is_some_and(|b| &b.kind == b"moov");
        if first {
            lay.reserve(moov_len);
        }
        for b in self.top.iter().filter(data) {
            lay.keep(*b);
        }
        if !first {
            lay.reserve(moov_len);
        }
        let extra_at = lay.len + 8;
        for (i, p) in moov.iter_mut().enumerate() {
            if p.get(4..8) != Some(b"trak") {
                continue;
            }
            if let Some((_, _)) = extra.as_ref().filter(|e| e.0 == i) {
                move_chunks(p, &|_| Some(extra_at))?;
            } else {
                move_chunks(p, &|at| lay.map(at, 0))?;
            }
        }
        let moov = make(b"moov", &moov.iter().map(Vec::as_slice).collect::<Vec<_>>())?;
        let mut out = Output::default();
        out.data(ftyp);
        if first {
            out.data(moov.clone());
        }
        for b in self.top.iter().filter(data) {
            copy_box(&mut out, self.clip, *b, &[])?;
        }
        if !first {
            out.data(moov);
        }
        if let Some((_, d)) = extra {
            out.data(make(b"mdat", &[&d])?);
        }
        Ok(out)
    }

    /// Refuse sample formats the other side cannot play: a clip that turns silent or black is worse than none.
    pub fn check_formats(&self, iphone: bool) -> Result<()> {
        let first = self.top.first().ok_or(SHORT)?;
        let quicktime = self.clip.read(first.body, 4)? == b"qt  ";
        for t in &self.tracks()? {
            for e in boxes(tail(t.stsd, 8)?)? {
                let fine = match (&t.handler, &e.kind) {
                    (b"vide", b"hvc1" | b"avc1") => true,
                    // Android plays it; Apple needs the parameter sets of hvc1
                    (b"vide", b"hev1") => !iphone,
                    (b"vide", _) => false,
                    (b"soun", b"mp4a" | b"sowt" | b"twos") => match u16_at(e.body, 8)? {
                        // AAC carries its real rate in the decoder setup, PCM only here
                        0 => &e.kind == b"mp4a" || u32_at(e.body, 24)? > 0,
                        // QuickTime's longer descriptions are only understood in a QuickTime file
                        // (the short form of AAC has always worked, wherever it is)
                        1 if iphone && &e.kind == b"mp4a" && u32_at(e.body, 24)? >> 16 > 0 => true,
                        _ if iphone => quicktime,
                        _ => t.timescale()? <= 0xffff && plain_entry(e)?.is_some(),
                    },
                    (b"soun", b"alac") => iphone,
                    // other PCM layouts are readable in a QuickTime file, but not once the clip is an MP4
                    (b"soun", b"lpcm") => !iphone && plain_entry(e)?.is_some(),
                    (b"soun", _) => false,
                    _ => true,
                };
                if !fine {
                    return Err(Error::Unsupported(if &t.handler == b"vide" {
                        "video format the other phone cannot play"
                    } else {
                        "sound format the other phone cannot play"
                    }));
                }
            }
        }
        Ok(())
    }

    /// Every box and entry `to_mp4` leaves out. Names are compared whole: a name that merely looks like a known
    /// one may be something the user wrote.
    pub fn report_losses(&self, photo: &crate::tiff::Exif, r: &mut Report) -> Result<()> {
        for b in boxes(&self.moov)? {
            if matches!(&b.kind, b"meta" | b"udta") {
                report_box(b, "", photo, r)?;
            }
        }
        let tracks = self.tracks()?;
        for t in &tracks {
            let place = format!("{} track {}: ", label(&t.handler), t.id);
            if !matches!(&t.handler, b"vide" | b"soun") {
                t.report(&place, r)?;
                continue;
            }
            let body = boxes(t.whole)?.first().map_or(&[][..], |b| b.body);
            for c in boxes(body)?
                .into_iter()
                .filter(|c| QT_ONLY.contains(&&c.kind))
            {
                if matches!(&c.kind, b"meta" | b"udta") {
                    report_box(c, &place, photo, r)?;
                } else {
                    // display size, links to tracks that are gone, preloading advice
                    r.drop("movie_layout", format!("{place}{}", label(&c.kind)), false);
                }
            }
        }
        Ok(())
    }

    /// `to_quicktime` replaces a still-image-time track that is already there.
    pub fn report_replaced(&self, r: &mut Report) -> Result<()> {
        for t in self.tracks()?.iter().filter(|t| t.is_still_time()) {
            t.report(&format!("{} track {}: ", label(&t.handler), t.id), r)?;
        }
        Ok(())
    }

    /// Compare with a converted clip, looking only at the two files: the same picture and sound tracks, with
    /// the same number of samples, the same bytes in each, and the same timing.
    pub fn same_media(&self, new: &Movie<'_>) -> Result<()> {
        const BAD: Error = Error::SelfCheck("clip data differs");
        let (a, b) = (self.tracks()?, new.tracks()?);
        let av = |t: &&Track| matches!(&t.handler, b"vide" | b"soun");
        let (a, b): (Vec<_>, Vec<_>) =
            (a.iter().filter(av).collect(), b.iter().filter(av).collect());
        if a.len() != b.len() {
            return Err(Error::SelfCheck("a track is missing"));
        }
        for (x, y) in a.iter().zip(&b) {
            if x.handler != y.handler || x.count != y.count || x.data.len() != y.data.len() {
                return Err(BAD);
            }
            if x.tables()? != y.tables()? {
                return Err(Error::SelfCheck("clip timing differs"));
            }
            let sound = |t: &Track| -> Result<Vec<Sound>> {
                boxes(tail(t.stsd, 8)?)?
                    .into_iter()
                    .map(Sound::read)
                    .collect()
            };
            if x.stsd != y.stsd && (&x.handler != b"soun" || sound(x)? != sound(y)?) {
                return Err(Error::SelfCheck("clip format differs"));
            }
            for (p, q) in x.data.iter().zip(&y.data) {
                if p.1 != q.1 || !self.clip.same(p.0, &new.clip, q.0, p.1)? {
                    return Err(BAD);
                }
            }
        }
        Ok(())
    }
}

/// What a sound description means, however it is written.
#[derive(PartialEq)]
struct Sound {
    kind: Kind,
    channels: u32,
    rate: u64,
    setup: Vec<u8>,
    more: Vec<u8>,
}

impl Sound {
    fn read(e: Mem<'_>) -> Result<Self> {
        let d = e.body;
        let v = u16_at(d, 8)?;
        let mut s = Sound {
            kind: e.kind,
            channels: u32::from(u16_at(d, 16)?),
            rate: u64::from(u32_at(d, 24)? >> 16),
            setup: Vec::new(),
            more: Vec::new(),
        };
        let at = match v {
            1 => 44,
            2 => 64,
            _ => 28,
        };
        if let Ok(list) = tail(d, at).and_then(boxes) {
            s.more = other_boxes(&list);
        }
        if v == 2 {
            s.rate = f64::from_bits(u64_at(d, 32)?) as u64;
            s.channels = u32_at(d, 40)?;
        }
        if &e.kind == b"lpcm" && v == 2 {
            let big = u32_at(d, 52)? & 2 != 0;
            s.kind = if big { *b"twos" } else { *b"sowt" };
        }
        if &e.kind == b"mp4a" {
            // the decoder setup is copied as a block, wherever it sits
            if let Some(i) = d.windows(4).rposition(|w| w == b"esds") {
                let from = i.checked_sub(4).ok_or(SHORT)?;
                s.setup = bytes(d, from, u32_at(d, from)? as usize)?.to_vec();
            }
        }
        Ok(s)
    }
}

/// Parts of a track that Android's MP4 files do not have.
const QT_ONLY: [&Kind; 5] = [b"tapt", b"tref", b"meta", b"udta", b"load"];

/// Timed metadata of the iPhone camera that only its own playback effects use.
const TRACK_KEYS: [&str; 5] = [
    "com.apple.quicktime.video-orientation",
    "com.apple.quicktime.live-photo-info",
    "com.apple.quicktime.still-image-time",
    "com.apple.quicktime.live-photo-still-image-transform",
    "com.apple.quicktime.live-photo-still-image-transform-reference-dimensions",
];

const MAKER_NOTE_COPY: &str = "com.apple.quicktime.apple-maker-note.";

fn label(k: &[u8]) -> String {
    let k = k.strip_prefix(b"mdta").unwrap_or(k);
    k.iter().take(200).map(|c| char::from(*c)).collect()
}

/// List the entries of a `meta` or `udta` box that is left out.
fn report_box(b: Mem<'_>, place: &str, photo: &crate::tiff::Exif, r: &mut Report) -> Result<()> {
    let mut names = Vec::new();
    if &b.kind == b"udta" {
        match boxes(b.body) {
            Ok(list) => {
                for c in list {
                    if &c.kind == b"meta" {
                        report_box(c, place, photo, r)?;
                    } else {
                        names.push(label(&c.kind));
                    }
                }
            }
            Err(_) => names.push("udta".into()),
        }
    } else {
        let n = if b.body.get(4..8) == Some(b"hdlr") {
            0
        } else {
            4
        };
        let tags = Tags::parse(b.body).ok().flatten();
        let named = tags.is_some();
        if let Some(t) = &tags {
            for (k, number) in t.keys.iter().zip(1..) {
                let name = label(k);
                let copy = name
                    .strip_prefix(MAKER_NOTE_COPY)
                    .and_then(|x| x.parse::<u16>().ok());
                if let Some(tag) = copy {
                    // the iPhone repeats a few entries of the photo's own maker note here
                    let same = t
                        .int(number)
                        .is_some_and(|v| photo.apple_ints.contains(&(tag, v)));
                    r.drop("movie_tag", format!("{place}{name}"), !same);
                } else if k.strip_prefix(b"mdta") != Some(CONTENT_ID) {
                    names.push(name);
                }
            }
        }
        if tags.is_some_and(|t| {
            t.values
                .iter()
                .any(|v| v.0 == 0 || v.0 as usize > t.keys.len())
        }) {
            names.push("unnamed value".into());
        }
        match tail(b.body, n).and_then(boxes) {
            Ok(list) => {
                for c in list {
                    match &c.kind {
                        b"hdlr" | b"free" | b"skip" => {}
                        b"keys" if named => {}
                        b"ilst" if named => {}
                        // iTunes style: the entries are named by their box type
                        b"ilst" => match boxes(c.body) {
                            Ok(l) => names.extend(l.iter().map(|c| label(&c.kind))),
                            Err(_) => names.push("ilst".into()),
                        },
                        k => names.push(label(k)),
                    }
                }
            }
            Err(_) => names.push("meta".into()),
        }
    }
    for name in names {
        // what the photo itself still says is not lost
        let (code, important) = match name.as_str() {
            "com.apple.quicktime.location.ISO6709"
            | "com.apple.quicktime.location.accuracy.horizontal"
            | "\u{a9}xyz" => ("movie_location", !photo.has_position),
            "com.apple.quicktime.creationdate" | "\u{a9}day" => ("movie_time", !photo.has_time),
            "com.apple.quicktime.make"
            | "com.apple.quicktime.model"
            | "com.android.manufacturer"
            | "com.android.model"
            | "\u{a9}mak"
            | "\u{a9}mod" => ("movie_device", photo.make.is_none()),
            "com.apple.quicktime.software" | "com.android.version" | "\u{a9}swr" | "\u{a9}too" => {
                ("movie_device", false)
            }
            "com.apple.quicktime.camera.lens_model"
            | "com.apple.quicktime.camera.focal_length.35mm_equivalent"
            | "com.apple.quicktime.camera.lens_irisfnumber" => ("movie_lens", false),
            "com.apple.quicktime.full-frame-rate-playback-intent"
            | "com.apple.quicktime.live-photo.auto"
            | "com.apple.quicktime.live-photo.vitality-score"
            | "com.apple.quicktime.live-photo.vitality-scoring-version"
            | "com.android.capture.fps" => ("movie_tag", false),
            _ => ("movie_tag", true),
        };
        r.drop(code, format!("{place}{name}"), important);
    }
    Ok(())
}

/// Rewrite `stco`/`co64` inside one track.
fn move_chunks(trak: &mut [u8], to: &dyn Fn(u64) -> Option<u64>) -> Result<()> {
    let mut edits = Vec::new();
    // (offset of a container's children, how deep it is)
    let mut open = vec![(8usize, trak.len(), 0usize)];
    const PATH: [&Kind; 3] = [b"mdia", b"minf", b"stbl"];
    while let Some((from, to_end, depth)) = open.pop() {
        for b in boxes(bytes(trak, from, to_end - from)?)? {
            let body = from + b.start + (b.whole.len() - b.body.len());
            if PATH.get(depth) == Some(&&b.kind) {
                open.push((body, body + b.body.len(), depth + 1));
            }
            let w = match &b.kind {
                b"stco" if depth == 3 => 4,
                b"co64" if depth == 3 => 8,
                _ => continue,
            };
            let mut r = Rd::new(b.body, 4);
            for i in 0..r.u32()? as usize {
                let new = to(r.uint(w)?).ok_or(Error::Damaged("clip data outside its box"))?;
                if w == 4 && new > u64::from(u32::MAX) {
                    return Err(Error::TooLarge);
                }
                edits.push((body + 8 + i * w, w, new));
            }
        }
    }
    for (at, w, new) in edits {
        put(trak, at, tail(&new.to_be_bytes(), 8 - w)?)?;
    }
    Ok(())
}

/// QuickTime sound descriptions have extra fields that MP4 readers do not know. Rewrite the description of
/// AAC and 16-bit PCM in the plain form; the sound data itself is the same in both.
fn plain_sound(d: &[u8], depth: usize) -> Result<Vec<u8>> {
    const PATH: [&Kind; 4] = [b"mdia", b"minf", b"stbl", b"stsd"];
    let kind: Kind = arr(d, 4)?;
    let mut parts = Vec::new();
    if &kind == b"stsd" {
        parts.push(bytes(d, 8, 8)?.to_vec());
        for e in boxes(tail(d, 16)?)? {
            parts.push(plain_entry(e)?.unwrap_or_else(|| e.whole.to_vec()));
        }
    } else {
        for b in boxes(tail(d, 8)?)? {
            parts.push(if PATH.get(depth) == Some(&&b.kind) {
                plain_sound(b.whole, depth + 1)?
            } else {
                b.whole.to_vec()
            });
        }
    }
    make(&kind, &parts.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

/// `None`: there is no plain form for this one.
fn plain_entry(e: Mem<'_>) -> Result<Option<Vec<u8>>> {
    let d = e.body;
    let version = u16_at(d, 8)?;
    let (at, channels, rate) = match version {
        1 => (44, u16_at(d, 16)?, u32_at(d, 24)?),
        2 => {
            let rate = f64::from_bits(u64_at(d, 32)?);
            if !(1.0..65536.0).contains(&rate) {
                return Ok(None);
            }
            let Ok(channels) = u16::try_from(u32_at(d, 40)?) else {
                return Ok(None);
            };
            (64, channels, (rate as u32) << 16)
        }
        _ => return Ok(None),
    };
    let Ok(list) = tail(d, at).and_then(boxes) else {
        return Ok(None);
    };
    // 96 kHz does not fit the field, and writers then store 0
    if rate >> 16 == 0 {
        return Ok(None);
    }
    let mut setup: &[u8] = &[];
    let kind = match (&e.kind, version) {
        (b"mp4a", _) => {
            let inside = match find(&list, b"wave") {
                Some(w) => boxes(w.body)?,
                None => Vec::new(),
            };
            let Some(x) = find(&list, b"esds").or_else(|| find(&inside, b"esds")) else {
                return Ok(None);
            };
            setup = x.whole;
            b"mp4a"
        }
        (b"sowt" | b"twos", 1) if u16_at(d, 18)? == 16 => &e.kind,
        // signed, packed, 16 bits; the flag 2 means big-endian
        (b"lpcm", 2) if u32_at(d, 48)? == 16 => match u32_at(d, 52)? & 0x3f {
            0x0c => b"sowt",
            0x0e => b"twos",
            _ => return Ok(None),
        },
        _ => return Ok(None),
    };
    // channel layout and whatever else was there stays
    let more: Vec<u8> = other_boxes(&list);
    make(
        kind,
        &[
            bytes(d, 0, 8)?,
            &[0; 8],
            &channels.to_be_bytes(),
            &16u16.to_be_bytes(),
            &[0; 4],
            &rate.to_be_bytes(),
            setup,
            &more,
        ],
    )
    .map(Some)
}

fn other_boxes(list: &[Mem<'_>]) -> Vec<u8> {
    let keep = list
        .iter()
        .filter(|b| !matches!(&b.kind, b"wave" | b"esds"));
    keep.flat_map(|b| b.whole).copied().collect()
}

/// The movie-level key/value list Apple calls "mdta".
struct Tags<'a> {
    /// Android writes `meta` without version and flags, like QuickTime; others include them.
    prefix: &'a [u8],
    keys: Vec<Vec<u8>>,
    /// Value boxes with the 1-based number of their key.
    values: Vec<(u32, Vec<u8>)>,
}

impl<'a> Tags<'a> {
    fn empty() -> Self {
        Self {
            prefix: &[],
            keys: Vec::new(),
            values: Vec::new(),
        }
    }

    /// `None` if this is a different kind of `meta`.
    fn parse(d: &'a [u8]) -> Result<Option<Self>> {
        let n = if d.get(4..8) == Some(b"hdlr") { 0 } else { 4 };
        let list = boxes(tail(d, n)?)?;
        let Some(h) = find(&list, b"hdlr") else {
            return Ok(None);
        };
        if bytes(h.body, 8, 4)? != b"mdta" {
            return Ok(None);
        }
        let mut t = Self {
            prefix: bytes(d, 0, n)?,
            ..Self::empty()
        };
        if let Some(k) = find(&list, b"keys") {
            let mut r = Rd::new(k.body, 4);
            for _ in 0..r.u32()? {
                let n = r.u32()? as usize;
                // namespace and name; the size field is included in the size
                t.keys.push(
                    r.take(n.checked_sub(4).filter(|n| *n >= 4).ok_or(SHORT)?)?
                        .to_vec(),
                );
            }
        }
        if let Some(l) = find(&list, b"ilst") {
            for b in boxes(l.body)? {
                t.values.push((u32::from_be_bytes(b.kind), b.body.to_vec()));
            }
        }
        Ok(Some(t))
    }

    fn number(&self) -> Option<u32> {
        let i = self
            .keys
            .iter()
            .position(|k| k.strip_prefix(b"mdta") == Some(CONTENT_ID))?;
        Some(i as u32 + 1)
    }

    /// Signed 32-bit value of a key.
    fn int(&self, number: u32) -> Option<i32> {
        let v = &self.values.iter().find(|v| v.0 == number)?.1;
        let d = find(&boxes(v).ok()?, b"data")?.body;
        (u32_at(d, 0).ok()? == 21 && d.len() == 12)
            .then(|| arr(d, 8).ok().map(i32::from_be_bytes))?
    }

    fn content_id(&self) -> Option<String> {
        let n = self.number()?;
        let v = &self.values.iter().find(|v| v.0 == n)?.1;
        let d = find(&boxes(v).ok()?, b"data")?.body;
        let s = std::str::from_utf8(d.get(8..)?).ok()?;
        Some(s.trim_end_matches('\0').to_string())
    }

    fn with_content_id(mut self, id: &str) -> Result<Vec<u8>> {
        let name = [b"mdta", CONTENT_ID].concat();
        let n = match self.number() {
            Some(n) => n,
            None => {
                self.keys.push(name);
                self.keys.len() as u32
            }
        };
        self.values.retain(|v| v.0 != n);
        let value = make(b"data", &[&[0, 0, 0, 1, 0, 0, 0, 0], id.as_bytes()])?;
        self.values.push((n, value));
        let mut keys = vec![0; 4];
        keys.extend((self.keys.len() as u32).to_be_bytes());
        for k in &self.keys {
            keys.extend((k.len() as u32 + 4).to_be_bytes());
            keys.extend(k);
        }
        let mut list = Vec::new();
        for (n, v) in &self.values {
            list.extend(make(&n.to_be_bytes(), &[v])?);
        }
        make(
            b"meta",
            &[
                self.prefix,
                &make(b"hdlr", &[&[0; 8], b"mdta", &[0; 14]])?,
                &make(b"keys", &[&keys])?,
                &make(b"ilst", &[&list])?,
            ],
        )
    }
}

/// A timed metadata track with a single one-tick sample at `at`, as written by the iPhone camera.
fn still_track(id: u32, video: u32, scale: u32, at: u32) -> Result<Vec<u8>> {
    let be = |v: &[u32]| v.iter().flat_map(|x| x.to_be_bytes()).collect::<Vec<u8>>();
    let one = 0x0001_0000;
    let tkhd = make(
        b"tkhd",
        &[
            &be(&[0xf, 0, 0, id, 0, at + 1, 0, 0, 0, 0]),
            &be(&[one, 0, 0, 0, one, 0, 0, 0, 0x4000_0000, 0, 0]),
        ],
    )?;
    let elst = if at == 0 {
        be(&[0, 1, 1, 0, one])
    } else {
        be(&[0, 2, at, 0xffff_ffff, one, 1, 0, one])
    };
    let edts = make(b"edts", &[&make(b"elst", &[&elst])?])?;
    let tref = make(b"tref", &[&make(b"cdsc", &[&be(&[video])])?])?;
    let mdhd = make(b"mdhd", &[&be(&[0, 0, 0, scale, 1, 0x55c4_0000])])?;
    let hdlr = |class: &[u8], kind: &[u8], name: &[u8]| {
        make(
            b"hdlr",
            &[
                &[0; 4],
                class,
                kind,
                b"appl",
                &[0; 8],
                &[name.len() as u8],
                name,
            ],
        )
    };
    let gmin = make(b"gmin", &[&be(&[0, 0x0040_8000, 0x8000_8000, 0])])?;
    let key = make(
        &1u32.to_be_bytes(),
        &[
            &make(b"keyd", &[b"mdta", STILL_TIME])?,
            &make(b"dtyp", &[&be(&[0, 65])])?,
        ],
    )?;
    let mebx = make(
        b"mebx",
        &[&[0, 0, 0, 0, 0, 0, 0, 1], &make(b"keys", &[&key])?],
    )?;
    let stbl = make(
        b"stbl",
        &[
            &make(b"stsd", &[&be(&[0, 1]), &mebx])?,
            &make(b"stts", &[&be(&[0, 1, 1, 1])])?,
            &make(b"stsc", &[&be(&[0, 1, 1, 1, 1])])?,
            &make(b"stsz", &[&be(&[0, 0, 1, 9])])?,
            &make(b"stco", &[&be(&[0, 1, 0])])?,
        ],
    )?;
    let url = make(b"url ", &[&be(&[1])])?;
    let minf = make(
        b"minf",
        &[
            &make(b"gmhd", &[&gmin])?,
            &hdlr(b"dhlr", b"url ", b"Data Handler")?,
            &make(b"dinf", &[&make(b"dref", &[&be(&[0, 1]), &url])?])?,
            &stbl,
        ],
    )?;
    let mdia = make(
        b"mdia",
        &[&mdhd, &hdlr(b"mhlr", b"meta", b"Still Image Time")?, &minf],
    )?;
    make(b"trak", &[&tkhd, &edts, &tref, &mdia])
}
