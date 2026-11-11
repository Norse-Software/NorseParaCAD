#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F8, step 2): what a view of a simple solid must look like.

use sf_drawing::hlr::{
    camera, cut_behind, cut_faces, orientation, project, project_with, to_paper,
};
use sf_kernel::{Shape, box_shape, cylinder, extrude, planar_face, spline_edge, wire_of};

fn init() {
    sf_kernel::init();
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn kinds(p: &sf_drawing::Projection, k: &str) -> usize {
    p.lines.iter().filter(|l| l.kind == k).count()
}

const FRONT: ([f64; 3], [f64; 3]) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);
const TOP: ([f64; 3], [f64; 3]) = ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]);

fn view(s: &Shape, d: ([f64; 3], [f64; 3]), hidden: bool) -> sf_drawing::Projection {
    project(Some(s), d.0, d.1, hidden, false, &[])
}

#[test]
fn the_front_looks_along_y_with_z_up() {
    let c = camera(FRONT.0, FRONT.1);
    assert_eq!(
        (c.out, c.x, c.y),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0])
    );
    // x across the page to the right, y up it, whatever the point is
    assert_eq!(to_paper([5.0, 99.0, 7.0], &c, (1.0, 2.0)), (4.0, 5.0));
    // the top looks down: x across, model Y up the page
    let (d, u) = orientation("top").unwrap();
    let t = camera(d, u);
    assert_eq!(to_paper([5.0, 9.0, 7.0], &t, (0.0, 0.0)), (5.0, 9.0));
    // an up that points along the view is replaced, and the frame stays square
    let s = camera([0.0, 0.0, 1.0], [0.0, 0.0, 1.0]);
    let dot = |a: [f64; 3], b: [f64; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    assert!(near(dot(s.x, s.out), 0.0) && near(dot(s.y, s.out), 0.0) && near(dot(s.x, s.y), 0.0));
    assert!(orientation("sideways").is_none());
}

#[test]
fn a_box_seen_square_on_is_a_rectangle() {
    init();
    // 40 wide, 20 deep, 10 tall, standing away from the origin
    let b = box_shape(40.0, 20.0, 10.0, [100.0, -30.0, 50.0], false).unwrap();
    let p = view(&b, FRONT, true);
    assert!(p.ok());
    assert_eq!((p.width(), p.height()), (40.0, 10.0));
    assert!(near(p.bounds.0, -20.0) && near(p.bounds.3, 5.0));
    // centred on the geometry, with what was taken off kept: front x = model x, y = model z
    assert!(
        near(p.centre.0, 120.0) && near(p.centre.1, 55.0),
        "{:?}",
        p.centre
    );
    // four visible edges, and nothing hidden (the back edges lie behind the front ones)
    assert_eq!(kinds(&p, "visible"), 4);
    let total: f64 = p
        .lines
        .iter()
        .filter(|l| l.kind == "visible")
        .map(|l| {
            l.points
                .windows(2)
                .map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1))
                .sum::<f64>()
        })
        .sum();
    assert!(near(total, 2.0 * (40.0 + 10.0)));
    // from the top it is 40 by 20, and from the right 20 by 10
    let top = view(&b, TOP, true);
    assert_eq!((top.width(), top.height()), (40.0, 20.0));
    let right = view(&b, ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]), true);
    assert_eq!((right.width(), right.height()), (20.0, 10.0));
    // from a corner the three visible faces show nine edges, three more behind
    let iso = ([-1.0, 1.0, -1.0], [0.0, 0.0, 1.0]);
    assert_eq!(
        (
            kinds(&view(&b, iso, true), "visible"),
            kinds(&view(&b, iso, true), "hidden")
        ),
        (9, 3)
    );
    assert_eq!(kinds(&view(&b, iso, false), "hidden"), 0);
}

#[test]
fn a_hole_is_hidden_from_the_side_and_round_from_the_end() {
    init();
    let plate = box_shape(60.0, 40.0, 10.0, [0.0, 0.0, 0.0], false).unwrap();
    let pin = cylinder(6.0, 12.0, [30.0, 20.0, -1.0], [0.0, 0.0, 1.0]).unwrap();
    let drilled = sf_kernel::boolean(&plate, &pin, sf_kernel::BoolOp::Cut).unwrap();
    // from the front the hole is behind the face: its two sides show as dashed lines, 10 tall,
    // 6 either side of the middle (its rims are edge-on lines too)
    let side = view(&drilled, FRONT, true);
    let sides: Vec<_> = side
        .lines
        .iter()
        .filter(|l| {
            l.kind == "hidden"
                && l.points[0].0.abs() < 10.0
                && near(l.points[0].0, l.points[l.points.len() - 1].0)
        })
        .map(|l| {
            (
                l.points[0].0,
                (l.points[0].1 - l.points[l.points.len() - 1].1).abs(),
            )
        })
        .collect();
    assert_eq!(sides.len(), 2, "{sides:?}");
    assert!(
        sides
            .iter()
            .all(|s| near(s.0.abs(), 6.0) && near(s.1, 10.0)),
        "{sides:?}"
    );
    assert_eq!(kinds(&view(&drilled, FRONT, false), "hidden"), 0);
    // from the top the hole is a circle of radius 6 about its own centre
    let top = view(&drilled, TOP, true);
    let round: Vec<_> = top
        .lines
        .iter()
        .filter(|l| l.kind == "visible" && l.points.len() > 8)
        .collect();
    assert!(!round.is_empty());
    for l in round {
        for p in &l.points {
            // the plate's middle is the view's middle, so the hole is at (0, 0)
            assert!(near(p.0.hypot(p.1), 6.0), "{p:?}");
        }
    }
}

#[test]
fn a_cylinder_has_a_silhouette_and_a_seam() {
    init();
    let c = cylinder(10.0, 30.0, [0.0, 0.0, 0.0], [0.0, 0.0, 1.0]).unwrap();
    let p = view(&c, FRONT, true);
    assert_eq!((p.width(), p.height()), (20.0, 30.0));
    // one side of the round body is its silhouette, the other the seam of the surface
    assert_eq!(kinds(&p, "outline"), 1);
    assert!(
        p.lines
            .iter()
            .any(|l| l.kind == "visible" && l.points.len() == 2 && near(l.points[0].0, 10.0))
    );
}

#[test]
fn nothing_to_draw_is_said() {
    let p = project(None, FRONT.0, FRONT.1, true, false, &[]);
    assert_eq!(p.error, "there is no geometry to draw");
    assert!(p.lines.is_empty());
}

#[test]
fn a_smooth_curve_keeps_its_shape() {
    init();
    // a block with a wavy side: 30 long, the curve bowing 5 mm
    let pts = [
        [0.0, 0.0, 0.0],
        [10.0, 5.0, 0.0],
        [20.0, 0.0, 0.0],
        [30.0, 5.0, 0.0],
    ];
    let curve = spline_edge(&pts).unwrap();
    let back = sf_kernel::line_edge([30.0, 5.0, 0.0], [30.0, -10.0, 0.0]).unwrap();
    let bottom = sf_kernel::line_edge([30.0, -10.0, 0.0], [0.0, -10.0, 0.0]).unwrap();
    let left = sf_kernel::line_edge([0.0, -10.0, 0.0], [0.0, 0.0, 0.0]).unwrap();
    let wire = wire_of(&[&curve, &back, &bottom, &left]).unwrap();
    let face = planar_face([0.0; 3], [0.0, 0.0, 1.0], &wire, &[]).unwrap();
    let solid = extrude(&face, [0.0, 0.0, 1.0], 8.0).unwrap();
    let top = project_with(Some(&solid), TOP.0, TOP.1, false, false, &[], true);
    let wavy: Vec<_> = top
        .lines
        .iter()
        .filter(|l| l.kind == "visible" && l.points.len() > 2)
        .collect();
    assert!(!wavy.is_empty(), "the curve is more than a chord");
    let n: usize = wavy.iter().map(|l| l.points.len()).sum();
    assert!(n > 20, "{n} points");
    for l in wavy {
        for p in &l.points {
            let at = [p.0 + top.centre.0, p.1 + top.centre.1, 8.0];
            assert!(
                solid.distance_to(at).unwrap() < 1e-4,
                "{p:?} is off the solid"
            );
        }
    }
    // the old program drew a chord there
    let chord = project_with(Some(&solid), TOP.0, TOP.1, false, false, &[], false);
    assert!(chord.lines.iter().all(|l| l.points.len() <= 2));
}

#[test]
fn a_cut_leaves_the_part_behind_the_plane_and_the_face_the_knife_made() {
    init();
    let b = box_shape(40.0, 20.0, 10.0, [0.0, 0.0, 0.0], false).unwrap();
    // the plane x = 15 with its normal along +x keeps what is at x < 15
    let cut = cut_behind(&b, [15.0, 0.0, 0.0], [1.0, 0.0, 0.0]).unwrap();
    assert!(near(cut.properties().unwrap().volume, 15.0 * 20.0 * 10.0));
    let faces = cut_faces(&cut, [15.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1e-4);
    assert_eq!(faces.len(), 1);
    assert!(near(faces[0].area().unwrap(), 200.0));
    // the other way round keeps the other part
    let other = cut_behind(&b, [15.0, 0.0, 0.0], [-1.0, 0.0, 0.0]).unwrap();
    assert!(near(other.properties().unwrap().volume, 25.0 * 200.0));
    // a plane that misses the part leaves nothing (as the old program did, an empty result is
    // still a result)
    assert!(
        cut_behind(&b, [-5.0, 0.0, 0.0], [1.0, 0.0, 0.0]).is_none_or(|c| c
            .properties()
            .unwrap()
            .volume
            < 1e-9)
    );
    // no cut face where the plane touches nothing
    assert!(cut_faces(&cut, [3.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1e-4).is_empty());
    // a plane through the middle of a part that is not cut: the faces whose middle lies in it
    // are not the knife's, they only look the same way askew
    assert!(cut_faces(&b, [20.0, 0.0, 0.0], [1.0, 0.0, 0.0], 1e-4).is_empty());
    // seen along the normal, the face is the hatch outline: a rectangle 20 by 10
    let view = project(
        Some(&cut),
        [-1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
        true,
        false,
        &faces,
    );
    let hatch: Vec<_> = view.lines.iter().filter(|l| l.kind == "cut").collect();
    assert_eq!(hatch.len(), 1);
    assert!(hatch[0].points.len() >= 4);
    // each corner once: where one edge ends the next begins, and that is one point of the outline
    assert!(
        hatch[0]
            .points
            .windows(2)
            .all(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1) > 1e-9)
    );
    let xs: Vec<f64> = hatch[0].points.iter().map(|p| p.0).collect();
    let ys: Vec<f64> = hatch[0].points.iter().map(|p| p.1).collect();
    let span = |v: &[f64]| {
        v.iter().cloned().fold(f64::MIN, f64::max) - v.iter().cloned().fold(f64::MAX, f64::min)
    };
    assert!(near(span(&xs), 20.0) && near(span(&ys), 10.0));
}
