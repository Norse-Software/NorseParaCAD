#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Refinement on faces (`RefineSurface`, `surface_rules`) and the node estimate that counts it
//! (`estimate_nodes_for`):
//!
//! * a small round on a large part: refined on the face it takes a number of samples that grows
//!   with its area (a quarter torus worked out by hand), where the old box around it is refused;
//! * the estimate is the old volume estimate without refinements, and never rises when a size
//!   grows (the global size, a refinement's size, or all of them scaled together);
//! * with the mesher: the elements on a refined face are smaller than away from it, and the
//!   estimate lies within a factor of two of Netgen's count.
//!
//! The tests that mesh skip (and say `SKIPPED`) when the mesher library is not there;
//! `SF_NETGEN_REQUIRE=1` makes that a failure.

use std::f64::consts::PI;

use sf_netgen::{
    CurvedSurface, DEFAULT_GRADING, MAX_BOX_SAMPLES, MIN_REFINE_FRACTION, MeshOptions, Mesher,
    NetgenError, RefineBox, RefinePoint, RefineSurface, SurfaceMesh, Tri, estimate_nodes,
    estimate_nodes_for, surface_rules,
};

fn mesher(test: &str) -> Option<Mesher> {
    match Mesher::load() {
        Ok(m) => Some(m),
        Err(NetgenError::Unavailable { tried, why }) => {
            if std::env::var_os("SF_NETGEN_REQUIRE").is_some() {
                panic!("{test}: the mesher is required but not available: {why} ({tried:?})");
            }
            println!("SKIPPED {test}: mesher not available ({why})");
            None
        }
        Err(e) => panic!("{test}: {e}"),
    }
}

/// The round of radius `r` on the rim of a disc of radius `big` (a quarter of a torus: the tube
/// angle from 0 to 90 degrees, centre circle of radius `big - r`), as triangles.
fn rim_round(big: f64, r: f64, around: usize, across: usize) -> Vec<Tri> {
    let centre = big - r;
    let p = |i: usize, j: usize| {
        let phi = 2.0 * PI * i as f64 / around as f64;
        let theta = 0.5 * PI * j as f64 / across as f64;
        let rho = centre + r * theta.cos();
        [rho * phi.cos(), rho * phi.sin(), r * theta.sin()]
    };
    let mut tris = Vec::new();
    for i in 0..around {
        for j in 0..across {
            let (a, b, c, d) = (p(i, j), p(i + 1, j), p(i + 1, j + 1), p(i, j + 1));
            tris.push([a, b, c]);
            tris.push([a, c, d]);
        }
    }
    tris
}

/// The area of that quarter torus: `integral_0^(pi/2) 2 pi (R + r cos t) r dt` with `R = big -
/// r`, so `2 pi r (R pi / 2 + r)`.
fn rim_round_area(big: f64, r: f64) -> f64 {
    2.0 * PI * r * ((big - r) * PI / 2.0 + r)
}

#[test]
fn a_small_round_on_a_large_rim_is_sampled_by_its_area_where_its_box_is_refused() {
    let tris = rim_round(75.0, 2.0, 720, 8);
    let area = rim_round_area(75.0, 2.0);
    let s = RefineSurface { tris, h: 0.4 };
    assert!(
        (s.area() - area).abs() < 0.01 * area,
        "{} against {area}",
        s.area()
    );
    // the old way: the face's box grown by the radius, at r / 5 = 0.4
    let boxed = RefineBox {
        min: [-77.0, -77.0, -2.0],
        max: [77.0, 77.0, 4.0],
        h: 0.4,
    };
    assert!(boxed.samples() > MAX_BOX_SAMPLES, "{}", boxed.samples());
    let mut old = MeshOptions::new(8.0);
    old.boxes.push(boxed);
    assert!(matches!(old.validate(), Err(NetgenError::BadOptions(_))));
    // on the face: about one sample per (h / 2)^2 of area, far under the limit
    let n = s.samples().len() as f64;
    let per_area = area / (0.2 * 0.2);
    assert!(
        n > 0.3 * per_area && n < 3.0 * per_area,
        "{n} samples for {per_area}"
    );
    assert!(n < 0.05 * MAX_BOX_SAMPLES as f64, "{n}");
    let mut new = MeshOptions::new(8.0);
    new.surfaces.push(s);
    assert!(new.validate().is_ok());
}

#[test]
fn bad_refinement_surfaces_are_refused() {
    let tri: Tri = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    for (h, corner) in [(0.0, 0.0), (-1.0, 0.0), (f64::NAN, 0.0), (1.0, f64::NAN)] {
        let mut o = MeshOptions::new(5.0);
        let mut t = tri;
        t[2][2] = corner;
        o.surfaces.push(RefineSurface { tris: vec![t], h });
        assert!(o.validate().is_err(), "{h} {corner}");
    }
}

/// A plate 100 x 100 x 10 with a hole's wall and a loaded face, as `surface_rules` sees them.
fn plate_faces() -> (Vec<CurvedSurface>, Vec<Vec<Tri>>) {
    let hole: Vec<Tri> = (0..32)
        .flat_map(|i| {
            let a = 2.0 * PI * i as f64 / 32.0;
            let b = 2.0 * PI * (i + 1) as f64 / 32.0;
            let p = |t: f64, z: f64| [50.0 + 5.0 * t.cos(), 50.0 + 5.0 * t.sin(), z];
            [
                [p(a, 0.0), p(b, 0.0), p(b, 10.0)],
                [p(a, 0.0), p(b, 10.0), p(a, 10.0)],
            ]
        })
        .collect();
    let round = rim_round(40.0, 1.0, 180, 4);
    let end: Vec<Tri> = vec![
        [[100.0, 0.0, 0.0], [100.0, 100.0, 0.0], [100.0, 100.0, 10.0]],
        [[100.0, 0.0, 0.0], [100.0, 100.0, 10.0], [100.0, 0.0, 10.0]],
    ];
    (
        vec![
            CurvedSurface {
                radius: 5.0,
                tris: hole,
            },
            CurvedSurface {
                radius: 1.0,
                tris: round,
            },
            CurvedSurface {
                radius: 300.0,
                tris: end.clone(),
            },
        ],
        vec![end],
    )
}

#[test]
fn the_surface_rules_refine_curved_and_loaded_faces_with_a_floor() {
    let (curved, loads) = plate_faces();
    let o = surface_rules(8.0, &curved, &loads);
    assert_eq!(o.maxh, 8.0);
    assert_eq!(o.grading, DEFAULT_GRADING);
    assert!(o.boxes.is_empty() && o.points.is_empty());
    // the hole: r / 5 = 1; the round of 1: r / 5 = 0.2 is below the floor of 0.8; the large
    // radius gives a size above maxh and no refinement; the loaded face half the size
    let sizes: Vec<f64> = o.surfaces.iter().map(|s| s.h).collect();
    assert_eq!(sizes, vec![1.0, 8.0 * MIN_REFINE_FRACTION, 4.0]);
}

#[test]
fn without_refinements_the_estimate_is_the_volume_estimate() {
    for (v, h) in [(1000.0, 5.0), (8.0e6, 2.5), (123.0, 0.7)] {
        assert_eq!(
            estimate_nodes_for(v, &MeshOptions::new(h)),
            estimate_nodes(v, h)
        );
    }
}

#[test]
fn the_estimate_never_rises_when_a_size_grows() {
    let (curved, loads) = plate_faces();
    let volume = 100.0 * 100.0 * 10.0;
    // a size the person gives: the global size, the floor and the loaded faces follow it
    let mut last = usize::MAX;
    for k in 1..=60 {
        let maxh = 0.5 * k as f64;
        let o = surface_rules(maxh, &curved, &loads);
        let n = estimate_nodes_for(volume, &o);
        assert!(n <= last, "maxh {maxh}: {n} after {last}");
        last = n;
    }
    // every size scaled together (the coarsening), with a box and a point too
    let mut base = surface_rules(4.0, &curved, &loads);
    base.boxes.push(RefineBox {
        min: [0.0; 3],
        max: [10.0, 10.0, 10.0],
        h: 1.0,
    });
    base.points.push(RefinePoint {
        at: [50.0, 50.0, 5.0],
        h: 0.5,
    });
    let mut last = usize::MAX;
    for k in 0..=40 {
        let f = 1.0 + 0.1 * k as f64;
        let n = estimate_nodes_for(volume, &base.scaled(f));
        assert!(n <= last, "factor {f}: {n} after {last}");
        last = n;
    }
    // one refinement's size alone, from very fine to coarser than the global size
    let mut last = usize::MAX;
    for k in 1..=100 {
        let mut o = MeshOptions::new(6.0);
        o.surfaces.push(RefineSurface {
            tris: curved[1].tris.clone(),
            h: 0.07 * k as f64,
        });
        let n = estimate_nodes_for(volume, &o);
        assert!(n <= last, "h {}: {n} after {last}", 0.07 * k as f64);
        last = n;
    }
    assert_eq!(
        last,
        estimate_nodes(volume, 6.0),
        "a size at maxh adds nothing"
    );
    // and the refinements always count: finer than without them
    assert!(estimate_nodes_for(volume, &base) > estimate_nodes(volume, 4.0));
}

/// The nodes of tetrahedra with a corner within `d` of `z = top`, and the mean edge of the
/// tetrahedra all of whose corners are below `z = top - far`.
fn edge_lengths(mesh: &sf_fem::TetMesh, top: f64, d: f64, far: f64) -> (f64, f64) {
    let mut near = (0.0, 0usize);
    let mut away = (0.0, 0usize);
    for t in 0..mesh.tet_count() {
        let p = mesh.tet_points(t);
        let mut e = 0.0;
        for i in 0..4 {
            for j in (i + 1)..4 {
                e += (0..3)
                    .map(|k| (p[j][k] - p[i][k]).powi(2))
                    .sum::<f64>()
                    .sqrt()
                    / 6.0;
            }
        }
        if p[..4].iter().any(|q| (q[2] - top).abs() < d) {
            near.0 += e;
            near.1 += 1;
        } else if p[..4].iter().all(|q| q[2] < top - far) {
            away.0 += e;
            away.1 += 1;
        }
    }
    (near.0 / near.1 as f64, away.0 / away.1 as f64)
}

#[test]
fn a_refined_face_gets_small_elements_and_the_estimate_is_within_a_factor_of_two() {
    let Some(m) = mesher("a_refined_face_gets_small_elements") else {
        return;
    };
    let block = SurfaceMesh::cuboid([0.0; 3], [60.0, 60.0, 40.0]);
    let volume = 60.0 * 60.0 * 40.0;
    let top: Vec<Tri> = vec![
        [[0.0, 0.0, 40.0], [60.0, 0.0, 40.0], [60.0, 60.0, 40.0]],
        [[0.0, 0.0, 40.0], [60.0, 60.0, 40.0], [0.0, 60.0, 40.0]],
    ];
    let plain = MeshOptions::new(8.0);
    let mut refined = MeshOptions::new(8.0);
    refined.surfaces.push(RefineSurface { tris: top, h: 1.5 });
    let (a, ai) = m.mesh(&block, &plain).unwrap();
    let (b, bi) = m.mesh(&block, &refined).unwrap();
    assert!(bi.nodes > 2 * ai.nodes, "{} against {}", bi.nodes, ai.nodes);
    let (near, away) = edge_lengths(&b, 40.0, 0.1, 25.0);
    eprintln!(
        "refined top: mean edge {near:.2} at the top, {away:.2} away; nodes {} (plain {})",
        bi.nodes, ai.nodes
    );
    assert!(near < 2.5, "{near}");
    assert!(away > 4.0, "{away}");
    // the plain mesh has no such difference
    let (near_a, _) = edge_lengths(&a, 40.0, 0.1, 25.0);
    assert!(near_a > 4.0, "{near_a}");
    for (o, info) in [(&plain, &ai), (&refined, &bi)] {
        let est = estimate_nodes_for(volume, o) as f64;
        let ratio = est / info.nodes as f64;
        eprintln!("estimate {est} against {} nodes: {ratio:.2}", info.nodes);
        assert!((0.5..=2.0).contains(&ratio), "{ratio}");
    }
    // the volume of the mesh is the block's
    assert!((bi.mesh_volume - volume).abs() < 1e-6 * volume);
}

#[test]
fn on_a_thin_plate_the_estimate_stays_below_the_whole_body_at_the_finest_size() {
    // a plate 100 x 100 x 2 refined on all of its top face: the layer the refinement reaches
    // is deeper than the plate, so it must be cut to the plate's volume
    let volume = 100.0 * 100.0 * 2.0;
    let top: Vec<Tri> = vec![
        [[0.0, 0.0, 2.0], [100.0, 0.0, 2.0], [100.0, 100.0, 2.0]],
        [[0.0, 0.0, 2.0], [100.0, 100.0, 2.0], [0.0, 100.0, 2.0]],
    ];
    let h = 0.5;
    let finest = estimate_nodes(volume, h);
    let mut last = usize::MAX;
    for k in 1..=40 {
        let maxh = 1.0 * k as f64;
        let mut o = MeshOptions::new(maxh);
        o.surfaces.push(RefineSurface {
            tris: top.clone(),
            h,
        });
        let n = estimate_nodes_for(volume, &o);
        // no mesh of the plate has more nodes than all of it at the finest size
        assert!(n <= finest, "maxh {maxh}: {n} above {finest}");
        assert!(n <= last, "maxh {maxh}: {n} after {last}");
        last = n;
    }
}

/// Hands out one prepared mesh and counts how often it was asked.
struct OneMesh {
    mesh: sf_fem::TetMesh,
    asked: std::cell::Cell<usize>,
}

impl sf_netgen::SurfaceMesher for OneMesh {
    fn mesh_surface(
        &self,
        _surface: &SurfaceMesh,
        _options: &MeshOptions,
    ) -> Result<(sf_fem::TetMesh, sf_netgen::MeshInfo), NetgenError> {
        self.asked.set(self.asked.get() + 1);
        let m = self.mesh.clone();
        let info = sf_netgen::MeshInfo {
            nodes: m.nodes.len(),
            tets: m.tet_count(),
            seconds: 0.0,
            flipped: false,
            turned_tets: 0,
            surface_triangles: 4,
            surface_volume: 1.0 / 6.0,
            mesh_volume: sf_netgen::curved_volume(&m),
        };
        Ok((m, info))
    }
}

#[test]
fn the_quality_loop_straightens_a_nearly_folded_curved_element_instead_of_meshing_again() {
    use sf_fem::quality::{QualityLimits, Verdict, jacobian_range};
    let corners = [
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    let mut mesh = sf_fem::TetMesh::new(corners.to_vec(), sf_fem::TetKind::T4, vec![0, 1, 2, 3])
        .unwrap()
        .to_t10();
    // the midside node of edge 0-1 pushed into the element until it is nearly folded (Jacobian
    // ratio between 0 and 0.1, so its curved volume is not the corner volume), corners fine
    let mid = mesh.tet(0)[4];
    let ratio = |m: &sf_fem::TetMesh| {
        let (lo, hi) = jacobian_range(m.kind, &m.tet_points(0));
        lo / hi
    };
    let mut push = 0.0;
    while !(ratio(&mesh) > 0.0 && ratio(&mesh) < 0.1) {
        push += 0.001;
        assert!(push < 2.0, "no push gives a nearly folded element");
        mesh.nodes[mid] = [0.5, push, push];
    }
    assert!((sf_netgen::curved_volume(&mesh) - 1.0 / 6.0).abs() > 1e-3);
    let fake = OneMesh {
        mesh,
        asked: std::cell::Cell::new(0),
    };
    let cube = SurfaceMesh::cuboid([0.0; 3], [1.0; 3]);
    let r = sf_netgen::mesh_with_quality(
        &fake,
        &cube,
        &MeshOptions::new(1.0),
        &QualityLimits::default(),
    )
    .unwrap();
    assert_eq!(fake.asked.get(), 1, "meshed again instead of straightened");
    assert_eq!(r.straightened, 1);
    assert_eq!(r.attempts[0].straightened, 1);
    assert_ne!(r.report.verdict, Verdict::Reject);
    assert!(jacobian_range(r.mesh.kind, &r.mesh.tet_points(0)).0 > 0.0);
    assert!(
        (r.info.mesh_volume - 1.0 / 6.0).abs() < 1e-12,
        "the volume is counted again: {}",
        r.info.mesh_volume
    );
    assert!(r.message.contains("made straight-sided"), "{}", r.message);
}
