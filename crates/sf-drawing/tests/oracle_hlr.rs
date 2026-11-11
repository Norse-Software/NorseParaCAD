#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F8, step 2): the lines of a view, against the Python reference.
//!
//! 63 shapes seen from four standard directions with hidden lines; 14 of them from three more
//! standard and five oblique directions, with and without hidden lines and tangent edges; the
//! camera for 66 directions; and 78 shapes cut open on a plane (the part behind it, the faces the
//! knife made, and the view of the cut part with those faces as hatch outlines).
//!
//! What the exact algorithm hands back is not in a stable order and an edge may come in pieces,
//! so a view is compared as the set of its straight segments, kind by kind, not as a list: every
//! piece of one lies on the pieces of the other, and the other way round.

mod common;

use std::collections::HashMap;

use common::{compare, first_difference, from_json, root};
use serde_json::{Value, json};
use sf_drawing::hlr::{Camera, camera, cut_behind, cut_faces, project_with, to_paper};
use sf_kernel::Shape;

fn read(name: &str) -> Value {
    serde_json::from_str(&std::fs::read_to_string(root().join("oracle").join(name)).unwrap())
        .unwrap()
}

fn triple(v: &Value) -> [f64; 3] {
    let a = v.as_array().unwrap();
    [
        a[0].as_f64().unwrap(),
        a[1].as_f64().unwrap(),
        a[2].as_f64().unwrap(),
    ]
}

fn shapes() -> HashMap<String, Shape> {
    let sheets = read("sheets.json");
    sheets["shapes"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(n, t)| (n.clone(), Shape::from_brep(t.as_str().unwrap()).unwrap()))
        .collect()
}

#[test]
fn the_camera_looks_where_the_python_app_looked() {
    let fx = read("hlr.json");
    let cases = fx["cameras"].as_array().unwrap();
    assert_eq!(cases.len(), 66);
    for c in cases {
        let f: Camera = camera(triple(&c["dir"]), triple(&c["up"]));
        let at = format!("camera {} {}", c["dir"], c["up"]);
        for (name, got, want) in [
            ("out", f.out, &c["out"]),
            ("x", f.x, &c["x"]),
            ("y", f.y, &c["y"]),
        ] {
            assert_eq!(
                first_difference(&json!(got), want, &format!("{at} {name}"), 1e-9),
                None
            );
        }
        for (p, w) in c["points"]
            .as_array()
            .unwrap()
            .iter()
            .zip(c["paper"].as_array().unwrap())
        {
            let (x, y) = to_paper(triple(p), &f, (0.5, -0.25));
            assert_eq!(first_difference(&json!([x, y]), w, &at, 1e-9), None);
        }
    }
    for (name, d, u) in sf_drawing::hlr::ORIENTATIONS {
        assert_eq!(fx["orientations"][name], json!([d, u]), "{name}");
    }
}

#[test]
fn every_view_is_made_of_the_lines_the_python_app_drew() {
    sf_kernel::init();
    let fx = read("hlr.json");
    let all = shapes();
    let cases = fx["projections"].as_object().unwrap();
    assert_eq!(
        cases.len(),
        487,
        "the fixture changed size: read why before changing this"
    );
    let (mut wrong, mut lines, mut errors) = (Vec::new(), 0, 0);
    for (name, case) in cases {
        let shape = name.rsplit_once('/').and_then(|(n, _)| all.get(n));
        let got = project_with(
            shape,
            triple(&case["dir"]),
            triple(&case["up"]),
            case["hidden"].as_bool().unwrap(),
            case["tangents"].as_bool().unwrap(),
            &[],
            false,
        );
        let want = from_json(case);
        lines += got.lines.len();
        errors += usize::from(!got.error.is_empty());
        if let Some(d) = compare(&got, &want, name) {
            wrong.push(d);
        }
    }
    assert!(
        lines > 5000 && errors == 1,
        "{lines} lines, {errors} errors"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(15)].join("\n")
    );
}

#[test]
fn every_section_is_cut_and_hatched_as_the_python_app_did() {
    sf_kernel::init();
    let fx = read("hlr.json");
    let all = shapes();
    let cases = fx["sections"].as_object().unwrap();
    assert_eq!(
        cases.len(),
        78,
        "the fixture changed size: read why before changing this"
    );
    let (mut wrong, mut hatched) = (Vec::new(), 0);
    for (name, case) in cases {
        let shape = &all[name.rsplitn(3, '/').nth(2).unwrap()];
        let (point, normal) = (triple(&case["point"]), triple(&case["normal"]));
        let Some(cut) = cut_behind(shape, point, normal) else {
            if !case["cut"].is_null() {
                wrong.push(format!("{name}: no cut, want one"));
            }
            continue;
        };
        if case["cut"].is_null() {
            wrong.push(format!("{name}: a cut, want none"));
            continue;
        }
        let p = cut.properties().unwrap();
        let got = json!({"bbox": p.bbox.map(|b| vec![b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]]),
                         "volume": p.volume, "area": p.area});
        if let Some(d) = first_difference(&got, &case["cut"], &format!("{name}.cut"), 1e-5) {
            wrong.push(d);
        }
        let faces = cut_faces(&cut, point, normal, 1e-4);
        let mut got_faces: Vec<(f64, [f64; 3])> = faces
            .iter()
            .map(|f| (f.area().unwrap(), f.centre().unwrap()))
            .collect();
        let mut want_faces: Vec<(f64, [f64; 3])> = case["cut_faces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| (f["area"].as_f64().unwrap(), triple(&f["centre"])))
            .collect();
        for l in [&mut got_faces, &mut want_faces] {
            l.sort_by(|a, b| a.partial_cmp(b).unwrap());
        }
        hatched += got_faces.len();
        if got_faces.len() != want_faces.len()
            || got_faces
                .iter()
                .zip(&want_faces)
                .any(|(a, b)| (a.0 - b.0).abs() > 1e-4 * b.0.max(1.0))
        {
            wrong.push(format!("{name}: cut faces {got_faces:?} vs {want_faces:?}"));
        }
        let view = project_with(
            Some(&cut),
            triple(&case["dir"]),
            triple(&case["up"]),
            true,
            false,
            &faces,
            false,
        );
        if let Some(d) = compare(&view, &from_json(case), name) {
            wrong.push(d);
        }
    }
    assert!(hatched >= 60, "{hatched} cut faces found");
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(15)].join("\n")
    );
}
