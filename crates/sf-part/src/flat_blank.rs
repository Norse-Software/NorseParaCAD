//! The flat blank of a sheet-metal part as a solid, made from what `sheetmetal.flat_pattern`
//! answers: what a drawing's flat view projects and the Unfold window shows.

use serde_json::Value;
use sf_kernel::Shape;

fn pairs(v: &Value, z: f64) -> Vec<[f64; 3]> {
    v.as_array()
        .map(|a| {
            a.iter()
                .filter_map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?, z]))
                .collect()
        })
        .unwrap_or_default()
}

/// Whether a point is inside a closed outline (its x and y).
fn holds(outline: &[[f64; 3]], q: [f64; 3]) -> bool {
    let n = outline.len();
    (0..n)
        .filter(|&i| {
            let (a, b) = (outline[i], outline[(i + 1) % n]);
            (a[1] > q[1]) != (b[1] > q[1])
                && q[0] < a[0] + (q[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0])
        })
        .count()
        % 2
        == 1
}

/// The flat blank of a flat-pattern answer as a plate of the sheet's thickness, its cut-outs as
/// holes (a round one is truly round), lying where the sheet's base lies. A blank the cuts divide
/// comes as its pieces side by side.
pub fn blank_of(flat: &Value) -> Result<Shape, String> {
    let z = flat["z"].as_f64().unwrap_or(0.0);
    let t = flat["sheet"]["thickness"].as_f64().unwrap_or(0.0);
    let mut outlines: Vec<Vec<[f64; 3]>> = flat["outlines"]
        .as_array()
        .map(|l| l.iter().map(|o| pairs(o, z)).collect())
        .unwrap_or_default();
    if outlines.is_empty() {
        outlines.push(pairs(&flat["outline"], z));
    }
    if outlines.iter().any(|o| o.len() < 3) || t.is_nan() || t <= 0.0 {
        return Err("the flat pattern has no outline to draw".to_owned());
    }
    let bad = |e: sf_kernel::KernelError| format!("the flat blank could not be made: {e}");
    let up = [0.0, 0.0, 1.0];
    // each hole as a point of its border and its wire
    let mut holes: Vec<([f64; 3], Shape)> = Vec::new();
    for h in flat["holes"].as_array().into_iter().flatten() {
        let polygon = pairs(&h["polygon"], z);
        let Some(first) = polygon.first().copied().filter(|_| polygon.len() >= 3) else {
            continue;
        };
        let c = &h["circle"];
        let wire = match (
            c["centre"][0].as_f64(),
            c["centre"][1].as_f64(),
            c["diameter"].as_f64(),
        ) {
            (Some(x), Some(y), Some(d)) => sf_kernel::circle_wire([x, y, z], up, d / 2.0),
            _ => sf_kernel::polyline_wire(&polygon, true),
        };
        holes.push((first, wire.map_err(bad)?));
    }
    let mut plates = Vec::new();
    for o in &outlines {
        let border = sf_kernel::polyline_wire(o, true).map_err(bad)?;
        let inner: Vec<&Shape> = holes
            .iter()
            .filter(|(q, _)| outlines.len() == 1 || holds(o, *q))
            .map(|(_, w)| w)
            .collect();
        let face = sf_kernel::planar_face([0.0, 0.0, z], up, &border, &inner).map_err(bad)?;
        plates.push(sf_kernel::extrude(&face, up, t).map_err(bad)?);
    }
    Ok(match plates.as_slice() {
        [one] => one.clone(),
        many => sf_kernel::compound(&many.iter().collect::<Vec<_>>()),
    })
}
