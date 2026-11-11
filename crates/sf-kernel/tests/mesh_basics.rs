#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Meshing checks that need no Python reference: the triangles must form the
//! surface they were made from, wound outwards, with unit normals. These guard
//! against a fault in the reference as well as in the bridge.

mod common;

use common::{build, close};
use sf_kernel::{BoolOp, Kind, Shape, mesh};

fn setup() {
    sf_kernel::init();
}

#[test]
fn a_box_is_twelve_triangles_on_twenty_four_nodes() {
    setup();
    let b = sf_kernel::box_shape(10.0, 20.0, 30.0, [0.0; 3], false).unwrap();
    let m = mesh::mesh_data(&b, None).unwrap();
    assert_eq!((m.triangle_count(), m.node_count()), (12, 24));
    assert_eq!(m.faces.len(), 6);
    assert!(close(m.area(), 2.0 * (200.0 + 300.0 + 600.0)));
}

#[test]
fn the_triangles_enclose_the_volume_of_the_solid() {
    setup();
    // winding is right on every face only if the divergence theorem gives the volume
    for name in [
        "box",
        "shell_open_top",
        "extrude_lshape",
        "join_seam_unified",
    ] {
        let shape = build(name);
        let m = mesh::mesh_data(&shape, None).unwrap();
        let exact = shape.properties().unwrap().volume;
        assert!(
            (m.signed_volume() - exact).abs() <= 1e-9 * exact,
            "{name}: mesh volume {} vs {exact}",
            m.signed_volume()
        );
    }
    for name in [
        "cylinder",
        "sphere",
        "torus",
        "cone_point",
        "cut_hole",
        "fillet_top_edges",
        "two_holes_then_boss",
    ] {
        let shape = build(name);
        let m = mesh::mesh_data(&shape, None).unwrap();
        let p = shape.properties().unwrap();
        // a curved surface is approximated by flat triangles that never dip more
        // than the mesher reports, so the volume can be off by at most the
        // surface area times that
        let allowed = p.area * m.max_deflection();
        assert!(
            (m.signed_volume() - p.volume).abs() <= allowed,
            "{name}: mesh volume {} vs {} (allowed {allowed})",
            m.signed_volume(),
            p.volume
        );
    }
}

#[test]
fn normals_are_unit_and_point_the_way_the_triangles_face() {
    setup();
    for name in [
        "box",
        "cylinder",
        "sphere",
        "torus",
        "cut_hole",
        "shell_open_top",
        "mirror",
    ] {
        let shape = build(name);
        let m = mesh::mesh_data(&shape, None).unwrap();
        for (fi, face) in m.faces.iter().enumerate() {
            let face = face
                .as_ref()
                .unwrap_or_else(|| panic!("{name} face {fi} has no mesh"));
            assert_eq!(face.positions.len(), face.normals.len());
            assert!(
                face.indices
                    .iter()
                    .all(|&i| (i as usize) < face.node_count()),
                "{name}: index out of range"
            );
            for n in face.normals.as_chunks::<3>().0 {
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                assert!((len - 1.0).abs() < 1e-9, "{name}: normal of length {len}");
            }
            // the triangle's own normal and the node normals agree in direction. A
            // triangle with no area (OpenCASCADE makes a few at the poles of a
            // sphere) has no direction, so it is counted apart and kept few.
            let (mut agree, mut flat, mut total) = (0usize, 0usize, 0usize);
            for (t, tri) in face.triangles().enumerate() {
                let (a, b, c) = (tri[0], tri[1], tri[2]);
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let g = [
                    u[1] * v[2] - u[2] * v[1],
                    u[2] * v[0] - u[0] * v[2],
                    u[0] * v[1] - u[1] * v[0],
                ];
                let k = face.indices[t * 3] as usize * 3;
                let n = &face.normals[k..k + 3];
                let twice_area = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
                if twice_area < 1e-9 {
                    flat += 1;
                } else if g[0] * n[0] + g[1] * n[1] + g[2] * n[2] > 0.0 {
                    agree += 1;
                }
                total += 1;
            }
            assert_eq!(
                agree + flat,
                total,
                "{name} face {fi}: {} of {total} triangles wind against their normals",
                total - agree - flat
            );
            assert!(
                flat * 500 <= total,
                "{name} face {fi}: {flat} of {total} triangles have no area"
            );
        }
    }
}

#[test]
fn a_placed_part_is_drawn_where_it_is_placed() {
    setup();
    let b = sf_kernel::box_shape(10.0, 10.0, 10.0, [0.0; 3], false).unwrap();
    let moved = sf_kernel::translate(&b, [100.0, 0.0, 0.0]).unwrap();
    let m = mesh::mesh_data(&moved, None).unwrap();
    let xs: Vec<f64> = m
        .faces
        .iter()
        .flatten()
        .flat_map(|f| f.positions.as_chunks::<3>().0.iter().map(|p| p[0]))
        .collect();
    let (lo, hi) = (
        xs.iter().copied().fold(f64::MAX, f64::min),
        xs.iter().copied().fold(f64::MIN, f64::max),
    );
    assert!(
        (lo - 100.0).abs() < 1e-9 && (hi - 110.0).abs() < 1e-9,
        "x runs {lo}..{hi}"
    );
}

#[test]
fn the_mesh_stays_within_the_deviation_it_was_asked_for() {
    setup();
    let r = 12.5;
    let sphere = sf_kernel::sphere(r, [3.0, 4.0, 5.0]).unwrap();
    let want = mesh::deflection(&sphere);
    assert!((want - 2.0e-4 * 4.0 * 2.0 * r).abs() < 1e-9, "{want}");
    let m = mesh::mesh_data(&sphere, None).unwrap();
    let centre = [3.0, 4.0, 5.0];
    let mut worst: f64 = 0.0;
    for f in m.faces.iter().flatten() {
        for p in f.positions.as_chunks::<3>().0 {
            let d = ((p[0] - centre[0]).powi(2)
                + (p[1] - centre[1]).powi(2)
                + (p[2] - centre[2]).powi(2))
            .sqrt();
            worst = worst.max((d - r).abs());
        }
    }
    // the nodes sit on the surface; the triangles between them dip inside by the deviation
    assert!(worst < 1e-6, "nodes are {worst} off the surface");
    let mid_dip = m
        .faces
        .iter()
        .flatten()
        .flat_map(|f| f.triangles().collect::<Vec<_>>())
        .map(|[a, b, c]| {
            let g = [
                (a[0] + b[0] + c[0]) / 3.0 - centre[0],
                (a[1] + b[1] + c[1]) / 3.0 - centre[1],
                (a[2] + b[2] + c[2]) / 3.0 - centre[2],
            ];
            r - (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt()
        });
    let dip = mid_dip.fold(0.0_f64, f64::max);
    // OpenCASCADE reports about twice the deviation it was asked for on a curved
    // face, as the old app noted; no triangle may dip more than it reports
    assert!(
        dip > 0.0 && dip <= m.max_deflection() * 1.01,
        "a triangle dips {dip}, the mesher reports {}",
        m.max_deflection()
    );
    assert!(
        m.max_deflection() <= want * 2.5,
        "reported {} for a request of {want}",
        m.max_deflection()
    );
}

#[test]
fn a_finer_tolerance_gives_more_triangles_and_meshing_is_not_repeated() {
    setup();
    // a wide cylinder, so the deviation and not the 8 degree limit sets the count
    let make = || sf_kernel::cylinder(400.0, 20.0, [0.0; 3], [0.0, 0.0, 1.0]).unwrap();
    let (coarse, fine) = (make(), make());
    let c = mesh::mesh_data(&coarse, Some(5.0))
        .unwrap()
        .triangle_count();
    let f = mesh::mesh_data(&fine, Some(0.05)).unwrap().triangle_count();
    assert!(f > c, "{f} vs {c}");
    // asking again, at the same quality, changes nothing
    assert_eq!(
        f,
        mesh::mesh_data(&fine, Some(0.05)).unwrap().triangle_count()
    );
    // a mesh that was far too coarse is made again when a fine one is wanted
    let upgraded = mesh::mesh_data(&coarse, Some(0.05))
        .unwrap()
        .triangle_count();
    assert!(upgraded > c, "{upgraded} vs {c}");
}

#[test]
fn meshing_does_not_change_what_is_measured() {
    setup();
    let b = build("two_holes_then_boss");
    let before = b.properties().unwrap();
    mesh::mesh_data(&b, None).unwrap();
    let after = b.properties().unwrap();
    assert_eq!(
        before.bbox, after.bbox,
        "the box must come from the geometry, not from the triangles"
    );
    assert!(close(before.volume, after.volume) && close(before.area, after.area));
}

#[test]
fn edges_come_as_lines_that_follow_the_curve() {
    setup();
    let plate = sf_kernel::box_shape(100.0, 60.0, 10.0, [0.0; 3], false).unwrap();
    let hole = sf_kernel::cylinder(6.0, 30.0, [30.0, 30.0, -5.0], [0.0, 0.0, 1.0]).unwrap();
    let part = sf_kernel::boolean(&plate, &hole, BoolOp::Cut).unwrap();
    let lines = mesh::edge_lines(&part, mesh::deflection(&part)).unwrap();
    assert_eq!(lines.len(), part.count(Kind::Edge));
    let straight = lines.iter().filter(|l| l.len() == 2).count();
    let curved = lines.iter().filter(|l| l.len() > 2).count();
    assert_eq!(
        straight + curved,
        lines.len(),
        "an edge with one point or none"
    );
    assert!(curved >= 2, "the two rims of the hole must be curves");
    for line in lines.iter().filter(|l| l.len() > 2) {
        for p in line {
            let d = ((p[0] - 30.0).powi(2) + (p[1] - 30.0).powi(2)).sqrt();
            assert!((d - 6.0).abs() < 1e-6, "a rim point {d} from the axis");
        }
    }
}

#[test]
fn a_shape_with_no_faces_has_no_mesh_and_no_crash() {
    setup();
    assert!(!mesh::mesh(&Shape::null(), None).unwrap());
    let empty = sf_kernel::compound(&[]);
    assert!(!mesh::mesh(&empty, None).unwrap());
    assert_eq!(mesh::mesh_data(&empty, None).unwrap().faces.len(), 0);
}

#[test]
fn many_threads_can_mesh_their_own_shapes_at_once() {
    setup();
    let handles: Vec<_> = (0..8)
        .map(|t| {
            std::thread::spawn(move || {
                for round in 0..5 {
                    let plate = sf_kernel::box_shape(
                        100.0 + f64::from(t),
                        60.0,
                        10.0 + f64::from(round),
                        [0.0; 3],
                        false,
                    )
                    .unwrap();
                    let hole = sf_kernel::cylinder(6.0, 40.0, [30.0, 30.0, -5.0], [0.0, 0.0, 1.0])
                        .unwrap();
                    let part = sf_kernel::boolean(&plate, &hole, BoolOp::Cut).unwrap();
                    let m = mesh::mesh_data(&part, None).unwrap();
                    let exact = part.properties().unwrap();
                    assert!(
                        (m.signed_volume() - exact.volume).abs() <= exact.area * m.max_deflection()
                    );
                }
            })
        })
        .collect();
    for h in handles {
        h.join().expect("a thread failed");
    }
}
