#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The part feature engine builds the body; a parameter changes; the skin follows.

mod common;

use common::*;
use serde_json::{Map, Value, json};
use sf_kernel::Shape;
use sf_sculpt::{Brush, Layer, StretchMode, evaluate, volume};
use sf_sculpt_brep::BrepFrame;
use std::f64::consts::PI;

/// A plate 40 deep and 10 thick, `w` wide (a parameter), with a hole of radius 5 through it,
/// centred along the width.
fn plate_model(w: &str) -> Map<String, Value> {
    let feature = |kind: &str, id: i64, fields: Value| {
        let mut f =
            json!({"id": id, "name": format!("{kind}{id}"), "type": kind, "suppressed": false});
        f.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        f
    };
    let mut m = Map::new();
    m.insert(
        "parameters".into(),
        json!([{"name": "w", "expression": w, "unit": "mm", "comment": ""}]),
    );
    m.insert(
        "features".into(),
        json!([
            feature(
                "primitive",
                1,
                json!({"kind": "box", "a": "w", "b": "40", "c": "10"})
            ),
            feature(
                "primitive",
                2,
                json!({"kind": "cylinder", "a": "5", "b": "10", "origin": ["w / 2", "20", "0"],
                       "operation": "cut"})
            ),
        ]),
    );
    m
}

fn build(w: &str) -> Shape {
    init();
    let built = sf_part::rebuild(&plate_model(w), "");
    assert!(built.errors.is_empty(), "{:?}", built.errors);
    let live: Vec<_> = built.bodies.iter().filter(|b| b.valid()).collect();
    assert_eq!(live.len(), 1);
    live[0].shape.clone()
}

#[test]
fn a_plate_with_a_hole_from_the_part_engine_keeps_its_sculpt_when_the_width_parameter_changes() {
    let narrow = build("60");
    let exact_narrow = narrow.properties().unwrap().volume;
    assert!((exact_narrow - (60.0 * 40.0 * 10.0 - PI * 25.0 * 10.0)).abs() < 1e-6);
    let mut frame = BrepFrame::new(narrow, 4.0).unwrap();
    let before = bare(&frame);

    // a bump on the top, away from the hole: centre (15, 10, 10), radius 6, depth 2
    let (centre, radius, depth) = ([15.0, 10.0, 10.0], 6.0, 2.0);
    let mut layer = Layer::new("bump", StretchMode::AbsoluteDepth);
    layer.stroke(
        frame.skin(),
        &frame,
        Brush {
            centre,
            radius,
            depth,
        },
    );
    let shown = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    let mut lifted = 0;
    for (b, s) in before.iter().zip(&shown) {
        let top = (b[2] - 10.0).abs() < 1e-9;
        let want = if top {
            depth * falloff(dist(*b, centre), radius)
        } else {
            0.0
        };
        assert!(near(*s, [b[0], b[1], b[2] + want], 1e-9));
        lifted += usize::from(want > 0.0);
    }
    assert!(lifted >= 3);

    // the width parameter goes from 60 to 90: the engine rebuilds, the skin follows
    let wide = build("90");
    assert!(
        (wide.properties().unwrap().volume - (90.0 * 40.0 * 10.0 - PI * 25.0 * 10.0)).abs() < 1e-6
    );
    let lost = frame.replace_shape(wide).unwrap();
    assert!(
        lost.is_empty(),
        "every face is found again, also the wall of the hole"
    );
    let after = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    let after_bare = bare(&frame);
    let near_hole = |p: V3| ((p[0] - 30.0).hypot(p[1] - 20.0) - 5.0).abs() < 1e-6;
    for (k, b) in before.iter().enumerate() {
        // the wall of the hole (and its rims, which the wall owns) moves with the hole's
        // centre, from x = 30 to x = 45; every other point stretches with the width
        let moved = if near_hole(*b) {
            [b[0] + 15.0, b[1], b[2]]
        } else {
            [b[0] * 1.5, b[1], b[2]]
        };
        assert!(
            near(after_bare[k], moved, 1e-9),
            "{b:?} -> {:?}",
            after_bare[k]
        );
        // the bump keeps its lift
        let lift = shown[k][2] - b[2];
        assert!(near(after[k], [moved[0], moved[1], moved[2] + lift], 1e-9));
    }
    // the apex is over x = 1.5 * 15 = 22.5 (within a grid cell), still on the top at z = 12
    let apex = after
        .iter()
        .max_by(|a, b| a[2].total_cmp(&b[2]))
        .copied()
        .unwrap();
    assert!((apex[2] - 12.0).abs() < 2.0 && (apex[0] - 22.5).abs() <= 6.0 && apex[2] > 10.0);
    // the skin is still one closed mesh and has the volume of the wider plate, less what the
    // chords of the hole cut off (the hole is a polygon inside its circle, so the plate is
    // a little too big): within the circumference x thickness x sag, sag = res^2 / 8 r
    let t = topology(frame.skin());
    assert!(t.closed);
    let v = volume(&after_bare, &frame.skin().triangles);
    let exact = 90.0 * 40.0 * 10.0 - PI * 25.0 * 10.0;
    let bound = 2.0 * (2.0 * PI * 5.0 * 10.0) * (4.0 * 4.0 / (8.0 * 5.0));
    assert!(
        v >= exact - 1e-6 && v - exact <= bound,
        "{v} against {exact}"
    );
}
