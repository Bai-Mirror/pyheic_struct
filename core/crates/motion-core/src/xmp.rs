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
    type Fact = (String, String, String);
    // what the packet says, and separately the entries of its container directory, which may have moved
    let read = |x: Option<&[u8]>| -> Result<(Vec<Fact>, Vec<Vec<Fact>>)> {
        let Some(x) = x else {
            return Ok(Default::default());
        };
        let clean = strip_from(&Doc::parse(x)?, true)?;
        let doc = Doc::parse(clean.as_deref().unwrap_or(x))?;
        let mut parents: HashSet<usize> = HashSet::new();
        parents.extend(doc.list.iter().filter_map(|e| e.parent));
        let (mut out, mut entries) = (Vec::new(), Vec::new());
        if !(0..doc.list.len()).any(|i| doc.is(i, RDF, "RDF")) {
            // an emptied packet is not the same as one that says nothing
            out.push(("".into(), "no RDF".into(), "".into()));
        }
        let mut inside: HashSet<usize> = HashSet::new();
        for (i, e) in doc.list.iter().enumerate() {
            let (ns, name) = doc.resolve(i, &e.name);
            let listed = e.parent.is_some_and(|p| inside.contains(&p));
            if listed || (ns, name) == (CONTAINER, "Directory") {
                inside.insert(i);
            }
            if listed && (ns, name) == (RDF, "li") {
                entries.push(Vec::new());
            }
            let mut said = Vec::new();
            let text = match &e.inner {
                Some(r) if !parents.contains(&i) => doc.s(r).trim(),
                _ => "",
            };
            // the scaffolding around our own block is empty and says nothing
            let frame = matches!(ns, RDF | CONTAINER) && text.is_empty();
            if !frame && ns != "adobe:ns:meta/" {
                said.push((ns.to_string(), name.to_string(), text.to_string()));
            }
            for a in &e.attrs {
                if doc.s(&a.name).starts_with("xmlns") {
                    continue;
                }
                let (ns, name) = doc.resolve(i, &a.name);
                let value = doc.s(&a.value).trim();
                let frame = ns == RDF
                    && (name == "about" && value.is_empty() || listed && name == "parseType");
                if !frame {
                    said.push((ns.to_string(), name.to_string(), value.to_string()));
                }
            }
            match entries.last_mut() {
                Some(entry) if listed => {
                    for f in &mut said {
                        f.2 = f.2.replace("&quot;", "\"");
                    }
                    entry.extend(said);
                    entry.sort();
                }
                _ => out.extend(said),
            }
        }
        Ok((out, entries))
    };
    Ok(read(a)? == read(b)?)
}

/// Does Android's media library take a photo with this packet for a motion photo? This repeats what
/// `SpecialFormatDetector` in Android's MediaProvider does (as does media3). It is not a real XMP reader: it
/// - compares tags as they are written, prefix included, and wants `x:xmpmeta` outermost;
/// - gives up at the first `rdf:Description` that does not carry the marker, and only looks at attributes;
/// - then wants `Container:Directory` with `Container:Item`s that have `Item:Mime` and `Item:Semantic`.
pub(crate) fn android_accepts(data: &[u8]) -> bool {
    let Ok(doc) = Doc::parse(data) else {
        return false;
    };
    let attr = |e: &Element, names: &[&str]| -> Option<&str> {
        let find = |n: &&str| e.attrs.iter().find(|a| doc.s(&a.name) == *n);
        names.iter().find_map(find).map(|a| doc.s(&a.value))
    };
    let named = |e: &Element, name: &str| doc.s(&e.name) == name;
    if doc.list.first().is_none_or(|e| !named(e, "x:xmpmeta")) {
        return false;
    }
    let mut skip = 0;
    for (i, e) in doc.list.iter().enumerate().skip(1) {
        if e.all.start < skip {
            continue;
        }
        if named(e, "rdf:Description") {
            let flag = [
                "Camera:MotionPhoto",
                "GCamera:MotionPhoto",
                "Camera:MicroVideo",
                "GCamera:MicroVideo",
            ];
            if attr(e, &flag) != Some("1") {
                return false;
            }
        } else if named(e, "Container:Directory") {
            let (mut photo, mut clip) = (false, false);
            for item in doc.list.iter().skip(i + 1) {
                if item.all.start >= e.all.end {
                    break;
                }
                if !named(item, "Container:Item") {
                    continue;
                }
                let Some(meaning) = attr(item, &["Item:Semantic"]) else {
                    break;
                };
                if attr(item, &["Item:Mime"]).is_none() {
                    break;
                }
                photo |= meaning == "Primary";
                if meaning == "MotionPhoto" {
                    let n = attr(item, &["Item:Length"]).and_then(|n| n.parse::<i32>().ok());
                    clip = n.is_some_and(|n| n > 0);
                }
                if photo && clip {
                    return true;
                }
            }
            skip = e.all.end;
        }
    }
    false
}

impl Doc<'_> {
    fn children(&self, el: usize) -> Vec<usize> {
        let of = |e: &Element| e.parent == Some(el);
        let list = self.list.iter().enumerate().skip(el + 1);
        // children lie inside their parent, and the list is in the order of the text
        let end = self.list.get(el).map_or(0, |e| e.all.end);
        list.take_while(|(_, e)| e.all.start < end)
            .filter(|(_, e)| of(e))
            .map(|(i, _)| i)
            .collect()
    }

    /// The child elements, if there is nothing else between them (text, comments).
    fn only_children(&self, el: usize) -> Option<Vec<usize>> {
        let e = self.list.get(el)?;
        let Some(inner) = &e.inner else {
            return Some(Vec::new());
        };
        let list = self.children(el);
        let mut p = inner.start;
        for i in &list {
            let c = &self.list.get(*i)?.all;
            if !self.s(&(p..c.start)).trim().is_empty() {
                return None;
            }
            p = c.end;
        }
        self.s(&(p..inner.end)).trim().is_empty().then_some(list)
    }

    /// Attributes other than name space declarations, resolved.
    fn facts(&self, el: usize) -> Vec<(&str, &str, &str)> {
        let attrs = self.list.get(el).map_or(&[][..], |e| &e.attrs);
        let real = |a: &&Attr| !self.s(&a.name).starts_with("xmlns");
        attrs
            .iter()
            .filter(real)
            .map(|a| {
                let (ns, name) = self.resolve(el, &a.name);
                (ns, name, self.s(&a.value))
            })
            .collect()
    }

    /// The list elements of a directory, if it has the usual shape and can be moved.
    fn entries(&self, dir: usize) -> Option<Vec<usize>> {
        let bare = |i: usize| {
            self.facts(i)
                .iter()
                .all(|f| (f.0, f.1) == (RDF, "parseType"))
        };
        let [seq] = self.only_children(dir)?[..] else {
            return None;
        };
        let list = self.only_children(seq)?;
        let good = bare(dir)
            && self.is(seq, RDF, "Seq")
            && self.facts(seq).is_empty()
            && list.iter().all(|i| self.is(*i, RDF, "li"));
        good.then_some(list)
    }

    /// One entry in the only form every reader knows: values as attributes, prefixes `Container` and `Item`.
    /// An entry that says more than that is copied as it is, with the name spaces it relies on.
    fn entry(&self, li: usize) -> String {
        self.plain_entry(li).unwrap_or_else(|| self.copied(li))
    }

    fn plain_entry(&self, li: usize) -> Option<String> {
        let frame = |f: &(&str, &str, &str)| (f.0, f.1) == (RDF, "parseType");
        let [item] = self.only_children(li)?[..] else {
            return None;
        };
        if !self.is(item, CONTAINER, "Item") || !self.facts(li).iter().all(frame) {
            return None;
        }
        let mut out = String::from("<rdf:li rdf:parseType=\"Resource\"><Container:Item");
        let mut add = |ns: &str, name: &str, value: &str| {
            out += &format!(" Item:{name}=\"{}\"", value.replace('"', "&quot;"));
            (ns == ITEM).then_some(())
        };
        for f in self.facts(item).iter().filter(|f| !frame(f)) {
            add(f.0, f.1, f.2)?;
        }
        for c in self.only_children(item)? {
            let e = self.list.get(c)?;
            let (ns, name) = self.resolve(c, &e.name);
            let value = e.inner.as_ref().map_or("", |r| self.s(r)).trim();
            if value.contains('<') || !self.facts(c).is_empty() {
                return None;
            }
            add(ns, name, value)?;
        }
        Some(out + "/></rdf:li>")
    }

    fn copied(&self, el: usize) -> String {
        let Some(e) = self.list.get(el) else {
            return String::new();
        };
        let mut known: HashSet<&str> = HashSet::new();
        known.extend(e.attrs.iter().map(|a| self.s(&a.name)));
        let mut spaces = String::new();
        let mut at = e.parent;
        while let Some(p) = at.and_then(|i| self.list.get(i)) {
            for a in &p.attrs {
                let name = self.s(&a.name);
                if name.starts_with("xmlns") && known.insert(name) {
                    spaces += self.s(&a.all);
                }
            }
            at = p.parent;
        }
        let (head, tail) = (e.all.start..e.name.end, e.name.end..e.all.end);
        format!("{}{spaces}{}", self.s(&head), self.s(&tail))
    }
}

/// Mark a photo as a motion photo, keeping whatever the packet already said.
/// `length` counts from the start of the clip to the end of the file.
///
/// The marker has to satisfy [`android_accepts`]: it goes into a description of its own in front of all others,
/// together with the whole container directory. A directory that was there (HDR gain map) moves with it.
pub(crate) fn mark(
    data: Option<&[u8]>,
    mime: &str,
    padding: u32,
    still_us: Option<u64>,
    length: u64,
) -> Result<Vec<u8>> {
    const EMPTY: &[u8] = b"<?xpacket begin=\"\xef\xbb\xbf\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?><x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"></rdf:RDF></x:xmpmeta><?xpacket end=\"w\"?>";
    const META: &str = "adobe:ns:meta/";
    let data = data.unwrap_or(EMPTY);
    let clean = strip(data)?;
    let doc = Doc::parse(clean.as_deref().unwrap_or(data))?;
    let entry = |mime: &str, meaning: &str, len: u64, pad: u32| {
        format!(
            "<rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Mime=\"{mime}\" Item:Semantic=\"{meaning}\" Item:Length=\"{len}\" Item:Padding=\"{pad}\"/></rdf:li>"
        )
    };
    let clip = entry("video/mp4", "MotionPhoto", length, 0);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    let mut list = String::new();

    // Two directories would contradict each other, so there must be one in the end. Directories that list
    // nothing but the main picture only count if there is no other.
    let old = doc.directory();
    let rich = old.iter().filter(|o| o.2 != "Primary");
    let rich: HashSet<usize> = rich.map(|o| o.0).collect();
    let mut dirs: Vec<usize> = old.iter().map(|o| o.0).collect();
    dirs.dedup();
    let moved: Option<Vec<_>> = dirs.iter().map(|d| doc.entries(*d)).collect();
    let mut stays = None;
    match moved {
        Some(entries) => {
            for (d, lis) in dirs.iter().zip(entries) {
                if rich.is_empty() || rich.contains(d) {
                    lis.iter().for_each(|li| list += &doc.entry(*li));
                }
                edits.extend(doc.list.get(*d).map(|e| (e.all.clone(), String::new())));
            }
        }
        // An unusual shape stays where it is and gets the clip added. Google Photos understands that.
        None => {
            let last = old.last().and_then(|d| doc.list.get(d.1));
            stays = last.map(|li| li.all.end);
        }
    }
    if !old.iter().any(|o| o.2 == "Primary") {
        list.insert_str(0, &entry(mime, "Primary", 0, padding));
    }
    let list = match stays {
        Some(_) => String::new(),
        None => {
            format!("<Container:Directory><rdf:Seq>{list}{clip}</rdf:Seq></Container:Directory>")
        }
    };
    let spaces =
        format!("xmlns:rdf=\"{RDF}\" xmlns:Container=\"{CONTAINER}\" xmlns:Item=\"{ITEM}\"");
    if let Some(at) = stays {
        edits.push((
            at..at,
            clip.replacen("<rdf:li", &format!("<rdf:li {spaces}"), 1),
        ));
    }
    let time = still_us.map_or("-1".to_string(), |t| t.to_string());
    let block = format!(
        "<rdf:Description rdf:about=\"\" {spaces} xmlns:GCamera=\"{CAMERA}\" GCamera:MotionPhoto=\"1\" GCamera:MotionPhotoVersion=\"1\" GCamera:MotionPhotoPresentationTimestampUs=\"{time}\">{list}</rdf:Description>"
    );
    let rdf = (0..doc.list.len())
        .find(|i| doc.is(*i, RDF, "RDF"))
        .ok_or(BAD)?;
    let root = doc.list.get(rdf).ok_or(BAD)?;
    match &root.inner {
        Some(r) => edits.push((r.start..r.start, block)),
        None => {
            let name = doc.s(&root.name);
            let end = root.all.end;
            edits.push((end - 2..end, format!(">{block}</{name}>")));
        }
    }

    // the wrapper is optional in XMP, and may have any prefix
    match root.parent.and_then(|p| Some((p, doc.list.get(p)?))) {
        None => {
            let (start, end) = (root.all.start, root.all.end);
            edits.push((start..start, format!("<x:xmpmeta xmlns:x=\"{META}\">")));
            edits.push((end..end, "</x:xmpmeta>".into()));
        }
        Some((p, w)) if doc.is(p, META, "xmpmeta") && doc.s(&w.name) != "x:xmpmeta" => {
            let taken = w.attrs.iter().any(|a| doc.s(&a.name) == "xmlns:x");
            if let (false, Some(inner)) = (taken, &w.inner) {
                edits.push((w.name.clone(), format!("x:xmpmeta xmlns:x=\"{META}\"")));
                edits.push((inner.end..w.all.end, "</x:xmpmeta>".into()));
            }
        }
        Some(_) => {}
    }
    Ok(replace(doc.text, edits).into_bytes())
}

/// Apply edits that do not overlap. Edits at the same place keep their order.
fn replace(text: &str, mut edits: Vec<(Range<usize>, String)>) -> String {
    edits.sort_by_key(|e| (e.0.start, e.0.end));
    let (mut out, mut p) = (String::with_capacity(text.len() + 1024), 0);
    for (r, new) in edits {
        out.push_str(text.get(p..r.start).unwrap_or(""));
        out.push_str(&new);
        p = p.max(r.end);
    }
    out.push_str(text.get(p..).unwrap_or(""));
    out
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

    /// Packets as different programs write them: (name, packet).
    fn packets() -> Vec<(&'static str, String)> {
        let rdf = |inner: &str| format!("<rdf:RDF xmlns:rdf=\"{RDF}\">{inner}</rdf:RDF>");
        let wrap = |inner: &str| {
            format!(
                "<?xpacket begin=\"\u{feff}\" id=\"x\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"T &amp; k\">\n {}\n</x:xmpmeta>\n   \n<?xpacket end=\"w\"?>",
                rdf(inner)
            )
        };
        let attrs = "<rdf:Description rdf:about=\"\" xmlns:xmp=\"http://ns.adobe.com/xap/1.0/\" xmp:Rating=\"5\" xmp:Label='a \"b\"'/>";
        let elements = "<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><!-- note --><dc:subject><rdf:Bag><rdf:li>sea &lt; sun</rdf:li><rdf:li>\u{65e5}\u{843d}</rdf:li></rdf:Bag></dc:subject></rdf:Description>";
        let google = "<rdf:Description rdf:about=\"\" xmlns:GCamera=\"http://ns.google.com/photos/1.0/camera/\" GCamera:MotionPhoto=\"0\" GCamera:MicroVideo=\"1\" GCamera:MicroVideoOffset=\"77\" GCamera:PortraitVersion=\"3\"/>";
        let spaces = format!("xmlns:Container=\"{CONTAINER}\" xmlns:Item=\"{ITEM}\"");
        let li = |x: &str| format!("<rdf:li rdf:parseType=\"Resource\">{x}</rdf:li>");
        let photo = "<Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\"/>";
        let gain = "<Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"GainMap\" Item:Length=\"4321\"/>";
        let clip = "<Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"9\"/>";
        let dir = |list: &[&str]| {
            let list: String = list.iter().map(|x| li(x)).collect();
            format!(
                "<rdf:Description rdf:about=\"\" {spaces} xmlns:hdrgm=\"http://ns.adobe.com/hdr-gain-map/1.0/\" hdrgm:Version=\"1.0\">\n<Container:Directory>\n <rdf:Seq>{list}</rdf:Seq>\n</Container:Directory></rdf:Description>"
            )
        };
        let long = |m: &str, n: &str| {
            format!(
                "<Container:Item rdf:parseType=\"Resource\"><Item:Mime>image/jpeg</Item:Mime><Item:Semantic>{m}</Item:Semantic><Item:Length>{n}</Item:Length></Container:Item>"
            )
        };
        let hdr = dir(&[photo, gain]);
        vec![
            ("attributes", wrap(attrs)),
            ("elements", wrap(elements)),
            (
                "several descriptions",
                wrap(&[attrs, elements, google].concat()),
            ),
            ("empty", wrap("")),
            (
                "closed RDF",
                format!(
                    "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF xmlns:rdf=\"{RDF}\"/></x:xmpmeta>"
                ),
            ),
            (
                "old marker",
                wrap(&[elements, google, &dir(&[photo, clip])].concat()),
            ),
            ("gain map", wrap(&hdr)),
            (
                "gain map last, old clip",
                wrap(&[attrs, &dir(&[photo, gain, clip]), elements].concat()),
            ),
            (
                "gain map as elements",
                wrap(
                    &[
                        attrs,
                        &dir(&[&long("Primary", "0"), &long("GainMap", "4321")]),
                    ]
                    .concat(),
                ),
            ),
            (
                "other prefixes",
                wrap(&hdr)
                    .replace("Container:", "GContainer:")
                    .replace("xmlns:Container", "xmlns:GContainer")
                    .replace("Item:", "It:")
                    .replace("xmlns:Item", "xmlns:It")
                    .replace("GContainer:It:", "GContainer:Item "),
            ),
            (
                "entry that says more",
                wrap(&dir(&[
                    photo,
                    "<Container:Item xmlns:o=\"other\" Item:Mime=\"image/jpeg\" Item:Semantic=\"GainMap\" Item:Length=\"4321\" o:Extra=\"kept\"/>",
                ])),
            ),
            (
                "two directories",
                wrap(&[dir(&[photo]), hdr.clone()].concat()),
            ),
            ("no wrapper", rdf(attrs)),
            (
                "wrapper with another prefix",
                wrap(attrs)
                    .replace("x:xmp", "adobe:xmp")
                    .replace("xmlns:x=", "xmlns:adobe="),
            ),
            (
                "extended",
                wrap(
                    "<rdf:Description rdf:about=\"\" xmlns:xmpNote=\"http://ns.adobe.com/xmp/note/\" xmpNote:HasExtendedXMP=\"0123456789ABCDEF0123456789ABCDEF\"/>",
                ),
            ),
        ]
    }

    #[test]
    fn android_sees_the_marker_in_every_kind_of_packet() {
        for (name, p) in packets() {
            let m = mark(Some(p.as_bytes()), "image/jpeg", 0, Some(7), 500).unwrap();
            let t = String::from_utf8(m.clone()).unwrap();
            assert!(android_accepts(&m), "{name}: {t}");
            assert!(
                !android_accepts(p.as_bytes()) || p.contains("\"MotionPhoto\""),
                "{name}"
            );
            let want = Motion {
                marked: true,
                still_us: Some(7),
                length: Some(500),
            };
            assert_eq!(read(&m).unwrap(), want, "{name}");
            // one directory: the main picture first, the clip last, a gain map in between
            let doc = Doc::parse(&m).unwrap();
            let dir = doc.directory();
            assert!(dir.iter().all(|d| d.0 == dir[0].0), "{name}");
            let list: Vec<_> = dir.iter().map(|d| (d.2, d.3)).collect();
            let hdr = p.contains("GainMap");
            assert_eq!(
                (list[0].0, *list.last().unwrap()),
                ("Primary", ("MotionPhoto", Some(500))),
                "{name}"
            );
            assert_eq!(list.len(), 2 + usize::from(hdr), "{name}");
            assert!(!hdr || list[1] == ("GainMap", Some(4321)), "{name}");
            // nothing is lost, neither now nor on the way back
            assert!(
                same_content(Some(p.as_bytes()), Some(&m)).unwrap(),
                "{name}: {t}"
            );
            let back = strip(&m).unwrap().unwrap();
            assert!(
                same_content(Some(p.as_bytes()), Some(&back)).unwrap(),
                "{name}"
            );
            // marking again replaces the marker
            let again = mark(Some(&m), "image/jpeg", 0, Some(7), 500).unwrap();
            assert!(
                android_accepts(&again) && read(&again).unwrap() == want,
                "{name}"
            );
            // descriptions that have nothing to do with it keep every byte
            for part in [
                "xmp:Rating=\"5\" xmp:Label='a \"b\"'/>",
                "<!-- note --><dc:subject><rdf:Bag><rdf:li>sea &lt; sun</rdf:li><rdf:li>\u{65e5}\u{843d}</rdf:li></rdf:Bag></dc:subject>",
                "GCamera:PortraitVersion=\"3\"",
                "hdrgm:Version=\"1.0\"",
                "o:Extra=\"kept\"",
                "x:xmptk=\"T &amp; k\"",
                "xmpNote:HasExtendedXMP=\"0123456789ABCDEF0123456789ABCDEF\"",
            ] {
                assert_eq!(
                    p.matches(part).count(),
                    t.matches(part).count(),
                    "{name}: {part}"
                );
            }
        }
    }

    #[test]
    fn lost_or_changed_entries_are_noticed() {
        for (name, p) in packets().into_iter().filter(|p| p.1.contains("GainMap")) {
            let m = mark(Some(p.as_bytes()), "image/jpeg", 0, None, 500).unwrap();
            let t = String::from_utf8(m).unwrap();
            for (a, b) in [
                ("4321", "4320"),
                ("GainMap", "Gainmap"),
                ("hdrgm:Version=\"1.0\"", ""),
            ] {
                let bad = t.replace(a, b);
                assert!(
                    !same_content(Some(p.as_bytes()), Some(bad.as_bytes())).unwrap(),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn android_rules_as_in_its_source() {
        let (_, p) = packets().remove(0);
        let m = mark(Some(p.as_bytes()), "image/heic", 8, None, 500).unwrap();
        let m = String::from_utf8(m).unwrap();
        for (a, b) in [
            ("GCamera:MotionPhoto=\"1\"", "GCamera:MotionPhoto=\"0\""),
            ("x:xmpmeta", "y:xmpmeta"),
            ("Item:Mime", "Item:Type"),
            ("Item:Length=\"500\"", "Item:Length=\"0\""),
            ("Container:Directory", "C:Directory"),
            (
                "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">",
                "<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\"><rdf:Description/>",
            ),
        ] {
            assert!(
                m.contains(a) && !android_accepts(m.replace(a, b).as_bytes()),
                "{a}"
            );
        }
    }

    #[test]
    fn a_directory_of_unusual_shape_stays_in_place() {
        let (_, p) = packets().into_iter().find(|p| p.0 == "gain map").unwrap();
        let p = p.replace("<rdf:Seq>", "<rdf:Seq><!-- odd -->");
        let m = mark(Some(p.as_bytes()), "image/jpeg", 0, None, 500).unwrap();
        assert!(!android_accepts(&m));
        assert_eq!(read(&m).unwrap().length, Some(500));
        assert!(same_content(Some(p.as_bytes()), Some(&m)).unwrap());
    }

    #[test]
    fn broken_xml_is_reported() {
        for t in ["<a", "<a><b></a>", "<a b=c>", "</a>", "\u{0}<"] {
            assert!(read(t.as_bytes()).is_err(), "{t}");
        }
    }
}
