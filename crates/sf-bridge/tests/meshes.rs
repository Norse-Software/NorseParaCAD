#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A reference mesh in the scene the window draws: its triangles, its number (which belongs to
//! its feature) and what a ray hits.

use serde_json::json;
use sf_bridge::meshes::{is_mesh, mesh_id};
use sf_bridge::scene_of;
use sf_mcp::start_session;

/// A tetrahedron with the corner at the origin and legs of 10, 20 and 30: volume 1000.
const TETRA: &str = "v 0 0 0\nv 10 0 0\nv 0 20 0\nv 0 0 30\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n";

#[test]
fn a_mesh_is_a_body_of_the_scene_that_can_be_hit_and_keeps_its_number() {
    let dir = std::env::temp_dir().join(format!("sf-bridge-mesh-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("t.obj"), TETRA).unwrap();
    let h = start_session(Some(dir.clone()));
    let doc = h.call("part.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    h.call(
        "feature.add_primitive",
        json!({"kind": "box", "a": 5, "b": 5, "c": 5, "origin": [-50, 0, 0]}),
    );
    let add = |dx: i32| {
        let r = h.call("feature.add_mesh", json!({"path": "t.obj", "dx": dx}));
        assert_eq!(r["ok"], json!(true), "{r}");
        r["result"]["feature"].as_i64().unwrap()
    };
    let (first, second) = (add(0), add(100));
    let scene = |doc: &str| {
        let doc = doc.to_owned();
        h.run(move |s, _| scene_of(s, &doc)).unwrap()
    };
    let s = scene(&doc);
    assert_eq!(s.bodies.len(), 3);
    assert!(!is_mesh(s.bodies[0].id), "the solid is none");
    let body = s
        .bodies
        .iter()
        .find(|b| Some(b.id) == mesh_id(second))
        .expect("the second mesh");
    assert!(is_mesh(body.id));
    let triangles: usize = body
        .faces
        .iter()
        .flatten()
        .map(|f| f.triangles().count())
        .sum();
    assert_eq!(triangles, 4);
    // looking down on (102, 2): the slope x/10 + y/20 + z/30 = 1 is at z = 30 (1 - 0.2 - 0.1) = 21
    let hit = sf_viewport::ray_hit(s.bodies.iter(), [102.0, 2.0, 100.0], [0.0, 0.0, -1.0])
        .expect("the mesh is hit");
    assert_eq!(hit.body, body.id);
    assert!((hit.point[2] - 21.0).abs() < 1e-4, "{:?}", hit.point);
    // the row of the tree knows what the mesh measures: 10 x 20 x 30 / 6
    let row = s.features.iter().find(|f| f.id == second).unwrap();
    let mesh = &row.outline.as_ref().unwrap()["mesh"];
    assert!(
        (mesh["volume"].as_f64().unwrap() - 1000.0).abs() < 1e-9,
        "{mesh}"
    );
    // the first one taken away: the second is still the same body
    let id = body.id;
    let r = h.call("feature.remove", json!({"feature": first}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let s = scene(&doc);
    assert_eq!(s.bodies.len(), 2);
    assert!(s.bodies.iter().any(|b| b.id == id));
    let _ = std::fs::remove_dir_all(&dir);
}
