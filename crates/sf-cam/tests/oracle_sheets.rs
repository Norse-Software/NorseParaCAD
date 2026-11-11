#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F9, step 2): which face of a part lies on the sheet, the other side of
//! the sheet, the thickness, and the part flattened into its loops and put on the sheet, against
//! the Python reference.
//!
//! 63 shapes: plain plates, plates with holes, slots and rounded corners, thin, thick and tiny
//! ones, turned and tilted ones, an L, a part with a boss or a step or a pocket (which cannot be
//! cut flat), two plates apart, a cube, a disc, a rod, a ball, a torus, a cone, ten of the
//! kernel's own recipes and every part of the example documents. For each: what detection says
//! (and why not, in words), then for the detected face and up to fourteen flat ones the face
//! opposite, the thickness between, and the flattened loops (key, outer, area, width, box, edges,
//! label) and where they land when placed at eight positions and angles.

mod common;

use common::{first_difference, root};
use serde_json::{Value, json};
use sf_cam::{
    detect_cut_face, flatten, opposite_face, place, placed_bbox, plane_of, thickness_between,
    wire_bbox,
};
use sf_kernel::Shape;

fn fixture() -> Value {
    let path = root().join("oracle/sheets.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/sheets.json"))
        .expect("parse")
}

fn index_of(shape: &Shape, face: &Option<Shape>) -> Value {
    let Some(face) = face else { return Value::Null };
    shape
        .faces()
        .unwrap()
        .iter()
        .position(|f| f.same_as(face))
        .map_or(Value::Null, |i| json!(i))
}

fn bbox_json(b: (f64, f64, f64, f64)) -> Value {
    json!([b.0, b.1, b.2, b.3])
}

const PLACES: [([f64; 2], f64); 8] = [
    ([0.0, 0.0], 0.0),
    ([100.0, 50.0], 0.0),
    ([10.0, 20.0], 90.0),
    ([0.0, 0.0], 37.5),
    ([5.0, -5.0], 180.0),
    ([300.0, 200.0], -45.0),
    ([0.0, 0.0], 360.0),
    ([7.0, 7.0], 1e-13),
];

fn flatten_facts(face: &Shape, thickness: f64) -> Value {
    let profile = match flatten(face, thickness) {
        Ok(p) => p,
        Err(e) => return json!({"error": e.0}),
    };
    let placed: Vec<Value> = PLACES
        .iter()
        .map(|(position, rotation)| {
            json!({"position": position, "rotation": rotation,
                   "bbox": bbox_json(placed_bbox(&profile, *position, *rotation, false)),
                   "loops": profile.loops.iter().map(|l| bbox_json(wire_bbox(&place(&l.wire, *position, *rotation, false).unwrap()))).collect::<Vec<_>>()})
        })
        .collect();
    json!({"thickness": profile.thickness, "width": profile.width, "height": profile.height,
           "loops": profile.loops.iter().map(|l| json!({
               "key": l.key, "outer": l.outer, "area": l.area, "width": l.width, "bbox": bbox_json(l.bbox),
               "edges": l.wire.edges().unwrap().len(), "label": l.label(), "default_side": l.default_side()})).collect::<Vec<_>>(),
           "placed": placed})
}

fn facts(shape: &Shape) -> Value {
    let d = detect_cut_face(shape);
    let detect = json!({"ok": d.ok, "thickness": d.thickness, "normal": d.normal, "reason": d.reason,
                        "face": index_of(shape, &d.face), "opposite": index_of(shape, &d.opposite)});
    let faces = shape.faces().unwrap();
    let planar: Vec<usize> = (0..faces.len())
        .filter(|&i| plane_of(&faces[i]).is_some())
        .collect();
    let mut chosen: Vec<usize> = Vec::new();
    if let Some(i) = detect["face"].as_u64() {
        chosen.push(i as usize);
    }
    chosen.extend(planar.iter().take(14));
    let mut seen: Vec<usize> = Vec::new();
    let mut probe = Vec::new();
    for i in chosen {
        if seen.contains(&i) {
            continue;
        }
        seen.push(i);
        let opposite = opposite_face(shape, &faces[i]);
        let t = thickness_between(&faces[i], opposite.as_ref());
        probe.push(json!({"face": i, "opposite": index_of(shape, &opposite),
                          "thickness_between": t, "flatten": flatten_facts(&faces[i], t)}));
    }
    json!({"detect": detect, "faces": faces.len(), "planar": planar, "probe": probe})
}

/// Holes of the same size came in the order of the last digit of their areas in the old program,
/// which nobody can keep; here they come in the order of their keys. Compare both by key, the
/// loops of every placing alongside.
fn by_key(probe: &mut Value) {
    let flat = &mut probe["flatten"];
    let Some(loops) = flat["loops"].as_array() else {
        return;
    };
    let mut order: Vec<usize> = (0..loops.len()).collect();
    order.sort_by_key(|&i| {
        (
            loops[i]["key"] != "outer",
            loops[i]["key"].as_str().unwrap_or("").to_owned(),
        )
    });
    let pick = |a: &Value| Value::Array(order.iter().map(|&i| a[i].clone()).collect());
    flat["loops"] = pick(&flat["loops"]);
    for place in flat["placed"].as_array_mut().unwrap() {
        place["loops"] = pick(&place["loops"]);
    }
}

#[test]
fn every_part_is_recognised_and_flattened_as_the_python_app_did() {
    sf_kernel::init();
    let fx = fixture();
    let shapes = fx["shapes"].as_object().unwrap();
    assert_eq!(
        shapes.len(),
        63,
        "the fixture changed size: read why before changing this"
    );
    let (mut wrong, mut sheets, mut loops) = (Vec::new(), 0, 0);
    for (name, brep) in shapes {
        let shape = Shape::from_brep(brep.as_str().unwrap()).unwrap();
        let mut got = facts(&shape);
        let mut want = fx["facts"][name].clone();
        got["probe"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .for_each(by_key);
        want["probe"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .for_each(by_key);
        sheets += usize::from(got["detect"]["ok"] == true);
        loops += got["probe"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["flatten"]["loops"].as_array().map_or(0, Vec::len))
            .sum::<usize>();
        if let Some(d) = first_difference(&got, &want, name, 1e-7) {
            wrong.push(d);
        }
    }
    assert!(sheets >= 40, "{sheets} detected as sheet");
    assert!(loops >= 200, "{loops} loops compared");
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(25)].join("\n")
    );
}
