//! The commands of the shape analysis: `inspect.draft`, `inspect.curvature`,
//! `inspect.min_radius`, `inspect.thickness`. All read-only: they work on the part as it is and
//! change nothing in the document, so they are not part of undo. The Inspect tab's windows send
//! exactly these. With `overlay: true` an answer also carries the part's triangles with the
//! values to paint (see [`super::Overlay`]).

use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use sf_core::command::{CommandError, CommandKind, CommandRegistry, CommandResult, Output};
use sf_core::session::Session;
use sf_part::commands::{FaceFilter, Pick, resolve_faces};

use super::curve::{self, NodeCurve};
use super::draft;
use super::thickness::{self, DEFAULT_SECONDS, HARD_MAX_SAMPLES, HARD_MAX_TRIANGLES};
use super::{
    Overlay, Surface, V3, invalid, kernel, num, overlay_geometry, p3, prepare, round, unit,
};

const MODULE: &str = "inspect";

fn face_head(surface: &Surface, i: usize) -> Value {
    json!({
        "face": i,
        "body": surface.body_of(i),
        "type": surface.faces[i].kind.as_str(),
    })
}

fn nothing_meshed() -> CommandError {
    CommandError::new("no_mesh", "None of the part's faces could be tessellated.")
        .with_hint("Check the part with part.health, or rebuild it.")
}

// ------------------------------------------------------------------------------------ draft

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DraftInput {
    /// The part's document id. The active document when left out.
    doc: Option<String>,
    /// The pull direction as an axis: `x`, `y`, `z`, `-x`, `-y` or `-z` (`z` when nothing about
    /// the direction is given).
    axis: Option<String>,
    /// The pull direction as a vector, e.g. [0, 0, 1].
    vector: Option<[f64; 3]>,
    /// The pull direction as the outward normal of this face.
    face: Option<Pick<FaceFilter>>,
    /// The pull works both ways (a mould in two halves): the angle is taken to the nearer of the
    /// pull and its opposite, so no face is below 0 (false when left out).
    two_sided: Option<bool>,
    /// The draft a face must have at least, degrees (1 when left out). Faces below it are listed.
    required_deg: Option<f64>,
    /// The upper threshold of the colour scale, degrees (90 when left out): draft above it is
    /// painted in the third colour.
    max_deg: Option<f64>,
    /// Also give the triangles with the draft at every node, for a colour map.
    overlay: Option<bool>,
    /// The most places the kernel may be asked about (60000 when left out).
    max_nodes: Option<usize>,
}

fn pull_of(surface: &Surface, i: &DraftInput) -> Result<(V3, String), CommandError> {
    let given = [i.axis.is_some(), i.vector.is_some(), i.face.is_some()]
        .iter()
        .filter(|g| **g)
        .count();
    if given > 1 {
        return Err(invalid(
            "Give the pull direction one way only: `axis`, `vector` or `face`.",
        ));
    }
    if let Some(a) = &i.axis {
        let v = draft::axis_of(a).ok_or_else(|| {
            invalid(format!("`{a}` is not an axis."))
                .with_hint("Use x, y, z, -x, -y or -z, or give `vector`.")
        })?;
        return Ok((v, format!("axis {}", a.trim().to_lowercase())));
    }
    if let Some(v) = i.vector {
        let u = unit(v).ok_or_else(|| {
            invalid("The pull `vector` has no length.")
                .with_hint("Give a direction like [0, 0, 1].")
        })?;
        return Ok((u, "vector".to_owned()));
    }
    if let Some(pick) = &i.face {
        let chosen = resolve_faces(&surface.part, std::slice::from_ref(pick))?;
        if chosen.len() != 1 {
            return Err(CommandError::new(
                "ambiguous_pick",
                format!(
                    "That description fits {} faces; one is needed for the pull direction.",
                    chosen.len()
                ),
            )
            .with_hint("Add to the description, or use {\"index\": n} from model.faces."));
        }
        let f = &surface.faces[chosen[0]].shape;
        let centre = f.centre().map_err(kernel)?;
        let at = f.face_project(centre).map_err(kernel)?;
        let n = f.face_eval(at.u, at.v).map_err(kernel)?.normal;
        return Ok((n, format!("normal of face {}", chosen[0])));
    }
    Ok(([0.0, 0.0, 1.0], "axis z".to_owned()))
}

fn draft_run(s: &mut Session, i: DraftInput) -> CommandResult {
    let required = i.required_deg.unwrap_or(1.0);
    let max = i.max_deg.unwrap_or(90.0);
    for (what, x) in [("required_deg", required), ("max_deg", max)] {
        if !x.is_finite() || !(-90.0..=90.0).contains(&x) {
            return Err(invalid(format!(
                "`{what}` must be an angle from -90 to 90 degrees."
            )));
        }
    }
    if required > max {
        return Err(invalid(
            "`required_deg` is above `max_deg`: the lower threshold must not be the higher one.",
        ));
    }
    let two_sided = i.two_sided.unwrap_or(false);
    let surface = prepare(s, i.doc.as_deref())?;
    surface.check_size(i.max_nodes)?;
    let (pull, how) = pull_of(&surface, &i)?;
    let r = draft::analyse(&surface, pull, two_sided)?;
    let mut lowest: Option<(f64, usize, V3)> = None;
    let mut highest: Option<f64> = None;
    let mut faces = Vec::new();
    let mut below = Vec::new();
    for (fi, d) in r.faces.iter().enumerate() {
        let Some(d) = d else { continue };
        if lowest.is_none_or(|l| d.lowest < l.0) {
            lowest = Some((d.lowest, fi, d.at));
        }
        highest = Some(highest.map_or(d.highest, |h| h.max(d.highest)));
        let is_below = d.lowest < required - 1e-9;
        let mut v = face_head(&surface, fi);
        v["lowest_deg"] = num(d.lowest);
        v["highest_deg"] = num(d.highest);
        v["at_lowest"] = p3(d.at);
        v["below_required"] = json!(is_below);
        v["area"] = num(surface.faces[fi].shape.area().unwrap_or(f64::NAN));
        if is_below {
            below.push(v.clone());
        }
        faces.push(v);
    }
    let Some((low, low_face, low_at)) = lowest else {
        return Err(nothing_meshed());
    };
    below.sort_by(|a, b| {
        a["lowest_deg"]
            .as_f64()
            .partial_cmp(&b["lowest_deg"].as_f64())
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut out = json!({
        "pull": p3(pull),
        "pull_from": how,
        "two_sided": two_sided,
        "required_deg": required,
        "max_deg": max,
        "formula": if two_sided {
            "draft = 90 - min(angle(normal, pull), angle(normal, -pull)) degrees"
        } else {
            "draft = 90 - angle(normal, pull) degrees"
        },
        "lowest_deg": num(low),
        "lowest": {"face": low_face, "at": p3(low_at)},
        "highest_deg": num(highest.unwrap_or(f64::NAN)),
        "count_faces": faces.len(),
        "count_below": below.len(),
        "below_required": below,
        "faces": faces,
        "classes": {
            "below": format!("draft below {required} degrees"),
            "within": format!("draft from {required} to {max} degrees"),
            "above": format!("draft above {max} degrees"),
        },
    });
    if i.overlay.unwrap_or(false) {
        let mut o = overlay_geometry(&surface, false)?;
        o.node_values = Some(r.node_values);
        out["overlay"] = o.json();
    }
    Ok(Output::new(out))
}

// -------------------------------------------------------------------------------- curvature

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CurvatureInput {
    doc: Option<String>,
    /// What the overlay shows: `gaussian` (1/mm^2, the default), `mean` (1/mm), `radius` (the
    /// sharpest radius at each place, mm) or `zebra` (stripes reflected by the surface: the
    /// overlay carries the exact normal at every node, the stripes are worked out for the view).
    mode: Option<String>,
    /// Zebra: the number of stripe periods over the whole sky (12 when left out).
    stripes: Option<u32>,
    /// Zebra: the direction the stripes run along: `x`, `y` or `z` (`z` when left out).
    axis: Option<String>,
    /// Also give the triangles with the values for a colour map.
    overlay: Option<bool>,
    /// The most places the kernel may be asked about (60000 when left out).
    max_nodes: Option<usize>,
}

pub const MODES: [&str; 4] = ["gaussian", "mean", "radius", "zebra"];

fn range_json(r: Option<(f64, f64)>) -> Value {
    match r {
        Some((lo, hi)) => json!({"min": num(lo), "max": num(hi)}),
        None => Value::Null,
    }
}

fn sharp_json(s: Option<curve::Sharpest>) -> Value {
    match s {
        Some(s) => json!({"radius": num(s.radius), "at": p3(s.at)}),
        None => Value::Null,
    }
}

fn curvature_run(s: &mut Session, i: CurvatureInput) -> CommandResult {
    let mode = i.mode.as_deref().unwrap_or("gaussian").to_lowercase();
    if !MODES.contains(&mode.as_str()) {
        return Err(invalid(format!("`{mode}` is not a curvature mode."))
            .with_hint(format!("Use one of: {}.", MODES.join(", "))));
    }
    let axis = match i.axis.as_deref() {
        Some(a) => draft::axis_of(a)
            .filter(|v| v.iter().all(|c| *c >= 0.0))
            .ok_or_else(|| {
                invalid(format!("`{a}` is not a stripe axis.")).with_hint("Use x, y or z.")
            })?,
        None => [0.0, 0.0, 1.0],
    };
    let stripes = i.stripes.unwrap_or(12);
    if !(1..=200).contains(&stripes) {
        return Err(invalid("`stripes` must be from 1 to 200."));
    }
    let surface = prepare(s, i.doc.as_deref())?;
    surface.check_size(i.max_nodes)?;
    let mut faces = Vec::new();
    let mut node_curves: Vec<Option<NodeCurve>> = Vec::new();
    let mut overall_g: Option<(f64, f64)> = None;
    let mut overall_m: Option<(f64, f64)> = None;
    let mut overall_r: Option<(f64, f64)> = None;
    let widen = |r: &mut Option<(f64, f64)>, x: (f64, f64)| {
        *r = Some(match *r {
            Some((lo, hi)) => (lo.min(x.0), hi.max(x.1)),
            None => x,
        });
    };
    for fi in 0..surface.faces.len() {
        let curves = curve::face_curves(&surface, fi);
        if surface.faces[fi].uv.is_none() {
            continue;
        }
        let sum = curve::summarise(&surface, fi, &curves);
        if let Some(g) = sum.gaussian {
            widen(&mut overall_g, g);
        }
        if let Some(m) = sum.mean {
            widen(&mut overall_m, m);
        }
        if let Some(sh) = sum.sharpest() {
            widen(&mut overall_r, (sh.radius, sh.radius));
        }
        let flat = sum.convex.is_none() && sum.concave.is_none();
        let mut v = face_head(&surface, fi);
        v["flat"] = json!(flat);
        v["gaussian"] = range_json(sum.gaussian);
        v["mean"] = range_json(sum.mean);
        v["convex"] = sharp_json(sum.convex);
        v["concave"] = sharp_json(sum.concave);
        faces.push(v);
        node_curves.extend(curves);
    }
    if faces.is_empty() {
        return Err(nothing_meshed());
    }
    let mut out = json!({
        "mode": mode,
        "convention": "convex is positive, concave negative; a flat place is zero",
        "formulas": {
            "gaussian": "K = k1 * k2 (1/mm^2)",
            "mean": "H = (k1 + k2) / 2 (1/mm)",
            "radius": "r = 1 / |k| of the sharpest bend (mm)",
        },
        "ranges": {
            "gaussian": range_json(overall_g),
            "mean": range_json(overall_m),
            "radius": range_json(overall_r),
        },
        "count_faces": faces.len(),
        "faces": faces,
    });
    if mode == "zebra" {
        out["zebra"] = json!({
            "stripes": stripes,
            "axis": p3(axis),
            "formula": "coordinate = stripes / 2 * dot(reflect(view ray, normal), axis); a stripe is light where the coordinate modulo 1 is below 0.5",
        });
    }
    if i.overlay.unwrap_or(false) {
        let mut o = overlay_geometry(&surface, mode == "zebra")?;
        if mode != "zebra" {
            // curves were collected for the meshed faces only, in order: line them up with the nodes
            let value = |c: &Option<NodeCurve>| -> Option<f64> {
                let c = (*c)?;
                match mode.as_str() {
                    "gaussian" => Some(c.gaussian()),
                    "mean" => Some(c.mean()),
                    _ => c.min_radius(),
                }
            };
            o.node_values = Some(node_curves.iter().map(value).collect());
        }
        out["overlay"] = o.json();
    }
    Ok(Output::new(out))
}

// ------------------------------------------------------------------------------ min radius

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct MinRadiusInput {
    doc: Option<String>,
    /// List the faces with a radius below this, mm (none listed when left out).
    below: Option<f64>,
    /// Also give the triangles, painted by the sharpest radius of their face.
    overlay: Option<bool>,
    /// The most places the kernel may be asked about (60000 when left out).
    max_nodes: Option<usize>,
}

fn min_radius_run(s: &mut Session, i: MinRadiusInput) -> CommandResult {
    if let Some(b) = i.below
        && (!b.is_finite() || b <= 0.0)
    {
        return Err(invalid("`below` must be a positive number of mm."));
    }
    let surface = prepare(s, i.doc.as_deref())?;
    surface.check_size(i.max_nodes)?;
    let mut rows: Vec<(usize, curve::Sharpest)> = Vec::new();
    let mut best_convex: Option<(usize, curve::Sharpest)> = None;
    let mut best_concave: Option<(usize, curve::Sharpest)> = None;
    let mut face_radius: Vec<Option<f64>> = vec![None; surface.faces.len()];
    let mut meshed = 0;
    for (fi, slot) in face_radius.iter_mut().enumerate() {
        if surface.faces[fi].uv.is_none() {
            continue;
        }
        meshed += 1;
        let curves = curve::face_curves(&surface, fi);
        let sum = curve::summarise(&surface, fi, &curves);
        if let Some(c) = sum.convex
            && best_convex.is_none_or(|b| c.radius < b.1.radius * (1.0 - 1e-9))
        {
            best_convex = Some((fi, c));
        }
        if let Some(c) = sum.concave
            && best_concave.is_none_or(|b| c.radius < b.1.radius * (1.0 - 1e-9))
        {
            best_concave = Some((fi, c));
        }
        if let Some(sh) = sum.sharpest() {
            *slot = Some(sh.radius);
            rows.push((fi, sh));
        }
    }
    if meshed == 0 {
        return Err(nothing_meshed());
    }
    rows.sort_by(|a, b| a.1.radius.total_cmp(&b.1.radius));
    let one = |x: Option<(usize, curve::Sharpest)>| -> Value {
        match x {
            Some((f, s)) => json!({
                "radius": num(s.radius), "face": f, "body": surface.body_of(f),
                "type": surface.faces[f].kind.as_str(), "at": p3(s.at),
                "kind": if s.convex { "convex" } else { "concave" },
            }),
            None => Value::Null,
        }
    };
    let overall = match (best_convex, best_concave) {
        (Some(a), Some(b)) => Some(if b.1.radius < a.1.radius { b } else { a }),
        (a, b) => a.or(b),
    };
    let listed: Vec<Value> = rows
        .iter()
        .map(|(f, s)| {
            let mut v = face_head(&surface, *f);
            v["radius"] = num(s.radius);
            v["kind"] = json!(if s.convex { "convex" } else { "concave" });
            v["at"] = p3(s.at);
            v
        })
        .collect();
    let small: Vec<Value> = match i.below {
        Some(b) => rows
            .iter()
            .zip(&listed)
            .filter(|((_, s), _)| s.radius < b)
            .map(|(_, v)| v.clone())
            .collect(),
        None => Vec::new(),
    };
    let mut out = json!({
        "found": overall.is_some(),
        "min_radius": overall.map_or(Value::Null, |(_, s)| num(s.radius)),
        "min": one(overall),
        "min_convex": one(best_convex),
        "min_concave": one(best_concave),
        "formula": "radius = 1 / |k| of the sharpest principal curvature k at each place of each face; flat faces and straight edges have none",
        "below": i.below,
        "faces_below": small,
        "faces": listed,
    });
    if overall.is_none() {
        out["note"] =
            json!("Every face is flat: the part has no rounded place, so there is no radius.");
    }
    if i.overlay.unwrap_or(false) {
        let mut o = overlay_geometry(&surface, false)?;
        o.triangle_values = Some(
            o.triangle_face
                .iter()
                .map(|f| face_radius[*f as usize])
                .collect(),
        );
        let mut j = o.json();
        if let Some((f, s)) = overall {
            j["highlight"] = json!({"face": f, "at": p3(s.at), "radius": num(s.radius)});
        }
        out["overlay"] = j;
    }
    Ok(Output::new(out))
}

// -------------------------------------------------------------------------------- thickness

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct ThicknessInput {
    doc: Option<String>,
    /// Only this body, by name (all bodies, each measured on its own, when left out).
    body: Option<String>,
    /// Report the faces thinner than this, mm.
    min_wall: Option<f64>,
    /// The most triangles a body may have (40000 when left out, at most 200000).
    max_triangles: Option<usize>,
    /// The most rays cast for a body (60000 when left out, at most 400000).
    max_samples: Option<usize>,
    /// Stop after this many seconds (30 when left out).
    max_seconds: Option<f64>,
    /// Also give the triangles with the thickness of each, for a colour map.
    overlay: Option<bool>,
}

fn thickness_run(s: &mut Session, i: ThicknessInput) -> CommandResult {
    if let Some(w) = i.min_wall
        && (!w.is_finite() || w <= 0.0)
    {
        return Err(invalid("`min_wall` must be a positive number of mm."));
    }
    if let Some(t) = i.max_seconds
        && (!t.is_finite() || !(0.0..=3600.0).contains(&t))
    {
        return Err(invalid("`max_seconds` must be a number from 0 to 3600."));
    }
    let surface = prepare(s, i.doc.as_deref())?;
    let opt = thickness::Options {
        max_triangles: i
            .max_triangles
            .unwrap_or(thickness::DEFAULT_MAX_TRIANGLES)
            .min(HARD_MAX_TRIANGLES),
        max_samples: i
            .max_samples
            .unwrap_or(thickness::DEFAULT_MAX_SAMPLES)
            .clamp(1, HARD_MAX_SAMPLES),
        seconds: i.max_seconds.unwrap_or(DEFAULT_SECONDS),
        body: i.body.clone(),
    };
    let t = thickness::analyse(&surface, &opt)?;
    let mut least: Option<(f64, usize, V3)> = None;
    let mut most: Option<(f64, usize, V3)> = None;
    let mut faces = Vec::new();
    for (fi, f) in t.faces.iter().enumerate() {
        let Some(f) = f else { continue };
        if least.is_none_or(|l| f.min < l.0) {
            least = Some((f.min, fi, f.at_min));
        }
        if most.is_none_or(|l| f.max > l.0) {
            most = Some((f.max, fi, f.at_max));
        }
        let mut v = face_head(&surface, fi);
        v["min"] = num(f.min);
        v["max"] = num(f.max);
        v["at_min"] = p3(f.at_min);
        faces.push(v);
    }
    let place = |x: Option<(f64, usize, V3)>| -> Value {
        match x {
            Some((v, f, at)) => json!({
                "value": num(v), "face": f, "body": surface.body_of(f), "at": p3(at),
            }),
            None => Value::Null,
        }
    };
    let mut thin_faces = Vec::new();
    let (mut thin_area, mut thin_triangles) = (0.0, 0usize);
    if let Some(w) = i.min_wall {
        for (fi, f) in t.faces.iter().enumerate() {
            if let Some(f) = f
                && f.min < w
            {
                let mut v = face_head(&surface, fi);
                v["min"] = num(f.min);
                v["at_min"] = p3(f.at_min);
                thin_faces.push(v);
            }
        }
        thin_faces.sort_by(|a, b| {
            a["min"]
                .as_f64()
                .partial_cmp(&b["min"].as_f64())
                .unwrap_or(std::cmp::Ordering::Equal)
        });
        for (v, a) in t.triangle_values.iter().zip(&t.triangle_areas) {
            if v.is_some_and(|x| x < w) {
                thin_area += a;
                thin_triangles += 1;
            }
        }
    }
    let mut out = json!({
        "found": least.is_some(),
        "min": place(least),
        "max": place(most),
        "min_thickness": least.map_or(Value::Null, |l| num(l.0)),
        "max_thickness": most.map_or(Value::Null, |l| num(l.0)),
        "method": "from sample points on every triangle a ray goes inward against the outward normal; the thickness is the distance to the first surface it meets (measured along the normal)",
        "bodies": t.bodies.iter().map(|b| json!({
            "name": b.name, "triangles": b.triangles, "rays": b.rays,
            "splits": b.levels, "misses": b.misses,
        })).collect::<Vec<_>>(),
        "min_wall": i.min_wall,
        "thin": {
            "limit": i.min_wall,
            "count_faces": thin_faces.len(),
            "faces": thin_faces,
            "triangles": thin_triangles,
            "area": num(round(thin_area, 4)),
        },
        "count_faces": faces.len(),
        "faces": faces,
        "tessellation_deflection": num(surface.deflection),
    });
    if least.is_none() {
        out["note"] = json!(
            "No ray met a wall. The surface may be open (a sheet), so there is no inside to measure."
        );
    }
    if i.overlay.unwrap_or(false) {
        let mut o: Overlay = overlay_geometry(&surface, false)?;
        o.triangle_values = Some(t.triangle_values.clone());
        out["overlay"] = o.json();
    }
    Ok(Output::new(out))
}

/// The commands, for the registry.
pub fn register(r: &mut CommandRegistry) {
    r.add(
        MODULE,
        "inspect.draft",
        CommandKind::Read,
        "Draft analysis: the angle of every face to a pull direction, draft = 90 - angle(outward normal, pull) degrees (a wall parallel to the pull has 0, a face looking along the pull 90, one looking against it -90). The pull is an `axis` (x, y, z, -x ...), a `vector` or the normal of a `face` (z when none is given); `two_sided` lets the pull work both ways. Gives the lowest and highest draft, every face's range and the list `below_required` of faces under `required_deg` (default 1), worst first. `max_deg` (default 90) is the upper threshold of the colour scale; `overlay: true` adds the triangles with the draft at each node. Changes nothing. Example: {\"axis\": \"z\", \"required_deg\": 2}.",
        draft_run,
    );
    r.add(
        MODULE,
        "inspect.curvature",
        CommandKind::Read,
        "Curvature analysis of the part's faces: Gaussian K = k1 k2 (1/mm^2), mean H = (k1 + k2) / 2 (1/mm) and the sharpest radius 1/|k| (mm) from the principal curvatures k1 >= k2 of each face (convex positive, concave negative, flat zero), with the range on every face and overall. `mode` picks what an overlay shows: gaussian, mean, radius or zebra (stripes reflected by the surface: the overlay then carries the exact normal at every node and the view works out the stripes; `stripes` and `axis` set them). `overlay: true` adds the triangles with the value at each node. Changes nothing. Example: {\"mode\": \"mean\", \"overlay\": false}.",
        curvature_run,
    );
    r.add(
        MODULE,
        "inspect.min_radius",
        CommandKind::Read,
        "The smallest radius of the part: the sharpest convex bend (a rounded edge, a boss) and the sharpest concave one (a fillet, a hole's wall), with the face, its kind and where it is; flat faces have none. A box with a 3 mm fillet gives 3. `below` lists the faces with a radius under that number of mm; `overlay: true` adds the triangles painted by their face's sharpest radius and the place to highlight. Changes nothing. Example: {\"below\": 5}.",
        min_radius_run,
    );
    r.add(
        MODULE,
        "inspect.thickness",
        CommandKind::Read,
        "Wall thickness by ray casting: from sample points on every triangle of the tessellated body a ray goes inward against the outward normal and the distance to the first surface is the thickness there (a 10 mm plate gives 10, a shell of wall t gives t). Gives the minimum and maximum with face and place, the range on every face, and with `min_wall` the faces and area thinner than that. A sampling check: a thin spot between samples can be missed and an oblique wall is measured along the normal. Bounded: `max_triangles` (default 40000), `max_samples` (60000 rays per body) and `max_seconds` (30); each body is measured on its own (`body` picks one). `overlay: true` adds the triangles with their thickness. Changes nothing. Example: {\"min_wall\": 2}.",
        thickness_run,
    );
}
