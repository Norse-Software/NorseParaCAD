//! Lofts with options, lofts along rails and points along edges, against formulas worked out here.

use std::f64::consts::PI;

use sf_kernel::sweeps::{Continuity, LoftOptions, edge_point_at, loft_with, rail_loft};
use sf_kernel::{Shape, arc_edge, circle_edge, line_edge, polyline_wire, wire_of};

fn volume(s: &Shape) -> f64 {
    s.properties().expect("properties").volume
}

fn square(z: f64, x0: f64, x1: f64, y0: f64, y1: f64) -> Shape {
    polyline_wire(&[[x0, y0, z], [x1, y0, z], [x1, y1, z], [x0, y1, z]], true).expect("square")
}

fn circle(z: f64, r: f64) -> Shape {
    sf_kernel::circle_wire([0.0, 0.0, z], [0.0, 0.0, 1.0], r).expect("circle")
}

#[test]
fn a_point_at_a_share_of_a_circle_is_that_far_round() {
    let e = circle_edge([1.0, 2.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], 5.0).unwrap();
    for k in 0..8 {
        let f = k as f64 / 8.0;
        let (p, t) = edge_point_at(&e, f).expect("on the edge");
        let a = 2.0 * PI * f;
        let want = [1.0 + 5.0 * a.cos(), 2.0 + 5.0 * a.sin(), 0.0];
        for i in 0..3 {
            assert!((p[i] - want[i]).abs() < 1e-7, "{f}: {p:?} {want:?}");
        }
        // the tangent of a counter-clockwise circle
        assert!((t[0] + a.sin()).abs() < 1e-7 && (t[1] - a.cos()).abs() < 1e-7);
    }
    let line = line_edge([0.0, 0.0, 0.0], [10.0, 0.0, 0.0]).unwrap();
    let (p, _) = edge_point_at(&line, 0.3).unwrap();
    assert!((p[0] - 3.0).abs() < 1e-9);
    assert!(edge_point_at(&square(0.0, 0.0, 1.0, 0.0, 1.0), 0.5).is_none());
}

#[test]
fn a_loft_of_two_circles_is_a_frustum_at_every_continuity() {
    let (r1, r2, h) = (10.0, 6.0, 30.0);
    let want = PI * h * (r1 * r1 + r1 * r2 + r2 * r2) / 3.0;
    let (a, b) = (circle(0.0, r1), circle(h, r2));
    for c in [Continuity::C0, Continuity::C1, Continuity::C2] {
        for ruled in [false, true] {
            let o = LoftOptions {
                solid: true,
                ruled,
                continuity: c,
                ..LoftOptions::default()
            };
            let v = volume(&loft_with(&[&a, &b], o).expect("loft"));
            assert!((v - want).abs() < 1e-6 * want, "{c:?} {ruled}: {v} {want}");
        }
    }
    // a third section in the middle: a smooth loft bulges through it, a ruled one has a kink
    let m = circle(h / 2.0, 12.0);
    let smooth = loft_with(
        &[&a, &m, &b],
        LoftOptions {
            solid: true,
            ..LoftOptions::default()
        },
    )
    .unwrap();
    let ruled = loft_with(
        &[&a, &m, &b],
        LoftOptions {
            solid: true,
            ruled: true,
            ..LoftOptions::default()
        },
    )
    .unwrap();
    let cone = |ra: f64, rb: f64, hh: f64| PI * hh * (ra * ra + ra * rb + rb * rb) / 3.0;
    let vr = cone(r1, 12.0, h / 2.0) + cone(12.0, r2, h / 2.0);
    assert!((volume(&ruled) - vr).abs() < 1e-6 * vr);
    assert!(
        volume(&smooth) > vr,
        "the smooth skin bulges past the straight pieces"
    );
}

#[test]
fn a_closed_loft_of_triangles_round_a_circle_is_a_ring_by_pappus() {
    // a fillet-weld section (legs a along the floor and up a tube of radius r) at 32 places round
    let (r, a) = (15.0, 4.0);
    let n = 32;
    let sections: Vec<Shape> = (0..n)
        .map(|k| {
            let t = 2.0 * PI * k as f64 / n as f64;
            let (c, s) = (t.cos(), t.sin());
            polyline_wire(
                &[
                    [r * c, r * s, 0.0],
                    [(r + a) * c, (r + a) * s, 0.0],
                    [r * c, r * s, a],
                ],
                true,
            )
            .unwrap()
        })
        .collect();
    let refs: Vec<&Shape> = sections.iter().collect();
    let ring = loft_with(
        &refs,
        LoftOptions {
            solid: true,
            closed: true,
            ..LoftOptions::default()
        },
    )
    .expect("closed loft");
    assert!(ring.is_valid());
    // Pappus: area a^2/2 times the path of its centroid, 2 pi (r + a/3)
    let want = a * a / 2.0 * 2.0 * PI * (r + a / 3.0);
    let v = volume(&ring);
    assert!((v - want).abs() < 1e-4 * want, "{v} {want}");
    // two sections cannot close round
    assert!(
        loft_with(
            &refs[..2],
            LoftOptions {
                solid: true,
                closed: true,
                ..LoftOptions::default()
            }
        )
        .is_err()
    );
}

#[test]
fn a_rail_through_a_corner_keeps_that_corner_on_it() {
    // squares 10 at z = 0 and 20 at z = 40 with a corner at the origin; the rail is the z axis
    let rail = wire_of(&[&line_edge([0.0, 0.0, 0.0], [0.0, 0.0, 40.0]).unwrap()]).unwrap();
    let a = square(0.0, 0.0, 10.0, 0.0, 10.0);
    let b = square(40.0, 0.0, 20.0, 0.0, 20.0);
    let body = rail_loft(&[&a, &b], &rail, None, true).expect("rail loft");
    // side 10 + z/4: the volume is the integral of its square
    let want = ((10.0_f64 + 10.0).powi(3) - 10.0_f64.powi(3)) * 4.0 / 3.0;
    assert!((volume(&body) - want).abs() < 1e-6 * want);

    // a curved rail: the corner follows it, so the middle of the arc touches the body
    let arc = arc_edge([0.0, 0.0, 0.0], [8.0, 0.0, 20.0], [0.0, 0.0, 40.0]).unwrap();
    let rail = wire_of(&[&arc]).unwrap();
    let c = square(40.0, 0.0, 10.0, 0.0, 10.0);
    let a10 = square(0.0, 0.0, 10.0, 0.0, 10.0);
    let bent = rail_loft(&[&a10, &c], &rail, None, true).expect("curved rail");
    assert!(bent.is_valid());
    for k in 1..8 {
        let f = k as f64 / 8.0;
        let (p, _) = edge_point_at(&arc, f).unwrap();
        let d = bent.distance_to(p).unwrap();
        assert!(d < 1e-5, "the rail point {p:?} is {d} from the body");
    }
}

#[test]
fn two_rails_scale_the_section_to_reach_the_second_one() {
    // two straight rails: the z axis and a line from (10, 10, 0) out to (20, 20, 40); square
    // sections 10 x 10 at both ends would be a prism, but the far corner must follow the second
    // rail, so the side grows from 10 to 20: the same frustum as before
    let r1 = wire_of(&[&line_edge([0.0, 0.0, 0.0], [0.0, 0.0, 40.0]).unwrap()]).unwrap();
    let r2 = wire_of(&[&line_edge([10.0, 10.0, 0.0], [20.0, 20.0, 40.0]).unwrap()]).unwrap();
    let a = square(0.0, 0.0, 10.0, 0.0, 10.0);
    let b = square(40.0, 0.0, 20.0, 0.0, 20.0);
    let body = rail_loft(&[&a, &b], &r1, Some(&r2), true).expect("two rails");
    let want = ((10.0_f64 + 10.0).powi(3) - 10.0_f64.powi(3)) * 4.0 / 3.0;
    assert!(
        (volume(&body) - want).abs() < 1e-4 * want,
        "{}",
        volume(&body)
    );

    // a bowed second rail: the body follows it all along. The kernel pairs the places of the two
    // rails by their share of length, not by height, so where the bowed rail climbs faster than
    // the straight one the section that should reach it lies a little lower: the skin stays within
    // 0.02 mm of the rail here (an 8.5 mm bow over 40 mm), measured, and is held to 0.03
    let bow = arc_edge([10.0, 10.0, 0.0], [16.0, 16.0, 20.0], [10.0, 10.0, 40.0]).unwrap();
    let r2 = wire_of(&[&bow]).unwrap();
    let top = square(40.0, 0.0, 10.0, 0.0, 10.0);
    let body = rail_loft(&[&a, &top], &r1, Some(&r2), true).expect("bowed rail");
    assert!(body.is_valid());
    for k in 1..8 {
        let (p, _) = edge_point_at(&bow, k as f64 / 8.0).unwrap();
        let d = body.distance_to(p).unwrap();
        assert!(d < 0.03, "{p:?} is {d} from the body");
    }
    // it is fuller than the prism the two squares would make on their own
    assert!(volume(&body) > 4000.0 * 1.5);
}

#[test]
fn a_rail_that_misses_a_section_is_refused_in_plain_words() {
    let a = square(0.0, 0.0, 10.0, 0.0, 10.0);
    let b = square(40.0, 0.0, 10.0, 0.0, 10.0);
    let off = wire_of(&[&line_edge([30.0, 0.0, 0.0], [30.0, 0.0, 40.0]).unwrap()]).unwrap();
    let e = rail_loft(&[&a, &b], &off, None, true).unwrap_err();
    assert!(e.0.contains("does not pass through section 1"), "{e}");
    let short = wire_of(&[&line_edge([0.0, 0.0, 0.0], [0.0, 0.0, 20.0]).unwrap()]).unwrap();
    let e = rail_loft(&[&a, &b], &short, None, true).unwrap_err();
    assert!(e.0.contains("does not pass through section 2"), "{e}");
    assert!(rail_loft(&[&a], &off, None, true).is_err());
}
