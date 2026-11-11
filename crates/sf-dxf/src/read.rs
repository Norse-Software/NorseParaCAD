//! Reading a DXF file into a sketch: the lines, circles, arcs and polylines (with bulges) of the
//! drawing, as sketch geometry. It reads the ASCII dialect (R12 and later: `LINE`, `CIRCLE`,
//! `ARC`, `LWPOLYLINE`, and the old `POLYLINE` with `VERTEX` entities). Anything else (splines,
//! ellipses, text, hatches, blocks) is counted in `skipped` and left out: it is said, not hidden.
//! The drawing's unit comes from `$INSUNITS` when the file has it.

use std::collections::BTreeMap;

use sf_sketch::Sketch;

/// One shape of the drawing, in the drawing's own unit.
#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Line([f64; 2], [f64; 2]),
    Circle([f64; 2], f64),
    /// Centre, radius, start and end angle in degrees, counter-clockwise.
    Arc([f64; 2], f64, f64, f64),
}

/// What a file holds.
#[derive(Debug, Default)]
pub struct DxfRead {
    /// Each shape with the layer it was on.
    pub shapes: Vec<(String, Shape)>,
    /// How many millimetres one drawing unit is, when the file says (`$INSUNITS`).
    pub mm_per_unit: Option<f64>,
    /// The entity types that were not read, with how many there were.
    pub skipped: BTreeMap<String, usize>,
}

/// Millimetres per unit for the `$INSUNITS` codes that matter.
fn insunits(code: i64) -> Option<f64> {
    Some(match code {
        1 => 25.4,
        2 => 304.8,
        4 => 1.0,
        5 => 10.0,
        6 => 1000.0,
        3 => 1_609_344.0,
        8 => 0.0000254,
        9 => 0.0254,
        10 => 914.4,
        13 => 0.001,
        14 => 100.0,
        _ => return None,
    })
}

/// The arc a bulge makes between two points: centre, radius, start and end angle in degrees,
/// counter-clockwise. A positive bulge runs counter-clockwise from `p` to `q`, a negative one
/// clockwise (the same curve from `q` to `p` counter-clockwise). The bulge is the tangent of a
/// quarter of the angle the arc spans.
pub fn bulge_arc(p: [f64; 2], q: [f64; 2], bulge: f64) -> Option<Shape> {
    let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
    let d = dx.hypot(dy);
    if d < 1e-12 || bulge.abs() < 1e-12 {
        return None;
    }
    let (nx, ny) = (-dy / d, dx / d);
    let h = d / 2.0 * (1.0 - bulge * bulge) / (2.0 * bulge);
    let c = [(p[0] + q[0]) / 2.0 + nx * h, (p[1] + q[1]) / 2.0 + ny * h];
    let r = (p[0] - c[0]).hypot(p[1] - c[1]);
    let ang = |a: [f64; 2]| (a[1] - c[1]).atan2(a[0] - c[0]).to_degrees();
    Some(if bulge > 0.0 {
        Shape::Arc(c, r, ang(p), ang(q))
    } else {
        Shape::Arc(c, r, ang(q), ang(p))
    })
}

/// A `POLYLINE` being collected: its layer, whether it is closed, and its vertices with bulges.
type OldPolyline = (String, bool, Vec<([f64; 2], f64)>);

struct Entity {
    kind: String,
    layer: String,
    pairs: Vec<(i64, String)>,
}

fn num(pairs: &[(i64, String)], code: i64) -> Option<f64> {
    pairs
        .iter()
        .find(|(c, _)| *c == code)
        .and_then(|(_, v)| v.trim().parse().ok())
}

/// Read the text of an ASCII DXF file.
pub fn read(text: &str) -> Result<DxfRead, String> {
    let mut lines = text.lines();
    let mut pairs: Vec<(i64, String)> = Vec::new();
    while let Some(code) = lines.next() {
        let Some(value) = lines.next() else { break };
        let Ok(code) = code.trim().parse::<i64>() else {
            return Err(format!(
                "this is not an ASCII DXF file: expected a group code, found {:?}",
                code.trim()
            ));
        };
        pairs.push((code, value.trim().to_owned()));
    }
    if pairs.is_empty() {
        return Err("the file is empty".into());
    }
    let mut out = DxfRead::default();
    // the header: the unit
    let mut i = 0;
    while i < pairs.len() {
        if pairs[i] == (9, "$INSUNITS".into())
            && let Some((70, v)) = pairs.get(i + 1)
            && let Ok(code) = v.parse::<i64>()
        {
            out.mm_per_unit = insunits(code);
        }
        i += 1;
    }
    // the entities section, cut into entities at each group code 0
    let mut in_entities = false;
    let mut entities: Vec<Entity> = Vec::new();
    let mut k = 0;
    while k < pairs.len() {
        let (code, value) = &pairs[k];
        if *code == 0 && value == "SECTION" {
            in_entities = pairs
                .get(k + 1)
                .is_some_and(|p| p.0 == 2 && p.1 == "ENTITIES");
        } else if *code == 0 && value == "ENDSEC" {
            in_entities = false;
        } else if *code == 0 && in_entities {
            let mut body = Vec::new();
            let mut j = k + 1;
            while j < pairs.len() && pairs[j].0 != 0 {
                body.push(pairs[j].clone());
                j += 1;
            }
            let layer = body
                .iter()
                .find(|(c, _)| *c == 8)
                .map_or_else(|| "0".to_owned(), |(_, v)| v.clone());
            entities.push(Entity {
                kind: value.clone(),
                layer,
                pairs: body,
            });
            k = j;
            continue;
        }
        k += 1;
    }
    if entities.is_empty() && !pairs.iter().any(|p| p.1 == "ENTITIES") {
        return Err("the file has no ENTITIES section".into());
    }
    let mut skip = |kind: &str| *out.skipped.entry(kind.to_owned()).or_insert(0) += 1;
    let mut shapes: Vec<(String, Shape)> = Vec::new();
    let mut old_poly: Option<OldPolyline> = None;
    for e in entities {
        let p = &e.pairs;
        let pt = |x: i64, y: i64| Some([num(p, x)?, num(p, y)?]);
        match e.kind.as_str() {
            "LINE" => match (pt(10, 20), pt(11, 21)) {
                (Some(a), Some(b)) => shapes.push((e.layer, Shape::Line(a, b))),
                _ => skip("LINE"),
            },
            "CIRCLE" => match (pt(10, 20), num(p, 40)) {
                (Some(c), Some(r)) if r > 0.0 => shapes.push((e.layer, Shape::Circle(c, r))),
                _ => skip("CIRCLE"),
            },
            "ARC" => match (pt(10, 20), num(p, 40), num(p, 50), num(p, 51)) {
                (Some(c), Some(r), Some(a), Some(b)) if r > 0.0 => {
                    shapes.push((e.layer, Shape::Arc(c, r, a, b)));
                }
                _ => skip("ARC"),
            },
            "LWPOLYLINE" => {
                // vertices in order: 10 starts one, 20 is its y, an optional 42 its bulge
                let mut verts: Vec<([f64; 2], f64)> = Vec::new();
                let mut x: Option<f64> = None;
                for (c, v) in p {
                    match c {
                        10 => x = v.parse().ok(),
                        20 => {
                            if let (Some(px), Ok(py)) = (x.take(), v.parse::<f64>()) {
                                verts.push(([px, py], 0.0));
                            }
                        }
                        42 => {
                            if let (Some(last), Ok(b)) = (verts.last_mut(), v.parse::<f64>()) {
                                last.1 = b;
                            }
                        }
                        _ => {}
                    }
                }
                let closed = num(p, 70).is_some_and(|f| (f as i64) & 1 == 1);
                polyline(&e.layer, &verts, closed, &mut shapes);
            }
            "POLYLINE" => {
                let closed = num(p, 70).is_some_and(|f| (f as i64) & 1 == 1);
                old_poly = Some((e.layer, closed, Vec::new()));
            }
            "VERTEX" => {
                if let (Some((_, _, verts)), Some(at)) = (old_poly.as_mut(), pt(10, 20)) {
                    verts.push((at, num(p, 42).unwrap_or(0.0)));
                }
            }
            "SEQEND" => {
                if let Some((layer, closed, verts)) = old_poly.take() {
                    polyline(&layer, &verts, closed, &mut shapes);
                }
            }
            other => skip(other),
        }
    }
    out.shapes = shapes;
    Ok(out)
}

fn polyline(
    layer: &str,
    verts: &[([f64; 2], f64)],
    closed: bool,
    shapes: &mut Vec<(String, Shape)>,
) {
    let n = verts.len();
    let segments = if closed { n } else { n.saturating_sub(1) };
    for i in 0..segments {
        let (p, bulge) = verts[i];
        let q = verts[(i + 1) % n].0;
        if (p[0] - q[0]).hypot(p[1] - q[1]) < 1e-9 {
            continue;
        }
        let shape = bulge_arc(p, q, bulge).unwrap_or(Shape::Line(p, q));
        shapes.push((layer.to_owned(), shape));
    }
}

/// What `import` made.
#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub lines: usize,
    pub circles: usize,
    pub arcs: usize,
    pub entities: Vec<u64>,
}

/// Put the shapes of a drawing into a sketch, each point multiplied by `scale` (drawing unit to
/// millimetres) and moved by `offset`. Ends that meet are joined, so a closed outline is a closed
/// profile. `layers` keeps only those layers when it is not empty.
pub fn import(
    sketch: &mut Sketch,
    read: &DxfRead,
    scale: f64,
    offset: [f64; 2],
    layers: &[String],
) -> Imported {
    let mut out = Imported::default();
    let at = |p: [f64; 2]| [p[0] * scale + offset[0], p[1] * scale + offset[1]];
    for (layer, shape) in &read.shapes {
        if !layers.is_empty() && !layers.contains(layer) {
            continue;
        }
        match shape {
            Shape::Line(a, b) => {
                let (a, b) = (at(*a), at(*b));
                if (a[0] - b[0]).hypot(a[1] - b[1]) < sf_sketch::TOL {
                    continue;
                }
                out.entities.push(sketch.add_line(a, b, false, true));
                out.lines += 1;
            }
            Shape::Circle(c, r) => {
                out.entities
                    .push(sketch.add_circle(at(*c), r * scale, false));
                out.circles += 1;
            }
            Shape::Arc(c, r, a0, a1) => {
                // the sketch finds the sweep from the two end points, counter-clockwise from the first
                out.entities.push(sketch.add_arc(
                    at(*c),
                    r * scale,
                    a0.to_radians(),
                    a1.to_radians(),
                    false,
                ));
                out.arcs += 1;
            }
        }
    }
    out
}
