#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Tests that need no Netgen: the surface checks, the size rules, the quality loop (with a fake
//! mesher), the library search and the option checks.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use sf_fem::quality::{QualityLimits, Verdict, tet_quality};
use sf_fem::{Point, TetKind, TetMesh};
use sf_netgen::{
    ABI_VERSION, Bbox, CurvedFace, DEFAULT_MAX_NODES, LIBRARY_FILE, MAX_BOX_SAMPLES, MeshInfo,
    MeshOptions, Mesher, NetgenError, RefineBox, RefinePoint, SurfaceError, SurfaceMesh,
    SurfaceMesher, check_abi, estimate_nodes, mesh_with_quality, mesh_within_cap, search_dirs,
    size_rules,
};

// ---------- surfaces ----------

/// A unit cube written out by hand (not with `SurfaceMesh::cuboid`): 8 corners, 12 triangles,
/// counter-clockwise from outside.
fn cube(s: f64) -> SurfaceMesh {
    let v = |x: f64, y: f64, z: f64| [x * s, y * s, z * s];
    SurfaceMesh {
        verts: vec![
            v(0., 0., 0.),
            v(1., 0., 0.),
            v(1., 1., 0.),
            v(0., 1., 0.),
            v(0., 0., 1.),
            v(1., 0., 1.),
            v(1., 1., 1.),
            v(0., 1., 1.),
        ],
        tris: vec![
            [0, 2, 1],
            [0, 3, 2], // bottom, normal -z
            [4, 5, 6],
            [4, 6, 7], // top, +z
            [0, 1, 5],
            [0, 5, 4], // front, -y
            [3, 7, 6],
            [3, 6, 2], // back, +y
            [0, 4, 7],
            [0, 7, 3], // left, -x
            [1, 2, 6],
            [1, 6, 5], // right, +x
        ],
    }
}

#[test]
fn a_closed_outward_cube_passes_and_keeps_its_volume() {
    let (s, sum) = cube(10.0).prepared().unwrap();
    assert!(!sum.flipped);
    assert!((sum.volume - 1000.0).abs() < 1e-9, "{}", sum.volume);
    assert!((sum.diagonal - 10.0 * 3f64.sqrt()).abs() < 1e-12);
    assert_eq!(s, cube(10.0));
    // the crate's own cube is the same solid
    let (_, own) = SurfaceMesh::cuboid([0.0; 3], [10.0; 3]).prepared().unwrap();
    assert!((own.volume - 1000.0).abs() < 1e-9 && !own.flipped);
}

#[test]
fn an_inward_cube_is_turned_round() {
    let inward = cube(10.0).flipped();
    assert!(inward.signed_volume() < 0.0);
    let (s, sum) = inward.prepared().unwrap();
    assert!(sum.flipped);
    assert!((sum.volume - 1000.0).abs() < 1e-9);
    assert!((s.signed_volume() - 1000.0).abs() < 1e-9);
}

#[test]
fn an_open_surface_names_its_open_edges() {
    let mut s = cube(10.0);
    s.tris.pop();
    match s.prepared() {
        Err(SurfaceError::OpenEdges { count, .. }) => assert_eq!(count, 3),
        other => panic!("{other:?}"),
    }
}

#[test]
fn one_triangle_turned_the_wrong_way_is_inconsistent() {
    let mut s = cube(10.0);
    s.tris[3] = [s.tris[3][0], s.tris[3][2], s.tris[3][1]];
    match s.prepared() {
        // the three edges of the turned triangle are run the same way by both neighbours
        Err(SurfaceError::Inconsistent { count }) => assert_eq!(count, 3),
        other => panic!("{other:?}"),
    }
}

#[test]
fn an_edge_with_three_triangles_is_not_manifold() {
    let mut s = cube(10.0);
    // a fin on the bottom edge 0-1: a third triangle on it (its other edges are open, but the
    // edge with three triangles is named first)
    s.verts.push([5.0, -5.0, 0.0]);
    s.tris.push([0, 8, 1]);
    match s.prepared() {
        Err(SurfaceError::NonManifold { count, .. }) => assert_eq!(count, 1),
        other => panic!("{other:?}"),
    }
}

#[test]
fn bad_inputs_are_named() {
    assert_eq!(
        SurfaceMesh::default().prepared().unwrap_err(),
        SurfaceError::Empty
    );
    let mut s = cube(1.0);
    s.verts[2][1] = f64::NAN;
    assert_eq!(s.prepared().unwrap_err(), SurfaceError::NotFinite(2));
    let mut s = cube(1.0);
    s.tris[5][2] = 99;
    assert!(matches!(
        s.prepared(),
        Err(SurfaceError::BadIndex {
            tri: 5,
            point: 99,
            points: 8
        })
    ));
    // a triangle with a repeated corner, and one with three corners on a line
    let mut s = cube(1.0);
    s.tris[0] = [0, 0, 1];
    assert!(matches!(
        s.prepared(),
        Err(SurfaceError::Degenerate { count: 1, first: 0 })
    ));
    let mut s = cube(1.0);
    s.verts.push([0.5, 0.0, 0.0]);
    s.tris[4] = [0, 1, 8];
    assert!(matches!(
        s.prepared(),
        Err(SurfaceError::Degenerate { count: 1, first: 4 })
    ));
    // two triangles back to back: closed and consistent, but no volume
    let flat = SurfaceMesh {
        verts: vec![[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]],
        tris: vec![[0, 1, 2], [0, 2, 1]],
    };
    assert_eq!(flat.prepared().unwrap_err(), SurfaceError::ZeroVolume);
}

#[test]
fn a_surface_made_face_by_face_is_welded_into_a_closed_one() {
    // every triangle with its own three points: 36 points, nothing shared
    let c = cube(10.0);
    let loose = SurfaceMesh {
        verts: c
            .tris
            .iter()
            .flat_map(|t| t.map(|i| c.verts[i as usize]))
            .collect(),
        tris: (0..12u32).map(|k| [3 * k, 3 * k + 1, 3 * k + 2]).collect(),
    };
    assert!(matches!(
        loose.prepared(),
        Err(SurfaceError::OpenEdges { count: 36, .. })
    ));
    // points off by a little are one point
    let mut shaken = loose.clone();
    for (i, p) in shaken.verts.iter_mut().enumerate() {
        p[0] += 1e-7 * (i % 3) as f64;
    }
    let w = shaken.welded(1e-5);
    assert_eq!((w.verts.len(), w.tris.len()), (8, 12));
    let (_, sum) = w.prepared().unwrap();
    assert!((sum.volume - 1000.0).abs() < 1e-3);
    // a tolerance smaller than the offsets keeps some of them apart: open again
    let apart = shaken.welded(1e-9);
    assert!(apart.verts.len() > 8, "{}", apart.verts.len());
    assert!(apart.prepared().is_err());
}

// ---------- size rules ----------

#[test]
fn the_global_size_is_a_twentieth_of_the_diagonal_or_the_thinnest_wall() {
    let o = size_rules(200.0, None, &[], &[]);
    assert_eq!(o.maxh, 10.0);
    assert!(o.boxes.is_empty() && o.points.is_empty());
    assert_eq!(o.max_nodes, DEFAULT_MAX_NODES);
    assert_eq!(o.grading, 0.3);
    // the thinner of the two wins
    assert_eq!(size_rules(200.0, Some(4.0), &[], &[]).maxh, 4.0);
    assert_eq!(size_rules(200.0, Some(25.0), &[], &[]).maxh, 10.0);
    // no wall, or a wall that is not a size, leaves the diagonal rule
    assert_eq!(size_rules(100.0, Some(0.0), &[], &[]).maxh, 5.0);
    assert_eq!(size_rules(100.0, Some(f64::NAN), &[], &[]).maxh, 5.0);
}

#[test]
fn a_curved_face_gets_a_fifth_of_its_radius_in_its_box_grown_by_the_radius() {
    let hole = CurvedFace {
        radius: 10.0,
        bbox: Bbox {
            min: [40.0, 15.0, 0.0],
            max: [60.0, 35.0, 5.0],
        },
    };
    let flat_zero = CurvedFace {
        radius: 0.0,
        bbox: hole.bbox,
    };
    let o = size_rules(120.0, None, &[hole, flat_zero], &[]);
    assert_eq!(o.maxh, 6.0);
    assert_eq!(o.boxes.len(), 1, "a zero radius gives no box");
    let b = o.boxes[0];
    assert_eq!(b.h, 2.0);
    assert_eq!(b.min, [30.0, 5.0, -10.0]);
    assert_eq!(b.max, [70.0, 45.0, 15.0]);
}

#[test]
fn a_face_with_a_load_gets_half_the_size_in_its_box_grown_by_that() {
    let face = Bbox {
        min: [100.0, 0.0, 0.0],
        max: [100.0, 20.0, 10.0], // a flat face at x = 100
    };
    let o = size_rules(200.0, Some(8.0), &[], &[face]);
    assert_eq!(o.maxh, 8.0);
    let b = o.boxes[0];
    assert_eq!(b.h, 4.0);
    assert_eq!(b.min, [96.0, -4.0, -4.0]);
    assert_eq!(b.max, [104.0, 24.0, 14.0]);
    assert!(b.samples() > 1);
}

#[test]
fn bbox_diagonal_and_growth() {
    let b = Bbox {
        min: [0.0; 3],
        max: [3.0, 4.0, 12.0],
    };
    assert_eq!(b.diagonal(), 13.0);
    let g = b.grown(1.0);
    assert_eq!((g.min, g.max), ([-1.0; 3], [4.0, 5.0, 13.0]));
}

// ---------- options ----------

#[test]
fn refinement_boxes_count_both_ends_and_a_flat_box_still_counts() {
    let b = RefineBox {
        min: [0.0; 3],
        max: [10.0, 10.0, 0.0],
        h: 2.5,
    };
    // 4 steps -> 5 samples along x and y, one step -> 2 along the flat z
    assert_eq!(b.samples(), 5 * 5 * 2);
    let b = RefineBox {
        min: [0.0; 3],
        max: [10.0, 10.0, 10.0],
        h: 3.0,
    };
    assert_eq!(b.samples(), 5 * 5 * 5);
}

#[test]
fn options_out_of_range_are_refused() {
    assert!(MeshOptions::new(5.0).validate().is_ok());
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            MeshOptions::new(bad).validate(),
            Err(NetgenError::BadOptions(_))
        ));
    }
    let mut o = MeshOptions::new(5.0);
    o.grading = 1.5;
    assert!(o.validate().is_err());
    let mut o = MeshOptions::new(5.0);
    o.boxes.push(RefineBox {
        min: [1.0; 3],
        max: [0.0; 3],
        h: 1.0,
    });
    assert!(o.validate().is_err(), "swapped corners");
    let mut o = MeshOptions::new(5.0);
    o.boxes.push(RefineBox {
        min: [0.0; 3],
        max: [1000.0; 3],
        h: 1.0,
    });
    assert!(o.boxes[0].samples() > MAX_BOX_SAMPLES);
    assert!(o.validate().is_err(), "too fine for its size");
    // just under the limit is fine: 125 x 125 x 125 samples
    o.boxes[0] = RefineBox {
        min: [0.0; 3],
        max: [124.0; 3],
        h: 1.0,
    };
    assert!(o.boxes[0].samples() <= MAX_BOX_SAMPLES);
    assert!(o.validate().is_ok());
    let mut o = MeshOptions::new(5.0);
    o.points.push(RefinePoint {
        at: [0.0; 3],
        h: 0.0,
    });
    assert!(o.validate().is_err());
    let mut o = MeshOptions::new(5.0);
    o.max_nodes = 0;
    assert!(o.validate().is_err());
}

#[test]
fn the_node_estimate_follows_the_tetrahedron_volume() {
    // a 10 mm cube at maxh 5: 1000 / (125 / (6 sqrt 2)) tetrahedra, 1.5 nodes each
    let want = 1.5 * 1000.0 / (125.0 / (6.0 * 2f64.sqrt()));
    assert_eq!(estimate_nodes(1000.0, 5.0), want as usize);
    assert_eq!(estimate_nodes(1000.0, 5.0), 101);
    // halving the size gives eight times as many
    let r = estimate_nodes(8.0e6, 2.5) as f64 / estimate_nodes(8.0e6, 5.0) as f64;
    assert!((r - 8.0).abs() < 1e-3, "{r}");
}

// ---------- finding the library ----------

#[test]
fn the_library_is_searched_for_in_this_order() {
    let exe = Path::new("/opt/rf/usr/bin/norseparacad");
    let dirs = search_dirs(
        Some(OsStr::new("/env/dir")),
        Some(exe),
        Some(Path::new("/ws")),
    );
    let dev = "third_party/netgen/install/lib";
    let want: Vec<PathBuf> = [
        "/env/dir".to_string(),
        "/opt/rf/usr/bin/../lib".to_string(),
        "/opt/rf/usr/bin/lib".to_string(),
        format!("/opt/rf/usr/bin/{dev}"),
        format!("/opt/rf/usr/{dev}"),
        format!("/opt/rf/{dev}"),
        format!("/opt/{dev}"),
        format!("/{dev}"),
        format!("/ws/{dev}"),
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    assert_eq!(dirs, want);
    // an empty variable is no folder; repeats are dropped
    let dirs = search_dirs(Some(OsStr::new("")), None, Some(Path::new("/ws")));
    assert_eq!(dirs, vec![PathBuf::from(format!("/ws/{dev}"))]);
    let dirs = search_dirs(
        Some(OsStr::new(&format!("/ws/{dev}"))),
        None,
        Some(Path::new("/ws")),
    );
    assert_eq!(dirs.len(), 1);
}

#[test]
fn a_missing_library_is_unavailable_and_names_where_it_looked() {
    let a = std::env::temp_dir().join(format!("sf-netgen-none-a-{}", std::process::id()));
    let b = std::env::temp_dir().join(format!("sf-netgen-none-b-{}", std::process::id()));
    match Mesher::load_from(&[a.clone(), b.clone()]) {
        Err(NetgenError::Unavailable { tried, why }) => {
            assert_eq!(tried, vec![a.join(LIBRARY_FILE), b.join(LIBRARY_FILE)]);
            assert!(why.contains("not found"), "{why}");
        }
        other => panic!("{other:?}"),
    }
    let e = Mesher::load_from(&[]).unwrap_err();
    assert!(e.to_string().starts_with("mesher not available"), "{e}");
}

#[test]
fn a_file_that_is_not_the_library_is_unavailable_with_the_loader_s_reason() {
    let dir = std::env::temp_dir().join(format!("sf-netgen-junk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(LIBRARY_FILE), b"not a library").unwrap();
    let r = Mesher::load_from(std::slice::from_ref(&dir));
    let _ = std::fs::remove_dir_all(&dir);
    match r {
        Err(NetgenError::Unavailable { tried, why }) => {
            assert_eq!(tried.len(), 1);
            assert!(why.contains(LIBRARY_FILE), "{why}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn only_the_interface_version_of_this_crate_is_accepted() {
    assert!(check_abi(ABI_VERSION).is_ok());
    assert!(check_abi(ABI_VERSION + 1).is_err());
    assert!(check_abi(0).unwrap_err().contains("tools/netgen.sh"));
}

// ---------- the quality loop, with a fake mesher ----------

/// A one-tetrahedron T4 mesh with the given corners.
fn tet(c: [Point; 4]) -> TetMesh {
    TetMesh::new(c.to_vec(), TetKind::T4, vec![0, 1, 2, 3]).unwrap()
}

fn good() -> TetMesh {
    tet([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0., 0., 1.]])
}

fn inverted() -> TetMesh {
    tet([[0., 0., 0.], [0., 1., 0.], [1., 0., 0.], [0., 0., 1.]])
}

/// A tetrahedron flattened until its verdict (default limits) is `want`.
fn flat(want: Verdict) -> TetMesh {
    let limits = QualityLimits::default();
    let mut h = 1.0;
    while h > 1e-6 {
        let m = tet([[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [0.3, 0.3, h]]);
        if limits.classify(&tet_quality(TetKind::T4, &m.tet_points(0))) == want {
            return m;
        }
        h *= 0.95;
    }
    panic!("no flat tetrahedron with verdict {want:?}");
}

fn info(m: &TetMesh) -> MeshInfo {
    MeshInfo {
        nodes: m.nodes.len(),
        tets: m.tet_count(),
        seconds: 0.01,
        flipped: false,
        turned_tets: 0,
        surface_triangles: 4,
        surface_volume: 1.0,
        mesh_volume: m.volume(),
    }
}

/// Hands out prepared answers in order and records the options it was asked with.
struct Fake {
    answers: RefCell<VecDeque<Result<TetMesh, NetgenError>>>,
    asked: RefCell<Vec<MeshOptions>>,
}

impl Fake {
    fn new(answers: Vec<Result<TetMesh, NetgenError>>) -> Fake {
        Fake {
            answers: RefCell::new(answers.into()),
            asked: RefCell::new(Vec::new()),
        }
    }
}

impl SurfaceMesher for Fake {
    fn mesh_surface(
        &self,
        _surface: &SurfaceMesh,
        options: &MeshOptions,
    ) -> Result<(TetMesh, MeshInfo), NetgenError> {
        self.asked.borrow_mut().push(options.clone());
        let a = self
            .answers
            .borrow_mut()
            .pop_front()
            .expect("asked more often than expected");
        a.map(|m| {
            let i = info(&m);
            (m, i)
        })
    }
}

fn run(
    answers: Vec<Result<TetMesh, NetgenError>>,
) -> (Result<sf_netgen::Meshed, NetgenError>, Vec<MeshOptions>) {
    let fake = Fake::new(answers);
    let r = mesh_with_quality(
        &fake,
        &cube(10.0),
        &MeshOptions::new(4.0),
        &QualityLimits::default(),
    );
    assert!(
        fake.answers.borrow().is_empty(),
        "not every answer was used"
    );
    let asked = fake.asked.borrow().clone();
    (r, asked)
}

fn unavailable() -> NetgenError {
    NetgenError::Unavailable {
        tried: vec![],
        why: "test".into(),
    }
}

#[test]
fn the_fake_meshes_have_the_verdicts_the_tests_need() {
    let l = QualityLimits::default();
    let v = |m: &TetMesh| sf_fem::quality::check(m, &l).verdict;
    assert_eq!(v(&good()), Verdict::Good);
    assert_eq!(v(&flat(Verdict::Warn)), Verdict::Warn);
    assert_eq!(v(&flat(Verdict::Poor)), Verdict::Poor);
    assert_eq!(v(&inverted()), Verdict::Reject);
}

#[test]
fn a_good_or_warned_mesh_is_taken_at_once() {
    for m in [good(), flat(Verdict::Warn)] {
        let want = sf_fem::quality::check(&m, &QualityLimits::default()).verdict;
        let (r, asked) = run(vec![Ok(m)]);
        let r = r.unwrap();
        assert_eq!(asked.len(), 1);
        assert_eq!(r.attempts.len(), 1);
        assert_eq!(r.attempts[0].why, "first mesh");
        assert_eq!(r.attempts[0].verdict, Some(want));
        assert_eq!(r.report.verdict, want);
        assert_eq!(r.message, r.report.message);
    }
}

#[test]
fn inverted_elements_are_meshed_again_once_with_half_the_size() {
    let (r, asked) = run(vec![Ok(inverted()), Ok(good())]);
    let r = r.unwrap();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[0].maxh, 4.0);
    assert_eq!(asked[1].maxh, 2.0);
    assert!(asked[1].points.is_empty());
    assert_eq!(r.attempts[0].verdict, Some(Verdict::Reject));
    assert!(
        r.attempts[1].why.contains("halved to 2"),
        "{}",
        r.attempts[1].why
    );
    assert_eq!(r.report.verdict, Verdict::Good);
}

#[test]
fn inverted_elements_twice_are_refused_with_the_quality_message() {
    let (r, asked) = run(vec![Ok(inverted()), Ok(inverted())]);
    assert_eq!(asked.len(), 2);
    match r {
        Err(NetgenError::Refused { message, attempts }) => {
            assert!(message.contains("cannot be analysed"), "{message}");
            assert_eq!(attempts.len(), 2);
            assert!(attempts.iter().all(|a| a.verdict == Some(Verdict::Reject)));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn very_flat_elements_get_a_point_refinement_at_the_worst_element() {
    let poor = flat(Verdict::Poor);
    let c = poor.tet_points(0);
    let centre: Point = [0, 1, 2].map(|d| c.iter().map(|p| p[d]).sum::<f64>() / 4.0);
    let mut edges = 0.0;
    for i in 0..4 {
        for j in (i + 1)..4 {
            edges += ((c[j][0] - c[i][0]).powi(2)
                + (c[j][1] - c[i][1]).powi(2)
                + (c[j][2] - c[i][2]).powi(2))
            .sqrt();
        }
    }
    let (r, asked) = run(vec![Ok(poor), Ok(good())]);
    let r = r.unwrap();
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1].maxh, 4.0, "the global size stays");
    assert_eq!(asked[1].points.len(), 1);
    let p = asked[1].points[0];
    for (got, want) in p.at.iter().zip(centre) {
        assert!((got - want).abs() < 1e-12, "{:?} vs {centre:?}", p.at);
    }
    assert!(
        (p.h - edges / 6.0 / 2.0).abs() < 1e-12,
        "{} vs {}",
        p.h,
        edges / 12.0
    );
    assert_eq!(r.report.verdict, Verdict::Good);
    assert_eq!(r.attempts.len(), 2);
}

#[test]
fn very_flat_elements_are_refined_at_most_twice_then_accepted_with_the_message() {
    let (r, asked) = run(vec![
        Ok(flat(Verdict::Poor)),
        Ok(flat(Verdict::Poor)),
        Ok(flat(Verdict::Poor)),
    ]);
    let r = r.unwrap();
    assert_eq!(asked.len(), 3);
    assert_eq!(
        asked.iter().map(|o| o.points.len()).collect::<Vec<_>>(),
        vec![0, 1, 2]
    );
    assert_eq!(r.report.verdict, Verdict::Poor);
    assert_eq!(r.attempts.len(), 3);
    assert!(r.message.starts_with(&r.report.message));
    assert!(r.message.contains("Made 3 times"), "{}", r.message);
}

#[test]
fn a_flat_mesh_is_kept_when_a_finer_one_turns_out_inverted() {
    // Poor -> refine -> Reject -> half size -> Reject: the Poor mesh is taken
    let (r, asked) = run(vec![
        Ok(flat(Verdict::Poor)),
        Ok(inverted()),
        Ok(inverted()),
    ]);
    let r = r.unwrap();
    assert_eq!(asked.len(), 3);
    assert_eq!(asked[2].maxh, 2.0);
    assert_eq!(r.report.verdict, Verdict::Poor);
    assert!(r.message.contains("inverted"), "{}", r.message);
}

#[test]
fn mesher_errors_on_the_first_try_come_back_as_they_are() {
    let (r, asked) = run(vec![Err(unavailable())]);
    assert_eq!(asked.len(), 1);
    assert!(matches!(r, Err(NetgenError::Unavailable { .. })));
}

#[test]
fn a_mesher_error_on_a_retry_keeps_the_flat_mesh_or_refuses() {
    let (r, _) = run(vec![
        Ok(flat(Verdict::Poor)),
        Err(NetgenError::TooLarge {
            nodes: 9,
            limit: 1,
            estimated: false,
        }),
    ]);
    let r = r.unwrap();
    assert_eq!(r.report.verdict, Verdict::Poor);
    assert!(r.message.contains("finer mesh failed"), "{}", r.message);
    assert_eq!(r.attempts.len(), 2);
    assert_eq!(r.attempts[1].verdict, None);

    let (r, _) = run(vec![Ok(inverted()), Err(unavailable())]);
    match r {
        Err(NetgenError::Refused { message, attempts }) => {
            assert_eq!(attempts.len(), 2);
            assert!(message.contains("again failed"), "{message}");
        }
        other => panic!("{other:?}"),
    }
}

// ---------- coarsening to stay under the node cap ----------

fn too_large(nodes: usize) -> NetgenError {
    NetgenError::TooLarge {
        nodes,
        limit: DEFAULT_MAX_NODES,
        estimated: false,
    }
}

type Coarsened = Result<(sf_netgen::Meshed, Option<sf_netgen::Coarsening>), NetgenError>;

fn coarsen_run(
    answers: Vec<Result<TetMesh, NetgenError>>,
    max_maxh: f64,
) -> (Coarsened, Vec<MeshOptions>) {
    let fake = Fake::new(answers);
    let mut base = MeshOptions::new(4.0);
    base.boxes.push(RefineBox {
        min: [0.0; 3],
        max: [1.0; 3],
        h: 1.0,
    });
    base.points.push(RefinePoint {
        at: [0.0; 3],
        h: 0.5,
    });
    let r = mesh_within_cap(
        &fake,
        &cube(10.0),
        &base,
        &QualityLimits::default(),
        max_maxh,
    );
    let asked = fake.asked.borrow().clone();
    (r, asked)
}

#[test]
fn a_mesh_under_the_cap_is_not_coarsened() {
    let (r, asked) = coarsen_run(vec![Ok(good())], 100.0);
    let (_, c) = r.unwrap();
    assert!(c.is_none());
    assert_eq!(asked.len(), 1);
    assert_eq!(asked[0].maxh, 4.0);
}

#[test]
fn a_too_large_mesh_is_made_again_with_every_size_scaled_by_the_cube_root_of_the_excess() {
    let (r, asked) = coarsen_run(vec![Err(too_large(294_133)), Ok(good())], 100.0);
    let (_, c) = r.unwrap();
    let c = c.unwrap();
    assert_eq!(asked.len(), 2);
    // (294133 / 80000)^(1/3) = 1.543, a little more for the margin
    assert!(c.factor > 1.54 && c.factor < 1.7, "{}", c.factor);
    assert_eq!(c.steps, 1);
    assert_eq!(c.wanted_nodes, 294_133);
    assert_eq!(c.wanted_maxh, 4.0);
    assert!((asked[1].maxh - 4.0 * c.factor).abs() < 1e-12);
    assert!((asked[1].boxes[0].h - c.factor).abs() < 1e-12);
    assert!((asked[1].points[0].h - 0.5 * c.factor).abs() < 1e-12);
    assert_eq!(asked[1].boxes[0].max, [1.0; 3]);
}

#[test]
fn coarsening_goes_on_stepwise_and_gives_up_past_the_largest_size() {
    let (r, asked) = coarsen_run(
        vec![Err(too_large(300_000)), Err(too_large(150_000)), Ok(good())],
        100.0,
    );
    let (_, c) = r.unwrap();
    assert_eq!(asked.len(), 3);
    assert_eq!(c.unwrap().steps, 2);
    assert!(asked[2].maxh > asked[1].maxh && asked[1].maxh > asked[0].maxh);
    // a limit of 5 mm cannot be met from 4 mm with a factor of 1.5
    let (r, asked) = coarsen_run(vec![Err(too_large(294_133))], 5.0);
    assert!(matches!(
        r,
        Err(NetgenError::TooLarge { nodes: 294_133, .. })
    ));
    assert_eq!(asked.len(), 1);
}

#[test]
fn other_errors_are_not_retried() {
    let (r, asked) = coarsen_run(vec![Err(unavailable())], 100.0);
    assert!(matches!(r, Err(NetgenError::Unavailable { .. })));
    assert_eq!(asked.len(), 1);
}

/// Cancelled once it has been asked `after` times.
struct CancelAfter {
    after: usize,
    asked: std::sync::atomic::AtomicUsize,
}

impl sf_fem::Control for CancelAfter {
    fn cancelled(&self) -> bool {
        self.asked.fetch_add(1, std::sync::atomic::Ordering::SeqCst) >= self.after
    }
}

#[test]
fn a_cancel_stops_the_quality_loop_and_is_never_taken_for_a_refusal_or_a_fallback() {
    // asked before the first meshing: nothing is meshed
    let fake = Fake::new(vec![]);
    let stop = CancelAfter {
        after: 0,
        asked: Default::default(),
    };
    let r = sf_netgen::mesh_with_quality_with(
        &fake,
        &cube(10.0),
        &MeshOptions::new(4.0),
        &QualityLimits::default(),
        &stop,
    );
    assert_eq!(r.unwrap_err(), NetgenError::Cancelled);
    assert!(fake.asked.borrow().is_empty());
    // after a poor mesh (which would otherwise be meshed again, and kept as a fallback): the
    // answer is Cancelled, not the poor mesh
    let fake = Fake::new(vec![Ok(flat(Verdict::Poor))]);
    let stop = CancelAfter {
        after: 1,
        asked: Default::default(),
    };
    let r = sf_netgen::mesh_with_quality_with(
        &fake,
        &cube(10.0),
        &MeshOptions::new(4.0),
        &QualityLimits::default(),
        &stop,
    );
    assert_eq!(r.unwrap_err(), NetgenError::Cancelled);
    assert_eq!(fake.asked.borrow().len(), 1);
    // a meshing that answers Cancelled in the middle of the loop: no fallback, no refusal
    let fake = Fake::new(vec![Ok(flat(Verdict::Poor)), Err(NetgenError::Cancelled)]);
    let r = mesh_with_quality(
        &fake,
        &cube(10.0),
        &MeshOptions::new(4.0),
        &QualityLimits::default(),
    );
    assert_eq!(r.unwrap_err(), NetgenError::Cancelled);
    // and the coarsening loop passes it on at once
    let fake = Fake::new(vec![Err(NetgenError::Cancelled)]);
    let r = mesh_within_cap(
        &fake,
        &cube(10.0),
        &MeshOptions::new(4.0),
        &QualityLimits::default(),
        100.0,
    );
    assert_eq!(r.unwrap_err(), NetgenError::Cancelled);
    assert_eq!(fake.asked.borrow().len(), 1);
}
