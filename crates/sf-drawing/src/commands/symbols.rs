//! Surface texture, weld, edge, datum and geometric tolerance symbols on a view.
//!
//! Like every other note they are annotations of a sheet: listed by `drawing.info`, changed by
//! `drawing.set_symbol`, taken off by `drawing.remove_annotation`, undone with the rest, saved in
//! the file, and drawn from the one scene into every output. A symbol is put on an edge of a
//! view (the point is moved onto the nearest drawn edge, and onto a corner of the model when one
//! is near, so it follows the model) or stands free with a leader.

use super::markup::{Work, note_of, point_json};
use super::*;
use crate::Item;
use crate::projection::{CUT, HIDDEN, OUTLINE, Projection, VISIBLE};
use crate::symbols::{
    self, CONTOURS, DatumFeature, DatumTarget, EDGE, EDGE_KINDS, EdgeSymbol, FINISH_LETTERS, GDT,
    GDT_SYMBOLS, GdtFrame, LAYS, REF_FEATURE, SURFACE, SURFACE_KINDS, SurfaceTexture, TARGET, WELD,
    WELD_KINDS, WeldSide, WeldSymbol,
};
use sf_naming::ShapeRef;

/// How near a drawn edge a point must be to be put on it, in millimetres on the sheet.
const EDGE_REACH: f64 = 4.0;

/// A drawn edge near a point: the point on it, how far away it was, and the direction of the
/// edge there in degrees (0 to 180).
#[derive(Debug, Clone, Copy)]
struct EdgeHit {
    point: (f64, f64),
    distance: f64,
    angle: f64,
}

fn nearest_edge(projection: &Projection, p: (f64, f64)) -> Option<EdgeHit> {
    let mut best: Option<EdgeHit> = None;
    for line in projection
        .lines
        .iter()
        .filter(|l| matches!(l.kind.as_str(), VISIBLE | OUTLINE | HIDDEN | CUT))
    {
        for w in line.points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = dx * dx + dy * dy;
            if len2 < 1e-12 {
                continue;
            }
            let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
            let q = (a.0 + t * dx, a.1 + t * dy);
            let d = (q.0 - p.0).hypot(q.1 - p.1);
            if best.is_none_or(|b| d < b.distance) {
                best = Some(EdgeHit {
                    point: q,
                    distance: d,
                    angle: dy.atan2(dx).to_degrees().rem_euclid(180.0),
                });
            }
        }
    }
    best
}

/// Where a symbol goes: the point on the view, the model corner it is tied to (if any), and the
/// edge it was put on (if any).
struct Spot {
    point: Vec<f64>,
    anchor: Option<ShapeRef>,
    edge: Option<EdgeHit>,
}

fn spot(
    w: &Work,
    session: &mut Session,
    at: Option<[f64; 2]>,
    free: bool,
) -> Result<Spot, CommandError> {
    let Some(at) = at else {
        return Err(invalid(
            "Say where: `at` is a point on the view in millimetres from the view's middle (at the view's scale).",
        ));
    };
    finite2("`at`", at)?;
    if free {
        return Ok(Spot {
            point: vec![at[0], at[1]],
            anchor: None,
            edge: None,
        });
    }
    let projection = w.projection()?;
    let hit = nearest_edge(projection, (at[0], at[1])).filter(|h| h.distance <= EDGE_REACH);
    let Some(hit) = hit else {
        return Err(CommandError::new(
            "no_edge_near",
            format!(
                "There is no drawn edge within {EDGE_REACH} mm of that point.",
            ),
        )
        .with_hint("Pick a point nearer an edge of the view, or give `free: true` to put the symbol where you say."));
    };
    // a corner of the model the edge point is at keeps the symbol on the model
    let spec = PointSpec {
        model: None,
        at: Some([hit.point.0, hit.point.1]),
    };
    let (p, anchor) = w.point(session, &spec, 0.5)?;
    Ok(Spot {
        point: if anchor.is_some() {
            p
        } else {
            vec![hit.point.0, hit.point.1]
        },
        anchor,
        edge: Some(hit),
    })
}

fn offset_of(o: Option<[f64; 2]>, default: [f64; 2]) -> Result<Vec<f64>, CommandError> {
    let o = o.unwrap_or(default);
    finite2("`offset`", o)?;
    Ok(vec![o[0], o[1]])
}

/// The room kept round a word, in millimetres, when a symbol is moved off it.
const WORD_MARGIN: f64 = 0.5;

/// How far along its edge a symbol may be slid to get clear of words, in text heights.
const SLIDE_LIMIT: f64 = 30.0;

type Box2 = (f64, f64, f64, f64);

fn join_box(a: Option<Box2>, b: Box2) -> Option<Box2> {
    Some(match a {
        None => b,
        Some(a) => (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)),
    })
}

fn boxes_meet(a: Box2, b: Box2) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// The box a word covers on the sheet: from where it starts to where it ends, from the baseline
/// up by the height of a capital.
fn word_box(text: &str, at: (f64, f64), height: f64, align: &str, bold: bool) -> Box2 {
    let x0 = crate::start_x(text, at.0, height, bold, align);
    (
        x0,
        at.1,
        x0 + crate::text_width(text, height, bold),
        at.1 + height,
    )
}

/// The box round a symbol standing with its origin at `origin`.
fn symbol_box(prims: &[symbols::Prim], origin: (f64, f64)) -> Option<Box2> {
    use symbols::Prim;
    let at = |p: &(f64, f64)| (origin.0 + p.0, origin.1 + p.1);
    let around = |pts: Vec<(f64, f64)>| {
        pts.iter()
            .fold(None, |a, p| join_box(a, (p.0, p.1, p.0, p.1)))
    };
    prims
        .iter()
        .filter_map(|p| match p {
            Prim::Line(a, b) => around(vec![at(a), at(b)]),
            Prim::Path(v) | Prim::Poly(v, _) => around(v.iter().map(at).collect()),
            Prim::Circle(c, r) => {
                let c = at(c);
                Some((c.0 - r, c.1 - r, c.0 + r, c.1 + r))
            }
            Prim::Text {
                text,
                at: q,
                height,
                align,
                bold,
            } => Some(word_box(text, at(q), *height, align, *bold)),
        })
        .fold(None, join_box)
}

/// Where along its edge a symbol put on the middle of an edge stands clear of the words on the
/// sheet (a dimension's number, a note, another symbol's text): the distance to slide it, along
/// the edge, to the side that is nearer. `None` when it already is clear or no place on the edge
/// is. The symbol keeps to the same edge: a place counts only when the edge there has the same
/// direction.
fn slide_clear(w: &Work, n: &Annotation, spot: &Spot) -> Result<Option<(f64, f64)>, CommandError> {
    let Some(edge) = spot.edge else {
        return Ok(None);
    };
    let sheet = w.sheet()?;
    let view = w.view()?;
    let h = w
        .prior
        .drawing
        .styles
        .get("text")
        .cloned()
        .unwrap_or_default()
        .text_height;
    let words: Vec<Box2> = super::scene_of(&w.prior, sheet, vec![])
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Text {
                text,
                at,
                height,
                align,
                bold,
                ..
            } => Some(word_box(text, *at, *height, align, *bold)),
            _ => None,
        })
        .map(|b| {
            (
                b.0 - WORD_MARGIN,
                b.1 - WORD_MARGIN,
                b.2 + WORD_MARGIN,
                b.3 + WORD_MARGIN,
            )
        })
        .collect();
    let prims = symbols::prims_of(n, h, (1.0, 0.0), 0.0);
    let projection = w.projection()?;
    let (ux, uy) = (edge.angle.to_radians().cos(), edge.angle.to_radians().sin());
    let covers = |slide: f64| -> Option<bool> {
        let p = (edge.point.0 + slide * ux, edge.point.1 + slide * uy);
        // still on the same edge: on a drawn line there, running the same way
        let here = nearest_edge(projection, p)?;
        let turned = (here.angle - edge.angle).abs();
        if here.distance > 1e-3 || turned.min(180.0 - turned) > 0.5 {
            return None;
        }
        let b = symbol_box(&prims, (view.x + p.0, view.y + p.1))?;
        Some(words.iter().any(|w| boxes_meet(b, *w)))
    };
    if covers(0.0) != Some(true) {
        return Ok(None);
    }
    let step = 0.5 * h;
    let mut k = 1.0;
    while k * step <= SLIDE_LIMIT * h {
        for sign in [1.0, -1.0] {
            let slide = sign * k * step;
            if covers(slide) == Some(false) {
                return Ok(Some((slide * ux, slide * uy)));
            }
        }
        k += 1.0;
    }
    Ok(None)
}

/// Put a symbol note on the sheet and answer with it. A symbol put on an edge with no leader is
/// slid along the edge when it would stand on words (a dimension's number), so that it is read.
#[allow(clippy::too_many_arguments)]
fn put(
    mut w: Work,
    session: &mut Session,
    kind: &str,
    mut spot: Spot,
    offset: Vec<f64>,
    text: String,
    settings: Value,
    warnings: Vec<String>,
) -> CommandResult {
    let mut n = Annotation::new(kind);
    n.id = w.d.new_id();
    n.view = w.view;
    n.points = vec![spot.point.clone()];
    n.anchors = vec![spot.anchor.clone()];
    n.offset = offset;
    n.text = text.clone();
    n.extra.insert(symbols::MEMBER.to_owned(), settings);
    if matches!(kind, SURFACE | EDGE | WELD)
        && n.offset.iter().all(|o| o.abs() < 1e-9)
        && let Some((dx, dy)) = slide_clear(&w, &n, &spot)?
    {
        // (a corner of the model no longer holds it: it is on the edge, not at the corner)
        spot.point = vec![spot.point[0] + dx, spot.point[1] + dy];
        spot.anchor = None;
        n.points = vec![spot.point.clone()];
        n.anchors = vec![None];
    }
    let id = n.id;
    w.d.sheets[w.at].annotations.push(n);
    let at = w.at;
    let edge = spot
        .edge
        .map(|e| json!({"point": point_json(e.point), "angle": e.angle, "distance": e.distance}));
    let out = w.finish(session, |b| {
        json!({"annotation": id, "text": text, "at": spot.point, "anchored": spot.anchor.is_some(),
               "edge": edge, "symbol": note_of(b, at, id)})
    })?;
    Ok(warnings.into_iter().fold(out, Output::with_warning))
}

// ------------------------------------------------------------------ surface texture

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SurfaceInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// A point on the view in millimetres from its middle (at the view's scale). It is moved onto the nearest drawn edge within 4 mm (and onto a corner of the model when one is near), unless `free` is true.
    at: [f64; 2],
    /// Put the symbol exactly at `at`, not on an edge.
    free: Option<bool>,
    /// `basic` (any way of making the surface), `machining_required` (a triangle: material must be removed) or `machining_prohibited` (a circle: the surface is left as made). `machining_required` when left out.
    kind: Option<String>,
    /// The roughness value in micrometres (`1.6`), written `Ra 1.6`. A word that starts `Ra` or `Rz` is written as it is.
    ra: Option<Value>,
    /// The lay: `=` (parallel), `perp` (perpendicular), `x` (crossed), `m` (many directions), `c` (circular), `r` (radial).
    lay: Option<String>,
    /// The machining allowance in millimetres, written in brackets.
    allowance: Option<Value>,
    /// How the surface is made, written over the line (`ground`).
    method: Option<String>,
    /// The circle on the corner: the same surface all round the outline.
    all_around: Option<bool>,
    /// The "all other surfaces" form: the symbol is followed by a basic symbol in brackets, which says that every surface not marked otherwise has this texture. It stands free on the sheet (put it near the title block): `at` is where it stands, no edge is needed, and there is one per sheet.
    others: Option<bool>,
    /// Quarter turns anticlockwise, 0 to 3: 0 stands on a surface that faces up, 1 on one that faces left, 2 down, 3 right. Worked out from the edge when left out.
    quarter_turns: Option<i64>,
    /// Put the symbol on the other side of the edge than the default.
    flip: Option<bool>,
    /// Where the symbol stands from the place it marks, `[along, across]` in millimetres on the sheet: with a value the symbol is on a leader. Nothing (on the edge) when left out.
    offset: Option<[f64; 2]>,
}

fn text_arg(v: &Option<Value>, what: &str) -> Result<String, CommandError> {
    match v {
        None | Some(Value::Null) => Ok(String::new()),
        Some(Value::String(s)) => Ok(s.trim().to_owned()),
        Some(Value::Number(n)) => Ok(n.to_string()),
        Some(_) => Err(invalid(format!("{what} is a number or a few words."))),
    }
}

fn positive(text: &str, what: &str) -> Result<(), CommandError> {
    match text.replace(',', ".").parse::<f64>() {
        Ok(v) if v.is_finite() && v > 0.0 => Ok(()),
        _ => Err(invalid(format!(
            "{what} must be a number above zero (you gave `{text}`)."
        ))),
    }
}

fn add_surface_texture(session: &mut Session, i: SurfaceInput) -> CommandResult {
    let w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let kind = i.kind.unwrap_or_else(|| "machining_required".to_owned());
    if !SURFACE_KINDS.contains(&kind.as_str()) {
        return Err(invalid(format!(
            "A surface texture symbol is `{}`; `{kind}` is none of them.",
            SURFACE_KINDS.join("`, `")
        )));
    }
    let ra = text_arg(&i.ra, "`ra`")?;
    if !ra.is_empty() && !ra.starts_with("Ra") && !ra.starts_with("Rz") {
        positive(&ra, "The roughness `ra`")?;
    }
    let lay = i.lay.unwrap_or_default();
    if !LAYS.contains(&lay.as_str()) {
        return Err(invalid(format!(
            "The lay is `=`, `perp`, `x`, `m`, `c` or `r`; `{lay}` is none of them."
        )));
    }
    let allowance = text_arg(&i.allowance, "`allowance`")?;
    if !allowance.is_empty() {
        positive(&allowance, "The machining allowance")?;
    }
    if kind == "machining_prohibited" && !allowance.is_empty() {
        return Err(invalid(
            "A surface that must not be machined has no machining allowance.",
        ));
    }
    if let Some(t) = i.quarter_turns
        && !(0..=3).contains(&t)
    {
        return Err(invalid("`quarter_turns` is 0, 1, 2 or 3."));
    }
    let others = i.others == Some(true);
    if others {
        if i.all_around == Some(true) {
            return Err(invalid(
                "The \"all other surfaces\" symbol cannot also be the all-round symbol: leave one of `others` and `all_around` out.",
            ));
        }
        if w.sheet_of_work()
            .annotations
            .iter()
            .any(|a| a.kind == SURFACE && SurfaceTexture::from_json(&symbols::settings(a)).others)
        {
            return Err(CommandError::new(
                "others_taken",
                "This sheet already has an \"all other surfaces\" symbol.",
            )
            .with_hint("Change it with drawing.set_symbol, or take it off with drawing.remove_annotation first."));
        }
    }
    // (the form is not tied to an edge: it says something about the whole part)
    let spot = spot(&w, session, Some(i.at), others || i.free == Some(true))?;
    let turns = match (i.quarter_turns, &spot.edge) {
        (Some(t), _) => t,
        (None, Some(e)) => {
            let base = if (e.angle - 90.0).abs() < 45.0 { 3 } else { 0 };
            if i.flip == Some(true) { base + 2 } else { base }
        }
        (None, None) => {
            if i.flip == Some(true) {
                2
            } else {
                0
            }
        }
    } % 4;
    let s = SurfaceTexture {
        kind,
        ra,
        lay,
        allowance,
        method: i.method.unwrap_or_default().trim().to_owned(),
        all_around: i.all_around == Some(true),
        others,
        turns,
    };
    let offset = offset_of(i.offset, [0.0, 0.0])?;
    let text = s.describe();
    put(w, session, SURFACE, spot, offset, text, s.to_json(), vec![])
}

// ------------------------------------------------------------------ welds

#[derive(Deserialize, JsonSchema, Default, Clone)]
#[serde(deny_unknown_fields)]
struct WeldSideInput {
    /// `fillet`, `square` (butt), `v`, `bevel` (half V), `u` or `j`.
    kind: String,
    /// The size with its letter: `a5` (throat) or `z6` (leg) for a fillet, the depth for a groove.
    size: Option<Value>,
    /// The length of each weld in millimetres.
    length: Option<Value>,
    /// The distance from one weld to the next in a row of welds with gaps.
    pitch: Option<Value>,
    /// How many welds in the row.
    count: Option<Value>,
    /// The contour of the finished weld, drawn outside the weld symbol: `flat`, `convex` or `concave`.
    contour: Option<String>,
    /// The letter of the finishing method, drawn outside the contour symbol: C (chipping), G (grinding), H (hammering), M (machining), P (planishing), R (rolling) or U (not specified).
    finish: Option<String>,
}

/// The contour and the finishing letter of a weld side must be words the symbol has; a finish
/// belongs to a weld that is there.
fn check_finish(side: &WeldSide, which: &str) -> Result<(), CommandError> {
    if !side.contour.is_empty() && !CONTOURS.contains(&side.contour.as_str()) {
        return Err(invalid(format!(
            "The `{which}` contour is `{}`; `{}` is none of them.",
            CONTOURS.join("`, `"),
            side.contour
        )));
    }
    if !side.finish.is_empty() && !FINISH_LETTERS.contains(&side.finish.as_str()) {
        return Err(invalid(format!(
            "The `{which}` finishing method is one letter of {}; `{}` is none of them.",
            FINISH_LETTERS.join(", "),
            side.finish
        )));
    }
    Ok(())
}

fn side_of(s: Option<WeldSideInput>, which: &str) -> Result<WeldSide, CommandError> {
    let Some(s) = s else {
        return Ok(WeldSide::default());
    };
    if !WELD_KINDS.contains(&s.kind.as_str()) {
        return Err(invalid(format!(
            "The `{which}` weld is `{}`; `{}` is none of them.",
            WELD_KINDS.join("`, `"),
            s.kind
        )));
    }
    let side = WeldSide {
        kind: s.kind,
        size: text_arg(&s.size, "`size`")?,
        length: text_arg(&s.length, "`length`")?,
        pitch: text_arg(&s.pitch, "`pitch`")?,
        count: text_arg(&s.count, "`count`")?,
        contour: s.contour.unwrap_or_default().trim().to_lowercase(),
        finish: s.finish.unwrap_or_default().trim().to_uppercase(),
    };
    check_finish(&side, which)?;
    for (v, what) in [
        (&side.length, "The weld length"),
        (&side.pitch, "The pitch"),
        (&side.count, "The number of welds"),
    ] {
        if !v.is_empty() {
            positive(v, what)?;
        }
    }
    if !side.pitch.is_empty() && side.length.is_empty() {
        return Err(invalid(format!(
            "A pitch needs the `length` of each weld on the `{which}`."
        )));
    }
    Ok(side)
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct WeldInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// The joint the arrow points at: a point on the view in millimetres from its middle. It is moved onto the nearest drawn edge within 4 mm unless `free` is true.
    at: [f64; 2],
    free: Option<bool>,
    /// The weld on the side the arrow points at (drawn below the reference line).
    arrow_side: Option<WeldSideInput>,
    /// The weld on the other side (above the line).
    other_side: Option<WeldSideInput>,
    /// The circle: the weld goes all the way round.
    all_around: Option<bool>,
    /// The flag: the weld is made on site.
    field: Option<bool>,
    /// Words in the tail of the line (the process, `111`).
    tail: Option<String>,
    /// Where the reference line starts from the arrow's tip, `[across, up]` in millimetres on the sheet. `[14, 10]` when left out; a negative first number makes the line run to the left.
    offset: Option<[f64; 2]>,
}

fn add_weld_symbol(session: &mut Session, i: WeldInput) -> CommandResult {
    let w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let arrow_side = side_of(i.arrow_side, "arrow_side")?;
    let other_side = side_of(i.other_side, "other_side")?;
    if !arrow_side.used() && !other_side.used() {
        return Err(invalid(
            "A weld symbol needs a weld: give `arrow_side`, `other_side` or both.",
        )
        .with_hint(
            "Each is {kind: fillet | square | v | bevel | u | j, size, length, pitch, count}.",
        ));
    }
    let weld = WeldSymbol {
        arrow_side,
        other_side,
        all_around: i.all_around == Some(true),
        field: i.field == Some(true),
        tail: i.tail.unwrap_or_default().trim().to_owned(),
    };
    let spot = spot(&w, session, Some(i.at), i.free == Some(true))?;
    let offset = offset_of(i.offset, [14.0, 10.0])?;
    let text = weld.describe();
    put(w, session, WELD, spot, offset, text, weld.to_json(), vec![])
}

// ------------------------------------------------------------------ edges

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct EdgeInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// A point on the view in millimetres from its middle, moved onto the nearest drawn edge within 4 mm unless `free` is true.
    at: [f64; 2],
    free: Option<bool>,
    /// `burr` (a burr or overhang up to `size` is allowed, written +), `break` (the edge is broken or deburred to at least `size`, written -) or `either` (written plus-minus). `break` when left out.
    kind: Option<String>,
    /// The size in millimetres. Left out, the symbol shows only the corner.
    size: Option<Value>,
    /// The edge is on the inside of the part (the rim of a hole).
    internal: Option<bool>,
    /// Where the symbol stands from the edge, `[across, up]` in millimetres on the sheet. `[8, 8]` when left out.
    offset: Option<[f64; 2]>,
}

fn add_edge_symbol(session: &mut Session, i: EdgeInput) -> CommandResult {
    let w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let kind = i.kind.unwrap_or_else(|| "break".to_owned());
    if !EDGE_KINDS.contains(&kind.as_str()) {
        return Err(invalid(format!(
            "An edge symbol is `{}`; `{kind}` is none of them.",
            EDGE_KINDS.join("`, `")
        )));
    }
    let size = text_arg(&i.size, "`size`")?;
    if !size.is_empty() {
        positive(&size, "The edge size")?;
    }
    let e = EdgeSymbol {
        kind,
        size,
        internal: i.internal == Some(true),
    };
    let spot = spot(&w, session, Some(i.at), i.free == Some(true))?;
    let offset = offset_of(i.offset, [8.0, 8.0])?;
    let text = e.describe();
    put(w, session, EDGE, spot, offset, text, e.to_json(), vec![])
}

// ------------------------------------------------------------------ datum features and targets

fn check_letter(letter: &str) -> Result<(), CommandError> {
    let mut chars = letter.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) if symbols::datum_letter_ok(c) => Ok(()),
        _ => Err(invalid(format!(
            "A datum is one capital letter other than I, O and Q (you gave `{letter}`)."
        ))),
    }
}

/// The letters datum features on a sheet are marked with.
fn marked_datums(sheet: &Sheet) -> Vec<String> {
    sheet
        .annotations
        .iter()
        .filter(|a| a.kind == REF_FEATURE)
        .map(|a| DatumFeature::from_json(&symbols::settings(a)).letter)
        .collect()
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DatumInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// A point on the view in millimetres from its middle: where the triangle stands on the feature. Moved onto the nearest drawn edge within 4 mm unless `free` is true.
    at: [f64; 2],
    free: Option<bool>,
    /// The letter: one capital other than I, O and Q.
    letter: String,
    /// Where the box stands from the triangle, `[across, up]` in millimetres on the sheet. `[0, 12]` when left out.
    offset: Option<[f64; 2]>,
}

fn add_datum(session: &mut Session, i: DatumInput) -> CommandResult {
    let w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    check_letter(&i.letter)?;
    if marked_datums(w.sheet_of_work()).contains(&i.letter) {
        return Err(CommandError::new(
            "datum_taken",
            format!(
                "Datum feature {} is already marked on this sheet.",
                i.letter
            ),
        )
        .with_hint("Each datum letter marks one feature; use another letter."));
    }
    let spot = spot(&w, session, Some(i.at), i.free == Some(true))?;
    let offset = offset_of(i.offset, [0.0, 12.0])?;
    if offset[0].hypot(offset[1]) < 1.0 {
        return Err(invalid(
            "The box needs room: `offset` must be at least 1 mm long.",
        ));
    }
    let d = DatumFeature { letter: i.letter };
    let text = format!("Datum feature {}", d.letter);
    put(
        w,
        session,
        REF_FEATURE,
        spot,
        offset,
        text,
        d.to_json(),
        vec![],
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct TargetInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// The target point on the view in millimetres from its middle (moved onto the nearest drawn edge within 4 mm unless `free` is true).
    at: [f64; 2],
    free: Option<bool>,
    /// The datum the target belongs to.
    letter: String,
    /// The number of the target (A1, A2 ...). 1 when left out.
    number: Option<i64>,
    /// The size of the target area (`\u{d8}10`). Left out, the target is a point.
    area: Option<String>,
    /// Where the circle stands from the target, `[across, up]`. `[10, 10]` when left out.
    offset: Option<[f64; 2]>,
}

fn add_datum_target(session: &mut Session, i: TargetInput) -> CommandResult {
    let w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    check_letter(&i.letter)?;
    let number = i.number.unwrap_or(1);
    if !(1..=99).contains(&number) {
        return Err(invalid("The target number is 1 to 99."));
    }
    let spot = spot(&w, session, Some(i.at), i.free == Some(true))?;
    let offset = offset_of(i.offset, [10.0, 10.0])?;
    if offset[0].hypot(offset[1]) < 1.0 {
        return Err(invalid(
            "The circle needs room: `offset` must be at least 1 mm long.",
        ));
    }
    let t = DatumTarget {
        letter: i.letter,
        number,
        area: i.area.unwrap_or_default().trim().to_owned(),
    };
    let text = format!("Datum target {}", t.label());
    put(w, session, TARGET, spot, offset, text, t.to_json(), vec![])
}

// ------------------------------------------------------------------ the feature control frame

#[derive(Deserialize, JsonSchema, Clone)]
#[serde(untagged)]
enum DatumArg {
    /// `A`, or `A(M)` with a material condition, or `A-B` for a common datum.
    Text(String),
    Full {
        letters: String,
        modifier: Option<String>,
    },
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct GdtInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// What the frame points at: a point on the view in millimetres from its middle, moved onto the nearest drawn edge within 4 mm unless `free` is true. Not needed with `attach`.
    at: Option<[f64; 2]>,
    free: Option<bool>,
    /// One of: straightness, flatness, circularity, cylindricity, line_profile, surface_profile, parallelism, perpendicularity, angularity, position, concentricity, symmetry, circular_runout, total_runout.
    symbol: String,
    /// The width of the tolerance zone in millimetres (above zero).
    zone: Value,
    /// The zone is a cylinder: a diameter sign in front of the figure. Only for straightness, parallelism, perpendicularity, angularity, position, concentricity and symmetry.
    diameter: Option<bool>,
    /// Modifiers of the tolerance zone, each drawn as a circled letter after the figure: `M` (maximum material), `L` (least material), `P` (projected zone: position and the orientation tolerances), `F` (free state), `T` (tangent plane: flatness and the orientation tolerances). Several together, such as `MP`.
    modifier: Option<String>,
    /// The height of the projected zone in millimetres, written after the circled P. Needs `P` in `modifier`.
    projected: Option<Value>,
    /// Up to three datum references, the primary first: `"A"`, `"B(M)"` or {letters, modifier}.
    datums: Option<Vec<DatumArg>>,
    /// Words over the frame (`4x`).
    above: Option<String>,
    /// The form of the zone, written after the figure: `ST` (statistical tolerancing), `CZ` (combined zone: straightness, flatness, the profiles, the orientation tolerances and position) or `UZ` (unequally disposed zone: the profiles, with `uz`).
    zone_form: Option<String>,
    /// The offset of an unequally disposed zone in millimetres, signed (`0.2` is written `+0.2`). Needs `zone_form` `UZ`.
    uz: Option<Value>,
    /// A second row under the first that shares its symbol, as a composite frame (position and the profiles): {zone, diameter, modifier, projected, datums}. Its zone must be smaller than the first row's.
    lower: Option<LowerInput>,
    /// Put the frame under a dimension, a note or a leader already on the sheet (its id) instead of on a leader of its own.
    attach: Option<i64>,
    /// Where the frame's left edge stands from the place it points at, `[across, up]`. `[10, 8]` when left out; a negative first number puts the frame on the left.
    offset: Option<[f64; 2]>,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LowerInput {
    /// The width of the tolerance zone of the lower row in millimetres (above zero, below the upper row's).
    zone: Value,
    diameter: Option<bool>,
    /// Modifiers, as on the upper row.
    modifier: Option<String>,
    projected: Option<Value>,
    /// Up to three datum references, as on the upper row (usually fewer or the same).
    datums: Option<Vec<DatumArg>>,
}

fn datum_refs(args: Option<Vec<DatumArg>>) -> Result<Vec<symbols::DatumRef>, CommandError> {
    let mut out = Vec::new();
    for a in args.unwrap_or_default() {
        let (letters, modifier) = match a {
            DatumArg::Text(t) => {
                let t = t.trim().to_owned();
                match t.strip_suffix(')').and_then(|r| r.split_once('(')) {
                    Some((l, m)) => (l.trim().to_owned(), m.trim().to_owned()),
                    None => (t, String::new()),
                }
            }
            DatumArg::Full { letters, modifier } => (letters, modifier.unwrap_or_default()),
        };
        let parts: Vec<&str> = letters.split('-').collect();
        if parts.is_empty() || parts.len() > 3 || parts.iter().any(|p| check_letter(p).is_err()) {
            return Err(invalid(format!(
                "A datum reference is a capital letter other than I, O and Q, or two or three joined by `-` (you gave `{letters}`)."
            )));
        }
        let modifier = symbols::datum_modifiers(&modifier).map_err(invalid)?;
        out.push(symbols::DatumRef { letters, modifier });
    }
    Ok(out)
}

/// The lower row of a composite frame, read and checked on its own.
fn lower_segment(symbol: &str, l: LowerInput) -> Result<symbols::GdtLower, CommandError> {
    let zone = text_arg(&Some(l.zone), "the lower `zone`")?;
    positive(&zone, "The lower tolerance zone")?;
    if l.diameter == Some(true) && !symbols::takes_diameter(symbol) {
        return Err(invalid(format!(
            "{} cannot have a diameter zone.",
            symbols::gdt_title(symbol)
        )));
    }
    let modifier =
        symbols::zone_modifiers(&l.modifier.unwrap_or_default(), symbol).map_err(invalid)?;
    let projected = text_arg(&l.projected, "the lower `projected`")?;
    if !projected.is_empty() {
        positive(&projected, "The lower projected zone height")?;
        if !modifier.contains('P') {
            return Err(invalid(
                "A projected zone height needs the modifier `P` (projected zone).",
            ));
        }
    }
    Ok(symbols::GdtLower {
        zone,
        diameter: l.diameter == Some(true),
        modifier,
        projected,
        datums: datum_refs(l.datums)?,
    })
}

/// The rules of a composite frame: only position and the profiles, a lower zone smaller than the
/// upper one, at most three datums on the lower row, and none for a symbol that takes no datum.
fn check_composite(f: &GdtFrame) -> Result<(), CommandError> {
    let Some(l) = &f.lower else {
        return Ok(());
    };
    let title = symbols::gdt_title(&f.symbol);
    if !symbols::COMPOSITE_SYMBOLS.contains(&f.symbol.as_str()) {
        return Err(invalid(format!(
            "{title} cannot be a composite frame: it is for position, line profile and surface profile."
        )));
    }
    let (up, low) = (f.zone.parse::<f64>(), l.zone.parse::<f64>());
    match (up, low) {
        (Ok(u), Ok(w)) if w < u => {}
        _ => {
            return Err(invalid(format!(
                "The lower row of a composite frame has a finer zone: {} is not smaller than {}.",
                l.zone, f.zone
            )));
        }
    }
    if l.datums.len() > 3 {
        return Err(invalid("A frame row has at most three datum references."));
    }
    if f.symbol != "position" && l.diameter {
        return Err(invalid(format!("{title} cannot have a diameter zone.")));
    }
    Ok(())
}

fn add_gdt_frame(session: &mut Session, i: GdtInput) -> CommandResult {
    let w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    if !GDT_SYMBOLS.contains(&i.symbol.as_str()) {
        return Err(invalid(format!(
            "`{}` is not a tolerance symbol. They are: {}.",
            i.symbol,
            GDT_SYMBOLS.join(", ")
        )));
    }
    let title = symbols::gdt_title(&i.symbol);
    let zone = text_arg(&Some(i.zone.clone()), "`zone`")?;
    positive(&zone, "The tolerance zone")?;
    if i.diameter == Some(true) && !symbols::takes_diameter(&i.symbol) {
        return Err(invalid(format!(
            "{title} cannot have a diameter zone: its zone is a width, not a cylinder."
        )));
    }
    let modifier =
        symbols::zone_modifiers(&i.modifier.unwrap_or_default(), &i.symbol).map_err(invalid)?;
    let projected = text_arg(&i.projected, "`projected`")?;
    if !projected.is_empty() {
        positive(&projected, "The projected zone height")?;
        if !modifier.contains('P') {
            return Err(invalid(
                "A projected zone height needs the modifier `P` (projected zone).",
            ));
        }
    }
    let datums = datum_refs(i.datums)?;
    if datums.len() > 3 {
        return Err(invalid("A frame has at most three datum references."));
    }
    if !datums.is_empty() && !symbols::takes_datum(&i.symbol) {
        return Err(invalid(format!(
            "{title} is a form tolerance: it has no datum. Leave `datums` out."
        )));
    }
    if datums.is_empty() && symbols::needs_datum(&i.symbol) {
        return Err(invalid(format!(
            "{title} needs at least one datum reference (`datums`: [\"A\"])."
        )));
    }
    let uz = text_arg(&i.uz, "`uz`")?;
    let (zone_form, uz) =
        symbols::zone_form(&i.zone_form.unwrap_or_default(), &uz, &i.symbol).map_err(invalid)?;
    let lower = match i.lower {
        None => None,
        Some(l) => Some(lower_segment(&i.symbol, l)?),
    };
    let frame = GdtFrame {
        symbol: i.symbol,
        zone,
        diameter: i.diameter == Some(true),
        modifier,
        projected,
        datums,
        above: i.above.unwrap_or_default().trim().to_owned(),
        zone_form,
        uz,
        lower,
    };
    check_composite(&frame)?;
    // where it is: tied to something on the sheet, or pointing at an edge
    let mut settings = frame.to_json();
    let (spot, offset) = match i.attach {
        Some(id) => {
            let sheet = w.sheet_of_work();
            let Some(target) = sheet.annotations.iter().find(|a| a.id == id) else {
                return Err(invalid(format!(
                    "There is no dimension, note or leader with id {id} on this sheet."
                ))
                .with_hint("List them with drawing.info."));
            };
            if target.view != w.view {
                return Err(invalid(format!(
                    "Note {id} is on another view: attach the frame to a note on the view you gave."
                )));
            }
            if symbols::is_symbol(&target.kind) || target.points.is_empty() {
                return Err(invalid(format!(
                    "Note {id} is a {} and cannot carry a frame: attach to a dimension, a note or a leader.",
                    target.kind
                )));
            }
            settings["attach"] = json!(id);
            (
                Spot {
                    point: target.points[0].clone(),
                    anchor: None,
                    edge: None,
                },
                vec![0.0, 0.0],
            )
        }
        None => (
            spot(&w, session, i.at, i.free == Some(true))?,
            offset_of(i.offset, [10.0, 8.0])?,
        ),
    };
    let known = marked_datums(w.sheet_of_work());
    let warnings: Vec<String> = frame
        .datums
        .iter()
        .chain(frame.lower.iter().flat_map(|l| l.datums.iter()))
        .flat_map(|d| d.letters.split('-').map(str::to_owned).collect::<Vec<_>>())
        .filter(|l| !known.contains(l))
        .map(|l| {
            format!(
                "Datum feature {l} is not marked on this sheet yet: add it with drawing.add_datum."
            )
        })
        .collect();
    let text = frame.describe();
    put(w, session, GDT, spot, offset, text, settings, warnings)
}

// ------------------------------------------------------------------ changing a symbol

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SetSymbolInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The symbol's annotation id (from drawing.info).
    annotation: i64,
    /// The members to change, as in the command that made it (`ra`, `lay`, `zone`, `datums` ...). Members left out stay as they are.
    settings: Option<Value>,
    /// Move the place it marks, in millimetres from the view's middle.
    at: Option<[f64; 2]>,
    offset: Option<[f64; 2]>,
}

fn set_symbol(session: &mut Session, i: SetSymbolInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), None)?;
    let at = w.at;
    // (the other "all other surfaces" symbols of the sheet: there is one)
    let other_rest: Vec<i64> = w.d.sheets[at]
        .annotations
        .iter()
        .filter(|a| {
            a.id != i.annotation
                && a.kind == SURFACE
                && SurfaceTexture::from_json(&symbols::settings(a)).others
        })
        .map(|a| a.id)
        .collect();
    let Some(n) = w.d.sheets[at]
        .annotations
        .iter_mut()
        .find(|a| a.id == i.annotation)
    else {
        return Err(
            invalid(format!("There is no annotation with id {}.", i.annotation))
                .with_hint("List them with drawing.info."),
        );
    };
    if !symbols::is_symbol(&n.kind) {
        return Err(invalid(format!(
            "Annotation {} is a {}, not a symbol: use drawing.set_annotation for it.",
            i.annotation, n.kind
        )));
    }
    let mut merged = symbols::settings(n);
    if let Some(Value::Object(new)) = &i.settings {
        for (k, v) in new {
            merged[k] = v.clone();
        }
    } else if i.settings.is_some() {
        return Err(invalid("`settings` is an object of the members to change."));
    }
    // each kind is read back and checked the way the command that made it checks it
    let text = match n.kind.as_str() {
        SURFACE => {
            let s = SurfaceTexture::from_json(&merged);
            if !SURFACE_KINDS.contains(&s.kind.as_str()) || !LAYS.contains(&s.lay.as_str()) {
                return Err(invalid(
                    "The surface texture's `kind` or `lay` is not one of the allowed words.",
                ));
            }
            if !s.ra.is_empty() && !s.ra.starts_with("Ra") && !s.ra.starts_with("Rz") {
                positive(&s.ra, "The roughness `ra`")?;
            }
            if s.others && !other_rest.is_empty() {
                return Err(CommandError::new(
                    "others_taken",
                    format!(
                        "Annotation {} is already this sheet's \"all other surfaces\" symbol.",
                        other_rest[0]
                    ),
                ));
            }
            if s.others && s.all_around {
                return Err(invalid(
                    "The \"all other surfaces\" symbol cannot also be the all-round symbol.",
                ));
            }
            merged = s.to_json();
            s.describe()
        }
        WELD => {
            let s = WeldSymbol::from_json(&merged);
            for (side, which) in [(&s.arrow_side, "arrow_side"), (&s.other_side, "other_side")] {
                if side.used() && !WELD_KINDS.contains(&side.kind.as_str()) {
                    return Err(invalid(format!("`{}` is not a kind of weld.", side.kind)));
                }
                check_finish(side, which)?;
            }
            if !s.arrow_side.used() && !s.other_side.used() {
                return Err(invalid("A weld symbol needs a weld on at least one side."));
            }
            let attach = merged.get("attach").cloned();
            merged = s.to_json();
            if let Some(a) = attach {
                merged["attach"] = a;
            }
            s.describe()
        }
        EDGE => {
            let s = EdgeSymbol::from_json(&merged);
            if !EDGE_KINDS.contains(&s.kind.as_str()) {
                return Err(invalid(format!(
                    "`{}` is not a kind of edge symbol.",
                    s.kind
                )));
            }
            merged = s.to_json();
            s.describe()
        }
        GDT => {
            let attach = merged.get("attach").cloned();
            let f = GdtFrame::from_json(&merged);
            if !GDT_SYMBOLS.contains(&f.symbol.as_str()) {
                return Err(invalid(format!(
                    "`{}` is not a tolerance symbol.",
                    f.symbol
                )));
            }
            positive(&f.zone, "The tolerance zone")?;
            let mut f = f;
            f.modifier = symbols::zone_modifiers(&f.modifier, &f.symbol).map_err(invalid)?;
            if !f.projected.is_empty() {
                positive(&f.projected, "The projected zone height")?;
                if !f.modifier.contains('P') {
                    return Err(invalid(
                        "A projected zone height needs the modifier `P` (projected zone).",
                    ));
                }
            }
            if f.diameter && !symbols::takes_diameter(&f.symbol) {
                return Err(invalid(format!(
                    "{} cannot have a diameter zone.",
                    symbols::gdt_title(&f.symbol)
                )));
            }
            (f.zone_form, f.uz) =
                symbols::zone_form(&f.zone_form, &f.uz, &f.symbol).map_err(invalid)?;
            for d in &mut f.datums {
                d.modifier = symbols::datum_modifiers(&d.modifier).map_err(invalid)?;
            }
            if let Some(l) = &mut f.lower {
                positive(&l.zone, "The lower tolerance zone")?;
                l.modifier = symbols::zone_modifiers(&l.modifier, &f.symbol).map_err(invalid)?;
                if !l.projected.is_empty() {
                    positive(&l.projected, "The lower projected zone height")?;
                    if !l.modifier.contains('P') {
                        return Err(invalid(
                            "A projected zone height needs the modifier `P` (projected zone).",
                        ));
                    }
                }
                for d in &mut l.datums {
                    d.modifier = symbols::datum_modifiers(&d.modifier).map_err(invalid)?;
                }
            }
            check_composite(&f)?;
            if f.datums.len() > 3 {
                return Err(invalid("A frame has at most three datum references."));
            }
            if f.datums.is_empty() && symbols::needs_datum(&f.symbol) {
                return Err(invalid(format!(
                    "{} needs at least one datum reference.",
                    symbols::gdt_title(&f.symbol)
                )));
            }
            merged = f.to_json();
            if let Some(a) = attach {
                merged["attach"] = a;
            }
            f.describe()
        }
        REF_FEATURE => {
            let d = DatumFeature::from_json(&merged);
            check_letter(&d.letter)?;
            merged = d.to_json();
            format!("Datum feature {}", d.letter)
        }
        _ => {
            let t = DatumTarget::from_json(&merged);
            check_letter(&t.letter)?;
            merged = t.to_json();
            format!("Datum target {}", t.label())
        }
    };
    n.extra.insert(symbols::MEMBER.to_owned(), merged);
    n.text = text;
    if let Some(p) = i.at {
        finite2("`at`", p)?;
        n.points = vec![vec![p[0], p[1]]];
        n.anchors = vec![None];
    }
    if let Some(o) = i.offset {
        finite2("`offset`", o)?;
        n.offset = vec![o[0], o[1]];
    }
    let id = i.annotation;
    w.finish(
        session,
        |b| json!({"annotation": id, "symbol": note_of(b, at, id)}),
    )
}

// ------------------------------------------------------------------ listing the surfaces

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct SurfaceListInput {
    doc: Option<String>,
    sheet: Option<Ref>,
}

/// Every surface texture symbol of a sheet, in the order they were put on, and the "all other
/// surfaces" one apart.
fn list_surface_textures(session: &mut Session, i: SurfaceListInput) -> CommandResult {
    let w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), None)?;
    let sheet = w.sheet_of_work();
    let mut marked = Vec::new();
    let mut rest = Value::Null;
    for a in sheet.annotations.iter().filter(|a| a.kind == SURFACE) {
        let s = SurfaceTexture::from_json(&symbols::settings(a));
        let entry = json!({"annotation": a.id, "view": a.view, "kind": s.kind, "ra": s.ra,
                           "lay": s.lay, "allowance": s.allowance, "method": s.method,
                           "all_around": s.all_around, "text": s.describe()});
        if s.others {
            rest = entry;
        } else {
            marked.push(entry);
        }
    }
    let out = json!({"count": marked.len() + usize::from(!rest.is_null()),
                     "surfaces": marked, "all_other_surfaces": rest});
    Ok(effect(&w.prior, out))
}

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.list_surface_textures", CommandKind::Read,
        "List the surface texture symbols of a sheet: each one's annotation id, view, roughness, lay, allowance and method, and the \"all other surfaces\" symbol (made with drawing.add_surface_texture and `others`) apart, or null when the sheet has none. Example: {}",
        list_surface_textures);
    r.add(MODULE, "drawing.add_surface_texture", CommandKind::Write,
        "Put a surface texture symbol (ISO 1302) on an edge of a view: basic, machining required (triangle) or machining prohibited (circle), with the roughness `ra`, the lay, the machining allowance, the production method and the all-round circle. Put as many as the drawing needs, each with its own value; `others: true` makes the \"all other surfaces\" form (the symbol followed by a basic symbol in brackets), one per sheet, standing free where `at` says. The point is moved onto the nearest drawn edge (4 mm at most) unless `free`. With no `offset`, a symbol that would stand on words (a dimension's number, a note) is slid along its edge to the nearest place clear of them. Example: {\"view\": 2, \"at\": [0, 20], \"kind\": \"machining_required\", \"ra\": 1.6, \"lay\": \"=\"}",
        add_surface_texture);
    r.add(MODULE, "drawing.add_weld_symbol", CommandKind::Write,
        "Put a weld symbol (ISO 2553) on a joint of a view: an arrow, a reference line with the weld on the arrow side (below) and the other side (above): fillet, square butt, V, bevel, U or J, with size, length, pitch and number, a finish on each side (`contour`: flat, convex or concave, and `finish`: the letter C, G, H, M, P, R or U of the finishing method), the all-round circle, the field-weld flag and a tail. Example: {\"view\": 2, \"at\": [0, 20], \"arrow_side\": {\"kind\": \"fillet\", \"size\": \"a5\", \"length\": 100}, \"all_around\": false}",
        add_weld_symbol);
    r.add(MODULE, "drawing.add_edge_symbol", CommandKind::Write,
        "Put an edge symbol (ISO 13715) on an edge of a view: the corner with a figure saying how large a burr is allowed (`burr`, +), how much the edge must be broken or deburred (`break`, -) or either (`either`); for an outside edge or, with `internal`, an inside one. Example: {\"view\": 2, \"at\": [10, 20], \"kind\": \"break\", \"size\": 0.3}",
        add_edge_symbol);
    r.add(MODULE, "drawing.add_gdt_frame", CommandKind::Write,
        "Put a feature control frame (ISO 1101) on a view: a cell for one of the 14 tolerance symbols, a cell with the zone (with a diameter sign for a cylindrical zone, and circled modifiers M, L, P with the projected height, F or T, and the zone forms ST, CZ and UZ) and up to three datum cells, which may carry modifiers too. A `lower` row makes it a composite frame (position and the profiles). It stands on a leader from an edge, or under a dimension, note or leader (`attach`). Checks the rules: form tolerances take no datum, orientation, location and run-out ones need one. Example: {\"view\": 2, \"at\": [0, 20], \"symbol\": \"position\", \"zone\": 0.1, \"diameter\": true, \"datums\": [\"A\", \"B(M)\"]}",
        add_gdt_frame);
    r.add(MODULE, "drawing.add_datum", CommandKind::Write,
        "Mark a datum feature (ISO 5459/1101): a filled triangle on an edge with a line to a box holding the datum letter (one capital other than I, O, Q). Each letter marks one feature on the sheet. Example: {\"view\": 2, \"at\": [-30, 0], \"letter\": \"A\"}",
        add_datum);
    r.add(MODULE, "drawing.add_datum_target", CommandKind::Write,
        "Mark a datum target (ISO 5459): a circle divided in two holding the target area (above) and the datum letter and number (below), on a leader to the target point, which is marked with a cross. Example: {\"view\": 2, \"at\": [0, 20], \"letter\": \"A\", \"number\": 1, \"area\": \"\\u00d810\"}",
        add_datum_target);
    r.add(MODULE, "drawing.set_symbol", CommandKind::Write,
        "Change a symbol already on the sheet (surface texture, weld, edge, datum, datum target or tolerance frame): the members to change in `settings` as the command that made it takes them, and where it stands (`at`, `offset`). The change is checked as the original was. Example: {\"annotation\": 5, \"settings\": {\"ra\": \"0.8\"}}",
        set_symbol);
}
