#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The pure parts of the shape analysis, on their own: the draft formula, the ray caster
//! (checked against testing every triangle), the sample points and the zebra stripe coordinate.

use sf_analysis::inspect::curve::{zebra_coordinate, zebra_light};
use sf_analysis::inspect::draft::{axis_of, draft_deg};
use sf_analysis::inspect::ray::{Bvh, hit_triangle, sample_points, triangle_area};

type V = [f64; 3];

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

#[test]
fn draft_is_ninety_minus_the_angle_between_normal_and_pull() {
    let z = [0.0, 0.0, 1.0];
    // a vertical wall, a flat top, a flat bottom
    assert!(close(draft_deg([1.0, 0.0, 0.0], z, false), 0.0));
    assert!(close(draft_deg(z, z, false), 90.0));
    assert!(close(draft_deg([0.0, 0.0, -1.0], z, false), -90.0));
    // a wall tilted 5 degrees upward: the angle to the pull is 85, the draft 5
    let a = 5.0_f64.to_radians();
    assert!(close(draft_deg([a.cos(), 0.0, a.sin()], z, false), 5.0));
    // tilted downward: -5, and with the pull both ways +5
    assert!(close(draft_deg([a.cos(), 0.0, -a.sin()], z, false), -5.0));
    assert!(close(draft_deg([a.cos(), 0.0, -a.sin()], z, true), 5.0));
    // lengths do not matter, no length is not a number
    assert!(close(
        draft_deg([0.0, 0.0, 7.0], [0.0, 0.0, 0.5], false),
        90.0
    ));
    assert!(draft_deg([0.0; 3], z, false).is_nan());
    // 45 degrees is 45
    let d = 0.5_f64.sqrt();
    assert!(close(draft_deg([d, 0.0, d], z, false), 45.0));
    assert_eq!(axis_of("-Z"), Some([0.0, 0.0, -1.0]));
    assert_eq!(axis_of("+x"), Some([1.0, 0.0, 0.0]));
    assert_eq!(axis_of("w"), None);
}

/// A small deterministic pseudo-random generator.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 33) as f64) / f64::from(1u32 << 31)
    }
}

#[test]
fn the_bvh_finds_the_same_nearest_hit_as_testing_every_triangle() {
    let mut g = Lcg(7);
    let tris: Vec<[V; 3]> = (0..400)
        .map(|_| {
            let c = [g.next() * 100.0, g.next() * 100.0, g.next() * 100.0];
            let mut p = |_: usize| {
                [
                    c[0] + g.next() * 40.0,
                    c[1] + g.next() * 40.0,
                    c[2] + g.next() * 40.0,
                ]
            };
            [p(0), p(1), p(2)]
        })
        .collect();
    let bvh = Bvh::new(&tris);
    let (mut hits, mut multi) = (0, 0);
    for _ in 0..300 {
        let o = [g.next() * 100.0, g.next() * 100.0, g.next() * 100.0];
        let d = [g.next() - 0.5, g.next() - 0.5, g.next() - 0.5];
        let want = tris
            .iter()
            .enumerate()
            .filter_map(|(i, t)| hit_triangle(o, d, t).filter(|t| *t > 1e-7).map(|t| (t, i)))
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let got = bvh.nearest(o, d, 1e-7, None);
        let many = tris
            .iter()
            .filter(|t| hit_triangle(o, d, t).is_some_and(|t| t > 1e-7))
            .count();
        multi += usize::from(many > 1);
        match (want, got) {
            (None, None) => {}
            (Some(w), Some(g)) => {
                hits += 1;
                assert!((w.0 - g.0).abs() < 1e-9, "{w:?} vs {g:?}");
            }
            other => panic!("disagree: {other:?}"),
        }
    }
    assert!(
        multi > 50,
        "rays that meet several triangles ({multi}) make the order matter"
    );
    assert!(hits > 100, "the test must have rays that hit ({hits})");
}

#[test]
fn a_ray_hits_a_triangle_where_the_plane_formula_says() {
    let tri = [[0.0, 0.0, 5.0], [10.0, 0.0, 5.0], [0.0, 10.0, 5.0]];
    // straight down from (2, 2, 20) meets the plane z = 5 after 15
    let t = hit_triangle([2.0, 2.0, 20.0], [0.0, 0.0, -1.0], &tri).unwrap();
    assert!(close(t, 15.0));
    // outside the triangle, parallel to it
    assert!(hit_triangle([9.0, 9.0, 20.0], [0.0, 0.0, -1.0], &tri).is_none());
    assert!(hit_triangle([2.0, 2.0, 20.0], [1.0, 0.0, 0.0], &tri).is_none());
    // slanted at 60 degrees from the plane: the distance is height / sin(60)
    let d = [
        60.0_f64.to_radians().cos(),
        0.0,
        -60.0_f64.to_radians().sin(),
    ];
    let t = hit_triangle([0.5, 2.0, 15.0], d, &tri).unwrap();
    assert!(close(t, 10.0 / 60.0_f64.to_radians().sin()));
}

#[test]
fn sample_points_are_inside_the_triangle_and_there_are_four_to_the_levels() {
    let tri = [[0.0, 0.0, 0.0], [12.0, 0.0, 0.0], [0.0, 6.0, 0.0]];
    for levels in 0..4u32 {
        let pts = sample_points(&tri, levels);
        assert_eq!(pts.len(), 4usize.pow(levels));
        for p in &pts {
            // x/12 + y/6 < 1 and both positive: inside
            assert!(
                p[0] > 0.0 && p[1] > 0.0 && p[0] / 12.0 + p[1] / 6.0 < 1.0,
                "{p:?}"
            );
        }
    }
    // level 0 is the centroid
    let c = sample_points(&tri, 0)[0];
    assert!(close(c[0], 4.0) && close(c[1], 2.0));
    assert!(close(triangle_area(&tri), 36.0));
    // the average of the samples is the centroid at any level
    let pts = sample_points(&tri, 2);
    let mx = pts.iter().map(|p| p[0]).sum::<f64>() / pts.len() as f64;
    assert!(close(mx, 4.0));
}

#[test]
fn the_zebra_coordinate_reflects_the_view_ray_about_the_normal() {
    // looking straight down -z at a flat floor (normal +z): the reflection goes straight back up,
    // so the coordinate along z is stripes / 2 * 1
    let c = zebra_coordinate(
        [0.0; 3],
        [0.0, 0.0, 1.0],
        [0.0, 0.0, 50.0],
        [0.0, 0.0, 1.0],
        12.0,
    );
    assert!(close(c, 6.0));
    // a mirror tilted 22.5 degrees turns the reflection by 45 degrees: sin 45 along x
    let a = 22.5_f64.to_radians();
    let n = [a.sin(), 0.0, a.cos()];
    let c = zebra_coordinate([0.0; 3], n, [0.0, 0.0, 50.0], [1.0, 0.0, 0.0], 4.0);
    assert!(
        close(c.abs(), 0.5 * 4.0 * 45.0_f64.to_radians().sin()),
        "{c}"
    );
    // the stripes alternate every half period
    assert!(zebra_light(0.2) && !zebra_light(0.7) && zebra_light(1.2) && zebra_light(-0.8));
}
