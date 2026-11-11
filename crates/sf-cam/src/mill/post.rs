//! The post-processor: a program written as G-code (RS-274) in one of five dialects.
//!
//! | dialect | start and end | comments | drilling cycles | tool change |
//! |---|---|---|---|---|
//! | generic | `%`, `O1000` ... `M30`, `%` | `( )` | G81 / G83 with G99 and G80 | `T1 M6` |
//! | linuxcnc | `%` ... `M2`, `%` | `( )` | G81 / G83 | `T1 M6` |
//! | mach3 | `%`, `O1000` ... `M30`, `%` | `( )` | G81 / G83 | `T1 M6` |
//! | grbl | ... `M30` | `( )` | written out as G0/G1 | `M0` with a comment |
//! | marlin | ... `M5` | `;` | written out as G0/G1 | `M0` with a message |
//!
//! Every program sets the plane (G17), the units (G21 millimetres or G20 inches), absolute
//! distances (G90) and the work offset (G54 ... G59), starts by lifting to the clearance height,
//! and writes arcs as G2 (clockwise) or G3 (counter-clockwise) with the centre given by I and J,
//! measured from the arc's start. Marlin takes no `M30` (it deletes a file on the SD card
//! there), and because Marlin's G0 and G1 share one feed every move there carries its own F.

use super::geom::Seg;
use super::model::PostSettings;
use super::program::{Block, Cycle, Motion, P3, PECK_CLEAR};

pub const DIALECTS: [&str; 5] = ["generic", "grbl", "mach3", "linuxcnc", "marlin"];

/// What goes in the comments at the top.
#[derive(Debug, Clone, Default)]
pub struct Header {
    pub title: String,
    pub wcs: u32,
    pub clearance: f64,
    pub rapid: f64,
    pub lines: Vec<String>,
}

struct Writer<'a> {
    s: &'a PostSettings,
    out: Vec<String>,
    n: u32,
    at: Option<P3>,
    feed: Option<String>,
    rapid: f64,
}

impl Writer<'_> {
    fn scale(&self) -> f64 {
        if self.s.units == "inch" {
            1.0 / 25.4
        } else {
            1.0
        }
    }

    fn num(&self, x: f64) -> String {
        let places = if self.s.units == "inch" { 4 } else { 3 };
        let s = format!("{:.*}", places, x * self.scale());
        let s = s.trim_end_matches('0').trim_end_matches('.');
        match s {
            "" | "-0" => "0".into(),
            s => s.into(),
        }
    }

    fn marlin(&self) -> bool {
        self.s.dialect == "marlin"
    }

    fn line(&mut self, text: &str) {
        if self.s.line_numbers
            && !text.starts_with('%')
            && !text.starts_with('(')
            && !text.starts_with(';')
        {
            self.n += 10;
            self.out.push(format!("N{} {text}", self.n));
        } else {
            self.out.push(text.to_owned());
        }
    }

    fn comment(&mut self, text: &str) {
        if !self.s.comments {
            return;
        }
        let clean: String = text
            .chars()
            .filter(|c| !matches!(c, '(' | ')' | ';'))
            .collect();
        if self.marlin() {
            self.out.push(format!("; {clean}"));
        } else {
            self.out.push(format!("({clean})"));
        }
    }

    fn feed_word(&mut self, f: f64) -> String {
        let w = format!("F{}", self.num(f));
        if self.marlin() || self.feed.as_deref() != Some(w.as_str()) {
            self.feed = Some(w.clone());
            format!(" {w}")
        } else {
            String::new()
        }
    }

    /// The axis words that change.
    fn axes(&self, to: P3) -> String {
        let mut w = String::new();
        for (k, name) in ["X", "Y", "Z"].iter().enumerate() {
            let now = self.num(to[k]);
            let was = self.at.map(|a| self.num(a[k]));
            if was.as_deref() != Some(now.as_str()) {
                w.push_str(&format!(" {name}{now}"));
            }
        }
        w
    }

    fn rapid_to(&mut self, to: P3) {
        let ax = self.axes(to);
        if !ax.is_empty() {
            let f = if self.marlin() {
                // Marlin's G0 runs at the last F; give it the rapid one
                self.feed = None;
                self.feed_word(self.rapid)
            } else {
                String::new()
            };
            self.line(&format!("G0{ax}{f}"));
        }
        self.at = Some(to);
    }

    fn feed_to(&mut self, to: P3, f: f64) {
        let ax = self.axes(to);
        if !ax.is_empty() {
            let fw = self.feed_word(f);
            self.line(&format!("G1{ax}{fw}"));
        }
        self.at = Some(to);
    }

    fn arc_to(&mut self, to: P3, c: [f64; 2], ccw: bool, f: f64) {
        let Some(from) = self.at else {
            self.feed_to(to, f);
            return;
        };
        if !self.s.arcs {
            let s = Seg::arc_through(c, [from[0], from[1]], [to[0], to[1]], ccw);
            // short lines no further than 0.01 mm from the arc
            let r = match s {
                Seg::Arc { r, .. } => r,
                Seg::Line { .. } => 1.0,
            };
            let step = 2.0 * (1.0 - 0.01 / r.max(0.011)).clamp(-1.0, 1.0).acos();
            let pts = s.sample(step.max(1e-3));
            let n = (pts.len() - 1).max(1) as f64;
            for (k, p) in pts.iter().enumerate().skip(1) {
                let z = from[2] + (to[2] - from[2]) * k as f64 / n;
                self.feed_to([p[0], p[1], z], f);
            }
            return;
        }
        let mut ax = String::new();
        for (k, name) in ["X", "Y"].iter().enumerate() {
            ax.push_str(&format!(" {name}{}", self.num(to[k])));
        }
        if self.num(to[2]) != self.num(from[2]) {
            ax.push_str(&format!(" Z{}", self.num(to[2])));
        }
        let fw = self.feed_word(f);
        self.line(&format!(
            "{}{ax} I{} J{}{fw}",
            if ccw { "G3" } else { "G2" },
            self.num(c[0] - from[0]),
            self.num(c[1] - from[1])
        ));
        self.at = Some(to);
    }

    fn canned(&self) -> bool {
        matches!(self.s.dialect.as_str(), "generic" | "mach3" | "linuxcnc")
    }

    fn cycle(&mut self, c: &Cycle, in_cycle: &mut bool) {
        if self.canned() {
            let code = if c.peck > 0.0 { "G83" } else { "G81" };
            let q = if c.peck > 0.0 {
                format!(" Q{}", self.num(c.peck))
            } else {
                String::new()
            };
            self.feed = None;
            let fw = self.feed_word(c.feed);
            self.line(&format!(
                "G99 {code} X{} Y{} Z{} R{}{q}{fw}",
                self.num(c.at[0]),
                self.num(c.at[1]),
                self.num(c.bottom),
                self.num(c.r)
            ));
            *in_cycle = true;
            self.at = Some([c.at[0], c.at[1], c.back]);
            // the cycle's feed is not the modal feed of the next G1 on every controller
            self.feed = None;
            return;
        }
        // written out: the same moves the program expands it into
        let z0 = self.at.map_or(c.r, |a| a[2]);
        self.rapid_to([c.at[0], c.at[1], z0]);
        self.rapid_to([c.at[0], c.at[1], c.r]);
        if c.peck > 0.0 {
            let mut done = c.r;
            loop {
                let next = (done - c.peck).max(c.bottom);
                if done < c.r {
                    self.rapid_to([c.at[0], c.at[1], done + PECK_CLEAR]);
                }
                self.feed_to([c.at[0], c.at[1], next], c.feed);
                done = next;
                if done <= c.bottom + 1e-9 {
                    break;
                }
                self.rapid_to([c.at[0], c.at[1], c.r]);
            }
        } else {
            self.feed_to([c.at[0], c.at[1], c.bottom], c.feed);
        }
        self.rapid_to([c.at[0], c.at[1], c.back]);
    }
}

/// The program as G-code text.
pub fn post(blocks: &[Block], s: &PostSettings, h: &Header) -> Result<String, String> {
    if !DIALECTS.contains(&s.dialect.as_str()) {
        return Err(format!(
            "`{}` is not a dialect this program writes: use generic, grbl, mach3, linuxcnc or marlin",
            s.dialect
        ));
    }
    if s.units != "mm" && s.units != "inch" {
        return Err(format!("`{}` is not a unit: use mm or inch", s.units));
    }
    if !(54..=59).contains(&h.wcs) {
        return Err(format!("G{} is not a work offset: use 54 to 59", h.wcs));
    }
    let mut w = Writer {
        s,
        out: Vec::new(),
        n: 0,
        at: None,
        feed: None,
        rapid: h.rapid,
    };
    let percent = matches!(s.dialect.as_str(), "generic" | "mach3" | "linuxcnc");
    if percent {
        w.out.push("%".into());
    }
    if matches!(s.dialect.as_str(), "generic" | "mach3") {
        w.line(&format!("O{}", s.program_number));
    }
    w.comment(&h.title);
    w.comment("Made by Norse ParaCAD. Not tried on a machine: check it in a simulator first.");
    w.comment(&format!("Dialect {}, units {}", s.dialect, s.units));
    for l in &h.lines {
        w.comment(l);
    }
    let units = if s.units == "inch" { "G20" } else { "G21" };
    if w.marlin() {
        w.line(&format!("G17 {units} G90"));
    } else {
        w.line(&format!("G17 {units} G90 G94 G40 G49 G80"));
    }
    w.line(&format!("G{}", h.wcs));
    let clear = format!("G0 Z{}", w.num(h.clearance));
    if w.marlin() {
        let f = format!(" F{}", w.num(h.rapid));
        w.line(&format!("{clear}{f}"));
    } else {
        w.line(&clear);
    }
    let mut spindle = false;
    let mut in_cycle = false;
    let mut first_tool = true;
    for b in blocks {
        if in_cycle && !matches!(b, Block::Cycle(_)) {
            w.line("G80");
            in_cycle = false;
        }
        match b {
            Block::Comment(t) => w.comment(t),
            Block::Tool { number, label, rpm } => {
                if spindle {
                    w.line("M5");
                }
                match s.dialect.as_str() {
                    "grbl" | "marlin" => {
                        if first_tool {
                            w.comment(&format!("T{number}: {label} (put it in before starting)"));
                        } else if w.marlin() {
                            w.line(&format!("M0 Change to T{number} {label}"));
                        } else {
                            w.comment(&format!("Change to T{number}: {label}"));
                            w.line("M0");
                        }
                    }
                    _ => {
                        w.comment(label);
                        w.line(&format!("T{number} M6"));
                    }
                }
                w.line(&format!("S{} M3", rpm.round()));
                spindle = true;
                first_tool = false;
            }
            Block::Move(m) => match (m.motion, m.arc) {
                (Motion::Rapid, _) => w.rapid_to(m.to),
                (Motion::Feed, None) => w.feed_to(m.to, m.feed),
                (Motion::Feed, Some((c, ccw))) => w.arc_to(m.to, c, ccw, m.feed),
            },
            Block::Cycle(c) => w.cycle(c, &mut in_cycle),
        }
    }
    if in_cycle {
        w.line("G80");
    }
    if spindle {
        w.line("M5");
    }
    match s.dialect.as_str() {
        "marlin" => w.comment("end of the program (Marlin has no end code: the spindle is off)"),
        "linuxcnc" => w.line("M2"),
        _ => w.line("M30"),
    }
    if percent {
        w.out.push("%".into());
    }
    let mut text = w.out.join("\n");
    text.push('\n');
    Ok(text)
}
