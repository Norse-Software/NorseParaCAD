#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tests that need no reference: the solver gives answers that can be checked
//! with a ruler, survives nonsense input, and the data survives being written.

use std::sync::mpsc;
use std::time::Duration;

use serde_json::{Value, json};
use sf_sketch::{Plane, Sketch, SketchError, SolveOptions};

fn sketch() -> Sketch {
    Sketch::new(Plane::xy(), "Sketch")
}

fn solve(s: &mut Sketch) -> bool {
    s.solve(&SolveOptions::default())
}

fn dist(s: &Sketch, a: u64, b: u64) -> f64 {
    let (p, q) = (&s.points[&a], &s.points[&b]);
    (p.x - q.x).hypot(p.y - q.y)
}

/// Run something on another thread and fail if it does not finish: a solver that
/// hangs on bad input must be a red test, not a stuck run.
fn within<T: Send + 'static>(seconds: u64, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.recv_timeout(Duration::from_secs(seconds))
        .unwrap_or_else(|_| panic!("did not finish in {seconds} s"))
}

// ------------------------------------------------------------ right answers

#[test]
fn three_distances_make_a_three_four_five_triangle() {
    let mut s = sketch();
    let a = s.add_line([0.0, 0.0], [2.8, 0.2], false, false);
    let b = s.add_line([2.8, 0.2], [0.5, 3.1], false, true);
    let c = s.add_line([0.5, 3.1], [0.0, 0.0], false, true);
    let corner = |s: &Sketch, line: u64, i: usize| s.entities[&line].points[i];
    let (p0, p1, p2) = (corner(&s, a, 0), corner(&s, a, 1), corner(&s, b, 1));
    assert_eq!(corner(&s, c, 0), p2, "the lines share their corners");
    s.add_constraint("distance", &[p0, p1], &[], 4.0, "")
        .unwrap();
    s.add_constraint("distance", &[p1, p2], &[], 5.0, "")
        .unwrap();
    s.add_constraint("distance", &[p2, p0], &[], 3.0, "")
        .unwrap();
    assert!(solve(&mut s));
    assert!(
        (dist(&s, p0, p1) - 4.0).abs() < 1e-9
            && (dist(&s, p1, p2) - 5.0).abs() < 1e-9
            && (dist(&s, p2, p0) - 3.0).abs() < 1e-9
    );
    // 3 + 4 + 5 closes a right angle at p0
    let (x1, y1) = (
        s.points[&p1].x - s.points[&p0].x,
        s.points[&p1].y - s.points[&p0].y,
    );
    let (x2, y2) = (
        s.points[&p2].x - s.points[&p0].x,
        s.points[&p2].y - s.points[&p0].y,
    );
    assert!(
        (x1 * x2 + y1 * y2).abs() < 1e-7,
        "the angle at the corner is not square"
    );
    // the triangle is rigid except for where it sits: 6 coordinates, 3 constraints
    assert_eq!(s.dof, 3, "{}", s.solve_message);
}

#[test]
fn a_line_tangent_to_a_circle_ends_a_radius_away() {
    let mut s = sketch();
    let c = s.add_circle([0.0, 0.0], 10.0, false);
    let l = s.add_line([-20.0, 14.0], [20.0, 15.0], false, true);
    s.add_constraint("tangent", &[], &[c, l], 0.0, "").unwrap();
    assert!(solve(&mut s));
    let e = &s.entities[&l];
    let (a, b) = (&s.points[&e.points[0]], &s.points[&e.points[1]]);
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let centre = &s.points[&s.entities[&c].points[0]];
    let d = ((centre.x - a.x) * dy - (centre.y - a.y) * dx).abs() / dx.hypot(dy);
    assert!(
        (d - s.entities[&c].radius).abs() < 1e-9,
        "{d} from the centre, radius {}",
        s.entities[&c].radius
    );
}

#[test]
fn a_dimensioned_rectangle_is_fully_constrained_and_exact() {
    let mut s = sketch();
    let o = s.ensure_origin_point();
    let r = s.add_rectangle([1.0, 2.0], [38.0, 27.0], false);
    let corner = |s: &Sketch, line: u64, i: usize| s.entities[&line].points[i];
    let (a, b, c) = (
        corner(&s, r[0], 0),
        corner(&s, r[0], 1),
        corner(&s, r[1], 1),
    );
    s.add_constraint("coincident", &[o, a], &[], 0.0, "")
        .unwrap();
    s.add_constraint("distance", &[a, b], &[], 40.0, "")
        .unwrap();
    s.add_constraint("distance", &[b, c], &[], 25.0, "")
        .unwrap();
    assert!(solve(&mut s));
    assert_eq!(s.dof, 0);
    assert_eq!(s.solve_message, "fully constrained");
    let (pc, pa) = (&s.points[&c], &s.points[&a]);
    assert!(
        (pc.x - 40.0).abs() < 1e-9
            && (pc.y - 25.0).abs() < 1e-9
            && pa.x.abs() < 1e-9
            && pa.y.abs() < 1e-9,
        "{pc:?}"
    );
    assert!(s.entities.keys().all(|id| s.entity_constrained(*id)));
}

#[test]
fn solving_a_solved_sketch_changes_nothing() {
    let mut s = sketch();
    let o = s.ensure_origin_point();
    let r = s.add_rectangle([1.0, 2.0], [38.0, 27.0], false);
    let a = s.entities[&r[0]].points[0];
    s.add_constraint("coincident", &[o, a], &[], 0.0, "")
        .unwrap();
    assert!(solve(&mut s));
    let before: Vec<(f64, f64)> = s.points.values().map(|p| (p.x, p.y)).collect();
    let dof = s.dof;
    assert!(solve(&mut s));
    let after: Vec<(f64, f64)> = s.points.values().map(|p| (p.x, p.y)).collect();
    assert_eq!(s.dof, dof);
    for (b, a) in before.iter().zip(&after) {
        assert!((b.0 - a.0).abs() < 1e-9 && (b.1 - a.1).abs() < 1e-9);
    }
}

#[test]
fn a_dimension_may_use_a_parameter_and_another_dimension() {
    let mut s = sketch();
    let l = s.add_line([0.0, 0.0], [10.0, 0.0], false, true);
    let m = s.add_line([0.0, 0.0], [0.0, 5.0], false, true);
    let (la, lb) = (s.entities[&l].points[0], s.entities[&l].points[1]);
    let (ma, mb) = (s.entities[&m].points[0], s.entities[&m].points[1]);
    s.add_constraint("distance", &[la, lb], &[], 0.0, "width / 2 + 5")
        .unwrap();
    s.add_constraint("distance", &[ma, mb], &[], 0.0, "d1 / 4")
        .unwrap();
    let mut options = SolveOptions::default();
    options.scope.insert("width".to_owned(), 30.0);
    assert!(s.solve(&options));
    assert!(
        (dist(&s, la, lb) - 20.0).abs() < 1e-9,
        "{}",
        dist(&s, la, lb)
    );
    assert!((dist(&s, ma, mb) - 5.0).abs() < 1e-9);
    assert!(
        (s.dimension("d2").unwrap().value - 5.0).abs() < 1e-12,
        "the resolved value is kept on the dimension"
    );
}

#[test]
fn contradictory_dimensions_are_named_and_the_solve_says_so() {
    let mut s = sketch();
    let l = s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
    let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
    let first = s
        .add_constraint("distance", &[a, b], &[], 10.0, "")
        .unwrap();
    let second = s
        .add_constraint("distance", &[a, b], &[], 12.0, "")
        .unwrap();
    assert!(!solve(&mut s));
    assert_eq!(s.solve_message, "over-constrained or inconsistent");
    assert_eq!(s.conflicting, vec![first, second]);
}

// ---------------------------------------------------------- nonsense input

#[test]
fn nonsense_input_never_hangs_or_panics() {
    // a zero-length line to measure a distance from, coordinates that are not
    // numbers, enormous numbers, and constraints that name nothing
    type Case = (&'static str, fn() -> Sketch);
    let cases: Vec<Case> = vec![
        ("zero-length line", || {
            let mut s = sketch();
            let a = s.add_point(0.0, 0.0, false);
            let b = s.add_point(3.0, 3.0, false);
            let c = s.add_point(3.0, 3.0, false);
            s.add_constraint("distance_pl", &[a, b, c], &[], 5.0, "")
                .unwrap();
            s
        }),
        ("a point at NaN", || {
            let mut s = sketch();
            let l = s.add_line([f64::NAN, 0.0], [10.0, 0.0], false, false);
            s.add_constraint("horizontal", &[], &[l], 0.0, "").unwrap();
            s
        }),
        ("a point at infinity", || {
            let mut s = sketch();
            let l = s.add_line([f64::INFINITY, 0.0], [10.0, 5.0], false, false);
            s.add_constraint("vertical", &[], &[l], 0.0, "").unwrap();
            s
        }),
        ("enormous numbers", || {
            let mut s = sketch();
            let l = s.add_line([0.0, 0.0], [1e300, 1e300], false, false);
            let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
            s.add_constraint("distance", &[a, b], &[], 1e300, "")
                .unwrap();
            s
        }),
        ("a distance of NaN", || {
            let mut s = sketch();
            let l = s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
            let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
            s.add_constraint("distance", &[a, b], &[], f64::NAN, "")
                .unwrap();
            s
        }),
        ("constraints that name nothing", || {
            let mut s = sketch();
            s.add_line([0.0, 0.0], [10.0, 0.0], false, false);
            for kind in [
                "horizontal",
                "tangent",
                "equal",
                "angle",
                "symmetric",
                "midpoint",
                "collinear",
                "point_on",
                "distance_radial",
            ] {
                s.add_constraint(kind, &[777, 778], &[888, 889], 1.0, "")
                    .unwrap();
            }
            s
        }),
        ("a circle of radius zero tangent to itself", || {
            let mut s = sketch();
            let c = s.add_circle([0.0, 0.0], 0.0, false);
            s.add_constraint("tangent", &[], &[c, c], 0.0, "").unwrap();
            s
        }),
    ];
    for (name, make) in cases {
        within(30, move || {
            let mut s = make();
            let _ = solve(&mut s);
            // and the answer can still be written and read back
            let _ = Sketch::from_json(&s.to_json());
        });
        let _ = name;
    }
}

#[test]
fn a_large_sketch_solves_in_reasonable_time() {
    // 150 lines in a chain, each held to a length and to horizontal or vertical
    let elapsed = within(60, || {
        let started = std::time::Instant::now();
        let mut s = sketch();
        let mut lines = Vec::new();
        let (mut x, mut y) = (0.0, 0.0);
        for i in 0..150 {
            let (nx, ny) = if i % 2 == 0 {
                (x + 10.0 + (i % 7) as f64 * 0.3, y + 0.4)
            } else {
                (x + 0.3, y + 10.0 + (i % 5) as f64 * 0.2)
            };
            lines.push(s.add_line([x, y], [nx, ny], false, true));
            (x, y) = (nx, ny);
        }
        for (i, &l) in lines.iter().enumerate() {
            let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
            s.add_constraint(
                if i % 2 == 0 { "horizontal" } else { "vertical" },
                &[],
                &[l],
                0.0,
                "",
            )
            .unwrap();
            s.add_constraint("distance", &[a, b], &[], 12.0, "")
                .unwrap();
        }
        let ok = solve(&mut s);
        assert!(ok, "{}", s.solve_message);
        for &l in &lines {
            let (a, b) = (s.entities[&l].points[0], s.entities[&l].points[1]);
            assert!((dist(&s, a, b) - 12.0).abs() < 1e-6);
        }
        started.elapsed()
    });
    eprintln!("a 150-line sketch with 300 constraints solved in {elapsed:?}");
}

// -------------------------------------------------------------- the data

#[test]
fn keys_this_version_does_not_know_survive_a_round_trip() {
    let original = json!({
        "name": "S", "plane": {"origin": [0, 0, 0], "normal": [0, 0, 1], "xdir": [1, 0, 0], "name": "XY Plane"},
        "next_id": 9, "future_sketch_key": {"a": [1, 2]},
        "points": [{"id": 1, "x": 0.0, "y": 0.0, "fixed": false, "origin": false, "future_point_key": 7},
                   {"id": 2, "x": 5.0, "y": 0.0, "fixed": false, "origin": false}],
        "entities": [{"id": 3, "kind": "line", "points": [1, 2], "radius": 0.0, "construction": false, "ccw": true, "future_entity_key": "x"}],
        "constraints": [{"id": 4, "kind": "distance", "points": [1, 2], "entities": [], "value": 5.0, "expression": "", "name": "d1",
                         "driving": true, "label_offset": [0.0, 0.0], "future_constraint_key": [true]}],
        "projections": []
    });
    let back = Sketch::from_json(&original).unwrap().to_json();
    assert_eq!(back["future_sketch_key"], original["future_sketch_key"]);
    assert_eq!(back["points"][0]["future_point_key"], json!(7));
    assert_eq!(back["entities"][0]["future_entity_key"], json!("x"));
    assert_eq!(
        back["constraints"][0]["future_constraint_key"],
        json!([true])
    );
}

#[test]
fn bad_sketch_data_is_refused_clearly() {
    assert!(matches!(
        Sketch::from_json(&json!([1, 2])),
        Err(SketchError::Invalid(_))
    ));
    assert!(matches!(
        Sketch::from_json(&json!({"points": [{"id": 1, "y": 0.0}]})),
        Err(SketchError::Invalid(_))
    ));
    assert!(matches!(
        Sketch::from_json(&json!({"constraints": [{"id": 1}]})),
        Err(SketchError::Invalid(_))
    ));
    assert!(matches!(
        Sketch::from_json(&json!({"plane": {"normal": [0, 0, 0]}})),
        Err(SketchError::ZeroDirection)
    ));
    let mut s = sketch();
    assert!(matches!(
        s.add_constraint("not-a-constraint", &[], &[], 0.0, ""),
        Err(SketchError::UnknownConstraint(_))
    ));
    // an empty object is an empty sketch
    let empty = Sketch::from_json(&json!({})).unwrap();
    assert!(empty.points.is_empty() && empty.next_id() == 2);
}

#[test]
fn the_plane_is_made_square_and_converts_both_ways() {
    // an x direction that leans into the normal is straightened out
    let p = Plane::new([5.0, 5.0, 5.0], [0.0, 1.0, 1.0], [1.0, 1.0, 1.0], "tilted").unwrap();
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    assert!(
        dot(p.normal, p.xdir).abs() < 1e-12
            && (dot(p.normal, p.normal) - 1.0).abs() < 1e-12
            && (dot(p.xdir, p.xdir) - 1.0).abs() < 1e-12
    );
    for (u, v) in [(0.0, 0.0), (3.5, -2.0), (-10.0, 7.25)] {
        let back = p.to_2d(p.to_3d(u, v));
        assert!((back[0] - u).abs() < 1e-12 && (back[1] - v).abs() < 1e-12);
    }
    // an x direction along the normal is replaced by one that fits
    let q = Plane::new([0.0; 3], [0.0, 0.0, 1.0], [0.0, 0.0, 5.0], "x along z").unwrap();
    assert!(dot(q.normal, q.xdir).abs() < 1e-12);
    assert!(Plane::new([0.0; 3], [0.0; 3], [1.0, 0.0, 0.0], "none").is_err());
}

#[test]
fn drawing_welds_nearby_points_and_numbers_everything_from_one_counter() {
    let mut s = sketch();
    let a = s.add_line([0.0, 0.0], [10.0, 0.0], false, true);
    let b = s.add_line([10.0, 0.0000005], [10.0, 10.0], false, true);
    assert_eq!(
        s.entities[&a].points[1], s.entities[&b].points[0],
        "within a micron is the same point"
    );
    let c = s.add_line([10.0, 0.01], [20.0, 0.0], false, true);
    assert_ne!(
        s.entities[&b].points[0], s.entities[&c].points[0],
        "ten microns apart is not"
    );
    // points and entities share one run of ids
    let all: Vec<u64> = s.points.keys().chain(s.entities.keys()).copied().collect();
    let mut sorted = all.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(sorted.len(), all.len(), "an id was used twice");
    assert_eq!(
        *sorted.last().unwrap(),
        s.points.len() as u64 + s.entities.len() as u64
    );
    let json: Value = s.to_json();
    assert_eq!(json["next_id"], json!(sorted.len() + 1));
}
