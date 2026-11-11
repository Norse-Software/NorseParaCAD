#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The features measured against formulas, not against the Python app: what an
//! extrusion, a revolve, a hole or a pick of regions must come to whatever the
//! old program did.

mod common;

use std::f64::consts::PI;

use common::{box_is, circle, feature, near, only_body, part, rect, sketch_feature};
use serde_json::{Value, json};
use sf_part::rebuild;

fn build(features: Vec<Value>) -> sf_part::Rebuilt {
    sf_kernel::init();
    rebuild(&part(features), "")
}

fn plate(depth: &str) -> Vec<Value> {
    vec![
        sketch_feature(1, "XY", json!([rect([0.0, 0.0], [60.0, 40.0])])),
        feature("extrude", 2, json!({"sketch_id": 1, "distance": depth})),
    ]
}

#[test]
fn an_extruded_rectangle_has_the_volume_and_box_of_a_prism() {
    let p = only_body(&build(plate("15")));
    assert!(near(p.volume, 60.0 * 40.0 * 15.0), "{}", p.volume);
    let b = p.bbox.unwrap();
    box_is(&b, [0.0, 0.0, 0.0], [60.0, 40.0, 15.0]);
    assert_eq!((p.solids, p.faces), (1, 6));
}

#[test]
fn reversed_and_symmetric_put_the_prism_on_the_right_side_of_the_sketch() {
    let mut f = plate("20");
    f[1]["reversed"] = json!(true);
    let b = only_body(&build(f)).bbox.unwrap();
    box_is(&b, [0.0, 0.0, -20.0], [60.0, 40.0, 0.0]);

    let mut f = plate("20");
    f[1]["extent"] = json!("symmetric");
    let b = only_body(&build(f)).bbox.unwrap();
    box_is(&b, [0.0, 0.0, -10.0], [60.0, 40.0, 10.0]);
}

#[test]
fn a_sketch_on_the_xz_plane_extrudes_along_its_own_normal() {
    // XZ's normal is -Y, so the prism grows towards negative Y
    let f = vec![
        sketch_feature(1, "XZ", json!([rect([0.0, 0.0], [30.0, 20.0])])),
        feature("extrude", 2, json!({"sketch_id": 1, "distance": "12"})),
    ];
    let b = only_body(&build(f)).bbox.unwrap();
    box_is(&b, [0.0, -12.0, 0.0], [30.0, 0.0, 20.0]);
}

#[test]
fn a_tapered_extrusion_has_the_volume_of_its_growing_section() {
    // the section of a rectangle offset outward by s is A + P*s + 4*s^2, and s
    // grows as z*tan(angle), so the volume is the integral of that over the depth
    for angle in [5.0_f64, -3.0] {
        let mut f = plate("20");
        f[1]["taper"] = json!(angle.to_string());
        let t = angle.to_radians().tan();
        let (a, per, d) = (2400.0, 200.0, 20.0);
        let want = a * d + per * t * d * d / 2.0 + 4.0 * t * t * d * d * d / 3.0;
        let got = only_body(&build(f)).volume;
        assert!(near(got, want), "angle {angle}: {got} vs {want}");
    }
}

#[test]
fn a_cut_through_all_takes_a_column_out_whatever_the_side() {
    let mut f = plate("20");
    f.push(sketch_feature(3, "XY", json!([circle([30.0, 20.0], 6.0)])));
    f.push(feature(
        "extrude",
        4,
        json!({"sketch_id": 3, "extent": "through_all", "operation": "cut"}),
    ));
    let p = only_body(&build(f));
    assert!(
        near(p.volume, 2400.0 * 20.0 - PI * 36.0 * 20.0),
        "{}",
        p.volume
    );
}

#[test]
fn holes_remove_what_their_shape_says() {
    let hole = |fields: Value| {
        let mut f = plate("12");
        f.push(sketch_feature(
            3,
            "XY",
            json!([circle([15.0, 20.0], 3.0), circle([45.0, 20.0], 3.0)]),
        ));
        f.push(feature("hole", 4, fields));
        only_body(&build(f)).volume
    };
    let solid = 2400.0 * 12.0;
    let r = 3.0;
    assert!(near(
        hole(json!({"sketch_id": 3, "diameter": "6"})),
        solid - 2.0 * PI * r * r * 12.0
    ));
    assert!(near(
        hole(json!({"sketch_id": 3, "diameter": "6", "through": false, "depth": "5"})),
        solid - 2.0 * PI * r * r * 5.0
    ));
    // a counterbore: the wide recess, and the shaft below it
    let (cb, depth) = (6.0, 4.0);
    assert!(near(
        hole(
            json!({"sketch_id": 3, "diameter": "6", "hole_type": "counterbore",
                    "cb_diameter": "12", "cb_depth": "4"})
        ),
        solid - 2.0 * (PI * cb * cb * depth + PI * r * r * (12.0 - depth))
    ));
    // a 90 degree countersink: a cone whose height is half the width it adds
    let h = (12.0 - 6.0) / 2.0;
    let cone = PI * h / 3.0 * (cb * cb + cb * r + r * r);
    assert!(near(
        hole(
            json!({"sketch_id": 3, "diameter": "6", "hole_type": "countersink",
                    "cb_diameter": "12", "cs_angle": "90"})
        ),
        solid - 2.0 * (cone + PI * r * r * (12.0 - h))
    ));
}

#[test]
fn a_revolve_has_the_volume_of_its_turn() {
    let sk = || sketch_feature(1, "XY", json!([rect([0.0, 5.0], [30.0, 10.0])]));
    let full = PI * (100.0 - 25.0) * 30.0;
    let v = |fields: Value| only_body(&build(vec![sk(), feature("revolve", 2, fields)])).volume;
    assert!(near(v(json!({"sketch_id": 1})), full));
    assert!(near(v(json!({"sketch_id": 1, "angle": "120"})), full / 3.0));
    assert!(near(
        v(json!({"sketch_id": 1, "angle": "120", "both": true})),
        full / 3.0
    ));
    assert!(near(
        v(json!({"sketch_id": 1, "angle": "120", "reversed": true})),
        full / 3.0
    ));
}

#[test]
fn a_revolve_both_ways_is_centred_on_the_sketch_plane() {
    let f = vec![
        sketch_feature(1, "XY", json!([rect([0.0, 5.0], [30.0, 10.0])])),
        feature(
            "revolve",
            2,
            json!({"sketch_id": 1, "angle": "90", "both": true}),
        ),
    ];
    let b = only_body(&build(f)).bbox.unwrap();
    // 45 degrees either side of the XY plane, about the X axis
    let (lo, hi) = (
        -10.0 * 45.0_f64.to_radians().sin(),
        10.0 * 45.0_f64.to_radians().sin(),
    );
    assert!(
        near(b.min[2], lo) && near(b.max[2], hi),
        "{:?} {:?}",
        b.min,
        b.max
    );
}

#[test]
fn a_sketch_on_a_work_plane_sits_at_its_offset_and_angle() {
    let f = vec![
        feature(
            "workplane",
            1,
            json!({"name": "Top", "base": "XY", "offset": "10", "angle": "0", "flip": false}),
        ),
        sketch_feature(2, "Top", json!([rect([0.0, 0.0], [10.0, 10.0])])),
        feature("extrude", 3, json!({"sketch_id": 2, "distance": "5"})),
    ];
    let b = only_body(&build(f)).bbox.unwrap();
    box_is(&b, [0.0, 0.0, 10.0], [10.0, 10.0, 15.0]);

    // flipped, and tilted 90 degrees about the plane's X axis: stands up
    let f = vec![
        feature(
            "workplane",
            1,
            json!({"name": "Wall", "base": "XY", "offset": "7", "angle": "90", "flip": true}),
        ),
        sketch_feature(2, "Wall", json!([rect([0.0, 0.0], [10.0, 10.0])])),
        feature("extrude", 3, json!({"sketch_id": 2, "distance": "5"})),
    ];
    let p = only_body(&build(f));
    assert!(near(p.volume, 500.0));
    // flipped, the plane sits at z = -7; turned 90 degrees its normal is -Y and
    // its Y axis is world Z, so the square stands at z -7..3 and grows to y -5
    box_is(&p.bbox.unwrap(), [0.0, -5.0, -7.0], [10.0, 0.0, 3.0]);
}

#[test]
fn picking_regions_extrudes_only_those() {
    let ring = sketch_feature(
        1,
        "XY",
        json!([rect([0.0, 0.0], [60.0, 40.0]), circle([30.0, 20.0], 8.0)]),
    );
    let area = |picks: Value| {
        let f = vec![
            ring.clone(),
            feature(
                "extrude",
                2,
                json!({"sketch_id": 1, "distance": "10", "profiles": picks}),
            ),
        ];
        only_body(&build(f)).volume / 10.0
    };
    // a point in the disc, a point in the plate outside it, and the whole sketch
    assert!(near(area(json!([[1, 30.0, 20.0]])), PI * 64.0));
    assert!(near(area(json!([[1, 3.0, 3.0]])), 2400.0 - PI * 64.0));
    assert!(near(area(json!([[1, 30.0, 20.0], [1, 3.0, 3.0]])), 2400.0));
    assert!(
        near(area(json!([])), 2400.0 - PI * 64.0),
        "the whole sketch keeps its hole"
    );
}

#[test]
fn a_pick_that_has_moved_finds_the_nearest_region() {
    let ring = sketch_feature(
        1,
        "XY",
        json!([rect([0.0, 0.0], [60.0, 40.0]), circle([30.0, 20.0], 8.0)]),
    );
    // nowhere near either region, but nearer the disc's centre than the plate's
    // identity point
    let f = vec![
        ring,
        feature(
            "extrude",
            2,
            json!({"sketch_id": 1, "distance": "10", "profiles": [[1, 31.0, 21.0]]}),
        ),
    ];
    assert!(near(only_body(&build(f)).volume, PI * 64.0 * 10.0));
}

#[test]
fn bodies_combine_by_operation() {
    let boxed = |id, op: &str, origin: [&str; 3]| {
        feature(
            "primitive",
            id,
            json!({"kind": "box", "a": "10", "b": "10", "c": "10", "operation": op, "origin": origin}),
        )
    };
    let join = build(vec![
        boxed(1, "join", ["0", "0", "0"]),
        boxed(2, "join", ["5", "0", "0"]),
    ]);
    assert!(near(only_body(&join).volume, 1500.0));
    let cut = build(vec![
        boxed(1, "join", ["0", "0", "0"]),
        boxed(2, "cut", ["5", "0", "0"]),
    ]);
    assert!(near(only_body(&cut).volume, 500.0));
    let common = build(vec![
        boxed(1, "join", ["0", "0", "0"]),
        boxed(2, "intersect", ["5", "0", "0"]),
    ]);
    assert!(near(only_body(&common).volume, 500.0));
    let two = build(vec![
        boxed(1, "join", ["0", "0", "0"]),
        boxed(2, "new", ["30", "0", "0"]),
    ]);
    let names: Vec<_> = two.bodies.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(names, ["Solid1", "Solid2"]);
}

#[test]
fn a_cut_aimed_at_the_second_body_is_taken_out_of_it() {
    let f = vec![
        feature(
            "primitive",
            1,
            json!({"kind": "box", "a": "10", "b": "10", "c": "10"}),
        ),
        feature(
            "primitive",
            2,
            json!({"kind": "box", "a": "10", "b": "10", "c": "10", "operation": "new", "origin": ["30", "0", "0"]}),
        ),
        feature(
            "primitive",
            3,
            json!({"kind": "cylinder", "a": "2", "b": "30", "operation": "cut", "origin": ["35", "5", "-5"]}),
        ),
    ];
    let built = build(f);
    let vols: Vec<f64> = built
        .bodies
        .iter()
        .map(|b| b.shape.properties().unwrap().volume)
        .collect();
    assert!(near(vols[0], 1000.0), "first body untouched: {}", vols[0]);
    assert!(near(vols[1], 1000.0 - PI * 4.0 * 10.0), "{}", vols[1]);
}

#[test]
fn suppressing_and_rolling_back_leave_features_unbuilt() {
    let mut f = plate("20");
    f.push(feature(
        "primitive",
        3,
        json!({"kind": "sphere", "a": "5", "operation": "new"}),
    ));
    let mut model = part(f.clone());
    model.insert("rollback".into(), json!(2));
    sf_kernel::init();
    assert_eq!(rebuild(&model, "").bodies.len(), 1);
    model.insert("rollback".into(), json!(1));
    assert!(
        rebuild(&model, "").bodies.is_empty(),
        "only the sketch is built"
    );

    f[1]["suppressed"] = json!(true);
    let built = build(f);
    assert_eq!(built.bodies.len(), 1, "the sphere alone");
    assert!(built.errors.is_empty());
}

#[test]
fn a_failing_feature_is_reported_and_the_next_is_still_built() {
    let mut f = plate("0");
    f.push(feature("primitive", 3, json!({"kind": "box"})));
    let built = build(f);
    assert_eq!(
        built.errors,
        [(2, "extrude2: distance must be positive".to_owned())]
    );
    assert_eq!(built.bodies.len(), 1);
}

#[test]
fn code_from_the_old_program_says_it_is_python_and_unknown_features_are_dropped() {
    let f = vec![
        feature("primitive", 1, json!({"kind": "box"})),
        feature("code", 2, json!({})),
        feature("telepathy", 3, json!({})),
        feature(
            "primitive",
            4,
            json!({"kind": "sphere", "a": "3", "operation": "new"}),
        ),
    ];
    let built = build(f);
    assert_eq!(built.errors.len(), 1);
    assert_eq!(built.errors[0].0, 2);
    // (a code feature used to be one this version could not build yet; now it is built by a
    // script host when there is one, and what the old program wrote is Python and is not run)
    assert!(
        built.errors[0]
            .1
            .contains("code written in Python, which Norse ParaCAD does not run"),
        "{}",
        built.errors[0].1
    );
    assert_eq!(built.bodies.len(), 2);
}

#[test]
fn a_bad_parameter_is_reported_with_the_feature_errors() {
    let mut model = part(vec![feature(
        "primitive",
        1,
        json!({"kind": "box", "a": "w"}),
    )]);
    model.insert(
        "parameters".into(),
        json!([{"name": "w", "expression": "10 +", "unit": "mm", "comment": ""}]),
    );
    sf_kernel::init();
    let built = rebuild(&model, "");
    assert!(
        built
            .errors
            .iter()
            .any(|(id, m)| *id == -1 && m.starts_with("parameter w:")),
        "{:?}",
        built.errors
    );
}

fn path_along_z(id: i64, length: f64) -> Value {
    sketch_feature(
        id,
        "XZ",
        json!([{"op": "line", "p1": [0.0, 0.0], "p2": [0.0, length]}]),
    )
}

#[test]
fn a_sweep_along_a_line_is_a_prism() {
    let sweep = |profile: Value| {
        let f = vec![
            profile,
            path_along_z(2, 40.0),
            feature("sweep", 3, json!({"sketch_id": 1, "path_id": 2})),
        ];
        only_body(&build(f))
    };
    let disc = sweep(sketch_feature(1, "XY", json!([circle([0.0, 0.0], 5.0)])));
    assert!(near(disc.volume, PI * 25.0 * 40.0), "{}", disc.volume);
    let square = sweep(sketch_feature(
        1,
        "XY",
        json!([rect([-5.0, -5.0], [5.0, 5.0])]),
    ));
    assert!(near(square.volume, 100.0 * 40.0), "{}", square.volume);
    box_is(&square.bbox.unwrap(), [-5.0, -5.0, 0.0], [5.0, 5.0, 40.0]);
}

#[test]
fn a_sweep_round_a_square_bend_has_the_volume_of_section_times_path() {
    // mitered corner: the section area times the length of the path
    let f = vec![
        sketch_feature(1, "XY", json!([rect([-5.0, -5.0], [5.0, 5.0])])),
        sketch_feature(
            2,
            "XZ",
            json!([
                {"op": "line", "p1": [0.0, 0.0], "p2": [0.0, 30.0]},
                {"op": "line", "p1": [0.0, 30.0], "p2": [30.0, 30.0]},
            ]),
        ),
        feature("sweep", 3, json!({"sketch_id": 1, "path_id": 2})),
    ];
    assert!(near(only_body(&build(f)).volume, 100.0 * 60.0));
}

#[test]
fn a_sweep_whose_path_is_the_profiles_own_sketch_is_refused() {
    let mixed = sketch_feature(
        1,
        "XY",
        json!([circle([0.0, 0.0], 5.0), {"op": "line", "p1": [10.0, 10.0], "p2": [10.0, 40.0]}]),
    );
    let f = vec![
        mixed,
        feature(
            "sweep",
            2,
            json!({"sketch_id": 1, "path_id": 1, "profiles": [[1, 0.0, 0.0]]}),
        ),
    ];
    let built = build(f);
    assert_eq!(
        built.errors,
        [(
            2,
            "sweep2: the path must be a different sketch from the profile".to_owned()
        )]
    );
}

fn loft_part(lower: Value, upper: Value, extra: Value) -> Vec<Value> {
    vec![
        sketch_feature(1, "XY", lower),
        feature(
            "workplane",
            2,
            json!({"name": "Top", "base": "XY", "offset": "20", "angle": "0", "flip": false}),
        ),
        sketch_feature(3, "Top", upper),
        feature("loft", 4, {
            let mut o = json!({"sections": [1, 3]});
            o.as_object_mut()
                .unwrap()
                .extend(extra.as_object().unwrap().clone());
            o
        }),
    ]
}

#[test]
fn a_loft_between_squares_is_a_frustum_and_between_equal_ones_a_prism() {
    let sq = |h: f64| json!([rect([-h, -h], [h, h])]);
    // frustum: h/3 * (A1 + A2 + sqrt(A1*A2)) with sides 20 and 10 over 20
    let frustum = 20.0 / 3.0 * (400.0 + 100.0 + 200.0);
    let p = only_body(&build(loft_part(sq(10.0), sq(5.0), json!({}))));
    assert!(near(p.volume, frustum), "{}", p.volume);
    assert_eq!(p.faces, 6);
    let p = only_body(&build(loft_part(
        sq(10.0),
        sq(10.0),
        json!({"ruled": true}),
    )));
    assert!(near(p.volume, 400.0 * 20.0));
}

#[test]
fn a_loft_leaves_a_solid_unless_told_otherwise() {
    let sq = |h: f64| json!([rect([-h, -h], [h, h])]);
    // "closed" missing from the file means a solid
    let mut f = loft_part(sq(10.0), sq(5.0), json!({}));
    assert!(f[3].as_object_mut().unwrap().remove("closed").is_none());
    assert_eq!(only_body(&build(f)).solids, 1);
    let open = build(loft_part(sq(10.0), sq(5.0), json!({"closed": false})));
    assert_eq!(
        open.bodies[0].shape.properties().unwrap().solids,
        0,
        "a skin, not a solid"
    );
}

#[test]
fn a_loft_needs_two_sections_that_exist_and_are_closed() {
    let sq = json!([rect([-5.0, -5.0], [5.0, 5.0])]);
    let f = vec![
        sketch_feature(1, "XY", sq.clone()),
        feature("loft", 2, json!({"sections": [1]})),
    ];
    assert_eq!(
        build(f).errors,
        [(2, "loft2: pick at least two sections".to_owned())]
    );
    let f = vec![
        sketch_feature(1, "XY", sq),
        feature("loft", 2, json!({"sections": [1, 9]})),
    ];
    assert_eq!(
        build(f).errors,
        [(2, "loft2: one of its sections is missing".to_owned())]
    );
}

#[test]
fn a_loft_is_smooth_unless_ruled_is_set() {
    let sq = |h: f64| json!([rect([-h, -h], [h, h])]);
    let three = |extra: Value| {
        let mut loft = json!({"sections": [1, 3, 5]});
        loft.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        vec![
            sketch_feature(1, "XY", sq(10.0)),
            feature(
                "workplane",
                2,
                json!({"name": "Mid", "base": "XY", "offset": "20", "angle": "0", "flip": false}),
            ),
            sketch_feature(3, "Mid", sq(5.0)),
            feature(
                "workplane",
                4,
                json!({"name": "End", "base": "XY", "offset": "40", "angle": "0", "flip": false}),
            ),
            sketch_feature(5, "End", sq(10.0)),
            feature("loft", 6, loft),
        ]
    };
    // ruled: two straight-sided frusta, 20 -> 10 and 10 -> 20, each over 20
    let ruled = 2.0 * 20.0 / 3.0 * (400.0 + 100.0 + 200.0);
    let got = only_body(&build(three(json!({"ruled": true})))).volume;
    assert!(near(got, ruled), "{got} vs {ruled}");
    // left out, the sides curve through the middle section, which is a different solid
    let smooth = only_body(&build(three(json!({})))).volume;
    assert!(
        (smooth - ruled).abs() > 0.01 * ruled,
        "smooth {smooth} is not different from ruled {ruled}"
    );
}

fn unit_box(id: i64, origin: [&str; 3]) -> Value {
    feature(
        "primitive",
        id,
        json!({"kind": "box", "a": "40", "b": "20", "c": "10", "origin": origin}),
    )
}

#[test]
fn move_turns_about_x_then_y_then_z_and_then_shifts() {
    let moved = |fields: Value| {
        let f = vec![unit_box(1, ["0", "0", "0"]), feature("move", 2, fields)];
        only_body(&build(f))
    };
    let p = moved(json!({"dx": "10", "dy": "-5", "dz": "2"}));
    assert!(near(p.volume, 8000.0));
    box_is(&p.bbox.unwrap(), [10.0, -5.0, 2.0], [50.0, 15.0, 12.0]);
    // 90 about X puts the box at y -10..0, z 0..20; then 90 about Z at x 0..10, y 0..40
    box_is(
        &moved(json!({"rx": "90", "rz": "90"})).bbox.unwrap(),
        [0.0, 0.0, 0.0],
        [10.0, 40.0, 20.0],
    );
    // the turn comes before the shift
    box_is(
        &moved(json!({"rz": "90", "dx": "100"})).bbox.unwrap(),
        [80.0, 0.0, 0.0],
        [100.0, 40.0, 10.0],
    );
}

#[test]
fn moving_a_part_of_several_bodies_leaves_one_body() {
    let f = vec![
        unit_box(1, ["0", "0", "0"]),
        feature(
            "primitive",
            2,
            json!({"kind": "box", "a": "5", "b": "5", "c": "5", "operation": "new", "origin": ["100", "0", "0"]}),
        ),
        feature("move", 3, json!({"dx": "10"})),
    ];
    let built = build(f);
    assert_eq!(built.bodies.len(), 1);
    assert_eq!(built.bodies[0].name, "Solid1");
    assert_eq!(built.bodies[0].shape.properties().unwrap().solids, 2);
}

#[test]
fn mirroring_a_body_copies_it_across_the_plane() {
    let mirrored = |origin: [&str; 3], plane: &str| {
        let f = vec![
            unit_box(1, origin),
            feature(
                "mirror",
                2,
                json!({"plane": plane, "scope": "body", "parents": []}),
            ),
        ];
        only_body(&build(f))
    };
    let p = mirrored(["0", "0", "3"], "XY");
    assert!(near(p.volume, 16000.0) && p.solids == 2);
    box_is(&p.bbox.unwrap(), [0.0, 0.0, -13.0], [40.0, 20.0, 13.0]);
    // a body that straddles the plane joins its own reflection into one solid
    let p = mirrored(["-20", "0", "0"], "YZ");
    assert!(near(p.volume, 8000.0) && p.solids == 1);
}

#[test]
fn mirroring_features_copies_what_they_added_and_what_they_took_away() {
    let base = unit_box(1, ["0", "0", "0"]);
    let middle = feature(
        "workplane",
        3,
        json!({"name": "Mid", "base": "YZ", "offset": "20", "angle": "0", "flip": false}),
    );
    let mirror = |parents: Value| {
        feature(
            "mirror",
            4,
            json!({"plane": "Mid", "scope": "features", "parents": parents}),
        )
    };
    let cyl = |op: &str, origin: [&str; 3], h: &str| {
        feature(
            "primitive",
            2,
            json!({"kind": "cylinder", "a": "4", "b": h, "operation": op, "origin": origin}),
        )
    };
    let boss = build(vec![
        base.clone(),
        cyl("join", ["8", "10", "10"], "15"),
        middle.clone(),
        mirror(json!([2])),
    ]);
    assert!(near(
        only_body(&boss).volume,
        8000.0 + 2.0 * PI * 16.0 * 15.0
    ));
    let pocket = build(vec![
        base.clone(),
        cyl("cut", ["8", "10", "-5"], "30"),
        middle.clone(),
        mirror(json!([2])),
    ]);
    assert!(near(
        only_body(&pocket).volume,
        8000.0 - 2.0 * PI * 16.0 * 10.0
    ));
    // a body made "new" is joined when mirrored
    let new = build(vec![
        base.clone(),
        cyl("new", ["8", "10", "10"], "15"),
        middle.clone(),
        mirror(json!([2])),
    ]);
    assert_eq!(new.bodies.len(), 1, "joined into the one body");
    // a feature id that has no tool is skipped; none at all is an error
    let some = build(vec![
        base.clone(),
        cyl("join", ["8", "10", "10"], "15"),
        middle.clone(),
        mirror(json!([9, 2])),
    ]);
    assert!(near(
        only_body(&some).volume,
        8000.0 + 2.0 * PI * 16.0 * 15.0
    ));
    let none = build(vec![base, middle, mirror(json!([9]))]);
    assert_eq!(
        none.errors,
        [(4, "mirror4: no source features to mirror".to_owned())]
    );
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-part-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn an_import_reads_the_file_beside_the_part_whatever_its_extension_case() {
    sf_kernel::init();
    let dir = scratch("import");
    let shape = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    sf_kernel::io::write_step(&shape, &dir.join("part.step")).unwrap();
    std::fs::copy(dir.join("part.step"), dir.join("SHOUT.STEP")).unwrap();
    std::fs::create_dir(dir.join("sub")).unwrap();

    let import = |path: &str| {
        let f = part(vec![feature("import", 1, json!({"path": path}))]);
        rebuild(&f, dir.to_str().unwrap())
    };
    for path in [
        "part.step",
        "SHOUT.STEP",
        "./sub/../part.step",
        "sub/../part.step",
    ] {
        let p = only_body(&import(path));
        assert!(near(p.volume, 6000.0), "{path}: {}", p.volume);
    }
    // an absolute path does not depend on where the part is saved
    let abs = dir.join("part.step");
    let f = part(vec![feature(
        "import",
        1,
        json!({"path": abs.to_str().unwrap()}),
    )]);
    assert!(near(only_body(&rebuild(&f, "/nowhere")).volume, 6000.0));
    // a relative path with no folder to be relative to is read from where it is
    std::env::set_current_dir(&dir).unwrap();
    assert!(near(
        only_body(&rebuild(
            &part(vec![feature("import", 1, json!({"path": "part.step"}))]),
            ""
        ))
        .volume,
        6000.0
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_imported_body_takes_part_in_the_next_features() {
    sf_kernel::init();
    let dir = scratch("import-cut");
    let shape = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    sf_kernel::io::write_brep(&shape, &dir.join("b.brep")).unwrap();
    let f = part(vec![
        feature("import", 1, json!({"path": "b.brep"})),
        feature(
            "primitive",
            2,
            json!({"kind": "cylinder", "a": "2", "b": "40", "operation": "cut", "origin": ["5", "10", "-5"]}),
        ),
    ]);
    let p = only_body(&rebuild(&f, dir.to_str().unwrap()));
    assert!(near(p.volume, 6000.0 - PI * 4.0 * 30.0), "{}", p.volume);
    let _ = std::fs::remove_dir_all(&dir);
}

fn slab_with(extra: Vec<Value>) -> Vec<Value> {
    let mut f = vec![feature(
        "primitive",
        1,
        json!({"kind": "box", "a": "100", "b": "60", "c": "10"}),
    )];
    f.extend(extra);
    f
}

fn peg(op: &str) -> Value {
    feature(
        "primitive",
        2,
        json!({"kind": "cylinder", "a": "4", "b": "10", "operation": op, "origin": ["10", "10", "10"]}),
    )
}

#[test]
fn a_rectangular_pattern_makes_count_times_count_copies_of_the_feature() {
    let peg_volume = PI * 16.0 * 10.0;
    let volume = |fields: Value| {
        let mut p = json!({"parents": [2]});
        p.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        only_body(&build(slab_with(vec![
            peg("join"),
            feature("pattern", 3, p),
        ])))
        .volume
    };
    let slab = 60000.0;
    assert!(near(
        volume(json!({"count1": "4", "spacing1": "22"})),
        slab + 4.0 * peg_volume
    ));
    assert!(near(
        volume(json!({"count1": "3", "spacing1": "25", "count2": "2", "spacing2": "30"})),
        slab + 6.0 * peg_volume
    ));
    // the copies are where the spacing puts them: three pegs along X
    let mut f = slab_with(vec![
        peg("join"),
        feature(
            "pattern",
            3,
            json!({"parents": [2], "count1": "3", "spacing1": "30"}),
        ),
    ]);
    let b = only_body(&build(std::mem::take(&mut f))).bbox.unwrap();
    assert!(near(b.max[2], 20.0));
    // counts are rounded to whole numbers, halves to the even one, as the old program did
    assert!(near(
        volume(json!({"count1": "2.5"})),
        slab + 2.0 * peg_volume
    ));
    assert!(near(
        volume(json!({"count1": "3.5"})),
        slab + 4.0 * peg_volume
    ));
    assert!(near(volume(json!({"count1": "0"})), slab + peg_volume));
}

#[test]
fn a_pattern_of_holes_cuts_every_copy_and_one_of_pegs_keeps_them_apart() {
    let holes = slab_with(vec![
        feature(
            "primitive",
            2,
            json!({"kind": "cylinder", "a": "3", "b": "30", "operation": "cut", "origin": ["10", "10", "-10"]}),
        ),
        feature(
            "pattern",
            3,
            json!({"parents": [2], "count1": "4", "spacing1": "20", "count2": "2", "spacing2": "30"}),
        ),
    ]);
    assert!(near(
        only_body(&build(holes)).volume,
        60000.0 - 8.0 * PI * 9.0 * 10.0
    ));
}

#[test]
fn a_circular_pattern_turns_the_feature_about_the_axis_through_the_origin() {
    let disc = feature(
        "primitive",
        1,
        json!({"kind": "cylinder", "a": "40", "b": "10"}),
    );
    let hole = feature(
        "primitive",
        2,
        json!({"kind": "cylinder", "a": "3", "b": "20", "operation": "cut", "origin": ["25", "0", "-5"]}),
    );
    let pat = |fields: Value| {
        let mut p = json!({"parents": [2], "mode": "circular"});
        p.as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        only_body(&build(vec![
            disc.clone(),
            hole.clone(),
            feature("pattern", 3, p),
        ]))
        .volume
    };
    let (plate, bore) = (PI * 1600.0 * 10.0, PI * 9.0 * 10.0);
    assert!(near(pat(json!({"count1": "6"})), plate - 6.0 * bore));
    // part of a turn: n copies spread over the angle, the last one at the end of it
    assert!(near(
        pat(json!({"count1": "4", "full_circle": false, "angle": "90"})),
        plate - 4.0 * bore
    ));
    assert!(near(pat(json!({"count1": "1"})), plate - bore));
}

#[test]
fn a_pattern_needs_a_body_and_at_least_one_source() {
    let none = build(slab_with(vec![feature(
        "pattern",
        2,
        json!({"parents": [9]}),
    )]));
    assert_eq!(
        none.errors,
        [(
            2,
            "pattern2: select one or more features to pattern".to_owned()
        )]
    );
    let nobody = build(vec![feature("pattern", 1, json!({"parents": [2]}))]);
    assert_eq!(
        nobody.errors,
        [(1, "pattern1 needs an existing body".to_owned())]
    );
}
