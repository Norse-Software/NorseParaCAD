//! OBJ: `v` lines are points, `f` lines are faces. Texture, normals, materials and the free-form
//! curves and surfaces of the format are not read.

use super::stl::shown;
use super::{MAX_POINTS, MAX_TRIANGLES, MeshFileError, Raw, Read3, damaged, too_many_triangles};

pub(super) fn read(bytes: &[u8]) -> Read3<Raw> {
    if bytes[..bytes.len().min(4096)].contains(&0) {
        return damaged("this is not an OBJ: an OBJ is text, and this file is not");
    }
    let mut out = Raw::default();
    // faces may name points that come later in the file: the highest number used, and where
    let mut highest = (0u64, 0usize);
    let mut left_out = 0usize;
    let mut known = false;
    let mut joined: Vec<u8> = Vec::new();
    let mut corners: Vec<u32> = Vec::new();
    for (i, line) in bytes.split(|b| *b == b'\n').enumerate() {
        let number = i + 1;
        // a line that ends in a backslash goes on on the next one
        let part = line.trim_ascii_end();
        if let Some(open) = part.strip_suffix(b"\\") {
            joined.extend_from_slice(open);
            joined.push(b' ');
            continue;
        }
        let whole: &[u8] = if joined.is_empty() {
            part
        } else {
            joined.extend_from_slice(part);
            &joined
        };
        let mut words = whole
            .split(|b| b.is_ascii_whitespace())
            .filter(|w| !w.is_empty());
        match words.next() {
            Some(b"v") => {
                known = true;
                if out.points.len() >= MAX_POINTS {
                    return Err(MeshFileError::TooLarge(format!(
                        "it has more than {MAX_POINTS} points, the most that is read"
                    )));
                }
                let mut p = [0.0; 3];
                for c in &mut p {
                    let Some(w) = words.next() else {
                        return damaged(format!("line {number}: a point needs three numbers"));
                    };
                    *c = number_of(w).ok_or_else(|| {
                        MeshFileError::Damaged(format!(
                            "line {number}: `{}` is not a number that can be used",
                            shown(w)
                        ))
                    })?;
                }
                out.points.push(p);
            }
            Some(b"f") => {
                known = true;
                corners.clear();
                for w in words {
                    let n = corner(w, out.points.len()).ok_or_else(|| {
                        MeshFileError::Damaged(format!(
                            "line {number}: `{}` does not name a point",
                            shown(w)
                        ))
                    })?;
                    if u64::from(n) >= highest.0 {
                        highest = (u64::from(n), number);
                    }
                    corners.push(n);
                }
                if corners.len() < 3 {
                    return damaged(format!("line {number}: a face needs three points or more"));
                }
                if out.triangles.len() + corners.len() - 2 > MAX_TRIANGLES {
                    return Err(too_many_triangles());
                }
                for k in 1..corners.len() - 1 {
                    out.triangles.push([corners[0], corners[k], corners[k + 1]]);
                }
            }
            Some(b"o") => {
                let name: Vec<&[u8]> = words.collect();
                out.group(&String::from_utf8_lossy(&name.join(&b' ')));
            }
            Some(b"curv" | b"curv2" | b"surf") => left_out += 1,
            _ => {}
        }
        joined.clear();
    }
    if !joined.is_empty() {
        return damaged("the file is cut short: its last line says that it goes on");
    }
    if !known {
        return damaged("this is not an OBJ: it has no points (`v`) and no faces (`f`)");
    }
    if !out.triangles.is_empty() && highest.0 >= out.points.len() as u64 {
        return damaged(format!(
            "line {}: a face uses point {}, and the file has {}; it may be cut short",
            highest.1,
            highest.0 + 1,
            out.points.len()
        ));
    }
    if left_out > 0 {
        out.warnings.push(format!(
            "{left_out} free-form curve(s) or surface(s) were left out: only points and flat faces are read."
        ));
    }
    Ok(out)
}

fn number_of(word: &[u8]) -> Option<f64> {
    std::str::from_utf8(word)
        .ok()?
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
}

/// The point a corner of a face names (`7`, `7/1`, `7//3`, `-1` for the one just before),
/// counted from zero.
fn corner(word: &[u8], points: usize) -> Option<u32> {
    let first = word.split(|b| *b == b'/').next()?;
    let n: i64 = std::str::from_utf8(first).ok()?.parse().ok()?;
    let at = match n {
        0 => return None,
        1.. => n - 1,
        _ => i64::try_from(points).ok()?.checked_add(n)?,
    };
    u32::try_from(at).ok().filter(|v| *v < MAX_POINTS as u32)
}
