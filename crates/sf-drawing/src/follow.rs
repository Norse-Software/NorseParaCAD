//! Keeping what is written on a view true to its model when the model changes.
//!
//! A point of a dimension at a corner of the part has always followed that corner. The rest of what
//! stands on a view is held here: radius and diameter dimensions, centre marks and centre lines,
//! hole and chamfer notes, the circle of a detail, the cut line of a section, and the hole table
//! with its tags. Each is tied to the round edge or the sloped face it was made on (see
//! [`crate::pins`]); when the view is drawn again its place, its size and its words are read from
//! what that edge or face has become. Words somebody typed over are kept.
//!
//! What cannot be found again is left where it stands and marked `sick`, with why: it is drawn in the warning colour, listed
//! by `drawing.info` and counted in the report. So is what was never tied to anything once the
//! model has changed under it: it may still be right, and nobody can know. An untied note of an
//! older drawing is tied at the next `drawing.update`, when exactly one thing of the model fits
//! where it stands.
//!
//! What is kept in the file, all of it left out when there is nothing to say: `known` on the base
//! view (what round edges and flat faces the model had), `tie` on a section or a detail, `auto` on
//! a note or a table (the words the program wrote, so that typed ones are told apart), and `follow`
//! on what is marked (`lost` or `not_tied`).

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use sf_assembly::key_for;
use sf_kernel::Shape;
use sf_naming::{RefKind, ShapeRef};

use crate::circles::{Round, rounds_of};
use crate::generate::{DrawingReport, Generator, Loaded, Models, State, portable_key};
use crate::holes::{chamfer_words, hole_words, num, thread_words, threads_of};
use crate::model::{
    ALIGNED, ANGULAR, Annotation, BALLOON, CENTRE_MARK, CENTRELINE, DETAIL, DIAMETER, Drawing,
    HOLE_TABLE, LEADER, LINEAR, NOTE, ORDINATE, RADIUS, SECTION, Sheet, Table, View, fitted_widths,
};
use crate::pins::{Lens, Marks, P, Then, Want, apart};

/// How far a centre mark's arms reach past the rim of its circle, in millimetres on the sheet.
pub(crate) const EXTENSION: f64 = 3.0;
/// How far a hole's tag stands off its rim, in millimetres on the sheet.
const TAG_GAP: f64 = 0.8;
/// How near a thing on the paper has to be to fit where an untied note stands, in millimetres.
const FITS: f64 = 0.05;

const KNOWN: &str = "known";
const TIE: &str = "tie";
const AUTO: &str = "auto";
const FOLLOW: &str = "follow";
const LOST: &str = "lost";
const NOT_TIED: &str = "not_tied";
const TYPED: &str = "typed";
const TYPED_DEPTH: &str = "typed_depth";

// ------------------------------------------------------------------ what is marked, in words

/// Whether a note is one that is meant to follow the model.
pub(crate) fn follows(n: &Annotation) -> bool {
    match n.kind.as_str() {
        LINEAR | ALIGNED | ANGULAR | RADIUS | DIAMETER | ORDINATE | CENTRE_MARK | CENTRELINE => {
            true
        }
        LEADER => n.shape == "callout",
        NOTE => is_tag(n),
        _ => false,
    }
}

/// How many references a note needs to be held all round.
fn needs(n: &Annotation) -> usize {
    match n.kind.as_str() {
        ANGULAR => 3,
        LINEAR | ALIGNED | ORDINATE | CENTRELINE => 2,
        _ => 1,
    }
}

fn on_ring(n: &Annotation) -> Option<&ShapeRef> {
    n.anchors
        .first()
        .and_then(Option::as_ref)
        .filter(|r| r.kind == RefKind::Edge)
}

/// Whether a note is tied to the model all round: its place and its value both follow.
pub(crate) fn tied(n: &Annotation) -> bool {
    if matches!(n.kind.as_str(), RADIUS | DIAMETER) && on_ring(n).is_none() {
        return n.anchors.iter().filter(|a| a.is_some()).count() >= 2;
    }
    n.anchors.len() >= needs(n) && n.anchors.iter().take(needs(n)).all(Option::is_some)
}

fn why_of(extra: &Map<String, Value>) -> Option<&'static str> {
    match extra.get(FOLLOW).and_then(Value::as_str) {
        Some(LOST) => Some("what it was made on is no longer on the model"),
        Some(NOT_TIED) => Some(
            "it is not tied to the model, and the model or its view has changed since it was placed",
        ),
        Some(TYPED) => Some("its rows were typed over, and the holes have changed since"),
        Some(TYPED_DEPTH) => {
            Some("the depth on it was typed, and the hole has another depth than it had then")
        }
        _ => None,
    }
}

/// Why a note is marked, when it is because it does not follow the model.
pub(crate) fn note_why(n: &Annotation) -> Option<&'static str> {
    // (a balloon is marked when the parts list has no row for it: that is another matter)
    why_of(&n.extra)
        .or((n.sick && n.kind != BALLOON).then_some("what it points at is no longer on the model"))
}

/// Why the cut line of a section or the circle of a detail is marked.
pub(crate) fn view_why(v: &View) -> Option<&'static str> {
    why_of(&v.extra)
}

/// Why a table is marked.
pub(crate) fn table_why(t: &Table) -> Option<&'static str> {
    why_of(&t.extra)
}

/// Whether the cut line of a section or the circle of a detail is tied; nothing for other views.
pub(crate) fn view_tied(v: &View) -> Option<bool> {
    matches!(v.kind.as_str(), SECTION | DETAIL).then(|| v.extra.contains_key(TIE))
}

fn mark(extra: &mut Map<String, Value>, what: Option<&str>) {
    match what {
        Some(w) => {
            extra.insert(FOLLOW.into(), json!(w));
        }
        None => {
            extra.remove(FOLLOW);
        }
    }
}

/// Everything on the sheets that is marked: what it is, on which view, and why.
pub(crate) fn marked(d: &Drawing) -> Vec<Value> {
    let mut out = Vec::new();
    for s in &d.sheets {
        let on = |id: i64| s.view(id).map(View::label).unwrap_or_default();
        for n in &s.annotations {
            if let Some(why) = note_why(n) {
                out.push(
                    json!({"id": n.id, "kind": n.kind, "view": on(n.view), "sheet": s.name, "sheet_id": s.id, "why": why}),
                );
            }
        }
        for v in &s.views {
            if let Some(why) = view_why(v) {
                let kind = if v.kind == SECTION {
                    "cut line"
                } else {
                    "detail circle"
                };
                out.push(
                    json!({"id": v.id, "kind": kind, "view": v.label(), "sheet": s.name, "sheet_id": s.id, "why": why}),
                );
            }
        }
        for t in &s.tables {
            if let Some(why) = table_why(t) {
                out.push(
                    json!({"id": t.id, "kind": "hole table", "view": on(t.view), "sheet": s.name, "sheet_id": s.id, "why": why}),
                );
            }
        }
    }
    out
}

/// How many notes, cut lines and detail circles are tied to nothing and not marked for it yet.
pub(crate) fn untied(d: &Drawing) -> usize {
    d.sheets
        .iter()
        .map(|s| {
            s.annotations
                .iter()
                .filter(|n| follows(n) && !tied(n) && note_why(n).is_none())
                .count()
                + s.views
                    .iter()
                    .filter(|v| view_tied(v) == Some(false) && view_why(v).is_none())
                    .count()
        })
        .sum()
}

/// One line about what is marked, for a window or a warning; nothing when nothing is.
pub(crate) fn marked_words(list: &[Value]) -> Option<String> {
    let first = list.first()?;
    let name = |v: &Value| {
        format!(
            "{} {} on {}",
            v["kind"].as_str().unwrap_or("note").replace('_', " "),
            v["id"],
            v["view"].as_str().unwrap_or("a view")
        )
    };
    Some(if list.len() == 1 {
        format!("1 note no longer follows the model: {}", name(first))
    } else {
        let some: Vec<String> = list.iter().take(4).map(name).collect();
        let more = if list.len() > 4 {
            format!(" and {} more", list.len() - 4)
        } else {
            String::new()
        };
        format!(
            "{} notes no longer follow the model: {}{more}",
            list.len(),
            some.join(", ")
        )
    })
}

// ------------------------------------------------------------------ the words of a note

/// What the program wrote on a hole or chamfer note and what it was made from, kept with the note.
pub(crate) fn set_auto(n: &mut Annotation, auto: Value) {
    n.extra.insert(AUTO.into(), auto);
}

/// The words the program wrote on a note, when it wrote any.
pub(crate) fn auto_text(n: &Annotation) -> Option<&str> {
    n.extra.get(AUTO)?.get("text")?.as_str()
}

/// What a hole note keeps: the words, the style of a thread, the depth it says, and whether that
/// depth was read from the model (`measured` is how deep the hole was found to be).
pub(crate) fn hole_auto(
    text: Option<&str>,
    tapped: bool,
    depth: Option<f64>,
    measured: Option<f64>,
) -> Value {
    let mut m = Map::new();
    m.insert("of".into(), json!("hole"));
    if let Some(t) = text {
        m.insert("text".into(), json!(t));
    }
    if tapped {
        m.insert("tapped".into(), json!(true));
    }
    if let Some(d) = depth {
        m.insert("depth".into(), json!(d));
    }
    if let Some(d) = measured {
        m.insert("measured".into(), json!((d * 1e6).round() / 1e6));
    }
    Value::Object(m)
}

pub(crate) fn is_chamfer(n: &Annotation) -> bool {
    n.kind == LEADER
        && n.shape == "callout"
        && match n
            .extra
            .get(AUTO)
            .and_then(|a| a.get("of"))
            .and_then(Value::as_str)
        {
            Some(of) => of == "chamfer",
            // (an older note: a hole note kept its diameter, a chamfer note nothing)
            None => n.value == 0.0,
        }
}

/// Whether a note is the tag of a hole of a hole table (other tables have tags too).
fn is_tag(n: &Annotation) -> bool {
    n.kind == NOTE && n.owner != 0 && n.extra.get(AUTO).is_some_and(|a| a["of"] == "tag")
}

const TIP: f64 = std::f64::consts::FRAC_1_SQRT_2;

/// Where the arrow of a hole note touches the rim: up and to the right.
pub(crate) fn rim_tip(centre: P, radius: f64) -> P {
    (centre.0 + radius * TIP, centre.1 + radius * TIP)
}

/// How far a hole's tag stands from its middle, along and across, for a radius on the sheet.
pub(crate) fn tag_lean(radius: f64) -> f64 {
    radius * TIP + TAG_GAP
}

/// Words of an older hole note taken apart: were they the program's own for a hole of this
/// diameter, and if so which of its ways of saying it. `None` for typed words.
fn read_hole_words(text: &str, diameter: f64) -> Option<(bool, Option<f64>)> {
    if text == hole_words(diameter, None, false, None) {
        return Some((false, None));
    }
    if let Some(depth) = text
        .strip_prefix(&format!("\u{d8}{} x ", num(diameter)))
        .and_then(|t| t.strip_suffix(" DEEP"))
        .and_then(|t| t.parse::<f64>().ok())
    {
        return Some((false, Some(depth)));
    }
    let (head, depth) = match text
        .strip_suffix(" DEEP")
        .and_then(|t| t.rsplit_once(" x "))
    {
        Some((h, d)) => (h, Some(d.parse::<f64>().ok()?)),
        None => (text, None),
    };
    let first = head.split(' ').next()?;
    let squeezed = head.replace(" x ", "x");
    let thread =
        sf_standards::Thread::find(&squeezed).or_else(|| sf_standards::Thread::find(first))?;
    let as_made = crate::holes::ThreadHole {
        designation: thread.designation.clone(),
        pitch: thread.pitch,
        metric_coarse: thread.family == sf_standards::Family::MetricCoarse,
        tapped: true,
        hole_diameter: diameter,
        through: depth.is_none(),
        depth,
        centres: vec![],
    };
    [false, true]
        .into_iter()
        .find(|style| thread_words(&as_made, *style) == text)
        .map(|style| (style, None))
}

// ------------------------------------------------------------------ the holes of a table

/// A hole as the table lists it.
pub(crate) struct Listed {
    pub tag: String,
    pub round: Round,
    pub row: Vec<String>,
}

pub(crate) fn hole_columns() -> Vec<String> {
    ["TAG", "X", "Y", "DIA", "QTY"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

/// `A`, `B`, ... `Z`, `AA`, `AB`, ...
fn letters(mut n: usize) -> String {
    let mut s = Vec::new();
    loop {
        s.push(b'A' + u8::try_from(n % 26).unwrap_or(0));
        if n < 26 {
            break;
        }
        n = n / 26 - 1;
    }
    s.reverse();
    String::from_utf8(s).unwrap_or_default()
}

/// The rows of a hole table: the sizes are lettered from the largest, and the holes of a size
/// numbered in reading order. `origin` is on the view, in its millimetres.
pub(crate) fn listing(circles: &[Round], scale: f64, origin: P) -> Vec<Listed> {
    // the sizes, largest first, each with the letter it is known by
    let key = |r: &Round| (2.0 * r.radius / scale * 100.0).round() as i64;
    let mut sizes: Vec<i64> = circles.iter().map(key).collect();
    sizes.sort_unstable_by(|a, b| b.cmp(a));
    sizes.dedup();
    // reading order: the top row first, left to right
    let mut order: Vec<&Round> = circles.iter().collect();
    order.sort_by(|a, b| {
        let (ya, yb) = ((a.centre.1 * 100.0).round(), (b.centre.1 * 100.0).round());
        yb.total_cmp(&ya).then(a.centre.0.total_cmp(&b.centre.0))
    });
    let mut counted = vec![0; sizes.len()];
    let mut holes: Vec<(usize, usize, &Round)> = Vec::new();
    for r in order {
        let g = sizes.iter().position(|s| *s == key(r)).unwrap_or(0);
        counted[g] += 1;
        holes.push((g, counted[g], r));
    }
    holes.sort_by_key(|(g, n, _)| (*g, *n));
    holes
        .into_iter()
        .map(|(g, n, r)| {
            let tag = format!("{}{n}", letters(g));
            Listed {
                row: vec![
                    tag.clone(),
                    num((r.centre.0 - origin.0) / scale),
                    num((r.centre.1 - origin.1) / scale),
                    format!("\u{d8}{}", num(2.0 * r.radius / scale)),
                    counted[g].to_string(),
                ],
                tag,
                round: *r,
            }
        })
        .collect()
}

/// The tag of a hole, written beside it in the view.
pub(crate) fn tag_note(
    id: i64,
    view: i64,
    table: i64,
    h: &Listed,
    on: Option<ShapeRef>,
) -> Annotation {
    let mut n = Annotation::new(NOTE);
    n.id = id;
    n.view = view;
    n.points = vec![vec![h.round.centre.0, h.round.centre.1]];
    let lean = tag_lean(h.round.radius);
    n.offset = vec![lean, lean];
    n.text = h.tag.clone();
    n.owner = table;
    n.anchors = vec![on];
    set_auto(&mut n, json!({"of": "tag", "text": h.tag, "lean": lean}));
    n
}

/// What a hole table keeps to be able to follow: the rows as they were made, which hole each is,
/// and what its origin is tied to.
pub(crate) fn set_table_auto(
    t: &mut Table,
    rows: &[Vec<String>],
    holes: &[Option<ShapeRef>],
    datum: Option<Value>,
) {
    let holes: Vec<Value> = holes
        .iter()
        .map(|r| r.as_ref().map_or(Value::Null, ShapeRef::to_json))
        .collect();
    let mut m = json!({"rows": rows, "holes": holes});
    if let Some(d) = datum {
        m["datum"] = d;
    }
    t.extra.insert(AUTO.into(), m);
}

// ------------------------------------------------------------------ making a tie

/// The model of a view as something to tie notes to, with how the view shows it.
pub(crate) struct Tier {
    pub marks: Rc<Marks>,
    pub lens: Lens,
    /// The base view the model belongs to.
    pub origin: i64,
}

impl Tier {
    /// The circle about a place on the paper with a radius on the paper.
    pub fn ring(&self, centre: P, radius: Want) -> Option<ShapeRef> {
        let k = self.lens.scale;
        let want = match radius {
            Want::Any => Want::Any,
            Want::Exactly(r) => Want::Exactly(r / k),
            Want::Rather(r) => Want::Rather(r / k),
        };
        let n = self
            .marks
            .ring_at(&self.lens, self.lens.lift(centre), want, FITS / k)?;
        self.marks.ring_ref(n)
    }

    /// The middle of the whole circle nearest a place on the paper (without its break), within
    /// reach: where it is, and the reference to it.
    pub fn middle(&self, at: P, reach: f64) -> Option<(P, ShapeRef)> {
        let flat = self.lens.lift(at);
        let n = self
            .marks
            .middle_near(&self.lens, flat, reach / self.lens.scale)?;
        Some((
            self.lens.paper(self.marks.rings[n].centre),
            self.marks.ring_ref(n)?,
        ))
    }

    /// The end of a hole or a shaft seen from any side, whose middle is at a place on the paper.
    pub fn end(&self, at: P) -> Option<ShapeRef> {
        let n = self
            .marks
            .any_middle_at(&self.lens, self.lens.lift(at), FITS / self.lens.scale)?;
        self.marks.ring_ref(n)
    }

    /// The sloped face drawn as the line between two places on the paper.
    pub fn slope(&self, a: P, b: P) -> Option<ShapeRef> {
        let (a, b) = (self.lens.lift(a), self.lens.lift(b));
        let (n, side) = self
            .marks
            .slope_at(&self.lens, (a, b), FITS / self.lens.scale)?;
        self.marks.slope_ref(n, side)
    }

    /// A corner or the middle of a circle right at a place on the paper.
    pub fn at(&self, p: P) -> Option<ShapeRef> {
        stands_on(p, &self.marks, &self.lens)
    }

    /// The corner or the middle of a hole nearest a place on the paper, within reach.
    pub fn near(&self, p: P, reach: f64) -> Option<ShapeRef> {
        let far = |q: [f64; 3]| apart(self.lens.paper(q), p);
        let hole = self.middle(p, reach);
        let corners = self.marks.shape()?.vertices().ok()?;
        let corner = corners
            .iter()
            .filter_map(|c| c.centre().ok())
            .map(far)
            .fold(f64::INFINITY, f64::min);
        if let Some((q, r)) = hole
            && apart(q, p) < corner
        {
            return Some(r);
        }
        if corner > reach {
            return None;
        }
        let at = corners
            .iter()
            .filter_map(|c| c.centre().ok())
            .find(|c| far(*c) <= corner)?;
        self.at(self.lens.paper(at))
    }

    /// The sloped face drawn as the line nearest a place on the paper, within reach.
    pub fn slope_near(&self, p: P, reach: f64) -> Option<ShapeRef> {
        let at = self.lens.lift(p);
        let far = |l: &(P, P)| crate::circles::distance_to_piece(at, *l);
        let near = self
            .marks
            .slopes_all(&self.lens)
            .into_iter()
            .map(|l| far(&l))
            .fold(f64::INFINITY, f64::min);
        if near > reach / self.lens.scale {
            return None;
        }
        let (n, side) = self
            .marks
            .slopes_where(&self.lens, |l| far(l) <= near + 1e-6)?;
        self.marks.slope_ref(n, side)
    }

    /// The end of a hole or a shaft nearest a place on the paper, within reach.
    pub fn end_near(&self, p: P, reach: f64) -> Option<ShapeRef> {
        let at = self.lens.lift(p);
        let near = self
            .marks
            .rings
            .iter()
            .filter(|r| r.whole)
            .map(|r| self.lens.flat(r.centre))
            .min_by(|a, b| apart(*a, at).total_cmp(&apart(*b, at)))
            .filter(|c| apart(*c, at) <= reach / self.lens.scale)?;
        let n = self.marks.any_middle_at(&self.lens, near, 1e-6)?;
        self.marks.ring_ref(n)
    }

    /// A note with its references just made, put where they are. `None` when one of them does not
    /// hold it (a circle seen from the side, two ends in one place).
    pub fn settle(&self, n: &Annotation, path: &Path, variant: Option<&str>) -> Option<Annotation> {
        let m = Model {
            then: Then::new(None, Rc::clone(&self.marks), false),
            shape: self.marks.shape()?.clone(),
            path: path.to_path_buf(),
            variant: variant.map(str::to_owned),
        };
        match settle_note(n, &m, &self.lens, &self.lens, false) {
            Fate::Holds(b) => {
                let mut n = *b;
                n.sick = false;
                mark(&mut n.extra, None);
                Some(n)
            }
            _ => None,
        }
    }

    /// How deep the hole of a circle is.
    pub fn depth(&self, r: &ShapeRef) -> Option<f64> {
        self.marks.depth_of(find_in(&self.marks, r)?)
    }
}

/// Leave a marked thing as it stands because somebody says it is right: the mark goes, and with it
/// what it was tied to and lost.
pub(crate) fn accept_note(n: &mut Annotation) {
    n.sick = false;
    mark(&mut n.extra, None);
    n.anchors.iter_mut().for_each(|a| *a = None);
    if let Some(Value::Object(auto)) = n.extra.get_mut(AUTO)
        && auto.contains_key("measured")
    {
        // (the depth it says is a person's word now)
        auto.remove("measured");
    }
}

/// The same for the cut line of a section or the circle of a detail.
pub(crate) fn accept_view(v: &mut View) {
    v.extra.remove(TIE);
    mark(&mut v.extra, None);
}

/// The same for a hole table: its rows are now a person's.
pub(crate) fn accept_table(t: &mut Table) {
    mark(&mut t.extra, None);
}

/// Mark what is tied to nothing on a view that is to be looked at from another side, or that is to
/// show another variant: nobody can know whether it still says what it said.
pub(crate) fn doubt(sheet: &mut Sheet, views: &[i64]) {
    for n in sheet
        .annotations
        .iter_mut()
        .filter(|n| views.contains(&n.view) && follows(n) && !tied(n))
    {
        mark(&mut n.extra, Some(NOT_TIED));
    }
}

/// Which circle of a model a reference just made on it is.
fn find_in(marks: &Rc<Marks>, r: &ShapeRef) -> Option<usize> {
    Then::new(None, Rc::clone(marks), false).find(r)
}

/// Keep with the base view what its model has, so that what is tied to it now can be found later.
pub(crate) fn remember(d: &mut Drawing, origin: i64, marks: &Marks) {
    if let Some(v) = view_mut(d, origin) {
        v.extra.insert(KNOWN.into(), marks.to_json());
    }
}

/// Whether what the drawing keeps about a model is about the model as it is now (or nothing is
/// kept), so that a new tie can join the ones that are there.
pub(crate) fn up_to_date(d: &Drawing, origin: i64, marks: &Marks) -> bool {
    d.sheets
        .iter()
        .flat_map(|s| &s.views)
        .find(|v| v.id == origin)
        .and_then(|v| v.extra.get(KNOWN))
        .is_none_or(|k| k.get("sig").and_then(Value::as_str) == Some(marks.sig.as_str()))
}

fn view_mut(d: &mut Drawing, id: i64) -> Option<&mut View> {
    d.sheets
        .iter_mut()
        .flat_map(|s| s.views.iter_mut())
        .find(|v| v.id == id)
}

fn through_middle(v: &View) -> bool {
    v.cut.len() >= 4
        && Line::through((v.cut[0], v.cut[1]), (v.cut[2], v.cut[3]))
            .is_some_and(|l| l.off((0.0, 0.0)).abs() <= FITS)
}

/// Tie the cut line of a section to the holes whose middles it goes through, or else to the middle
/// of the view when it goes through that. Gives whether it is tied.
pub(crate) fn tie_cut(v: &mut View, marks: &Marks, parent: &Lens) -> bool {
    v.extra.remove(TIE);
    mark(&mut v.extra, None);
    if v.cut.len() < 4 {
        return false;
    }
    let (a, b) = ((v.cut[0], v.cut[1]), (v.cut[2], v.cut[3]));
    let Some(line) = Line::through(a, b) else {
        return false;
    };
    let mut on: Vec<(f64, usize)> = Vec::new();
    for (n, r) in marks.rings.iter().enumerate().filter(|(_, r)| r.whole) {
        let p = parent.paper(r.centre);
        if line.off(p).abs() > FITS {
            continue;
        }
        // seen as a circle, or with its axis along the cut
        let tip: [f64; 3] = std::array::from_fn(|i| r.centre[i] + r.dir[i]);
        let q = parent.paper(tip);
        if !parent.faces(r.dir) && line.off(q).abs() > FITS {
            continue;
        }
        let t = line.along(p);
        if on.iter().all(|(u, _)| (u - t).abs() > FITS) {
            on.push((t, n));
        }
    }
    // (a handful tells the line as well as a hundred: the ones furthest apart)
    on.sort_by(|x, y| x.0.total_cmp(&y.0));
    if on.len() > 6 {
        on.drain(3..on.len() - 3);
    }
    let refs: Vec<Value> = on
        .iter()
        .filter_map(|(_, n)| marks.ring_ref(*n))
        .map(|r| r.to_json())
        .collect();
    if !refs.is_empty() {
        v.extra
            .insert(TIE.into(), json!({"on": "holes", "refs": refs}));
        return true;
    }
    if through_middle(v) {
        v.extra.insert(TIE.into(), json!({"on": "middle"}));
        return true;
    }
    false
}

/// Tie the circle of a detail to what it is drawn round: the middle of the hole or the corner in it
/// nearest to its own middle, from which it then keeps its distance. `strict` ties it only when
/// there is one such place inside it, or one right at its middle.
pub(crate) fn tie_circle(
    v: &mut View,
    marks: &Marks,
    shape: &Shape,
    parent: &Lens,
    strict: bool,
) -> bool {
    v.extra.remove(TIE);
    mark(&mut v.extra, None);
    if v.centre.len() < 2 {
        return false;
    }
    let middle = (v.centre[0], v.centre[1]);
    let mut found: Vec<(f64, P, ShapeRef)> = Vec::new();
    let mut add = |p: P, r: &dyn Fn() -> Option<ShapeRef>| {
        let d = apart(p, middle);
        if d <= v.radius
            && found.iter().all(|(_, q, _)| apart(*q, p) > FITS)
            && let Some(r) = r()
        {
            found.push((d, p, r));
        }
    };
    for (n, r) in marks.rings.iter().enumerate() {
        if r.whole && parent.faces(r.dir) {
            add(parent.paper(r.centre), &|| marks.ring_ref(n));
        }
    }
    for (n, c) in shape.vertices().unwrap_or_default().iter().enumerate() {
        if let Ok(at) = c.centre() {
            add(parent.paper(at), &|| {
                ShapeRef::capture(c, RefKind::Vertex, n, Some(shape)).ok()
            });
        }
    }
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    let Some((d, p, r)) = found.first() else {
        return false;
    };
    if strict && found.len() > 1 && *d > FITS {
        return false;
    }
    let k = parent.scale;
    v.extra.insert(
        TIE.into(),
        json!({"on": if r.kind == RefKind::Vertex { "corner" } else { "hole" }, "ref": r.to_json(),
               "offset": [(middle.0 - p.0) / k, (middle.1 - p.1) / k]}),
    );
    true
}

/// A straight line on the paper.
struct Line {
    from: P,
    u: P,
}

impl Line {
    fn through(a: P, b: P) -> Option<Line> {
        let l = apart(a, b);
        (l > 1e-9).then(|| Line {
            from: a,
            u: ((b.0 - a.0) / l, (b.1 - a.1) / l),
        })
    }
    fn along(&self, p: P) -> f64 {
        (p.0 - self.from.0) * self.u.0 + (p.1 - self.from.1) * self.u.1
    }
    /// How far a point is to the left of it.
    fn off(&self, p: P) -> f64 {
        (p.1 - self.from.1) * self.u.0 - (p.0 - self.from.0) * self.u.1
    }
    fn at(&self, along: f64) -> P {
        (
            self.from.0 + self.u.0 * along,
            self.from.1 + self.u.1 * along,
        )
    }
}

/// Put the points of a view's notes, and the cut lines and circles its sections and details have
/// on it, where they belong when the scale of the view goes from one number to another. (What is
/// tied is placed from the model; this is for what is not.)
pub(crate) fn rescale(sheet: &mut Sheet, view: i64, factor: f64) {
    let tables: Vec<i64> = sheet
        .tables
        .iter()
        .filter(|t| t.kind == HOLE_TABLE)
        .map(|t| t.id)
        .collect();
    for n in sheet
        .annotations
        .iter_mut()
        .filter(|n| n.view == view && (follows(n) || tables.contains(&n.owner)))
    {
        for c in n.points.iter_mut().flatten() {
            *c *= factor;
        }
    }
    for t in sheet
        .tables
        .iter_mut()
        .filter(|t| t.view == view && t.kind == HOLE_TABLE)
    {
        for c in &mut t.origin {
            *c *= factor;
        }
    }
    for v in sheet.views.iter_mut().filter(|v| v.parent == view) {
        if v.kind == SECTION {
            for c in &mut v.cut {
                *c *= factor;
            }
        } else if v.kind == DETAIL {
            for c in &mut v.centre {
                *c *= factor;
            }
            v.radius *= factor;
        }
    }
}

// ------------------------------------------------------------------ one update

/// A model of the sheets, as one update knows it.
struct Model {
    then: Then,
    shape: Shape,
    path: PathBuf,
    variant: Option<String>,
}

/// What one run of the generator needs to know to move the notes with the model.
pub(crate) struct Follow {
    /// The lines and lenses of the views before they were drawn again.
    before: State,
    lenses: HashMap<i64, Lens>,
    hashes: IndexMap<String, String>,
    models: HashMap<i64, Option<Rc<Model>>>,
    /// The views drawn again in this run.
    pub fresh: HashSet<i64>,
    /// Sections and details whose place on the parent has been seen to.
    placed: HashSet<i64>,
}

impl Follow {
    pub fn start(doc: &Drawing, state: &State, force: bool) -> Follow {
        let mut lenses = HashMap::new();
        let mut before = State::new();
        // (nothing is drawn again when every view has its lines and nobody asks: the usual case)
        let redraws = force
            || doc
                .sheets
                .iter()
                .flat_map(|s| &s.views)
                .any(|v| state.get(&v.id).is_none_or(|s| s.projection.is_none()));
        if redraws {
            before = state.clone();
            for s in &doc.sheets {
                for v in &s.views {
                    if let Some(l) = Lens::of(doc, s, v, state) {
                        lenses.insert(v.id, l);
                    }
                }
            }
        }
        Follow {
            before,
            lenses,
            hashes: doc.hashes.clone(),
            models: HashMap::new(),
            fresh: HashSet::new(),
            placed: HashSet::new(),
        }
    }
}

/// What came of one note.
enum Fate {
    /// Its references as they are now, and what changes on it.
    Holds(Box<Annotation>),
    Lost,
    /// It is where it belongs, but something typed on it may no longer be true.
    Doubt(Box<Annotation>, &'static str),
    /// It has a point tied to nothing; the note with the points that could be placed.
    Loose(Box<Annotation>),
}

fn model_view(sheet: &Sheet, doc: &Drawing, view: i64) -> Option<i64> {
    Some(doc.view_model(sheet, sheet.view(view)?)?.id)
}

impl Generator {
    /// The model a base view shows, just as it is drawn: folded, flat or pulled apart.
    pub(crate) fn drawn_model(&mut self, origin: &View, base: &Path) -> Option<Loaded> {
        if origin.reference.path.is_empty() || base.as_os_str().is_empty() {
            return None;
        }
        let path = origin.reference.resolve(base).filter(|p| p.exists())?;
        let variant = origin.variant();
        let shape = match origin.fx().exploded {
            Some((name, t)) => {
                crate::fx::exploded_parts(&mut self.library, &path, variant, &name, t)
                    .map(|p| Some(crate::fx::exploded_shape(&p)))
            }
            None if crate::flatview::is_flat(origin) => {
                crate::flatview::flat_shape(&path, variant).map(Some)
            }
            None => self
                .library
                .shape_posed(&path, 0, &Map::new(), variant)
                .map_err(|e| e.0),
        };
        Some(Loaded {
            shape,
            document: None,
            path,
        })
    }

    /// What a body has to tie notes to, read once for as long as the body stays the same.
    pub(crate) fn marks_of(&mut self, shape: &Shape) -> Option<Rc<Marks>> {
        if let Some((s, m)) = &self.seen
            && s.same_as(shape)
        {
            return Some(Rc::clone(m));
        }
        let m = Rc::new(Marks::of(shape).ok()?);
        self.seen = Some((shape.clone(), Rc::clone(&m)));
        Some(m)
    }

    /// The model of a base view and what became of what it had: from what this run has loaded, or
    /// loaded for it when old notes are being tied.
    fn model_then(
        &mut self,
        doc: &Drawing,
        sheet: &Sheet,
        origin: i64,
        models: &Models,
        follow: &mut Follow,
        base: &Path,
    ) -> Option<Rc<Model>> {
        if let Some(m) = follow.models.get(&origin) {
            return m.clone();
        }
        let view = sheet.view(origin)?;
        let own;
        let loaded = match models.get(&origin) {
            Some(l) => l,
            None if self.adopt => {
                own = self.drawn_model(view, base)?;
                &own
            }
            None => return None,
        };
        let made = match &loaded.shape {
            Ok(Some(shape)) => self.marks_of(shape).map(|now| {
                let was = view.extra.get(KNOWN).and_then(Marks::from_json);
                let key = key_for(&loaded.path);
                let known = |h: &IndexMap<String, String>| {
                    h.get(&key)
                        .or_else(|| h.get(&portable_key(&loaded.path, base)))
                        .cloned()
                };
                let (old, new) = (known(&follow.hashes), known(&doc.hashes));
                Rc::new(Model {
                    then: Then::new(was, now, old.is_some() && old != new),
                    shape: shape.clone(),
                    path: loaded.path.clone(),
                    variant: view.variant().map(str::to_owned),
                })
            }),
            _ => None,
        };
        follow.models.insert(origin, made.clone());
        made
    }

    /// Before a section or a detail is drawn: put its cut line or its circle where what it is tied
    /// to now is on the parent.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn place_on_parent(
        &mut self,
        doc: &mut Drawing,
        sid: i64,
        vid: i64,
        state: &State,
        models: &Models,
        follow: &mut Follow,
        base: &Path,
    ) {
        let Some(sheet) = doc.sheet(sid) else { return };
        let Some(view) = sheet.view(vid) else { return };
        if !matches!(view.kind.as_str(), SECTION | DETAIL) || !follow.fresh.contains(&view.parent) {
            return;
        }
        let (Some(parent), Some(origin)) = (sheet.view(view.parent), model_view(sheet, doc, vid))
        else {
            return;
        };
        let Some(now) = Lens::of(doc, sheet, parent, state) else {
            return;
        };
        let old = follow
            .lenses
            .get(&parent.id)
            .cloned()
            .unwrap_or_else(|| now.clone());
        let Some(m) = self.model_then(doc, sheet, origin, models, follow, base) else {
            return;
        };
        let mut v = view.clone();
        follow.placed.insert(vid);
        if !v.extra.contains_key(TIE) {
            if !m.then.changed && !self.adopt || view_why(&v).is_some() {
                return;
            }
            // an older drawing: what stands on the model where the line or the circle is drawn
            let mut on = v.clone();
            shift_view(&mut on, &old, &now);
            let found = if v.kind == DETAIL {
                tie_circle(&mut on, &m.then.now, &m.shape, &now, true)
            } else if tie_cut(&mut on, &m.then.now, &now) && on.extra[TIE]["on"] == "holes" {
                stretch(&mut on, &old, &now, &v.cut);
                true
            } else if through_middle(&v) {
                // it stays in the middle of the view, whatever the part has become
                on.cut.clone_from(&v.cut);
                on.extra.insert(TIE.into(), json!({"on": "middle"}));
                stretch(&mut on, &old, &now, &v.cut);
                true
            } else {
                false
            };
            if !found {
                // (it is left where it stands on the paper)
                on = v.clone();
                mark(&mut on.extra, m.then.changed.then_some(NOT_TIED));
            }
            v = on;
        } else if !hold_view(&mut v, &m, &old, &now, true) {
            v = doc
                .sheet(sid)
                .and_then(|s| s.view(vid))
                .cloned()
                .unwrap_or(v);
            mark(&mut v.extra, Some(LOST));
        }
        if let Some(slot) = view_mut(doc, vid) {
            *slot = v;
        }
    }

    /// Put everything written on the sheet's views back where its geometry now is, and mark what
    /// can no longer be told. A note that has lost what it was made on is left on the sheet:
    /// silently deleting somebody's dimension is a far worse answer than showing it in red.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reanchor(
        &mut self,
        doc: &mut Drawing,
        sid: i64,
        state: &State,
        models: &Models,
        report: &mut DrawingReport,
        follow: &mut Follow,
        base: &Path,
    ) {
        let count = doc.sheet(sid).map_or(0, |s| s.annotations.len());
        for n in 0..count {
            let Some(sheet) = doc.sheet(sid) else { return };
            let note = &sheet.annotations[n];
            if !note.anchored() && !follows(note) {
                continue;
            }
            let Some(view) = sheet.view(note.view) else {
                if note.anchored() {
                    note_mut(doc, sid, n).sick = true;
                }
                continue;
            };
            let Some(origin) = doc.view_model(sheet, view).map(|o| o.id) else {
                continue;
            };
            let Some(m) = self.model_then(doc, sheet, origin, models, follow, base) else {
                continue;
            };
            let Some(now) = Lens::of(doc, sheet, view, state) else {
                continue;
            };
            let old = follow.lenses.get(&view.id).unwrap_or(&now);
            // (one that is marked already is not tied to whatever has come to stand there since)
            let adopt = (m.then.changed || self.adopt) && note_why(note).is_none();
            let fate = settle_note(note, &m, old, &now, adopt);
            let fresh = follow.fresh.contains(&view.id);
            let label = if note.text.is_empty() {
                note.kind.clone()
            } else {
                note.text.clone()
            };
            let was = note.clone();
            let slot = note_mut(doc, sid, n);
            match fate {
                Fate::Holds(b) | Fate::Loose(b) | Fate::Doubt(b, _) if !fresh => {
                    // its lines are still the old ones: only what it is tied to is brought along
                    slot.anchors = b.anchors;
                    if !m.then.changed
                        && let Some(a) = b.extra.get(AUTO)
                    {
                        slot.extra.insert(AUTO.into(), a.clone());
                    }
                    if m.then.changed && follows(&was) && !tied(slot) {
                        mark(&mut slot.extra, Some(NOT_TIED));
                    }
                }
                Fate::Holds(b) => {
                    *slot = *b;
                    slot.sick = false;
                    mark(&mut slot.extra, None);
                }
                Fate::Doubt(b, what) => {
                    *slot = *b;
                    slot.sick = false;
                    mark(&mut slot.extra, Some(what));
                }
                Fate::Loose(b) => {
                    *slot = *b;
                    // (what it is tied to is there; the points that are on nothing stay on the paper)
                    slot.sick = false;
                    if follows(slot) && m.then.changed {
                        mark(&mut slot.extra, Some(NOT_TIED));
                    }
                }
                Fate::Lost => {
                    if !was.sick {
                        report.errors.push(format!(
                            "{label}: what it measured is no longer on the model"
                        ));
                    }
                    slot.sick = true;
                    if follows(slot) {
                        mark(&mut slot.extra, Some(LOST));
                    }
                }
            }
        }
        self.settle_views(doc, sid, state, models, follow, base);
        self.settle_tables(doc, sid, state, models, report, follow, base);
    }

    /// The sections and details that were not drawn again: what they are tied to is brought along,
    /// and those of an older drawing are tied when they are asked about.
    fn settle_views(
        &mut self,
        doc: &mut Drawing,
        sid: i64,
        state: &State,
        models: &Models,
        follow: &mut Follow,
        base: &Path,
    ) {
        let ids: Vec<i64> = doc.sheet(sid).map_or(vec![], |s| {
            s.views
                .iter()
                .filter(|v| view_tied(v).is_some() && !follow.placed.contains(&v.id))
                .map(|v| v.id)
                .collect()
        });
        for vid in ids {
            let Some(sheet) = doc.sheet(sid) else { return };
            let Some(view) = sheet.view(vid) else {
                continue;
            };
            let Some(origin) = model_view(sheet, doc, vid) else {
                continue;
            };
            let Some(parent) = sheet.view(view.parent) else {
                continue;
            };
            let Some(lens) = Lens::of(doc, sheet, parent, state) else {
                continue;
            };
            let Some(m) = self.model_then(doc, sheet, origin, models, follow, base) else {
                continue;
            };
            let mut v = view.clone();
            if v.extra.contains_key(TIE) {
                if m.then.changed && !hold_view(&mut v, &m, &lens, &lens, false) {
                    mark(&mut v.extra, Some(LOST));
                }
            } else if m.then.changed {
                mark(&mut v.extra, Some(NOT_TIED));
            } else if self.adopt && view_why(&v).is_none() {
                if v.kind == SECTION {
                    tie_cut(&mut v, &m.then.now, &lens);
                } else {
                    tie_circle(&mut v, &m.then.now, &m.shape, &lens, true);
                }
            }
            if let Some(slot) = view_mut(doc, vid) {
                *slot = v;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn settle_tables(
        &mut self,
        doc: &mut Drawing,
        sid: i64,
        state: &State,
        models: &Models,
        report: &mut DrawingReport,
        follow: &mut Follow,
        base: &Path,
    ) {
        let count = doc.sheet(sid).map_or(0, |s| s.tables.len());
        for n in 0..count {
            let Some(sheet) = doc.sheet(sid) else { return };
            let t = &sheet.tables[n];
            if t.kind != HOLE_TABLE {
                continue;
            }
            let Some(view) = sheet.view(t.view) else {
                continue;
            };
            let Some(origin) = doc.view_model(sheet, view).map(|o| o.id) else {
                continue;
            };
            let Some(m) = self.model_then(doc, sheet, origin, models, follow, base) else {
                continue;
            };
            let Some(now) = Lens::of(doc, sheet, view, state) else {
                continue;
            };
            let old = follow
                .lenses
                .get(&view.id)
                .cloned()
                .unwrap_or_else(|| now.clone());
            let fresh = follow.fresh.contains(&view.id);
            let circles = |s: &State| -> Vec<Round> {
                s.get(&view.id)
                    .and_then(|v| v.projection.as_ref())
                    .map(rounds_of)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(Round::full)
                    .collect()
            };
            let (then, here) = (circles(&follow.before), circles(state));
            let then = if then.is_empty() { here.clone() } else { then };
            let mut t = t.clone();
            let mut tags: Vec<Annotation> = sheet
                .annotations
                .iter()
                .filter(|a| a.owner == t.id)
                .cloned()
                .collect();
            let had_auto = t.extra.contains_key(AUTO);
            if !had_auto && !(m.then.changed || self.adopt) {
                continue;
            }
            let said = settle_table(&mut t, &mut tags, &m, &old, &now, (&then, &here), fresh);
            report.changed.extend(said);
            let id = t.id;
            for tag in tags.iter_mut().filter(|a| a.id == 0) {
                tag.id = doc.new_id();
            }
            let Some(s) = doc.sheets.iter_mut().find(|s| s.id == sid) else {
                return;
            };
            s.tables[n] = t;
            // the tags stay where they stood among the notes; new ones go last
            s.annotations.retain_mut(|a| {
                if a.owner != id {
                    return true;
                }
                match tags.iter().position(|x| x.id == a.id) {
                    Some(k) => {
                        *a = tags.remove(k);
                        true
                    }
                    None => false,
                }
            });
            s.annotations.extend(tags);
        }
    }

    /// Keep with each base view what its model has now, when something is tied to it.
    pub(crate) fn remember_models(&mut self, doc: &mut Drawing, follow: &Follow) {
        for (origin, m) in &follow.models {
            let Some(m) = m else { continue };
            let wanted = doc.sheets.iter().any(|s| {
                let mine = |v: i64| model_view(s, doc, v) == Some(*origin);
                s.annotations.iter().any(|n| {
                    mine(n.view)
                        && (n
                            .anchors
                            .iter()
                            .flatten()
                            .any(|r| r.kind != RefKind::Vertex)
                            || follows(n) && !tied(n))
                }) || s.views.iter().any(|v| view_tied(v).is_some() && mine(v.id))
                    || s.tables
                        .iter()
                        .any(|t| t.kind == HOLE_TABLE && mine(t.view))
            });
            if wanted {
                remember(doc, *origin, &m.then.now);
            } else if let Some(v) = view_mut(doc, *origin) {
                v.extra.remove(KNOWN);
            }
        }
    }
}

fn note_mut(doc: &mut Drawing, sid: i64, n: usize) -> &mut Annotation {
    let sheet = doc.sheets.iter_mut().find(|s| s.id == sid).expect("listed");
    &mut sheet.annotations[n]
}

// ------------------------------------------------------------------ a note

fn point(p: P) -> Vec<f64> {
    vec![p.0, p.1]
}

fn pair_of(p: Option<&Vec<f64>>) -> Option<P> {
    p.filter(|p| p.len() >= 2).map(|p| (p[0], p[1]))
}

/// Where the thing a reference was made on is now: the middle of a circle, or a corner. The
/// reference is made anew on it.
fn spot_of(r: &mut ShapeRef, m: &Model, lens: &Lens) -> Option<P> {
    if r.kind == RefKind::Vertex {
        let found = r.rebind(&m.shape).ok()??;
        return r
            .resolved
            .then(|| found.centre().ok().map(|c| lens.paper(c)))
            .flatten();
    }
    let n = m.then.find(r)?;
    if r.kind != RefKind::Edge {
        return None;
    }
    *r = m.then.now.ring_ref(n)?;
    Some(lens.paper(m.then.now.rings[n].centre))
}

/// Read one note again from the model as it is now. `old` and `now` are the view before and after;
/// with `adopt` a point that is tied to nothing is tied when one thing fits where it stands.
fn settle_note(note: &Annotation, m: &Model, old: &Lens, now: &Lens, adopt: bool) -> Fate {
    let mut n = note.clone();
    if is_chamfer(&n) && follows(&n) {
        return settle_chamfer(n, m, old, now, adopt);
    }
    let ringed = matches!(n.kind.as_str(), RADIUS | DIAMETER | CENTRE_MARK)
        || n.kind == LEADER && follows(&n)
        || is_tag(&n);
    if ringed {
        let both = n.anchors.iter().filter(|a| a.is_some()).count() >= 2;
        if on_ring(&n).is_none() && adopt && !both {
            adopt_ring(&mut n, m, old);
        }
        if let Some(mut r) = on_ring(&n).cloned() {
            let Some(k) = m.then.find(&r) else {
                return Fate::Lost;
            };
            // (a hole that is turned, or a view that is, shows no circle any more)
            if !now.faces(m.then.now.rings[k].dir) {
                return Fate::Lost;
            }
            let Some(new) = m.then.now.ring_ref(k) else {
                return Fate::Lost;
            };
            r = new;
            n.anchors[0] = Some(r);
            return if place_on_ring(&mut n, m, k, old, now) {
                Fate::Holds(Box::new(n))
            } else {
                Fate::Doubt(Box::new(n), TYPED_DEPTH)
            };
        }
        if !n.anchored() {
            return Fate::Loose(Box::new(n));
        }
    }
    if n.kind == CENTRELINE {
        return settle_centreline(n, m, old, now, adopt);
    }
    // point by point: each is where its corner or the middle of its circle is
    let mut loose = false;
    n.anchors.resize(n.anchors.len().max(n.points.len()), None);
    for k in 0..n.anchors.len() {
        if n.anchors[k].is_none() && adopt && follows(&n) {
            n.anchors[k] = pair_of(n.points.get(k)).and_then(|p| stands_on(p, &m.then.now, old));
        }
        if let Some(r) = &mut n.anchors[k] {
            let Some(p) = spot_of(r, m, now) else {
                return Fate::Lost;
            };
            if k < n.points.len() {
                n.points[k] = point(p);
            } else {
                n.points.push(point(p));
            }
        } else if follows(&n) {
            loose = true;
        }
    }
    // (the list is as long as it was when nothing was added to it)
    if n.anchors
        .iter()
        .skip(note.anchors.len())
        .all(Option::is_none)
    {
        n.anchors.truncate(note.anchors.len());
    }
    if loose {
        Fate::Loose(Box::new(n))
    } else {
        Fate::Holds(Box::new(n))
    }
}

/// A corner or the middle of a circle right at a place on the paper.
fn stands_on(p: P, marks: &Marks, lens: &Lens) -> Option<ShapeRef> {
    let (at, reach) = (lens.lift(p), FITS / lens.scale);
    if let Some(n) = marks.ring_at(lens, at, Want::Any, reach) {
        return marks.ring_ref(n);
    }
    let shape = marks.shape()?;
    let corners = shape.vertices().ok()?;
    let (n, c, _) = corners
        .iter()
        .enumerate()
        .filter_map(|(n, c)| {
            let at3 = c.centre().ok()?;
            (apart(lens.flat(at3), at) <= reach)
                .then(|| (n, c, crate::hlr::dot(at3, lens.frame.out)))
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))?;
    ShapeRef::capture(c, RefKind::Vertex, n, Some(shape)).ok()
}

/// Tie a note of an older drawing to the circle it stands on, when there is one that fits.
fn adopt_ring(n: &mut Annotation, m: &Model, old: &Lens) {
    let Some(first) = pair_of(n.points.first()) else {
        return;
    };
    let k = old.scale;
    let (centre, radius) = match n.kind.as_str() {
        RADIUS | DIAMETER => {
            let Some(rim) = pair_of(n.points.get(1)) else {
                return;
            };
            let (c, r) = (old.lift(first), old.lift(rim));
            (c, Some(apart(c, r)))
        }
        CENTRE_MARK if n.shape == "mark" && n.value > EXTENSION => {
            (old.lift(first), Some((n.value - EXTENSION) / k))
        }
        LEADER => {
            let r = n.value / 2.0;
            let tip = old.lift(first);
            ((tip.0 - r * TIP, tip.1 - r * TIP), Some(r))
        }
        _ => (old.lift(first), None),
    };
    let want = radius.map_or(Want::Any, Want::Rather);
    let Some(ring) = m.then.now.ring_at(old, centre, want, FITS / k) else {
        return;
    };
    let Some(r) = m.then.now.ring_ref(ring) else {
        return;
    };
    n.anchors = vec![Some(r)];
    // the words the program wrote are told from typed ones
    if n.kind == LEADER && !n.extra.contains_key(AUTO) {
        let auto = match read_hole_words(&n.text, n.value) {
            Some((tapped, depth)) => {
                // (a depth is the model's when the model still says the same)
                let measured = m.then.now.depth_of(ring);
                hole_auto(Some(&n.text), tapped, depth, measured)
            }
            None => hole_auto(None, false, None, None),
        };
        set_auto(n, auto);
    }
    if n.kind == CENTRE_MARK && n.shape == "mark" && radius.is_some() {
        set_auto(n, json!({"of": "mark", "arms": n.value}));
    }
}

/// Put a note where its circle is now, with the circle's size. False when it says something typed
/// that the hole no longer agrees with.
fn place_on_ring(n: &mut Annotation, m: &Model, ring: usize, old: &Lens, now: &Lens) -> bool {
    let s = &m.then.now.rings[ring];
    let flat = now.flat(s.centre);
    let centre = now.paper(s.centre);
    let radius = s.size * now.scale;
    match n.kind.as_str() {
        RADIUS | DIAMETER => {
            // the rim in the direction it was
            let (a, b) = (
                pair_of(n.points.first()).map(|p| old.lift(p)),
                pair_of(n.points.get(1)).map(|p| old.lift(p)),
            );
            let u = match (a, b) {
                (Some(a), Some(b)) if apart(a, b) > 1e-9 => {
                    let l = apart(a, b);
                    ((b.0 - a.0) / l, (b.1 - a.1) / l)
                }
                _ => (1.0, 0.0),
            };
            n.points = vec![
                point(centre),
                point(now.lay((flat.0 + u.0 * s.size, flat.1 + u.1 * s.size))),
            ];
            n.anchors.resize(2, None);
        }
        LEADER => {
            n.points = vec![point(now.lay(rim_tip(flat, s.size)))];
            n.value = 2.0 * s.size;
            return hole_text(n, m, ring);
        }
        _ => {
            n.points = vec![point(centre)];
            let auto = n.extra.get(AUTO).cloned().unwrap_or(Value::Null);
            // arms and a lean the program chose go with the size of the circle; a person's stay
            let same = |v: Option<f64>, w: f64| v.is_some_and(|v| (v - w).abs() < 1e-6);
            if n.kind == CENTRE_MARK && same(auto["arms"].as_f64(), n.value) {
                n.value = radius + EXTENSION;
                n.extra[AUTO]["arms"] = json!(n.value);
            }
            if is_tag(n)
                && n.offset.len() >= 2
                && same(auto["lean"].as_f64(), n.offset[0])
                && same(auto["lean"].as_f64(), n.offset[1])
            {
                let lean = tag_lean(radius);
                n.offset = vec![lean, lean];
                n.extra[AUTO]["lean"] = json!(lean);
            }
        }
    }
    true
}

/// Write the words of a hole note again from the hole, unless they were typed. A depth that was the
/// hole's own goes with it. One that was typed is said as it was typed; false when the hole has
/// another depth than it had then, so that nobody can tell whether it is still right.
fn hole_text(n: &mut Annotation, m: &Model, ring: usize) -> bool {
    let Some(auto) = n.extra.get(AUTO).cloned() else {
        return true;
    };
    // (typed words stay; the program's own are kept up to date behind them, for when they go)
    let Some(own) = auto["text"].as_str().map(|t| t == n.text) else {
        return true;
    };
    let tapped = auto["tapped"] == true;
    let (depth, was) = (auto["depth"].as_f64(), auto["measured"].as_f64());
    let is = m.then.now.depth_of(ring);
    let s = &m.then.now.rings[ring];
    let threads = threads_of(&m.path, m.variant.as_deref());
    let thread = threads.iter().find(|t| t.is_at(s.centre, s.dir, s.size));
    let near = |a: Option<f64>, b: Option<f64>| match (a, b) {
        (Some(a), Some(b)) => (a - b).abs() < 0.005,
        (None, None) => true,
        _ => false,
    };
    let (depth, measured, sure) = if depth.is_none() || thread.is_some() {
        (depth, is, true)
    } else if was.is_some() && near(depth, was) {
        // (a hole whose depth can no longer be read keeps the words, and the doubt)
        (is.or(depth), is.or(was), is.is_some())
    } else {
        (depth, was, near(was, is))
    };
    let words = hole_words(2.0 * s.size, thread, tapped, depth);
    set_auto(n, hole_auto(Some(&words), tapped, depth, measured));
    if own {
        n.text = words;
    }
    sure || !own
}

fn settle_chamfer(mut n: Annotation, m: &Model, old: &Lens, now: &Lens, adopt: bool) -> Fate {
    let Some(tip) = pair_of(n.points.first()) else {
        return Fate::Loose(Box::new(n));
    };
    let marks = &m.then.now;
    let mut face = n.anchors.first().cloned().flatten();
    if face.is_none() && adopt {
        // an older note kept only the middle of the edge and the words
        let at = old.lift(tip);
        let found = marks.slopes_where(old, |l| {
            apart(((l.0.0 + l.1.0) / 2.0, (l.0.1 + l.1.1) / 2.0), at) <= FITS / old.scale
        });
        if let Some((k, side)) = found {
            face = marks.slope_ref(k, side);
            let words = marks
                .slope_lines(k, old)
                .get(side)
                .and_then(|l| legs(*l))
                .map(|(dx, dy)| chamfer_words(dx, dy).unwrap_or_default());
            let own = words.as_deref() == Some(n.text.as_str());
            let auto = chamfer_auto(own.then_some(n.text.as_str()));
            set_auto(&mut n, auto);
        }
    }
    let Some(r) = face else {
        return Fate::Loose(Box::new(n));
    };
    let side = r
        .extra
        .get("side")
        .and_then(Value::as_u64)
        .map_or(0, |s| s as usize);
    let line = m
        .then
        .find(&r)
        .and_then(|k| Some((k, *marks.slope_lines(k, now).get(side)?)));
    let Some((k, l)) = line else {
        return Fate::Lost;
    };
    let Some(words) = legs(l).and_then(|(dx, dy)| chamfer_words(dx, dy)) else {
        return Fate::Lost;
    };
    n.anchors = vec![marks.slope_ref(k, side)];
    let (a, b) = (now.lay(l.0), now.lay(l.1));
    n.points = vec![vec![(a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0]];
    if let Some(own) = auto_text(&n).map(|t| t == n.text) {
        set_auto(&mut n, chamfer_auto(Some(&words)));
        if own {
            n.text = words;
        }
    }
    Fate::Holds(Box::new(n))
}

pub(crate) fn chamfer_auto(text: Option<&str>) -> Value {
    text.map_or_else(
        || json!({"of": "chamfer"}),
        |t| json!({"of": "chamfer", "text": t}),
    )
}

/// The legs of a sloped line along the paper's axes, in model millimetres.
fn legs(l: (P, P)) -> Option<(f64, f64)> {
    let d = ((l.0.0 - l.1.0).abs(), (l.0.1 - l.1.1).abs());
    (d.0.is_finite() && d.1.is_finite()).then_some(d)
}

/// The two places a centre line runs between, inside its overhang.
pub(crate) fn inner_ends(a: P, b: P) -> Option<(P, P)> {
    let line = Line::through(a, b)?;
    let l = line.along(b);
    (l > 2.0 * EXTENSION).then(|| (line.at(EXTENSION), line.at(l - EXTENSION)))
}

fn settle_centreline(mut n: Annotation, m: &Model, old: &Lens, now: &Lens, adopt: bool) -> Fate {
    let ends = pair_of(n.points.first()).zip(pair_of(n.points.get(1)));
    let held = |n: &Annotation| n.anchors.iter().filter(|a| a.is_some()).count() >= 2;
    if !held(&n)
        && adopt
        && let Some((a, b)) = ends.and_then(|(a, b)| inner_ends(a, b))
    {
        let end = |p: P| {
            let k = m
                .then
                .now
                .any_middle_at(old, old.lift(p), FITS / old.scale)?;
            m.then.now.ring_ref(k)
        };
        let found = vec![end(a), end(b)];
        if found.iter().all(Option::is_some) {
            n.anchors = found;
        }
    }
    if !held(&n) {
        return Fate::Loose(Box::new(n));
    }
    let mut at = Vec::new();
    for r in n.anchors.iter_mut().flatten().take(2) {
        match spot_of(r, m, now) {
            Some(p) => at.push(p),
            None => return Fate::Lost,
        }
    }
    let Some(line) = Line::through(at[0], at[1]) else {
        return Fate::Lost;
    };
    n.points = vec![
        point(line.at(-EXTENSION)),
        point(line.at(line.along(at[1]) + EXTENSION)),
    ];
    Fate::Holds(Box::new(n))
}

// ------------------------------------------------------------------ a cut line and a circle

/// Put a cut line or a circle where the place of the model it stood on now is.
fn shift_view(v: &mut View, old: &Lens, now: &Lens) {
    let list = if v.kind == SECTION {
        &mut v.cut
    } else {
        &mut v.centre
    };
    for c in list.as_chunks_mut::<2>().0 {
        let q = now.lay(old.lift((c[0], c[1])));
        (c[0], c[1]) = q;
    }
}

/// Let a cut line that runs level or upright reach as far past the lines of the view as it did.
/// `was` is the line as it was drawn.
fn stretch(v: &mut View, old: &Lens, now: &Lens, was: &[f64]) {
    let (dx, dy) = ((v.cut[2] - v.cut[0]).abs(), (v.cut[3] - v.cut[1]).abs());
    let axis = if dy < 1e-6 {
        0
    } else if dx < 1e-6 {
        1
    } else {
        return;
    };
    let side = |b: (f64, f64, f64, f64)| if axis == 0 { (b.0, b.2) } else { (b.1, b.3) };
    let ((lo, hi), (lo2, hi2)) = (side(old.bounds), side(now.bounds));
    for k in [axis, axis + 2] {
        let t = was[k];
        if t <= lo + 1e-6 {
            v.cut[k] = lo2 + (t - lo);
        } else if t >= hi - 1e-6 {
            v.cut[k] = hi2 + (t - hi);
        }
    }
}

/// Find again what a section or a detail is tied to, and with `place` put it there. False when it
/// is not to be found, or when the holes a cut line went through are no longer in line.
fn hold_view(v: &mut View, m: &Model, old: &Lens, now: &Lens, place: bool) -> bool {
    let tie = v.extra.get(TIE).cloned().unwrap_or(Value::Null);
    if v.kind == DETAIL {
        let mut r = ShapeRef::from_json(&tie["ref"]);
        let Some(p) = spot_of(&mut r, m, now) else {
            return false;
        };
        v.extra[TIE]["ref"] = r.to_json();
        if place {
            let off = |i: usize| tie["offset"][i].as_f64().unwrap_or(0.0) * now.scale;
            v.centre = vec![p.0 + off(0), p.1 + off(1)];
            mark(&mut v.extra, None);
        }
        return true;
    }
    if v.cut.len() < 4 {
        return false;
    }
    let was = v.cut.clone();
    let (a, b) = ((was[0], was[1]), (was[2], was[3]));
    let Some(line) = Line::through(a, b) else {
        return false;
    };
    if tie["on"] == "middle" {
        if place {
            stretch(v, old, now, &was);
            mark(&mut v.extra, None);
        }
        return true;
    }
    let refs: Vec<ShapeRef> = tie["refs"]
        .as_array()
        .map(|a| a.iter().map(ShapeRef::from_json).collect())
        .unwrap_or_default();
    let mut found: Vec<(ShapeRef, P)> = Vec::new();
    for mut r in refs {
        // (a hole that is gone leaves the line to the others it went through)
        if let Some(p) = spot_of(&mut r, m, now) {
            found.push((r, p));
        }
    }
    let Some(first) = found.first().map(|f| f.1) else {
        return false;
    };
    let level = line.u.0.abs() < 1e-9 || line.u.1.abs() < 1e-9;
    // a level or upright line stays level or upright; a sloping one goes through its holes
    let last = found.last().map_or(first, |f| f.1);
    let through = if level {
        None
    } else {
        Line::through(first, last)
    }
    .unwrap_or(Line {
        from: first,
        u: line.u,
    });
    if found.iter().any(|(_, p)| through.off(*p).abs() > FITS) {
        return false;
    }
    let list: Vec<Value> = found.iter().map(|(r, _)| r.to_json()).collect();
    v.extra[TIE]["refs"] = json!(list);
    if place {
        // the ends keep their places along the line, seen from the model
        let ends = [a, b].map(|e| through.at(through.along(now.lay(old.lift(e)))));
        v.cut = vec![ends[0].0, ends[0].1, ends[1].0, ends[1].1];
        stretch(v, old, now, &was);
        mark(&mut v.extra, None);
    }
    true
}

// ------------------------------------------------------------------ a hole table

fn read_rows(v: &Value) -> Option<Vec<Vec<String>>> {
    v.as_array()?
        .iter()
        .map(|r| {
            r.as_array()?
                .iter()
                .map(|c| c.as_str().map(str::to_owned))
                .collect()
        })
        .collect()
}

/// Fill a hole table again from the holes the view has now, and see to its tags. Cells somebody
/// typed over are carried along with their hole. Gives what there is to say about it. `circles`
/// are the holes of the view before and now. A tag that is new has no id yet.
#[allow(clippy::too_many_arguments)]
fn settle_table(
    t: &mut Table,
    tags: &mut Vec<Annotation>,
    m: &Model,
    old: &Lens,
    now: &Lens,
    circles: (&[Round], &[Round]),
    fresh: bool,
) -> Vec<String> {
    let marks = &m.then.now;
    let auto = t.extra.get(AUTO).cloned();
    let old_origin = pair_of(Some(&t.origin)).unwrap_or((old.bounds.0, old.bounds.1));
    let on_ring_of = |r: &Round, lens: &Lens| -> Option<ShapeRef> {
        let want = Want::Exactly(r.radius / lens.scale);
        let n = marks.ring_at(lens, lens.lift(r.centre), want, FITS / lens.scale)?;
        marks.ring_ref(n)
    };
    // what the program had written, and which hole each row was
    let (made, holes): (Vec<Vec<String>>, Vec<Option<ShapeRef>>) = match &auto {
        Some(a) => (
            read_rows(&a["rows"]).unwrap_or_default(),
            a["holes"]
                .as_array()
                .map(|l| {
                    l.iter()
                        .map(|r| (!r.is_null()).then(|| ShapeRef::from_json(r)))
                        .collect()
                })
                .unwrap_or_default(),
        ),
        None => {
            let l = listing(circles.0, old.scale, old_origin);
            let holes = l.iter().map(|h| on_ring_of(&h.round, old)).collect();
            (l.into_iter().map(|h| h.row).collect(), holes)
        }
    };
    // where the origin is now
    let datum = auto
        .as_ref()
        .and_then(|a| a.get("datum"))
        .cloned()
        .or_else(|| {
            let corner = (old.bounds.0, old.bounds.1);
            if apart(corner, old_origin) <= FITS {
                Some(json!({"on": "corner"}))
            } else {
                stands_on(old_origin, marks, old)
                    .map(|r| json!({"on": "point", "ref": r.to_json()}))
            }
        });
    let mut datum_lost = false;
    let (origin, datum) = match datum {
        Some(d) if d["on"] == "corner" => ((now.bounds.0, now.bounds.1), Some(d)),
        Some(d) => {
            let mut r = ShapeRef::from_json(&d["ref"]);
            match spot_of(&mut r, m, now) {
                Some(p) => (p, Some(json!({"on": "point", "ref": r.to_json()}))),
                None => {
                    datum_lost = true;
                    (now.lay(old.lift(old_origin)), Some(d))
                }
            }
        }
        None => (now.lay(old.lift(old_origin)), None),
    };
    if !fresh {
        // the view still shows the old holes: only what the table is tied to is brought along
        let holes: Vec<Option<ShapeRef>> = holes
            .iter()
            .map(|r| m.then.find(r.as_ref()?).and_then(|n| marks.ring_ref(n)))
            .collect();
        for tag in tags.iter_mut() {
            adopt_tag(tag, &made, &holes);
        }
        set_table_auto(t, &made, &holes, datum);
        return vec![];
    }
    let list = listing(circles.1, now.scale, origin);
    let refs: Vec<Option<ShapeRef>> = list.iter().map(|h| on_ring_of(&h.round, now)).collect();
    // which row of the new table a hole of the old one has
    let row_now = |r: &ShapeRef| -> Option<usize> {
        let s = &marks.rings[m.then.find(r)?];
        let c = now.paper(s.centre);
        list.iter().position(|h| {
            apart(h.round.centre, c) <= FITS
                && (h.round.radius - s.size * now.scale).abs() <= FITS.max(1e-3 * h.round.radius)
        })
    };
    let went: Vec<Option<usize>> = holes.iter().map(|r| r.as_ref().and_then(row_now)).collect();
    let new_rows: Vec<Vec<String>> = list.iter().map(|h| h.row.clone()).collect();
    let mut trouble = None;
    if t.rows.len() == made.len() && t.rows.iter().zip(&made).all(|(a, b)| a.len() == b.len()) {
        let mut rows = new_rows.clone();
        for (k, (row, auto)) in t.rows.iter().zip(&made).enumerate() {
            for (c, (cell, own)) in row.iter().zip(auto).enumerate() {
                if cell == own {
                    continue;
                }
                match went.get(k).copied().flatten() {
                    Some(to) if c < rows[to].len() => rows[to][c].clone_from(cell),
                    _ => trouble = Some(TYPED),
                }
            }
        }
        let refit = t.widths == fitted_widths(&t.columns, &made, t.text_height);
        t.rows = rows;
        if refit {
            t.widths = fitted_widths(&t.columns, &t.rows, t.text_height);
        }
    } else if new_rows != made {
        // rows were put in or taken out by hand: they are not the program's to change
        trouble = Some(TYPED);
    }
    if datum_lost {
        trouble = Some(LOST);
    } else if datum.is_none() && m.then.changed {
        trouble = Some(NOT_TIED);
    }
    if trouble.is_some() || m.then.changed {
        mark(&mut t.extra, trouble);
    }
    t.origin = vec![origin.0, origin.1];
    set_table_auto(t, &new_rows, &refs, datum);
    // the tags: each goes with its hole and has its new name; the tag of a hole that is gone goes
    // with its row, unless somebody wrote on it
    let tagged = !tags.is_empty();
    let mut has: HashSet<usize> = HashSet::new();
    tags.retain_mut(|tag| {
        adopt_tag(tag, &made, &holes);
        let row = on_ring(tag).and_then(row_now);
        let own = auto_text(tag) == Some(tag.text.as_str());
        match row {
            Some(k) => {
                if own {
                    tag.text.clone_from(&list[k].tag);
                    tag.extra[AUTO]["text"] = json!(tag.text);
                }
                tag.points = vec![point(list[k].round.centre)];
                has.insert(k);
                true
            }
            None => !own,
        }
    });
    if tagged {
        for (k, h) in list.iter().enumerate().filter(|(k, _)| !has.contains(k)) {
            tags.push(tag_note(0, t.view, t.id, h, refs[k].clone()));
        }
    }
    let gone = went.iter().filter(|w| w.is_none()).count();
    let new = (0..list.len())
        .filter(|k| !went.contains(&Some(*k)))
        .count();
    if gone + new == 0 {
        return vec![];
    }
    let name = if t.title.is_empty() {
        format!("Hole table {}", t.id)
    } else {
        format!("{} ({})", t.title, t.id)
    };
    vec![format!("{name}: {gone} hole(s) gone, {new} new")]
}

/// A tag of an older table: its text is the program's when it is the tag of one of the rows, and
/// the hole of that row is its hole.
fn adopt_tag(tag: &mut Annotation, made: &[Vec<String>], holes: &[Option<ShapeRef>]) {
    if tag.extra.contains_key(AUTO) {
        return;
    }
    if let Some(k) = made.iter().position(|r| r.first() == Some(&tag.text)) {
        let lean = tag.offset.first().copied().unwrap_or(0.0);
        set_auto(tag, json!({"of": "tag", "text": tag.text, "lean": lean}));
        tag.anchors = vec![holes.get(k).cloned().flatten()];
    }
}
