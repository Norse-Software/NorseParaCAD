#![allow(dead_code, clippy::unwrap_used, clippy::expect_used)]
//! A small G-code reader written for the tests, from the RS-274 rules (not from the
//! post-processor): it runs a program and gives back every move it makes, in millimetres.
//!
//! Modal motion G0 G1 G2 G3, G80 G81 G83 with R, Q, G98/G99, units G20/G21, G90 only, G17 only,
//! I and J measured from the arc's start, comments in brackets or after `;`, N and O words, `%`.
//! A drilling cycle goes as a controller does it: across at the height it is at (up to R first
//! when it is lower), down to R, then G81 feeds to Z; G83 feeds Q at a time, rapids back to R and
//! back down to `backoff` above the last depth before the next peck; then back to R (G99) or the
//! height it started at (G98).

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Mv {
    pub rapid: bool,
    pub from: [f64; 3],
    pub to: [f64; 3],
    /// Centre and counter-clockwise, for an arc.
    pub arc: Option<([f64; 2], bool)>,
    pub feed: f64,
}

#[derive(Debug, Default)]
pub struct Run {
    pub moves: Vec<Mv>,
    pub words: Vec<String>,
    pub tool_changes: Vec<u32>,
    pub spindle: Vec<f64>,
    pub wcs: Option<u32>,
    pub inch: bool,
    pub ended: bool,
}

fn words(line: &str) -> Vec<(char, f64)> {
    // strip comments
    let mut s = String::new();
    let mut depth = 0;
    for c in line.chars() {
        match c {
            ';' if depth == 0 => break,
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 => s.push(c),
            _ => {}
        }
    }
    let s = s.trim();
    if s.starts_with('%') || s.is_empty() {
        return vec![];
    }
    // a message after M0 in Marlin is text, not words
    let mut out = Vec::new();
    let b: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < b.len() {
        let c = b[i].to_ascii_uppercase();
        if c.is_ascii_alphabetic() {
            let mut j = i + 1;
            while j < b.len()
                && (b[j].is_ascii_digit() || b[j] == '.' || b[j] == '-' || b[j] == '+')
            {
                j += 1;
            }
            let num: String = b[i + 1..j].iter().collect();
            if let Ok(v) = num.parse::<f64>() {
                out.push((c, v));
                if c == 'M' && v == 0.0 {
                    break;
                }
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    out
}

pub fn run(text: &str, backoff: f64) -> Run {
    let mut r = Run::default();
    let mut pos = [f64::NAN; 3];
    let mut motion = -1.0;
    let mut feed = 0.0;
    let mut retract_r = true; // G99
    let mut k = 1.0;
    for line in text.lines() {
        let w = words(line);
        if w.is_empty() {
            continue;
        }
        let get = |c: char| w.iter().find(|(l, _)| *l == c).map(|(_, v)| *v);
        let mut axis = false;
        for (l, v) in &w {
            match (l, *v) {
                ('G', 20.0) => {
                    r.inch = true;
                    k = 25.4;
                }
                ('G', 21.0) => {
                    r.inch = false;
                    k = 1.0;
                }
                ('G', g) if (54.0..=59.0).contains(&g) => r.wcs = Some(g as u32),
                ('G', 98.0) => retract_r = false,
                ('G', 99.0) => retract_r = true,
                ('G', g) if [0.0, 1.0, 2.0, 3.0, 80.0, 81.0, 83.0].contains(&g) => motion = g,
                ('G', g) if g == 90.0 || g == 17.0 || g == 94.0 || g == 40.0 || g == 49.0 => {}
                ('G', g) => panic!("the reader does not know G{g}: {line}"),
                ('F', f) => feed = f * k,
                ('X' | 'Y' | 'Z', _) => axis = true,
                ('T', t) => r.tool_changes.push(t as u32),
                ('S', s) => r.spindle.push(s),
                ('M', m) if m == 30.0 || m == 2.0 => r.ended = true,
                _ => {}
            }
            r.words.push(format!("{l}{v}"));
        }
        if !axis {
            continue;
        }
        let mut to = pos;
        for (i, c) in ['X', 'Y', 'Z'].iter().enumerate() {
            if let Some(v) = get(*c) {
                to[i] = v * k;
            }
        }
        let push = |r: &mut Run,
                    pos: &mut [f64; 3],
                    rapid: bool,
                    to: [f64; 3],
                    arc: Option<([f64; 2], bool)>,
                    feed: f64| {
            if (0..3).all(|i| (to[i] - pos[i]).abs() < 1e-12) && arc.is_none() {
                return;
            }
            r.moves.push(Mv {
                rapid,
                from: *pos,
                to,
                arc,
                feed,
            });
            *pos = to;
        };
        match motion as i32 {
            0 => push(&mut r, &mut pos, true, to, None, 0.0),
            1 => push(&mut r, &mut pos, false, to, None, feed),
            2 | 3 => {
                let c = [
                    pos[0] + get('I').unwrap_or(0.0) * k,
                    pos[1] + get('J').unwrap_or(0.0) * k,
                ];
                push(&mut r, &mut pos, false, to, Some((c, motion == 3.0)), feed);
            }
            81 | 83 => {
                let rr = get('R').expect("R in a cycle") * k;
                let bottom = to[2];
                let start_z = pos[2];
                let (x, y) = (to[0], to[1]);
                if pos[2] < rr {
                    let up = [pos[0], pos[1], rr];
                    push(&mut r, &mut pos, true, up, None, 0.0);
                }
                let z = pos[2];
                push(&mut r, &mut pos, true, [x, y, z], None, 0.0);
                push(&mut r, &mut pos, true, [x, y, rr], None, 0.0);
                if motion == 83.0 {
                    let q = get('Q').expect("Q in G83") * k;
                    let mut depth = rr;
                    loop {
                        let next = (depth - q).max(bottom);
                        if depth < rr {
                            push(&mut r, &mut pos, true, [x, y, depth + backoff], None, 0.0);
                        }
                        push(&mut r, &mut pos, false, [x, y, next], None, feed);
                        depth = next;
                        if depth <= bottom + 1e-9 {
                            break;
                        }
                        push(&mut r, &mut pos, true, [x, y, rr], None, 0.0);
                    }
                } else {
                    push(&mut r, &mut pos, false, [x, y, bottom], None, feed);
                }
                let back = if retract_r { rr } else { start_z.max(rr) };
                push(&mut r, &mut pos, true, [x, y, back], None, 0.0);
            }
            _ => panic!("a move with no motion mode: {line}"),
        }
    }
    r
}

/// Points along a move (arcs every few degrees), for comparing paths.
pub fn length(m: &Mv) -> f64 {
    match m.arc {
        None => ((m.to[0] - m.from[0]).powi(2)
            + (m.to[1] - m.from[1]).powi(2)
            + (m.to[2] - m.from[2]).powi(2))
        .sqrt(),
        Some((c, ccw)) => {
            let a0 = (m.from[1] - c[1]).atan2(m.from[0] - c[0]);
            let a1 = (m.to[1] - c[1]).atan2(m.to[0] - c[0]);
            let r = ((m.from[0] - c[0]).powi(2) + (m.from[1] - c[1]).powi(2)).sqrt();
            let tau = std::f64::consts::TAU;
            let mut sweep = if ccw {
                (a1 - a0).rem_euclid(tau)
            } else {
                (a0 - a1).rem_euclid(tau)
            };
            if sweep < 1e-9 {
                sweep = tau;
            }
            (r * sweep).hypot(m.to[2] - m.from[2])
        }
    }
}
