//! Reads and edits the motion photo part of an XMP packet and leaves every other byte alone.
use crate::error::{Error, Result};
use std::collections::HashSet;
use std::ops::Range;

const CAMERA: &str = "http://ns.google.com/photos/1.0/camera/";
const CONTAINER: &str = "http://ns.google.com/photos/1.0/container/";
const ITEM: &str = "http://ns.google.com/photos/1.0/container/item/";
const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const BAD: Error = Error::Unsupported("photo has XMP that is not valid XML");
const MAX_DEPTH: usize = 64;
/// Attributes on one element. Looking up a name walks over all of them.
const MAX_ATTRS: usize = 256;

struct Attr {
    /// Including the white space before it.
    all: Range<usize>,
    name: Range<usize>,
    value: Range<usize>,
}

struct Element {
    name: Range<usize>,
    attrs: Vec<Attr>,
    all: Range<usize>,
    /// Between the tags; `None` for `<a/>`.
    inner: Option<Range<usize>>,
    parent: Option<usize>,
}

struct Doc<'a> {
    text: &'a str,
    list: Vec<Element>,
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

impl<'a> Doc<'a> {
    fn parse(data: &'a [u8]) -> Result<Self> {
        let text = std::str::from_utf8(data).map_err(|_| BAD)?;
        // some writers end the packet with zero bytes
        let text = text.trim_end_matches('\0');
        let b = text.as_bytes();
        let mut list: Vec<Element> = Vec::new();
        let mut open: Vec<usize> = Vec::new();
        let mut p = 0;
        let find = |from: usize, what: &str| {
            text.get(from..)
                .and_then(|t| t.find(what))
                .map(|i| from + i)
        };
        while let Some(lt) = find(p, "<") {
            let rest = text.get(lt..).ok_or(BAD)?;
            let skip = [
                ("<?", "?>"),
                ("<!--", "-->"),
                ("<![CDATA[", "]]>"),
                ("<!", ">"),
            ]
            .iter()
            .find(|(s, _)| rest.starts_with(s));
            if let Some((_, close)) = skip {
                p = find(lt, close).ok_or(BAD)? + close.len();
                continue;
            }
            if rest.starts_with("</") {
                let gt = find(lt, ">").ok_or(BAD)?;
                let e = list.get_mut(open.pop().ok_or(BAD)?).ok_or(BAD)?;
                let name = text.get(lt + 2..gt).ok_or(BAD)?.trim_end();
                if Some(name) != text.get(e.name.clone()) {
                    return Err(BAD);
                }
                e.inner = Some(e.inner.as_ref().map_or(lt, |r| r.start)..lt);
                e.all.end = gt + 1;
                p = gt + 1;
                continue;
            }
            let word = |from: usize| {
                let mut i = from;
                while b
                    .get(i)
                    .is_some_and(|c| !is_space(*c) && !b"=/><\"'".contains(c))
                {
                    i += 1;
                }
                i
            };
            let spaces = |from: usize| {
                let mut i = from;
                while b.get(i).copied().is_some_and(is_space) {
                    i += 1;
                }
                i
            };
            let name = lt + 1..word(lt + 1);
            if name.is_empty() || open.len() >= MAX_DEPTH {
                return Err(BAD);
            }
            let (mut attrs, mut q) = (Vec::new(), name.end);
            let closed = loop {
                let start = q;
                q = spaces(q);
                match b.get(q).ok_or(BAD)? {
                    b'>' => {
                        q += 1;
                        break false;
                    }
                    b'/' if b.get(q + 1) == Some(&b'>') => {
                        q += 2;
                        break true;
                    }
                    _ => {}
                }
                let n = q..word(q);
                q = spaces(n.end);
                if n.is_empty() || b.get(q) != Some(&b'=') {
                    return Err(BAD);
                }
                q = spaces(q + 1);
                let quote = match b.get(q) {
                    Some(b'"') => "\"",
                    Some(b'\'') => "'",
                    _ => return Err(BAD),
                };
                let end = find(q + 1, quote).ok_or(BAD)?;
                if attrs.len() >= MAX_ATTRS {
                    return Err(BAD);
                }
                attrs.push(Attr {
                    all: start..end + 1,
                    name: n,
                    value: q + 1..end,
                });
                q = end + 1;
            };
            list.push(Element {
                name,
                attrs,
                all: lt..q,
                inner: (!closed).then_some(q..q),
                parent: open.last().copied(),
            });
            if !closed {
                open.push(list.len() - 1);
            }
            p = q;
        }
        if !open.is_empty() {
            return Err(BAD);
        }
        Ok(Self { text, list })
    }

    fn s(&self, r: &Range<usize>) -> &'a str {
        self.text.get(r.clone()).unwrap_or("")
    }

    /// Split `prefix:local` into namespace address and local name.
    fn resolve(&self, el: usize, name: &Range<usize>) -> (&'a str, &'a str) {
        let (prefix, local) = self.s(name).split_once(':').unwrap_or(("", self.s(name)));
        let mut at = Some(el);
        while let Some(e) = at.and_then(|i| self.list.get(i)) {
            for a in &e.attrs {
                if self.s(&a.name).strip_prefix("xmlns:") == Some(prefix) {
                    return (self.s(&a.value), local);
                }
            }
            at = e.parent;
        }
        ("", local)
    }

    fn is(&self, el: usize, ns: &str, local: &str) -> bool {
        self.list
            .get(el)
            .is_some_and(|e| self.resolve(el, &e.name) == (ns, local))
    }

    /// Properties are written either as attributes or as child elements. Gives (element, name, value, range).
    fn properties(&self, ns: &str) -> Vec<(usize, &'a str, &'a str, Range<usize>)> {
        let mut out = Vec::new();
        for (i, e) in self.list.iter().enumerate() {
            for a in &e.attrs {
                let (n, local) = self.resolve(i, &a.name);
                if n == ns {
                    out.push((i, local, self.s(&a.value).trim(), a.all.clone()));
                }
            }
            let (n, local) = self.resolve(i, &e.name);
            if n == ns {
                let v = e.inner.as_ref().map_or("", |r| self.s(r)).trim();
                out.push((i, local, v, e.all.clone()));
            }
        }
        out
    }

    /// Entries of `Container:Directory`: (directory, list element, meaning, length).
    fn directory(&self) -> Vec<(usize, usize, &'a str, Option<u64>)> {
        let mut out: Vec<(usize, usize, &str, Option<u64>)> = Vec::new();
        let props = self.properties(ITEM);
        for (i, name, value, _) in props {
            let (mut li, mut dir, mut at) = (None, None, Some(i));
            while let Some(k) = at {
                if li.is_none() && self.is(k, RDF, "li") {
                    li = Some(k);
                }
                if self.is(k, CONTAINER, "Directory") {
                    dir = Some(k);
                }
                at = self.list.get(k).and_then(|e| e.parent);
            }
            let (Some(dir), Some(li)) = (dir, li) else {
                continue;
            };
            if out.last().is_none_or(|l| l.1 != li) {
                out.push((dir, li, "", None));
            }
            if let Some(l) = out.last_mut() {
                match name {
                    "Semantic" => l.2 = value,
                    "Length" => l.3 = value.parse().ok(),
                    _ => {}
                }
            }
        }
        out
    }
}

fn is_motion_name(n: &str) -> bool {
    n.starts_with("MotionPhoto") || n.starts_with("MicroVideo")
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Motion {
    pub marked: bool,
    pub still_us: Option<u64>,
    /// Bytes from the start of the clip to the end of the file.
    pub length: Option<u64>,
}

pub(crate) fn read(data: &[u8]) -> Result<Motion> {
    let doc = Doc::parse(data)?;
    let mut m = Motion::default();
    for (_, name, value, _) in doc.properties(CAMERA) {
        match name {
            "MotionPhoto" | "MicroVideo" => m.marked |= value == "1",
            "MotionPhotoPresentationTimestampUs" | "MicroVideoPresentationTimestampUs" => {
                m.still_us = value.parse().ok().or(m.still_us)
            }
            "MicroVideoOffset" => m.length = value.parse().ok().or(m.length),
            _ => {}
        }
    }
    for (_, _, meaning, len) in doc.directory() {
        if meaning == "MotionPhoto" {
            m.length = len.or(m.length);
        }
    }
    Ok(m)
}

fn cut(text: &str, mut gone: Vec<Range<usize>>) -> String {
    gone.sort_by_key(|r| r.start);
    let (mut out, mut p) = (String::with_capacity(text.len()), 0);
    for r in gone {
        if r.start > p {
            out.push_str(text.get(p..r.start).unwrap_or(""));
        }
        p = p.max(r.end);
    }
    out.push_str(text.get(p..).unwrap_or(""));
    out
}

/// Remove motion photo markers. Other entries of the container directory (an HDR gain map) stay.
/// Returns `None` if there was nothing to remove.
pub(crate) fn strip(data: &[u8]) -> Result<Option<Vec<u8>>> {
    strip_from(&Doc::parse(data)?, false)
}

/// `all`: also remove a directory that lists only the main picture.
fn strip_from(doc: &Doc<'_>, all: bool) -> Result<Option<Vec<u8>>> {
    let mut gone: Vec<Range<usize>> = doc
        .properties(CAMERA)
        .into_iter()
        .filter(|(_, n, _, _)| is_motion_name(n))
        .map(|(_, _, _, r)| r)
        .collect();
    let dir = doc.directory();
    let range = |i: usize| doc.list.get(i).map(|e| e.all.clone());
    if all || dir.iter().any(|d| d.2 == "MotionPhoto") {
        let shared: HashSet<usize> = dir
            .iter()
            .filter(|o| !matches!(o.2, "MotionPhoto" | "Primary"))
            .map(|o| o.0)
            .collect();
        for d in &dir {
            if !shared.contains(&d.0) {
                gone.extend(range(d.0));
            } else if d.2 == "MotionPhoto" {
                gone.extend(range(d.1));
            }
        }
    }
    if gone.is_empty() {
        return Ok(None);
    }
    Ok(Some(cut(doc.text, gone).into_bytes()))
}

/// Do two packets say the same, apart from motion photo markers? Looks at names and values, not at layout.
pub(crate) fn same_content(a: Option<&[u8]>, b: Option<&[u8]>) -> Result<bool> {
    if a == b {
        return Ok(true);
    }
    type Said = Vec<(String, String, String)>;
    let read = |x: Option<&[u8]>| -> Result<Said> {
        let Some(x) = x else { return Ok(Vec::new()) };
        let clean = strip_from(&Doc::parse(x)?, true)?;
        let doc = Doc::parse(clean.as_deref().unwrap_or(x))?;
        let mut parents: HashSet<usize> = HashSet::new();
        parents.extend(doc.list.iter().filter_map(|e| e.parent));
        let mut out = Vec::new();
        if !(0..doc.list.len()).any(|i| doc.is(i, RDF, "RDF")) {
            // an emptied packet is not the same as one that says nothing
            out.push(("".into(), "no RDF".into(), "".into()));
        }

        for (i, e) in doc.list.iter().enumerate() {
            let (ns, name) = doc.resolve(i, &e.name);
            let leaf = !parents.contains(&i);
            let text = match &e.inner {
                Some(r) if leaf => doc.s(r).trim(),
                _ => "",
            };
            // the scaffolding around our own block is empty and says nothing
            if !(ns == RDF && text.is_empty()) && ns != "adobe:ns:meta/" {
                out.push((ns.to_string(), name.to_string(), text.to_string()));
            }
            for a in &e.attrs {
                let raw = doc.s(&a.name);
                if raw.starts_with("xmlns") {
                    continue;
                }
                let (ns, name) = doc.resolve(i, &a.name);
                let value = doc.s(&a.value);
                if !(ns == RDF && name == "about" && value.is_empty()) {
                    out.push((ns.to_string(), name.to_string(), value.to_string()));
                }
            }
        }
        Ok(out)
    };
    Ok(read(a)? == read(b)?)
}

/// Mark a photo as a motion photo, keeping whatever the packet already said.
/// `length` counts from the start of the clip to the end of the file.
pub(crate) fn mark(
    data: Option<&[u8]>,
    mime: &str,
    padding: u32,
    still_us: Option<u64>,
    length: u64,
) -> Result<Vec<u8>> {
    const EMPTY: &[u8] = b"<?xpacket begin=\"\xef\xbb\xbf\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>";
    let data = data.unwrap_or(EMPTY);
    let clean = strip(data)?;
    let doc = Doc::parse(clean.as_deref().unwrap_or(data))?;
    let ns = format!("xmlns:Container=\"{CONTAINER}\" xmlns:Item=\"{ITEM}\"");
    let entry = |space: &str, mime: &str, meaning: &str, len: u64, pad: u32| {
        format!(
            "<rdf:li xmlns:rdf=\"{RDF}\" rdf:parseType=\"Resource\"><Container:Item {space}Item:Mime=\"{mime}\" Item:Semantic=\"{meaning}\" Item:Length=\"{len}\" Item:Padding=\"{pad}\"/></rdf:li>"
        )
    };
    let time = still_us.map_or("-1".to_string(), |t| t.to_string());
    // An existing directory (HDR gain map) gets one more entry: two directories would contradict each other.
    let seq = doc.directory().first().and_then(|d| {
        let li = doc.list.get(d.1)?;
        doc.list.get(li.parent?)?.inner.as_ref().map(|r| r.end)
    });
    let list = if seq.is_some() {
        String::new()
    } else {
        format!(
            "<Container:Directory><rdf:Seq>{}{}</rdf:Seq></Container:Directory>",
            entry("", mime, "Primary", 0, padding),
            entry("", "video/mp4", "MotionPhoto", length, 0)
        )
    };
    let block = format!(
        "<rdf:Description rdf:about=\"\" xmlns:rdf=\"{RDF}\" xmlns:GCamera=\"{CAMERA}\" {ns} GCamera:MotionPhoto=\"1\" GCamera:MotionPhotoVersion=\"1\" GCamera:MotionPhotoPresentationTimestampUs=\"{time}\">{list}</rdf:Description>"
    );
    let root = (0..doc.list.len())
        .find(|i| doc.is(*i, RDF, "RDF"))
        .and_then(|i| doc.list.get(i))
        .ok_or(BAD)?;
    let mut text = doc.text.to_string();
    match &root.inner {
        Some(r) => text.insert_str(r.end, &block),
        None => {
            let name = doc.s(&root.name);
            text.replace_range(
                root.all.end - 2..root.all.end,
                &format!(">{block}</{name}>"),
            );
        }
    }
    if let Some(at) = seq {
        // the directory comes before the end of rdf:RDF, so its position has not changed
        let more = entry(&format!("{ns} "), "video/mp4", "MotionPhoto", length, 0);
        text.insert_str(at, &more);
    }
    Ok(text.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const GAIN: &str = r#"<?xpacket begin="" id="x"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:c="http://ns.google.com/photos/1.0/container/" xmlns:i="http://ns.google.com/photos/1.0/container/item/" xmlns:hdrgm="http://ns.adobe.com/hdr-gain-map/1.0/" hdrgm:Version="1.0"><c:Directory><rdf:Seq><rdf:li rdf:parseType="Resource"><c:Item i:Semantic="Primary" i:Mime="image/jpeg"/></rdf:li><rdf:li rdf:parseType="Resource"><c:Item i:Semantic="GainMap" i:Mime="image/jpeg" i:Length="77"/></rdf:li></rdf:Seq></c:Directory></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#;

    #[test]
    fn new_packet_round_trip() {
        let a = mark(None, "image/heic", 8, Some(1234), 99).unwrap();
        assert_eq!(
            read(&a).unwrap(),
            Motion {
                marked: true,
                still_us: Some(1234),
                length: Some(99)
            }
        );
        let b = strip(&a).unwrap().unwrap();
        assert_eq!(read(&b).unwrap(), Motion::default());
        assert!(!String::from_utf8(b).unwrap().contains("Directory"));
    }

    #[test]
    fn gain_map_directory_survives_both_ways() {
        let a = mark(Some(GAIN.as_bytes()), "image/jpeg", 0, None, 500).unwrap();
        let t = String::from_utf8(a.clone()).unwrap();
        assert_eq!(t.matches("Directory>").count(), 2);
        assert!(t.contains("GainMap") && t.contains("hdrgm:Version=\"1.0\""));
        assert_eq!(read(&a).unwrap().length, Some(500));
        assert_eq!(read(&a).unwrap().still_us, None);
        let b = String::from_utf8(strip(&a).unwrap().unwrap()).unwrap();
        assert!(b.contains("GainMap") && !b.contains("GCamera:MotionPhoto"));
        assert!(!b.contains("\"MotionPhoto\""));
    }

    #[test]
    fn element_form_and_other_prefixes() {
        let t = format!(
            "<r:RDF xmlns:r='{RDF}'><r:Description xmlns:q='{CAMERA}'><q:MotionPhoto>1</q:MotionPhoto><q:MotionPhotoPresentationTimestampUs> 7 </q:MotionPhotoPresentationTimestampUs><q:Other>5</q:Other></r:Description></r:RDF>"
        );
        let m = read(t.as_bytes()).unwrap();
        assert!(m.marked && m.still_us == Some(7));
        let s = String::from_utf8(strip(t.as_bytes()).unwrap().unwrap()).unwrap();
        assert!(!s.contains("MotionPhoto") && s.contains("<q:Other>5</q:Other>"));
        assert_eq!(strip(s.as_bytes()).unwrap(), None);
        let e = format!("<r:RDF xmlns:r='{RDF}'/>");
        assert!(
            read(&mark(Some(e.as_bytes()), "image/heic", 8, None, 1).unwrap())
                .unwrap()
                .marked
        );
    }

    #[test]
    fn content_comparison() {
        let same = |a: &[u8], b: &[u8]| same_content(Some(a), Some(b)).unwrap();
        let g = GAIN.as_bytes();
        let m = mark(Some(g), "image/jpeg", 0, Some(5), 500).unwrap();
        assert!(same(g, &m) && same(&strip(&m).unwrap().unwrap(), g));
        assert!(same_content(None, Some(&mark(None, "image/heic", 8, None, 1).unwrap())).unwrap());
        assert!(!same_content(None, Some(&m)).unwrap());
        assert!(!same_content(Some(g), None).unwrap());
        let bare = strip(&mark(None, "image/heic", 8, None, 1).unwrap())
            .unwrap()
            .unwrap();
        assert!(!same(&bare, b"") && !same(&bare, b" "));
        assert!(!same(g, GAIN.replace("1.0\"><c", "1.1\"><c").as_bytes()));
        let bag = |t: &str| {
            format!(
                "<r:RDF xmlns:r='{RDF}'><r:Description xmlns:d='d'><d:s><r:Bag><r:li>{t}</r:li></r:Bag></d:s></r:Description></r:RDF>"
            )
        };
        assert!(!same(bag("a").as_bytes(), bag("b").as_bytes()));
        // a directory that lists only the main picture is replaced by ours
        let only = GAIN.replace("GainMap", "Primary");
        assert!(same(
            only.as_bytes(),
            &mark(Some(only.as_bytes()), "image/jpeg", 0, None, 1).unwrap()
        ));
    }

    #[test]
    fn broken_xml_is_reported() {
        for t in ["<a", "<a><b></a>", "<a b=c>", "</a>", "\u{0}<"] {
            assert!(read(t.as_bytes()).is_err(), "{t}");
        }
    }
}
