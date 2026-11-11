#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Surface modelling in the kernel (F13.6): the expected areas and volumes are worked out here
//! from the sizes of a box.

use sf_kernel::surface::{extend, free_edges, patch, solid_of, stitch, thicken};
use sf_kernel::{Shape, box_shape, compound};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

fn the_box() -> Shape {
    sf_kernel::init();
    box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap()
}

/// The face of the box whose centre is at this point.
fn face_at(b: &Shape, c: [f64; 3]) -> Shape {
    b.faces()
        .unwrap()
        .into_iter()
        .find(|f| {
            let m = f.centre().unwrap();
            (0..3).all(|k| (m[k] - c[k]).abs() < 1e-9)
        })
        .unwrap()
}

#[test]
fn six_loose_faces_of_a_box_are_stitched_into_a_closed_solid_with_its_volume() {
    let b = the_box();
    // copies of the faces, each on its own: they share no edges until they are stitched
    let faces: Vec<Shape> = b
        .faces()
        .unwrap()
        .iter()
        .map(|f| sf_kernel::translate(f, [0.0, 0.0, 1e-9]).unwrap())
        .collect();
    assert_eq!(faces.len(), 6);
    let loose = compound(&faces.iter().collect::<Vec<_>>());
    // loose faces: every edge of every face is open, 4 per face
    assert_eq!(free_edges(&loose), 24);
    let shell = stitch(&loose, 1e-6).unwrap();
    assert_eq!(free_edges(&shell), 0);
    let solid = solid_of(&shell).unwrap();
    let p = solid.properties().unwrap();
    assert!(near(p.volume, 10.0 * 20.0 * 30.0), "{}", p.volume);
    assert_eq!(p.solids, 1);
}

#[test]
fn five_faces_leave_the_top_open_and_are_refused_as_a_solid_with_the_count() {
    let b = the_box();
    let five: Vec<Shape> = b
        .faces()
        .unwrap()
        .into_iter()
        .filter(|f| f.centre().unwrap()[2] < 29.0)
        .collect();
    assert_eq!(five.len(), 5);
    let shell = stitch(&compound(&five.iter().collect::<Vec<_>>()), 1e-6).unwrap();
    // the four edges round the missing top
    assert_eq!(free_edges(&shell), 4);
    let e = solid_of(&shell).unwrap_err().to_string();
    assert!(e.contains("not closed") && e.contains('4'), "{e}");
}

#[test]
fn a_patch_fills_the_loop_of_the_top_edges_with_the_area_of_the_top() {
    let b = the_box();
    let top = face_at(&b, [5.0, 10.0, 30.0]);
    let edges = top.edges().unwrap();
    let loop_ = compound(&edges.iter().collect::<Vec<_>>());
    let p = patch(&loop_).unwrap();
    assert!(near(p.properties().unwrap().area, 10.0 * 20.0));
    // and the patch closes the open box again
    let mut five: Vec<Shape> = b
        .faces()
        .unwrap()
        .into_iter()
        .filter(|f| f.centre().unwrap()[2] < 29.0)
        .collect();
    five.push(p);
    let shell = stitch(&compound(&five.iter().collect::<Vec<_>>()), 1e-4).unwrap();
    let solid = solid_of(&shell).unwrap();
    assert!(near(solid.properties().unwrap().volume, 6000.0));
    // two edges are not a loop
    let two = compound(&edges.iter().take(2).collect::<Vec<_>>());
    assert!(patch(&two).is_err());
}

#[test]
fn a_flat_face_extended_by_five_grows_five_past_every_edge() {
    let b = the_box();
    let top = face_at(&b, [5.0, 10.0, 30.0]);
    let grown = extend(&top, 5.0).unwrap();
    // 10 x 20 becomes 20 x 30
    assert!(near(grown.properties().unwrap().area, 20.0 * 30.0));
    assert!(extend(&top, 0.0).is_err());
}

#[test]
fn a_surface_given_a_thickness_is_a_solid_of_area_times_thickness() {
    let b = the_box();
    let top = face_at(&b, [5.0, 10.0, 30.0]);
    let slab = thicken(&top, 3.0).unwrap();
    let p = slab.properties().unwrap();
    assert!(near(p.volume, 10.0 * 20.0 * 3.0), "{}", p.volume);
    assert_eq!(p.solids, 1);
    // two faces sharing an edge thicken together into one solid
    let side = face_at(&b, [10.0, 10.0, 15.0]);
    let l = compound(&[&top, &side]);
    let both = thicken(&l, 2.0).unwrap();
    assert!(both.properties().unwrap().volume > 10.0 * 20.0 * 2.0);
    // a solid is not a surface
    assert!(thicken(&b, 2.0).is_err());
}
