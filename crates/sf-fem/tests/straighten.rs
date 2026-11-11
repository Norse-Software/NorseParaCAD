#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Inverted and nearly folded curved (T10) elements made straight-sided
//! (`quality::straighten_inverted`, `quality::straighten_distorted`), against what a straight
//! element must be: its Jacobian is `6 V` everywhere, so positive when its corners are, and a
//! box meshed with straight elements has the box's volume.

use sf_fem::quality::{jacobian_range, straighten_distorted, straighten_inverted};
use sf_fem::{TetKind, TetMesh, box_tets};

/// A 4 x 3 x 2 box in 4 x 3 x 2 cells, as T10.
fn block() -> TetMesh {
    box_tets(4.0, 3.0, 2.0, 4, 3, 2).unwrap().to_t10()
}

fn min_jacobian(mesh: &TetMesh, t: usize) -> f64 {
    jacobian_range(mesh.kind, &mesh.tet_points(t)).0
}

fn ratio(mesh: &TetMesh, t: usize) -> f64 {
    let (lo, hi) = jacobian_range(mesh.kind, &mesh.tet_points(t));
    lo / hi
}

/// The midside node in the middle of the box's top face edge from (1, 1, 2) to (2, 2, 2) or
/// any top-face edge: the node at height 2 nearest (1.5, 1.5, 2) that is not a corner.
fn top_midside(mesh: &TetMesh) -> usize {
    let corners: std::collections::HashSet<usize> = (0..mesh.tet_count())
        .flat_map(|t| mesh.tet(t)[..4].to_vec())
        .collect();
    (0..mesh.nodes.len())
        .filter(|n| !corners.contains(n) && (mesh.nodes[*n][2] - 2.0).abs() < 1e-12)
        .min_by(|a, b| {
            let d = |n: usize| {
                let p = mesh.nodes[n];
                (p[0] - 1.5).powi(2) + (p[1] - 1.5).powi(2)
            };
            d(*a).total_cmp(&d(*b))
        })
        .unwrap()
}

#[test]
fn a_folded_element_is_made_straight_and_the_rest_is_left_alone() {
    let straight = block();
    let mut mesh = straight.clone();
    let n = top_midside(&mesh);
    // push the midside node of a top edge down, through the elements under it
    mesh.nodes[n][2] -= 1.4;
    let folded: Vec<usize> = (0..mesh.tet_count())
        .filter(|&t| min_jacobian(&mesh, t) <= 0.0)
        .collect();
    assert!(!folded.is_empty(), "the push did not fold an element");
    let users: Vec<usize> = (0..mesh.tet_count())
        .filter(|&t| mesh.tet(t).contains(&n))
        .collect();
    let count = straighten_inverted(&mut mesh);
    // the pushed node is shared, so straightening one folded element can mend the others
    assert!(
        count >= 1 && count <= folded.len().min(users.len()),
        "{count}"
    );
    // every Jacobian positive again, and the box's volume (4 x 3 x 2) exactly
    for t in 0..mesh.tet_count() {
        assert!(min_jacobian(&mesh, t) > 0.0, "element {t}");
    }
    let v: f64 = (0..mesh.tet_count())
        .map(|t| {
            sf_fem::element::volume_shares(mesh.kind, &mesh.tet_points(t))
                .unwrap()
                .iter()
                .sum::<f64>()
        })
        .sum();
    assert!((v - 24.0).abs() < 1e-9, "{v}");
    // the node is back in the middle of its edge, and nothing else moved
    for (k, (a, b)) in mesh.nodes.iter().zip(&straight.nodes).enumerate() {
        for d in 0..3 {
            assert!((a[d] - b[d]).abs() < 1e-12, "node {k} moved");
        }
    }
}

#[test]
fn a_gently_curved_element_is_kept_and_a_badly_distorted_one_only_on_request() {
    let mut mesh = block();
    let n = top_midside(&mesh);
    // a gentle bulge: still a positive Jacobian with a high ratio, nothing to do
    mesh.nodes[n][2] += 0.05;
    let before = mesh.nodes.clone();
    assert_eq!(straighten_inverted(&mut mesh), 0);
    assert_eq!(straighten_distorted(&mut mesh, 0.1), 0);
    assert_eq!(mesh.nodes, before);
    // a strong dent: positive but nearly folded (ratio between 0 and 0.1)
    let mut dented = None;
    for k in 1..400 {
        let mut m = block();
        m.nodes[n][2] -= 0.002 * k as f64;
        let worst = (0..m.tet_count())
            .map(|t| ratio(&m, t))
            .fold(f64::INFINITY, f64::min);
        if worst > 0.0 && worst < 0.1 {
            dented = Some(m);
            break;
        }
    }
    let mut m = dented.expect("no push gives a ratio between 0 and 0.1");
    assert_eq!(straighten_inverted(&mut m), 0, "not inverted: kept");
    let count = straighten_distorted(&mut m, 0.1);
    assert!(count >= 1);
    for t in 0..m.tet_count() {
        assert!(ratio(&m, t) > 0.1, "element {t}: {}", ratio(&m, t));
    }
}

#[test]
fn linear_meshes_and_elements_inverted_at_their_corners_are_left_as_they_are() {
    let mut t4 = box_tets(1.0, 1.0, 1.0, 1, 1, 1).unwrap();
    let before = t4.nodes.clone();
    assert_eq!(straighten_inverted(&mut t4), 0);
    assert_eq!(t4.nodes, before);
    // one T10 element turned inside out at its corners: straightening cannot help
    let corners = [
        [0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0],
    ];
    let one = TetMesh::new(corners.to_vec(), TetKind::T4, vec![0, 1, 2, 3])
        .unwrap()
        .to_t10();
    assert!(one.tet_signed_volume(0) < 0.0);
    let mut m = one.clone();
    assert_eq!(straighten_inverted(&mut m), 0);
    assert_eq!(m.nodes, one.nodes);
}
