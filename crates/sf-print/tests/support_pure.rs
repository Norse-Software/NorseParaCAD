#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The pieces the supports are made of, without the geometry kernel: polygons with holes are
//! covered exactly once (areas add up), the slab / post / wall meshes are closed, outward and
//! do not cross themselves, their volumes are the prism and frustum formulas, the distance
//! between triangles is right for known cases, and the limits of the parameters hold.

use std::f64::consts::{PI, TAU};

use sf_print::model::{BodyPlan, IDENTITY};
use sf_print::place::Placed;
use sf_print::support::build::{self, Status, cluster, fin_layout};
use sf_print::support::clearance::{Model, point_tri, seg_seg, tri_tri};
use sf_print::support::geom::{self, V2};
use sf_print::support::mesh::{self, Builder};
use sf_print::support::model::{Ear, Fin, Kind, Support, Tack, validate_all};
use sf_sculpt::export::{Mesh, health};

fn ngon(r: f64, n: usize) -> f64 {
    0.5 * n as f64 * r * r * (TAU / n as f64).sin()
}

fn frustum(a1: f64, a2: f64, h: f64) -> f64 {
    h / 3.0 * (a1 + a2 + (a1 * a2).sqrt())
}

fn closed(m: &Mesh) -> f64 {
    let h = health(m, 1e-9);
    assert!(h.watertight, "not closed: {} open edges", h.boundary_edges);
    assert!(h.consistent_winding, "winding");
    assert!(h.outward, "inward");
    assert_eq!(h.non_manifold_edges, 0);
    assert_eq!(h.self_intersections, 0);
    assert_eq!(h.shells, 1);
    m.signed_volume()
}

fn tri_area(pts: &[V2], t: [usize; 3]) -> f64 {
    0.5 * geom::orient(pts[t[0]], pts[t[1]], pts[t[2]])
}

#[test]
fn a_polygon_with_holes_is_covered_once_by_counter_clockwise_triangles() {
    let outer = geom::circle([0.0, 0.0], 10.0, 48, 0.0);
    let hole =
        |c: V2, r: f64| -> Vec<V2> { geom::circle(c, r, 24, 0.0).into_iter().rev().collect() };
    let holes = vec![
        hole([-4.0, 0.0], 1.5),
        hole([4.0, 0.0], 1.5),
        hole([0.0, 4.0], 1.0),
        geom::ccw(mesh::strip([0.0, -4.0], [1.0, 0.0], -3.0, 3.0, 1.0))
            .into_iter()
            .rev()
            .collect(),
    ];
    let tris = geom::triangulate(&outer, &holes);
    let mut pts = outer.clone();
    for h in &holes {
        pts.extend_from_slice(h);
    }
    for &t in &tris {
        assert!(tri_area(&pts, t) > -1e-12, "a clockwise triangle {t:?}");
    }
    let total: f64 = tris.iter().map(|&t| tri_area(&pts, t)).sum();
    let expect = ngon(10.0, 48) - 2.0 * ngon(1.5, 24) - ngon(1.0, 24) - 6.0;
    assert!((total - expect).abs() < 1e-9, "{total} vs {expect}");
    // n points and h holes: n + 2h - 2 triangles
    assert_eq!(tris.len(), pts.len() + 2 * holes.len() - 2);
    // a staircase (a fin's profile) too
    let stairs: Vec<V2> = vec![
        [0.0, 0.0],
        [10.0, 0.0],
        [10.0, 5.0],
        [8.0, 5.0],
        [8.0, 6.0],
        [6.0, 6.0],
        [6.0, 5.5],
        [4.0, 5.5],
        [4.0, 7.0],
        [2.0, 7.0],
        [2.0, 4.0],
        [0.0, 4.0],
    ];
    let t = geom::triangulate(&stairs, &[]);
    let a: f64 = t.iter().map(|&x| tri_area(&stairs, x)).sum();
    assert!((a - geom::area(&stairs)).abs() < 1e-12);
    assert!(t.iter().all(|&x| tri_area(&stairs, x) > 0.0));
}

#[test]
fn a_hole_is_never_joined_through_itself_even_where_the_way_passes_a_corner_of_it() {
    // the nearest point of the outline to the hole's rightmost point lies straight through the
    // hole, past its far corner: the join must go round
    let outer: Vec<V2> = vec![[-5.0, 0.0], [10.0, -20.0], [10.0, 20.0]];
    let diamond: Vec<V2> = vec![[1.0, 0.0], [0.0, -1.0], [-1.0, 0.0], [0.0, 1.0]];
    let tris = geom::triangulate(&outer, std::slice::from_ref(&diamond));
    let mut pts = outer.clone();
    pts.extend_from_slice(&diamond);
    assert!(tris.iter().all(|&t| tri_area(&pts, t) > -1e-12));
    let total: f64 = tris.iter().map(|&t| tri_area(&pts, t)).sum();
    assert!((total - (geom::area(&outer) - 2.0)).abs() < 1e-9, "{total}");
}

#[test]
fn a_hull_grown_by_a_radius_has_the_area_of_the_hull_plus_its_rim_and_corners() {
    // a rectangle a x b grown by r: a b + 2 r (a + b) + the corner arcs (a full turn)
    let (a, b, r) = (12.0, 5.0, 2.0);
    let pts = [[0.0, 0.0], [a, 0.0], [a, b], [0.0, b], [3.0, 2.0]];
    let poly = geom::rounded_hull(&pts, r, 48);
    // four quarter arcs of 12 steps each make one 48-gon of radius r
    let expect = a * b + 2.0 * r * (a + b) + ngon(r, 48);
    assert!((geom::area(&poly) - expect).abs() < 1e-9);
    // one point: a circle; the arcs at two radii line up point by point
    assert_eq!(geom::rounded_hull(&[[1.0, 1.0]], 3.0, 48).len(), 48);
    let inner = geom::rounded_hull_arcs(&pts, 1.0, 48);
    let outer = geom::rounded_hull_arcs(&pts, 3.0, 48);
    assert_eq!(
        inner.iter().map(Vec::len).collect::<Vec<_>>(),
        outer.iter().map(Vec::len).collect::<Vec<_>>()
    );
}

#[test]
fn slabs_posts_and_walls_make_closed_meshes_with_the_volumes_of_their_formulas() {
    // a 48-gon foot with two posts standing in it
    let mut m = Builder::default();
    let (r, h) = (8.0, 0.5);
    let f1 = m.post(
        [-3.0, 0.0],
        &[(1.25, h), (1.25, 8.0), (0.3, 10.0)],
        24,
        false,
    );
    let f2 = m.post([3.0, 0.0], &[(1.0, h), (1.0, 5.0)], 24, false);
    m.slab(
        &geom::circle([0.0, 0.0], r, 48, 0.0),
        &[],
        &[f1, f2],
        0.0,
        h,
    );
    let v = closed(&m.finish());
    let expect = ngon(r, 48) * h
        + ngon(1.25, 24) * (8.0 - h)
        + frustum(ngon(1.25, 24), ngon(0.3, 24), 2.0)
        + ngon(1.0, 24) * (5.0 - h);
    assert!((v - expect).abs() < 1e-9, "{v} vs {expect}");
    // a wall (a staircase profile) on an ellipse, along a turned direction
    let d = geom::dir(0.3);
    let profile: Vec<V2> = vec![
        [-5.0, 0.5],
        [5.0, 0.5],
        [5.0, 9.0],
        [2.0, 9.0],
        [2.0, 10.0],
        [0.0, 10.0],
        [0.0, 9.5],
        [-5.0, 9.5],
    ];
    let mut w = Builder::default();
    let foot = w.wall([1.0, 2.0], d, 1.0, &profile, true);
    let ell = build::fin_foot([1.0, 2.0], d, -5.0, 5.0, 6.5, 3.0);
    w.slab(&ell, &[], &[foot], 0.0, 0.5);
    let v = closed(&w.finish());
    let expect = geom::area(&profile) * 1.0 + 24.0 * 6.5 * 3.0 * (TAU / 48.0).sin() * 0.5;
    assert!((v - expect).abs() < 1e-9, "{v} vs {expect}");
    // a ring (brim) with a through hole
    let mut b = Builder::default();
    let outer = geom::circle([0.0, 0.0], 10.0, 48, 0.0);
    let inner = geom::circle([0.0, 0.0], 6.0, 48, 0.0);
    b.slab(&outer, &[inner], &[], 0.0, 0.2);
    let v = closed(&b.finish());
    assert!((v - (ngon(10.0, 48) - ngon(6.0, 48)) * 0.2).abs() < 1e-9);
    // a pac-man (not convex)
    let k = build::Corner {
        at: [0.0, 0.0],
        next: [1.0, 0.0],
        prev: [0.0, 1.0],
        angle: 90.0,
    };
    let ear = build::ear_outline(&k, 6.0, 0.0);
    let v = closed(&mesh::prism(&ear, 0.0, 0.24));
    let expect = 36.0 * 0.5 * 36.0 * (1.5 * PI / 36.0).sin() * 0.24;
    assert!((v - expect).abs() < 1e-9, "{v} vs {expect}");
}

#[test]
fn a_mouse_ear_keeps_its_gap_from_both_edges_of_its_corner() {
    for (angle, gap) in [(90.0_f64, 0.3), (60.0, 0.5), (45.0, 0.0), (99.0, 0.2)] {
        let a = angle.to_radians();
        let k = build::Corner {
            at: [5.0, -2.0],
            next: [1.0, 0.0],
            prev: [a.cos(), a.sin()],
            angle,
        };
        let poly = build::ear_outline(&k, 6.0, gap);
        assert!(geom::area(&poly) > 0.0);
        // every point is at least `gap` outside both edge lines' inside (the wedge)
        for q in &poly {
            let d = geom::sub(*q, k.at);
            let off_next = -geom::cross(k.next, d); // distance on the outer side of edge "next"
            let off_prev = geom::cross(k.prev, d);
            let outside = off_next.max(off_prev);
            assert!(outside >= gap - 1e-9, "{angle} {gap}: {q:?} {outside}");
        }
        // and the arc is the radius from the corner
        let far = poly[..poly.len() - 1]
            .iter()
            .map(|q| geom::dist(*q, k.at))
            .fold(0.0, f64::max);
        assert!((far - 6.0).abs() < 1e-9);
    }
}

#[test]
fn the_distance_between_triangles_is_known_for_simple_cases() {
    let t = [[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0]];
    assert!((point_tri([2.0, 2.0, 3.0], &t) - 3.0).abs() < 1e-12);
    assert!((point_tri([-3.0, -4.0, 0.0], &t) - 5.0).abs() < 1e-12);
    assert!((point_tri([10.0, 10.0, 0.0], &t) - 50f64.sqrt()).abs() < 1e-12);
    assert!(
        (seg_seg(
            [0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0],
            [0.5, -1.0, 0.0],
            [0.5, 1.0, 0.0]
        ) - 1.0)
            .abs()
            < 1e-12
    );
    // a level triangle 0.2 over: 0.2; one through it: 0
    let up = [[1.0, 1.0, 0.2], [3.0, 1.0, 0.2], [1.0, 3.0, 0.2]];
    assert!((tri_tri(&t, &up) - 0.2).abs() < 1e-12);
    let through = [[1.0, 1.0, -1.0], [3.0, 1.0, 1.0], [1.0, 3.0, 1.0]];
    assert_eq!(tri_tri(&t, &through), 0.0);
    // edge over edge, crossed: the height between them
    let a = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [2.0, -3.0, 0.0]];
    let b = [[2.0, -1.0, 0.7], [2.0, 3.0, 0.7], [5.0, 1.0, 5.0]];
    assert!((tri_tri(&a, &b) - 0.7).abs() < 1e-9, "{}", tri_tri(&a, &b));
}

/// A box a x b x c from the origin as a closed mesh (8 points, 12 triangles).
fn box_mesh(o: [f64; 3], s: [f64; 3]) -> Mesh {
    let p = |i: usize| {
        [
            o[0] + if i & 1 == 1 { s[0] } else { 0.0 },
            o[1] + if i & 2 == 2 { s[1] } else { 0.0 },
            o[2] + if i & 4 == 4 { s[2] } else { 0.0 },
        ]
    };
    let pts: Vec<[f64; 3]> = (0..8).map(p).collect();
    let q = |a: u32, b: u32, c: u32, d: u32| [[a, b, c], [a, c, d]];
    let mut t = Vec::new();
    for f in [
        q(0, 2, 3, 1),
        q(4, 5, 7, 6),
        q(0, 1, 5, 4),
        q(2, 6, 7, 3),
        q(0, 4, 6, 2),
        q(1, 3, 7, 5),
    ] {
        t.extend(f);
    }
    Mesh::new(pts, t)
}

#[test]
fn the_model_index_finds_the_underside_over_an_area_and_whether_a_point_is_inside() {
    let m = box_mesh([0.0, 0.0, 10.0], [20.0, 20.0, 5.0]);
    closed(&m);
    let model = Model::new(&m);
    let region = geom::circle([5.0, 5.0], 1.0, 12, 0.0);
    assert_eq!(model.underside_over(&region, 1e-3), Some(10.0));
    assert_eq!(model.topside_below(&region, 100.0), Some(15.0));
    assert_eq!(
        model.underside_over(&geom::circle([50.0, 5.0], 1.0, 12, 0.0), 1e-3),
        None
    );
    assert!(model.inside([5.0, 5.0, 12.0]));
    assert!(!model.inside([5.0, 5.0, 9.0]));
    assert!(!model.inside([25.0, 5.0, 12.0]));
    // a block 0.3 under it keeps 0.3, one 0.1 under keeps 0.1, one inside 0
    let b = |top: f64| mesh::prism(&geom::circle([5.0, 5.0], 1.0, 12, 0.0), 0.0, top);
    assert!((model.distance(&b(9.7), 5.0) - 0.3).abs() < 1e-9);
    assert!(model.clear(&b(9.7), 0.3 - 1e-9));
    assert!(!model.clear(&b(9.9), 0.2));
    let inside = mesh::prism(&geom::circle([5.0, 5.0], 1.0, 12, 0.0), 11.0, 12.0);
    assert_eq!(model.distance(&inside, 5.0), 0.0);
}

#[test]
fn a_fin_has_its_tines_spread_evenly_and_a_cluster_its_thumbtacks_on_a_grid() {
    // 10 mm, tines 0.8 with 0.6 air: 7 tines over 9.2 mm, 0.4 mm left at each end
    let l = fin_layout(10.0, 0.8, 0.6);
    assert_eq!(l.len(), 7);
    assert!((l[0].0 + 4.6).abs() < 1e-12);
    assert!((l[0].1 + 5.0).abs() < 1e-12);
    assert!((l[6].2 - 5.0).abs() < 1e-12);
    for w in l.windows(2) {
        assert!((w[1].0 - w[0].0 - 1.4).abs() < 1e-12);
        assert!((w[0].2 - w[1].1).abs() < 1e-12, "columns meet");
        assert!(
            (w[0].2 - (w[0].0 + 0.8 + 0.3)).abs() < 1e-12,
            "half-way across the air"
        );
    }
    // a fin one tine long
    assert_eq!(fin_layout(0.8, 0.8, 0.6).len(), 1);
    // clusters: the middle first, then the four nearest, then the corners
    let c = cluster(5, 4.0);
    assert_eq!(c[0], [0.0, 0.0]);
    for q in &c[1..5] {
        assert!((geom::len(*q) - 4.0).abs() < 1e-12);
    }
    let c9 = cluster(9, 3.0);
    assert!(c9.iter().all(|q| q[0].abs() <= 3.0 && q[1].abs() <= 3.0));
    assert_eq!(cluster(1, 3.0), vec![[0.0, 0.0]]);
}

fn placed_identity() -> Placed {
    Placed {
        plan: BodyPlan::new("B"),
        rotation: IDENTITY,
        translation: [0.0; 3],
        min: [0.0; 3],
        max: [1.0; 3],
        auto: false,
    }
}

fn support(kind: Kind, anchor: [f64; 3], gap: f64) -> Support {
    Support {
        id: 1,
        body: "B".to_owned(),
        kind,
        anchor,
        gap,
        slot: None,
        include: true,
        suggested: false,
        interface: None,
    }
}

#[test]
fn a_body_over_the_triangle_cap_gets_no_support_and_a_reason() {
    // a plate of many small boxes: more triangles than the cap
    let mut pts = Vec::new();
    let mut tris = Vec::new();
    let n = build::MODEL_TRIANGLE_CAP / 12 + 1;
    for i in 0..n {
        let b = box_mesh([i as f64 * 0.01, 0.0, 10.0], [0.005, 1.0, 1.0]);
        let base = pts.len() as u32;
        pts.extend(b.points);
        tris.extend(
            b.triangles
                .iter()
                .map(|t| [t[0] + base, t[1] + base, t[2] + base]),
        );
    }
    let big = Mesh::new(pts, tris);
    assert!(big.triangles.len() > build::MODEL_TRIANGLE_CAP);
    let s = support(Kind::Thumbtack(Tack::default()), [1.0, 0.5, 10.0], 0.2);
    let b = build::build(&s, &placed_identity(), &big);
    assert_eq!(b.status, Status::TooManyTriangles);
    assert!(b.mesh.is_none());
}

#[test]
fn a_thumbtack_under_a_level_face_stops_exactly_the_gap_under_it() {
    let m = box_mesh([-20.0, -20.0, 12.0], [40.0, 40.0, 3.0]);
    let s = support(Kind::Thumbtack(Tack::default()), [0.0, 0.0, 12.0], 0.18);
    let b = build::build(&s, &placed_identity(), &m);
    assert_eq!(b.status, Status::Built, "{:?}", b.detail);
    let top = b.top.unwrap();
    assert!((top - (12.0 - 0.18)).abs() < 1e-12, "{top}");
    let mesh = b.mesh.unwrap();
    let v = closed(&mesh);
    let t = Tack::default();
    let (rs, rt, fh) = (0.5 * t.stem_diameter, 0.5 * t.tip_diameter, t.foot_height);
    let expect = ngon(0.5 * t.foot_diameter, 48) * fh
        + ngon(rs, 24) * (top - t.tip_length - fh)
        + frustum(ngon(rs, 24), ngon(rt, 24), t.tip_length);
    assert!((v - expect).abs() < 1e-9, "{v} vs {expect}");
    assert!((b.clearance.unwrap() - 0.18).abs() < 1e-9);
}

#[test]
fn the_limits_of_the_parameters_hold_and_recommended_ranges_are_noted() {
    let mut s = support(Kind::SharkFin(Fin::default()), [0.0; 3], 0.2);
    assert!(s.validate().is_ok());
    assert!(
        s.notes().is_empty(),
        "the defaults are in the recommended ranges"
    );
    assert!(s.kind.set("thickness", 1.5));
    assert!(s.validate().is_ok());
    assert_eq!(s.notes().len(), 1);
    assert!(s.kind.set("thickness", 6.0));
    assert!(s.validate().unwrap_err().contains("thickness"));
    assert!(!s.kind.set("diameter", 3.0), "a fin has no diameter");
    let mut e = support(Kind::MouseEar(Ear::default()), [0.0; 3], 0.0);
    assert!(e.validate().is_ok(), "a flat support may touch the wall");
    e.gap = -0.1;
    assert!(e.validate().is_err());
    let mut t = support(Kind::Thumbtack(Tack::default()), [0.0; 3], 0.0);
    assert!(
        t.validate().unwrap_err().contains("gap"),
        "under the model there is always air"
    );
    t.gap = 0.2;
    t.kind.set("tip_diameter", 3.0);
    assert!(t.validate().unwrap_err().contains("tip"));
    let mut two = vec![s.clone(), s.clone()];
    two[0].kind = Kind::SharkFin(Fin::default());
    two[1].kind = Kind::SharkFin(Fin::default());
    assert!(validate_all(&two).unwrap_err().contains("twice"));
    // every kind's defaults are in its limits, and the JSON keeps the type
    for k in sf_print::support::model::KINDS {
        let kind = Kind::new(k).unwrap();
        let sp = support(kind.clone(), [1.0, 2.0, 3.0], kind.default_gap());
        assert!(sp.validate().is_ok(), "{k}");
        let v = serde_json::to_value(&sp).unwrap();
        assert_eq!(v["type"], serde_json::json!(k));
        let back: Support = serde_json::from_value(v).unwrap();
        assert_eq!(back, sp);
    }
}
