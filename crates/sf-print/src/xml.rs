//! Just enough XML for the 3MF files Norse ParaCAD writes and reads back: escaping text, and a small
//! reader that walks start tags (with their attributes), end tags and the text between them.
//! No DTDs, no CDATA, no namespaces resolved (names are kept as written, `prefix:name`).

/// Text made safe for an attribute value or element content.
pub fn escape(text: &str) -> String {
    let mut s = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => s.push_str("&amp;"),
            '<' => s.push_str("&lt;"),
            '>' => s.push_str("&gt;"),
            '"' => s.push_str("&quot;"),
            '\'' => s.push_str("&apos;"),
            c if (c as u32) < 0x20 && c != '\n' && c != '\t' && c != '\r' => {}
            c => s.push(c),
        }
    }
    s
}

/// The text with the five named entities and numeric character references read.
pub fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let Some(end) = rest.find(';') else {
            out.push_str(rest);
            return out;
        };
        let name = &rest[1..end];
        let c = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            n if n.starts_with("#x") || n.starts_with("#X") => u32::from_str_radix(&n[2..], 16)
                .ok()
                .and_then(char::from_u32),
            n if n.starts_with('#') => n[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match c {
            Some(c) => out.push(c),
            None => out.push_str(&rest[..=end]),
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    out
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    Start {
        name: String,
        attrs: Vec<(String, String)>,
        /// `<x/>`: there is no end tag.
        empty: bool,
    },
    End {
        name: String,
    },
    Text(String),
}

impl Event {
    /// An attribute of a start tag.
    pub fn attr(&self, key: &str) -> Option<&str> {
        match self {
            Event::Start { attrs, .. } => attrs
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.as_str()),
            _ => None,
        }
    }
}

/// The local part of a name (`m:base` is `base`).
pub fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Read a document into events. Text that is only white space is left out.
pub fn events(xml: &str) -> Result<Vec<Event>, String> {
    let mut out = Vec::new();
    let mut rest = xml;
    while !rest.is_empty() {
        let Some(lt) = rest.find('<') else {
            push_text(&mut out, rest);
            break;
        };
        push_text(&mut out, &rest[..lt]);
        rest = &rest[lt..];
        if let Some(r) = rest.strip_prefix("<?") {
            let end = r.find("?>").ok_or("an unclosed <? ... ?>")?;
            rest = &r[end + 2..];
            continue;
        }
        if let Some(r) = rest.strip_prefix("<!--") {
            let end = r.find("-->").ok_or("an unclosed comment")?;
            rest = &r[end + 3..];
            continue;
        }
        if rest.starts_with("<!") {
            return Err("DTDs and CDATA are not read".to_owned());
        }
        let gt = tag_end(rest).ok_or("a tag without >")?;
        let inner = &rest[1..gt];
        rest = &rest[gt + 1..];
        if let Some(name) = inner.strip_prefix('/') {
            out.push(Event::End {
                name: name.trim().to_owned(),
            });
            continue;
        }
        let (inner, empty) = match inner.strip_suffix('/') {
            Some(i) => (i, true),
            None => (inner, false),
        };
        let inner = inner.trim();
        let name_end = inner.find(char::is_whitespace).unwrap_or(inner.len());
        let name = inner[..name_end].to_owned();
        if name.is_empty() {
            return Err("a tag without a name".to_owned());
        }
        let attrs = attributes(&inner[name_end..])?;
        out.push(Event::Start { name, attrs, empty });
    }
    Ok(out)
}

/// The `>` that ends the tag at the start of `s`, not one inside a quoted value.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if c == q => quote = None,
            (None, '>') => return Some(i),
            _ => {}
        }
    }
    None
}

fn attributes(mut s: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    loop {
        s = s.trim_start();
        if s.is_empty() {
            return Ok(out);
        }
        let eq = s
            .find('=')
            .ok_or_else(|| format!("an attribute without a value: {s}"))?;
        let key = s[..eq].trim().to_owned();
        let r = s[eq + 1..].trim_start();
        let q = r.chars().next().ok_or("an attribute value is missing")?;
        if q != '"' && q != '\'' {
            return Err(format!("the value of `{key}` is not quoted"));
        }
        let end = r[1..].find(q).ok_or("an unclosed attribute value")?;
        out.push((key, unescape(&r[1..1 + end])));
        s = &r[end + 2..];
    }
}

fn push_text(out: &mut Vec<Event>, t: &str) {
    if !t.trim().is_empty() {
        out.push(Event::Text(unescape(t)));
    }
}
