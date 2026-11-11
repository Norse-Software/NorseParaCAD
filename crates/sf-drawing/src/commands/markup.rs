//! Centre marks and centre lines, stacks of dimensions (baseline, chain, ordinate), hole and
//! chamfer notes, tolerances, and the tables (holes, revisions, anything typed in).
//!
//! Like the dimensions before them they are annotations or tables on a sheet: listed by
//! `drawing.info`, changed by `drawing.set_annotation`, taken off by `drawing.remove_annotation`,
//! undone with the rest, saved in the file, and drawn from the one scene into every output.

use super::*;
use crate::circles::{Round, distance_to_piece, pick_round, pieces_of, rounds_of};
use crate::model::{
    CENTRELINE, CUSTOM_TABLE, HOLE_TABLE, REVISION_TABLE, TOL_DEVIATION, TOL_FIT, TOL_FIT_LIMITS,
    TOL_LIMITS, TOL_SYMMETRIC, Table, Tolerance, fitted_widths, trim,
};
use crate::projection::Projection;
use sf_core::model::DocKind;
use sf_naming::ShapeRef;

/// How far a centre mark's arms reach past the rim of its circle, in millimetres on the sheet.
const EXTENSION: f64 = 3.0;
/// The room between the stacked dimension lines of a baseline, in millimetres.
const SPACING: f64 = 8.0;

/// A number as a table or a note says it: two decimals at most, no trailing zeros, and no
/// minus sign in front of a zero.
fn num(v: f64) -> String {
    if v.abs() < 0.005 {
        "0".to_owned()
    } else {
        trim(v)
    }
}

// ------------------------------------------------------------------ what a command works on

/// The drawing a command changes, and the drawing as it was generated (for what is drawn).
pub(super) struct Work {
    pub(super) doc: String,
    pub(super) d: Drawing,
    pub(super) at: usize,
    pub(super) prior: Rc<Built>,
    pub(super) view: i64,
}

impl Work {
    pub(super) fn open(
        session: &mut Session,
        doc: Option<&str>,
        sheet: Option<&Ref>,
        view: Option<&Ref>,
    ) -> Result<Work, CommandError> {
        let doc = drawing_id(session, doc)?;
        let (_, prior) = built(session, Some(&doc))?;
        let d = load(session, &doc)?;
        let at = sheet_index(&d, sheet)?;
        let view = match view {
            Some(v) => d.sheets[at].views[view_index(&d.sheets[at], v)?].id,
            None => 0,
        };
        Ok(Work {
            doc,
            d,
            at,
            prior,
            view,
        })
    }

    /// The sheet as the command is changing it (with the notes it has just added).
    pub(super) fn sheet_of_work(&self) -> &Sheet {
        &self.d.sheets[self.at]
    }

    pub(super) fn sheet(&self) -> Result<&Sheet, CommandError> {
        self.prior
            .drawing
            .sheet(self.d.sheets[self.at].id)
            .ok_or_else(|| invalid("The sheet is not there."))
    }

    pub(super) fn view(&self) -> Result<&View, CommandError> {
        self.sheet()?
            .view(self.view)
            .ok_or_else(|| invalid("The view is not there."))
    }

    /// The lines of the view, as drawn.
    pub(super) fn projection(&self) -> Result<&Projection, CommandError> {
        let view = self.view()?;
        self.prior
            .state
            .get(&view.id)
            .and_then(|s| s.projection.as_ref())
            .ok_or_else(|| {
                CommandError::new(
                    "view_not_drawn",
                    format!("{} has not been drawn.", view.label()),
                )
                .with_hint("See drawing.info for why; a view needs its model.")
            })
    }

    pub(super) fn scale(&self) -> Result<f64, CommandError> {
        Ok(self.prior.drawing.view_scale(self.sheet()?, self.view()?))
    }

    /// A point on the view as the command was given it, snapped to a corner of the model when
    /// one is near, with the reference that keeps it there.
    pub(super) fn point(
        &self,
        session: &mut Session,
        spec: &PointSpec,
        reach: f64,
    ) -> Result<(Vec<f64>, Option<ShapeRef>), CommandError> {
        let sheet = self.sheet()?;
        let view = self.view()?;
        let (frame, centre, scale, dir, up) = view_frame(&self.prior, sheet, view)?;
        let paper = match (spec.model, spec.at) {
            (Some(m), None) => {
                let (x, y) = to_paper(m, &frame, centre);
                (x * scale, y * scale)
            }
            (None, Some(a)) => {
                finite2("`at`", a)?;
                crate::fx::unbroken(view, (a[0], a[1]))
            }
            _ => return Err(invalid("Each point is either `model` or `at`.")),
        };
        let shape = {
            let mut generator = std::mem::take(&mut session.ext::<DrawCache>().generator);
            let s = generator.model_of(&self.prior.drawing, sheet, view, &self.prior.base);
            session.ext::<DrawCache>().generator = generator;
            s
        };
        Ok(match shape {
            Some(s) => {
                let (q, r) = snap(&s, dir, up, paper, centre, scale, reach);
                let q = crate::fx::broken(view, (q[0], q[1]));
                (vec![q.0, q.1], r)
            }
            None => {
                let q = crate::fx::broken(view, paper);
                (vec![q.0, q.1], None)
            }
        })
    }

    /// Write the change into the document and answer with what the sheets look like now.
    pub(super) fn finish(
        self,
        session: &mut Session,
        extra: impl FnOnce(&Built) -> Value,
    ) -> CommandResult {
        store(session, &self.doc, &self.d)?;
        let b = settle(session, &self.doc, false)?;
        let out = extra(&b);
        Ok(effect(&b, out))
    }
}

pub(super) fn note_of(b: &Built, at: usize, id: i64) -> Value {
    let sheet = &b.drawing.sheets[at];
    sheet
        .annotations
        .iter()
        .find(|a| a.id == id)
        .map_or(Value::Null, |a| note_json(&b.drawing, sheet, a))
}

pub(super) fn point_json(p: (f64, f64)) -> Value {
    json!([p.0 + 0.0, p.1 + 0.0])
}

/// Where on the sheet's frame a new table goes when it is not told: the top right corner, under
/// the tables that are there.
fn free_corner(d: &Drawing, sheet: &Sheet) -> (f64, f64) {
    let (w, h) = sheet.extent();
    let frame = d
        .borders
        .get(&sheet.border)
        .map_or((10.0, 10.0, w - 10.0, h - 10.0), |b| b.frame(w, h));
    let used: f64 = sheet.tables.iter().map(|t| t.height() + 4.0).sum();
    (frame.2, frame.3 - used)
}

const CORNERS: [&str; 4] = ["bottom-right", "bottom-left", "top-right", "top-left"];

fn check_corner(corner: &str) -> Result<(), CommandError> {
    if CORNERS.contains(&corner) {
        Ok(())
    } else {
        Err(invalid(
            "The corner is `bottom-right`, `bottom-left`, `top-right` or `top-left`.",
        ))
    }
}

// ------------------------------------------------------------------ circles

/// The circle or arc a pick (or a centre) means, in the view's millimetres.
fn round_for(
    w: &Work,
    at: Option<[f64; 2]>,
    reach: f64,
    only_circles: bool,
) -> Result<Round, CommandError> {
    let Some(at) = at else {
        return Err(invalid(
            "Say which circle: `at` is a point on its edge or at its centre, in millimetres from the view's middle.",
        ));
    };
    finite2("`at`", at)?;
    let projection = w.projection()?;
    let mut rounds = rounds_of(projection);
    if only_circles {
        rounds.retain(Round::full);
    }
    pick_round(&rounds, (at[0], at[1]), reach).ok_or_else(|| {
        let what = if only_circles { "circle" } else { "circle or arc" };
        CommandError::new(
            "no_circle",
            format!(
                "There is no {what} at ({}, {}) on {}.",
                num(at[0]),
                num(at[1]),
                w.view().map_or_else(|_| "the view".to_owned(), View::label)
            ),
        )
        .with_hint(format!(
            "Pick a point within {} mm of a circle's edge or of its centre (millimetres from the view's middle); the view has {} circle{} and arc{}.",
            num(reach),
            rounds.len(),
            if rounds.len() == 1 { "" } else { "s" },
            if rounds.len() == 1 { "" } else { "s" },
        ))
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CentreMarkInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// A point on the edge of a circle or arc in the view, or at its centre, in millimetres from the view's middle (at the view's scale). The cross goes at the centre of the circle or arc nearest it.
    #[serde(alias = "edge")]
    at: Option<[f64; 2]>,
    /// Or the centre itself, to put a cross where there is no circle: with `radius` for its size.
    centre: Option<[f64; 2]>,
    /// With `centre`: the radius of the circle the cross is for, in millimetres on the sheet. 0 when left out (the arms then reach 3 mm either side).
    radius: Option<f64>,
    /// How near a circle's edge or centre `at` must be, in millimetres. 3 when left out.
    reach: Option<f64>,
}

fn add_centremark(session: &mut Session, i: CentreMarkInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let (centre, radius) = match (i.at, i.centre) {
        (Some(_), None) => {
            let r = round_for(&w, i.at, i.reach.unwrap_or(SNAP), false)?;
            (r.centre, r.radius)
        }
        (None, Some(c)) => {
            finite2("`centre`", c)?;
            let r = i.radius.unwrap_or(0.0);
            if !r.is_finite() || r < 0.0 {
                return Err(invalid("`radius` is a distance, not less than zero."));
            }
            ((c[0], c[1]), r)
        }
        _ => {
            return Err(invalid(
                "Give either `at` (a point on a circle's edge or at its centre) or `centre`.",
            ));
        }
    };
    let id = put_mark(&mut w, centre, radius);
    let at = w.at;
    w.finish(session, |b| {
        json!({"annotation": id, "centre": point_json(centre), "reach": radius + EXTENSION,
               "mark": note_of(b, at, id)})
    })
}

/// A centre mark for a circle of this radius: a cross whose arms run across the circle and
/// `EXTENSION` beyond its rim, so each arm is `2 r + 6` long.
fn put_mark(w: &mut Work, centre: (f64, f64), radius: f64) -> i64 {
    let mut n = Annotation::new(CENTRE_MARK);
    n.id = w.d.new_id();
    n.view = w.view;
    n.points = vec![vec![centre.0, centre.1]];
    n.value = radius + EXTENSION;
    n.shape = "mark".to_owned();
    let id = n.id;
    w.d.sheets[w.at].annotations.push(n);
    id
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct AutoMarksInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
}

fn auto_centremarks(session: &mut Session, i: AutoMarksInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let circles: Vec<Round> = rounds_of(w.projection()?)
        .into_iter()
        .filter(Round::full)
        .collect();
    if circles.is_empty() {
        return Err(CommandError::new(
            "no_circle",
            format!("{} has no complete circle to mark.", w.view()?.label()),
        )
        .with_hint("Hole edges seen end-on are circles; a view from the side shows lines."));
    }
    // a circle that already has its mark is left as it is, so asking twice adds nothing
    let marked: Vec<(f64, f64)> = w.d.sheets[w.at]
        .annotations
        .iter()
        .filter(|a| a.view == w.view && a.kind == CENTRE_MARK && !a.points.is_empty())
        .filter(|a| a.points[0].len() >= 2)
        .map(|a| (a.points[0][0], a.points[0][1]))
        .collect();
    let (mut added, mut skipped) = (Vec::new(), 0);
    for c in circles {
        if marked
            .iter()
            .any(|m| (m.0 - c.centre.0).hypot(m.1 - c.centre.1) < 0.01)
        {
            skipped += 1;
            continue;
        }
        added.push(put_mark(&mut w, c.centre, c.radius));
    }
    let ids = added.clone();
    w.finish(
        session,
        |_| json!({"annotations": ids, "added": ids.len(), "already_marked": skipped}),
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CentrelineInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// Two points, one on each of two parallel lines of the view (millimetres from the view's middle). The centre line runs midway between the lines, along the stretch where they overlap.
    between: Option<[[f64; 2]; 2]>,
    /// Or the two ends of the line, in the same millimetres.
    through: Option<[[f64; 2]; 2]>,
    /// How near a line a point of `between` must be, in millimetres. 3 when left out.
    reach: Option<f64>,
}

fn add_centreline(session: &mut Session, i: CentrelineInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let (a, b) = match (i.between, i.through) {
        (Some(p), None) => {
            for q in p {
                finite2("a point of `between`", q)?;
            }
            midline(&w, p, i.reach.unwrap_or(SNAP))?
        }
        (None, Some(p)) => {
            for q in p {
                finite2("a point of `through`", q)?;
            }
            let (a, b) = ((p[0][0], p[0][1]), (p[1][0], p[1][1]));
            let length = (b.0 - a.0).hypot(b.1 - a.1);
            if length < 1e-6 {
                return Err(invalid("The two points of `through` are the same point."));
            }
            let (ux, uy) = ((b.0 - a.0) / length, (b.1 - a.1) / length);
            (
                (a.0 - ux * EXTENSION, a.1 - uy * EXTENSION),
                (b.0 + ux * EXTENSION, b.1 + uy * EXTENSION),
            )
        }
        _ => {
            return Err(invalid(
                "Give either `between` (a point on each of two parallel lines) or `through` (the two ends).",
            ));
        }
    };
    let mut n = Annotation::new(CENTRELINE);
    n.id = w.d.new_id();
    n.view = w.view;
    n.points = vec![vec![a.0, a.1], vec![b.0, b.1]];
    n.shape = "line".to_owned();
    let id = n.id;
    w.d.sheets[w.at].annotations.push(n);
    let at = w.at;
    w.finish(session, |b2| {
        json!({"annotation": id, "from": point_json(a), "to": point_json(b),
               "centreline": note_of(b2, at, id)})
    })
}

/// The two ends of a straight piece.
type Seg = ((f64, f64), (f64, f64));

/// The centre line between the two lines the points are on: midway across, along the stretch
/// both lines cover, and `EXTENSION` beyond each end of it.
fn midline(w: &Work, picks: [[f64; 2]; 2], reach: f64) -> Result<Seg, CommandError> {
    let pieces = pieces_of(w.projection()?);
    let mut found = Vec::new();
    for p in picks {
        let at = (p[0], p[1]);
        let best = pieces
            .iter()
            .map(|s| (distance_to_piece(at, *s), *s))
            .filter(|(d, _)| *d <= reach)
            .min_by(|x, y| x.0.total_cmp(&y.0));
        let Some((_, piece)) = best else {
            return Err(CommandError::new(
                "no_line",
                format!(
                    "There is no line at ({}, {}) on {}.",
                    num(p[0]),
                    num(p[1]),
                    w.view()?.label()
                ),
            )
            .with_hint(format!(
                "Pick a point within {} mm of each of the two lines.",
                num(reach)
            )));
        };
        found.push(piece);
    }
    let unit = |s: Seg| {
        let (dx, dy) = (s.1.0 - s.0.0, s.1.1 - s.0.1);
        let l = dx.hypot(dy);
        (dx / l, dy / l)
    };
    let u = unit(found[0]);
    let v = unit(found[1]);
    if (u.0 * v.1 - u.1 * v.0).abs() > 0.0175 {
        return Err(CommandError::new(
            "not_parallel",
            "The two lines are not parallel, so there is no centre line between them.",
        )
        .with_hint("Pick two lines that run the same way (within a degree)."));
    }
    // along u and across it (n), for each line
    let n = (-u.1, u.0);
    let across = |p: (f64, f64)| p.0 * n.0 + p.1 * n.1;
    let along = |p: (f64, f64)| p.0 * u.0 + p.1 * u.1;
    let (c1, c2) = (across(found[0].0), across(found[1].0));
    if (c1 - c2).abs() < 1e-6 {
        return Err(invalid(
            "The two points are on the same line: pick one point on each of two lines.",
        ));
    }
    let span = |s: Seg| {
        let (a, b) = (along(s.0), along(s.1));
        (a.min(b), a.max(b))
    };
    let (s1, s2) = (span(found[0]), span(found[1]));
    let (lo, hi) = (s1.0.max(s2.0), s1.1.min(s2.1));
    if hi - lo < 1e-6 {
        return Err(CommandError::new(
            "no_overlap",
            "The two lines do not overlap along their length, so there is no centre line between them.",
        ));
    }
    let mid = (c1 + c2) / 2.0;
    // (adding zero turns a minus zero into a plain one)
    let at = |t: f64| (t * u.0 + mid * n.0 + 0.0, t * u.1 + mid * n.1 + 0.0);
    Ok((at(lo - EXTENSION), at(hi + EXTENSION)))
}

// ------------------------------------------------------------------ stacks of dimensions

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
enum Direction {
    /// Distances measured along the sheet's X axis; the dimension lines run horizontally.
    Horizontal,
    /// Distances measured along the sheet's Y axis; the dimension lines run vertically.
    Vertical,
}

impl Direction {
    fn name(self) -> &'static str {
        match self {
            Direction::Horizontal => "horizontal",
            Direction::Vertical => "vertical",
        }
    }

    fn along(self, p: &[f64]) -> f64 {
        match self {
            Direction::Horizontal => p[0],
            Direction::Vertical => p[1],
        }
    }

    fn across(self, p: &[f64]) -> f64 {
        match self {
            Direction::Horizontal => p[1],
            Direction::Vertical => p[0],
        }
    }

    /// An offset of `distance` across the dimension line, as the annotation keeps it.
    fn offset(self, distance: f64) -> Vec<f64> {
        match self {
            Direction::Horizontal => vec![0.0, distance],
            Direction::Vertical => vec![distance, 0.0],
        }
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct StackInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// The datum the distances are measured from.
    #[serde(alias = "origin_point")]
    origin: PointSpec,
    /// The points to dimension (at least one), each a point of the model or a place on the view.
    points: Vec<PointSpec>,
    direction: Direction,
    /// How far apart the dimension lines are, in millimetres on the sheet; the first is this far from the datum. Positive puts them above (horizontal) or to the right (vertical), negative below or to the left. 8 when left out.
    spacing: Option<f64>,
    /// How near a corner of the model a point must be to be fixed to it, in millimetres. 3 when left out.
    reach: Option<f64>,
}

/// The datum and the points, each snapped and in the order of their distance from the datum along
/// the direction, nearest first.
type Stack = (
    (Vec<f64>, Option<ShapeRef>),
    Vec<(Vec<f64>, Option<ShapeRef>)>,
);

fn stack_points(
    session: &mut Session,
    w: &Work,
    i: &StackInput,
    allow_zero: bool,
) -> Result<Stack, CommandError> {
    if i.points.is_empty() {
        return Err(invalid("Give at least one point to dimension."));
    }
    let reach = i.reach.unwrap_or(SNAP);
    let origin = w.point(session, &i.origin, reach)?;
    let mut points = Vec::new();
    for (n, p) in i.points.iter().enumerate() {
        let q = w.point(session, p, reach)?;
        let d = i.direction.along(&q.0) - i.direction.along(&origin.0);
        if !allow_zero && d.abs() < 1e-6 {
            return Err(invalid(format!(
                "Point {} is level with the origin in the {} direction, so there is nothing to measure.",
                n + 1,
                i.direction.name()
            )));
        }
        points.push(q);
    }
    let from = i.direction.along(&origin.0);
    points.sort_by(|a, b| {
        (i.direction.along(&a.0) - from)
            .abs()
            .total_cmp(&(i.direction.along(&b.0) - from).abs())
    });
    Ok((origin, points))
}

fn spacing_of(spacing: Option<f64>) -> Result<f64, CommandError> {
    let s = spacing.unwrap_or(SPACING);
    if s.is_finite() && s != 0.0 {
        Ok(s)
    } else {
        Err(invalid(
            "`spacing` is a number of millimetres other than zero.",
        ))
    }
}

fn dimension_between(
    w: &mut Work,
    from: &(Vec<f64>, Option<ShapeRef>),
    to: &(Vec<f64>, Option<ShapeRef>),
    direction: Direction,
    offset: Vec<f64>,
    kind: &str,
) -> i64 {
    let mut n = Annotation::new(kind);
    n.id = w.d.new_id();
    n.view = w.view;
    n.points = vec![from.0.clone(), to.0.clone()];
    n.anchors = vec![from.1.clone(), to.1.clone()];
    n.axis = direction.name().to_owned();
    n.offset = offset;
    let id = n.id;
    w.d.sheets[w.at].annotations.push(n);
    id
}

fn captions(b: &Built, at: usize, ids: &[i64]) -> Vec<Value> {
    ids.iter().map(|id| note_of(b, at, *id)).collect()
}

/// Dimensions from one datum, each as long as the point is far from it, the lines stacked
/// `spacing` apart with the nearest point's on the inside.
fn add_baseline_dimensions(session: &mut Session, i: StackInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let spacing = spacing_of(i.spacing)?;
    let (origin, points) = stack_points(session, &w, &i, false)?;
    let ids: Vec<i64> = points
        .iter()
        .enumerate()
        .map(|(k, p)| {
            let offset = i.direction.offset((k + 1) as f64 * spacing);
            dimension_between(&mut w, &origin, p, i.direction, offset, LINEAR)
        })
        .collect();
    let at = w.at;
    w.finish(
        session,
        |b| json!({"annotations": ids, "dimensions": captions(b, at, &ids)}),
    )
}

/// Dimensions from each point to the next, in one row `spacing` from the datum's line.
fn add_chain_dimensions(session: &mut Session, i: StackInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let spacing = spacing_of(i.spacing)?;
    let (origin, points) = stack_points(session, &w, &i, false)?;
    let mut chain = vec![origin.clone()];
    chain.extend(points);
    for (k, pair) in chain.windows(2).enumerate() {
        let gap = i.direction.along(&pair[1].0) - i.direction.along(&pair[0].0);
        if gap.abs() < 1e-6 {
            return Err(invalid(format!(
                "Points {} and {} are at the same place in the {} direction, so there is nothing to measure between them.",
                k,
                k + 1,
                i.direction.name()
            )));
        }
    }
    let row = i.direction.across(&origin.0) + spacing;
    let ids: Vec<i64> = chain
        .windows(2)
        .map(|pair| {
            // every link's line lies on the one row, whatever height its start is at
            let offset = i.direction.offset(row - i.direction.across(&pair[0].0));
            dimension_between(&mut w, &pair[0], &pair[1], i.direction, offset, LINEAR)
        })
        .collect();
    let at = w.at;
    w.finish(
        session,
        |b| json!({"annotations": ids, "dimensions": captions(b, at, &ids)}),
    )
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct OrdinateInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// The datum the coordinates are measured from.
    #[serde(alias = "origin_point")]
    origin: PointSpec,
    /// The points to give coordinates to (at least one).
    points: Vec<PointSpec>,
    /// `horizontal` gives each point's X coordinate from the datum, written on a row beside the part; `vertical` its Y coordinate, on a column.
    direction: Direction,
    /// How far from the datum's line the row (or column) of values lies, in millimetres on the sheet; negative is below (or to the left of) it. -8 when left out.
    offset: Option<f64>,
    reach: Option<f64>,
}

/// The coordinate of each point from the datum, written at the end of a leader from the point
/// out to a row (or column) beside the part.
fn add_ordinate_dimensions(session: &mut Session, i: OrdinateInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let offset = i.offset.unwrap_or(-SPACING);
    if !offset.is_finite() || offset == 0.0 {
        return Err(invalid(
            "`offset` is a number of millimetres other than zero.",
        ));
    }
    let stack = StackInput {
        doc: None,
        sheet: None,
        view: i.view,
        origin: i.origin,
        points: i.points,
        direction: i.direction,
        spacing: None,
        reach: i.reach,
    };
    let (origin, points) = stack_points(session, &w, &stack, true)?;
    let ids: Vec<i64> = points
        .iter()
        .map(|p| {
            dimension_between(
                &mut w,
                &origin,
                p,
                i.direction,
                i.direction.offset(offset),
                ORDINATE,
            )
        })
        .collect();
    let at = w.at;
    w.finish(
        session,
        |b| json!({"annotations": ids, "dimensions": captions(b, at, &ids)}),
    )
}

// ------------------------------------------------------------------ hole and chamfer notes

/// A hole the part was made with for a thread: the tables' thread, how it is drilled, and where.
struct ThreadHole {
    designation: String,
    pitch: f64,
    metric_coarse: bool,
    tapped: bool,
    hole_diameter: f64,
    through: bool,
    depth: Option<f64>,
    centres: Vec<[f64; 3]>,
}

/// The holes of the part in a file that were made for a thread, with where their centres are.
fn threads_of(path: &Path) -> Vec<ThreadHole> {
    let Ok(document) = sf_assembly::read_document(path) else {
        return vec![];
    };
    if document.kind != DocKind::Part {
        return vec![];
    }
    // a feature's numbers are expressions: read them with the part's own parameters
    let mut params = sf_core::params::ParameterTable::from_json(
        document
            .model
            .get("parameters")
            .and_then(Value::as_array)
            .map_or(&[][..], Vec::as_slice),
    );
    params.evaluate_all();
    let folder = path
        .parent()
        .map(|p| p.display().to_string())
        .unwrap_or_default();
    let built = sf_part::rebuild(&document.model, &folder);
    let features = document
        .model
        .get("features")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = Vec::new();
    for f in &features {
        if f.get("suppressed").and_then(Value::as_bool) == Some(true)
            || f.get("type").and_then(Value::as_str) != Some("hole")
        {
            continue;
        }
        let Some(t) = sf_standards::Thread::find(
            f.get("standard")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim(),
        ) else {
            continue;
        };
        let tapped = f.get("purpose").and_then(Value::as_str) == Some("tapped");
        let sketch = f.get("sketch_id").and_then(Value::as_i64).unwrap_or(0);
        let centres: Vec<[f64; 3]> = built
            .sketches
            .get(&sketch)
            .map(|sk| {
                sk.entities
                    .values()
                    .filter(|e| e.kind == "circle" && !e.construction)
                    .filter_map(|e| sk.points.get(e.points.first()?))
                    .map(|p| sk.plane.to_3d(p.x, p.y))
                    .collect()
            })
            .unwrap_or_default();
        let fit = match f.get("fit").and_then(Value::as_str) {
            Some("close") => sf_standards::Fit::Close,
            Some("coarse") => sf_standards::Fit::Coarse,
            _ => sf_standards::Fit::Medium,
        };
        out.push(ThreadHole {
            designation: t.designation.clone(),
            pitch: t.pitch,
            metric_coarse: t.family == sf_standards::Family::MetricCoarse,
            tapped,
            hole_diameter: if tapped {
                t.tap_drill
            } else {
                sf_standards::clearance_hole(t.major, fit)
            },
            through: f.get("through").and_then(Value::as_bool) != Some(false),
            depth: f
                .get("depth")
                .filter(|d| !d.is_null())
                .and_then(|d| params.eval(&sf_core::params::py_str(d)).ok()),
            centres,
        });
    }
    out
}

/// What a tapped hole is called: `M8 x 1.25`, or `M8 TAPPED` in the other style.
fn thread_words(t: &ThreadHole, tapped_word: bool) -> String {
    let mut text = if tapped_word {
        format!("{} TAPPED", t.designation)
    } else if t.metric_coarse {
        format!("{} x {}", t.designation, trim(t.pitch))
    } else {
        t.designation.replacen('x', " x ", 1)
    };
    if !t.through
        && let Some(depth) = t.depth
    {
        text.push_str(&format!(" x {} DEEP", num(depth)));
    }
    text
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HoleNoteInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// A point on the edge of the hole's circle, or at its centre, in millimetres from the view's middle (at the view's scale).
    #[serde(alias = "edge")]
    at: Option<[f64; 2]>,
    /// Say this instead of the words made from the hole.
    text: Option<String>,
    /// For a plain hole: whether it goes right through. True when left out, unless `depth` is given.
    through: Option<bool>,
    /// For a blind hole: how deep it is, in millimetres. The note then reads `<diameter sign>6.6 x 10 DEEP`.
    depth: Option<f64>,
    /// `pitch` (the default) names a tapped hole by its thread, `M8 x 1.25`; `tapped` says `M8 TAPPED`.
    thread_style: Option<String>,
    /// Where the text sits from the point on the rim the arrow touches, `[along, across]`. `[8, 8]` when left out.
    offset: Option<[f64; 2]>,
    reach: Option<f64>,
}

/// A leader on a hole saying what it is: the diameter and `THRU` (or the depth), or the thread
/// when the part has a tapped hole of that size there.
fn add_hole_note(session: &mut Session, i: HoleNoteInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let tapped_word = match i.thread_style.as_deref() {
        None | Some("pitch") => false,
        Some("tapped") => true,
        Some(_) => return Err(invalid("`thread_style` is `pitch` or `tapped`.")),
    };
    if let Some(d) = i.depth
        && (!d.is_finite() || d <= 0.0)
    {
        return Err(invalid("`depth` is a distance above zero."));
    }
    let round = round_for(&w, i.at, i.reach.unwrap_or(SNAP), false)?;
    let scale = w.scale()?;
    let diameter = 2.0 * round.radius / scale;
    // the thread the part has at this hole, if it has one
    let thread = {
        let sheet = w.sheet()?;
        let view = w.view()?;
        let (frame, centre, _, _, _) = view_frame(&w.prior, sheet, view)?;
        let file = w
            .prior
            .drawing
            .view_model(sheet, view)
            .and_then(|m| m.reference.resolve(&w.prior.base))
            .filter(|p| p.exists());
        file.map(|p| threads_of(&p))
            .unwrap_or_default()
            .into_iter()
            .find(|t| {
                t.tapped
                    && (t.hole_diameter - diameter).abs() <= 0.02 * diameter + 0.01
                    && t.centres.iter().any(|c| {
                        let (x, y) = to_paper(*c, &frame, centre);
                        (x * scale - round.centre.0).hypot(y * scale - round.centre.1)
                            <= 0.1 * round.radius + 0.2
                    })
            })
    };
    let words = match (&i.text, &thread) {
        (Some(t), _) if !t.is_empty() => t.clone(),
        (_, Some(t)) => thread_words(t, tapped_word),
        _ => match i.depth {
            Some(d) if i.through != Some(true) => {
                format!("\u{d8}{} x {} DEEP", num(diameter), num(d))
            }
            _ if i.through == Some(false) => {
                return Err(invalid("A blind hole needs its `depth`, or say `text`."));
            }
            _ => format!("\u{d8}{} THRU", num(diameter)),
        },
    };
    // the arrow touches the rim up and to the right of the hole
    let c = std::f64::consts::FRAC_1_SQRT_2;
    let tip = (
        round.centre.0 + round.radius * c,
        round.centre.1 + round.radius * c,
    );
    let mut n = Annotation::new(LEADER);
    n.id = w.d.new_id();
    n.view = w.view;
    n.points = vec![vec![tip.0, tip.1]];
    n.offset = i.offset.map_or_else(|| vec![8.0, 8.0], |o| o.to_vec());
    n.text = words.clone();
    n.shape = "callout".to_owned();
    n.value = diameter;
    let id = n.id;
    w.d.sheets[w.at].annotations.push(n);
    let at = w.at;
    let thread_info = thread
        .as_ref()
        .map(|t| json!({"designation": t.designation, "pitch": t.pitch, "tapped": t.tapped}));
    w.finish(session, |b| {
        json!({"annotation": id, "text": words, "diameter": diameter,
               "centre": point_json(round.centre), "thread": thread_info,
               "note": note_of(b, at, id)})
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ChamferInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    view: Ref,
    /// The two ends of the chamfer's edge in the view (two points of the model, or places on the view).
    points: Vec<PointSpec>,
    /// Where the text sits from the middle of the edge, `[along, across]`. `[8, 8]` when left out.
    offset: Option<[f64; 2]>,
    /// Say this instead of the sizes read from the two points.
    text: Option<String>,
    reach: Option<f64>,
}

/// A leader on a chamfer: `1.5 x 45°` when its two legs are alike, otherwise the two legs
/// (`2 x 1`), measured along the sheet's axes at model size.
fn add_chamfer_dimension(session: &mut Session, i: ChamferInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    if i.points.len() != 2 {
        return Err(invalid(format!(
            "A chamfer takes the two ends of its edge; {} points were given.",
            i.points.len()
        )));
    }
    let reach = i.reach.unwrap_or(SNAP);
    let a = w.point(session, &i.points[0], reach)?;
    let b = w.point(session, &i.points[1], reach)?;
    let scale = w.scale()?;
    let (dx, dy) = (
        (b.0[0] - a.0[0]).abs() / scale,
        (b.0[1] - a.0[1]).abs() / scale,
    );
    let words = match i.text.filter(|t| !t.is_empty()) {
        Some(t) => t,
        None => {
            if dx < 1e-6 || dy < 1e-6 {
                return Err(invalid(
                    "The two points lie along a horizontal or vertical line: a chamfer's edge runs at an angle across the corner.",
                ));
            }
            if (dx - dy).abs() < 0.005 {
                format!("{} x 45°", num(dx))
            } else {
                format!("{} x {}", num(dx), num(dy))
            }
        }
    };
    let tip = ((a.0[0] + b.0[0]) / 2.0, (a.0[1] + b.0[1]) / 2.0);
    let mut n = Annotation::new(LEADER);
    n.id = w.d.new_id();
    n.view = w.view;
    n.points = vec![vec![tip.0, tip.1]];
    n.anchors = vec![None];
    n.offset = i.offset.map_or_else(|| vec![8.0, 8.0], |o| o.to_vec());
    n.text = words.clone();
    n.shape = "callout".to_owned();
    let id = n.id;
    w.d.sheets[w.at].annotations.push(n);
    let at = w.at;
    w.finish(session, |b2| {
        json!({"annotation": id, "text": words, "legs": [dx, dy], "note": note_of(b2, at, id)})
    })
}

// ------------------------------------------------------------------ tolerances

#[derive(Deserialize, JsonSchema, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub(super) enum ToleranceKind {
    /// `25 ±0.1`: the number is `plus`.
    Symmetric,
    /// The two limits themselves one over the other, `25.2` over `24.9`, in place of the value.
    Limits,
    /// `25` with `+0.2` over `-0.1` after it.
    Deviation,
    /// The deviations of the dimension's `fit` class (ISO 286: `H7`, `g6` ..., or a fit of two such as `H7/g6`, hole first: both are written, one over the other) for its size, written
    /// after the value: `25 H7` with `+0.021` over `0`.
    #[serde(rename = "fit")]
    Fit,
    /// Like `fit`, but the two limits themselves are written in place of the value: `25.021` over `25`.
    #[serde(rename = "fit_limits")]
    FitLimits,
    /// Take the tolerance off.
    None,
}

#[derive(Deserialize, JsonSchema, Clone)]
#[serde(deny_unknown_fields)]
pub(super) struct ToleranceInput {
    pub kind: ToleranceKind,
    /// How far above the value the upper limit is, in millimetres at model size. For `symmetric` this is the one number (`minus` is the same).
    pub plus: Option<f64>,
    /// How far below the value the lower limit is (a positive number; a negative one puts the lower limit above the value). Not for `symmetric`.
    pub minus: Option<f64>,
}

const TOLERANT: [&str; 5] = [LINEAR, ALIGNED, RADIUS, DIAMETER, ORDINATE];

/// Put a tolerance and a fit on a dimension, or take them off.
pub(super) fn apply_tolerance(
    n: &mut Annotation,
    tolerance: Option<&ToleranceInput>,
    fit: Option<&str>,
    scale: f64,
) -> Result<(), CommandError> {
    if tolerance.is_none() && fit.is_none() {
        return Ok(());
    }
    if !TOLERANT.contains(&n.kind.as_str()) {
        return Err(invalid(format!(
            "A tolerance or a fit goes on a linear, aligned, radius, diameter or ordinate dimension; annotation {} is a {}.",
            n.id, n.kind
        )));
    }
    if let Some(t) = tolerance {
        let number = |what: &str, v: Option<f64>| match v {
            Some(x) if x.is_finite() => Ok(x),
            Some(_) => Err(invalid(format!("`{what}` must be a number."))),
            None => Ok(0.0),
        };
        n.tolerance = match t.kind {
            ToleranceKind::None => None,
            kind @ (ToleranceKind::Fit | ToleranceKind::FitLimits) => {
                // (the fit given now, else the one already on the dimension)
                let class = fit.map_or(n.fit.as_str(), str::trim).to_owned();
                if class.is_empty() {
                    return Err(invalid(
                        "A tolerance from a fit needs the fit class: give `fit`, such as `H7` or `g6`.",
                    ));
                }
                let size = n.measure() / if scale == 0.0 { 1.0 } else { scale };
                sf_standards::iso286::fit_deviations(size, &class).map_err(invalid)?;
                Some(Tolerance {
                    kind: if kind == ToleranceKind::Fit {
                        TOL_FIT
                    } else {
                        TOL_FIT_LIMITS
                    }
                    .into(),
                    plus: 0.0,
                    minus: 0.0,
                })
            }
            ToleranceKind::Symmetric => {
                let one = match (t.plus, t.minus) {
                    (Some(p), Some(m)) if (p - m).abs() > 1e-12 => {
                        return Err(invalid(
                            "A symmetric tolerance is one number: give `plus` only, or use `deviation` for two different ones.",
                        ));
                    }
                    (Some(p), _) => number("plus", Some(p))?,
                    (None, Some(m)) => number("minus", Some(m))?,
                    (None, None) => {
                        return Err(invalid("A symmetric tolerance needs `plus`, its number."));
                    }
                };
                if one <= 0.0 {
                    return Err(invalid("A symmetric tolerance is more than zero."));
                }
                Some(Tolerance {
                    kind: TOL_SYMMETRIC.into(),
                    plus: one,
                    minus: one,
                })
            }
            kind @ (ToleranceKind::Limits | ToleranceKind::Deviation) => {
                let (plus, minus) = (number("plus", t.plus)?, number("minus", t.minus)?);
                let limits = kind == ToleranceKind::Limits;
                if (limits && plus + minus <= 0.0) || plus + minus < 0.0 {
                    return Err(invalid(
                        "The upper limit must lie above the lower one: `plus` and `minus` together must be more than zero.",
                    ));
                }
                Some(Tolerance {
                    kind: if limits { TOL_LIMITS } else { TOL_DEVIATION }.into(),
                    plus,
                    minus,
                })
            }
        };
    }
    if let Some(f) = fit {
        let f = f.trim();
        if f.chars().count() > 12 {
            return Err(invalid("A fit is a short text such as `H7`."));
        }
        n.fit = f.to_owned();
    }
    Ok(())
}

// ------------------------------------------------------------------ tables

/// A column heading's text.
fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        Value::Number(n) => match n.as_f64() {
            Some(f) if n.is_f64() => num(f),
            _ => n.to_string(),
        },
        other => other.to_string(),
    }
}

fn cells(rows: &[Vec<Value>], columns: usize) -> Result<Vec<Vec<String>>, CommandError> {
    rows.iter()
        .enumerate()
        .map(|(n, r)| {
            if r.len() > columns {
                return Err(invalid(format!(
                    "Row {} has {} cells and the table has {columns} columns.",
                    n + 1,
                    r.len()
                )));
            }
            let mut row: Vec<String> = r.iter().map(text_of).collect();
            row.resize(columns, String::new());
            Ok(row)
        })
        .collect()
}

fn check_widths(widths: &[f64], columns: usize) -> Result<(), CommandError> {
    if widths.len() != columns {
        return Err(invalid(format!(
            "`widths` has {} numbers and the table has {columns} columns: give one width for each.",
            widths.len()
        )));
    }
    if widths.iter().any(|w| !w.is_finite() || *w <= 0.0) {
        return Err(invalid(
            "Every column width is a number of millimetres above zero.",
        ));
    }
    Ok(())
}

/// Put a table on the sheet where the command says, or in the free corner of the frame.
#[allow(clippy::too_many_arguments)]
fn place(
    w: &mut Work,
    mut t: Table,
    at: Option<[f64; 2]>,
    corner: Option<&str>,
) -> Result<i64, CommandError> {
    let sheet = &w.d.sheets[w.at];
    let spot = match at {
        Some(a) => {
            finite2("`at`", a)?;
            (a[0], a[1])
        }
        None => free_corner(&w.d, sheet),
    };
    let corner = corner.unwrap_or(if at.is_some() {
        "bottom-left"
    } else {
        "top-right"
    });
    check_corner(corner)?;
    t.id = w.d.new_id();
    (t.x, t.y) = spot;
    t.corner = corner.to_owned();
    let id = t.id;
    w.d.sheets[w.at].tables.push(t);
    Ok(id)
}

fn table_json(t: &Table) -> Value {
    json!({"id": t.id, "kind": t.kind, "title": t.title, "at": [t.x, t.y], "corner": t.corner,
           "columns": t.columns, "widths": t.widths, "rows": t.rows,
           "size": [t.width(), t.height()], "view": t.view})
}

pub(super) fn tables_json(sheet: &Sheet) -> Value {
    Value::Array(sheet.tables.iter().map(table_json).collect())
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

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct HoleTableInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The view whose holes (complete circles) are listed.
    view: Ref,
    /// The datum the X and Y of each hole are measured from, in millimetres from the view's middle. The lower left corner of the view's lines when left out.
    origin: Option<[f64; 2]>,
    /// Where the table goes on the sheet, in millimetres from its lower left corner. The top right of the frame, under any table already there, when left out.
    at: Option<[f64; 2]>,
    /// Which corner of the table `at` is: `bottom-left` (the default with `at`), `bottom-right`, `top-right` (the default without), `top-left`.
    corner: Option<String>,
    /// The title row. `HOLE TABLE` when left out; an empty text leaves the row out.
    title: Option<String>,
    /// Write each hole's tag beside it in the view. True when left out.
    tags: Option<bool>,
}

/// Every complete circle of a view as a row of a table: its tag (the letter of its size, `A` for
/// the largest, and its number among holes of that size, counted from the top row down and from
/// the left along a row), its X and Y from the datum, its diameter, and how many holes of that
/// size there are. The tags are written beside the holes in the view.
fn add_hole_table(session: &mut Session, i: HoleTableInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), Some(&i.view))?;
    let scale = w.scale()?;
    let (circles, bounds) = {
        let p = w.projection()?;
        let c: Vec<Round> = rounds_of(p).into_iter().filter(Round::full).collect();
        (c, p.bounds)
    };
    if circles.is_empty() {
        return Err(CommandError::new(
            "no_circle",
            format!("{} has no complete circle to list.", w.view()?.label()),
        )
        .with_hint("Hole edges seen end-on are circles; a view from the side shows lines."));
    }
    let origin = match i.origin {
        Some(o) => {
            finite2("`origin`", o)?;
            (o[0], o[1])
        }
        None => (bounds.0, bounds.1),
    };
    let title = i.title.unwrap_or_else(|| "HOLE TABLE".to_owned());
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
    let columns: Vec<String> = ["TAG", "X", "Y", "DIA", "QTY"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let rows: Vec<Vec<String>> = holes
        .iter()
        .map(|(g, n, r)| {
            vec![
                format!("{}{n}", letters(*g)),
                num((r.centre.0 - origin.0) / scale),
                num((r.centre.1 - origin.1) / scale),
                format!("\u{d8}{}", num(2.0 * r.radius / scale)),
                counted[*g].to_string(),
            ]
        })
        .collect();
    let mut t = Table::new(HOLE_TABLE);
    t.title = title;
    t.view = w.view;
    t.widths = fitted_widths(&columns, &rows, t.text_height);
    t.columns = columns;
    t.rows = rows.clone();
    t.origin = vec![origin.0, origin.1];
    let id = place(&mut w, t, i.at, i.corner.as_deref())?;
    let mut tags = Vec::new();
    if i.tags.unwrap_or(true) {
        for (g, n, r) in &holes {
            let mut note = Annotation::new(NOTE);
            note.id = w.d.new_id();
            note.view = w.view;
            note.points = vec![vec![r.centre.0, r.centre.1]];
            let lean = r.radius * std::f64::consts::FRAC_1_SQRT_2 + 0.8;
            note.offset = vec![lean, lean];
            note.text = format!("{}{n}", letters(*g));
            note.owner = id;
            tags.push(note.id);
            w.d.sheets[w.at].annotations.push(note);
        }
    }
    let at = w.at;
    w.finish(session, |b| {
        let table = b.drawing.sheets[at]
            .table(id)
            .map_or(Value::Null, table_json);
        json!({"table": id, "rows": rows, "tags": tags, "origin": point_json(origin),
               "holes": table})
    })
}

#[derive(Deserialize, JsonSchema, Default)]
#[serde(deny_unknown_fields)]
struct RevisionRow {
    /// The revision's letter or number.
    #[serde(default)]
    rev: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    date: String,
    /// Who made the change.
    #[serde(default)]
    by: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct RevisionInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The revisions, one row each, in the order they are written.
    rows: Vec<RevisionRow>,
    /// Where the table goes on the sheet. The top right of the frame, under any table already there, when left out.
    at: Option<[f64; 2]>,
    /// Which corner of the table `at` is (see `drawing.add_hole_table`).
    corner: Option<String>,
    /// The title row. `REVISIONS` when left out; an empty text leaves it out.
    title: Option<String>,
}

fn add_revision_table(session: &mut Session, i: RevisionInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), None)?;
    let columns: Vec<String> = ["REV", "DESCRIPTION", "DATE", "BY"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
    let rows: Vec<Vec<String>> = i
        .rows
        .iter()
        .map(|r| {
            vec![
                r.rev.clone(),
                r.description.clone(),
                r.date.clone(),
                r.by.clone(),
            ]
        })
        .collect();
    let mut t = Table::new(REVISION_TABLE);
    t.title = i.title.unwrap_or_else(|| "REVISIONS".to_owned());
    let mut widths = fitted_widths(&columns, &rows, t.text_height);
    widths[1] = widths[1].max(60.0);
    t.widths = widths;
    t.columns = columns;
    t.rows = rows;
    let id = place(&mut w, t, i.at, i.corner.as_deref())?;
    let at = w.at;
    w.finish(session, |b| {
        json!({"table": id, "revisions": b.drawing.sheets[at].table(id).map_or(Value::Null, table_json)})
    })
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct CustomTableInput {
    doc: Option<String>,
    sheet: Option<Ref>,
    /// The column headings (at least one).
    columns: Vec<String>,
    /// The rows: a list of cells for each, text or numbers. A short row is filled out with empty cells.
    #[serde(default)]
    rows: Vec<Vec<Value>>,
    /// Where the table goes on the sheet, in millimetres from its lower left corner. The top right of the frame, under any table already there, when left out.
    #[serde(alias = "position")]
    at: Option<[f64; 2]>,
    /// Which corner of the table `at` is (see `drawing.add_hole_table`).
    corner: Option<String>,
    /// One width for each column, in millimetres. Wide enough for the longest cell when left out.
    widths: Option<Vec<f64>>,
    /// A title row across the top. None when left out.
    title: Option<String>,
    /// The height of a row, in millimetres. 7 when left out.
    row_height: Option<f64>,
    /// The height of the text, in millimetres. 3 when left out.
    text_height: Option<f64>,
    /// Show the column headings as a row. True when left out.
    heading: Option<bool>,
}

fn add_custom_table(session: &mut Session, i: CustomTableInput) -> CommandResult {
    let mut w = Work::open(session, i.doc.as_deref(), i.sheet.as_ref(), None)?;
    if i.columns.is_empty() {
        return Err(invalid("A table needs at least one column."));
    }
    let rows = cells(&i.rows, i.columns.len())?;
    let mut t = Table::new(CUSTOM_TABLE);
    t.title = i.title.unwrap_or_default();
    if let Some(h) = i.row_height {
        if !h.is_finite() || h <= 0.0 {
            return Err(invalid(
                "`row_height` is a number of millimetres above zero.",
            ));
        }
        t.row_height = h;
    }
    if let Some(h) = i.text_height {
        if !h.is_finite() || h <= 0.0 {
            return Err(invalid(
                "`text_height` is a number of millimetres above zero.",
            ));
        }
        t.text_height = h;
    }
    t.heading = i.heading.unwrap_or(true);
    t.widths = match i.widths {
        Some(widths) => {
            check_widths(&widths, i.columns.len())?;
            widths
        }
        None => fitted_widths(&i.columns, &rows, t.text_height),
    };
    t.columns = i.columns;
    t.rows = rows;
    let id = place(&mut w, t, i.at, i.corner.as_deref())?;
    let at = w.at;
    w.finish(session, |b| {
        json!({"table": id, "custom": b.drawing.sheets[at].table(id).map_or(Value::Null, table_json)})
    })
}

/// What `drawing.set_annotation` may change on a table.
pub(super) struct TableEdit<'a> {
    pub at: Option<[f64; 2]>,
    pub corner: Option<&'a str>,
    pub title: Option<&'a str>,
    pub columns: Option<&'a [String]>,
    pub rows: Option<&'a [Vec<Value>]>,
    pub widths: Option<&'a [f64]>,
}

pub(super) fn edit_table(t: &mut Table, e: &TableEdit) -> Result<(), CommandError> {
    if let Some(a) = e.at {
        finite2("`at`", a)?;
        (t.x, t.y) = (a[0], a[1]);
    }
    if let Some(c) = e.corner {
        check_corner(c)?;
        t.corner = c.to_owned();
    }
    if let Some(title) = e.title {
        t.title = title.to_owned();
    }
    let columns = e.columns.map_or(t.columns.len(), <[String]>::len);
    if columns == 0 {
        return Err(invalid("A table needs at least one column."));
    }
    let refit = e.columns.is_some() || e.rows.is_some();
    if let Some(c) = e.columns {
        t.columns = c.to_vec();
    }
    match e.rows {
        Some(r) => t.rows = cells(r, columns)?,
        None if e.columns.is_some() => {
            for row in &mut t.rows {
                row.resize(columns, String::new());
            }
        }
        None => {}
    }
    match e.widths {
        Some(w) => {
            check_widths(w, columns)?;
            t.widths = w.to_vec();
        }
        None if refit => t.widths = fitted_widths(&t.columns, &t.rows, t.text_height),
        None => {}
    }
    Ok(())
}

// ------------------------------------------------------------------ the commands

pub(super) fn register(r: &mut CommandRegistry) {
    r.add(MODULE, "drawing.add_centremark", CommandKind::Write,
        "Put a centre mark (a cross) on a circle or arc of a view: pick it with `at` (a point on its edge or at its centre, millimetres from the view's middle), or give `centre` (and `radius`). The arms run across the circle and 3 mm past its rim. The answer gives the centre and the reach of the arms.",
        add_centremark);
    r.add(MODULE, "drawing.add_centreline", CommandKind::Write,
        "Put a centre line on a view: midway between two parallel lines (`between`: a point on each, along the stretch where they overlap) or through two points (`through`). It reaches 3 mm past each end.",
        add_centreline);
    r.add(MODULE, "drawing.auto_centremarks", CommandKind::Write,
        "Put a centre mark on every complete circle of a view (the hole edges), leaving alone any circle that already has one. The answer lists the marks made.",
        auto_centremarks);
    r.add(MODULE, "drawing.add_baseline_dimensions", CommandKind::Write,
        "Dimension points from one datum: each dimension is the distance of a point from the `origin` along `direction` (horizontal or vertical), the lines stacked `spacing` millimetres apart with the nearest point inside. Points are given as in drawing.add_dimension and are fixed to the corners of the model they are at.",
        add_baseline_dimensions);
    r.add(MODULE, "drawing.add_chain_dimensions", CommandKind::Write,
        "Dimension points one after the other: the distance from the `origin` to the nearest point, from that to the next, and so on, all in one row `spacing` millimetres from the datum's line.",
        add_chain_dimensions);
    r.add(MODULE, "drawing.add_ordinate_dimensions", CommandKind::Write,
        "Give points their coordinates from a datum: each is a leader from the point out to a row (direction `horizontal`: the X coordinate) or column (`vertical`: the Y coordinate) beside the part, with the signed distance from the `origin` written on it.",
        add_ordinate_dimensions);
    r.add(MODULE, "drawing.add_hole_note", CommandKind::Write,
        "Write what a hole is on a leader: `<diameter sign>6.6 THRU` from the circle's diameter (`<diameter sign>6.6 x 10 DEEP` with `depth`), or, when the part has a hole tapped for a thread at that place (feature.add_hole with a `standard` and purpose `tapped`), the thread: `M8 x 1.25` (or `M8 TAPPED`).",
        add_hole_note);
    r.add(MODULE, "drawing.add_chamfer_dimension", CommandKind::Write,
        "Write the size of a chamfer on a leader, from the two ends of its edge in the view: `1.5 x 45°` when both legs are alike, else the two legs.",
        add_chamfer_dimension);
    r.add(MODULE, "drawing.add_hole_table", CommandKind::Write,
        "Put a table of the holes of a view on the sheet: every complete circle with its tag (letter by size, largest A, then its number), X and Y from the origin, diameter and how many are of that size. The tags are written beside the holes in the view. Taking the table off takes the tags.",
        add_hole_table);
    r.add(MODULE, "drawing.add_revision_table", CommandKind::Write,
        "Put a revision table on a sheet: a row for each revision with its letter, description, date and who made it.",
        add_revision_table);
    r.add(MODULE, "drawing.add_custom_table", CommandKind::Write,
        "Put a table of words on a sheet: column headings, rows of cells, a position in millimetres on the sheet, column widths and an optional title row.",
        add_custom_table);
}
