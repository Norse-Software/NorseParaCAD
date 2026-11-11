#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The finite element check on a bearing housing: a round flange of 150 mm across with six bolt
//! holes, a hub with a bearing seat, six ribs, a fillet of 4 at the hub and a round of 2 on the
//! rim. A normal machine part with small rounds on a large outline: the case that used to fail to
//! mesh (a refinement box of millions of samples around the rim round, more nodes than the cap).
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

/// The bearing housing of the program's demonstration scene, made with the same commands.
pub fn housing(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.ok("part.new", json!({}));
    let sk = rig.ok(
        "sketch.new",
        json!({"plane": "XY", "name": "Flange sketch"}),
    )["sketch"]
        .clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 75}),
    );
    for k in 0..6 {
        let a = (30.0 + 60.0 * k as f64).to_radians();
        rig.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [60.0 * a.cos(), 60.0 * a.sin()], "radius": 5.5}),
        );
    }
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 14, "name": "Flange"}),
    );
    let hub = rig.ok("sketch.new", json!({"plane": "XY", "name": "Hub sketch"}))["sketch"].clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": hub, "center": [0, 0], "radius": 45}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": hub, "distance": 60, "name": "Hub"}),
    );
    let sp = rig.ok(
        "sketch.new",
        json!({"plane": "XY", "name": "Spigot sketch"}),
    )["sketch"]
        .clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sp, "center": [0, 0], "radius": 50}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sp, "distance": 4, "reversed": true, "name": "Spigot"}),
    );
    rig.ok(
        "feature.add_fillet",
        json!({"radius": 4, "edges": [{"where": {"type": "circle", "radius": 45, "at": {"axis": "z", "value": 14}}}], "name": "Hub fillet"}),
    );
    let bs = rig.ok(
        "sketch.new",
        json!({"face": {"near": [0, 0, 60]}, "name": "Bore sketch"}),
    )["sketch"]
        .clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": bs, "center": [0, 0], "radius": 20}),
    );
    rig.ok(
        "feature.add_hole",
        json!({"sketch_id": bs, "diameter": 40, "hole_type": "counterbore", "cb_diameter": 62, "cb_depth": 16, "name": "Bearing seat"}),
    );
    let rs = rig.ok("sketch.new", json!({"plane": "XZ", "name": "Rib sketch"}))["sketch"].clone();
    rig.ok(
        "sketch.add_line",
        json!({"sketch": rs, "from": [45, 46], "to": [68, 14]}),
    );
    let rib = rig.ok(
        "feature.add_rib",
        json!({"sketch_id": rs, "thickness": 8, "name": "Rib"}),
    );
    rig.ok(
        "feature.add_pattern",
        json!({"mode": "circular", "parents": [rib["feature"]], "count1": 6, "axis": "Z", "name": "Rib pattern"}),
    );
    rig.ok(
        "feature.add_chamfer",
        json!({"distance": 2, "edges": [{"where": {"type": "circle", "radius": 45, "at": {"axis": "z", "value": 60}}}], "name": "Top chamfer"}),
    );
    rig.ok(
        "feature.add_fillet",
        json!({"radius": 2, "edges": [{"where": {"type": "circle", "radius": 75}}], "name": "Rim round"}),
    );
    rig.material("Steel S235");
    rig
}

/// The housing's volume by hand (mm^3), every feature on its own:
/// * flange: a disc of radius 75 and 14 high, less six bolt holes of radius 5.5;
/// * hub: radius 45 from z = 14 to 60; spigot: radius 50 from z = -4 to 0;
/// * bearing seat: a bore of radius 20 from z = -4 to 44 and a counterbore of radius 31 from 44
///   to 60;
/// * six ribs: right triangles with legs 23 (along x) and 32 (along z), 8 thick;
/// * the fillet of 4 between hub and flange adds `r^2 (1 - pi/4)` in cross-section, its centroid
///   `(10 - 3 pi) / (12 - 3 pi) r` from each wall, except where the ribs stand (8 mm of every
///   rib's width is inside the rib already);
/// * the chamfer of 2 at the hub's top takes a triangle of 2 x 2 / 2 at radius 45 - 2/3;
/// * the rounds of 2 on both rim edges take `r^2 (1 - pi/4)` each at radius 75 less the centroid
///   distance.
fn housing_volume_by_hand() -> f64 {
    use std::f64::consts::PI;
    let ring = |radius: f64, area: f64| 2.0 * PI * radius * area;
    let flange = PI * 75f64.powi(2) * 14.0 - 6.0 * PI * 5.5f64.powi(2) * 14.0;
    let hub = PI * 45f64.powi(2) * 46.0;
    let spigot = PI * 50f64.powi(2) * 4.0;
    let seat = PI * 20f64.powi(2) * 48.0 + PI * 31f64.powi(2) * 16.0;
    let ribs = 6.0 * 0.5 * 23.0 * 32.0 * 8.0;
    let corner = |r: f64| r * r * (1.0 - PI / 4.0);
    let centroid = |r: f64| (10.0 - 3.0 * PI) / (12.0 - 3.0 * PI) * r;
    let fillet_radius = 45.0 + centroid(4.0);
    let fillet = ring(fillet_radius, corner(4.0)) * (1.0 - 6.0 * 8.0 / (2.0 * PI * fillet_radius));
    let chamfer = ring(45.0 - 2.0 / 3.0, 2.0);
    let rounds = 2.0 * ring(75.0 - centroid(2.0), corner(2.0));
    flange + hub + spigot - seat + ribs + fillet - chamfer - rounds
}

fn number_in(message: &str) -> f64 {
    // "... would have about 401201 nodes ..." or "... would have 135341 nodes ..."
    let after = message.split("would have ").nth(1).expect(message);
    let digits: String = after
        .trim_start_matches("about ")
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    digits.parse().expect(message)
}

/// The housing held on the underside of its flange and pressed down on the top of its hub. With
/// the automatic sizes it must mesh under the node cap and solve, and the mesh must fill the
/// housing's volume worked out by hand, have a positive Jacobian in every element, and carry
/// a reaction that balances the load.
#[test]
fn the_bearing_housing_meshes_with_the_automatic_sizes_and_solves() {
    if !mesher() {
        return;
    }
    let mut rig = housing("fem-housing");
    let force = 50_000.0;
    rig.support([65.0, 0.0, 0.0], "fixed");
    rig.force([0.0, 37.0, 60.0], force, [0.0, 0.0, -1.0]);
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    let fe = &r["fem"];
    eprintln!(
        "housing: maxh {} mm, {} nodes, straightened {}, volume error {}, quality {}",
        fe["maxh_mm"],
        fe["nodes"],
        fe["straightened_elements"],
        fe["volume_error"],
        fe["quality"]["message"]
    );
    assert!(f(&fe["nodes"]) <= 100_000.0, "{fe}");
    assert!(f(&fe["nodes"]) > 20_000.0, "{fe}");
    // the hand volume, the kernel's and the mesh's
    let hand = housing_volume_by_hand();
    assert!(
        near(f(&fe["solid_volume_mm3"]), hand, 0.002),
        "{} against {hand}",
        fe["solid_volume_mm3"]
    );
    assert!(
        near(f(&fe["mesh_volume_mm3"]), hand, 0.005),
        "{} against {hand}",
        fe["mesh_volume_mm3"]
    );
    // no element inverted: every Jacobian positive
    assert!(
        f(&fe["quality"]["min_jacobian_ratio"]) > 0.0,
        "{}",
        fe["quality"]
    );
    assert_ne!(fe["quality"]["verdict"], "Reject");
    // the reaction balances the load
    assert!(
        near(f(&fe["reaction_total_n"][2]), force, 1e-6),
        "{}",
        fe["reaction_total_n"]
    );
    assert!(r["min_safety"].is_number(), "{r}");
}

/// The housing's flange (150 mm across, six bolt holes, a round of 2 on both rim edges) with a
/// long hub (radius 45, 200 high, a bore of radius 20, a fillet of 4 at its foot): a housing
/// whose hub is a cantilever tube. Held on the flange's underside and pushed sideways on the
/// hub's top face with `F`, the hub is bent by `M = F (200 - z)` at height `z` (the flange's own
/// give does not change the moment: the tube is statically determinate above it), so at its
/// outer surface `sigma = M c / I` with `c = 45` and `I = pi (45^4 - 20^4) / 4` where the
/// surface faces the load's direction, and the shear stress is zero there.
fn tall_housing(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.ok("part.new", json!({}));
    let sk = rig.ok(
        "sketch.new",
        json!({"plane": "XY", "name": "Flange sketch"}),
    )["sketch"]
        .clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [0, 0], "radius": 75}),
    );
    for k in 0..6 {
        let a = (30.0 + 60.0 * k as f64).to_radians();
        rig.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [60.0 * a.cos(), 60.0 * a.sin()], "radius": 5.5}),
        );
    }
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 14, "name": "Flange"}),
    );
    let hub = rig.ok("sketch.new", json!({"plane": "XY", "name": "Hub sketch"}))["sketch"].clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": hub, "center": [0, 0], "radius": 45}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": hub, "distance": 200, "name": "Hub"}),
    );
    rig.ok(
        "feature.add_fillet",
        json!({"radius": 4, "edges": [{"where": {"type": "circle", "radius": 45, "at": {"axis": "z", "value": 14}}}], "name": "Hub fillet"}),
    );
    let bs = rig.ok(
        "sketch.new",
        json!({"face": {"near": [0, 0, 200]}, "name": "Bore sketch"}),
    )["sketch"]
        .clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": bs, "center": [0, 0], "radius": 20}),
    );
    rig.ok(
        "feature.add_hole",
        json!({"sketch_id": bs, "diameter": 40, "name": "Bore"}),
    );
    rig.ok(
        "feature.add_fillet",
        json!({"radius": 2, "edges": [{"where": {"type": "circle", "radius": 75}}], "name": "Rim round"}),
    );
    rig.material("Steel S235");
    rig
}

#[test]
fn a_housing_with_a_long_hub_bends_as_a_cantilever_tube() {
    if !mesher() {
        return;
    }
    use std::f64::consts::PI;
    let mut rig = tall_housing("fem-housing-tall");
    let force = 10_000.0;
    rig.support([65.0, 0.0, 0.0], "fixed");
    rig.force([0.0, 32.0, 200.0], force, [1.0, 0.0, 0.0]);
    let r = rig.ok("analysis.check", json!({"method": "fem", "overlay": true}));
    let fe = &r["fem"];
    eprintln!(
        "tall housing: maxh {} mm, {} nodes, straightened {}, quality {}",
        fe["maxh_mm"], fe["nodes"], fe["straightened_elements"], fe["quality"]["message"]
    );
    assert!(f(&fe["nodes"]) <= 100_000.0, "{fe}");
    assert!(
        f(&fe["quality"]["min_jacobian_ratio"]) > 0.0,
        "{}",
        fe["quality"]
    );
    assert!(
        near(f(&fe["reaction_total_n"][0]), -force, 1e-6)
            || near(f(&fe["reaction_total_n"][0]), force, 1e-6),
        "{}",
        fe["reaction_total_n"]
    );
    let i = PI * (45f64.powi(4) - 20f64.powi(4)) / 4.0;
    let o = &r["overlay"];
    for z in [80.0, 120.0] {
        // the outer surface within 8 degrees of the load's direction (both sides), 10 mm of
        // height: von Mises is the bending stress there, times the cosine of the angle
        let mut got = Vec::new();
        for (p, n) in o["positions"]
            .as_array()
            .unwrap()
            .iter()
            .zip(o["safety"].as_array().unwrap())
        {
            let p = [f(&p[0]), f(&p[1]), f(&p[2])];
            let radius = p[0].hypot(p[1]);
            let cos = p[0].abs() / radius;
            if (radius - 45.0).abs() < 0.3
                && (p[2] - z).abs() <= 5.0
                && cos > 8f64.to_radians().cos()
            {
                let want = force * (200.0 - p[2]) * 45.0 * cos / i;
                got.push((235.0 / f(n), want));
            }
        }
        assert!(got.len() >= 4, "{} points at z = {z}", got.len());
        let mean = got.iter().map(|g| g.0).sum::<f64>() / got.len() as f64;
        let want = got.iter().map(|g| g.1).sum::<f64>() / got.len() as f64;
        eprintln!(
            "z = {z}: von Mises {mean:.3} MPa over {} points, M c / I = {want:.3}",
            got.len()
        );
        assert!(near(mean, want, 0.05), "z = {z}: {mean} against {want}");
    }
}

/// The node estimate for a size the person gives is monotonic: a larger element size never
/// estimates more nodes, and every size too fine for the cap is refused for its node count, not
/// for a refinement box (the housing's small rounds used to make every size fail that way).
#[test]
fn the_estimate_falls_as_the_given_element_size_grows() {
    if !mesher() {
        return;
    }
    let mut rig = housing("fem-housing-estimate");
    rig.support([65.0, 0.0, 0.0], "fixed");
    rig.force([0.0, 37.0, 60.0], 1000.0, [0.0, 0.0, -1.0]);
    let mut last = f64::INFINITY;
    // (sizes from 4 mm up fit under the cap since curved faces are meshed at r / 2, not r / 5)
    for size in [1.25, 1.5, 2.0, 2.5, 3.0] {
        rig.ok(
            "analysis.set_options",
            json!({"method": "fem", "mesh_size": size}),
        );
        let (code, message) = rig.err("analysis.check", json!({"method": "fem"}));
        assert_eq!(code, "mesh_too_large", "{size}: {message}");
        assert!(
            message.contains("about"),
            "estimated before meshing: {message}"
        );
        let n = number_in(&message);
        eprintln!("given {size} mm: about {n} nodes");
        assert!(n < last, "{size} mm estimates {n}, not fewer than {last}");
        assert!(n > 100_000.0);
        last = n;
    }
}

/// The elements of `mesh` a line from `a` to `b` passes through: 400 points along it, each put
/// in the element that holds it (by the signs of the four volumes it makes with the element's
/// faces), counted once each.
fn elements_on_line(mesh: &sf_fem::TetMesh, a: [f64; 3], b: [f64; 3]) -> Vec<usize> {
    let vol = |p: [[f64; 3]; 4]| {
        let u = [0, 1, 2].map(|k| p[1][k] - p[0][k]);
        let v = [0, 1, 2].map(|k| p[2][k] - p[0][k]);
        let w = [0, 1, 2].map(|k| p[3][k] - p[0][k]);
        u[0] * (v[1] * w[2] - v[2] * w[1]) - u[1] * (v[0] * w[2] - v[2] * w[0])
            + u[2] * (v[0] * w[1] - v[1] * w[0])
    };
    let mut seen = std::collections::BTreeSet::new();
    for i in 0..400 {
        let f = (i as f64 + 0.5) / 400.0;
        let q = [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * f);
        for t in 0..mesh.tet_count() {
            let p = mesh.tet_points(t);
            let c = [p[0], p[1], p[2], p[3]];
            let lo = |k: usize| c.iter().map(|x| x[k]).fold(f64::INFINITY, f64::min);
            let hi = |k: usize| c.iter().map(|x| x[k]).fold(f64::NEG_INFINITY, f64::max);
            if (0..3).any(|k| q[k] < lo(k) || q[k] > hi(k)) {
                continue;
            }
            let total = vol(c);
            if (0..4).all(|j| {
                let mut d = c;
                d[j] = q;
                vol(d) * total.signum() >= 0.0
            }) {
                seen.insert(t);
                break;
            }
        }
    }
    seen.into_iter().collect()
}

/// How many elements of their size fit across a wall of `thickness`: the thickness over the
/// mean length of the six edges between the corners of `elements`.
fn fit_across(mesh: &sf_fem::TetMesh, elements: &[usize], thickness: f64) -> f64 {
    let mut sum = 0.0;
    for &t in elements {
        let p = mesh.tet_points(t);
        for i in 0..4 {
            for j in (i + 1)..4 {
                sum += (0..3)
                    .map(|k| (p[i][k] - p[j][k]).powi(2))
                    .sum::<f64>()
                    .sqrt();
            }
        }
    }
    thickness / (sum / (6.0 * elements.len() as f64))
}

/// Tux's bar for the public alpha: the housing's mesh is not Poor. With the automatic sizes it
/// stays under the node cap, is not Poor (nor Reject), fills the housing's volume (the kernel's
/// and the one worked out by hand), has every element's corners in positive order, finds the
/// ribs (8 mm, the thinnest wall by construction) as the thinnest wall, and has at least two
/// elements across every rib: the rib's 8 mm over the mean edge of the elements a line straight
/// through it passes through, found here for three lines through each of the six ribs.
#[test]
fn the_bearing_housing_mesh_is_not_poor_and_has_two_elements_across_its_ribs() {
    if !mesher() {
        return;
    }
    let mut rig = housing("fem-housing-quality");
    rig.support([65.0, 0.0, 0.0], "fixed");
    rig.force([0.0, 37.0, 60.0], 50_000.0, [0.0, 0.0, -1.0]);
    let kept = sf_analysis::fem::KeptMesh::default();
    rig.s.ext::<sf_analysis::fem::KeepMesh>().0 = Some(kept.clone());
    let started = std::time::Instant::now();
    let r = rig.ok("analysis.check", json!({"method": "fem"}));
    let fe = &r["fem"];
    eprintln!(
        "housing: maxh {} mm, {} nodes, quality {}, thinnest wall {}, {:.1} s ({} s meshing), times {}",
        fe["maxh_mm"],
        fe["nodes"],
        fe["quality"]["message"],
        fe["thinnest_wall"],
        started.elapsed().as_secs_f64(),
        fe["mesh_seconds"],
        fe["times"]
    );
    let verdict = fe["quality"]["verdict"].as_str().unwrap();
    assert!(verdict == "Good" || verdict == "Warn", "{}", fe["quality"]);
    assert!(f(&fe["nodes"]) <= 100_000.0, "{fe}");
    // the volumes: the kernel's against the hand's, the mesh's against both
    let hand = housing_volume_by_hand();
    let solid = f(&fe["solid_volume_mm3"]);
    assert!(near(solid, hand, 0.002), "{solid} against {hand}");
    assert!(near(f(&fe["mesh_volume_mm3"]), solid, 0.002), "{fe}");
    // the thinnest wall is a rib's 8 mm, measured in a rib
    let t = &fe["thinnest_wall"];
    assert!(near(f(&t["thickness_mm"]), 8.0, 0.02), "{t}");
    let m = [f(&t["middle"][0]), f(&t["middle"][1]), f(&t["middle"][2])];
    let radius = m[0].hypot(m[1]);
    assert!((45.0..=68.0).contains(&radius) && m[2] > 14.0, "{t}");
    assert!(f(&t["elements_across"]) >= 2.0, "{t}");
    let mesh = kept.lock().unwrap().clone().expect("the mesh was kept");
    assert_eq!(mesh.nodes.len() as f64, f(&fe["nodes"]));
    // every element's corners in positive order (straight-sided volume above zero)
    for e in 0..mesh.tet_count() {
        assert!(mesh.tet_signed_volume(e) > 0.0, "element {e}");
    }
    // across every rib, at three places along it: from y = -4 to 4 in the rib's own frame (the
    // rib at angle a stands in the plane through the axis at that angle; its top runs from
    // (45, 46) to (68, 14) in radius and height)
    let mut worst = f64::INFINITY;
    for k in 0..6 {
        let a = (60.0 * k as f64).to_radians();
        let (c, s) = (a.cos(), a.sin());
        for (r, z) in [(50.0, 25.0), (56.0, 20.0), (62.0, 17.0)] {
            let at = |y: f64| [r * c - y * s, r * s + y * c, z];
            let on = elements_on_line(&mesh, at(-4.0), at(4.0));
            let across = fit_across(&mesh, &on, 8.0);
            worst = worst.min(across);
            assert!(
                across >= 2.0,
                "rib {k} at radius {r}: {across:.2} elements across ({} on the line)",
                on.len()
            );
        }
    }
    eprintln!("fewest elements across a rib: {worst:.2}");
}
