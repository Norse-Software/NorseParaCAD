//! A section through an assembly, part by part.
//!
//! Every part the plane goes through is cut by itself, so parts that run into each other (a screw
//! in its tapped hole) are all there. Neighbouring parts get different hatches, and a part keeps
//! the one it was given for as long as it does not clash with a new neighbour. Fasteners from the
//! catalogue are drawn whole when the plane runs along them, as drawings are read (ISO 128-50);
//! a plane across one shows it cut. A person can name other parts to leave whole (a shaft, a key)
//! or fasteners to cut after all.
//!
//! The settings are kept on the view under [`SECTION_PARTS`]. A drawing made before they existed
//! has none and cuts everything, as it did.

use indexmap::IndexMap;
use serde_json::{Map, Value, json};
use sf_assembly::leaves::{Leaf, Leaves};
use sf_kernel::{BoolOp, Shape};

use crate::hatch::Hatch;
use crate::hlr::{V3, cut_faces, dot, project_parts, unit};
use crate::model::View;
use crate::projection::{CUT, CutPart, Projection};

/// The key of the view's settings among its other keys.
pub const SECTION_PARTS: &str = "section_parts";

// ------------------------------------------------------------------ the settings

/// Which parts a section leaves whole, and which hatch each part was given.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SectionParts {
    /// Leave the catalogue's bolts, screws, nuts, washers and pins whole where the plane runs
    /// along them.
    pub fasteners: bool,
    /// The parts (or sub-assemblies) to leave whole whatever they are, by key.
    pub whole: Vec<String>,
    /// The parts to cut whatever they are, by key.
    pub cut: Vec<String>,
    /// The hatch each part was given, by key. Kept for parts that are away for a while too.
    pub slots: IndexMap<String, usize>,
}

fn words(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// How well a listed key fits a part: the length of the key when it is the part or a
/// sub-assembly it is in.
fn fits(listed: &[String], key: &str) -> Option<usize> {
    listed
        .iter()
        .filter(|l| {
            key.strip_prefix(l.as_str())
                .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
        })
        .map(String::len)
        .max()
}

impl SectionParts {
    /// What a new section of an assembly starts with.
    pub fn starting() -> SectionParts {
        SectionParts {
            fasteners: true,
            ..SectionParts::default()
        }
    }

    pub fn of(view: &View) -> SectionParts {
        let Some(v) = view.extra.get(SECTION_PARTS) else {
            return SectionParts::default();
        };
        SectionParts {
            fasteners: v.get("fasteners").and_then(Value::as_bool).unwrap_or(false),
            whole: words(v, "whole"),
            cut: words(v, "cut"),
            slots: v
                .get("slots")
                .and_then(Value::as_object)
                .map(|o| {
                    o.iter()
                        .filter_map(|(k, n)| Some((k.clone(), usize::try_from(n.as_u64()?).ok()?)))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    pub fn put_on(&self, view: &mut View) {
        if *self == SectionParts::default() {
            view.extra.remove(SECTION_PARTS);
            return;
        }
        let mut m = Map::new();
        m.insert("fasteners".into(), json!(self.fasteners));
        m.insert("whole".into(), json!(self.whole));
        m.insert("cut".into(), json!(self.cut));
        m.insert(
            "slots".into(),
            Value::Object(
                self.slots
                    .iter()
                    .map(|(k, n)| (k.clone(), json!(n)))
                    .collect(),
            ),
        );
        view.extra
            .insert(SECTION_PARTS.to_owned(), Value::Object(m));
    }

    /// Whether a part is drawn whole by a plane with this normal. The part's own entry counts
    /// before that of a sub-assembly it is in.
    pub fn leaves_whole(&self, part: &Leaf, normal: V3) -> bool {
        match (fits(&self.whole, &part.key), fits(&self.cut, &part.key)) {
            (Some(w), Some(c)) => w > c,
            (Some(_), None) => true,
            (None, Some(_)) => false,
            // a plane more along the fastener than across it
            (None, None) => {
                self.fasteners
                    && part.fastener
                    && dot(unit(part.axis), unit(normal)).abs() < std::f64::consts::FRAC_1_SQRT_2
            }
        }
    }
}

// ------------------------------------------------------------------ cutting

/// An assembly cut open: what is left of it to draw, the faces the plane made with the part each
/// belongs to (its place in `parts`), the parts the plane goes through, and what went wrong.
pub(crate) struct Cut {
    /// What is drawn of each part, with the part's name.
    pub shapes: Vec<(String, Shape)>,
    pub faces: Vec<(usize, Shape)>,
    pub parts: Vec<CutPart>,
    pub warnings: Vec<String>,
}

impl Cut {
    pub fn shape(&self) -> Shape {
        sf_kernel::compound(&self.shapes.iter().map(|(_, s)| s).collect::<Vec<_>>())
    }
}

/// Look at a cut assembly. When the lines of the whole cannot be found, the parts are tried one
/// by one and those that cannot be drawn are left out and named.
pub(crate) fn look(
    mut cut: Cut,
    direction: V3,
    up: V3,
    hidden: bool,
    tangents: bool,
) -> Projection {
    let mut p = project_parts(&cut.shape(), direction, up, hidden, tangents, &cut.faces);
    if !p.ok() {
        let mut bad: Vec<String> = Vec::new();
        cut.shapes.retain(|(name, s)| {
            let alone = project_parts(s, direction, up, hidden, tangents, &[]);
            if !alone.ok() {
                cut.warnings
                    .push(format!("{name} is left out: {}", alone.error));
                bad.push(name.clone());
            }
            alone.ok()
        });
        if !bad.is_empty() && !cut.shapes.is_empty() {
            cut.faces
                .retain(|(n, _)| !bad.contains(&cut.parts[*n].name));
            p = project_parts(&cut.shape(), direction, up, hidden, tangents, &cut.faces);
        }
    }
    p.parts = cut.parts;
    p.warnings = cut.warnings;
    p
}

/// How near the plane counts as on it.
const ON_PLANE: f64 = 1e-6;
/// A fastener with more faces than this has its thread cut as geometry: taking it out of the part
/// it stands in would take long and leave a ragged edge.
const PLAIN_FACES: usize = 60;

/// A part with where it lies: how far its box reaches behind and in front of the plane.
struct Placed<'a> {
    leaf: &'a Leaf,
    min: V3,
    max: V3,
    back: f64,
    front: f64,
}

impl Placed<'_> {
    fn crosses(&self) -> bool {
        self.back < -ON_PLANE && self.front > ON_PLANE
    }

    fn meets(&self, o: &Placed) -> bool {
        (0..3).all(|i| self.min[i] <= o.max[i] && o.min[i] <= self.max[i])
    }
}

fn along(p: V3, point: V3, n: V3) -> f64 {
    dot([p[0] - point[0], p[1] - point[1], p[2] - point[2]], n)
}

fn corners(min: V3, max: V3) -> impl Iterator<Item = V3> {
    (0..8).map(move |k| [0, 1, 2].map(|i| if k >> i & 1 == 0 { min[i] } else { max[i] }))
}

/// Cut every part the plane goes through, by itself. The side `normal` points to is taken away.
pub(crate) fn cut(
    leaves: &Leaves,
    point: V3,
    normal: V3,
    rules: &SectionParts,
    hatched: bool,
) -> Cut {
    let n = unit(normal);
    let mut out = Cut {
        shapes: vec![],
        faces: vec![],
        parts: vec![],
        warnings: leaves.problems.clone(),
    };
    let mut placed: Vec<Placed> = Vec::new();
    for leaf in &leaves.parts {
        // (an empty shape must not be asked for its box: the kernel does not survive it)
        let bounds = (!leaf.shape.is_null()).then(|| leaf.shape.bounding_box());
        match bounds {
            Some(Ok(Some(b))) => {
                let d = || corners(b.min, b.max).map(|c| along(c, point, n));
                placed.push(Placed {
                    leaf,
                    min: b.min,
                    max: b.max,
                    back: d().fold(f64::INFINITY, f64::min),
                    front: d().fold(f64::NEG_INFINITY, f64::max),
                });
            }
            _ => out
                .warnings
                .push(format!("{} is left out: it has no size", leaf.name)),
        }
    }
    // a box can reach over a slanting plane where the part itself does not
    for p in placed.iter_mut().filter(|p| p.crosses()) {
        if !sf_kernel::reaches_behind(&p.leaf.shape, point, n) {
            p.back = 0.0;
        } else if !sf_kernel::reaches_behind(&p.leaf.shape, point, n.map(|c| -c)) {
            p.front = 0.0;
        }
    }
    // a box about the point that every part is inside
    let reach = placed
        .iter()
        .flat_map(|p| corners(p.min, p.max))
        .map(|c| {
            (0..3)
                .map(|i| (c[i] - point[i]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(1.0, f64::max)
        * 2.0;
    let whole: Vec<&Placed> = placed
        .iter()
        .filter(|p| p.crosses() && rules.leaves_whole(p.leaf, n))
        .collect();
    let fasteners: Vec<&Placed> = placed
        .iter()
        .filter(|p| p.crosses() && p.leaf.fastener)
        .filter(|p| p.leaf.shape.count(sf_kernel::Kind::Face) <= PLAIN_FACES)
        .collect();
    for p in &placed {
        if p.back >= -ON_PLANE {
            continue; // taken away
        }
        if !p.crosses() {
            out.shapes.push((p.leaf.name.clone(), p.leaf.shape.clone()));
            continue;
        }
        let is_whole = whole.iter().any(|w| std::ptr::eq(*w, p));
        let part = CutPart {
            key: p.leaf.key.clone(),
            name: p.leaf.name.clone(),
            whole: is_whole,
            slot: 0,
        };
        if is_whole {
            out.parts.push(part);
            out.shapes.push((p.leaf.name.clone(), p.leaf.shape.clone()));
            continue;
        }
        // a thread bites into the hole it is in: drawn, the screw goes over the hole
        let mut body = p.leaf.shape.clone();
        if !p.leaf.fastener {
            for f in fasteners.iter().filter(|f| f.meets(p)) {
                body = without(&body, &f.leaf.shape);
            }
        }
        let left = match sf_kernel::behind_plane(&body, point, n, reach) {
            Ok(s) => s,
            Err(e) => {
                out.warnings
                    .push(format!("{} is left out: {e}", p.leaf.name));
                continue;
            }
        };
        let mut faces = if hatched {
            cut_faces(&left, point, n, 1e-4)
        } else {
            vec![]
        };
        for w in &whole {
            faces = faces
                .into_iter()
                .flat_map(|f| uncovered(f, w, point, n))
                .collect();
        }
        out.faces
            .extend(faces.into_iter().map(|f| (out.parts.len(), f)));
        out.parts.push(part);
        out.shapes.push((p.leaf.name.clone(), left));
    }
    out
}

/// A body with a fastener taken out of it; the body as it was when that cannot be done.
fn without(body: &Shape, tool: &Shape) -> Shape {
    let pieces: Option<Vec<Shape>> = body
        .pieces()
        .iter()
        .map(|p| sf_kernel::boolean(p, tool, BoolOp::Cut).ok())
        .collect();
    match pieces {
        Some(mut p) if p.len() == 1 => p.remove(0),
        Some(p) if !p.is_empty() => sf_kernel::compound(&p.iter().collect::<Vec<_>>()),
        _ => body.clone(),
    }
}

/// What is seen of a cut face behind a part that is drawn whole: the half of that part in front
/// of the plane stands over it, and hatching does not run on under a bolt. The outline of that
/// half is found from slices through it: its middle, where a round part is widest, and for a part
/// that is no fastener some more between the plane and its front.
fn uncovered(face: Shape, over: &Placed, point: V3, n: V3) -> Vec<Shape> {
    let Ok(Some(b)) = face.bounding_box() else {
        return vec![face];
    };
    // the boxes on the paper: do they meet, looked at along the normal? (the box of the part
    // pushed back onto the plane, as wide as it is)
    let push = |c: V3, d: f64| [0, 1, 2].map(|i| c[i] - n[i] * d);
    let mut min = over.min;
    let mut max = over.max;
    for c in corners(over.min, over.max) {
        for q in [push(c, over.front), push(c, over.back)] {
            for i in 0..3 {
                min[i] = min[i].min(q[i]);
                max[i] = max[i].max(q[i]);
            }
        }
    }
    if (0..3).any(|i| b.max[i] < min[i] - ON_PLANE || max[i] < b.min[i] - ON_PLANE) {
        return vec![face];
    }
    let mut depths = vec![0.0, (over.front + over.back) / 2.0];
    if !over.leaf.fastener {
        depths.extend((1..SLICES).map(|k| over.front * k as f64 / SLICES as f64));
    }
    let span = 2.0
        * (0..3)
            .map(|i| (over.max[i] - over.min[i]).abs())
            .fold(over.front, f64::max)
        + 1.0;
    let mut slab = None;
    for d in depths.into_iter().filter(|d| *d >= 0.0 && *d < over.front) {
        let at = push(centre_on_plane(over, point, n), -d);
        let Ok(rest) = sf_kernel::behind_plane(&over.leaf.shape, at, n, span * 2.0) else {
            continue;
        };
        for slice in cut_faces(&rest, at, n, 1e-4) {
            // from a little over the slice to a little under the cut face
            let Ok(shadow) = sf_kernel::translate(&slice, n.map(|c| c * 0.5))
                .and_then(|s| sf_kernel::extrude(&s, n.map(|c| -c), d + 2.5))
            else {
                continue;
            };
            let now = match slab.take() {
                Some(s) => s,
                None => match sf_kernel::extrude(&face, n.map(|c| -c), 1.0) {
                    Ok(s) => s,
                    Err(_) => return vec![face],
                },
            };
            match sf_kernel::boolean(&now, &shadow, BoolOp::Cut) {
                Ok(s) => slab = Some(s),
                Err(e) if e.0.contains("removed all material") => return vec![],
                Err(_) => slab = Some(now),
            }
        }
    }
    match slab {
        Some(s) => cut_faces(&s, point, n, 1e-4),
        None => vec![face],
    }
}

/// How many slices the front half of a part that is no fastener is looked at in.
const SLICES: usize = 8;

/// The middle of a part's box, moved square onto the plane.
fn centre_on_plane(p: &Placed, point: V3, n: V3) -> V3 {
    let c = [0, 1, 2].map(|i| (p.min[i] + p.max[i]) / 2.0);
    let d = along(c, point, n);
    [0, 1, 2].map(|i| c[i] - n[i] * d)
}

// ------------------------------------------------------------------ the hatches

/// The hatches that tell parts apart: the pattern turned this many degrees and its spacing
/// multiplied by this. The first is the pattern as it is.
pub const HATCHES: [(f64, f64); 12] = [
    (0.0, 1.0),
    (90.0, 1.0),
    (0.0, 0.6),
    (90.0, 0.6),
    (0.0, 1.6),
    (90.0, 1.6),
    (-15.0, 1.0),
    (75.0, 1.0),
    (15.0, 1.0),
    (105.0, 1.0),
    (-15.0, 0.6),
    (75.0, 0.6),
];

/// Whether a pattern turned a quarter is the pattern itself (a cross-hatch, dots on a grid).
fn looks_the_same_turned(h: &Hatch) -> bool {
    let has = |a: f64| {
        h.angles.iter().any(|b| {
            let d = (a - b).rem_euclid(180.0);
            d < 1e-6 || 180.0 - d < 1e-6
        })
    };
    crate::viewstyle::is_dots(h) || h.angles.iter().all(|a| has(a + 90.0))
}

/// A pattern as one of the hatches has it.
pub fn for_slot(h: &Hatch, slot: usize) -> Hatch {
    let (turn, scale) = HATCHES[slot % HATCHES.len()];
    // a cross-hatch turned a quarter would look like its neighbour
    let turn = match turn {
        t if !looks_the_same_turned(h) => t,
        90.0 => 45.0,
        75.0 => -30.0,
        105.0 => 30.0,
        t => t,
    };
    let mut out = h.clone();
    for a in &mut out.angles {
        *a = (*a + turn).rem_euclid(180.0);
    }
    out.spacing *= scale;
    out
}

type Box2 = (f64, f64, f64, f64);

/// How close on the paper two cut regions are neighbours, in millimetres: near enough to be taken
/// for one another.
const NEAR: f64 = 6.0;

/// The box each part's cut faces lie in, on the paper; none for a part with no cut face.
fn boxes(p: &Projection) -> Vec<Vec<Box2>> {
    let mut out = vec![Vec::new(); p.parts.len()];
    for (l, owner) in p.of_kind(CUT).iter().zip(&p.cut_of) {
        let mut b = (
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        );
        for q in &l.points {
            b = (b.0.min(q.0), b.1.min(q.1), b.2.max(q.0), b.3.max(q.1));
        }
        if let Some(list) = out.get_mut(*owner) {
            list.push(b);
        }
    }
    out
}

fn neighbours(a: &[Box2], b: &[Box2]) -> bool {
    a.iter().any(|x| {
        b.iter().any(|y| {
            x.0 <= y.2 + NEAR && y.0 <= x.2 + NEAR && x.1 <= y.3 + NEAR && y.1 <= x.3 + NEAR
        })
    })
}

/// Give every cut part its hatch: the one it had (`known`), else the one it has in another
/// section of the same assembly (`elsewhere`), else the first no neighbour has.
pub(crate) fn give_hatches(
    p: &mut Projection,
    known: &mut IndexMap<String, usize>,
    elsewhere: &IndexMap<String, usize>,
) {
    let boxes = boxes(p);
    let mut order: Vec<usize> = (0..p.parts.len())
        .filter(|&i| !boxes[i].is_empty())
        .collect();
    // those that have one keep it; the new ones find room round them
    order.sort_by_key(|&i| {
        let k = &p.parts[i].key;
        known.get_index_of(k).unwrap_or(usize::MAX)
    });
    let mut done: Vec<(usize, usize)> = Vec::new();
    for i in order {
        let key = p.parts[i].key.clone();
        let taken: Vec<usize> = done
            .iter()
            .filter(|(j, _)| neighbours(&boxes[i], &boxes[*j]))
            .map(|(_, s)| *s)
            .collect();
        let wanted = known.get(&key).into_iter().chain(elsewhere.get(&key));
        let slot = wanted
            .copied()
            .chain(0..HATCHES.len())
            .find(|s| *s < HATCHES.len() && !taken.contains(s))
            // (more neighbours than hatches: the one fewest of them have)
            .or_else(|| (0..HATCHES.len()).min_by_key(|s| taken.iter().filter(|t| *t == s).count()))
            .unwrap_or(0);
        p.parts[i].slot = slot;
        known.insert(key, slot);
        done.push((i, slot));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewstyle::all_patterns;

    /// What a person sees of a pattern: its runs' directions and spacing.
    fn seen(h: &Hatch) -> (Vec<i64>, i64) {
        // (dots stand on a square grid: a quarter turn is no turn)
        let half = if crate::viewstyle::is_dots(h) {
            90.0
        } else {
            180.0
        };
        let mut a: Vec<i64> = h
            .angles
            .iter()
            .map(|a| (a.rem_euclid(half) * 1000.0).round() as i64)
            .collect();
        a.sort_unstable();
        (a, (h.spacing * 1000.0).round() as i64)
    }

    #[test]
    fn no_two_hatches_of_a_pattern_look_alike() {
        for (key, h) in all_patterns() {
            if h.angles.is_empty() {
                continue; // solid and none have nothing to turn
            }
            for i in 0..HATCHES.len() {
                for j in 0..i {
                    assert_ne!(
                        seen(&for_slot(&h, i)),
                        seen(&for_slot(&h, j)),
                        "{key}: {i} and {j}"
                    );
                }
            }
            assert_eq!(seen(&for_slot(&h, 0)), seen(&h), "{key}");
        }
    }

    #[test]
    fn a_part_that_cannot_be_cut_is_named_and_does_not_take_the_others_with_it() {
        sf_kernel::init();
        let leaf = |name: &str, shape: Shape| Leaf {
            key: name.into(),
            name: name.into(),
            shape,
            fastener: false,
            axis: [0.0, 0.0, 1.0],
        };
        let block = sf_kernel::box_shape(10.0, 10.0, 10.0, [0.0; 3], false).unwrap();
        let leaves = Leaves {
            parts: vec![leaf("broken", Shape::null()), leaf("block", block)],
            problems: vec![],
        };
        let c = cut(
            &leaves,
            [0.0, 4.0, 0.0],
            [0.0, -1.0, 0.0],
            &SectionParts::default(),
            true,
        );
        assert_eq!(c.warnings, ["broken is left out: it has no size"]);
        let names: Vec<&str> = c.shapes.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["block"]);
        // the side the normal points away from is kept: 6 of the 10
        let kept = c.shape().properties().unwrap().volume;
        assert!((kept - 600.0).abs() < 1e-6, "{kept}");
        assert!((c.faces[0].1.area().unwrap() - 100.0).abs() < 1e-6);
    }

    #[test]
    fn the_nearest_entry_of_the_lists_counts() {
        let bolt = |key: &str, axis: V3| Leaf {
            key: key.into(),
            name: key.into(),
            shape: Shape::null(),
            fastener: true,
            axis,
        };
        let z = [0.0, 0.0, 1.0];
        let mut r = SectionParts::starting();
        let (lengthwise, across) = ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0]);
        assert!(r.leaves_whole(&bolt("3/2", z), lengthwise));
        assert!(!r.leaves_whole(&bolt("3/2", z), across));
        r.cut = vec!["3".into()];
        assert!(!r.leaves_whole(&bolt("3/2", z), lengthwise));
        assert!(r.leaves_whole(&bolt("31/2", z), lengthwise));
        r.whole = vec!["3/2".into()];
        assert!(r.leaves_whole(&bolt("3/2", z), across));
        assert!(!r.leaves_whole(&bolt("3/1", z), lengthwise));
        let old = SectionParts::default();
        assert!(!old.leaves_whole(&bolt("3/2", z), lengthwise));
    }
}
