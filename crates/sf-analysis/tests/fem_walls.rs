#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The finite element check and thin walls, and the node limit of the setup:
//!
//! * a plate 1 mm thick meshed with a large element size the person gives has fewer than two
//!   elements across: the quality says so as a warning, with where;
//! * a 4 mm plate with the automatic sizes gets its walls refined, and nothing is said; a 1 mm
//!   one, whose refined walls would not fit under the node cap, is meshed at the global size and
//!   warned about;
//! * `node_limit` is kept in the setup (10 000 to 300 000, 0 for the default), refused outside
//!   that, used as the cap, and warned about above the default.
//!
//! The tests that mesh skip (and say `SKIPPED`) when the mesher library is not there;
//! `SF_NETGEN_REQUIRE=1` makes that a failure.

mod common;

use common::*;
use serde_json::json;

fn mesher() -> bool {
    match sf_netgen::Mesher::load() {
        Ok(_) => true,
        Err(e) => {
            assert!(
                std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
                "the mesher is required: {e}"
            );
            eprintln!("SKIPPED: {e}");
            false
        }
    }
}

/// A plate `a` x `b` x `t`, held at one end and pulled at the other.
fn plate(label: &str, a: f64, b: f64, t: f64) -> Rig {
    let mut rig = Rig::new(label);
    rig.bar(a, b, t);
    rig.material("Steel S235");
    rig.support([0.0, b / 2.0, t / 2.0], "fixed");
    rig.force([a, b / 2.0, t / 2.0], 100.0, [1.0, 0.0, 0.0]);
    rig
}

#[test]
fn too_few_elements_across_the_thinnest_wall_is_a_warning_with_the_place() {
    if !mesher() {
        return;
    }
    let mut rig = plate("fem-walls-coarse", 80.0, 40.0, 1.0);
    rig.ok(
        "analysis.set_options",
        json!({"method": "fem", "mesh_size": 8}),
    );
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    let fe = &r["fem"];
    let t = &fe["thinnest_wall"];
    eprintln!("given 8 mm: {t}; {}", fe["quality"]["message"]);
    assert!(near(f(&t["thickness_mm"]), 1.0, 1e-6), "{t}");
    assert!(f(&t["elements_across"]) < 2.0, "{t}");
    assert_ne!(fe["quality"]["verdict"], "Good", "{}", fe["quality"]);
    let m = fe["quality"]["message"].as_str().unwrap();
    assert!(
        m.contains("The thinnest wall (about 1.00 mm, near ("),
        "{m}"
    );
    assert!(
        m.contains("elements across it") && m.contains("fewer than 2"),
        "{m}"
    );
    assert!(r["warnings"].to_string().contains("thinnest wall"), "{r}");
    // the place is in the plate's middle plane
    assert!((f(&t["middle"][2]) - 0.5).abs() < 1e-6, "{t}");
}

#[test]
fn with_the_automatic_sizes_a_plate_gets_two_elements_across() {
    if !mesher() {
        return;
    }
    let mut rig = plate("fem-walls-auto", 60.0, 30.0, 4.0);
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    let fe = &r["fem"];
    let t = &fe["thinnest_wall"];
    eprintln!(
        "automatic: {t}; {} nodes; {}",
        fe["nodes"], fe["quality"]["message"]
    );
    assert!(near(f(&t["thickness_mm"]), 4.0, 1e-6), "{t}");
    assert!(f(&t["elements_across"]) >= 2.0, "{t}");
    assert!(
        !fe["quality"]["message"]
            .as_str()
            .unwrap()
            .contains("thinnest wall")
    );
}

/// A plate 1 mm thick, 80 x 40: refining its walls would take more than a million nodes, so it is
/// meshed at the global size (the wall), as it was before the wall rule, and both warnings say so.
#[test]
fn a_wall_too_thin_to_refine_under_the_cap_is_meshed_as_before_and_warned_about() {
    if !mesher() {
        return;
    }
    let mut rig = plate("fem-walls-too-thin", 80.0, 40.0, 1.0);
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    let fe = &r["fem"];
    eprintln!(
        "1 mm automatic: {} nodes, {}",
        fe["nodes"], fe["thinnest_wall"]
    );
    assert!((f(&fe["maxh_mm"]) - 1.0).abs() < 1e-6, "{fe}");
    let w = r["warnings"].to_string();
    assert!(
        w.contains("could not be meshed finer than the global element size"),
        "{w}"
    );
    assert!(f(&fe["thinnest_wall"]["elements_across"]) < 2.0);
    assert!(w.contains("The thinnest wall (about 1.00 mm"), "{w}");
}

#[test]
fn the_node_limit_is_kept_checked_used_and_warned_about() {
    let mut rig = Rig::new("fem-walls-limit");
    rig.bar(200.0, 20.0, 10.0);
    rig.material("Steel S235");
    let v = rig.ok("analysis.set_options", json!({"node_limit": 150_000}));
    assert_eq!(v["options"]["node_limit"], json!(150_000));
    for bad in [9_999, 300_001, 1_000_000] {
        let (code, m) = rig.err("analysis.set_options", json!({"node_limit": bad}));
        assert_eq!(code, "invalid_input", "{m}");
        assert!(m.contains("node_limit") && m.contains("300000"), "{m}");
    }
    assert_eq!(
        rig.ok("analysis.set_options", json!({"node_limit": 300_000}))["options"]["node_limit"],
        json!(300_000)
    );
    // 0 and the default itself go back to none
    let v = rig.ok("analysis.set_options", json!({"node_limit": 0}));
    assert!(v["options"]["node_limit"].is_null(), "{v}");
    let v = rig.ok("analysis.set_options", json!({"node_limit": 100_000}));
    assert!(v["options"]["node_limit"].is_null(), "{v}");
    if !mesher() {
        return;
    }
    rig.support([0.0, 10.0, 5.0], "fixed");
    rig.force([200.0, 10.0, 5.0], 100.0, [0.0, 0.0, -1.0]);
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    assert_eq!(r["fem"]["node_limit"], json!(100_000));
    assert!(!r["warnings"].to_string().contains("node limit is"), "{r}");
    rig.ok("analysis.set_options", json!({"node_limit": 150_000}));
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    assert_eq!(r["fem"]["node_limit"], json!(150_000));
    let w = r["warnings"].to_string();
    assert!(
        w.contains("The node limit is 150000, above the default 100000"),
        "{w}"
    );
    assert!(w.contains("memory"), "{w}");
    // a limit the mesh does not fit is the cap: a size too fine for 10 000 is refused for it
    rig.ok(
        "analysis.set_options",
        json!({"node_limit": 10_000, "mesh_size": 2}),
    );
    let (code, m) = rig.err("analysis.check", json!({"method": "fem"}));
    assert_eq!(code, "mesh_too_large", "{m}");
    assert!(m.contains("limit of 10000"), "{m}");
}
