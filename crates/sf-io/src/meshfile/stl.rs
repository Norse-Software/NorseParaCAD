//! STL: 80 bytes, a count and 50 bytes for each triangle; or text between `solid` and `endsolid`.

use super::{MAX_TRIANGLES, MeshFileError, Raw, Read3, damaged, too_many_triangles};

const HEAD: usize = 84;
const RECORD: usize = 50;

pub(super) fn read(bytes: &[u8]) -> Read3<Raw> {
    // the length decides before the first word: many binary files start with `solid` too
    let count = count_of(bytes);
    if count.is_some_and(|n| bytes.len() as u64 == HEAD as u64 + RECORD as u64 * u64::from(n)) {
        return binary(bytes, 0);
    }
    if looks_like_text(bytes) {
        return text(bytes);
    }
    let Some(n) = count else {
        return damaged(format!(
            "this is not an STL: it is {} bytes and does not start with `solid`, and a binary STL is at least {HEAD}",
            bytes.len()
        ));
    };
    let room = (bytes.len() - HEAD) / RECORD;
    let n = n as usize;
    if n > room {
        return damaged(format!(
            "the file is cut short or its header is wrong: the header says {n} triangles, and there are bytes for {room}"
        ));
    }
    if room > n {
        return damaged(format!(
            "the header is wrong: it says {n} triangles, and there are bytes for {room}"
        ));
    }
    // less than a triangle too many: some programs add a few bytes of their own
    binary(bytes, bytes.len() - HEAD - n * RECORD)
}

fn count_of(bytes: &[u8]) -> Option<u32> {
    let b = bytes.get(80..HEAD)?;
    Some(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn binary(bytes: &[u8], extra: usize) -> Read3<Raw> {
    let (records, _) = bytes[HEAD..].as_chunks::<RECORD>();
    if records.len() > MAX_TRIANGLES {
        return Err(too_many_triangles());
    }
    let mut out = Raw::default();
    out.points.reserve_exact(records.len() * 3);
    out.triangles.reserve_exact(records.len());
    for (i, r) in records.iter().enumerate() {
        // 12 bytes of normal, which is not used: the order of the corners says the same
        for corner in r[12..48].as_chunks::<12>().0 {
            let at = |k: usize| {
                f64::from(f32::from_le_bytes([
                    corner[k],
                    corner[k + 1],
                    corner[k + 2],
                    corner[k + 3],
                ]))
            };
            let p = [at(0), at(4), at(8)];
            if p.iter().any(|c| !c.is_finite()) {
                return damaged(format!(
                    "triangle {} has a corner that is not a number ({}, {}, {})",
                    i + 1,
                    p[0],
                    p[1],
                    p[2]
                ));
            }
            out.points.push(p);
        }
        let n = 3 * i as u32;
        out.triangles.push([n, n + 1, n + 2]);
    }
    if extra > 0 {
        out.warnings.push(format!(
            "{extra} byte(s) after the last triangle were not used."
        ));
    }
    Ok(out)
}

fn looks_like_text(bytes: &[u8]) -> bool {
    let start = bytes
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        .unwrap_or(bytes.len());
    let head = &bytes[start..bytes.len().min(start + 4096)];
    let has = |word: &[u8]| {
        head.windows(word.len())
            .any(|w| w.eq_ignore_ascii_case(word))
    };
    head.len() >= 5
        && head[..5].eq_ignore_ascii_case(b"solid")
        && !head.contains(&0)
        && (has(b"facet") || has(b"endsolid") || bytes.len() < HEAD)
}

/// The words of the text, with the line each is on.
struct Words<'a> {
    bytes: &'a [u8],
    at: usize,
    line: usize,
}

impl<'a> Words<'a> {
    fn next(&mut self) -> Option<&'a [u8]> {
        while let Some(b) = self.bytes.get(self.at) {
            if !b.is_ascii_whitespace() {
                break;
            }
            self.line += usize::from(*b == b'\n');
            self.at += 1;
        }
        let from = self.at;
        while self
            .bytes
            .get(self.at)
            .is_some_and(|b| !b.is_ascii_whitespace())
        {
            self.at += 1;
        }
        (self.at > from).then(|| &self.bytes[from..self.at])
    }

    fn rest_of_line(&mut self) -> &'a [u8] {
        let from = self.at;
        while self.bytes.get(self.at).is_some_and(|b| *b != b'\n') {
            self.at += 1;
        }
        &self.bytes[from..self.at]
    }

    fn cut_short<T>(&self) -> Read3<T> {
        damaged(format!(
            "the file is cut short: it ends on line {} inside a solid, without `endsolid`",
            self.line
        ))
    }

    fn expect(&mut self, words: &[&str]) -> Read3<()> {
        for want in words {
            match self.next() {
                None => return self.cut_short(),
                Some(w) if w.eq_ignore_ascii_case(want.as_bytes()) => {}
                Some(w) => {
                    return damaged(format!(
                        "line {}: `{}` where `{want}` should be",
                        self.line,
                        shown(w)
                    ));
                }
            }
        }
        Ok(())
    }

    fn number(&mut self) -> Read3<f64> {
        let Some(w) = self.next() else {
            return self.cut_short();
        };
        std::str::from_utf8(w)
            .ok()
            .and_then(|t| t.parse::<f64>().ok())
            .filter(|v| v.is_finite())
            .ok_or_else(|| {
                MeshFileError::Damaged(format!(
                    "line {}: `{}` is not a number that can be used",
                    self.line,
                    shown(w)
                ))
            })
    }
}

/// A word from the file for a message: short, and nothing that is not text.
pub(super) fn shown(word: &[u8]) -> String {
    let t: String = String::from_utf8_lossy(&word[..word.len().min(120)])
        .chars()
        .filter(|c| !c.is_control())
        .take(30)
        .collect();
    t
}

fn text(bytes: &[u8]) -> Read3<Raw> {
    let mut w = Words {
        bytes,
        at: 0,
        line: 1,
    };
    let mut out = Raw::default();
    while let Some(word) = w.next() {
        if !word.eq_ignore_ascii_case(b"solid") {
            return damaged(format!(
                "line {}: `{}` where `solid` should be",
                w.line,
                shown(word)
            ));
        }
        out.group(&String::from_utf8_lossy(w.rest_of_line()));
        loop {
            let Some(word) = w.next() else {
                return w.cut_short();
            };
            if word.eq_ignore_ascii_case(b"endsolid") {
                w.rest_of_line();
                break;
            }
            if !word.eq_ignore_ascii_case(b"facet") {
                return damaged(format!(
                    "line {}: `{}` where `facet` or `endsolid` should be",
                    w.line,
                    shown(word)
                ));
            }
            // the normal is not used (and some programs write `nan` for it)
            w.expect(&["normal"])?;
            for _ in 0..3 {
                if w.next().is_none() {
                    return w.cut_short();
                }
            }
            w.expect(&["outer", "loop"])?;
            if out.triangles.len() >= MAX_TRIANGLES {
                return Err(too_many_triangles());
            }
            let n = out.points.len() as u32;
            for _ in 0..3 {
                w.expect(&["vertex"])?;
                let p = [w.number()?, w.number()?, w.number()?];
                out.points.push(p);
            }
            w.expect(&["endloop", "endfacet"])?;
            out.triangles.push([n, n + 1, n + 2]);
        }
    }
    Ok(out)
}
