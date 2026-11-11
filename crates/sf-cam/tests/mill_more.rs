#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, second round: the ways a pocket's tool gets down into the material (a helix, a ramp
//! along the first pass, and what happens when the pocket is too small for either), waterline
//! finishing, trochoidal slots and G-code from a cutting sheet. Each against what can be worked
//! out by hand, independently of the planner: the slope of every move going down is the tangent of
//! the angle, the helix keeps the tool's radius plus its own from every wall, a move straight down
//! never cuts the stock (run move by move over a height map of it), and nothing cuts the part.

mod gcode_reader;

use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use serde_json::{Value, json};
use sf_cam::mill::program::{Motion, Move, Step};
use sf_cam::mill::sim::{HeightMap, simulate};
use sf_cam::mill::tools::Tool;
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

struct Rig {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: std::path::PathBuf,
}

fn scratch(label: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sf-mill2-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

impl Rig {
    fn new(label: &str) -> Rig {
        sf_kernel::init();
        let mut r = CommandRegistry::new();
        register_core(&mut r);
        sf_io::commands::register(&mut r);
        sf_part::commands::register(&mut r);
        sf_cam::commands::register(&mut r);
        let r = Rc::new(r);
        let dir = scratch(label);
        let mut s = Session::new();
        s.project_dir = Some(dir.clone());
        s.attach_registry(Rc::clone(&r));
        Rig { r, s, dir }
    }

    fn run(&mut self, name: &str, args: Value) -> Value {
        self.r.call(&mut self.s, name, args).0
    }

    fn ok(&mut self, name: &str, args: Value) -> Value {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(true), "{name}: {v}");
        v["result"].clone()
    }

    fn err(&mut self, name: &str, args: Value) -> String {
        let v = self.run(name, args);
        assert_eq!(v["ok"], json!(false), "{name} should fail: {v}");
        v["error"]["message"].as_str().unwrap().to_owned()
    }

    /// A block 60 x 50 x 10 whose top is at z 0, a sketch on XY with a rectangle from `a` to `b`,
    /// the work zero on the XY plane, no stock above the part, and a 6 mm flat end mill as T1.
    fn block_with(&mut self, a: [f64; 2], b: [f64; 2]) -> Value {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
        );
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_rectangle",
            json!({"sketch": sk, "corner1": a, "corner2": b}),
        );
        self.ok(
            "cam.setup",
            json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 2}),
        );
        self.ok(
            "cam.add_tool",
            json!({"from_library": "6 mm flat end mill", "number": 1}),
        );
        sk
    }
}

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn p3(v: &Value) -> [f64; 3] {
    [f(&v[0]), f(&v[1]), f(&v[2])]
}

/// The moves of the program (or one operation), in the work coordinates.
fn moves(rig: &mut Rig, args: Value) -> Vec<Value> {
    let mut a = args;
    a["detail"] = json!("moves");
    rig.ok("cam.toolpath", a)["moves"]
        .as_array()
        .unwrap()
        .clone()
}

/// How far a move goes across (in XY): the chord of a line, radius times the angle of an arc,
/// the angle worked out here from the ends and the way round.
fn across(m: &Value) -> f64 {
    let (a, b) = (p3(&m["from"]), p3(&m["to"]));
    match m.get("centre") {
        None => (b[0] - a[0]).hypot(b[1] - a[1]),
        Some(c) => {
            let c = [f(&c[0]), f(&c[1])];
            let r = (a[0] - c[0]).hypot(a[1] - c[1]);
            let a0 = (a[1] - c[1]).atan2(a[0] - c[0]);
            let a1 = (b[1] - c[1]).atan2(b[0] - c[0]);
            let ccw = m["ccw"].as_bool().unwrap();
            let mut sweep = if ccw {
                (a1 - a0).rem_euclid(TAU)
            } else {
                (a0 - a1).rem_euclid(TAU)
            };
            if sweep < 1e-9 {
                sweep = TAU;
            }
            r * sweep
        }
    }
}

/// Points along a move (arcs every degree).
fn points(m: &Value) -> Vec<[f64; 3]> {
    let (a, b) = (p3(&m["from"]), p3(&m["to"]));
    let Some(c) = m.get("centre") else {
        return vec![a, b];
    };
    let c = [f(&c[0]), f(&c[1])];
    let r = (a[0] - c[0]).hypot(a[1] - c[1]);
    let a0 = (a[1] - c[1]).atan2(a[0] - c[0]);
    let sweep = across(m) / r
        * if m["ccw"].as_bool().unwrap() {
            1.0
        } else {
            -1.0
        };
    let n = ((sweep.abs().to_degrees()).ceil() as usize).max(1);
    (0..=n)
        .map(|k| {
            let t = k as f64 / n as f64;
            let ang = a0 + sweep * t;
            [
                c[0] + r * ang.cos(),
                c[1] + r * ang.sin(),
                a[2] + (b[2] - a[2]) * t,
            ]
        })
        .collect()
}

fn step_of(m: &Value) -> Step {
    Step {
        from: p3(&m["from"]),
        mv: Move {
            motion: if m["motion"] == "rapid" {
                Motion::Rapid
            } else {
                Motion::Feed
            },
            to: p3(&m["to"]),
            arc: m
                .get("centre")
                .map(|c| ([f(&c[0]), f(&c[1])], m["ccw"].as_bool().unwrap())),
            feed: f(&m["feed"]),
        },
    }
}

fn flat6() -> Tool {
    Tool {
        kind: "flat".into(),
        diameter: 6.0,
        holder_diameter: 0.0,
        ..Tool::default()
    }
}

/// Run the moves one by one over a block of stock (its top at `top`), and say how deep the
/// deepest move straight down went into material that was still there: a straight plunge must
/// only ever go through air.
fn worst_plunge(ms: &[Value], top: f64) -> f64 {
    let tool = flat6();
    let mut stock = HeightMap::new(-2.0, -2.0, 62.0, 52.0, 0.1, top);
    let mut worst: f64 = 0.0;
    for m in ms {
        let s = step_of(m);
        let (a, b) = (s.from, s.mv.to);
        let vertical = (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-9 && b[2] < a[2];
        if vertical && s.mv.motion == Motion::Feed {
            // the highest stock under the end of the tool before the move
            let r = tool.radius();
            let mut high = f64::NEG_INFINITY;
            for j in 0..stock.ny {
                for i in 0..stock.nx {
                    let c = stock.centre(i, j);
                    if (c[0] - b[0]).hypot(c[1] - b[1]) <= r {
                        high = high.max(stock.at(i, j));
                    }
                }
            }
            worst = worst.max(high - b[2]);
        }
        simulate(&mut stock, None, &[(s, &tool)], 0.01);
    }
    worst
}

/// Every cutting move going down falls at the angle: height lost over the way across is tan a.
/// Moves straight down (no way across) are counted and given back.
fn slopes_at(ms: &[Value], angle: f64) -> (usize, usize) {
    let tan = angle.to_radians().tan();
    let (mut sloped, mut straight) = (0, 0);
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        let dz = a[2] - b[2];
        if dz < 1e-9 {
            continue;
        }
        let l = across(m);
        if l < 1e-9 {
            straight += 1;
            continue;
        }
        assert!(
            near(dz / l, tan, 1e-6 * tan),
            "a move falls {dz} over {l}: {m}"
        );
        sloped += 1;
    }
    (sloped, straight)
}

/// The program read back by the reader is the planned path.
fn same_path(moves: &[Value], read: &gcode_reader::Run, tol: f64) {
    let got: Vec<&gcode_reader::Mv> = read.moves.iter().collect();
    let skip = got.len().saturating_sub(moves.len());
    assert!(got[..skip].iter().all(|m| m.rapid));
    assert!(got.len() >= moves.len() && skip <= 2);
    for (k, (m, g)) in moves.iter().zip(&got[skip..]).enumerate() {
        let to = p3(&m["to"]);
        for i in 0..3 {
            assert!(near(to[i], g.to[i], tol), "move {k}: {to:?} {:?}", g.to);
        }
        assert_eq!(m["motion"] == "rapid", g.rapid, "move {k}");
        match (m.get("centre"), g.arc) {
            (Some(c), Some((gc, ccw))) => {
                assert!(near(f(&c[0]), gc[0], tol) && near(f(&c[1]), gc[1], tol));
                assert_eq!(m["ccw"].as_bool().unwrap(), ccw, "move {k}");
            }
            (None, None) => {}
            _ => panic!("move {k}: {m} {g:?}"),
        }
    }
}

// ------------------------------------------------------------------ helix and ramp into a pocket

#[test]
fn a_helix_goes_down_at_the_angle_round_a_circle_clear_of_the_walls_and_never_gouges() {
    let mut rig = Rig::new("helix");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    // the part has the pocket in it: 40 x 30, 5 deep
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "cut", "reversed": true}),
    );
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 5, "stepdown": 2.5, "stepover": 2.4,
               "entry": "helix", "entry_angle": 3, "helix_diameter": 3}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["entry"], "helix");
    let entries = facts["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "one helix per level: {facts}");
    let tan3 = 3f64.to_radians().tan();
    for (k, e) in entries.iter().enumerate() {
        assert_eq!(e["kind"], "helix");
        // from half a millimetre above the material (the top, then the level before) down 3 mm
        let from = [0.5, -2.0][k];
        let level = [-2.5, -5.0][k];
        assert!(near(f(&e["from"]), from, 1e-12) && near(f(&e["level"]), level, 1e-12));
        assert!(near(f(&e["radius"]), 1.5, 1e-12));
        // turns = drop / (tan a * circumference)
        let turns = 3.0 / (tan3 * TAU * 1.5);
        assert!(near(f(&e["turns"]), turns, 1e-9), "{e}");
        // the centre keeps the tool's radius and the helix's from every wall
        let c = [f(&e["centre"][0]), f(&e["centre"][1])];
        let wall = (c[0] - 10.0)
            .min(50.0 - c[0])
            .min(c[1] - 10.0)
            .min(40.0 - c[1]);
        assert!(wall >= 3.0 + 1.5 - 1e-6, "{c:?} is {wall} from a wall");
    }
    let ms = moves(&mut rig, json!({}));
    // every move going down falls at 3 degrees, except two straight down in the air to the start
    // of each helix
    let (sloped, straight) = slopes_at(&ms, 3.0);
    assert!(sloped > 10, "{sloped}");
    assert_eq!(straight, 2);
    // and those two cut nothing: the stock under them is below where they stop
    assert!(worst_plunge(&ms, 0.0) <= 1e-9);
    // no cutting move leaves the area 3 mm inside the walls, nothing goes below the floor
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        for p in points(m) {
            if p[2] < 0.0 {
                assert!(
                    p[0] >= 13.0 - 1e-6
                        && p[0] <= 47.0 + 1e-6
                        && p[1] >= 13.0 - 1e-6
                        && p[1] <= 37.0 + 1e-6,
                    "{p:?} in {m}"
                );
            }
            assert!(p[2] >= -5.0 - 1e-9);
        }
    }
    // against the stock: the pocket is cleared and nothing of the part is cut
    let sim = rig.ok("cam.simulate", json!({"cell": 0.1}));
    let want = (1200.0 - (4.0 - PI) * 9.0) * 5.0;
    let got = f(&sim["removed_volume"]);
    assert!((got - want).abs() / want < 0.01, "{got} vs {want}");
    assert_eq!(sim["gouges"], 0, "{sim}");
    assert_eq!(sim["rapid_collisions"], 0);
    // the helix as G2/G3 with Z, read back by the reader, is the planned path in every dialect
    for dialect in ["generic", "grbl", "linuxcnc", "marlin"] {
        let text = rig.ok("cam.post", json!({"dialect": dialect}))["text"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            text.lines()
                .any(|l| (l.starts_with("G3 ") || l.starts_with("G2 ")) && l.contains(" Z")),
            "{dialect}: a helical arc"
        );
        let read = gcode_reader::run(&text, sf_cam::mill::program::PECK_CLEAR);
        same_path(&ms, &read, 1.5e-3);
    }
    // conventional milling turns the helix round (clockwise)
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "direction": "conventional"}),
    );
    let ms = moves(&mut rig, json!({}));
    let helical: Vec<&Value> = ms
        .iter()
        .filter(|m| m.get("centre").is_some() && f(&m["from"][2]) > f(&m["to"][2]))
        .collect();
    assert!(!helical.is_empty());
    assert!(helical.iter().all(|m| m["ccw"] == false));
}

#[test]
fn a_ramp_goes_down_along_the_first_pass_and_too_small_pockets_fall_back_with_a_plain_message() {
    let mut rig = Rig::new("ramp");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 4, "stepover": 2.4,
               "entry": "ramp", "entry_angle": 5}),
    );
    let e = &made["plan"]["facts"]["entries"][0];
    assert_eq!(e["kind"], "ramp");
    // from 0.5 down to -4: 4.5 / tan 5 along the first pass
    let want = 4.5 / 5f64.to_radians().tan();
    assert!(near(f(&e["length"]), want, 1e-9), "{e}");
    let ms = moves(&mut rig, json!({}));
    let (sloped, straight) = slopes_at(&ms, 5.0);
    assert!(sloped >= 1);
    assert_eq!(straight, 1, "only the move down in the air to the ramp");
    assert!(worst_plunge(&ms, 0.0) <= 1e-9);
    // the ramp's way across adds up to its length
    let ramp: f64 = ms
        .iter()
        .filter(|m| m["motion"] == "feed" && f(&m["from"][2]) > f(&m["to"][2]) + 1e-9)
        .map(across)
        .sum();
    assert!(near(ramp, want, 1e-6), "{ramp} vs {want}");
    // the first pass is the innermost ring: all of the ramp stays on it, 3 mm or more inside
    for m in ms
        .iter()
        .filter(|m| m["motion"] == "feed" && f(&m["to"][2]) < 0.0)
    {
        for p in points(m) {
            assert!(p[0] >= 13.0 - 1e-6 && p[0] <= 47.0 + 1e-6);
            assert!(p[1] >= 13.0 - 1e-6 && p[1] <= 37.0 + 1e-6);
        }
    }

    // a slot 10 wide: a 6 mm helix needs its centre 3 + 3 from the walls, 5 is all there is
    let mut rig = Rig::new("narrow");
    let sk = rig.block_with([10.0, 10.0], [50.0, 20.0]);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 2, "entry": "helix", "helix_diameter": 6}),
    );
    let w = made["plan"]["warnings"].to_string();
    assert!(
        w.contains("a helix of 6 mm does not fit in the pocket here")
            && w.contains("ramps down along the first pass"),
        "{w}"
    );
    assert_eq!(made["plan"]["facts"]["entries"][0]["kind"], "ramp");
    // a smaller helix fits: 3 + 1.5 <= 5
    let made = rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "helix_diameter": 3}),
    );
    assert_eq!(made["plan"]["facts"]["entries"][0]["kind"], "helix");
    let ms = moves(&mut rig, json!({}));
    assert!(worst_plunge(&ms, 0.0) <= 1e-9);

    // a pocket 7 x 7: the first pass is a 1 mm square, 4 mm round, less than the tool
    let mut rig = Rig::new("tiny");
    let sk = rig.block_with([10.0, 10.0], [17.0, 17.0]);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 2, "entry": "ramp"}),
    );
    let w = made["plan"]["warnings"].to_string();
    assert!(
        w.contains("too small to ramp into here")
            && w.contains("only 4 mm round")
            && w.contains("plunges straight down"),
        "{w}"
    );
    assert_eq!(made["plan"]["facts"]["entries"][0]["kind"], "plunge");

    // what cannot be used is refused with the reason
    let m = rig.err(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "entry_angle": 60}),
    );
    assert!(m.contains("at most 45"), "{m}");
    let m = rig.err(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "entry": "helix", "helix_diameter": 8}),
    );
    assert!(m.contains("would leave a core standing"), "{m}");
    let m = rig.err(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "entry": "spiral"}),
    );
    assert!(m.contains("plunge, helix or ramp"), "{m}");
}

#[test]
fn rings_after_the_first_join_at_depth_and_the_stock_above_the_part_is_ramped_through() {
    // 1 mm of stock above the part: the first level's helix starts above it, not in it
    let mut rig = Rig::new("stocktop");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    rig.ok("cam.setup", json!({"stock_top": 1}));
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 3, "stepover": 2.4, "entry": "helix"}),
    );
    let e = &made["plan"]["facts"]["entries"][0];
    assert_eq!(e["kind"], "helix");
    assert!(near(f(&e["from"]), 1.5, 1e-12), "{e}");
    let ms = moves(&mut rig, json!({}));
    assert!(worst_plunge(&ms, 1.0) <= 1e-9);
    // one way down for the one level: every other ring is reached at depth, so the tool rises
    // only at the end
    let ups = ms
        .iter()
        .filter(|m| m["motion"] == "rapid" && f(&m["to"][2]) > f(&m["from"][2]))
        .count();
    assert_eq!(
        made["plan"]["facts"]["entries"].as_array().unwrap().len(),
        1
    );
    assert!(ups <= 2, "{ups} rises");
    // the rings are the same as with a plunge: the same length round them
    let plunged = rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "entry": "plunge"}),
    );
    assert!(near(
        f(&made["plan"]["facts"]["loop_length"]),
        f(&plunged["plan"]["facts"]["loop_length"]),
        1e-6
    ));
    let _ = &rig.dir;
}

// ------------------------------------------------------------------ waterline

/// A plate 60 x 50 x 5 (top at z -5) with a round boss of radius 10 and height 5 on it, its top at
/// z 0 and its axis at (30, 25); the work zero on XY, a 6 mm ball end mill as T1.
fn boss(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 5, "origin": [0, 0, -10]}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 5, "origin": [30, 25, -5]}),
    );
    rig.ok(
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 2}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm ball end mill", "number": 1}),
    );
}

/// The scallop between two passes of a ball of radius `r` whose centres are `s` apart on a wall,
/// measured: the most material left standing out from the wall between them.
fn scallop_measured(r: f64, s: f64) -> f64 {
    (0..=10_000)
        .map(|k| {
            let z = s * k as f64 / 10_000.0;
            // how far each ball reaches into the wall at that height (its centre r from the wall)
            let a = (r * r - z * z).max(0.0).sqrt();
            let b = (r * r - (s - z) * (s - z)).max(0.0).sqrt();
            r - a.max(b)
        })
        .fold(0.0, f64::max)
}

#[test]
fn waterline_rings_go_round_a_boss_where_a_ball_touches_it_and_the_scallop_follows_the_formula() {
    let mut rig = Rig::new("waterline");
    boss(&mut rig);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "waterline", "depth": 5, "stepdown": 1, "resolution": 0.25}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(
        facts["levels"],
        json!([-1.0, -2.0, -3.0, -4.0, -5.0]),
        "{facts}"
    );
    assert_eq!(facts["rings"], json!([1, 1, 1, 1, 1]));
    // the corners a straight piece can cut: g^2 / (4 r)
    assert!(near(f(&facts["chord_error"]), 0.0625 / 12.0, 1e-12));
    // a ball of radius 3 with its tip at z: its centre is at z + 3. Above the boss's edge (z + 3
    // > 0) it touches the edge, sqrt(9 - (z + 3)^2) out from it; lower it touches the wall
    let want = |z: f64| {
        let up: f64 = z + 3.0;
        if up > 0.0 {
            10.0 + (9.0 - up * up).sqrt()
        } else {
            13.0
        }
    };
    let ms = moves(&mut rig, json!({}));
    let mut seen = [0usize; 5];
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        if (a[2] - b[2]).abs() > 1e-9 {
            continue;
        }
        let k = (-b[2]).round() as usize - 1;
        seen[k] += 1;
        let rho = (b[0] - 30.0).hypot(b[1] - 25.0);
        // never nearer than the true surface allows (the mesh is within 0.02 of it, the
        // straight pieces within 0.0052), and no more than a cell or two further out
        assert!(
            rho >= want(b[2]) - 0.03,
            "at z {} a ring point is {rho} from the axis, the ball touches at {}",
            b[2],
            want(b[2])
        );
        assert!(rho <= want(b[2]) + 0.25, "{rho} vs {}", want(b[2]));
    }
    assert!(seen.iter().all(|n| *n > 100), "{seen:?}");
    // climb milling: clockwise round the boss (the boss on the right)
    let first: Vec<[f64; 3]> = ms
        .iter()
        .filter(|m| m["motion"] == "feed" && near(f(&m["to"][2]), -3.0, 1e-9))
        .map(|m| p3(&m["to"]))
        .collect();
    let turn: f64 = first
        .windows(2)
        .map(|w| (w[0][0] - 30.0) * (w[1][1] - 25.0) - (w[0][1] - 25.0) * (w[1][0] - 30.0))
        .sum();
    assert!(turn < 0.0, "clockwise round the boss");
    // nothing of the part is cut
    let sim = rig.ok("cam.simulate", json!({"cell": 0.1}));
    assert_eq!(sim["gouges"], 0, "{sim}");
    // the scallop on an upright wall by the formula r - sqrt(r^2 - s^2 / 4), measured
    let s1 = f(&facts["scallop_upright"]);
    assert!(near(s1, 3.0 - (9.0f64 - 0.25).sqrt(), 1e-12));
    assert!(near(s1, scallop_measured(3.0, 1.0), 1e-6), "{s1}");
    // a scallop of 0.01 asked for sets the stepdown: 2 sqrt(2 r h - h^2) (a coarse grid from
    // here on: only the numbers are looked at)
    let made = rig.ok(
        "cam.set_operation",
        json!({"operation": "Waterline 1", "stepdown": 0, "scallop": 0.01, "resolution": 1}),
    );
    let dz = f(&made["plan"]["facts"]["stepdown"]);
    assert!(near(dz, 2.0 * (0.06f64 - 1e-4).sqrt(), 1e-12));
    assert!(near(scallop_measured(3.0, dz), 0.01, 1e-6));
    // flatter faces get taller scallops, and the planner says so
    assert!(
        made["plan"]["warnings"]
            .to_string()
            .contains("flatter than")
    );
    // a stepdown too big for the scallop asked for on upright walls is told
    let made = rig.ok(
        "cam.set_operation",
        json!({"operation": "Waterline 1", "stepdown": 1}),
    );
    assert!(
        made["plan"]["warnings"]
            .to_string()
            .contains("more than the 0.01 mm asked"),
        "{made}"
    );
    // a flat end mill leaves no scallop on a wall, so it needs a stepdown
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 2}),
    );
    let m = rig.err(
        "cam.add_operation",
        json!({"kind": "waterline", "tool": 2, "scallop": 0.01}),
    );
    assert!(m.contains("with a flat end mill give a stepdown"), "{m}");
}

// ------------------------------------------------------------------ trochoidal slots

/// The engagement met along the moves at the floor: a grid of 0.05 mm cells marks what the tool
/// has cut (the helix down counts as cut); at each place every 0.05 mm along a move, the degrees
/// of the tool's edge over cells not cut yet. The most met, and the least distance the tool's
/// centre came to the edge of the slot less its radius.
fn engagement_met(ms: &[Value], floor: f64, r: f64) -> f64 {
    let (x0, y0, cell) = (5.0, 15.0, 0.05);
    let (nx, ny) = (1000usize, 400usize);
    let mut cut = vec![false; nx * ny];
    let mark = |cut: &mut Vec<bool>, c: [f64; 3]| {
        let (i0, i1) = (
            ((c[0] - r - x0) / cell).floor() as isize,
            ((c[0] + r - x0) / cell).ceil() as isize,
        );
        let (j0, j1) = (
            ((c[1] - r - y0) / cell).floor() as isize,
            ((c[1] + r - y0) / cell).ceil() as isize,
        );
        for j in j0.max(0)..j1.min(ny as isize) {
            for i in i0.max(0)..i1.min(nx as isize) {
                let p = [x0 + (i as f64 + 0.5) * cell, y0 + (j as f64 + 0.5) * cell];
                if (p[0] - c[0]).hypot(p[1] - c[1]) <= r {
                    cut[j as usize * nx + i as usize] = true;
                }
            }
        }
    };
    let mut most: f64 = 0.0;
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let pts = points(m);
        let below = pts.iter().any(|p| p[2] < 0.0);
        if !below {
            continue;
        }
        let at_floor = pts.iter().all(|p| near(p[2], floor, 1e-9));
        // along the move every 0.05 mm
        for w in pts.windows(2) {
            let l = (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
            let n = ((l / 0.05).ceil() as usize).max(1);
            for k in 1..=n {
                let t = k as f64 / n as f64;
                let c = [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                    0.0,
                ];
                if at_floor {
                    let mut on = 0;
                    for d in 0..360 {
                        let a = (d as f64).to_radians();
                        let q = [c[0] + r * a.cos(), c[1] + r * a.sin()];
                        let i = ((q[0] - x0) / cell).floor() as usize;
                        let j = ((q[1] - y0) / cell).floor() as usize;
                        if !cut[j * nx + i] {
                            on += 1;
                        }
                    }
                    most = most.max(on as f64);
                }
                mark(&mut cut, c);
            }
        }
    }
    most
}

#[test]
fn a_trochoidal_slot_keeps_the_engagement_under_the_angle_and_never_cuts_full_width() {
    let mut rig = Rig::new("trochoid");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_line",
        json!({"sketch": sk, "from": [15, 25], "to": [45, 25]}),
    );
    rig.ok(
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 2}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "trochoidal", "sketch": sk, "depth": 3, "slot_width": 9, "engagement": 90}),
    );
    let facts = &made["plan"]["facts"];
    // loops of radius 9/2 - 3
    assert!(near(f(&facts["loop_radius"]), 1.5, 1e-12));
    let step = f(&facts["step"]);
    assert!(step > 0.05 && step < 3.0, "{step}");
    assert!(f(&facts["engagement"]) <= 90.0);
    let ms = moves(&mut rig, json!({}));
    let met = engagement_met(&ms, -3.0, 3.0);
    // within the angle (the grid of the check is 0.05 mm: a degree or two), and the planner's
    // step is not timid either
    assert!(met <= 93.0, "the tool met {met} degrees");
    assert!(met >= 70.0, "the tool met only {met} degrees");
    // the loops stay in the slot: the tool's centre no more than 1.5 from its middle line, so
    // its edge no more than 4.5
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        for p in points(m) {
            if p[2] < 0.0 {
                let dx = (15.0 - p[0]).max(p[0] - 45.0).max(0.0);
                let off = dx.hypot(p[1] - 25.0);
                assert!(off <= 1.5 + 1e-6, "{p:?} is {off} from the middle line");
            }
        }
    }
    // the helix down at the start goes at the angle; nothing plunges into the stock
    let (sloped, straight) = slopes_at(&ms, 3.0);
    assert!(sloped > 0);
    assert_eq!(straight, 1);
    assert!(worst_plunge(&ms, 0.0) <= 1e-9);
    // the slot is cleared: 30 x 9 plus the round ends, 3 deep
    let sim = rig.ok("cam.simulate", json!({"cell": 0.1}));
    let want = (30.0 * 9.0 + PI * 4.5 * 4.5) * 3.0;
    let got = f(&sim["removed_volume"]);
    assert!((got - want).abs() / want < 0.01, "{got} vs {want}");
    // a bigger angle takes bigger steps
    let wide = rig.ok(
        "cam.set_operation",
        json!({"operation": "Trochoidal 1", "engagement": 120}),
    );
    assert!(f(&wide["plan"]["facts"]["step"]) > step);
    // widths the loops cannot make are refused
    let m = rig.err(
        "cam.set_operation",
        json!({"operation": "Trochoidal 1", "slot_width": 6}),
    );
    assert!(m.contains("at least 5 % wider than the 6 mm tool"), "{m}");
    let m = rig.err(
        "cam.set_operation",
        json!({"operation": "Trochoidal 1", "slot_width": 13}),
    );
    assert!(m.contains("from 6.3 to 12 mm"), "{m}");
    let m = rig.err(
        "cam.set_operation",
        json!({"operation": "Trochoidal 1", "engagement": 180}),
    );
    assert!(m.contains("full-width"), "{m}");
}

#[test]
fn the_engagement_model_matches_the_angle_worked_out_by_hand_at_the_front_of_a_loop() {
    // at the front of a loop the tool's centre is p + rho from the centre of the loop before, and
    // the edge outside that loop's disc (radius rho + r) spans 2 acos((R^2 - d^2 - r^2) / (2 d r)).
    // The half behind the tool was cut a moment before, so the engagement there is half of it; the
    // model's most over the whole loop is at least that, and at most the whole span.
    let (r, rho) = (3.0, 1.5);
    for p in [0.2, 0.5, 1.0] {
        let d: f64 = p + rho;
        let big: f64 = rho + r;
        let span = 2.0
            * ((big * big - d * d - r * r) / (2.0 * d * r))
                .acos()
                .to_degrees();
        let e = sf_cam::mill::trochoid::engagement(r, rho, p);
        assert!(
            e >= span / 2.0 - 1.5 && e <= span + 1.0,
            "p {p}: {e} vs {span}"
        );
    }
    // and the step found keeps to the angle
    let s = sf_cam::mill::trochoid::step_for(r, rho, 60.0);
    assert!(sf_cam::mill::trochoid::engagement(r, rho, s) <= 60.0);
    assert!(sf_cam::mill::trochoid::engagement(r, rho, s * 1.2) > 60.0);
}

#[test]
fn a_rib_thinner_than_a_cell_of_the_height_map_is_still_gone_round_at_the_tools_radius() {
    // the height map for a 0.25 mm resolution has 0.125 mm cells from y = -2: their middles are
    // at ... 24.9375, 25.0625 ...; a rib from y 24.99 to 25.05 lies between two of them, so a map
    // that looked only at the middles of its cells would not see it at all
    let mut rig = Rig::new("rib");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 5, "origin": [0, 0, -10]}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 0.06, "c": 5, "origin": [20, 24.99, -5]}),
    );
    rig.ok(
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 2}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "waterline", "depth": 5, "stepdown": 2.5, "resolution": 0.25}),
    );
    assert_eq!(made["plan"]["facts"]["rings"], json!([1, 1]));
    let ms = moves(&mut rig, json!({}));
    let mut n = 0;
    for m in ms
        .iter()
        .filter(|m| m["motion"] == "feed" && near(f(&m["from"][2]), f(&m["to"][2]), 1e-9))
    {
        let p = p3(&m["to"]);
        // the distance from the rib (20..40 x 24.99..25.05) in the plane
        let dx = (20.0 - p[0]).max(p[0] - 40.0).max(0.0);
        let dy = (24.99 - p[1]).max(p[1] - 25.05).max(0.0);
        let d = dx.hypot(dy);
        assert!(d >= 3.0 - 0.006, "{p:?} is {d} from the rib");
        assert!(d <= 3.0 + 0.25, "{p:?} is {d} from the rib");
        n += 1;
    }
    assert!(n > 100);
}

// ------------------------------------------------------------------ G-code from a cutting sheet

/// A disc 40 across and 3 thick with a hole 10 across, saved as `disc.sforge`; a sheet 100 x 80
/// x 3 with a 10 mm margin, a 6 mm cutter with no runs in and out, the disc at (50, 40).
fn disc_on_a_sheet(rig: &mut Rig, plunge: bool) -> Value {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 20, "b": 3}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 3, "operation": "cut"}),
    );
    rig.ok("document.save", json!({"path": "disc", "overwrite": true}));
    let sheet = rig.ok("cam.new", json!({}))["doc"].clone();
    rig.ok(
        "cam.set_sheet",
        json!({"doc": sheet, "width": 100, "height": 80, "thickness": 3, "margin": 10}),
    );
    rig.ok(
        "cam.set_tool",
        json!({"doc": sheet, "diameter": 6, "lead_length": 0, "plunge": plunge, "name": "6 mm router bit"}),
    );
    rig.ok(
        "cam.add_part",
        json!({"doc": sheet, "path": "disc.sforge", "position": [50, 40]}),
    );
    sheet
}

#[test]
fn the_g_code_of_a_cutting_sheet_is_the_hand_written_program() {
    let mut rig = Rig::new("sheetcode");
    let sheet = disc_on_a_sheet(&mut rig, true);
    let out = rig.ok("cam.sheet_post", json!({"doc": sheet}));
    let text = out["text"].as_str().unwrap();
    // written by hand (tests/expected/sheet_disc_generic.nc): the hole first, its path a circle of
    // 5 - 3 = 2 about (50, 40) anticlockwise (G3), then the outline 20 + 3 = 23 clockwise (G2),
    // each from the kernel's start of the circle at angle 0, as two half turns with I and J from
    // the start; down to -(3 + 0.2); wood: n = 1000 * 400 / (pi 6) = 21220.66, F = 2 * 0.08 n =
    // 3395.305, plunging F / 3 = 1131.768
    let want = include_str!("expected/sheet_disc_generic.nc");
    assert_eq!(text, want);
    let n = 1000.0 * 400.0 / (PI * 6.0);
    assert!(near(f(&out["rpm"]), n, 1e-9));
    assert!(near(f(&out["feed"]), n * 2.0 * 0.08, 1e-9));
    // read back: two circles about the disc's middle, hole first and anticlockwise
    let read = gcode_reader::run(text, sf_cam::mill::program::PECK_CLEAR);
    let arcs: Vec<&gcode_reader::Mv> = read.moves.iter().filter(|m| m.arc.is_some()).collect();
    assert_eq!(arcs.len(), 4);
    for (k, m) in arcs.iter().enumerate() {
        let (c, ccw) = m.arc.unwrap();
        assert!(near(c[0], 50.0, 1e-9) && near(c[1], 40.0, 1e-9));
        let r = (m.from[0] - c[0]).hypot(m.from[1] - c[1]);
        assert!(near(r, [2.0, 2.0, 23.0, 23.0][k], 1e-9));
        assert_eq!(ccw, k < 2);
        assert!(near(m.to[2], -3.2, 1e-9));
    }
    // a file, and not over one already there
    let w = rig.ok(
        "cam.sheet_export_gcode",
        json!({"doc": sheet, "path": "disc_sheet"}),
    );
    assert!(w["path"].as_str().unwrap().ends_with("disc_sheet.nc"));
    assert_eq!(
        std::fs::read_to_string(rig.dir.join("disc_sheet.nc")).unwrap(),
        want
    );
    assert_eq!(
        rig.run(
            "cam.sheet_export_gcode",
            json!({"doc": sheet, "path": "disc_sheet"})
        )["error"]["code"],
        "file_exists"
    );
    // a cutter too big for the hole: the nest is incomplete and no program is written
    rig.ok("cam.set_tool", json!({"doc": sheet, "diameter": 12}));
    let m = rig.err("cam.sheet_post", json!({"doc": sheet}));
    assert!(m.contains("could not be generated"), "{m}");
}

#[test]
fn a_cutter_that_cannot_plunge_goes_down_along_the_cut_in_levels() {
    let mut rig = Rig::new("sheetramp");
    let sheet = disc_on_a_sheet(&mut rig, false);
    let out = rig.ok(
        "cam.sheet_post",
        json!({"doc": sheet, "dialect": "grbl", "stepdown": 2, "entry_angle": 3}),
    );
    assert_eq!(out["levels"], json!([-2.0, -3.2]));
    assert_eq!(out["ramps"], 4);
    let text = out["text"].as_str().unwrap();
    assert!(!text.contains("M6"));
    let read = gcode_reader::run(text, sf_cam::mill::program::PECK_CLEAR);
    let tan = 3f64.to_radians().tan();
    let mut down_across = 0.0;
    for m in read.moves.iter().filter(|m| !m.rapid) {
        let dz = m.from[2] - m.to[2];
        if dz < 1e-9 {
            continue;
        }
        let l = gcode_reader::length(m);
        let across = (l * l - dz * dz).max(0.0).sqrt();
        if across < 1e-6 {
            // straight down only in the air: to half a millimetre above what is left
            assert!(m.to[2] >= 0.5 - 1e-9 || near(m.to[2], -1.5, 1e-9), "{m:?}");
        } else {
            // (the text keeps three decimals)
            assert!(near(dz, across * tan, 2e-3), "{m:?}");
            down_across += across;
        }
    }
    // each loop: from 0.5 to -2, then from -1.5 to -3.2, along at 3 degrees
    let want = 2.0 * (2.5 + 1.7) / tan;
    assert!(near(down_across, want, 0.01), "{down_across} vs {want}");
    // the moves are where the planner put them, every one inside the 23 mm circle and outside
    // the 2 mm one
    for m in &read.moves {
        let r = (m.to[0] - 50.0).hypot(m.to[1] - 40.0);
        if m.to[2] < 0.0 {
            assert!(near(r, 2.0, 1e-3) || near(r, 23.0, 1e-3), "{m:?}");
        }
    }
}
