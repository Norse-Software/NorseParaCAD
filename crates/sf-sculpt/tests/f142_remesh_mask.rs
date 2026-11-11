#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A mask follows the layer when the skin is remeshed.

mod cmd_common;

use cmd_common::{Rig, close};
use serde_json::{Value, json};

fn mesh_points(rig: &mut Rig) -> Vec<[f64; 3]> {
    let m: Value = rig.ok("sculpt.mesh", json!({"include_mesh": true}));
    serde_json::from_value(m["points"].clone()).unwrap()
}

#[test]
fn the_mask_is_carried_over_to_the_finer_skin() {
    let mut rig = Rig::new();
    rig.ok(
        "sculpt.create",
        json!({"name": "cube", "shape": "box", "width": 40, "depth": 40, "height": 20, "resolution": 10}),
    );
    rig.ok("sculpt.layer_add", json!({"name": "a"}));
    rig.ok(
        "sculpt.mask_set",
        json!({"layer": "a", "action": "set", "point": [20, 20, 20], "radius": 9, "value": 0}),
    );
    let r = rig.ok("sculpt.remesh", json!({"resolution": 20}));
    assert_eq!(r["resolution"], json!(20));
    // masked points were counted on the coarse skin; the fine one has more of them
    let masked = r["layers"][0]["masked"].as_u64().unwrap();
    assert!(masked > 40, "{masked}");
    rig.ok(
        "sculpt.stroke",
        json!({"layer": "a", "at_point": [20, 20, 20], "radius": 16, "depth": 2,
               "brush": {"falloff": "constant"}}),
    );
    let mut protected = 0;
    let mut free = 0;
    for p in mesh_points(&mut rig) {
        if p[2] < 10.0 || p[0] < 0.5 || p[0] > 39.5 || p[1] < 0.5 || p[1] > 39.5 {
            continue;
        }
        let d = ((p[0] - 20.0).powi(2) + (p[1] - 20.0).powi(2)).sqrt();
        if d < 3.0 {
            close(p[2], 20.0, 1e-9, "inside the mask");
            protected += 1;
        } else if (15.0..16.0).contains(&d) {
            close(p[2], 22.0, 1e-9, "outside the mask");
            free += 1;
        }
    }
    assert!(protected > 5 && free > 5, "{protected} {free}");
}
