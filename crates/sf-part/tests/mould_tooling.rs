#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Mould tooling: a runner that splits into branches, gates at the cavity and cooling channels.
//! Every volume is worked out here from the sizes of the cuts (cylinders, boxes, the crossing of
//! two equal cylinders), not read from the program: the block is x -20..60, y -20..50, z -20..40
//! with the part (40 x 30 x 20 from the origin) and the parting plane at z = 10.

mod common;

use std::f64::consts::PI;
use std::path::PathBuf;

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * a.abs().max(b.abs()).max(1.0)
}

/// Two cut volumes agree: they are got by taking one block volume from another (the volume
/// integral of a 150 000 mm3 block is good to about 1e-8 of that), so the room is 0.02 mm3.
fn cut_near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.02
}

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    r.call(&mut s, "part.new", json!({}));
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn volume_of(r: &CommandRegistry, s: &mut Session, name: &str) -> f64 {
    ok(&run(r, s, "part.measure", json!({})))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no body {name}"))["volume"]
        .as_f64()
        .unwrap()
}

fn first_error(r: &CommandRegistry, s: &mut Session) -> String {
    ok(&run(r, s, "part.rebuild", json!({})))["errors"][0]["message"]
        .as_str()
        .unwrap_or("")
        .to_owned()
}

fn report(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(&run(r, s, "mould.report", json!({})))["moulds"][0].clone()
}

fn lines(r: &CommandRegistry, s: &mut Session, sk: i64, pts: &[[f64; 2]]) {
    for w in pts.windows(2) {
        ok(&run(
            r,
            s,
            "sketch.add_line",
            json!({"sketch": sk, "from": w[0], "to": w[1]}),
        ));
    }
}

/// A path drawn on the parting plane (z = 10); the id of its sketch.
fn path(r: &CommandRegistry, s: &mut Session, pts: &[[f64; 2]]) -> i64 {
    let sk = ok(&run(r, s, "sketch.new", json!({"plane": "Work Plane"})))["sketch"]
        .as_i64()
        .unwrap();
    lines(r, s, sk, pts);
    sk
}

/// The part with a work plane at z = 10, ready for runner sketches.
fn part(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    ));
    ok(&run(
        r,
        s,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 10}),
    ));
}

fn mould(r: &CommandRegistry, s: &mut Session, extra: Value) -> Value {
    let mut args = json!({"plane": "XY", "offset": 10, "margin": 20});
    for (k, v) in extra.as_object().unwrap() {
        args[k] = v.clone();
    }
    run(r, s, "feature.add_mould_split", args)
}

/// The two halves together.
fn halves(r: &CommandRegistry, s: &mut Session) -> f64 {
    volume_of(r, s, "Mould Cavity") + volume_of(r, s, "Mould Core")
}

/// Cavity and core each, with no tooling: the block 80 x 70 x 60 less the part and halved at z = 10.
const HALF: f64 = 80.0 * 70.0 * 30.0 - 40.0 * 30.0 * 10.0;
const BASE: f64 = 2.0 * HALF;

// ------------------------------------------------------------------ branches

#[test]
fn branches_that_touch_the_runner_take_the_volume_of_every_channel() {
    let (r, mut s) = setup();
    part(&r, &mut s);
    // the runner along x at y = 15, 10 long, r = 2; a branch up from y = 17 (touching the runner
    // along a line) 23 long and one down from y = 13, both r = 1.5 and clear of the part
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    let up = path(&r, &mut s, &[[-12.0, 17.0], [-12.0, 40.0]]);
    let down = path(&r, &mut s, &[[-12.0, 13.0], [-12.0, -10.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_size": 4, "runner_branches": [up, down], "branch_size": 3}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let nominal = PI * 4.0 * 10.0 + PI * 2.25 * 46.0;
    assert!(near(halves(&r, &mut s), BASE - nominal));
    // a runner in the plane puts half in each half
    assert!(near(
        volume_of(&r, &mut s, "Mould Cavity"),
        HALF - nominal / 2.0
    ));
    let rep = report(&r, &mut s);
    let runner = &rep["runner"];
    assert_eq!(runner["branches"], json!(2));
    assert!(near(runner["total_length"].as_f64().unwrap(), 56.0));
    assert!(near(runner["nominal_volume"].as_f64().unwrap(), nominal));
    assert!(near(
        runner["volume_cavity"].as_f64().unwrap() + runner["volume_core"].as_f64().unwrap(),
        nominal
    ));
}

#[test]
fn a_branch_that_joins_the_runner_end_on_takes_the_volume_of_the_union() {
    let (r, mut s) = setup();
    part(&r, &mut s);
    // the runner r = 2 along x to x = -10, then branches r = 1.5 leave from its end up and down y
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-10.0, 15.0]]);
    let up = path(&r, &mut s, &[[-10.0, 15.0], [-10.0, 40.0]]);
    let down = path(&r, &mut s, &[[-10.0, 15.0], [-10.0, -10.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_size": 4, "runner_branches": [up, down], "branch_size": 3}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let removed = BASE - halves(&r, &mut s);
    // the union worked out by counting the cells of a fine grid
    let inside = |x: f64, y: f64, z: f64| -> bool {
        let dz = z - 10.0;
        (x <= -10.0 && (y - 15.0).powi(2) + dz * dz <= 4.0)
            || ((y - 15.0) * (y - 15.0 - 25.0) <= 0.0
                && y >= 15.0
                && (x + 10.0).powi(2) + dz * dz <= 2.25)
            || ((-10.0..=15.0).contains(&y) && (x + 10.0).powi(2) + dz * dz <= 2.25)
    };
    // (a cell size that does not divide the radii: 0.1 would be off by a percent on the circles)
    let h = 0.0773;
    let mut cells = 0u64;
    let (nx, ny, nz) = ((11.0 / h) as u32, (50.0 / h) as u32, (4.0 / h) as u32);
    for i in 0..nx {
        for j in 0..ny {
            for k in 0..nz {
                let (x, y, z) = (
                    -18.0 + (f64::from(i) + 0.5) * h,
                    -10.0 + (f64::from(j) + 0.5) * h,
                    8.0 + (f64::from(k) + 0.5) * h,
                );
                if inside(x, y, z) {
                    cells += 1;
                }
            }
        }
    }
    let grid = cells as f64 * h * h * h;
    assert!(
        (removed - grid).abs() < 0.004 * grid,
        "removed {removed}, grid {grid}"
    );
    // the overlap at the joint is taken off the nominal volume
    let nominal = report(&r, &mut s)["runner"]["nominal_volume"]
        .as_f64()
        .unwrap();
    assert!(near(nominal, PI * 4.0 * 8.0 + PI * 2.25 * 50.0));
    assert!(removed < nominal - 3.0, "{removed} vs {nominal}");
}

// ------------------------------------------------------------------ gates

#[test]
fn edge_pin_and_submarine_gates_cut_their_own_volume_in_the_other_half_from_a_trapezoid_runner() {
    // the trapezoid runner (6 wide, 3 deep, 10 degrees) is 10 long along x ending at x = -8
    let narrow = 6.0 - 2.0 * 3.0 * 10f64.to_radians().tan();
    let trap = 3.0 * (6.0 + narrow) / 2.0 * 10.0;
    for (runner_side, gate_side) in [("core", "cavity"), ("cavity", "core")] {
        // a place on the axis of each gate (z measured up from the face for the cavity side) and
        // how far the material of its half is from there: the slot is 1.5 thick (0.75 above the
        // middle), the hole and the tunnel 2 across (1 from the axis)
        let c30 = 30f64.to_radians().cos();
        let s30 = 30f64.to_radians().sin();
        for (style, extra, gate, probe, clear) in [
            // 4 across, 1.5 thick, 8 long
            (
                "edge",
                json!({"gate_width": 4, "gate_depth": 1.5, "gate_length": 8}),
                4.0 * 1.5 * 8.0,
                [-4.0, 15.0, 0.75],
                0.75,
            ),
            // a round hole 2 across, 5 long, up from the end of the runner
            (
                "pin",
                json!({"gate_width": 2, "gate_length": 5}),
                PI * 1.0 * 5.0,
                [-8.0, 15.0, 2.5],
                1.0,
            ),
            // a tunnel 2 across, 6 long, leaning 30 degrees, 5 along its axis
            (
                "submarine",
                json!({"gate_width": 2, "gate_length": 6, "gate_angle": 30}),
                PI * 1.0 * 6.0,
                [-8.0 + 5.0 * c30, 15.0, 5.0 * s30],
                1.0,
            ),
        ] {
            let (r, mut s) = setup();
            part(&r, &mut s);
            let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
            let mut args = json!({
                "runner_sketch": main, "runner_shape": "trapezoid", "runner_size": 6,
                "runner_depth": 3, "runner_angle": 10, "runner_side": runner_side,
                "gate_style": style, "gate_side": gate_side
            });
            for (k, v) in extra.as_object().unwrap() {
                args[k] = v.clone();
            }
            let v = mould(&r, &mut s, args);
            assert_eq!(ok(&v)["built"], json!(true), "{style} {gate_side}: {v}");
            let (cav, core) = (
                volume_of(&r, &mut s, "Mould Cavity"),
                volume_of(&r, &mut s, "Mould Core"),
            );
            // the runner takes its volume from its half; a gate that starts on the parting face
            // takes its from the half it leans or points into (the submarine's start disc is
            // half below the face: those cells are in the other half too)
            let (rc, gc) = if runner_side == "core" {
                (HALF - core, HALF - cav)
            } else {
                (HALF - cav, HALF - core)
            };
            assert!(
                cut_near(rc + gc, trap + gate),
                "{style} {gate_side}: runner half {rc}, gate half {gc}, wanted {trap} + {gate}"
            );
            assert!(cut_near(rc, trap) || style == "submarine", "{style} {rc}");
            let half = if gate_side == "cavity" {
                "Mould Cavity"
            } else {
                "Mould Core"
            };
            let sign = if gate_side == "cavity" { 1.0 } else { -1.0 };
            let at = [probe[0], probe[1], 10.0 + sign * probe[2]];
            let d = distance(&s, half, at);
            assert!((d - clear).abs() < 1e-6, "{style} {gate_side}: {d}");
            let rep = report(&r, &mut s);
            let g = &rep["gates"];
            assert_eq!(g["style"], json!(style));
            assert_eq!(g["count"], json!(1));
            assert!(cut_near(g["nominal_volume"].as_f64().unwrap(), gate));
            assert!(cut_near(g["volume_cut"].as_f64().unwrap(), gate), "{style}");
            // only the edge gate, 8 long, ends on the part's face at x = 0
            assert_eq!(
                g["reaches_part"],
                json!([style == "edge"]),
                "{style} reaches"
            );
        }
    }
}

#[test]
fn a_pin_gate_beside_the_part_touches_it_and_one_further_off_does_not() {
    for (x, reaches) in [(-1.0, true), (-8.0, false)] {
        let (r, mut s) = setup();
        part(&r, &mut s);
        let main = path(&r, &mut s, &[[-18.0, 15.0], [x, 15.0]]);
        let v = mould(
            &r,
            &mut s,
            json!({"runner_sketch": main, "runner_shape": "trapezoid", "runner_size": 4,
                   "runner_depth": 1.5, "runner_side": "core", "runner_angle": 5,
                   "gate_style": "pin", "gate_width": 2, "gate_length": 4}),
        );
        assert_eq!(ok(&v)["built"], json!(true), "{v}");
        assert_eq!(
            report(&r, &mut s)["gates"]["reaches_part"],
            json!([reaches])
        );
    }
}

#[test]
fn every_branch_gets_its_own_gate_and_the_volumes_add_up() {
    let (r, mut s) = setup();
    part(&r, &mut s);
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    let up = path(&r, &mut s, &[[-12.0, 17.0], [-12.0, 40.0]]);
    let down = path(&r, &mut s, &[[-12.0, 13.0], [-12.0, -10.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_size": 4, "runner_branches": [up, down],
               "branch_size": 3, "gate_style": "edge", "gate_width": 3, "gate_depth": 1,
               "gate_length": 3}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let runner = PI * 4.0 * 10.0 + PI * 2.25 * 46.0;
    // two slots 3 wide, 1 thick and 3 long, beyond the ends of the branches (y 40 to 43 and
    // -10 to -13), cut into the cavity half
    assert!(near(halves(&r, &mut s), BASE - runner - 2.0 * 9.0));
    let rep = report(&r, &mut s);
    assert_eq!(rep["gates"]["count"], json!(2));
    assert!(cut_near(rep["gates"]["volume_cut"].as_f64().unwrap(), 18.0));
    // each gate is cut on the cavity side: the cavity loses the half of the runner and 18
    assert!(near(
        volume_of(&r, &mut s, "Mould Cavity"),
        HALF - runner / 2.0 - 18.0
    ));
}

// ------------------------------------------------------------------ cooling

/// The distance from a point to a body of the model, 0 inside it.
fn distance(s: &Session, body: &str, p: [f64; 3]) -> f64 {
    let model = s.entry(None).unwrap().1.doc.model.clone();
    let built = sf_part::rebuild(&model, "");
    let shape = &built.bodies.iter().find(|b| b.name == body).unwrap().shape;
    // (the kernel looks inside a solid, not inside a compound: each solid on its own)
    shape
        .solids()
        .unwrap()
        .iter()
        .map(|s| s.distance_to(p).unwrap())
        .fold(f64::MAX, f64::min)
}

#[test]
fn straight_cooling_channels_are_drilled_through_each_half_at_their_offset() {
    let (r, mut s) = setup();
    part(&r, &mut s);
    let v = mould(
        &r,
        &mut s,
        json!({"cooling_diameter": 4, "cooling_offset": 8, "cooling_count": 2}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    // four channels 4 across through the 80 long block
    let cut = 4.0 * PI * 4.0 * 80.0;
    assert!(near(halves(&r, &mut s), BASE - cut));
    assert!(near(
        volume_of(&r, &mut s, "Mould Cavity"),
        HALF - cut / 2.0
    ));
    let rep = report(&r, &mut s);
    assert!(near(
        rep["cooling"]["nominal_volume"].as_f64().unwrap(),
        cut
    ));
    assert!(near(rep["cooling"]["volume_cut"].as_f64().unwrap(), cut));
    // the axes: along x, at y = 7.5 and 22.5 (the 30 wide part in two), the cavity ones at
    // z = 20 + 8 + 2 and the core ones at z = 0 - 8 - 2. In the middle of a hole the nearest
    // material is its radius away; a little aside it is touching.
    for (body, z) in [("Mould Cavity", 30.0), ("Mould Core", -10.0)] {
        for y in [7.5, 22.5] {
            for x in [-15.0, 10.0, 55.0] {
                let d = distance(&s, body, [x, y, z]);
                assert!((d - 2.0).abs() < 1e-6, "{body} y {y} x {x}: {d}");
            }
        }
        // between the two, and above the channel, there is material
        assert!(distance(&s, body, [10.0, 15.0, z]).abs() < 1e-9);
        assert!(distance(&s, body, [10.0, 7.5, z + 2.5]).abs() < 1e-9);
    }
}

#[test]
fn a_cooling_channel_must_fit_in_the_block_to_the_millimetre() {
    // block top 40; the channel wall is at 20 + offset + 4
    for (offset, fits) in [(15.9, true), (16.0, false), (17.0, false)] {
        let (r, mut s) = setup();
        part(&r, &mut s);
        let v = mould(
            &r,
            &mut s,
            json!({"cooling_diameter": 4, "cooling_offset": offset, "cooling_count": 1}),
        );
        assert_eq!(ok(&v)["built"], json!(fits), "{offset}: {v}");
        if !fits {
            assert!(first_error(&r, &mut s).contains("does not fit in the block"));
        }
    }
}

#[test]
fn cooling_in_one_half_along_y_with_three_channels() {
    let (r, mut s) = setup();
    part(&r, &mut s);
    // along y (70 long), three channels in the core only, 6 across; across x the part is 40 wide
    let v = mould(
        &r,
        &mut s,
        json!({"cooling_diameter": 6, "cooling_offset": 5, "cooling_count": 3,
               "cooling_axis": "y", "cooling_sides": "core"}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let cut = 3.0 * PI * 9.0 * 70.0;
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), HALF));
    assert!(near(volume_of(&r, &mut s, "Mould Core"), HALF - cut));
    // x = 40/3 / 2 + k * 40/3, z = 0 - 5 - 3
    for x in [20.0 / 3.0, 20.0, 100.0 / 3.0] {
        let d = distance(&s, "Mould Core", [x, 5.0, -8.0]);
        assert!((d - 3.0).abs() < 1e-6, "{x}: {d}");
    }
}

#[test]
fn linked_cooling_channels_make_a_serpentine_whose_volume_is_the_drills_less_the_crossings() {
    let (r, mut s) = setup();
    part(&r, &mut s);
    // three channels per half, 4 across (r = 2), along x through x -20..60, linked with cross
    // drills at 1.5 diameters = 6 from the faces: the first link at x = 54, the second at -14.
    let v = mould(
        &r,
        &mut s,
        json!({"cooling_diameter": 4, "cooling_offset": 8, "cooling_count": 3,
               "cooling_link": true, "cooling_sides": "cavity"}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let (rad, area) = (2.0, PI * 4.0);
    // channel 0: from the face -20 to 54; channel 1: -14 to 54; channel 2: -14 to the face 60
    let channels = area * (74.0 + 68.0 + 74.0);
    // the cross drills join the axes, 10 apart (the 30 wide part in three), and meet each channel
    // in a quarter of the crossing of two equal cylinders: 4/3 r^3
    let links = 2.0 * (area * 10.0 - 2.0 * 4.0 / 3.0 * rad * rad * rad);
    let cut = channels + links;
    assert!(near(volume_of(&r, &mut s, "Mould Core"), HALF));
    assert!(near(volume_of(&r, &mut s, "Mould Cavity"), HALF - cut));
    let rep = report(&r, &mut s);
    assert_eq!(rep["cooling"]["drills"], json!(5));
    assert!(near(
        rep["cooling"]["nominal_volume"].as_f64().unwrap(),
        cut
    ));
    // the cross drill at x = 54 runs between y = 5 and y = 15 at z = 30; the ends beyond the
    // links are closed: the point 3 mm short of the face in channel 0 is a hole, the point past
    // the link in channel 1 is material
    assert!((distance(&s, "Mould Cavity", [54.0, 10.0, 30.0]) - 2.0).abs() < 1e-6);
    assert!((distance(&s, "Mould Cavity", [-17.0, 5.0, 30.0]) - 2.0).abs() < 1e-6);
    assert!(distance(&s, "Mould Cavity", [-17.0, 15.0, 30.0]).abs() < 1e-9);
    assert!(distance(&s, "Mould Cavity", [57.0, 15.0, 30.0]).abs() < 1e-9);
}

// ------------------------------------------------------------------ mistakes

#[test]
fn mistakes_with_branches_gates_and_cooling_are_said_in_plain_english() {
    // a branch that does not start on the runner
    let (r, mut s) = setup();
    part(&r, &mut s);
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    let far = path(&r, &mut s, &[[-12.0, 30.0], [-12.0, 40.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_branches": [far]}),
    );
    assert_eq!(ok(&v)["built"], json!(false));
    assert!(first_error(&r, &mut s).contains("branch 1"), "{v}");
    assert!(first_error(&r, &mut s).contains("from the runner"));

    // 2.5 off the runner of a 4 wide runner (its half width is 2) is too far, 2 is not
    for (y, built) in [(17.0, true), (17.5, false)] {
        let (r, mut s) = setup();
        part(&r, &mut s);
        let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
        let b = path(&r, &mut s, &[[-12.0, y], [-12.0, 40.0]]);
        let v = mould(
            &r,
            &mut s,
            json!({"runner_sketch": main, "runner_size": 4, "runner_branches": [b]}),
        );
        assert_eq!(ok(&v)["built"], json!(built), "{y}: {v}");
    }

    // a gate without a runner is refused when it is added
    let (r, mut s) = setup();
    part(&r, &mut s);
    let v = mould(&r, &mut s, json!({"gate_style": "edge"}));
    assert_eq!(v["ok"], json!(false));
    assert!(v.to_string().contains("runner"));
    let v = mould(&r, &mut s, json!({"runner_branches": [3]}));
    assert_eq!(v["ok"], json!(false));

    // a submarine gate that stands up straight, and an unknown style
    let (r, mut s) = setup();
    part(&r, &mut s);
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "gate_style": "submarine", "gate_angle": 90}),
    );
    assert_eq!(ok(&v)["built"], json!(false));
    assert!(first_error(&r, &mut s).contains("less than 90 degrees"));
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "gate_style": "banana"}),
    );
    assert_eq!(v["ok"], json!(false));

    // cooling along the pull, too many channels for the width, and none counted
    for (extra, text) in [
        (
            json!({"cooling_diameter": 4, "cooling_axis": "z"}),
            "cannot run along the pull",
        ),
        (
            json!({"cooling_diameter": 4, "cooling_count": 6}),
            "do not fit",
        ),
        (
            json!({"cooling_diameter": 4, "cooling_offset": 0}),
            "above zero",
        ),
    ] {
        let (r, mut s) = setup();
        part(&r, &mut s);
        let v = mould(&r, &mut s, extra);
        assert_eq!(ok(&v)["built"], json!(false), "{text}: {v}");
        assert!(first_error(&r, &mut s).contains(text), "{text}");
    }
    let (r, mut s) = setup();
    part(&r, &mut s);
    let v = mould(
        &r,
        &mut s,
        json!({"cooling_diameter": 4, "cooling_count": 0}),
    );
    assert_eq!(v["ok"], json!(false));
}

// ------------------------------------------------------------------ undo, save, parameters

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-mould-tooling-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn the_tooling_follows_a_parameter_and_survives_undo_redo_and_saving() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "dia", "expression": "4"}),
    ));
    part(&r, &mut s);
    let main = path(&r, &mut s, &[[-18.0, 15.0], [-8.0, 15.0]]);
    let v = mould(
        &r,
        &mut s,
        json!({"runner_sketch": main, "runner_shape": "trapezoid", "runner_size": 6,
               "runner_depth": 3, "runner_angle": 10, "runner_side": "core",
               "gate_style": "pin", "gate_width": "dia / 2", "gate_length": 5,
               "cooling_diameter": "dia", "cooling_count": 2, "cooling_link": true}),
    );
    assert_eq!(ok(&v)["built"], json!(true), "{v}");
    let narrow = 6.0 - 2.0 * 3.0 * 10f64.to_radians().tan();
    let trap = 3.0 * (6.0 + narrow) / 2.0 * 10.0;
    let cooling = |d: f64| -> f64 {
        // two channels per half linked once: the inset 1.5 d from the faces
        let r = d / 2.0;
        let a = PI * r * r;
        let ch = a * ((80.0 - 1.5 * d) + (80.0 - 1.5 * d));
        2.0 * (ch + a * 15.0 - 2.0 * 4.0 / 3.0 * r * r * r)
    };
    let total = |d: f64| BASE - trap - PI * (d / 4.0).powi(2) * 5.0 - cooling(d);
    assert!(
        near(halves(&r, &mut s), total(4.0)),
        "{}",
        halves(&r, &mut s)
    );
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert!(
        ok(&run(&r, &mut s, "part.measure", json!({})))["bodies"]
            .as_array()
            .unwrap()
            .iter()
            .all(|b| b["name"] != "Mould Cavity")
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    assert!(near(halves(&r, &mut s), total(4.0)));
    // a thicker channel
    ok(&run(
        &r,
        &mut s,
        "param.set",
        json!({"name": "dia", "expression": "5"}),
    ));
    assert!(near(halves(&r, &mut s), total(5.0)));
    // saved and opened again
    let dir = temp_dir("save");
    s.project_dir = Some(dir.clone());
    ok(&run(&r, &mut s, "document.save", json!({"path": "tool"})));
    let mut t = Session::new();
    t.project_dir = Some(dir);
    ok(&run(
        &r,
        &mut t,
        "document.open",
        json!({"path": "tool.sforge"}),
    ));
    assert!(near(halves(&r, &mut t), total(5.0)));
    let rep = report(&r, &mut t);
    assert_eq!(rep["gates"]["style"], json!("pin"));
    assert_eq!(rep["cooling"]["linked"], json!(true));
}
