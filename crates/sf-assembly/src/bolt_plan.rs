//! Which bolt, washers and nut a hole takes, and how long the bolt must be: numbers only, no
//! geometry and no document (`crate::bolt_hole` reads the hole, `crate::bolted` places the parts).
//!
//! The hole is given along its axis: `t` grows towards the head of the bolt. Going in from the
//! head's side, and from the nut's side, the seats are found (the face the head, the nut or its
//! washer rests on: the outside, or the floor of a counterbore), and then
//!
//! * through bolt: length >= seat to seat + washers + nut height + the thread that must stand out
//!   of the nut;
//! * threaded hole: length >= seat to where the thread begins + washer + the least engagement, and
//!   no longer than the thread reaches.
//!
//! The shortest length the size is made in that does it is taken. Every number says where it is
//! from and how far it is checked, as the catalogue does ([`Number`]).

use serde_json::{Value, json};
use sf_catalog::standard as cat;
use sf_core::command::CommandError;
use sf_standards::data::{self, Provenance};
use sf_standards::{Family, Fit, Thread, clearance_hole, fasteners};

/// Two places along the axis closer than this are the same place, mm.
pub const TOUCH: f64 = 0.01;
/// How far a length may miss what is needed and still count (the noise of a measured model), mm.
const LENGTH_EPS: f64 = 1e-4;
/// How far a hole may be from a size of the clearance table and still be that size, mm.
const HOLE_EPS: f64 = 0.02;
/// How many pitches of thread stand out of a nut when nothing else is asked for.
pub const DEFAULT_PROTRUSION: f64 = 2.0;
/// The word for "no washer".
pub const NONE: &str = "none";

/// The bolts and screws with a flat underside of the head, which a seat found here fits.
pub const HEADS: [&str; 6] = [
    "iso4017",
    "iso4014",
    "iso4762",
    "iso7380-1",
    "iso1207",
    "iso1580",
];
/// The heads tried, in this order, when none is asked for.
const AUTO_HEADS: [&str; 3] = ["iso4017", "iso4014", "iso4762"];
pub const WASHERS: [&str; 7] = [
    "iso7089",
    "iso7090",
    "iso7091",
    "iso7092",
    "iso7093-1",
    "iso7094",
    "din127",
];
pub const NUTS: [&str; 5] = ["iso4032", "iso4033", "iso4035", "iso7040", "en1661"];

fn refuse(code: &'static str, message: impl Into<String>, hint: impl Into<String>) -> CommandError {
    CommandError::new(code, message).with_hint(hint)
}

/// A number as a person reads it: at most three decimals.
pub fn mm(x: f64) -> String {
    let r = (x * 1e3).round() / 1e3;
    format!("{}", if r == 0.0 { 0.0 } else { r })
}

// ------------------------------------------------------------------ the hole

/// One stretch of the hole: a cylinder, or a taper (a chamfer, a countersink, a rounded mouth).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub lo: f64,
    pub hi: f64,
    /// The radius at `lo` and at `hi`.
    pub r_lo: f64,
    pub r_hi: f64,
    /// Which component of the stack it is in (an index of [`Bore::spans`]).
    pub span: usize,
}

impl Stretch {
    fn tapered(&self) -> bool {
        (self.r_lo - self.r_hi).abs() > 1e-6
    }

    fn at(&self, t: f64) -> f64 {
        let w = self.hi - self.lo;
        if w < 1e-9 {
            return self.r_lo;
        }
        self.r_lo + (self.r_hi - self.r_lo) * (t - self.lo) / w
    }
}

/// A thread the part says it has in this hole.
#[derive(Debug, Clone, PartialEq)]
pub struct HoleThread {
    pub designation: String,
    pub lo: f64,
    pub hi: f64,
}

/// The hole in one component.
#[derive(Debug, Clone, PartialEq)]
pub struct Span {
    pub occurrence: i64,
    pub name: String,
    pub lo: f64,
    pub hi: f64,
    /// Closed at that end.
    pub blind_lo: bool,
    pub blind_hi: bool,
    pub thread: Option<HoleThread>,
    /// The material the component's file names, for how deep a thread must be held.
    pub material: String,
}

/// The coaxial holes of the components that lie on each other, `t` growing towards the head.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Bore {
    pub spans: Vec<Span>,
    pub stretches: Vec<Stretch>,
}

impl Bore {
    /// The same hole seen from the other end.
    pub fn turned(&self) -> Bore {
        Bore {
            spans: self
                .spans
                .iter()
                .map(|s| Span {
                    lo: -s.hi,
                    hi: -s.lo,
                    blind_lo: s.blind_hi,
                    blind_hi: s.blind_lo,
                    thread: s.thread.as_ref().map(|t| HoleThread {
                        designation: t.designation.clone(),
                        lo: -t.hi,
                        hi: -t.lo,
                    }),
                    ..s.clone()
                })
                .collect(),
            stretches: self
                .stretches
                .iter()
                .map(|s| Stretch {
                    lo: -s.hi,
                    hi: -s.lo,
                    r_lo: s.r_hi,
                    r_hi: s.r_lo,
                    span: s.span,
                })
                .collect(),
        }
    }

    pub fn lo(&self) -> f64 {
        self.spans
            .iter()
            .map(|s| s.lo)
            .fold(f64::INFINITY, f64::min)
    }

    pub fn hi(&self) -> f64 {
        self.spans
            .iter()
            .map(|s| s.hi)
            .fold(f64::NEG_INFINITY, f64::max)
    }

    /// The component with a thread the bolt goes into: the lowest one that has any.
    pub fn threaded(&self) -> Option<usize> {
        (0..self.spans.len())
            .filter(|i| self.spans[*i].thread.is_some())
            .min_by(|a, b| self.spans[*a].lo.total_cmp(&self.spans[*b].lo))
    }

    /// The narrowest radius of the plain (not threaded) stretches above `from`.
    fn narrowest(&self, from: f64, skip: Option<usize>) -> Option<f64> {
        self.stretches
            .iter()
            .filter(|s| Some(s.span) != skip && s.hi > from + TOUCH && !s.tapered())
            .map(|s| s.r_lo)
            .min_by(f64::total_cmp)
    }

    /// The hole from the top down as one list: where components overlap along the axis (a bush in
    /// a plate) the narrower wall counts.
    fn walls(&self) -> Vec<Stretch> {
        let mut cuts: Vec<f64> = self.stretches.iter().flat_map(|s| [s.lo, s.hi]).collect();
        cuts.sort_by(|a, b| b.total_cmp(a));
        cuts.dedup_by(|a, b| (*a - *b).abs() < TOUCH);
        cuts.windows(2)
            .filter_map(|w| {
                let (hi, lo) = (w[0], w[1]);
                let mid = 0.5 * (hi + lo);
                self.stretches
                    .iter()
                    .filter(|s| s.lo <= mid && mid <= s.hi)
                    .min_by(|a, b| a.at(mid).total_cmp(&b.at(mid)))
                    .map(|s| Stretch {
                        lo,
                        hi,
                        r_lo: s.at(lo),
                        r_hi: s.at(hi),
                        span: s.span,
                    })
            })
            .collect()
    }
}

// ------------------------------------------------------------------ what is asked for

/// What the person or the agent wants; what is left out is chosen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Wish {
    pub kind: Option<String>,
    pub size: Option<String>,
    pub length: Option<f64>,
    /// `none` for no washer.
    pub washer: Option<String>,
    pub nut_washer: Option<String>,
    pub nut: Option<String>,
    /// Pitches of thread that stand out of the nut, at least.
    pub protrusion: Option<f64>,
    /// How deep the thread must be held in a threaded hole, in bolt diameters.
    pub engagement: Option<f64>,
}

/// One number of the plan: what it is, and where it comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct Number {
    pub what: &'static str,
    pub value: f64,
    pub source: String,
    /// `measured`, `chosen`, `rule of thumb`, or how far a table is checked (`unverified`,
    /// `cross-checked`, `human-checked`).
    pub verified: String,
}

impl Number {
    pub fn to_json(&self) -> Value {
        json!({"what": self.what, "value": self.value, "unit": "mm", "source": self.source,
               "verified": self.verified})
    }
}

/// A catalogue part of the connection.
#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub kind: String,
    pub size: String,
    pub length: Option<f64>,
    /// How much of the stack it takes (a washer's thickness, a nut's height), or the height of
    /// the head.
    pub height: f64,
    /// The radius of the face that presses, and of the circle the piece needs to go in.
    pub bearing: f64,
    pub room: f64,
}

impl Piece {
    pub fn title(&self) -> String {
        cat::file_title(&self.kind, &self.size, self.length).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub bolt: Piece,
    pub washer: Option<Piece>,
    pub nut_washer: Option<Piece>,
    pub nut: Option<Piece>,
    /// Where the head (or its washer) rests, and the component it rests on.
    pub head_seat: f64,
    pub head_span: usize,
    /// Where the nut (or its washer) rests.
    pub nut_seat: Option<(f64, usize)>,
    /// The threaded component, and how deep the thread is held.
    pub into: Option<(usize, f64)>,
    /// What is clamped between the head's and the nut's washers (or the thread).
    pub grip: f64,
    /// The least length that does it, and the most (a thread that ends).
    pub needed: f64,
    pub most: Option<f64>,
    /// How much of the bolt stands out of the nut.
    pub stands_out: Option<f64>,
    pub numbers: Vec<Number>,
    pub warnings: Vec<String>,
}

fn dims(kind: &str, size: &str) -> Result<fasteners::Dimensions, CommandError> {
    fasteners::dimensions(kind, size).ok_or_else(|| {
        let (_, _, standard) = cat::kind_names(kind).unwrap_or(("", "", ""));
        refuse(
            "no_fitting_size",
            format!("{standard} is not made in {size}."),
            format!("Its sizes are: {}.", cat::sizes_of(kind).join(", ")),
        )
    })
}

fn table_source(p: Option<&Provenance>, standard: &str, of: &str) -> (String, String) {
    p.map_or_else(
        || (format!("{standard}, {of}"), "unverified".to_owned()),
        |p| (format!("{standard}, {of}"), p.verified.clone()),
    )
}

/// A washer, nut or bolt of a size with its measures from the tables.
fn piece(kind: &str, size: &str) -> Result<Piece, CommandError> {
    let d = dims(kind, size)?;
    let corners = |s: f64| d.e.unwrap_or(0.0).max(2.0 * s / 3f64.sqrt()) / 2.0;
    let group = fasteners::kind(kind).map_or("", |k| k.group);
    let (height, bearing, room) = match group {
        "Washers" => {
            let r = d.d2.or(d.d1.zip(d.b).map(|(a, b)| a + 2.0 * b));
            let r = r.unwrap_or(2.0 * d.d) / 2.0;
            (d.h.unwrap_or(0.0), r, r)
        }
        "Nuts" => {
            let s = d.s.unwrap_or(1.5 * d.d);
            let flange = d.dc.unwrap_or(0.0) / 2.0;
            (
                d.m.unwrap_or(d.d),
                flange.max(s / 2.0),
                flange.max(corners(s)),
            )
        }
        _ => {
            let k = d.k.unwrap_or(d.d);
            match d.dk {
                Some(dk) => (k, dk / 2.0, dk / 2.0),
                None => {
                    let s = d.s.unwrap_or(1.5 * d.d);
                    (k, s / 2.0, corners(s))
                }
            }
        }
    };
    Ok(Piece {
        kind: fasteners::kind(kind).map_or(kind, |k| k.id).to_owned(),
        size: size.to_owned(),
        length: None,
        height,
        bearing,
        room,
    })
}

// ------------------------------------------------------------------ the size

fn major_of(size: &str) -> Option<f64> {
    Thread::find(size)
        .filter(|t| t.family == Family::MetricCoarse)
        .map(|t| t.major)
}

/// The clearance holes of a size: close, medium, coarse.
fn clearances(major: f64) -> [f64; 3] {
    [Fit::Close, Fit::Medium, Fit::Coarse].map(|f| clearance_hole(major, f))
}

/// A kind's name and standard as people know it: "Hexagon head bolt (ISO 4017)".
pub fn kind_label(kind: &str) -> String {
    cat::kind_names(kind).map_or_else(
        || kind.to_owned(),
        |(_, name, standard)| {
            if name.contains(standard) {
                name.to_owned()
            } else {
                format!("{name} ({standard})")
            }
        },
    )
}

/// Every size the catalogue makes a kind in.
pub fn sizes_of(kind: &str) -> Vec<String> {
    cat::sizes_of(kind)
}

/// The sizes of a kind whose clearance hole (close to coarse) is this wide, the best first: the
/// one whose medium hole is nearest, the larger of two as near.
pub fn fitting_sizes(kind: &str, hole: f64) -> Vec<String> {
    let mut out: Vec<(f64, f64, String)> = cat::sizes_of(kind)
        .into_iter()
        .filter_map(|s| {
            let d = major_of(&s)?;
            let [close, medium, coarse] = clearances(d);
            (hole >= close - HOLE_EPS && hole <= coarse + HOLE_EPS)
                .then(|| ((hole - medium).abs(), d, s))
        })
        .collect();
    out.sort_by(|a, b| {
        if (a.0 - b.0).abs() < 1e-6 {
            b.1.total_cmp(&a.1)
        } else {
            a.0.total_cmp(&b.0)
        }
    });
    out.into_iter().map(|x| x.2).collect()
}

fn no_size(kind: &str, hole: f64) -> CommandError {
    let mut below: Option<(f64, String)> = None;
    let mut above: Option<(f64, String)> = None;
    for s in cat::sizes_of(kind) {
        let Some(d) = major_of(&s) else { continue };
        let [close, _, coarse] = clearances(d);
        let text = format!("{s} takes {} to {} mm", mm(close), mm(coarse));
        if coarse < hole && below.as_ref().is_none_or(|b| d > b.0) {
            below = Some((d, text));
        } else if close > hole && above.as_ref().is_none_or(|a| d < a.0) {
            above = Some((d, text));
        }
    }
    let near: Vec<String> = [below, above].into_iter().flatten().map(|x| x.1).collect();
    let (_, _, standard) = cat::kind_names(kind).unwrap_or(("", "", ""));
    refuse(
        "no_fitting_size",
        format!(
            "No {standard} size has a clearance hole of {} mm (ISO 273).",
            mm(hole)
        ),
        format!(
            "{}. Give `size` to take a smaller bolt in this hole, or change the hole.",
            near.join("; ")
        ),
    )
}

/// The size for a plain hole this wide: the one asked for, checked, or the one that fits best.
fn size_for(
    kind: &str,
    asked: Option<&str>,
    hole: f64,
    warnings: &mut Vec<String>,
) -> Result<String, CommandError> {
    let Some(want) = asked else {
        return fitting_sizes(kind, hole)
            .into_iter()
            .next()
            .ok_or_else(|| no_size(kind, hole));
    };
    let key = |s: &str| s.to_lowercase().replace(' ', "");
    let size = cat::sizes_of(kind)
        .into_iter()
        .find(|s| key(s) == key(want))
        .ok_or_else(|| {
            let (_, _, standard) = cat::kind_names(kind).unwrap_or(("", "", ""));
            refuse(
                "no_fitting_size",
                format!("{standard} is not made in {want}."),
                format!("Its sizes are: {}.", cat::sizes_of(kind).join(", ")),
            )
        })?;
    check_hole(&size, hole, warnings)?;
    Ok(size)
}

/// Whether a bolt of this size goes in a plain hole this wide; how well is said in a warning.
fn check_hole(size: &str, hole: f64, warnings: &mut Vec<String>) -> Result<(), CommandError> {
    let d = major_of(size).unwrap_or(0.0);
    if d > hole + 1e-6 {
        return Err(refuse(
            "no_fitting_size",
            format!("{size} does not go in a hole of {} mm.", mm(hole)),
            "Pick a smaller size, or make the hole wider.",
        ));
    }
    let [close, _, coarse] = clearances(d);
    if hole < close - HOLE_EPS {
        warnings.push(format!(
            "The hole is {} mm: tighter than the close clearance hole of {size} ({} mm, ISO 273).",
            mm(hole),
            mm(close)
        ));
    } else if hole > coarse + HOLE_EPS {
        warnings.push(format!(
            "The hole is {} mm: wider than the coarse clearance hole of {size} ({} mm, ISO 273).",
            mm(hole),
            mm(coarse)
        ));
    }
    Ok(())
}

// ------------------------------------------------------------------ the seats

/// The place the head (or the nut) rests, going down from the top of `walls`: the outside, or the
/// floor of a counterbore the piece goes into. `limit` is the widest hole that counts as the
/// bolt's own, `press` the radius that presses, `room` what the pieces need to go in, `d` the bolt.
fn seat(
    walls: &[Stretch],
    limit: f64,
    press: f64,
    room: f64,
    d: f64,
    who: &str,
    warnings: &mut Vec<String>,
) -> Result<(f64, usize), CommandError> {
    let mut mouth: Option<(f64, usize)> = None;
    for w in walls {
        let wide = w.r_lo.max(w.r_hi);
        if w.tapered() {
            if wide <= limit || press - wide >= 0.1 * d {
                // a chamfer or a rounding under the piece
                mouth = mouth.or(Some((w.hi, w.span)));
                continue;
            }
            if w.r_lo.min(w.r_hi) >= room - TOUCH {
                mouth = None;
                continue;
            }
            return Err(refuse(
                "countersunk",
                format!(
                    "The hole is countersunk to {} mm where {who} should rest, and only flat seats are handled.",
                    mm(2.0 * wide)
                ),
                "Place a countersunk screw from the catalogue and hold it with constraints, or use a flat hole.",
            ));
        }
        if w.r_lo <= limit {
            if press - w.r_lo < 0.05 * d {
                // a small bolt asked for in a wide hole
                return Err(refuse(
                    "no_seat",
                    format!(
                        "{who} is {} mm wide and the hole {} mm: there is nothing to rest on.",
                        mm(2.0 * press),
                        mm(2.0 * w.r_lo)
                    ),
                    "Take a larger bolt or a larger washer (`iso7093-1`, `iso7094`).",
                ));
            }
            return Ok(mouth.unwrap_or((w.hi, w.span)));
        }
        if press - w.r_lo >= 0.2 * d {
            warnings.push(format!(
                "{who} rests on a hole of {} mm, wider than the coarse clearance hole (ISO 273).",
                mm(2.0 * w.r_lo)
            ));
            return Ok(mouth.unwrap_or((w.hi, w.span)));
        }
        if w.r_lo < room - TOUCH {
            return Err(refuse(
                "head_does_not_fit",
                format!(
                    "{who} needs {} mm and the counterbore is {} mm wide.",
                    mm(2.0 * room),
                    mm(2.0 * w.r_lo)
                ),
                "Leave the washer out (`none`), take a socket head cap screw (`iso4762`), or make the counterbore wider.",
            ));
        }
        mouth = None;
    }
    Err(refuse(
        "no_seat",
        format!("There is no face in the hole for {who} to rest on."),
        "The hole is wider than the bolt's head all the way through.",
    ))
}

// ------------------------------------------------------------------ the plan

/// How many bolt diameters of thread hold in this material: the usual rule of thumb.
pub fn engagement_for(material: &str) -> (f64, String) {
    let m = material.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| m.contains(w));
    let (k, why) = if has(&["cast iron", "iron, cast", "brass", "bronze", "copper"]) {
        (1.5, "cast iron and copper alloys")
    } else if has(&["steel", "titanium", "iron"]) {
        (1.0, "steel")
    } else if has(&["alumin", "magnes", "zinc"]) {
        (2.0, "light alloys")
    } else if m.is_empty() || m == "generic" {
        (1.5, "a material that is not named")
    } else {
        (2.0, "softer materials")
    };
    (k, format!("{} d in {why}", mm(k)))
}

fn length_of(
    kind: &str,
    size: &str,
    asked: Option<f64>,
    needed: f64,
    most: Option<f64>,
) -> Result<f64, CommandError> {
    let series = cat::lengths_of(kind, size);
    let (_, _, standard) = cat::kind_names(kind).unwrap_or(("", "", ""));
    let long = |l: f64| l >= needed - LENGTH_EPS;
    let short = |l: f64| most.is_none_or(|m| l <= m + LENGTH_EPS);
    if let Some(l) = asked {
        if !series.iter().any(|x| (x - l).abs() < 1e-9) {
            let list: Vec<String> = series.iter().map(|x| mm(*x)).collect();
            return Err(refuse(
                "unknown_length",
                format!("{standard} {size} is not made {} long.", mm(l)),
                format!("The lengths are: {}.", list.join(", ")),
            ));
        }
        if !long(l) {
            return Err(refuse(
                "too_short",
                format!("{} mm is too short: {} mm is needed.", mm(l), mm(needed)),
                "Leave `length` out to take the shortest that is long enough.",
            ));
        }
        if !short(l) {
            return Err(refuse(
                "too_long",
                format!(
                    "{} mm is too long: the thread in the hole ends at {} mm.",
                    mm(l),
                    mm(most.unwrap_or(0.0))
                ),
                "Leave `length` out to take the shortest that is long enough.",
            ));
        }
        return Ok(l);
    }
    let Some(l) = series.iter().copied().find(|l| long(*l)) else {
        return Err(refuse(
            "no_length",
            format!(
                "The bolt must be at least {} mm long, and {standard} {size} is made up to {} mm.",
                mm(needed),
                mm(series.last().copied().unwrap_or(0.0))
            ),
            "Try another kind of bolt, fewer washers, or a threaded rod from the catalogue.",
        ));
    };
    if !short(l) {
        return Err(refuse(
            "no_length",
            format!(
                "The bolt must be between {} and {} mm long, and {standard} {size} has no length there (the next is {} mm).",
                mm(needed),
                mm(most.unwrap_or(0.0)),
                mm(l)
            ),
            "Make the thread deeper, add or leave out a washer, or give a smaller `engagement`.",
        ));
    }
    Ok(l)
}

/// The bolt, washers and nut for a hole, or why there are none.
pub fn plan(bore: &Bore, wish: &Wish) -> Result<Plan, CommandError> {
    for (what, value, allowed) in [
        ("kind", &wish.kind, &HEADS[..]),
        ("washer", &wish.washer, &WASHERS[..]),
        ("nut_washer", &wish.nut_washer, &WASHERS[..]),
        ("nut", &wish.nut, &NUTS[..]),
    ] {
        if let Some(v) = value
            && !(what.ends_with("washer") && v == NONE)
            && !cat::kind_names(v).is_some_and(|(id, _, _)| allowed.contains(&id))
        {
            return Err(refuse(
                "unknown_kind",
                format!(
                    "`{v}` cannot be the {} of a bolted connection.",
                    what.replace('_', " ")
                ),
                format!("Choose one of: {}.", allowed.join(", ")),
            ));
        }
    }
    for (what, v) in [
        ("protrusion", wish.protrusion),
        ("engagement", wish.engagement),
    ] {
        if v.is_some_and(|v| !v.is_finite() || !(0.0..=20.0).contains(&v)) {
            return Err(CommandError::new(
                "invalid_input",
                format!("`{what}` must be a number from 0 to 20."),
            ));
        }
    }
    let kinds: Vec<String> = match &wish.kind {
        Some(k) => vec![cat::kind_names(k).map_or(k.clone(), |n| n.0.to_owned())],
        None => AUTO_HEADS.map(str::to_owned).to_vec(),
    };
    let washers = |asked: &Option<String>| -> Vec<Option<String>> {
        match asked.as_deref() {
            None => vec![Some("iso7089".to_owned()), None],
            Some(NONE) => vec![None],
            Some(k) => vec![cat::kind_names(k).map(|n| n.0.to_owned())],
        }
    };
    let mut first: Option<CommandError> = None;
    'kinds: for kind in &kinds {
        for w in washers(&wish.washer) {
            for nw in washers(&wish.nut_washer) {
                match plan_with(bore, wish, kind, w.as_deref(), nw.as_deref()) {
                    Ok(p) => return Ok(p),
                    Err(e) => {
                        // leaving a washer out only helps when it is what does not fit
                        let fit = e.code == "head_does_not_fit" || e.code == "no_fitting_size";
                        first.get_or_insert(e);
                        if !fit {
                            continue 'kinds;
                        }
                    }
                }
            }
        }
    }
    Err(first.unwrap_or_else(|| CommandError::new("no_fitting_size", "No bolt fits this hole.")))
}

fn plan_with(
    bore: &Bore,
    wish: &Wish,
    kind: &str,
    washer: Option<&str>,
    nut_washer: Option<&str>,
) -> Result<Plan, CommandError> {
    let mut warnings = Vec::new();
    let mut numbers = Vec::new();
    let into = bore.threaded();
    let measured = |what, value| Number {
        what,
        value,
        source: "the model".to_owned(),
        verified: "measured".to_owned(),
    };

    // the size: of the thread when there is one, else the one the narrowest hole is made for
    let above = into.map_or(f64::NEG_INFINITY, |i| bore.spans[i].hi);
    let hole = bore.narrowest(above, into).map(|r| 2.0 * r);
    let size = match into {
        Some(i) => {
            let t = bore.spans[i].thread.as_ref().map_or("", |t| &t.designation);
            let Some(d) = major_of(t) else {
                return Err(refuse(
                    "no_fitting_size",
                    format!(
                        "The hole in `{}` has the thread {t}, and the catalogue has only bolts with a coarse metric thread.",
                        bore.spans[i].name
                    ),
                    "Give the hole a coarse metric thread (M6, M8 ...).",
                ));
            };
            let own = Thread::find(t).map_or_else(|| t.to_owned(), |x| x.designation);
            if let Some(asked) = &wish.size
                && major_of(asked) != Some(d)
            {
                return Err(refuse(
                    "no_fitting_size",
                    format!("The threaded hole is {own}: a bolt of {asked} does not go in it."),
                    "Leave `size` out: the thread decides it.",
                ));
            }
            let Some(hole) = hole else {
                return Err(refuse(
                    "nothing_to_clamp",
                    format!(
                        "`{}` has a threaded hole here, but no component with a plain hole lies on it.",
                        bore.spans[i].name
                    ),
                    "Put the part to be held on the threaded one first, with the holes on one axis.",
                ));
            };
            check_hole(&own, hole, &mut warnings)?;
            own
        }
        None => {
            let Some(hole) = hole else {
                return Err(refuse(
                    "not_a_hole",
                    "There is no cylindrical hole here.",
                    "Pick the round face of a hole, or its edge.",
                ));
            };
            size_for(kind, wish.size.as_deref(), hole, &mut warnings)?
        }
    };
    let hole = hole.unwrap_or(0.0);
    let d = major_of(&size).unwrap_or(0.0);
    let thread = Thread::find(&size).ok_or_else(|| no_size(kind, hole))?;
    numbers.push(measured("hole", hole));
    let [close, _, coarse] = clearances(d);
    for (what, v) in [
        ("clearance hole, close", close),
        ("clearance hole, coarse", coarse),
    ] {
        numbers.push(Number {
            what,
            value: v,
            source: format!("ISO 273, {size}"),
            verified: "unverified".to_owned(),
        });
    }

    let mut bolt = piece(kind, &size)?;
    let washer = washer.map(|k| piece(k, &size)).transpose()?;
    let below = nut_washer.map(|k| piece(k, &size)).transpose()?;
    let from_table = |what: &'static str, p: &Piece, col: &str| {
        let (_, _, standard) = cat::kind_names(&p.kind).unwrap_or(("", "", ""));
        let (source, verified) = table_source(
            fasteners::provenance(&p.kind, &p.size),
            standard,
            &format!("{} {}", p.size, col),
        );
        Number {
            what,
            value: p.height,
            source,
            verified,
        }
    };

    // the seats
    let walls = bore.walls();
    let limit = (coarse / 2.0).max(hole / 2.0) + 0.05;
    let head_press = washer.as_ref().map_or(bolt.bearing, |w| w.bearing);
    let head_room = washer.as_ref().map_or(bolt.room, |w| w.room.max(bolt.room));
    let who = if washer.is_some() {
        "The washer under the head"
    } else {
        "The head"
    };
    let top: Vec<Stretch> = walls
        .iter()
        .copied()
        .filter(|w| Some(w.span) != into)
        .collect();
    let top_span = bore
        .spans
        .iter()
        .max_by(|a, b| a.hi.total_cmp(&b.hi))
        .cloned();
    if let Some(s) = top_span.filter(|s| s.blind_hi) {
        return Err(blind(&s));
    }
    let (head_seat, head_span) = seat(&top, limit, head_press, head_room, d, who, &mut warnings)?;
    let washer_h = washer.as_ref().map_or(0.0, |w| w.height);

    let (needed, most, grip, nut, nut_washer, nut_seat);
    if let Some(i) = into {
        // into a thread
        let s = &bore.spans[i];
        let t = s.thread.clone().unwrap_or(HoleThread {
            designation: size.clone(),
            lo: s.lo,
            hi: s.hi,
        });
        let (rule, why) = match wish.engagement {
            Some(k) => (k, format!("{} d, as asked for", mm(k))),
            None => {
                let (k, why) = engagement_for(&s.material);
                (k, format!("rule of thumb: {why}"))
            }
        };
        let least = rule * d;
        let deep = t.hi - t.lo;
        numbers.push(measured("thread in the hole", deep));
        numbers.push(Number {
            what: "least engagement",
            value: least,
            source: why,
            verified: if wish.engagement.is_some() {
                "chosen"
            } else {
                "rule of thumb"
            }
            .to_owned(),
        });
        if deep < least - LENGTH_EPS {
            return Err(refuse(
                "engagement_short",
                format!(
                    "The thread in `{}` is {} mm deep and {} mm must be held.",
                    s.name,
                    mm(deep),
                    mm(least)
                ),
                "Make the thread deeper, or give a smaller `engagement` (bolt diameters).",
            ));
        }
        grip = head_seat - t.hi;
        numbers.push(measured("clamped", grip));
        needed = washer_h + grip + least;
        let open = !s.blind_lo && (t.lo - s.lo).abs() < TOUCH;
        most = (!open).then_some(washer_h + grip + deep);
        nut = None;
        nut_washer = None;
        nut_seat = None;
    } else {
        let low = bore
            .spans
            .iter()
            .min_by(|a, b| a.lo.total_cmp(&b.lo))
            .cloned();
        if let Some(s) = low.filter(|s| s.blind_lo) {
            return Err(blind(&s));
        }
        let n = piece(wish.nut.as_deref().unwrap_or("iso4032"), &size)?;
        let under: Vec<Stretch> = bore.turned().walls();
        let press = below.as_ref().map_or(n.bearing, |w| w.bearing);
        let room = below.as_ref().map_or(n.room, |w| w.room.max(n.room));
        let who = if below.is_some() {
            "The washer under the nut"
        } else {
            "The nut"
        };
        let (at, span) = seat(&under, limit, press, room, d, who, &mut warnings)?;
        let at = -at;
        if head_seat - at < TOUCH {
            return Err(refuse(
                "no_seat",
                "There is nothing between the head's seat and the nut's.",
                "Pick a hole with a face at both ends.",
            ));
        }
        grip = head_seat - at;
        numbers.push(measured("clamped", grip));
        numbers.push(from_table("nut height", &n, "m"));
        let turns = wish.protrusion.unwrap_or(DEFAULT_PROTRUSION);
        numbers.push(Number {
            what: "thread out of the nut",
            value: turns * thread.pitch,
            source: format!(
                "{} pitches of {} mm (ISO 261, unverified){}",
                mm(turns),
                mm(thread.pitch),
                if wish.protrusion.is_some() {
                    ", as asked for"
                } else {
                    ""
                }
            ),
            verified: if wish.protrusion.is_some() {
                "chosen"
            } else {
                "rule of thumb"
            }
            .to_owned(),
        });
        let nw = below.as_ref().map_or(0.0, |w| w.height);
        needed = washer_h + grip + nw + n.height + turns * thread.pitch;
        most = None;
        nut = Some(n);
        nut_seat = Some((at, span));
        nut_washer = below;
    }
    if let Some(w) = &washer {
        numbers.push(from_table("washer", w, "h"));
    }
    if let Some(w) = &nut_washer {
        numbers.push(from_table("washer under the nut", w, "h"));
    }

    // the length
    let length = length_of(kind, &size, wish.length, needed, most)?;
    bolt.length = Some(length);
    let (_, _, standard) = cat::kind_names(kind).unwrap_or(("", "", ""));
    numbers.push(Number {
        what: "bolt length",
        value: length,
        source: format!("{standard}, nominal lengths"),
        verified: data::series("bolt_lengths")
            .map_or("unverified", |s| s.provenance.status().as_str())
            .to_owned(),
    });
    // the plain part of the shank must end before the nut, or before the thread of the hole
    let b = fasteners::thread_length(kind, &size, length).unwrap_or(length);
    let nw = nut_washer.as_ref().map_or(0.0, |w: &Piece| w.height);
    if length - b > washer_h + grip + nw + LENGTH_EPS {
        return Err(refuse(
            "thread_too_short",
            format!(
                "The thread of {} is {} mm long, so its plain shank ({} mm) would reach into the {}.",
                bolt.title(),
                mm(b),
                mm(length - b),
                if into.is_some() {
                    "threaded hole"
                } else {
                    "nut"
                }
            ),
            "Take a bolt threaded to the head (`iso4017`).",
        ));
    }
    let stands_out = nut
        .as_ref()
        .map(|n: &Piece| length - washer_h - grip - nw - n.height);
    let into = into.map(|i| {
        let deep = bore.spans[i]
            .thread
            .as_ref()
            .map_or(f64::INFINITY, |t| t.hi - t.lo);
        (i, (length - washer_h - grip).min(deep))
    });
    Ok(Plan {
        bolt,
        washer,
        nut_washer,
        nut,
        head_seat,
        head_span,
        nut_seat,
        into,
        grip,
        needed,
        most,
        stands_out,
        numbers,
        warnings,
    })
}

fn blind(s: &Span) -> CommandError {
    refuse(
        "blind_hole",
        format!(
            "The hole in `{}` does not go through and has no thread, so there is nowhere for a nut.",
            s.name
        ),
        "Make the hole go through, or make it a threaded hole (feature.add_hole with a `standard` thread, `purpose` tapped, noted and not cut as geometry).",
    )
}

/// How a length that is there now fits what is needed: `None` when it does.
pub fn misfit(plan: &Plan, now: f64) -> Option<(&'static str, String)> {
    if now < plan.needed - LENGTH_EPS {
        return Some((
            "too_short",
            format!(
                "The bolt is {} mm long and at least {} mm is needed.",
                mm(now),
                mm(plan.needed)
            ),
        ));
    }
    if let Some(m) = plan.most
        && now > m + LENGTH_EPS
    {
        return Some((
            "too_long",
            format!(
                "The bolt is {} mm long and the thread in the hole ends at {} mm.",
                mm(now),
                mm(m)
            ),
        ));
    }
    let shortest = plan.bolt.length.unwrap_or(now);
    (now > shortest + LENGTH_EPS).then(|| {
        (
            "longer_than_needed",
            format!(
                "The bolt is {} mm long and {} mm is long enough.",
                mm(now),
                mm(shortest)
            ),
        )
    })
}
