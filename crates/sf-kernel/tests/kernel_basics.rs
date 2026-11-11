#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tests that need no Python reference: textbook values, and how the kernel
//! behaves at its edges. They guard against a fault in the reference as well
//! as in the bridge.

use std::f64::consts::PI;

use sf_kernel::{BoolOp, Kind, Shape};

const Z: [f64; 3] = [0.0, 0.0, 1.0];
const O: [f64; 3] = [0.0; 3];

fn near(got: f64, want: f64) -> bool {
    (got - want).abs() <= 1e-9 * want.abs().max(1.0)
}

fn setup() {
    sf_kernel::init();
}

#[test]
fn primitives_have_the_textbook_volume_and_area() {
    setup();
    let (r, h) = (7.5, 40.0);
    let c = sf_kernel::cylinder(r, h, O, Z)
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(c.volume, PI * r * r * h),
        "cylinder volume {}",
        c.volume
    );
    assert!(
        near(c.area, 2.0 * PI * r * (r + h)),
        "cylinder area {}",
        c.area
    );

    let s = sf_kernel::sphere(12.5, [3.0, 4.0, 5.0])
        .unwrap()
        .properties()
        .unwrap();
    assert!(near(s.volume, 4.0 / 3.0 * PI * 12.5_f64.powi(3)));
    assert!(near(s.area, 4.0 * PI * 12.5 * 12.5));
    assert!(near(s.centre[0], 3.0) && near(s.centre[1], 4.0) && near(s.centre[2], 5.0));

    let (big, small) = (20.0, 4.0);
    let t = sf_kernel::torus(big, small, O, Z)
        .unwrap()
        .properties()
        .unwrap();
    assert!(near(t.volume, 2.0 * PI * PI * big * small * small));
    assert!(near(t.area, 4.0 * PI * PI * big * small));

    let (r1, r2, h) = (10.0, 4.0, 30.0);
    let k = sf_kernel::cone(r1, r2, h, O, Z)
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(k.volume, PI * h / 3.0 * (r1 * r1 + r1 * r2 + r2 * r2)),
        "frustum volume {}",
        k.volume
    );

    let b = sf_kernel::box_shape(10.0, 20.0, 30.0, O, false)
        .unwrap()
        .properties()
        .unwrap();
    assert!(near(b.volume, 6000.0) && near(b.area, 2.0 * (200.0 + 300.0 + 600.0)));
    assert_eq!((b.faces, b.edges, b.vertices, b.solids), (6, 12, 8, 1));
}

#[test]
fn a_box_is_centred_when_asked() {
    setup();
    let b = sf_kernel::box_shape(10.0, 20.0, 30.0, [100.0, 0.0, 0.0], true)
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(b.centre[0], 100.0) && near(b.centre[1], 0.0) && near(b.centre[2], 0.0),
        "{:?}",
        b.centre
    );
}

#[test]
fn a_hole_removes_exactly_the_cylinder_it_cuts() {
    setup();
    let plate = sf_kernel::box_shape(100.0, 60.0, 10.0, O, false).unwrap();
    let hole = sf_kernel::cylinder(6.0, 30.0, [30.0, 30.0, -5.0], Z).unwrap();
    let cut = sf_kernel::boolean(&plate, &hole, BoolOp::Cut)
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(cut.volume, 60000.0 - PI * 36.0 * 10.0),
        "{}",
        cut.volume
    );
    assert_eq!(cut.faces, 7);
}

#[test]
fn a_full_revolve_of_a_rectangle_is_a_tube() {
    setup();
    let profile = sf_kernel::polygon_face(&[
        [10.0, 0.0, 0.0],
        [20.0, 0.0, 0.0],
        [20.0, 0.0, 15.0],
        [10.0, 0.0, 15.0],
    ])
    .unwrap();
    let tube = sf_kernel::revolve(&profile, O, Z, 360.0)
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(tube.volume, PI * (400.0 - 100.0) * 15.0),
        "{}",
        tube.volume
    );
}

#[test]
fn a_chamfer_removes_a_known_wedge() {
    setup();
    let b = sf_kernel::box_shape(40.0, 30.0, 20.0, O, false).unwrap();
    let edge_len = b.edges().unwrap()[0].length().unwrap();
    let d = 5.0;
    let after = sf_kernel::chamfer(&b, &[0], d)
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(after.volume, 24000.0 - 0.5 * d * d * edge_len),
        "{}",
        after.volume
    );
}

#[test]
fn a_fillet_removes_the_area_between_corner_and_arc() {
    setup();
    let b = sf_kernel::box_shape(40.0, 30.0, 20.0, O, false).unwrap();
    let edge_len = b.edges().unwrap()[0].length().unwrap();
    let r = 4.0;
    let after = sf_kernel::fillet(&b, &[0], r)
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(after.volume, 24000.0 - (1.0 - PI / 4.0) * r * r * edge_len),
        "{}",
        after.volume
    );
}

#[test]
fn an_open_shell_keeps_the_wall_volume() {
    setup();
    let b = sf_kernel::box_shape(40.0, 30.0, 20.0, O, false).unwrap();
    let hollow = sf_kernel::shell(&b, &[5], 2.0)
        .unwrap()
        .properties()
        .unwrap();
    assert!(hollow.volume < 24000.0 && hollow.volume > 0.0);
    // the inside is a 36 x 26 x 18 box left open on one face
    assert!(
        near(hollow.volume, 24000.0 - 36.0 * 26.0 * 18.0),
        "{}",
        hollow.volume
    );
}

#[test]
fn transforms_move_and_scale_as_expected() {
    setup();
    let b = sf_kernel::box_shape(10.0, 20.0, 30.0, O, false).unwrap();
    let moved = sf_kernel::translate(&b, [100.0, -50.0, 7.0])
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(moved.centre[0], 105.0) && near(moved.centre[1], -40.0) && near(moved.centre[2], 22.0)
    );
    let big = sf_kernel::scale(&b, 2.0, O).unwrap().properties().unwrap();
    assert!(near(big.volume, 6000.0 * 8.0));
    let turned = sf_kernel::rotate(&b, O, Z, 90.0)
        .unwrap()
        .properties()
        .unwrap();
    assert!(
        near(turned.centre[0], -10.0) && near(turned.centre[1], 5.0),
        "{:?}",
        turned.centre
    );
    let mirrored = sf_kernel::mirror(&b, O, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
        .unwrap()
        .properties()
        .unwrap();
    assert!(near(mirrored.centre[0], -5.0), "{:?}", mirrored.centre);
}

#[test]
fn brep_text_round_trips_without_loss() {
    setup();
    let plate = sf_kernel::box_shape(100.0, 60.0, 10.0, O, false).unwrap();
    let hole = sf_kernel::cylinder(6.0, 30.0, [30.0, 30.0, -5.0], Z).unwrap();
    let part = sf_kernel::boolean(&plate, &hole, BoolOp::Cut).unwrap();
    let text = part.to_brep().unwrap();
    assert!(
        text.starts_with("DBRep_DrawableShape") || text.contains("CASCADE Topology"),
        "{}",
        &text[..40.min(text.len())]
    );
    let back = Shape::from_brep(&text).unwrap();
    let (a, b) = (part.properties().unwrap(), back.properties().unwrap());
    assert!(near(a.volume, b.volume) && near(a.area, b.area));
    assert_eq!(
        (a.faces, a.edges, a.vertices, a.solids),
        (b.faces, b.edges, b.vertices, b.solids)
    );
    // the same faces in the same order, which naming relies on
    for (x, y) in part
        .faces()
        .unwrap()
        .iter()
        .zip(back.faces().unwrap().iter())
    {
        let (cx, cy) = (x.centre().unwrap(), y.centre().unwrap());
        assert!((0..3).all(|i| near(cx[i], cy[i])));
    }
    assert!(Shape::from_brep("this is not a shape").is_err());
    assert!(Shape::null().to_brep().is_err());
}

#[test]
fn null_shapes_are_handled_not_crashed_on() {
    setup();
    let nothing = Shape::null();
    assert!(nothing.is_null());
    assert_eq!(nothing.kind(), None);
    assert_eq!(nothing.count(Kind::Face), 0);
    assert!(nothing.pieces().is_empty());
    assert!(!nothing.is_valid());
    let b = sf_kernel::box_shape(1.0, 1.0, 1.0, O, false).unwrap();
    // with nothing to combine with, the other one is the answer
    assert!(
        sf_kernel::boolean(&nothing, &b, BoolOp::Cut)
            .unwrap()
            .same_as(&b)
    );
    assert!(
        sf_kernel::boolean(&b, &nothing, BoolOp::Join)
            .unwrap()
            .same_as(&b)
    );
    assert!(sf_kernel::fuse_all(&[&nothing]).is_none());
    assert!(sf_kernel::fuse_all(&[&nothing, &b]).unwrap().same_as(&b));
    assert!(
        b.sub(Kind::Face, 6).is_err(),
        "an index past the end must be an error"
    );
    assert!(
        sf_kernel::fillet(&b, &[99], 0.1).is_err(),
        "an edge that does not exist must be an error"
    );
}

#[test]
fn sameness_is_about_the_shape_not_how_it_looks() {
    setup();
    let a = sf_kernel::box_shape(1.0, 1.0, 1.0, O, false).unwrap();
    let b = sf_kernel::box_shape(1.0, 1.0, 1.0, O, false).unwrap();
    assert!(a.same_as(&a.clone()));
    assert!(!a.same_as(&b), "two boxes built separately are two shapes");
    let c1 = sf_kernel::compound(&[&a]);
    let c2 = sf_kernel::compound(&[&a]);
    assert!(
        c1.same_as(&c2),
        "a fresh compound of the same body is the same body"
    );
}

#[test]
fn the_kernel_is_thread_safe_to_use_from_many_threads() {
    setup();
    let handles: Vec<_> = (0..8)
        .map(|i| {
            std::thread::spawn(move || {
                let b =
                    sf_kernel::box_shape(10.0 + f64::from(i), 20.0, 30.0, [0.0; 3], false).unwrap();
                let h =
                    sf_kernel::cylinder(3.0, 100.0, [5.0, 10.0, -10.0], [0.0, 0.0, 1.0]).unwrap();
                let cut = sf_kernel::boolean(&b, &h, BoolOp::Cut).unwrap();
                cut.properties().unwrap().volume
            })
        })
        .collect();
    for (i, h) in handles.into_iter().enumerate() {
        let want = (10.0 + i as f64) * 20.0 * 30.0 - PI * 9.0 * 30.0;
        assert!(near(h.join().unwrap(), want));
    }
}
