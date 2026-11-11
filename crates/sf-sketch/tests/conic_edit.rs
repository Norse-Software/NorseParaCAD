#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Trim, extend, split and offset of parabolas and hyperbolas. The places are worked out here
//! from the textbook equations (a parabola with its vertex at the origin and its focus at (0, f)
//! is y = x^2 / (4 f); the hyperbola with centre at the origin, vertex (a, 0) and conjugate
//! semi-axis b is (x/a)^2 - (y/b)^2 = 1). The distance of an offset copy from the curve is
//! measured here by a search of its own along the curve, not by the code under test.

use sf_sketch::OFFSET_TOLERANCE;
use sf_sketch::{Plane, Side, Sketch, SolveOptions};

const F: f64 = 2.5;

fn sketch() -> Sketch {
    Sketch::new(Plane::xy(), "Sketch")
}

fn xy(s: &Sketch, p: u64) -> [f64; 2] {
    let q = &s.points[&p];
    [q.x, q.y]
}

fn near(a: [f64; 2], b: [f64; 2], tol: f64) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) <= tol
}

/// The parabola y = x^2 / 10 from x = -10 to x = 10 (its `v` runs the other way: across the
/// upward axis is -x).
fn parabola(s: &mut Sketch) -> u64 {
    s.add_parabola([0.0, 0.0], [0.0, F], 10.0, -10.0, false)
        .unwrap()
}

/// The right branch of (x/3)^2 - (y/2)^2 = 1 from y = -6 to y = 6.
fn hyperbola(s: &mut Sketch) -> u64 {
    s.add_hyperbola([0.0, 0.0], [3.0, 0.0], 2.0, -6.0, 6.0, false)
        .unwrap()
}

/// The distance from `p` to a curve given as points `c(t)`, by even steps of `t` and then
/// ternary search between the neighbours of the nearest step.
fn distance_to(c: impl Fn(f64) -> [f64; 2], t0: f64, t1: f64, p: [f64; 2]) -> f64 {
    let d = |t: f64| {
        let q = c(t);
        (q[0] - p[0]).hypot(q[1] - p[1])
    };
    let n = 4000;
    let h = (t1 - t0) / f64::from(n);
    let best = (0..=n)
        .map(|i| t0 + h * f64::from(i))
        .min_by(|a, b| d(*a).total_cmp(&d(*b)))
        .unwrap();
    let (mut a, mut b) = (best - h, best + h);
    for _ in 0..200 {
        let (m1, m2) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if d(m1) < d(m2) {
            b = m2;
        } else {
            a = m1;
        }
    }
    d((a + b) / 2.0)
}

fn on_parabola(p: [f64; 2]) -> f64 {
    p[1] - p[0] * p[0] / (4.0 * F)
}

fn on_hyperbola(p: [f64; 2]) -> f64 {
    (p[0] / 3.0).powi(2) - (p[1] / 2.0).powi(2) - 1.0
}

#[test]
fn a_parabola_trimmed_between_two_crossings_of_a_line_leaves_two_pieces_on_it() {
    let mut s = sketch();
    let e = parabola(&mut s);
    let line = s.add_line([-20.0, 5.0], [20.0, 5.0], false, false);
    // y = 5 meets y = x^2 / 10 at x = +-sqrt(50)
    let x = 50f64.sqrt();
    let edit = s.trim(e, [0.0, 0.5]).unwrap();
    assert_eq!(edit.created.len(), 1, "{edit:?}");
    let new = edit.created[0];
    let (a, b) = (s.entities[&e].clone(), s.entities[&new].clone());
    // the two pieces share the vertex and focus: they are one parabola
    assert_eq!(a.points[..2], b.points[..2]);
    assert!(near(xy(&s, a.points[2]), [-10.0, 10.0], 1e-9));
    assert!(
        near(xy(&s, a.points[3]), [-x, 5.0], 1e-9),
        "{:?}",
        xy(&s, a.points[3])
    );
    assert!(near(xy(&s, b.points[2]), [x, 5.0], 1e-9));
    assert!(near(xy(&s, b.points[3]), [10.0, 10.0], 1e-9));
    // the new ends are held on the line, and the solver keeps everything where it is
    let held: Vec<_> = s
        .constraints
        .values()
        .filter(|c| c.kind == "point_on" && c.entities == [line])
        .collect();
    assert_eq!(held.len(), 2);
    assert!(s.solve(&SolveOptions::default()));
    for p in [a.points[3], b.points[2]] {
        let q = xy(&s, p);
        assert!(
            on_parabola(q).abs() < 1e-9 && (q[1] - 5.0).abs() < 1e-9,
            "{q:?}"
        );
    }
    // the line is cut by the parabola pieces too
    let edit = s.trim(line, [0.0, 5.0]).unwrap();
    let kept = &s.entities[&line];
    assert!(near(xy(&s, kept.points[1]), [-x, 5.0], 1e-7), "{edit:?}");
}

#[test]
fn a_trim_at_the_vertex_gets_a_new_end_point_not_the_vertex_itself() {
    let mut s = sketch();
    let e = parabola(&mut s);
    s.add_line([0.0, -5.0], [0.0, 20.0], false, false);
    // the piece from x = -10 to the vertex is cut away
    s.trim(e, [-5.0, 2.5]).unwrap();
    let pts = s.entities[&e].points.clone();
    assert_ne!(pts[2], pts[0], "the start must not be the vertex point");
    assert!(near(xy(&s, pts[2]), [0.0, 0.0], 1e-9));
    assert!(near(xy(&s, pts[3]), [10.0, 10.0], 1e-9));
    // nothing crosses a lone parabola
    let mut s = sketch();
    let e = parabola(&mut s);
    let why = s.trim(e, [0.0, 0.0]).unwrap_err().to_string();
    assert!(why.contains("does not cross anything"), "{why}");
}

#[test]
fn a_hyperbola_trimmed_by_a_circle_keeps_its_branch_and_its_b() {
    let mut s = sketch();
    let e = hyperbola(&mut s);
    s.add_circle([5.0, 0.0], 3.0, false);
    // (x - 5)^2 + y^2 = 9 and y^2 = 4 (x^2 / 9 - 1): 13/9 x^2 - 10 x + 12 = 0, the root past a
    let k = 13.0 / 9.0;
    let x = (10.0 + (100.0 - 4.0 * k * 12.0f64).sqrt()) / (2.0 * k);
    let y = (4.0 * (x * x / 9.0 - 1.0)).sqrt();
    let edit = s.trim(e, [3.0, 0.0]).unwrap();
    let new = edit.created[0];
    let (a, b) = (s.entities[&e].clone(), s.entities[&new].clone());
    assert!(
        near(xy(&s, a.points[3]), [x, -y], 1e-9),
        "{:?}",
        xy(&s, a.points[3])
    );
    assert!(near(xy(&s, b.points[2]), [x, y], 1e-9));
    // the pieces keep one b: an equal constraint holds them to it
    assert!(
        s.constraints
            .values()
            .any(|c| c.kind == "equal" && c.entities.contains(&e) && c.entities.contains(&new))
    );
    assert!(s.solve(&SolveOptions::default()));
    for p in [a.points[3], b.points[2]] {
        assert!(on_hyperbola(xy(&s, p)).abs() < 1e-9);
    }
}

#[test]
fn extend_and_split_work_on_parabolas_and_lines_reach_them() {
    // the piece from x = 2 to x = 4 grows at its end to y = 5 at x = sqrt(50) and at its start,
    // through the vertex, to the other crossing at x = -sqrt(50)
    let x = 50f64.sqrt();
    for (at_start, want) in [(false, [x, 5.0]), (true, [-x, 5.0])] {
        let mut s = sketch();
        let e = s
            .add_parabola([0.0, 0.0], [0.0, F], -2.0, -4.0, false)
            .unwrap();
        s.add_line([-20.0, 5.0], [20.0, 5.0], false, false);
        s.extend(e, at_start).unwrap();
        let p = s.entities[&e].points[if at_start { 2 } else { 3 }];
        assert!(near(xy(&s, p), want, 1e-9), "{at_start}: {:?}", xy(&s, p));
    }
    // a level line reaching in from the right stops at the first branch it meets, x = sqrt(30)
    let mut s = sketch();
    parabola(&mut s);
    let line = s.add_line([20.0, 3.0], [15.0, 3.0], false, false);
    s.extend(line, false).unwrap();
    let p = s.entities[&line].points[1];
    assert!(
        near(xy(&s, p), [30f64.sqrt(), 3.0], 1e-9),
        "{:?}",
        xy(&s, p)
    );
    // split at a place on the curve: both halves end at it
    let mut s = sketch();
    let e = parabola(&mut s);
    let edit = s.split(e, [5.0, 2.5]).unwrap();
    let new = edit.created[0];
    let mid = s.entities[&e].points[3];
    assert_eq!(s.entities[&new].points[2], mid);
    assert!(near(xy(&s, mid), [5.0, 2.5], 1e-9));
    assert_eq!(s.entities[&new].points[..2], s.entities[&e].points[..2]);
    let why = s.split(e, [-10.0, 10.0]).unwrap_err().to_string();
    assert!(why.contains("at an end"), "{why}");
}

/// The created arcs and lines of an offset, checked as a chain: joined end to end, tangent at
/// every joint (the centres of two arcs and their joint in a line), and every one of 200 places
/// along each piece `distance` from the curve within the tolerance, on the side `side` says
/// (`inside`: towards the focus). Returns the worst distance error found.
fn check_offset(
    s: &Sketch,
    created: &[u64],
    curve: &dyn Fn(f64) -> [f64; 2],
    range: (f64, f64),
    distance: f64,
    inside: &dyn Fn([f64; 2]) -> bool,
) -> f64 {
    assert!(created.len() >= 2, "{created:?}");
    // each piece as (start, end, centre or none) walked along the chain
    let mut pieces = Vec::new();
    for id in created {
        let e = &s.entities[id];
        match e.kind.as_str() {
            "arc" => {
                let (c, a, b) = (xy(s, e.points[0]), xy(s, e.points[1]), xy(s, e.points[2]));
                assert!((((a[0] - c[0]).hypot(a[1] - c[1])) - e.radius).abs() < 1e-9);
                assert!((((b[0] - c[0]).hypot(b[1] - c[1])) - e.radius).abs() < 1e-9);
                pieces.push((e.points[1], e.points[2], Some((c, e.radius))));
            }
            "line" => pieces.push((e.points[0], e.points[1], None)),
            other => panic!("an offset made a {other}"),
        }
    }
    let mut worst: f64 = 0.0;
    for (k, (a, b, arc)) in pieces.iter().enumerate() {
        let (pa, pb) = (xy(s, *a), xy(s, *b));
        for i in 0..=200 {
            let t = f64::from(i) / 200.0;
            let q = match arc {
                Some((c, r)) => {
                    let a0 = (pa[1] - c[1]).atan2(pa[0] - c[0]);
                    let a1 = (pb[1] - c[1]).atan2(pb[0] - c[0]);
                    let sweep = (a1 - a0).rem_euclid(2.0 * std::f64::consts::PI);
                    assert!(sweep < 1.0, "a piece of an offset turns {sweep} radians");
                    let ang = a0 + sweep * t;
                    [c[0] + r * ang.cos(), c[1] + r * ang.sin()]
                }
                None => [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t],
            };
            let err = (distance_to(curve, range.0 - 2.0, range.1 + 2.0, q) - distance).abs();
            worst = worst.max(err);
            assert!(inside(q), "piece {k} at {q:?} is on the wrong side");
        }
    }
    // joined and tangent: every end of a piece is the end of another, apart from the two free
    // ends; where two arcs meet, the joint lies on the line through their centres
    let mut ends: Vec<u64> = pieces.iter().flat_map(|p| [p.0, p.1]).collect();
    ends.sort_unstable();
    let mut single = 0;
    for (i, p) in ends.iter().enumerate() {
        let n = ends.iter().filter(|q| *q == p).count();
        assert!(n <= 2);
        if n == 1 && (i == 0 || ends[i - 1] != *p) {
            single += 1;
        }
    }
    assert_eq!(single, 2, "the copy is one open chain");
    for x in &pieces {
        for y in &pieces {
            if let (Some((c1, _)), Some((c2, _))) = (x.2, y.2)
                && x.1 == y.0
            {
                let j = xy(s, x.1);
                let cr = (c1[0] - j[0]) * (c2[1] - j[1]) - (c1[1] - j[1]) * (c2[0] - j[0]);
                let size = (c1[0] - j[0]).hypot(c1[1] - j[1]) * (c2[0] - j[0]).hypot(c2[1] - j[1]);
                assert!(cr.abs() <= 1e-7 * size, "not tangent at {j:?}");
            }
        }
    }
    worst
}

#[test]
fn a_parabola_offset_both_ways_stays_within_the_tolerance_of_the_true_offset() {
    let curve = |x: f64| [x, x * x / (4.0 * F)];
    for (distance, toward, inside) in [
        (1.0, [0.0, 2.5], true),
        (1.0, [0.0, -3.0], false),
        (4.0, [0.0, 2.5], true),
        (3.0, [0.0, -3.0], false),
    ] {
        let mut s = sketch();
        let e = parabola(&mut s);
        let edit = s
            .offset(&[e], distance, Side::Left, Some(toward), false)
            .unwrap();
        let side = move |q: [f64; 2]| (on_parabola(q) > 0.0) == inside;
        let worst = check_offset(&s, &edit.created, &curve, (-10.0, 10.0), distance, &side);
        assert!(worst <= OFFSET_TOLERANCE, "{distance} {inside}: {worst}");
        // the free ends are the curve's ends moved square off it by the distance
        let first = &s.entities[&edit.created[0]];
        let ends: Vec<[f64; 2]> = edit
            .created
            .iter()
            .flat_map(|id| {
                let e = &s.entities[id];
                let k = usize::from(e.kind == "arc");
                vec![xy(&s, e.points[k]), xy(&s, e.points[k + 1])]
            })
            .collect();
        for end in [[-10.0, 10.0], [10.0, 10.0]] {
            let d = ends
                .iter()
                .map(|q| ((q[0] - end[0]).hypot(q[1] - end[1]) - distance).abs())
                .fold(f64::INFINITY, f64::min);
            assert!(d < 1e-9, "{end:?}: {d}");
        }
        assert!(first.kind == "arc" || first.kind == "line");
        // the solver leaves the copy where it is
        let before: Vec<[f64; 2]> = s.points.keys().map(|p| xy(&s, *p)).collect();
        assert!(s.solve(&SolveOptions::default()));
        let after: Vec<[f64; 2]> = s.points.keys().map(|p| xy(&s, *p)).collect();
        for (a, b) in before.iter().zip(&after) {
            assert!(near(*a, *b, 1e-9));
        }
    }
}

#[test]
fn a_hyperbola_offset_both_ways_stays_within_the_tolerance_of_the_true_offset() {
    let curve = |t: f64| [3.0 * t.cosh(), 2.0 * t.sinh()];
    let t = (3.0f64).asinh(); // y = 6 = 2 sinh t
    for (distance, toward, inside) in [
        (1.0, [5.0, 0.0], true),
        (2.0, [0.0, 0.0], false),
        (0.5, [5.0, 0.0], true),
    ] {
        let mut s = sketch();
        let e = hyperbola(&mut s);
        let edit = s
            .offset(&[e], distance, Side::Left, Some(toward), false)
            .unwrap();
        let side = move |q: [f64; 2]| (on_hyperbola(q) > 0.0) == inside;
        let worst = check_offset(&s, &edit.created, &curve, (-t, t), distance, &side);
        assert!(worst <= OFFSET_TOLERANCE, "{distance} {inside}: {worst}");
    }
    // both sides at once: two chains
    let mut s = sketch();
    let e = hyperbola(&mut s);
    let both = s.offset(&[e], 1.0, Side::Both, None, false).unwrap();
    let one = {
        let mut s = sketch();
        let e = hyperbola(&mut s);
        s.offset(&[e], 1.0, Side::Left, None, false).unwrap()
    };
    assert!(both.created.len() > one.created.len());
}

#[test]
fn an_offset_that_would_fold_over_or_join_badly_is_refused() {
    // the tightest radius of y = x^2 / 10 is 2 f = 5 at the vertex; of the hyperbola b^2/a = 4/3
    let mut s = sketch();
    let e = parabola(&mut s);
    let why = s
        .offset(&[e], 5.0, Side::Left, Some([0.0, 2.5]), false)
        .unwrap_err()
        .to_string();
    assert!(why.contains("fold over"), "{why}");
    assert!(s.entities.len() == 1, "a refusal draws nothing");
    // the outside is fine at any distance
    s.offset(&[e], 5.0, Side::Left, Some([0.0, -3.0]), false)
        .unwrap();
    let mut s = sketch();
    let e = hyperbola(&mut s);
    let why = s
        .offset(&[e], 1.5, Side::Left, Some([5.0, 0.0]), false)
        .unwrap_err()
        .to_string();
    assert!(why.contains("fold over"), "{why}");
    // a conic is open: no inside or outside
    let why = s
        .offset(&[e], 1.0, Side::Inside, None, false)
        .unwrap_err()
        .to_string();
    assert!(why.contains("closed loop"), "{why}");
    // joined to a line among the chosen ones
    let mut s = sketch();
    let e = parabola(&mut s);
    let end = s.entities[&e].points[3];
    let p = xy(&s, end);
    let l = s.add_line(p, [20.0, 10.0], false, true);
    assert!(s.entities[&l].points.contains(&end));
    let why = s
        .offset(&[e, l], 1.0, Side::Left, None, false)
        .unwrap_err()
        .to_string();
    assert!(why.contains("on its own"), "{why}");
}
