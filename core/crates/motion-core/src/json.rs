//! Just enough JSON: writing for the command line and the C interface, and one question about Samsung's records.
use crate::error::Error;
use crate::files::Saved;
use crate::inspect::{Info, Kind, Quick, Span, VideoInfo};
use crate::notice::{Notice, Report};

pub fn string(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                o.push_str(&format!("\\u{:04x}", c as u32));
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn text(s: Option<&str>) -> String {
    s.map_or("null".into(), string)
}

pub fn number(n: Option<u64>) -> String {
    n.map_or("null".into(), |n| n.to_string())
}

pub fn error(e: &Error) -> String {
    format!(
        "{{\"code\":{},\"message\":{}}}",
        string(e.code()),
        string(&e.to_string())
    )
}

fn span(s: Option<Span>) -> String {
    s.map_or("null".into(), |s| {
        format!("{{\"offset\":{},\"length\":{}}}", s.offset, s.length)
    })
}

impl Info {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"kind\":{},\"container\":{},\"make\":{},\"model\":{},\"video\":{},\"still_time_us\":{},\"content_id\":{},\"issue\":{}}}",
            string(self.kind.name()),
            string(self.container.name()),
            text(self.make.as_deref()),
            text(self.model.as_deref()),
            span(self.video),
            number(self.still_time_us),
            text(self.content_id.as_deref()),
            self.issue.as_ref().map_or("null".into(), error)
        )
    }
}

impl Quick {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"kind\":{},\"video\":{}}}",
            text(self.kind.map(Kind::name)),
            span(self.video)
        )
    }
}

impl VideoInfo {
    pub fn to_json(&self) -> String {
        format!(
            "{{\"duration_us\":{},\"still_time_us\":{},\"content_id\":{}}}",
            self.duration_us,
            number(self.still_time_us),
            text(self.content_id.as_deref())
        )
    }
}

fn notices(list: &[Notice]) -> String {
    let one = |n: &Notice| {
        format!(
            "{{\"code\":{},\"detail\":{},\"important\":{}}}",
            string(n.code),
            string(&n.detail),
            n.important
        )
    };
    format!("[{}]", list.iter().map(one).collect::<Vec<_>>().join(","))
}

impl Report {
    /// `"keep_original":…,"dropped":[…],"hints":[…]`, without braces.
    pub fn json_fields(&self) -> String {
        format!(
            "\"keep_original\":{},\"dropped\":{},\"hints\":{}",
            !self.lossless_enough(),
            notices(&self.dropped),
            notices(&self.hints)
        )
    }
}

impl Saved {
    pub fn json_fields(&self) -> String {
        format!(
            "\"result\":{},\"content_id\":{},\"still_time_us\":{},{}",
            string(self.outcome.name()),
            text(self.content_id.as_deref()),
            number(self.still_time_us),
            self.report.json_fields()
        )
    }
}

/// Is `data` one well-formed JSON object with `key` set to `true`, once, and no fields besides `known`?
/// Anything doubtful is a no.
pub(crate) fn only_says(data: &[u8], key: &str, known: &[&str]) -> bool {
    let Ok(text) = std::str::from_utf8(data) else {
        return false;
    };
    let mut p = Parser {
        rest: text,
        depth: 0,
    };
    let mut found = Vec::new();
    p.space();
    let object = p.rest.starts_with('{');
    let read = p.value(&mut |k, v| {
        if k == key {
            found.push(v == "true");
        } else if !known.contains(&k) {
            found.push(false);
        }
    });
    p.space();
    object && read.is_some() && p.rest.is_empty() && found == [true]
}

struct Parser<'a> {
    rest: &'a str,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn space(&mut self) {
        self.rest = self.rest.trim_start_matches([' ', '\t', '\r', '\n']);
    }
    fn eat(&mut self, c: char) -> Option<()> {
        self.space();
        self.rest = self.rest.strip_prefix(c)?;
        Some(())
    }
    /// A string without its quotes, escapes left as they are.
    fn string(&mut self) -> Option<&'a str> {
        self.eat('"')?;
        let mut escaped = false;
        for (i, c) in self.rest.char_indices() {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => {
                    let s = self.rest.get(..i)?;
                    self.rest = self.rest.get(i + 1..)?;
                    return Some(s);
                }
                c if (c as u32) < 0x20 => return None,
                _ => {}
            }
        }
        None
    }
    /// Skip one value; `field` hears about the fields of the outermost object.
    fn value(&mut self, field: &mut dyn FnMut(&'a str, &'a str)) -> Option<()> {
        self.space();
        let object = self.rest.starts_with('{');
        if !object && !self.rest.starts_with('[') {
            if self.rest.starts_with('"') {
                return self.string().map(|_| ());
            }
            let end = self
                .rest
                .find(|c: char| !(c.is_ascii_alphanumeric() || "+-.".contains(c)));
            let (word, rest) = self.rest.split_at_checked(end.unwrap_or(self.rest.len()))?;
            let number = word.starts_with(|c: char| c == '-' || c.is_ascii_digit())
                && word.parse::<f64>().is_ok();
            self.rest = rest;
            return (number || matches!(word, "true" | "false" | "null")).then_some(());
        }
        let close = if object { '}' } else { ']' };
        self.rest = self.rest.get(1..)?;
        self.depth += 1;
        if self.depth > 32 {
            return None;
        }
        self.space();
        if !self.rest.starts_with(close) {
            loop {
                let mut key = "";
                if object {
                    key = self.string()?;
                    self.eat(':')?;
                }
                self.space();
                let before = self.rest;
                self.value(field)?;
                if object && self.depth == 1 {
                    field(key, before.get(..before.len() - self.rest.len())?);
                }
                if self.eat(',').is_none() {
                    break;
                }
            }
        }
        self.depth -= 1;
        self.eat(close)
    }
}

#[cfg(test)]
mod tests {
    use super::only_says;
    #[test]
    fn only_a_clear_yes_counts() {
        let f = |t: &str| only_says(t.as_bytes(), "k", &["p", "n", "a"]);
        for t in [
            r#"{"k":true}"#,
            r#" { "p":"\/a\"}\\", "k" : true , "n":[1,-2.5e3,{"k":false},null,[]] } "#,
        ] {
            assert!(f(t), "{t}");
        }
        for t in [
            "",
            "{}",
            r#"{"k":false}"#,
            r#"{"k":"true"}"#,
            r#"{"k":1}"#,
            r#"{"K":true}"#,
            r#"{"a":{"k":true}}"#,
            r#"[{"k":true}]"#,
            r#"{"p":"\"k\":true"}"#,
            r#"{"k":true"#,
            r#"{"k":true,}"#,
            r#"{"k":true} x"#,
            r#"{"k":true,"k":false}"#,
            r#"{"k":true,"a":wrong}"#,
            r#"{"k":true,"other":1}"#,
            r#"{"k":true,"\u006b":false}"#,
            r#"{"k":true,"a":"open}"#,
        ] {
            assert!(!f(t), "{t}");
        }
        assert!(!only_says(b"{\"k\":true,\"a\":\"\xff\"}", "k", &["a"]));
        assert!(!f(&format!(
            "{{\"k\":true,\"a\":{}{}}}",
            "[".repeat(9999),
            "]".repeat(9999)
        )));
    }
}
