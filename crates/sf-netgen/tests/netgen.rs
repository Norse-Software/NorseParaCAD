#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Meshing with the real Netgen library. Every test here prints "SKIPPED" and passes when the
//! library is not installed (`Mesher::load` says `Unavailable`), so the default test run needs no
//! Netgen; with `SF_NETGEN_REQUIRE=1` in the environment a missing library is a failure instead
//! (to prove the tests really ran). Build the library with `bash tools/netgen.sh`.

use std::process::Command;

use sf_fem::quality::{QualityLimits, jacobian_range};
use sf_fem::{Point, TetKind, TetMesh};
use sf_netgen::{
    FailureKind, MeshOptions, Mesher, NetgenError, RefineBox, RefinePoint, SelfTest, SurfaceError,
    SurfaceMesh, mesh_with_quality,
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

/// A box, written out here (not with `SurfaceMesh::cuboid`).
fn cuboid(lx: f64, ly: f64, lz: f64) -> SurfaceMesh {
    let p = |x: f64, y: f64, z: f64| [x * lx, y * ly, z * lz];
    SurfaceMesh {
        verts: vec![
            p(0., 0., 0.),
            p(1., 0., 0.),
            p(1., 1., 0.),
            p(0., 1., 0.),
            p(0., 0., 1.),
            p(1., 0., 1.),
            p(1., 1., 1.),
            p(0., 1., 1.),
        ],
        tris: vec![
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [3, 7, 6],
            [3, 6, 2],
            [0, 4, 7],
            [0, 7, 3],
            [1, 2, 6],
            [1, 6, 5],
        ],
    }
}

/// A sphere of radius `r`: an icosahedron with every triangle split into four `levels` times and
/// the points pushed out onto the sphere.
fn icosphere(r: f64, levels: usize) -> SurfaceMesh {
    let t = (1.0 + 5f64.sqrt()) / 2.0;
    let mut verts: Vec<Point> = vec![
        [-1., t, 0.],
        [1., t, 0.],
        [-1., -t, 0.],
        [1., -t, 0.],
        [0., -1., t],
        [0., 1., t],
        [0., -1., -t],
        [0., 1., -t],
        [t, 0., -1.],
        [t, 0., 1.],
        [-t, 0., -1.],
        [-t, 0., 1.],
    ];
    let mut tris: Vec<[u32; 3]> = vec![
        [0, 11, 5],
        [0, 5, 1],
        [0, 1, 7],
        [0, 7, 10],
        [0, 10, 11],
        [1, 5, 9],
        [5, 11, 4],
        [11, 10, 2],
        [10, 7, 6],
        [7, 1, 8],
        [3, 9, 4],
        [3, 4, 2],
        [3, 2, 6],
        [3, 6, 8],
        [3, 8, 9],
        [4, 9, 5],
        [2, 4, 11],
        [6, 2, 10],
        [8, 6, 7],
        [9, 8, 1],
    ];
    for _ in 0..levels {
        let mut mid = std::collections::HashMap::new();
        let mut half = |a: u32, b: u32, verts: &mut Vec<Point>| -> u32 {
            *mid.entry((a.min(b), a.max(b))).or_insert_with(|| {
                let (p, q) = (verts[a as usize], verts[b as usize]);
                verts.push([0, 1, 2].map(|d| 0.5 * (p[d] + q[d])));
                (verts.len() - 1) as u32
            })
        };
        let mut next = Vec::with_capacity(tris.len() * 4);
        for [a, b, c] in tris {
            let ab = half(a, b, &mut verts);
            let bc = half(b, c, &mut verts);
            let ca = half(c, a, &mut verts);
            next.extend([[a, ab, ca], [b, bc, ab], [c, ca, bc], [ab, bc, ca]]);
        }
        tris = next;
    }
    for p in &mut verts {
        let n = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
        *p = p.map(|c| c * r / n);
    }
    SurfaceMesh { verts, tris }
}

/// The volume of a closed polyhedron, by the divergence theorem (written here, independently of
/// the crate): the sum of `a . (b x c) / 6`.
fn polyhedron_volume(s: &SurfaceMesh) -> f64 {
    s.tris
        .iter()
        .map(|t| {
            let [a, b, c] = t.map(|i| s.verts[i as usize]);
            (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0])
                + a[2] * (b[0] * c[1] - b[1] * c[0]))
                / 6.0
        })
        .sum()
}

/// Every element of a T10 mesh has a positive Jacobian at its integration points and nodes.
fn all_jacobians_positive(mesh: &TetMesh) {
    assert_eq!(mesh.kind, TetKind::T10);
    for t in 0..mesh.tet_count() {
        let (lo, _) = jacobian_range(TetKind::T10, &mesh.tet_points(t));
        assert!(lo > 0.0, "element {t}: smallest Jacobian {lo}");
    }
}

/// The volume of a mesh with its curved (T10) elements: the integral of 1, element by element,
/// with the 4-point rule written out here (weights 1/24 on the reference tetrahedron).
fn curved_volume(mesh: &TetMesh) -> f64 {
    let (a, b) = (0.585_410_196_624_968_5, 0.138_196_601_125_010_5);
    (0..mesh.tet_count())
        .map(|t| {
            let p = mesh.tet_points(t);
            (0..4)
                .map(|k| {
                    let mut l = [b; 4];
                    l[k] = a;
                    let (_, det) = sf_fem::element::shape_gradients(TetKind::T10, &p, l).unwrap();
                    det / 24.0
                })
                .sum::<f64>()
        })
        .sum()
}

fn centroid(mesh: &TetMesh, t: usize) -> Point {
    let p = mesh.tet_points(t);
    [0, 1, 2].map(|d| p[..4].iter().map(|q| q[d]).sum::<f64>() / 4.0)
}

/// Elements whose centre is inside the box `lo..hi`.
fn tets_in(mesh: &TetMesh, lo: Point, hi: Point) -> usize {
    (0..mesh.tet_count())
        .filter(|&t| {
            let c = centroid(mesh, t);
            (0..3).all(|d| c[d] >= lo[d] && c[d] <= hi[d])
        })
        .count()
}

#[test]
fn a_cube_is_meshed_into_valid_t10_elements_with_its_volume() {
    let Some(m) = mesher("cube") else { return };
    let (mesh, info) = m
        .mesh(&cuboid(10.0, 10.0, 10.0), &MeshOptions::new(2.5))
        .unwrap();
    println!("cube: {info:?}, Netgen {}", m.netgen_version());
    assert_eq!(m.netgen_version(), m.built_against());
    assert!(info.tets > 50, "{} tets", info.tets);
    assert_eq!(info.tets, mesh.tet_count());
    assert_eq!(info.nodes, mesh.nodes.len());
    assert!(!info.flipped);
    // Netgen's tetrahedra all come out negatively oriented; the conversion turns every one
    assert_eq!(info.turned_tets, info.tets);
    let v = mesh.volume();
    assert!((v - 1000.0).abs() < 1e-6 * 1000.0, "volume {v}");
    assert!((info.mesh_volume - v).abs() < 1e-9);
    assert!((info.surface_volume - 1000.0).abs() < 1e-9);
    for t in 0..mesh.tet_count() {
        assert!(mesh.tet_signed_volume(t) > 0.0, "element {t}");
    }
    all_jacobians_positive(&mesh);
    // every node inside the cube (or on it)
    for p in &mesh.nodes {
        assert!(
            p.iter().all(|&c| (-1e-9..=10.0 + 1e-9).contains(&c)),
            "{p:?}"
        );
    }
}

#[test]
fn a_sphere_keeps_the_volume_of_its_polyhedron_within_one_percent() {
    let Some(m) = mesher("sphere") else { return };
    let s = icosphere(10.0, 3);
    assert_eq!(s.tris.len(), 1280);
    let want = polyhedron_volume(&s);
    // the polyhedron is within 2 % of the true sphere at this tessellation
    let ball = 4.0 / 3.0 * std::f64::consts::PI * 1000.0;
    assert!((want - ball).abs() / ball < 0.02, "{want} vs {ball}");
    let (mesh, info) = m.mesh(&s, &MeshOptions::new(2.0)).unwrap();
    // the volume of the curved T10 elements (Netgen puts the midside nodes on the surface it was
    // given); the straight corners alone cut the chords of Netgen's coarser surface mesh
    let v = curved_volume(&mesh);
    let corners = mesh.volume();
    println!("sphere: polyhedron {want:.3}, T10 {v:.3}, corners {corners:.3}, {info:?}");
    assert!((v - want).abs() / want < 0.01, "{v} vs {want}");
    assert!(
        (info.mesh_volume - v).abs() < 1e-9 * v,
        "{} vs {v}",
        info.mesh_volume
    );
    assert!(corners < v, "the corners cut the curved boundary");
    all_jacobians_positive(&mesh);
}

#[test]
fn a_refinement_box_makes_the_elements_smaller_only_where_it_is() {
    let Some(m) = mesher("box") else { return };
    let s = cuboid(40.0, 20.0, 10.0);
    let plain = MeshOptions::new(5.0);
    let mut fine = plain.clone();
    fine.boxes.push(RefineBox {
        min: [0.0, 0.0, 0.0],
        max: [8.0, 20.0, 10.0],
        h: 1.0,
    });
    let (a, _) = m.mesh(&s, &plain).unwrap();
    let (b, _) = m.mesh(&s, &fine).unwrap();
    let (near_lo, near_hi) = ([0.0, 0.0, 0.0], [8.0, 20.0, 10.0]);
    let (far_lo, far_hi) = ([30.0, 0.0, 0.0], [40.0, 20.0, 10.0]);
    let (na, nb) = (tets_in(&a, near_lo, near_hi), tets_in(&b, near_lo, near_hi));
    let (fa, fb) = (tets_in(&a, far_lo, far_hi), tets_in(&b, far_lo, far_hi));
    println!(
        "box: near {na} -> {nb}, far {fa} -> {fb}, total {} -> {}",
        a.tet_count(),
        b.tet_count()
    );
    assert!(nb > 10 * na, "near the box: {na} -> {nb}");
    assert!(
        (fb as f64) < 2.0 * fa as f64,
        "far from the box: {fa} -> {fb}"
    );
    assert!((b.volume() - 8000.0).abs() < 1e-6 * 8000.0);
    all_jacobians_positive(&b);
}

#[test]
fn a_flat_refinement_box_on_a_face_still_refines() {
    let Some(m) = mesher("flat box") else { return };
    let s = cuboid(40.0, 20.0, 10.0);
    let plain = MeshOptions::new(5.0);
    let mut fine = plain.clone();
    // the end face x = 40, as a box with no thickness
    fine.boxes.push(RefineBox {
        min: [40.0, 0.0, 0.0],
        max: [40.0, 20.0, 10.0],
        h: 1.0,
    });
    let (a, _) = m.mesh(&s, &plain).unwrap();
    let (b, _) = m.mesh(&s, &fine).unwrap();
    let lo = [36.0, 0.0, 0.0];
    let hi = [40.0, 20.0, 10.0];
    let (na, nb) = (tets_in(&a, lo, hi), tets_in(&b, lo, hi));
    println!("flat box: near the face {na} -> {nb}");
    assert!(nb > 5 * na, "{na} -> {nb}");
}

#[test]
fn a_refinement_point_makes_the_elements_smaller_around_it() {
    let Some(m) = mesher("point") else { return };
    let s = cuboid(40.0, 20.0, 10.0);
    let plain = MeshOptions::new(5.0);
    let mut fine = plain.clone();
    fine.points.push(RefinePoint {
        at: [20.0, 10.0, 10.0],
        h: 0.5,
    });
    let (a, _) = m.mesh(&s, &plain).unwrap();
    let (b, _) = m.mesh(&s, &fine).unwrap();
    let lo = [17.0, 7.0, 7.0];
    let hi = [23.0, 13.0, 10.0];
    let (na, nb) = (tets_in(&a, lo, hi), tets_in(&b, lo, hi));
    println!(
        "point: near {na} -> {nb}, total {} -> {}",
        a.tet_count(),
        b.tet_count()
    );
    assert!(nb > 3 * na.max(1), "{na} -> {nb}");
    all_jacobians_positive(&b);
}

#[test]
fn an_inward_surface_is_turned_and_meshed() {
    let Some(m) = mesher("inward") else { return };
    let s = cuboid(10.0, 10.0, 10.0).flipped();
    let (mesh, info) = m.mesh(&s, &MeshOptions::new(5.0)).unwrap();
    assert!(info.flipped);
    assert!((mesh.volume() - 1000.0).abs() < 1e-6);
    all_jacobians_positive(&mesh);
}

#[test]
fn an_open_or_empty_surface_is_refused_before_meshing() {
    let Some(m) = mesher("open") else { return };
    let mut open = cuboid(10.0, 10.0, 10.0);
    open.tris.truncate(10);
    assert!(matches!(
        m.mesh(&open, &MeshOptions::new(5.0)),
        Err(NetgenError::Surface(SurfaceError::OpenEdges {
            count: 4,
            ..
        }))
    ));
    assert!(matches!(
        m.mesh(&SurfaceMesh::default(), &MeshOptions::new(5.0)),
        Err(NetgenError::Surface(SurfaceError::Empty))
    ));
    assert!(matches!(
        m.mesh(&cuboid(1.0, 1.0, 1.0), &MeshOptions::new(-1.0)),
        Err(NetgenError::BadOptions(_))
    ));
}

#[test]
fn the_node_cap_is_checked_after_meshing_and_far_above_it_before() {
    let Some(m) = mesher("cap") else { return };
    let s = cuboid(10.0, 10.0, 10.0);
    let mut o = MeshOptions::new(2.5);
    let (mesh, _) = m.mesh(&s, &o).unwrap();
    let n = mesh.nodes.len();
    // exactly at the cap is fine, one less is too large
    o.max_nodes = n;
    assert!(m.mesh(&s, &o).is_ok());
    o.max_nodes = n - 1;
    match m.mesh(&s, &o) {
        Err(NetgenError::TooLarge {
            nodes,
            limit,
            estimated: false,
        }) => assert_eq!((nodes, limit), (n, n - 1)),
        other => panic!("{other:?}"),
    }
    // a size that would give millions of nodes is refused at once
    let start = std::time::Instant::now();
    let r = m.mesh(&cuboid(1000.0, 1000.0, 1000.0), &MeshOptions::new(1.0));
    assert!(
        matches!(
            r,
            Err(NetgenError::TooLarge {
                estimated: true,
                ..
            })
        ),
        "{r:?}"
    );
    assert!(start.elapsed().as_secs_f64() < 1.0);
}

#[test]
fn twenty_meshings_in_a_row_give_the_same_mesh() {
    let Some(m) = mesher("repeat") else { return };
    let s = icosphere(5.0, 2);
    let o = MeshOptions::new(2.0);
    let (first, _) = m.mesh(&s, &o).unwrap();
    for i in 0..20 {
        // load again too: the library stays loaded, a second handle is harmless
        let again = Mesher::load().unwrap();
        let (mesh, _) = again.mesh(&s, &o).unwrap();
        assert_eq!(mesh.conn, first.conn, "run {i}");
        assert_eq!(mesh.nodes, first.nodes, "run {i}");
    }
}

#[test]
fn two_threads_meshing_at_once_both_succeed() {
    let Some(m) = mesher("threads") else { return };
    let s = icosphere(8.0, 3);
    let o = MeshOptions::new(1.5);
    let (alone, _) = m.mesh(&s, &o).unwrap();
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let (m, s, o) = (m.clone(), s.clone(), o.clone());
            std::thread::spawn(move || m.mesh(&s, &o))
        })
        .collect();
    for h in handles {
        let (mesh, info) = h.join().unwrap().unwrap();
        assert_eq!(mesh.conn, alone.conn);
        assert_eq!(mesh.nodes, alone.nodes);
        println!("thread: {info:?}");
    }
}

/// Run only as a child of `netgen_prints_nothing_on_stdout_or_stderr`.
#[test]
fn child_meshes_between_markers() {
    if std::env::var_os("SF_NETGEN_STDOUT_CHILD").is_none() {
        return;
    }
    let m = Mesher::load().unwrap();
    println!("MARKER-BEFORE");
    eprintln!("MARKER-ERR-BEFORE");
    m.mesh(&cuboid(10.0, 10.0, 10.0), &MeshOptions::new(2.5))
        .unwrap();
    println!("MARKER-AFTER");
    eprintln!("MARKER-ERR-AFTER");
}

#[test]
fn netgen_prints_nothing_on_stdout_or_stderr() {
    if mesher("quiet").is_none() {
        return;
    }
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "child_meshes_between_markers",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("SF_NETGEN_STDOUT_CHILD", "1")
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stdout}\n{stderr}");
    // the markers before and after the call: the descriptors are back where they were
    for m in ["MARKER-BEFORE", "MARKER-AFTER"] {
        assert!(stdout.contains(m), "{m} missing:\n{stdout}");
    }
    for m in ["MARKER-ERR-BEFORE", "MARKER-ERR-AFTER"] {
        assert!(stderr.contains(m), "{m} missing:\n{stderr}");
    }
    // nothing else than the test harness's own lines and the markers
    let foreign = |text: &str| -> Vec<String> {
        text.lines()
            .map(|l| {
                l.replace("MARKER-BEFORE", "")
                    .replace("MARKER-AFTER", "")
                    .replace("MARKER-ERR-BEFORE", "")
                    .replace("MARKER-ERR-AFTER", "")
            })
            .map(|l| l.trim().to_string())
            .filter(|l| {
                !l.is_empty()
                    && !l.starts_with("running ")
                    && !l.starts_with("test ")
                    && !l.starts_with("Running ")
                    && !l.starts_with("successes")
                    && l != "ok"
            })
            .collect()
    };
    assert!(foreign(&stdout).is_empty(), "stdout:\n{stdout}");
    assert!(foreign(&stderr).is_empty(), "stderr:\n{stderr}");
}

/// Run only as a child of `the_libraries_are_separate_files_found_next_to_the_shim`: load from
/// the one folder given and say what happened (in a fresh process, so no Netgen library is
/// loaded already under the same name).
#[test]
fn child_loads_from_one_folder() {
    let Some(dir) = std::env::var_os("SF_NETGEN_LOAD_CHILD") else {
        return;
    };
    match Mesher::load_from(&[dir.into()]) {
        Ok(m) => {
            let (mesh, _) = m
                .mesh(&cuboid(10.0, 10.0, 10.0), &MeshOptions::new(5.0))
                .unwrap();
            println!("CHILD-LOADED {} {}", m.path().display(), mesh.tet_count());
        }
        Err(NetgenError::Unavailable { why, .. }) => println!("CHILD-UNAVAILABLE {why}"),
        Err(e) => println!("CHILD-ERROR {e}"),
    }
}

fn load_in_child(dir: &std::path::Path) -> String {
    let out = Command::new(std::env::current_exe().unwrap())
        .args([
            "child_loads_from_one_folder",
            "--exact",
            "--nocapture",
            "--test-threads=1",
        ])
        .env("SF_NETGEN_LOAD_CHILD", dir)
        .env_remove("LD_LIBRARY_PATH")
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn the_libraries_are_separate_files_found_next_to_the_shim() {
    let Some(m) = mesher("replaceable") else {
        return;
    };
    let from = m.path().parent().unwrap().to_path_buf();
    let dir = std::env::temp_dir().join(format!("sf-netgen-copy-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // the shim alone: it loads only with its Netgen libraries next to it
    std::fs::copy(from.join("librf_netgen.so"), dir.join("librf_netgen.so")).unwrap();
    let alone = load_in_child(&dir);
    // with copies of the two Netgen libraries (what a user's own build would replace)
    for f in ["libnglib.so", "libngcore.so"] {
        std::fs::copy(from.join(f), dir.join(f)).unwrap();
    }
    let together = load_in_child(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert!(
        alone.contains("CHILD-UNAVAILABLE") && alone.contains("libng"),
        "{alone}"
    );
    assert!(
        together.contains(&format!(
            "CHILD-LOADED {}",
            dir.join("librf_netgen.so").display()
        )),
        "{together}"
    );
}

#[test]
fn the_quality_loop_runs_on_the_real_mesher() {
    let Some(m) = mesher("quality loop") else {
        return;
    };
    let r = mesh_with_quality(
        &m,
        &icosphere(10.0, 3),
        &MeshOptions::new(2.5),
        &QualityLimits::default(),
    )
    .unwrap();
    println!("quality loop: {:?} {}", r.report.verdict, r.message);
    assert!(!r.attempts.is_empty());
    assert!(r.report.verdict <= sf_fem::Verdict::Poor);
    assert_eq!(r.report.tets, r.mesh.tet_count());
}

#[test]
fn the_selftest_meshes_the_cube() {
    let Some(_) = mesher("selftest") else {
        assert_eq!(
            sf_netgen::selftest(),
            SelfTest::Skipped(sf_netgen::NOT_AVAILABLE.into())
        );
        return;
    };
    match sf_netgen::selftest() {
        SelfTest::Passed(d) => {
            println!("selftest: {d}");
            assert!(d.contains("volume 1000.000"), "{d}");
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn failure_codes_have_names() {
    // no library needed: the shim's codes
    assert_eq!(FailureKind::from_code(6), FailureKind::NoElements);
    assert_eq!(FailureKind::from_code(2), FailureKind::SurfaceRejected);
    assert_eq!(FailureKind::from_code(9), FailureKind::Cancelled);
    assert_eq!(FailureKind::from_code(42), FailureKind::Unknown(42));
}

/// A cancel flag set from another thread, and the stages it was told (with when each began).
struct Watch {
    cancel: std::sync::atomic::AtomicBool,
    stages: std::sync::Mutex<Vec<(String, std::time::Instant)>>,
}

impl Watch {
    fn new(cancelled: bool) -> Watch {
        Watch {
            cancel: std::sync::atomic::AtomicBool::new(cancelled),
            stages: std::sync::Mutex::new(Vec::new()),
        }
    }
    fn names(&self) -> Vec<String> {
        self.stages
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.0.clone())
            .collect()
    }
    fn began(&self, stage: &str) -> Option<std::time::Instant> {
        self.stages
            .lock()
            .unwrap()
            .iter()
            .find(|s| s.0 == stage)
            .map(|s| s.1)
    }
}

impl sf_fem::Control for Watch {
    fn cancelled(&self) -> bool {
        self.cancel.load(std::sync::atomic::Ordering::SeqCst)
    }
    fn progress(&self, stage: &str, _fraction: Option<f64>) {
        let mut s = self.stages.lock().unwrap();
        if s.last().is_none_or(|l| l.0 != stage) {
            s.push((stage.to_owned(), std::time::Instant::now()));
        }
    }
}

/// Mesh a deliberately large case (a 60 mm cube at 1.2 mm: several hundred thousand elements,
/// many seconds of meshing, allowed past the usual node cap) and cancel `delay` after `stage`
/// began. Gives how long it took to stop after the cancel, and the stages seen.
fn cancel_during(m: &Mesher, stage: &str, delay: std::time::Duration) -> (f64, Vec<String>) {
    let big = cuboid(60.0, 60.0, 60.0);
    let mut options = MeshOptions::new(1.2);
    options.max_nodes = 5_000_000;
    let watch = Watch::new(false);
    let asked = std::sync::Mutex::new(None::<std::time::Instant>);
    let done = std::sync::atomic::AtomicBool::new(false);
    let started = std::time::Instant::now();
    let result = std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(std::sync::atomic::Ordering::SeqCst) {
                if let Some(t) = watch.began(stage)
                    && t.elapsed() >= delay
                {
                    *asked.lock().unwrap() = Some(std::time::Instant::now());
                    watch
                        .cancel
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    return;
                }
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        });
        let r = m.mesh_with(&big, &options, &watch);
        done.store(true, std::sync::atomic::Ordering::SeqCst);
        r
    });
    let ended = std::time::Instant::now();
    let stages = watch.names();
    match result {
        Err(NetgenError::Cancelled) => {
            let asked = asked.lock().unwrap().expect("cancel was asked");
            (ended.duration_since(asked).as_secs_f64(), stages)
        }
        Ok((mesh, _)) => panic!(
            "the meshing ended before the cancel ({} elements in {:.1} s, stages {stages:?}): make the case larger",
            mesh.tet_count(),
            started.elapsed().as_secs_f64()
        ),
        Err(e) => panic!("{e}"),
    }
}

#[test]
fn a_long_meshing_stops_within_a_second_of_cancel_and_the_next_one_is_whole() {
    let Some(m) = mesher("cancel") else { return };
    let ms = std::time::Duration::from_millis;
    for (stage, delay) in [
        ("Meshing the surface", ms(300)),
        ("Meshing the volume", ms(300)),
    ] {
        let (took, stages) = cancel_during(&m, stage, delay);
        println!("cancelled in {stage:?}: stopped {took:.3} s after the cancel; stages {stages:?}");
        assert!(took < 1.0, "{stage}: took {took} s to stop");
        assert!(stages.iter().any(|s| s == stage), "{stages:?}");
    }
    // Netgen's stop flag does not stay set: the next meshing is the usual one
    let (cube, _) = m
        .mesh(&cuboid(10.0, 10.0, 10.0), &MeshOptions::new(2.5))
        .unwrap();
    let (again, _) = m
        .mesh(&cuboid(10.0, 10.0, 10.0), &MeshOptions::new(2.5))
        .unwrap();
    assert_eq!(cube.tet_count(), again.tet_count());
    assert!((cube.volume() - 1000.0).abs() < 1e-6);
    // a cancel asked before the meshing starts stops it at once, and touches nobody else's
    let early = Watch::new(true);
    assert_eq!(
        m.mesh_with(&cuboid(10.0, 10.0, 10.0), &MeshOptions::new(2.5), &early)
            .unwrap_err(),
        NetgenError::Cancelled
    );
    assert_eq!(
        m.mesh(&cuboid(10.0, 10.0, 10.0), &MeshOptions::new(2.5))
            .unwrap()
            .0
            .tet_count(),
        cube.tet_count()
    );
}
