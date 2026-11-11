#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The arithmetic of a part pulled apart: the move from where it is assembled to where it is now,
//! and a body carried by it. Worked out here from the matrices, not from the code.

use serde_json::json;
use sf_gui::explodeui::{deltas_of, moved};
use sf_viewport::Body;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

/// A part turned 90 degrees about Z and standing at (10, 0, 0), pulled 30 up.
fn answer() -> serde_json::Value {
    json!({"components": [
        {"name": "post:1", "moved": true,
         "matrix": [[0.0, -1.0, 0.0, 10.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 30.0], [0.0, 0.0, 0.0, 1.0]],
         "assembled": {"position": [10.0, 0.0, 0.0], "rotation": {"axis": [0.0, 0.0, 1.0], "angle_deg": 90.0}}},
        {"name": "plate:1", "moved": false,
         "matrix": [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
         "assembled": {"position": [0.0, 0.0, 0.0], "rotation": {"axis": [0.0, 0.0, 1.0], "angle_deg": 0.0}}}
    ]})
}

#[test]
fn a_part_that_is_turned_and_off_the_origin_moves_by_the_pull_alone() {
    // from M_now = R t' and M_was = R t: M_now M_was^-1 is the shift (t' - t) whatever R is
    let d = deltas_of(&answer());
    assert_eq!(d.len(), 1, "the part that did not move has no move");
    let (name, m) = &d[0];
    assert_eq!(name, "post:1");
    for (i, row) in m.iter().enumerate() {
        for (j, v) in row.iter().enumerate() {
            let want = match (i, j) {
                (0, 0) | (1, 1) | (2, 2) => 1.0,
                (2, 3) => 30.0,
                _ => 0.0,
            };
            assert!(near(*v, want), "[{i}][{j}] is {v}, wanted {want}: {m:?}");
        }
    }
}

#[test]
fn a_part_that_turns_as_it_goes_gets_the_turn_about_its_own_place() {
    // assembled at (10, 0, 0) unturned; now turned 90 about Z there and lifted 5:
    // a point of the part (11, 0, 0) is 1 from the part's origin, which turns to (10, 1, 5)
    let a = json!({"components": [
        {"name": "p", "moved": true,
         "matrix": [[0.0, -1.0, 0.0, 10.0], [1.0, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 5.0]],
         "assembled": {"position": [10.0, 0.0, 0.0], "rotation": {"axis": [0.0, 0.0, 1.0], "angle_deg": 0.0}}}
    ]});
    let (_, m) = &deltas_of(&a)[0];
    let at =
        |p: [f64; 3]| [0, 1, 2].map(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2] + m[i][3]);
    let q = at([11.0, 0.0, 0.0]);
    assert!(
        near(q[0], 10.0) && near(q[1], 1.0) && near(q[2], 5.0),
        "{q:?}"
    );
    let o = at([10.0, 0.0, 0.0]);
    assert!(
        near(o[0], 10.0) && near(o[1], 0.0) && near(o[2], 5.0),
        "{o:?}"
    );
}

#[test]
fn a_body_is_carried_with_its_edges_and_its_normals_only_turned() {
    sf_kernel::init();
    let shape = sf_kernel::box_shape(2.0, 4.0, 6.0, [0.0; 3], false).unwrap();
    let b = Body::from_shape(1, "b", [200, 200, 200], 5, &shape).unwrap();
    // turn 90 about Z, then shift (10, 20, 30)
    let m = [
        [0.0, -1.0, 0.0, 10.0],
        [1.0, 0.0, 0.0, 20.0],
        [0.0, 0.0, 1.0, 30.0],
    ];
    let c = moved(&b, &m, 99);
    assert_eq!(c.revision, 99);
    assert_eq!(c.name, "b");
    let (lo, hi) = c.bounds().unwrap();
    // x in 0..2, y in 0..4 becomes x' = 10 - y in 6..10, y' = 20 + x in 20..22, z' in 30..36
    for (got, want) in [
        (lo[0], 6.0),
        (hi[0], 10.0),
        (lo[1], 20.0),
        (hi[1], 22.0),
        (lo[2], 30.0),
        (hi[2], 36.0),
    ] {
        assert!(near(got, want), "{lo:?} {hi:?}");
    }
    // the same number of faces, nodes and edges, and the original untouched
    assert_eq!(c.faces.len(), b.faces.len());
    assert_eq!(c.edges.len(), b.edges.len());
    assert!(near(b.bounds().unwrap().1[2], 6.0));
    // a normal that pointed along +x points along +y now, and has not been shifted
    let face = b
        .faces
        .iter()
        .position(|f| {
            f.as_ref()
                .is_some_and(|m| m.normals.chunks(3).all(|n| near(n[0], 1.0)))
        })
        .expect("the +x face");
    let n = &c.faces[face].as_ref().unwrap().normals[..3];
    assert!(
        near(n[0], 0.0) && near(n[1], 1.0) && near(n[2], 0.0),
        "{n:?}"
    );
    // an edge end that was at the origin is at the shift
    let first = c
        .edges
        .iter()
        .flatten()
        .any(|p| near(p[0], 10.0) && near(p[1], 20.0) && near(p[2], 30.0));
    assert!(first, "the corner at the origin goes to the shift");
}

#[test]
fn step_text_has_no_float_noise() {
    use sf_gui::explodeui::{StepRow, short_num, step_text};
    assert_eq!(short_num(60.000_000_600_000_01), "60");
    assert_eq!(short_num(12.5), "12.5");
    assert_eq!(short_num(0.1 + 0.2), "0.3");
    assert_eq!(short_num(-0.0001), "0");
    assert_eq!(short_num(1.23456), "1.235");
    let s = StepRow {
        id: 1,
        components: vec!["post:1".into()],
        direction: "z".into(),
        distance: 60.000_000_600_000_01,
        trail: true,
        turns: Some(90.000_000_000_000_01),
    };
    assert_eq!(step_text(&s), "post:1  Up (+Z), 60 mm, turning 90 degrees");
}
