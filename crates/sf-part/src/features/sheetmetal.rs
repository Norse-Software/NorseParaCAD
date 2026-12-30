//! Sheet metal as part features: the base plate and the flanges. The maths (where each flange
//! sits, folded and flat) is in `sf-sheet`; here the fields are read, and the plate, the bends
//! and the legs are built with the kernel.
//!
//! A `sheet_base` feature carries the sheet (thickness, radius, K-factor, material) and the
//! outline of the plate, from a sketch of straight lines or from points. A `sheet_flange` feature
//! is one flange: on an edge of the base or on the free end of another flange. The features keep
//! the tree between them in the build context; nothing else is needed to rebuild it.

use indexmap::IndexMap;
use serde_json::Value;
use sf_kernel::{BoolOp, Shape};
use sf_sheet::{
    Base, BendDeduction, Corner, CornerKind, CornerRelief, CornerReliefKind, Cutout, Direction,
    EdgeSel, Flange, Form, FormKind, Hem, HemKind, Placed, Relief, ReliefKind, SheetDef, Tree,
};
use sf_sketch::Sketch;

use super::Header;
use crate::context::{BuildContext, Operation};

mod corner_tabs;
use crate::error::{Built, FeatureError, fail};
use crate::fields::{Fields, int, text};

/// What reads a number from a field: an expression over the part's parameters.
pub(crate) type Eval<'a> = dyn Fn(&str, &str) -> Result<f64, String> + 'a;

fn number(f: &Fields, key: &str, default: &str, what: &str, eval: &Eval) -> Result<f64, String> {
    eval(&text(f, key, default), what)
}

/// A field that may be left blank: `None` then.
fn optional(f: &Fields, key: &str, what: &str, eval: &Eval) -> Result<Option<f64>, String> {
    if f.get(key).is_none_or(Value::is_null) {
        return Ok(None);
    }
    let t = text(f, key, "");
    if t.trim().is_empty() {
        Ok(None)
    } else {
        eval(&t, what).map(Some)
    }
}

pub(crate) fn def_of(f: &Fields, name: &str, eval: &Eval) -> Result<SheetDef, String> {
    let thickness = number(f, "thickness", "", &format!("{name} thickness"), eval)?;
    let radius = number(f, "radius", "", &format!("{name} radius"), eval)?;
    let k_factor = number(f, "k_factor", "0.4", &format!("{name} K-factor"), eval)?;
    let def = SheetDef {
        thickness,
        radius,
        k_factor,
        material: text(f, "material", ""),
    };
    def.validate().map_err(|e| format!("{name}: {e}"))?;
    Ok(def)
}

/// The bend deduction rows of a `sheet_base` feature that are for this sheet: its material (a row
/// without one is for every material) and its thickness. Each row is `{material?, thickness,
/// radius, angle, deduction}` with plain numbers.
pub(crate) fn deductions_of(
    f: &Fields,
    def: &SheetDef,
    name: &str,
) -> Result<Vec<BendDeduction>, String> {
    let Some(rows) = f.get("deductions").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        let get = |k: &str| row.get(k).and_then(Value::as_f64);
        let (Some(thickness), Some(radius), Some(angle), Some(deduction)) = (
            get("thickness"),
            get("radius"),
            get("angle"),
            get("deduction"),
        ) else {
            return Err(format!(
                "{name}: deduction row {} needs thickness, radius, angle and deduction as numbers",
                i + 1
            ));
        };
        let material = row.get("material").and_then(Value::as_str).unwrap_or("");
        if !material.is_empty() && !material.eq_ignore_ascii_case(&def.material) {
            continue;
        }
        if (thickness - def.thickness).abs() >= 1e-6 {
            continue;
        }
        let d = BendDeduction {
            thickness,
            radius,
            angle,
            deduction,
        };
        d.validate()
            .map_err(|e| format!("{name}: deduction row {}: {e}", i + 1))?;
        out.push(d);
    }
    Ok(out)
}

/// The corners and the height of a plate drawn as a sketch of straight lines.
fn sketch_outline(sk: &Sketch) -> Result<(Vec<[f64; 2]>, f64), String> {
    let mut segments: Vec<([f64; 3], [f64; 3])> = Vec::new();
    for e in sk.entities.values().filter(|e| !e.construction) {
        if e.kind != "line" {
            return Err(format!(
                "the sketch has a {}: a sheet-metal base is made of straight lines (use points for anything else)",
                e.kind
            ));
        }
        let at = |i: usize| {
            e.points
                .get(i)
                .and_then(|id| sk.points.get(id))
                .map(|p| sk.plane.to_3d(p.x, p.y))
        };
        let (Some(a), Some(b)) = (at(0), at(1)) else {
            return Err("a line of the sketch has no ends".to_owned());
        };
        segments.push((a, b));
    }
    let Some(first) = segments.first().copied() else {
        return Err("the sketch has no lines".to_owned());
    };
    let z = first.0[2];
    if segments
        .iter()
        .any(|(a, b)| (a[2] - z).abs() > 1e-6 || (b[2] - z).abs() > 1e-6)
    {
        return Err("the base sketch must lie in a plane parallel to XY".to_owned());
    }
    let same = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6;
    let mut used = vec![false; segments.len()];
    used[0] = true;
    let mut points = vec![[first.0[0], first.0[1]]];
    let mut end = first.1;
    for _ in 1..segments.len() {
        let next = (0..segments.len())
            .find(|&i| !used[i] && (same(segments[i].0, end) || same(segments[i].1, end)));
        let Some(i) = next else {
            return Err("the lines of the sketch do not form one closed outline".to_owned());
        };
        used[i] = true;
        points.push([end[0], end[1]]);
        end = if same(segments[i].0, end) {
            segments[i].1
        } else {
            segments[i].0
        };
    }
    if !same(end, first.0) {
        return Err("the lines of the sketch do not form one closed outline".to_owned());
    }
    Ok((points, z))
}

pub(crate) fn base_of(
    f: &Fields,
    name: &str,
    sketches: &IndexMap<i64, Sketch>,
) -> Result<Base, String> {
    let sketch = int(f, "sketch_id", 0);
    let given = f
        .get("points")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty());
    let base = if let Some(list) = given {
        let mut points = Vec::new();
        for p in list {
            let xy = p
                .as_array()
                .filter(|a| a.len() >= 2)
                .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]));
            let Some(xy) = xy else {
                return Err(format!(
                    "{name}: every point of the base is a pair [x, y], found {p}"
                ));
            };
            points.push(xy);
        }
        let z0 = f.get("z").and_then(Value::as_f64).unwrap_or(0.0);
        Base { points, z0 }
    } else if sketch != 0 {
        let Some(sk) = sketches.get(&sketch) else {
            return Err(format!(
                "{name}: feature {sketch} is not a sketch that builds"
            ));
        };
        let (points, z0) = sketch_outline(sk).map_err(|e| format!("{name}: {e}"))?;
        Base { points, z0 }
    } else {
        return Err(format!(
            "{name}: give the outline of the base as `sketch_id` or as `points`"
        ));
    };
    base.validate().map_err(|e| format!("{name}: {e}"))?;
    Ok(base)
}

/// The edge a flange names: `{"index": n}` or `{"near": [x, y, ...]}`; none when the field is left out.
fn edge_of(f: &Fields, name: &str) -> Result<Option<EdgeSel>, String> {
    match f.get("edge").filter(|v| !v.is_null()) {
        None => Ok(None),
        Some(e) => {
            if let Some(i) = e.get("index").and_then(Value::as_u64) {
                Ok(Some(EdgeSel::Index(
                    usize::try_from(i).unwrap_or(usize::MAX),
                )))
            } else if let Some(p) = e.get("near").and_then(Value::as_array)
                && p.len() >= 2
                && let (Some(x), Some(y)) = (p[0].as_f64(), p[1].as_f64())
            {
                Ok(Some(EdgeSel::Near([x, y])))
            } else {
                Err(format!(
                    "{name}: the edge is {{\"index\": n}} or {{\"near\": [x, y, z]}}, found {e}"
                ))
            }
        }
    }
}

pub(crate) fn flange_of(f: &Fields, id: i64, name: &str, eval: &Eval) -> Result<Flange, String> {
    let parent = f.get("parent").and_then(Value::as_i64);
    let edge = edge_of(f, name)?;
    let direction_text = text(f, "direction", "up");
    let Some(direction) = Direction::parse(&direction_text) else {
        return Err(format!(
            "{name}: the direction is `up` or `down`, found `{direction_text}`"
        ));
    };
    Ok(Flange {
        id,
        parent,
        edge,
        offset: number(f, "offset", "0", &format!("{name} offset"), eval)?,
        width: optional(f, "width", &format!("{name} width"), eval)?,
        length: number(f, "length", "", &format!("{name} length"), eval)?,
        angle: number(f, "angle", "90", &format!("{name} angle"), eval)?,
        radius: optional(f, "radius", &format!("{name} radius"), eval)?,
        direction,
    })
}

/// A word field that may be left out or blank (`null`): `default` then.
fn word_or(f: &Fields, key: &str, default: &str) -> String {
    match f.get(key) {
        None | Some(Value::Null) => default.to_owned(),
        Some(_) => text(f, key, default),
    }
}

/// The bend relief a flange feature asks for (`relief`: none, rectangular or round; the width and
/// depth in mm, both the sheet's thickness when left out).
pub(crate) fn relief_of(
    f: &Fields,
    name: &str,
    thickness: f64,
    eval: &Eval,
) -> Result<Relief, String> {
    let word = word_or(f, "relief", "none");
    let Some(kind) = ReliefKind::parse(&word) else {
        return Err(format!(
            "{name}: the relief is `none`, `rectangular` or `round`, found `{word}`"
        ));
    };
    let width = optional(f, "relief_width", &format!("{name} relief width"), eval)?;
    let depth = optional(f, "relief_depth", &format!("{name} relief depth"), eval)?;
    Ok(Relief {
        kind,
        width: width.unwrap_or(thickness),
        depth: depth.unwrap_or(thickness),
    })
}

/// A hem feature: the edge, the return leg, closed or open with a gap angle, the radius.
pub(crate) fn hem_of(f: &Fields, id: i64, name: &str, eval: &Eval) -> Result<Hem, String> {
    let flange = flange_of(f, id, name, eval)?;
    let word = word_or(f, "kind", "closed");
    let Some(kind) = HemKind::parse(&word) else {
        return Err(format!(
            "{name}: the kind is `closed` or `open`, found `{word}`"
        ));
    };
    let Some(edge) = flange.edge else {
        return Err(format!("{name}: a hem needs the edge it is on"));
    };
    Ok(Hem {
        id,
        edge,
        offset: flange.offset,
        width: flange.width,
        length: flange.length,
        kind,
        gap_angle: optional(f, "gap_angle", &format!("{name} gap angle"), eval)?.unwrap_or(0.0),
        radius: flange.radius,
        direction: flange.direction,
    })
}

/// What a bend feature asks for: the line, the angle, the radius, the direction and the side.
pub(crate) struct BendInput {
    pub line: [[f64; 2]; 2],
    pub angle: f64,
    pub radius: Option<f64>,
    pub direction: Direction,
    pub far_side: bool,
}

/// The first line of a sketch, as two points in the XY plane.
fn sketch_line(sk: &Sketch) -> Option<[[f64; 2]; 2]> {
    let e = sk.entities.values().find(|e| e.kind == "line")?;
    let at = |i: usize| {
        e.points
            .get(i)
            .and_then(|id| sk.points.get(id))
            .map(|p| sk.plane.to_3d(p.x, p.y))
    };
    let (a, b) = (at(0)?, at(1)?);
    Some([[a[0], a[1]], [b[0], b[1]]])
}

pub(crate) fn bend_of(
    f: &Fields,
    name: &str,
    sketches: &IndexMap<i64, Sketch>,
    eval: &Eval,
) -> Result<BendInput, String> {
    let sketch = int(f, "sketch_id", 0);
    let given = f
        .get("line")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty());
    let line = if let Some(list) = given {
        let pair = |v: &Value| {
            v.as_array()
                .filter(|a| a.len() >= 2)
                .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]))
        };
        match (list.first().and_then(pair), list.get(1).and_then(pair)) {
            (Some(a), Some(b)) if list.len() == 2 => [a, b],
            _ => {
                return Err(format!(
                    "{name}: the line is two points [[x, y], [x, y]], found {}",
                    Value::Array(list.clone())
                ));
            }
        }
    } else if sketch != 0 {
        let Some(sk) = sketches.get(&sketch) else {
            return Err(format!(
                "{name}: feature {sketch} is not a sketch that builds"
            ));
        };
        sketch_line(sk).ok_or_else(|| format!("{name}: the sketch has no line to bend about"))?
    } else {
        return Err(format!(
            "{name}: give the bend line as `sketch_id` (a sketch with a line) or as `line`"
        ));
    };
    let direction_text = text(f, "direction", "up");
    let Some(direction) = Direction::parse(&direction_text) else {
        return Err(format!(
            "{name}: the direction is `up` or `down`, found `{direction_text}`"
        ));
    };
    Ok(BendInput {
        line,
        angle: number(f, "angle", "90", &format!("{name} angle"), eval)?,
        radius: optional(f, "radius", &format!("{name} radius"), eval)?,
        direction,
        far_side: f
            .get("other_side")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

fn needs_base(name: &str, what: &str) -> String {
    format!("{name}: {what} needs a sheet-metal base before it (feature.add_sheet_base)")
}

/// What a contour flange asks for: the edge, the stretch of it, the legs and turns, the radius.
pub(crate) struct ContourInput {
    pub edge: EdgeSel,
    pub offset: f64,
    pub width: Option<f64>,
    pub segments: Vec<(f64, f64)>,
    pub radius: Option<f64>,
    pub relief: Relief,
}

/// The profile of a sketch of straight lines forming one open chain, as points `[v, w]` seen from
/// an edge of the base: `v` out of the edge's plane (the way the edge faces), `w` up, the first
/// point where the chain meets the edge. The sketch must lie in a plane square to the edge.
fn sketch_profile(sk: &Sketch, base: &Base, edge: usize) -> Result<Vec<[f64; 2]>, String> {
    let (a, d, _len, n) = sf_sheet::edge_geometry(base, edge).map_err(|e| e.0)?;
    let mut segs: Vec<([f64; 3], [f64; 3])> = Vec::new();
    for e in sk.entities.values().filter(|e| !e.construction) {
        if e.kind != "line" {
            return Err(format!(
                "the profile sketch has a {}: a contour flange is made of straight lines (use a polyline)",
                e.kind
            ));
        }
        let at = |i: usize| {
            e.points
                .get(i)
                .and_then(|id| sk.points.get(id))
                .map(|p| sk.plane.to_3d(p.x, p.y))
        };
        let (Some(p), Some(q)) = (at(0), at(1)) else {
            return Err("a line of the profile sketch has no ends".to_owned());
        };
        segs.push((p, q));
    }
    if segs.is_empty() {
        return Err("the profile sketch has no lines".to_owned());
    }
    let same = |p: [f64; 3], q: [f64; 3]| {
        (p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6 && (p[2] - q[2]).abs() < 1e-6
    };
    // along the edge: constant, or the sketch is not square to the edge
    let along = |p: [f64; 3]| (p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1];
    let s_ref = along(segs[0].0);
    if segs
        .iter()
        .any(|(p, q)| (along(*p) - s_ref).abs() > 1e-6 || (along(*q) - s_ref).abs() > 1e-6)
    {
        return Err(
            "the profile sketch must lie in a plane square to the edge it is swept along"
                .to_owned(),
        );
    }
    // the chain: its two free ends
    let mut ends: Vec<[f64; 3]> = Vec::new();
    for (p, q) in &segs {
        for c in [*p, *q] {
            let count = segs
                .iter()
                .map(|(x, y)| usize::from(same(*x, c)) + usize::from(same(*y, c)))
                .sum::<usize>();
            if count == 1 {
                ends.push(c);
            }
        }
    }
    if ends.len() != 2 {
        return Err(
            "the profile sketch must be one open chain of lines (two free ends, no branches or loops)"
                .to_owned(),
        );
    }
    let out_of = |p: [f64; 3]| (p[0] - a[0]) * n[0] + (p[1] - a[1]) * n[1];
    let start = if out_of(ends[0]).abs() <= out_of(ends[1]).abs() {
        ends[0]
    } else {
        ends[1]
    };
    if out_of(start).abs() > 1e-3 {
        return Err(format!(
            "the profile must start at the edge: its end nearest the edge is {:.3} mm from it",
            out_of(start).abs()
        ));
    }
    let mut points = vec![start];
    let mut used = vec![false; segs.len()];
    let mut cur = start;
    for _ in 0..segs.len() {
        let next =
            (0..segs.len()).find(|&i| !used[i] && (same(segs[i].0, cur) || same(segs[i].1, cur)));
        let Some(i) = next else {
            return Err("the lines of the profile sketch do not join into one chain".to_owned());
        };
        used[i] = true;
        cur = if same(segs[i].0, cur) {
            segs[i].1
        } else {
            segs[i].0
        };
        points.push(cur);
    }
    Ok(points
        .iter()
        .map(|p| [out_of(*p) - out_of(start), p[2] - start[2]])
        .collect())
}

pub(crate) fn contour_of(
    f: &Fields,
    name: &str,
    sketches: &IndexMap<i64, Sketch>,
    tree: &Tree,
    eval: &Eval,
) -> Result<ContourInput, String> {
    let Some(edge) = edge_of(f, name)? else {
        return Err(format!("{name}: a contour flange needs the edge it is on"));
    };
    let edge_index = tree
        .resolve_edge(edge)
        .map_err(|e| format!("{name}: {e}"))?;
    let sketch = int(f, "sketch_id", 0);
    let given = f
        .get("profile")
        .and_then(Value::as_array)
        .filter(|a| !a.is_empty());
    let points: Vec<[f64; 2]> = if let Some(list) = given {
        let mut v = Vec::new();
        for p in list {
            let vw = p
                .as_array()
                .filter(|a| a.len() >= 2)
                .and_then(|a| Some([a[0].as_f64()?, a[1].as_f64()?]));
            let Some(vw) = vw else {
                return Err(format!(
                    "{name}: every point of the profile is a pair [v, w], found {p}"
                ));
            };
            v.push(vw);
        }
        v
    } else if sketch != 0 {
        let Some(sk) = sketches.get(&sketch) else {
            return Err(format!(
                "{name}: feature {sketch} is not a sketch that builds"
            ));
        };
        sketch_profile(sk, &tree.base, edge_index).map_err(|e| format!("{name}: {e}"))?
    } else {
        return Err(format!(
            "{name}: give the profile as `sketch_id` (an open sketch of lines) or as `profile` points [[v, w], ...]"
        ));
    };
    let segments = sf_sheet::contour_segments(&points).map_err(|e| format!("{name}: {e}"))?;
    Ok(ContourInput {
        edge: EdgeSel::Index(edge_index),
        offset: number(f, "offset", "0", &format!("{name} offset"), eval)?,
        width: optional(f, "width", &format!("{name} width"), eval)?,
        segments,
        radius: optional(f, "radius", &format!("{name} radius"), eval)?,
        relief: relief_of(f, name, tree.def.thickness, eval)?,
    })
}

/// The relief of a corner: `relief` none, square or round, and `relief_size` (mm, the sheet's
/// thickness when left out).
pub(crate) fn corner_relief_of(
    f: &Fields,
    name: &str,
    thickness: f64,
    eval: &Eval,
) -> Result<CornerRelief, String> {
    let word = word_or(f, "relief", "none");
    let Some(kind) = CornerReliefKind::parse(&word) else {
        return Err(format!(
            "{name}: the corner relief is `none`, `square` or `round`, found `{word}`"
        ));
    };
    if kind == CornerReliefKind::None {
        return Ok(CornerRelief::NONE);
    }
    let size =
        optional(f, "relief_size", &format!("{name} relief size"), eval)?.unwrap_or(thickness);
    Ok(CornerRelief { kind, size })
}

pub(crate) fn corner_of(f: &Fields, id: i64, name: &str, eval: &Eval) -> Result<Corner, String> {
    let word = word_or(f, "kind", "closed");
    let Some(kind) = CornerKind::parse(&word) else {
        return Err(format!(
            "{name}: the corner kind is `closed`, `open` or `overlap`, found `{word}`"
        ));
    };
    let flange = |key: &str| {
        f.get(key)
            .and_then(Value::as_i64)
            .ok_or_else(|| format!("{name}: a corner needs `{key}`, the flange (its feature id)"))
    };
    Ok(Corner {
        id,
        flange1: flange("flange1")?,
        flange2: flange("flange2")?,
        kind,
        gap: optional(f, "gap", &format!("{name} gap"), eval)?.unwrap_or(0.0),
    })
}

pub(crate) fn cutout_of(f: &Fields, id: i64, name: &str, eval: &Eval) -> Result<Cutout, String> {
    let flange = f
        .get("flange")
        .and_then(Value::as_i64)
        .ok_or_else(|| format!("{name}: a cut-out needs `flange`, the flange (its feature id) whose flat blank it is measured in"))?;
    Ok(Cutout {
        id,
        flange,
        s_start: number(
            f,
            "s_start",
            "0",
            &format!("{name} start along the flange"),
            eval,
        )?,
        width: number(f, "width", "", &format!("{name} width"), eval)?,
        y_start: number(
            f,
            "y_start",
            "0",
            &format!("{name} start across the bend"),
            eval,
        )?,
        length: number(f, "length", "", &format!("{name} length"), eval)?,
    })
}

pub(crate) fn form_of(f: &Fields, id: i64, name: &str, eval: &Eval) -> Result<Form, String> {
    let word = word_or(f, "kind", "dimple");
    let Some(kind) = FormKind::parse(&word) else {
        return Err(format!(
            "{name}: the kind is `dimple`, `bead` or `louvre`, found `{word}`"
        ));
    };
    let num = |key: &str, default: &str, what: &str| {
        number(f, key, default, &format!("{name} {what}"), eval)
    };
    Ok(Form {
        id,
        kind,
        at: [num("x", "", "x")?, num("y", "", "y")?],
        rotation: num("rotation", "0", "rotation")?,
        size: num("size", "", "size")?,
        length: num("length", "0", "length")?,
        height: num("height", "0", "height")?,
        angle: num("angle", "30", "angle")?,
    })
}

/// The sheet-metal tree the features of a model make, up to the first `upto` features: the base
/// and every flange not suppressed. `None` when there is no base. The first thing wrong is
/// reported as "Feature name: what".
pub(crate) fn tree_of(
    features: &[Value],
    upto: usize,
    sketches: &IndexMap<i64, Sketch>,
    eval: &Eval,
) -> Result<Option<Tree>, String> {
    let mut tree: Option<Tree> = None;
    for f in features.iter().take(upto).filter_map(Value::as_object) {
        if f.get("suppressed").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let kind = f.get("type").and_then(Value::as_str).unwrap_or("");
        let id = f.get("id").and_then(Value::as_i64).unwrap_or(0);
        let name = f.get("name").and_then(Value::as_str).unwrap_or(kind);
        match kind {
            "sheet_base" => {
                if tree.is_some() {
                    return Err(format!("{name}: a part has one sheet-metal base"));
                }
                let def = def_of(f, name, eval)?;
                let base = base_of(f, name, sketches)?;
                let deductions = deductions_of(f, &def, name)?;
                let mut t = Tree::new(def, base).map_err(|e| format!("{name}: {e}"))?;
                t.deductions = deductions;
                tree = Some(t);
            }
            "sheet_flange" => {
                let Some(t) = tree.as_mut() else {
                    return Err(format!(
                        "{name}: a flange needs a sheet-metal base before it (feature.add_sheet_base)"
                    ));
                };
                let flange = flange_of(f, id, name, eval)?;
                let relief = relief_of(f, name, t.def.thickness, eval)?;
                t.add_flange_with_relief(flange, relief)
                    .map_err(|e| format!("{name}: {e}"))?;
            }
            "sheet_hem" => {
                let Some(t) = tree.as_mut() else {
                    return Err(format!(
                        "{name}: a hem needs a sheet-metal base before it (feature.add_sheet_base)"
                    ));
                };
                let hem = hem_of(f, id, name, eval)?;
                t.add_hem(&hem).map_err(|e| format!("{name}: {e}"))?;
            }
            "sheet_bend" => {
                let Some(t) = tree.as_mut() else {
                    return Err(format!(
                        "{name}: a bend needs a sheet-metal base before it (feature.add_sheet_base)"
                    ));
                };
                let b = bend_of(f, name, sketches, eval)?;
                t.bend_across(id, b.line, b.angle, b.radius, b.direction, b.far_side)
                    .map_err(|e| format!("{name}: {e}"))?;
            }
            "sheet_contour" => {
                let Some(t) = tree.as_mut() else {
                    return Err(needs_base(name, "a contour flange"));
                };
                let c = contour_of(f, name, sketches, t, eval)?;
                t.add_contour(
                    id,
                    c.edge,
                    c.offset,
                    c.width,
                    &c.segments,
                    c.radius,
                    c.relief,
                )
                .map_err(|e| format!("{name}: {e}"))?;
            }
            "sheet_corner" => {
                let Some(t) = tree.as_mut() else {
                    return Err(needs_base(name, "a corner"));
                };
                let relief = corner_relief_of(f, name, t.def.thickness, eval)?;
                t.add_corner_with_relief(corner_of(f, id, name, eval)?, relief)
                    .map_err(|e| format!("{name}: {e}"))?;
            }
            "sheet_cutout" => {
                let Some(t) = tree.as_mut() else {
                    return Err(needs_base(name, "a cut-out"));
                };
                t.add_cutout(cutout_of(f, id, name, eval)?)
                    .map_err(|e| format!("{name}: {e}"))?;
            }
            "sheet_cut" => {
                let Some(t) = tree.as_mut() else {
                    return Err(needs_base(name, "a sheet cut"));
                };
                let cut = super::sheet_cut::cut_of(f, id, name, sketches, t)?;
                t.add_sheet_cut(cut).map_err(|e| format!("{name}: {e}"))?;
            }
            "sheet_form" => {
                let Some(t) = tree.as_mut() else {
                    return Err(needs_base(name, "a form"));
                };
                t.add_form(form_of(f, id, name, eval)?)
                    .map_err(|e| format!("{name}: {e}"))?;
            }
            _ => {}
        }
    }
    Ok(tree)
}

fn kernel(name: &str, e: sf_kernel::KernelError) -> FeatureError {
    FeatureError(format!("{name}: {e}"))
}

pub(super) fn build_base(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    if ctx.sheet.is_some() {
        return fail(format!("{name}: a part has one sheet-metal base"));
    }
    let eval = |t: &str, w: &str| ctx.evaluate(t, w).map_err(|e| e.0);
    let def = def_of(f, name, &eval).map_err(FeatureError)?;
    let base = base_of(f, name, &ctx.sketches).map_err(FeatureError)?;
    let deductions = deductions_of(f, &def, name).map_err(FeatureError)?;
    let mut tree = Tree::new(def, base).map_err(|e| FeatureError(format!("{name}: {e}")))?;
    tree.deductions = deductions;
    let pts: Vec<[f64; 3]> = sf_sheet::ccw(&tree.base.points)
        .iter()
        .map(|p| [p[0], p[1], tree.base.z0])
        .collect();
    let face = sf_kernel::polygon_face(&pts).map_err(|e| kernel(name, e))?;
    let plate = sf_kernel::extrude(&face, [0.0, 0.0, 1.0], tree.def.thickness)
        .map_err(|e| kernel(name, e))?;
    ctx.sheet = Some(tree);
    ctx.apply(plate, Operation::Join, head.id, "", "")
}

/// The solid of one flange: the bend (the thickness by the width, swept about the bend axis) and
/// the leg (a box swept the same way), in the place the layout worked out.
pub(super) fn flange_solid(p: &sf_sheet::Placed, t: f64, name: &str) -> Built<Shape> {
    let [xa, xb] = p.x_range;
    let (axis_z, angle) = match p.direction {
        Direction::Up => (p.radius, p.angle),
        Direction::Down => (-t - p.radius, -p.angle),
    };
    let axis_at = [0.0, 0.0, axis_z];
    let axis = [1.0, 0.0, 0.0];
    let section =
        sf_kernel::polygon_face(&[[xa, 0.0, -t], [xb, 0.0, -t], [xb, 0.0, 0.0], [xa, 0.0, 0.0]])
            .map_err(|e| kernel(name, e))?;
    let bend = sf_kernel::revolve(&section, axis_at, axis, angle).map_err(|e| kernel(name, e))?;
    let leg = sf_kernel::box_shape(xb - xa, p.length, t, [xa, 0.0, -t], false)
        .map_err(|e| kernel(name, e))?;
    let leg = sf_kernel::rotate(&leg, axis_at, axis, angle).map_err(|e| kernel(name, e))?;
    let both = sf_kernel::boolean(&bend, &leg, BoolOp::Join).map_err(|e| kernel(name, e))?;
    let both = sf_kernel::unify(&both);
    sf_kernel::place_frame(&both, p.start.origin, p.start.w, p.start.u).map_err(|e| kernel(name, e))
}

/// What a flange or a hem adds to the tree.
enum Added {
    Flange(Flange, Relief),
    Hem(Hem),
}

pub(super) fn build_flange(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let eval = |t: &str, w: &str| ctx.evaluate(t, w).map_err(|e| e.0);
    let flange = flange_of(f, head.id, name, &eval).map_err(FeatureError)?;
    let Some(sheet) = ctx.sheet.as_ref() else {
        return fail(format!(
            "{name}: a flange needs a sheet-metal base before it (feature.add_sheet_base)"
        ));
    };
    let relief = relief_of(f, name, sheet.def.thickness, &eval).map_err(FeatureError)?;
    place_new(head, ctx, Added::Flange(flange, relief), "flange")
}

/// A hem: a flange folded back on itself (see `sf_sheet::Hem`).
pub(super) fn build_hem(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let eval = |t: &str, w: &str| ctx.evaluate(t, w).map_err(|e| e.0);
    let hem = hem_of(f, head.id, name, &eval).map_err(FeatureError)?;
    if ctx.sheet.is_none() {
        return fail(format!(
            "{name}: a hem needs a sheet-metal base before it (feature.add_sheet_base)"
        ));
    }
    place_new(head, ctx, Added::Hem(hem), "hem")
}

/// The relief notches of a flange leave the plate before the flange is joined to it.
fn cut_reliefs(
    flange: i64,
    layout: &sf_sheet::Layout,
    placed: &Placed,
    z0: f64,
    t: f64,
    ctx: &mut BuildContext,
    name: &str,
) -> Result<(), FeatureError> {
    for cut in layout.reliefs.iter().filter(|c| c.flange == flange) {
        let n = placed.flat_n;
        let ext = 0.5;
        let (first, last) = (cut.path[0], cut.path[cut.path.len() - 1]);
        let mut ring: Vec<[f64; 3]> =
            vec![[first[0] + n[0] * ext, first[1] + n[1] * ext, z0 - 1.0]];
        ring.extend(cut.path.iter().map(|p| [p[0], p[1], z0 - 1.0]));
        ring.push([last[0] + n[0] * ext, last[1] + n[1] * ext, z0 - 1.0]);
        let face = sf_kernel::polygon_face(&ring).map_err(|e| kernel(name, e))?;
        let prism =
            sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t + 2.0).map_err(|e| kernel(name, e))?;
        let Some(index) = ctx.bodies.iter().position(|b| b.valid()) else {
            return fail(format!("{name}: a relief needs the base plate before it"));
        };
        let cutting = sf_kernel::combine(&ctx.bodies[index].shape, &prism, BoolOp::Cut)
            .map_err(|e| kernel(name, e))?;
        ctx.bodies[index].shape = cutting;
    }
    Ok(())
}

fn place_new(head: &Header, ctx: &mut BuildContext, added: Added, what: &str) -> Built {
    let name = head.name;
    let Some(tree) = ctx.sheet.as_mut() else {
        return fail(format!(
            "{name}: a {what} needs a sheet-metal base before it"
        ));
    };
    match added {
        Added::Flange(flange, relief) => tree.add_flange_with_relief(flange, relief),
        Added::Hem(hem) => tree.add_hem(&hem),
    }
    .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let t = tree.def.thickness;
    let z0 = tree.base.z0;
    let layout = tree
        .layout()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let Some(placed) = layout.placed.last() else {
        return fail(format!("{name}: the {what} was not placed"));
    };
    let solid = flange_solid(placed, t, name)?;
    cut_reliefs(head.id, &layout, placed, z0, t, ctx, name)?;
    ctx.apply(solid, Operation::Join, head.id, "", "")
}

/// A bend about a line: the strip between the line and its edge leaves the plate, and the bend and
/// the leg of the folded part are built in its place.
pub(super) fn build_bend(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let eval = |t: &str, w: &str| ctx.evaluate(t, w).map_err(|e| e.0);
    let b = bend_of(f, name, &ctx.sketches, &eval).map_err(FeatureError)?;
    // what ordinary features took so far is laid flat as the sheet is now
    ctx.sheet_log.settle();
    let Some(tree) = ctx.sheet.as_mut() else {
        return fail(format!(
            "{name}: a bend needs a sheet-metal base before it (feature.add_sheet_base)"
        ));
    };
    let cut = tree
        .bend_across(head.id, b.line, b.angle, b.radius, b.direction, b.far_side)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let t = tree.def.thickness;
    let z0 = tree.base.z0;
    let layout = tree
        .layout()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let Some(placed) = layout.placed.iter().find(|p| p.id == head.id) else {
        return fail(format!("{name}: the bend was not placed"));
    };
    let solid = flange_solid(placed, t, name)?;
    // the strip, a little wider than the plate on every side but the new edge, so that the cut
    // leaves no sliver along faces that coincide
    let [a_new, b_new, b_old, a_old] = cut.strip;
    let ext = 0.5;
    let unit = |p: [f64; 2], q: [f64; 2]| {
        let d = [q[0] - p[0], q[1] - p[1]];
        let l = d[0].hypot(d[1]).max(1e-12);
        [d[0] / l, d[1] / l]
    };
    let along = unit(a_new, b_new);
    let out = unit(a_new, a_old);
    let corner = |p: [f64; 2], s: f64, o: f64, z: f64| {
        [
            p[0] + along[0] * s * ext + out[0] * o * ext,
            p[1] + along[1] * s * ext + out[1] * o * ext,
            z,
        ]
    };
    let z = z0 - 1.0;
    let ring = [
        corner(a_new, -1.0, 0.0, z),
        corner(b_new, 1.0, 0.0, z),
        corner(b_old, 1.0, 1.0, z),
        corner(a_old, -1.0, 1.0, z),
    ];
    let face = sf_kernel::polygon_face(&ring).map_err(|e| kernel(name, e))?;
    let mut prism =
        sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t + 2.0).map_err(|e| kernel(name, e))?;
    // the flanges that ride on the bend leave their old place with the strip
    for p in &cut.riding {
        let old = flange_solid(p, t, name)?;
        prism = sf_kernel::combine(&prism, &old, BoolOp::Join).map_err(|e| kernel(name, e))?;
    }
    let Some(index) = ctx.bodies.iter().position(|b| b.valid()) else {
        return fail(format!("{name}: a bend needs the base plate before it"));
    };
    let cutting = sf_kernel::combine(&ctx.bodies[index].shape, &prism, BoolOp::Cut)
        .map_err(|e| kernel(name, e))?;
    ctx.bodies[index].shape = cutting;
    ctx.apply(solid, Operation::Join, head.id, "", "")?;
    for p in &cut.riding {
        let Some(now) = layout.placed.iter().find(|q| q.id == p.id) else {
            return fail(format!("{name}: flange {} was not placed again", p.id));
        };
        let again = flange_solid(now, t, name)?;
        ctx.apply(again, Operation::Join, head.id, "", "")?;
    }
    // the holes ordinary features had made in what folded go with it
    super::sheet_flat::carry(ctx, name, head.id, &cut)
}

// ------------------------------------------------------------------ contour, corner, cut-out, form

/// A contour flange: a chain of flanges, one solid per link, joined in order.
pub(super) fn build_contour(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let eval = |t: &str, w: &str| ctx.evaluate(t, w).map_err(|e| e.0);
    let Some(tree) = ctx.sheet.as_ref() else {
        return fail(needs_base(name, "a contour flange"));
    };
    let c = contour_of(f, name, &ctx.sketches, tree, &eval).map_err(FeatureError)?;
    let Some(tree) = ctx.sheet.as_mut() else {
        return fail(needs_base(name, "a contour flange"));
    };
    let ids = tree
        .add_contour(
            head.id,
            c.edge,
            c.offset,
            c.width,
            &c.segments,
            c.radius,
            c.relief,
        )
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let t = tree.def.thickness;
    let z0 = tree.base.z0;
    let layout = tree
        .layout()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    for (k, id) in ids.iter().enumerate() {
        let Some(placed) = layout.placed.iter().find(|p| p.id == *id) else {
            return fail(format!("{name}: segment {} was not placed", k + 1));
        };
        let solid = flange_solid(placed, t, name)?;
        if k == 0 {
            cut_reliefs(head.id, &layout, placed, z0, t, ctx, name)?;
        }
        ctx.apply(solid, Operation::Join, head.id, "", "")?;
    }
    Ok(())
}

/// A box in the frame of a flange (the frame `flange_solid` builds in), placed where the flange is.
fn placed_box(p: &Placed, name: &str, x: [f64; 2], y: [f64; 2], z: [f64; 2]) -> Built<Shape> {
    let b = sf_kernel::box_shape(
        x[1] - x[0],
        y[1] - y[0],
        z[1] - z[0],
        [x[0], y[0], z[0]],
        false,
    )
    .map_err(|e| kernel(name, e))?;
    sf_kernel::place_frame(&b, p.start.origin, p.start.w, p.start.u).map_err(|e| kernel(name, e))
}

/// A corner: the seam between two flanges. The flanges were built whole; each loses a strip of
/// half the gap at the corner side, cut through its bend and leg.
pub(super) fn build_corner(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let eval = |t: &str, w: &str| ctx.evaluate(t, w).map_err(|e| e.0);
    let corner = corner_of(f, head.id, name, &eval).map_err(FeatureError)?;
    let Some(thickness) = ctx.sheet.as_ref().map(|t| t.def.thickness) else {
        return fail(needs_base(name, "a corner"));
    };
    let relief = corner_relief_of(f, name, thickness, &eval).map_err(FeatureError)?;
    let Some(tree) = ctx.sheet.as_mut() else {
        return fail(needs_base(name, "a corner"));
    };
    tree.add_corner_with_relief(corner, relief)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let layout = tree
        .layout()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let ids: Vec<i64> = tree
        .corners
        .iter()
        .find(|c| c.id == head.id)
        .map(|c| vec![c.flange1, c.flange2])
        .unwrap_or_default();
    let t = tree.def.thickness;
    let mut tools: Vec<Shape> = Vec::new();
    for id in ids {
        let Some(p) = layout.placed.iter().find(|p| p.id == id) else {
            return fail(format!("{name}: the flange {id} is not in the part"));
        };
        // big enough to take the whole bend and leg
        let big = p.radius + t + p.length + p.allowance + 10.0;
        let [xa, xb] = p.x_range;
        let mut strips: Vec<[f64; 2]> = Vec::new();
        // trim[0] is at the start (low s) side, trim[1] at the end side; local x runs with s when sigma > 0
        let (lo_trim, hi_trim) = (p.trim[0], p.trim[1]);
        if lo_trim > 0.0 {
            strips.push(if p.sigma > 0.0 {
                [xa - lo_trim, xa]
            } else {
                [xb, xb + lo_trim]
            });
        }
        if hi_trim > 0.0 {
            strips.push(if p.sigma > 0.0 {
                [xb, xb + hi_trim]
            } else {
                [xa - hi_trim, xa]
            });
        }
        for x in strips {
            tools.push(placed_box(p, name, x, [0.0, big], [-big, big])?);
        }
    }
    if let Some(cut) = layout.corner_reliefs.iter().find(|c| c.corner == head.id) {
        tools.extend(corner_relief_tools(&layout, cut, tree.base.z0, t, name)?);
    }
    // an overlapping corner lengthens the legs: the tabs are joined
    for tab in corner_tabs::tab_solids(&layout, head.id, t, name)? {
        ctx.apply(tab, Operation::Join, head.id, "", "")?;
    }
    if tools.is_empty() {
        return Ok(());
    }
    let refs: Vec<&Shape> = tools.iter().collect();
    let Some(tool) = sf_kernel::fuse_all(&refs) else {
        return fail(format!("{name}: the seam could not be made"));
    };
    ctx.apply(tool, Operation::Cut, head.id, "", "")
}

/// The tools of a corner relief: its part in the plate (a square prism, or a quarter cylinder turned
/// about the corner's vertical line, which is exact), and its part in each flange, cut through the
/// bend and the leg as a cut-out is.
fn corner_relief_tools(
    layout: &sf_sheet::Layout,
    cut: &sf_sheet::CornerReliefCut,
    z0: f64,
    t: f64,
    name: &str,
) -> Built<Vec<Shape>> {
    let a = cut.size;
    let mut tools = Vec::new();
    let low = z0 - 1.0;
    let lift = |q: [f64; 2]| [q[0], q[1], low];
    match cut.kind {
        CornerReliefKind::Round => {
            // a rectangle from the corner out along e1, turned a quarter towards e2
            let at = cut.c(0.0, 0.0);
            let out = cut.c(a, 0.0);
            let section = sf_kernel::polygon_face(&[
                [at[0], at[1], low],
                [out[0], out[1], low],
                [out[0], out[1], low + t + 2.0],
                [at[0], at[1], low + t + 2.0],
            ])
            .map_err(|e| kernel(name, e))?;
            // turning e1 by +90 degrees about +z gives z x e1; e2 is that or its opposite
            let zxe1 = [-cut.e1[1], cut.e1[0]];
            let sign = if zxe1[0] * cut.e2[0] + zxe1[1] * cut.e2[1] > 0.0 {
                1.0
            } else {
                -1.0
            };
            tools.push(
                sf_kernel::revolve(&section, [at[0], at[1], low], [0.0, 0.0, 1.0], sign * 90.0)
                    .map_err(|e| kernel(name, e))?,
            );
        }
        _ => {
            let ring: Vec<[f64; 3]> =
                sf_sheet::ccw(&[cut.c(0.0, 0.0), cut.c(a, 0.0), cut.c(a, a), cut.c(0.0, a)])
                    .into_iter()
                    .map(lift)
                    .collect();
            let face = sf_kernel::polygon_face(&ring).map_err(|e| kernel(name, e))?;
            tools.push(
                sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t + 2.0).map_err(|e| kernel(name, e))?,
            );
        }
    }
    for (flange, s_range) in [(cut.start_flange, cut.start_s), (cut.end_flange, cut.end_s)] {
        let hole = sf_sheet::HoleCut {
            id: cut.corner,
            flange,
            s_range,
            y_range: [0.0, a],
            polygon: Vec::new(),
            area: 0.0,
        };
        tools.push(cutout_tool(layout, &hole, z0, t, name)?);
    }
    Ok(tools)
}

/// The pieces of a cut-out in the frame of its flange: the part in the plate, the part across the
/// bend, the part in the leg.
fn cutout_tool(
    layout: &sf_sheet::Layout,
    hole: &sf_sheet::HoleCut,
    z0: f64,
    t: f64,
    name: &str,
) -> Built<Shape> {
    let Some(p) = layout.placed.iter().find(|p| p.id == hole.flange) else {
        return fail(format!(
            "{name}: the flange {} is not in the part",
            hole.flange
        ));
    };
    let [ya, yb] = hole.y_range;
    let [sa, sb] = hole.s_range;
    let x = if p.sigma > 0.0 { [sa, sb] } else { [-sb, -sa] };
    let mut pieces: Vec<Shape> = Vec::new();
    // in the plate beside the bend
    if ya < -1e-9 {
        let top = yb.min(0.0);
        let ring: Vec<[f64; 3]> = [
            p.flat_point(sa, ya),
            p.flat_point(sb, ya),
            p.flat_point(sb, top),
            p.flat_point(sa, top),
        ]
        .iter()
        .map(|q| [q[0], q[1], z0 - 1.0])
        .collect();
        let ring = sf_sheet::ccw(&ring.iter().map(|q| [q[0], q[1]]).collect::<Vec<_>>());
        let ring3: Vec<[f64; 3]> = ring.iter().map(|q| [q[0], q[1], z0 - 1.0]).collect();
        let face = sf_kernel::polygon_face(&ring3).map_err(|e| kernel(name, e))?;
        pieces.push(
            sf_kernel::extrude(&face, [0.0, 0.0, 1.0], t + 2.0).map_err(|e| kernel(name, e))?,
        );
    }
    let (axis_z, sign) = match p.direction {
        Direction::Up => (p.radius, 1.0),
        Direction::Down => (-t - p.radius, -1.0),
    };
    let axis_at = [0.0, 0.0, axis_z];
    let axis = [1.0, 0.0, 0.0];
    let ba = p.allowance;
    // across the bend zone: the neutral line is stretched evenly over the angle
    let (b0, b1) = (ya.max(0.0), yb.min(ba));
    if ba > 1e-12 && b1 > b0 + 1e-9 {
        let inner = (p.radius * 0.5).min(0.5);
        let (z_low, z_high) = match p.direction {
            Direction::Up => (-t - 0.5, inner),
            Direction::Down => (-t - inner, 0.5),
        };
        let section = sf_kernel::polygon_face(&[
            [x[0], 0.0, z_low],
            [x[1], 0.0, z_low],
            [x[1], 0.0, z_high],
            [x[0], 0.0, z_high],
        ])
        .map_err(|e| kernel(name, e))?;
        let (phi0, phi1) = (p.angle * b0 / ba, p.angle * b1 / ba);
        let wedge = sf_kernel::revolve(&section, axis_at, axis, sign * (phi1 - phi0))
            .map_err(|e| kernel(name, e))?;
        let wedge = if phi0 > 1e-9 {
            sf_kernel::rotate(&wedge, axis_at, axis, sign * phi0).map_err(|e| kernel(name, e))?
        } else {
            wedge
        };
        let placed = sf_kernel::place_frame(&wedge, p.start.origin, p.start.w, p.start.u)
            .map_err(|e| kernel(name, e))?;
        pieces.push(placed);
    }
    // in the leg
    let (l0, l1) = (ya.max(ba), yb);
    if l1 > l0 + 1e-9 {
        let leg = sf_kernel::box_shape(
            x[1] - x[0],
            l1 - l0,
            t + 1.0,
            [x[0], l0 - ba, -t - 0.5],
            false,
        )
        .map_err(|e| kernel(name, e))?;
        let leg =
            sf_kernel::rotate(&leg, axis_at, axis, sign * p.angle).map_err(|e| kernel(name, e))?;
        pieces.push(
            sf_kernel::place_frame(&leg, p.start.origin, p.start.w, p.start.u)
                .map_err(|e| kernel(name, e))?,
        );
    }
    let refs: Vec<&Shape> = pieces.iter().collect();
    sf_kernel::fuse_all(&refs)
        .ok_or_else(|| FeatureError(format!("{name}: the cut-out has no size")))
}

/// A cut-out: a hole through the plate, the bend and the leg, found in the flat pattern.
pub(super) fn build_cutout(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let eval = |t: &str, w: &str| ctx.evaluate(t, w).map_err(|e| e.0);
    let cutout = cutout_of(f, head.id, name, &eval).map_err(FeatureError)?;
    let Some(tree) = ctx.sheet.as_mut() else {
        return fail(needs_base(name, "a cut-out"));
    };
    tree.add_cutout(cutout)
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let (t, z0) = (tree.def.thickness, tree.base.z0);
    let layout = tree
        .layout()
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let Some(hole) = layout.holes.iter().find(|h| h.id == head.id) else {
        return fail(format!("{name}: the cut-out was not placed"));
    };
    let tool = cutout_tool(&layout, hole, z0, t, name)?;
    ctx.apply(tool, Operation::Cut, head.id, "", "")
}

/// A frustum along z: radius `r_bottom` at `z0`, `r_top` at `z0 + h`, about the vertical line at `at`.
fn frustum(at: [f64; 2], z0: f64, h: f64, r_bottom: f64, r_top: f64, name: &str) -> Built<Shape> {
    sf_kernel::cone(r_bottom, r_top, h, [at[0], at[1], z0], [0.0, 0.0, 1.0])
        .map_err(|e| kernel(name, e))
}

/// A prism with a trapezoid cross-section along the bead's length: `half` wide at height `z_foot`
/// (the plate's top for the outer form, its underside for the inner one), narrowing at 45 degrees
/// to `half - h` at `z_foot + h`, and widening the same way down to `z_foot - ext`.
fn bead_prism(form: &Form, z_foot: f64, ext: f64, name: &str) -> Built<Shape> {
    let half = form.size / 2.0;
    let h = form.height;
    let (s, c) = form.rotation.to_radians().sin_cos();
    let along = [c, s];
    let across = [-s, c];
    let start = [
        form.at[0] - along[0] * form.length / 2.0,
        form.at[1] - along[1] * form.length / 2.0,
    ];
    let pt = |a: f64, z: f64| [start[0] + across[0] * a, start[1] + across[1] * a, z];
    let ring = [
        pt(-half - ext, z_foot - ext),
        pt(half + ext, z_foot - ext),
        pt(half - h, z_foot + h),
        pt(-half + h, z_foot + h),
    ];
    let face = sf_kernel::polygon_face(&ring).map_err(|e| kernel(name, e))?;
    sf_kernel::extrude(&face, [along[0], along[1], 0.0], form.length).map_err(|e| kernel(name, e))
}

/// A stamped form on the top face of the plate.
pub(super) fn build_form(head: &Header, f: &Fields, ctx: &mut BuildContext) -> Built {
    let name = head.name;
    let eval = |t: &str, w: &str| ctx.evaluate(t, w).map_err(|e| e.0);
    let form = form_of(f, head.id, name, &eval).map_err(FeatureError)?;
    let Some(tree) = ctx.sheet.as_mut() else {
        return fail(needs_base(name, "a form"));
    };
    tree.add_form(form.clone())
        .map_err(|e| FeatureError(format!("{name}: {e}")))?;
    let (t, z0) = (tree.def.thickness, tree.base.z0);
    let ext = 0.5;
    match form.kind {
        FormKind::Dimple => {
            let r = form.size / 2.0;
            // the same cone pressed in from below: it is the outer one lowered by the thickness
            let outer = frustum(
                form.at,
                z0 + t - ext,
                form.height + ext,
                r + ext,
                r - form.height,
                name,
            )?;
            ctx.apply(outer, Operation::Join, head.id, "", "")?;
            let inner = frustum(
                form.at,
                z0 - ext,
                form.height + ext,
                r + ext,
                r - form.height,
                name,
            )?;
            ctx.apply(inner, Operation::Cut, head.id, "", "")
        }
        FormKind::Bead => {
            let outer = bead_prism(&form, z0 + t, ext, name)?;
            ctx.apply(outer, Operation::Join, head.id, "", "")?;
            let inner = bead_prism(&form, z0, ext, name)?;
            ctx.apply(inner, Operation::Cut, head.id, "", "")
        }
        FormKind::Louvre => {
            let (w, l) = (form.size, form.length);
            // the slot the tab leaves, a little deeper than the sheet on both faces
            let frame = |shape: &Shape| -> Built<Shape> {
                let (s, c) = form.rotation.to_radians().sin_cos();
                sf_kernel::place_frame(
                    shape,
                    [form.at[0], form.at[1], 0.0],
                    [0.0, 0.0, 1.0],
                    [c, s, 0.0],
                )
                .map_err(|e| kernel(name, e))
            };
            let slot = sf_kernel::box_shape(w, l, t + 2.0, [-w / 2.0, 0.0, z0 - 1.0], false)
                .map_err(|e| kernel(name, e))?;
            ctx.apply(frame(&slot)?, Operation::Cut, head.id, "", "")?;
            // the tab, turned about its hinge edge on the underside
            let tab = sf_kernel::box_shape(w, l, t, [-w / 2.0, 0.0, z0], false)
                .map_err(|e| kernel(name, e))?;
            let tab = sf_kernel::rotate(&tab, [0.0, 0.0, z0], [1.0, 0.0, 0.0], form.angle)
                .map_err(|e| kernel(name, e))?;
            ctx.apply(frame(&tab)?, Operation::Join, head.id, "", "")
        }
    }
}
