#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A point of the skin that would land in a hole (or off the trimmed face) when the body changes
//! size is put at the nearest point of the trimmed face (F14.5a).

mod common;

use common::*;
use serde_json::{Map, Value, json};
use sf_kernel::Shape;
use sf_sculpt::{Brush, Layer, StretchMode, evaluate};
use sf_sculpt_brep::BrepFrame;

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

const HOLE: f64 = 5.0;
const TOP: f64 = 10.0;

/// The top of the plate is 60 wide first (x 0..60, y 0..40, z = 10, hole of radius 5 at
/// (30, 20)); `w` is then changed to `to`. Every skin point of the top face keeps its relative
/// place in the face box (x scaled by to / 60, y and z kept); a point that lands in the hole is
/// expected on the rim, radially out from the new axis (to / 2, 20).
fn run(to: f64, centre: V3) -> (usize, usize) {
    let mut frame = BrepFrame::new(build("60"), 4.0).unwrap();
    let before = bare(&frame);
    // a bump 2 mm from the rim of the hole (`centre` is 7 from the axis), radius 6, 2 deep
    let (radius, depth) = (6.0, 2.0);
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
    assert!(
        frame
            .replace_shape(build(&to.to_string()))
            .unwrap()
            .is_empty()
    );
    let after = evaluate(frame.skin(), &frame, std::slice::from_ref(&layer));
    let bare_after = bare(&frame);
    let axis = [to / 2.0, 20.0];
    let r = to / 60.0;
    let (mut tops, mut pushed, mut lifted_pushed) = (0, 0, 0);
    let mut apex: Option<(f64, V3)> = None;
    for (k, b) in before.iter().enumerate() {
        let on_rim = ((b[0] - 30.0).hypot(b[1] - 20.0) - HOLE).abs() < 1e-6;
        if (b[2] - TOP).abs() > 1e-9 || on_rim {
            continue;
        }
        tops += 1;
        let naive = [b[0] * r, b[1]];
        let d = (naive[0] - axis[0]).hypot(naive[1] - axis[1]);
        let want = if d >= HOLE {
            [naive[0], naive[1], TOP]
        } else {
            pushed += 1;
            let s = HOLE / d;
            [
                axis[0] + (naive[0] - axis[0]) * s,
                axis[1] + (naive[1] - axis[1]) * s,
                TOP,
            ]
        };
        let p = bare_after[k];
        assert!(near(p, want, 1e-6), "{b:?}: {p:?} against {want:?}");
        // on the top face: its plane, inside its outline, outside the hole
        assert!((p[2] - TOP).abs() <= 1e-6);
        assert!(p[0] >= -1e-6 && p[0] <= to + 1e-6 && p[1] >= -1e-6 && p[1] <= 40.0 + 1e-6);
        assert!((p[0] - axis[0]).hypot(p[1] - axis[1]) >= HOLE - 1e-6);
        // the offset along the normal is the one the stroke gave
        let lift = shown[k][2] - b[2];
        assert!(near(after[k], [p[0], p[1], p[2] + lift], 1e-6));
        if lift > 0.0 {
            lifted_pushed += usize::from(d < HOLE);
            if apex.is_none_or(|(l, _)| lift > l) {
                apex = Some((lift, after[k]));
            }
        }
    }
    assert!(tops > 100, "{tops} points on the top face");
    // the bump stays by the hole: its highest point is within the brush radius of the rim
    let (lift, a) = apex.unwrap();
    assert!(lift > 0.5 * depth);
    let from_rim = (a[0] - axis[0]).hypot(a[1] - axis[1]) - HOLE;
    assert!((0.0 - 1e-6..=radius).contains(&from_rim), "{from_rim}");
    (pushed, lifted_pushed)
}

#[test]
fn narrowing_the_plate_puts_the_points_that_would_fall_in_the_hole_on_its_rim() {
    // x is squeezed to two thirds, the hole keeps its size: a few points fall in
    let (pushed, lifted) = run(40.0, [37.0, 20.0, TOP]);
    assert!(pushed >= 3, "{pushed}");
    assert!(lifted >= 1, "some of them are under the bump: {lifted}");
}

#[test]
fn widening_the_plate_leaves_every_top_point_on_the_face_and_out_of_the_hole() {
    // x is stretched by 1.5: the points only move away from the axis, none is pushed. The bump
    // lies along y from the hole, where the stretch of x does not take it away from the rim
    let (pushed, _) = run(90.0, [30.0, 27.0, TOP]);
    assert_eq!(pushed, 0);
}
