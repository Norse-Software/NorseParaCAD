#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, third round: a helix or a ramp into the material for contours and traces (as pockets
//! have had since the second round), and faces of the part picked as the geometry of an operation.
//! Each against what can be worked out by hand, independently of the planner: the slope of every
//! move going down is the tangent of the angle, the length of the way down is the drop over that
//! tangent, a helix is tangent to the path and keeps the tool's radius plus its own from the wall,
//! a ramp ends on the start of the path, nothing cuts nearer the wall than the tool's radius, and a
//! picked face gives the same passes as a sketch drawn on it (and the closed forms for a 60 x 50
//! face: 44 passes, 4840 mm round them).

mod gcode_reader;

use std::f64::consts::TAU;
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
    #[allow(dead_code)]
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

// ------------------------------------------------------------------ helpers for the new tests

/// How far a point is outside the rectangle (x0, y0, x1, y1); inside it is the distance to the
/// nearest side, negative.
fn from_rect(p: [f64; 3], r: [f64; 4]) -> f64 {
    let dx = (r[0] - p[0]).max(p[0] - r[2]);
    let dy = (r[1] - p[1]).max(p[1] - r[3]);
    if dx > 0.0 || dy > 0.0 {
        dx.max(0.0).hypot(dy.max(0.0))
    } else {
        dx.max(dy)
    }
}

const RECT: [f64; 4] = [10.0, 10.0, 50.0, 40.0];

/// The moves going down (cutting), the way across and the way down added up.
fn descent(ms: &[Value]) -> (f64, f64) {
    let (mut along, mut drop) = (0.0, 0.0);
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        if a[2] - b[2] > 1e-9 && across(m) > 1e-9 {
            along += across(m);
            drop += a[2] - b[2];
        }
    }
    (along, drop)
}

/// The length of cutting moves that stay at one height.
fn level_length(ms: &[Value], z: f64) -> f64 {
    ms.iter()
        .filter(|m| m["motion"] == "feed")
        .filter(|m| near(f(&m["from"][2]), z, 1e-9) && near(f(&m["to"][2]), z, 1e-9))
        .map(across)
        .sum()
}

fn contour(rig: &mut Rig, sk: &Value, extra: Value) -> Value {
    let mut a =
        json!({"kind": "contour", "sketch": sk, "depth": 5, "side": "outside", "finish": false});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    rig.ok("cam.add_operation", a)
}

const TAN3: f64 = 0.052_407_779_283_041_196; // tan 3 degrees

// ------------------------------------------------------------------ contour: helix

#[test]
fn a_contour_helix_is_tangent_to_the_path_clear_of_the_wall_and_leaves_the_loop_as_it_was() {
    let mut rig = Rig::new("chelix");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let perimeter = 2.0 * (40.0 + 30.0) + TAU * 3.0;
    let plain = contour(&mut rig, &sk, json!({"name": "plain"}));
    assert!(near(
        f(&plain["plan"]["facts"]["loop_length"]),
        perimeter,
        1e-9
    ));
    rig.ok("cam.remove_operation", json!({"operation": "plain"}));
    let made = contour(
        &mut rig,
        &sk,
        json!({"entry": "helix", "entry_angle": 3, "helix_diameter": 3}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["entry"], "helix");
    // the way round is the same loop: the helix is not part of it
    assert!(near(f(&facts["loop_length"]), perimeter, 1e-9), "{facts}");
    let entries = facts["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 1, "{facts}");
    let e = &entries[0];
    assert_eq!(e["kind"], "helix");
    // from half a millimetre above the top of the stock down 5.5 mm, 5.5 / tan 3 degrees along
    assert!(near(f(&e["from"]), 0.5, 1e-12) && near(f(&e["level"]), -5.0, 1e-12));
    assert!(near(f(&e["radius"]), 1.5, 1e-12));
    assert!(near(f(&e["turns"]), 5.5 / (TAN3 * TAU * 1.5), 1e-9), "{e}");
    // the centre is the tool's radius (3) plus the helix's (1.5) from the rectangle, outside it
    let c = [f(&e["centre"][0]), f(&e["centre"][1]), 0.0];
    assert!(near(from_rect(c, RECT), 4.5, 1e-6), "{c:?}");
    let ms = moves(&mut rig, json!({}));
    let (sloped, straight) = slopes_at(&ms, 3.0);
    assert!(sloped >= 4, "{sloped}");
    assert_eq!(straight, 1, "only the drop in the air to the helix's start");
    let (along, drop) = descent(&ms);
    assert!(near(drop, 5.5, 1e-9), "{drop}");
    assert!(near(along, 5.5 / TAN3, 1e-6), "{along}");
    assert!(worst_plunge(&ms, 0.0) <= 1e-9);
    // nothing in the material is nearer the wall than the tool's radius, helix included
    let mut cutting = 0;
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        for p in points(m) {
            if p[2] < 0.0 {
                cutting += 1;
                assert!(from_rect(p, RECT) >= 3.0 - 1e-6, "{p:?} in {m}");
            }
        }
    }
    assert!(cutting > 100);
    // the helix ends on the loop (3 from the wall), and once round the level is a whole circle
    let last = ms
        .iter()
        .rev()
        .find(|m| m["motion"] == "feed" && f(&m["from"][2]) - f(&m["to"][2]) > 1e-9)
        .unwrap();
    assert!(near(from_rect(p3(&last["to"]), RECT), 3.0, 1e-6));
    // at the floor: the circle (2 pi 1.5) and the loop
    assert!(near(level_length(&ms, -5.0), perimeter + TAU * 1.5, 1e-6));
}

#[test]
fn an_inside_contour_starts_its_helix_where_it_fits_and_conventional_milling_turns_it_round() {
    let mut rig = Rig::new("chelix_in");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let made = contour(
        &mut rig,
        &sk,
        json!({"side": "inside", "entry": "helix", "entry_angle": 3, "helix_diameter": 3}),
    );
    let facts = &made["plan"]["facts"];
    // the loop is 3 inside the walls: 34 x 24, with sharp corners (a helix cannot start at one)
    assert!(
        near(f(&facts["loop_length"]), 2.0 * (34.0 + 24.0), 1e-9),
        "{facts}"
    );
    let e = &facts["entries"][0];
    assert_eq!(e["kind"], "helix", "{facts}");
    let c = [f(&e["centre"][0]), f(&e["centre"][1]), 0.0];
    // inside, tool radius 3 and helix radius 1.5 from every wall
    assert!(from_rect(c, RECT) <= -4.5 + 1e-6, "{c:?}");
    assert!(made["plan"]["warnings"].as_array().unwrap().is_empty());
    let ms = moves(&mut rig, json!({}));
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        for p in points(m) {
            if p[2] < 0.0 {
                assert!(from_rect(p, RECT) <= -3.0 + 1e-6, "{p:?}");
            }
        }
    }
    let (along, _) = descent(&ms);
    assert!(near(along, 5.5 / TAN3, 1e-6));
    let helical = |ms: &[Value]| -> Vec<bool> {
        ms.iter()
            .filter(|m| m.get("centre").is_some() && f(&m["from"][2]) - f(&m["to"][2]) > 1e-9)
            .map(|m| m["ccw"].as_bool().unwrap())
            .collect()
    };
    assert!(helical(&ms).iter().all(|c| *c));
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Contour 1", "direction": "conventional"}),
    );
    let ms = moves(&mut rig, json!({}));
    let h = helical(&ms);
    assert!(!h.is_empty() && h.iter().all(|c| !*c));
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        for p in points(m) {
            if p[2] < 0.0 {
                assert!(from_rect(p, RECT) <= -3.0 + 1e-6, "{p:?}");
            }
        }
    }
}

#[test]
fn a_contour_helix_comes_down_from_the_level_before_and_is_read_back_from_the_program() {
    let mut rig = Rig::new("chelix_levels");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let made = contour(
        &mut rig,
        &sk,
        json!({"stepdown": 2.5, "entry": "helix", "entry_angle": 3, "helix_diameter": 3}),
    );
    let entries = made["plan"]["facts"]["entries"].as_array().unwrap().clone();
    assert_eq!(entries.len(), 2);
    for (k, e) in entries.iter().enumerate() {
        assert!(near(f(&e["from"]), [0.5, -2.0][k], 1e-12), "{e}");
        assert!(near(f(&e["level"]), [-2.5, -5.0][k], 1e-12));
        assert!(near(f(&e["turns"]), 3.0 / (TAN3 * TAU * 1.5), 1e-9));
    }
    let ms = moves(&mut rig, json!({}));
    assert!(worst_plunge(&ms, 0.0) <= 1e-9);
    let (sloped, straight) = slopes_at(&ms, 3.0);
    assert!(sloped >= 8 && straight == 2, "{sloped} {straight}");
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
}

// ------------------------------------------------------------------ contour: ramp

#[test]
fn a_contour_ramp_runs_along_the_end_of_the_loop_and_arrives_on_its_start_at_depth() {
    let mut rig = Rig::new("cramp");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let perimeter = 2.0 * (40.0 + 30.0) + TAU * 3.0;
    contour(&mut rig, &sk, json!({"name": "plunge"}));
    let plunge_ms = moves(&mut rig, json!({}));
    // where a plain contour starts: the foot of its first plunge
    let foot = plunge_ms
        .iter()
        .find(|m| m["motion"] == "feed")
        .map(|m| p3(&m["to"]))
        .unwrap();
    assert!(near(foot[2], -5.0, 1e-12));
    rig.ok("cam.remove_operation", json!({"operation": "plunge"}));
    let made = contour(&mut rig, &sk, json!({"entry": "ramp", "entry_angle": 3}));
    let facts = &made["plan"]["facts"];
    let l = 5.5 / TAN3;
    let e = &facts["entries"][0];
    assert_eq!(e["kind"], "ramp");
    assert!(near(f(&e["length"]), l, 1e-9) && near(f(&e["rounds"]), l / perimeter, 1e-9));
    assert!(near(f(&facts["loop_length"]), perimeter, 1e-9));
    let ms = moves(&mut rig, json!({}));
    let (sloped, straight) = slopes_at(&ms, 3.0);
    assert!(sloped >= 5 && straight == 1, "{sloped} {straight}");
    let (along, _) = descent(&ms);
    assert!(near(along, l, 1e-6), "{along} vs {l}");
    // the last move down ends where the plain contour began, and the loop is then cut once
    let last = ms
        .iter()
        .rev()
        .find(|m| m["motion"] == "feed" && f(&m["from"][2]) - f(&m["to"][2]) > 1e-9)
        .unwrap();
    let end = p3(&last["to"]);
    assert!(
        near(end[0], foot[0], 1e-6) && near(end[1], foot[1], 1e-6) && near(end[2], -5.0, 1e-9),
        "{end:?} vs {foot:?}"
    );
    assert!(near(level_length(&ms, -5.0), perimeter, 1e-6));
    // the ramp itself is on the loop, 3 mm from the wall
    for m in ms
        .iter()
        .filter(|m| f(&m["from"][2]) - f(&m["to"][2]) > 1e-9 && across(m) > 1e-9)
    {
        for p in points(m) {
            assert!(near(from_rect(p, RECT), 3.0, 1e-6), "{p:?}");
        }
    }
    assert!(worst_plunge(&ms, 0.0) <= 1e-9);
    // a small loop is gone round more than once
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Contour 1", "entry_angle": 1}),
    );
    let ms = moves(&mut rig, json!({}));
    let (along, _) = descent(&ms);
    assert!(near(along, 5.5 / 1f64.to_radians().tan(), 1e-5));
    // 315 mm of way round a loop 158.85 mm long: nearly twice round
    assert!(along > 1.9 * perimeter && along < 2.0 * perimeter);
}

#[test]
fn tabs_limit_a_ramp_to_the_free_stretch_beside_the_start() {
    let mut rig = Rig::new("ctabs");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let perimeter = 2.0 * (40.0 + 30.0) + TAU * 3.0;
    let tabs = json!({"tabs": 4, "tab_width": 4, "tab_height": 2});
    let mut a = tabs.clone();
    a["name"] = json!("plain");
    let plain = contour(&mut rig, &sk, a);
    // four tabs of 4 + 6 mm: 40 mm lifted
    assert!(near(f(&plain["plan"]["facts"]["tab_length"]), 40.0, 1e-6));
    rig.ok("cam.remove_operation", json!({"operation": "plain"}));
    // at 3 degrees the ramp is 105 mm, the free stretch beside the start perimeter/8 - 5 = 14.9
    let mut a = tabs.clone();
    a["entry"] = json!("ramp");
    a["entry_angle"] = json!(3);
    let steep = contour(&mut rig, &sk, a.clone());
    let warns = steep["plan"]["warnings"].as_array().unwrap();
    assert!(
        warns.iter().any(|w| {
            let w = w.as_str().unwrap();
            w.contains("run free of tabs") && w.contains("14.856")
        }),
        "{warns:?} (free = {})",
        perimeter / 8.0 - 5.0
    );
    assert_eq!(steep["plan"]["facts"]["entries"][0]["kind"], "plunge");
    rig.ok("cam.remove_operation", json!({"operation": "Contour 1"}));
    // at 25 degrees it is 11.8 mm and fits
    a["entry_angle"] = json!(25);
    let ok = contour(&mut rig, &sk, a);
    assert!(ok["plan"]["warnings"].as_array().unwrap().is_empty());
    assert_eq!(ok["plan"]["facts"]["entries"][0]["kind"], "ramp");
    assert!(near(f(&ok["plan"]["facts"]["tab_length"]), 40.0, 1e-6));
    let ms = moves(&mut rig, json!({}));
    // the tabs are still there: 40 mm of cutting at the tab height (-3)
    assert!(near(level_length(&ms, -3.0), 40.0, 1e-6));
    let (along, _) = descent(&ms);
    assert!(near(along, 5.5 / 25f64.to_radians().tan(), 1e-6));
}

#[test]
fn a_helix_with_tabs_does_not_move_the_start_and_a_bad_way_in_is_refused() {
    let mut rig = Rig::new("ctabs_helix");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    // inside, with tabs: the start stays (the tabs are placed from it), so the helix, which does not
    // fit at a corner, gives way to a ramp and says so; the ramp is longer than the free stretch
    let r = contour(
        &mut rig,
        &sk,
        json!({"side": "inside", "tabs": 2, "tab_width": 4, "tab_height": 1,
               "entry": "helix", "entry_angle": 3, "helix_diameter": 3}),
    );
    let warns: Vec<&str> = r["plan"]["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| w.as_str().unwrap())
        .collect();
    assert!(
        warns
            .iter()
            .any(|w| w.contains("does not fit beside the wall")),
        "{warns:?}"
    );
    assert!(
        warns.iter().any(|w| w.contains("free of tabs")),
        "{warns:?}"
    );
    // a helix wider than the tool, an angle out of range, a way that does not exist
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "contour", "sketch": sk, "depth": 5, "entry": "helix", "helix_diameter": 7}),
    );
    assert!(e.contains("wider than the 6 mm tool"), "{e}");
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "trace", "sketch": sk, "depth": 5, "entry": "spiral"}),
    );
    assert!(e.contains("not a way in"), "{e}");
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "trace", "sketch": sk, "depth": 5, "entry": "ramp", "entry_angle": 60}),
    );
    assert!(e.contains("entry_angle"), "{e}");
}

// ------------------------------------------------------------------ trace

fn line_sketch(rig: &mut Rig, from: [f64; 2], to: [f64; 2]) -> Value {
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_line",
        json!({"sketch": sk, "from": from, "to": to}),
    );
    sk
}

#[test]
fn a_trace_ramp_goes_back_and_forth_along_the_start_of_an_open_line_and_ends_on_it_at_depth() {
    let mut rig = Rig::new("tramp");
    rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let tan = TAN3;
    // 40 mm line, 2 mm deep: 2.5 / tan 3 = 47.7 mm of way: out and back, 23.85 each
    let sk = line_sketch(&mut rig, [10.0, 5.0], [50.0, 5.0]);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "sketch": sk, "depth": 2, "entry": "ramp", "entry_angle": 3}),
    );
    let l = 2.5 / tan;
    assert!(near(
        f(&made["plan"]["facts"]["entries"][0]["length"]),
        l,
        1e-9
    ));
    let ms = moves(&mut rig, json!({}));
    let (along, _) = descent(&ms);
    assert!(near(along, l, 1e-6), "{along} vs {l}");
    let (sloped, straight) = slopes_at(&ms, 3.0);
    assert_eq!(sloped, 2);
    assert_eq!(straight, 1);
    // out to x = 10 + l/2 and back to the start, at depth there
    let down: Vec<&Value> = ms
        .iter()
        .filter(|m| {
            m["motion"] == "feed" && f(&m["from"][2]) - f(&m["to"][2]) > 1e-9 && across(m) > 1e-9
        })
        .collect();
    assert!(near(f(&down[0]["to"][0]), 10.0 + l / 2.0, 1e-6));
    let end = p3(&down[1]["to"]);
    assert!(near(end[0], 10.0, 1e-6) && near(end[1], 5.0, 1e-9) && near(end[2], -2.0, 1e-9));
    // every point of the way down is on the line
    for m in &down {
        for p in points(m) {
            assert!(near(p[1], 5.0, 1e-9) && p[0] >= 10.0 - 1e-9 && p[0] <= 50.0 + 1e-9);
        }
    }
    // then the whole line once at depth
    assert!(near(level_length(&ms, -2.0), 40.0, 1e-6));
    assert!(made["plan"]["warnings"].as_array().unwrap().is_empty());
}

#[test]
fn a_short_trace_line_is_gone_over_in_as_many_legs_as_it_takes_and_always_an_even_number() {
    let mut rig = Rig::new("tshort");
    rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let sk = line_sketch(&mut rig, [10.0, 5.0], [20.0, 5.0]);
    rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "sketch": sk, "depth": 2, "entry": "ramp", "entry_angle": 3}),
    );
    let l = 2.5 / TAN3;
    // 10 mm line: 47.7 / 10 = 4.77 legs, so six of 7.95 mm
    let ms = moves(&mut rig, json!({}));
    let down: Vec<&Value> = ms
        .iter()
        .filter(|m| {
            m["motion"] == "feed" && f(&m["from"][2]) - f(&m["to"][2]) > 1e-9 && across(m) > 1e-9
        })
        .collect();
    assert_eq!(down.len(), 6);
    for (k, m) in down.iter().enumerate() {
        assert!(near(across(m), l / 6.0, 1e-6), "{m}");
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        assert_eq!(
            b[0] > a[0],
            k % 2 == 0,
            "leg {k} goes {}",
            if k % 2 == 0 { "out" } else { "back" }
        );
    }
    let end = p3(&down[5]["to"]);
    assert!(near(end[0], 10.0, 1e-6) && near(end[2], -2.0, 1e-9));
    assert!(near(level_length(&ms, -2.0), 10.0, 1e-6));
}

#[test]
fn a_trace_helix_is_tangent_to_the_line_at_its_start_and_says_it_widens_the_groove() {
    let mut rig = Rig::new("thelix");
    rig.block_with([10.0, 10.0], [50.0, 40.0]);
    let sk = line_sketch(&mut rig, [10.0, 5.0], [50.0, 5.0]);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "sketch": sk, "depth": 2, "entry": "helix",
               "entry_angle": 3, "helix_diameter": 3}),
    );
    let e = &made["plan"]["facts"]["entries"][0];
    assert_eq!(e["kind"], "helix");
    // climbing: to the left of the way along +x, 1.5 from the start, at right angles to the line
    let c = [f(&e["centre"][0]), f(&e["centre"][1])];
    assert!(
        near(c[0], 10.0, 1e-9) && near(c[1], 5.0 + 1.5, 1e-9),
        "{c:?}"
    );
    assert!(near(f(&e["turns"]), 2.5 / (TAN3 * TAU * 1.5), 1e-9));
    assert!(
        made["plan"]["warnings"][0]
            .as_str()
            .unwrap()
            .contains("widens the groove")
    );
    let ms = moves(&mut rig, json!({}));
    let (along, drop) = descent(&ms);
    assert!(near(along, 2.5 / TAN3, 1e-6) && near(drop, 2.5, 1e-9));
    // the circle ends on the start of the line, then the line
    assert!(near(level_length(&ms, -2.0), 40.0 + TAU * 1.5, 1e-6));
    // conventional: the other side
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Trace 1", "direction": "conventional"}),
    );
    let e = rig.ok("cam.machining", json!({}))["operations"][0]["facts"]["entries"][0].clone();
    assert!(near(f(&e["centre"][1]), 5.0 - 1.5, 1e-9), "{e}");
}

#[test]
fn a_trace_ramp_round_a_closed_loop_ends_on_its_start() {
    let mut rig = Rig::new("tloop");
    let sk = rig.block_with([10.0, 10.0], [50.0, 40.0]);
    rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "sketch": sk, "depth": 5, "entry": "ramp", "entry_angle": 3}),
    );
    let ms = moves(&mut rig, json!({}));
    let l = 5.5 / TAN3;
    let (along, _) = descent(&ms);
    assert!(near(along, l, 1e-6));
    assert!(near(level_length(&ms, -5.0), 140.0, 1e-6));
    // a trace of the same sketch without a way in plunges at the start of the loop: the same place
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Trace 1", "entry": "plunge"}),
    );
    let plain = moves(&mut rig, json!({}));
    let foot = plain
        .iter()
        .find(|m| m["motion"] == "feed")
        .map(|m| p3(&m["to"]))
        .unwrap();
    let last = ms
        .iter()
        .rev()
        .find(|m| m["motion"] == "feed" && f(&m["from"][2]) - f(&m["to"][2]) > 1e-9)
        .unwrap();
    let end = p3(&last["to"]);
    assert!(near(end[0], foot[0], 1e-6) && near(end[1], foot[1], 1e-6));
}

// ------------------------------------------------------------------ picked faces

/// A part: a box 60 x 50 x 10, top at z 0, the work zero on XY, 6 mm tool. The id of the box.
fn plain_block(rig: &mut Rig) -> Value {
    rig.ok("part.new", json!({}));
    let id = rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    rig.ok(
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 2}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    id
}

fn rect_sketch(rig: &mut Rig, a: [f64; 2], b: [f64; 2]) -> Value {
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": a, "corner2": b}),
    );
    sk
}

const TOP: [f64; 3] = [30.0, 25.0, 0.0];

#[test]
fn a_picked_top_face_gives_the_passes_of_a_pocket_by_the_closed_form_and_of_a_sketch_on_it() {
    let mut rig = Rig::new("facepocket");
    plain_block(&mut rig);
    let by_face = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": TOP}], "depth": 5, "stepover": 0.5, "finish": false,
               "name": "by face"}),
    );
    let facts = &by_face["plan"]["facts"];
    // offsets 3, 3.5 ... 24.5 from the walls of 60 x 50: 44 rectangles, together
    // sum (220 - 8 d) = 44 * 196 - 4 * (43 * 44 / 2) = 4840 mm
    assert_eq!(facts["passes"], json!([44]), "{facts}");
    assert!(near(f(&facts["loop_length"]), 4840.0, 1e-6), "{facts}");
    assert_eq!(facts["islands"], 0);
    // the operation keeps references, not the sketch
    assert!(by_face["operation"]["sketch"].is_null());
    assert_eq!(by_face["operation"]["faces"].as_array().unwrap().len(), 1);
    assert_eq!(by_face["operation"]["faces"][0]["kind"], "face");
    // the same as a sketch of the face's outline
    let sk = rect_sketch(&mut rig, [0.0, 0.0], [60.0, 50.0]);
    let by_sketch = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 5, "stepover": 0.5, "finish": false,
               "name": "by sketch"}),
    );
    assert_eq!(by_sketch["plan"]["facts"]["passes"], facts["passes"]);
    assert!(near(
        f(&by_sketch["plan"]["facts"]["loop_length"]),
        f(&facts["loop_length"]),
        1e-6
    ));
    // and the moves are the same moves, one for one
    let a = moves(&mut rig, json!({"operation": "by face"}));
    let b = moves(&mut rig, json!({"operation": "by sketch"}));
    assert_eq!(a.len(), b.len());
    for (x, y) in a.iter().zip(&b) {
        for i in 0..3 {
            assert!(near(f(&x["to"][i]), f(&y["to"][i]), 1e-6), "{x} {y}");
        }
    }
    // no sketch, no faces: a plain message
    let e = rig.err("cam.add_operation", json!({"kind": "pocket", "depth": 5}));
    assert!(e.contains("`sketch` or `faces`"), "{e}");
}

#[test]
fn a_face_with_a_hole_is_a_pocket_with_an_island_a_contour_of_its_outline_and_a_trace_of_both() {
    let mut rig = Rig::new("facehole");
    let _ = plain_block(&mut rig);
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [30, 25], "radius": 8}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 10, "operation": "cut", "reversed": true}),
    );
    let pocket = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": [5.0, 5.0, 0.0]}], "depth": 3, "stepover": 1}),
    );
    assert_eq!(pocket["plan"]["facts"]["islands"], 1, "{pocket}");
    // the same as a sketch with the outline and the circle in it
    let sk2 = rect_sketch(&mut rig, [0.0, 0.0], [60.0, 50.0]);
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk2, "center": [30, 25], "radius": 8}),
    );
    let by_sketch = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk2, "depth": 3, "stepover": 1}),
    );
    assert_eq!(
        by_sketch["plan"]["facts"]["passes"],
        pocket["plan"]["facts"]["passes"]
    );
    assert!(near(
        f(&by_sketch["plan"]["facts"]["loop_length"]),
        f(&pocket["plan"]["facts"]["loop_length"]),
        1e-6
    ));
    // a contour takes the outline only: one loop, 3 mm out from 60 x 50, corners rounded
    let c = rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "faces": [{"near": [5.0, 5.0, 0.0]}], "depth": 3, "finish": false}),
    );
    assert_eq!(c["plan"]["facts"]["loops"], 1);
    assert!(near(
        f(&c["plan"]["facts"]["loop_length"]),
        2.0 * (60.0 + 50.0) + TAU * 3.0,
        1e-6
    ));
    // a trace follows the outline and the hole
    let t = rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "faces": [{"near": [5.0, 5.0, 0.0]}], "depth": 1}),
    );
    assert_eq!(t["plan"]["facts"]["paths"], 2);
}

#[test]
fn rounded_outlines_stay_arcs_and_a_slot_face_has_the_length_of_its_lines_and_circle() {
    let mut rig = Rig::new("facearcs");
    rig.ok("part.new", json!({}));
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_slot",
        json!({"sketch": sk, "from": [20, 25], "to": [60, 25], "width": 20}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 10}),
    );
    rig.ok(
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 2}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    // the top face is at z 10; the tool goes 3 outside a slot 40 long and 20 wide
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "faces": [{"near": [40.0, 25.0, 10.0]}], "depth": 3,
               "finish": false, "side": "outside"}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["levels"], json!([7.0]), "{facts}");
    let want = 2.0 * 40.0 + TAU * 13.0;
    assert!(
        near(f(&facts["loop_length"]), want, 1e-6),
        "{facts} vs {want}"
    );
    // the sides are lines and the ends are arcs of radius 13 about the ends' centres
    let ms = moves(&mut rig, json!({}));
    let arcs: Vec<&Value> = ms.iter().filter(|m| m.get("centre").is_some()).collect();
    assert!(arcs.len() >= 2);
    let mut ends = Vec::new();
    for m in &arcs {
        let c = [f(&m["centre"][0]), f(&m["centre"][1])];
        let p = p3(&m["to"]);
        assert!(near((p[0] - c[0]).hypot(p[1] - c[1]), 13.0, 1e-6), "{m}");
        ends.push(c);
    }
    assert!(
        ends.iter()
            .any(|c| near(c[0], 20.0, 1e-6) && near(c[1], 25.0, 1e-6))
    );
    assert!(
        ends.iter()
            .any(|c| near(c[0], 60.0, 1e-6) && near(c[1], 25.0, 1e-6))
    );
    // the same as the sketch, started at the same height
    let by_sketch = rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "sketch": sk, "top": 10, "depth": 3, "finish": false,
               "side": "outside"}),
    );
    assert!(near(
        f(&by_sketch["plan"]["facts"]["loop_length"]),
        want,
        1e-6
    ));
    // inside, 3 in from the arcs of radius 10: 40 + 40 + 2 pi 7
    let inside = rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "faces": [{"near": [40.0, 25.0, 10.0]}], "depth": 3,
               "finish": false, "side": "inside"}),
    );
    assert!(near(
        f(&inside["plan"]["facts"]["loop_length"]),
        80.0 + TAU * 7.0,
        1e-6
    ));
}

#[test]
fn the_floor_of_a_pocket_is_machined_down_to_with_the_top_and_depth_the_warning_gives() {
    let mut rig = Rig::new("facefloor");
    let _ = plain_block(&mut rig);
    let sk = rect_sketch(&mut rig, [10.0, 10.0], [50.0, 40.0]);
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "cut", "reversed": true}),
    );
    let floor = json!({"near": [30.0, 25.0, -5.0]});
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "faces": [floor.clone()], "depth": 2, "side": "inside",
               "finish": false}),
    );
    // measured from the face, like a sketch on it: 5 mm below the top of the part
    assert_eq!(made["plan"]["facts"]["levels"], json!([-7.0]));
    let w = made["plan"]["warnings"][0].as_str().unwrap();
    assert!(
        w.starts_with("The picked face is 5 mm below the top of the part"),
        "{w}"
    );
    assert!(
        w.contains("set the start height to 0 and the depth to 5"),
        "{w}"
    );
    // 34 x 24 loop, 3 in from the walls of the 40 x 30 floor
    assert!(near(f(&made["plan"]["facts"]["loop_length"]), 116.0, 1e-9));
    // done as the warning says: from the top, 5 deep, no warning
    let down = rig.ok(
        "cam.set_operation",
        json!({"operation": "Contour 1", "top": 0, "depth": 5}),
    );
    assert_eq!(down["plan"]["facts"]["levels"], json!([-5.0]));
    assert!(down["plan"]["warnings"].as_array().unwrap().is_empty());
}

#[test]
fn faces_that_cannot_be_machined_are_refused_with_the_reason() {
    let mut rig = Rig::new("facebad");
    let _ = plain_block(&mut rig);
    let sk = rect_sketch(&mut rig, [10.0, 10.0], [50.0, 40.0]);
    // a side face stands up
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": [0.0, 25.0, -5.0]}], "depth": 2}),
    );
    assert!(e.contains("tilted 90° from the XY plane"), "{e}");
    // both a sketch and faces
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "faces": [{"near": TOP}], "depth": 2}),
    );
    assert!(e.contains("`sketch` or `faces`, not both"), "{e}");
    // facing, drilling and the others take no faces
    for kind in ["drill", "waterline", "parallel", "face"] {
        let e = rig.err(
            "cam.add_operation",
            json!({"kind": kind, "faces": [{"near": TOP}], "depth": 2}),
        );
        assert!(
            e.contains("picked faces can be machined by a pocket"),
            "{kind}: {e}"
        );
    }
    // a face that is not there
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"index": 99}], "depth": 2}),
    );
    assert!(e.contains("There is no face 99"), "{e}");
    // two faces at two heights: refused until wave 7, now each is cut from its own height, the
    // higher first (mill_faces_wave7.rs has the full checks)
    let sk2 = rect_sketch(&mut rig, [10.0, 10.0], [50.0, 40.0]);
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk2, "distance": 5, "operation": "cut", "reversed": true}),
    );
    let two = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": [5.0, 5.0, 0.0]}, {"near": [30.0, 25.0, -5.0]}],
               "depth": 2}),
    );
    assert_eq!(two["plan"]["facts"]["levels"], json!([-2.0, -7.0]), "{two}");
    rig.ok("cam.remove_operation", json!({"operation": "Pocket 1"}));
    // a round face
    let sk3 = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk3, "center": [30, 25], "radius": 4}),
    );
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk3, "distance": 8, "operation": "cut", "reversed": true}),
    );
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": [30.0, 29.0, -6.5]}], "depth": 2}),
    );
    assert!(e.contains("not flat (it is a cylinder)"), "{e}");
}

#[test]
fn the_picked_face_is_found_again_when_the_part_changes_and_changing_geometry_swaps_faces_for_sketch()
 {
    let mut rig = Rig::new("facefollow");
    let block = plain_block(&mut rig);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": TOP}], "depth": 5, "stepover": 0.5,
               "finish": false}),
    );
    assert!(near(f(&made["plan"]["facts"]["loop_length"]), 4840.0, 1e-6));
    // the box is 80 long: 44 rectangles of 80 - 2 d by 50 - 2 d, sum (260 - 8 d) = 6600
    rig.ok(
        "feature.update",
        json!({"feature": block["feature"], "set": {"a": 80}}),
    );
    let info = rig.ok("cam.machining", json!({}));
    let op = &info["operations"][0];
    assert_eq!(op["status"], "ok", "{op}");
    assert!(near(f(&op["facts"]["loop_length"]), 6600.0, 1e-6), "{op}");
    // a sketch given later takes over, and an empty list of faces clears them
    let sk = rect_sketch(&mut rig, [10.0, 10.0], [50.0, 40.0]);
    let r = rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "sketch": sk}),
    );
    assert!(r["operation"]["faces"].as_array().unwrap().is_empty());
    // the sketch's 40 x 30 pocket at the stepover kept: 24 passes, 1680 mm
    assert_eq!(r["plan"]["facts"]["passes"], json!([24]));
    assert!(near(f(&r["plan"]["facts"]["loop_length"]), 1680.0, 1e-6));
    let r = rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "faces": [{"near": TOP}]}),
    );
    assert!(r["operation"]["sketch"].is_null());
    assert_eq!(r["operation"]["faces"].as_array().unwrap().len(), 1);
    let r = rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "sketch": sk, "faces": []}),
    );
    assert!(r["operation"]["faces"].as_array().unwrap().is_empty());
    // a preview takes faces too
    let tp = rig.ok(
        "cam.toolpath",
        json!({"preview": {"kind": "contour", "faces": [{"near": TOP}], "depth": 2}}),
    );
    assert_eq!(tp["preview"], true);
    assert!(tp["errors"].as_array().unwrap().is_empty(), "{tp}");
    // the part loses the face (the box goes): the operation says so, and nothing else breaks
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "faces": [{"near": TOP}]}),
    );
    let top_two = rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 5, "origin": [100, 100, 0]}),
    );
    // another body next to it: the face is still found, the same one
    let info = rig.ok("cam.machining", json!({}));
    assert_eq!(info["operations"][0]["status"], "ok", "{info} {top_two}");
    assert!(near(
        f(&info["operations"][0]["facts"]["loop_length"]),
        6600.0,
        1e-6
    ));
    rig.ok(
        "feature.update",
        json!({"feature": block["feature"], "set": {"suppressed": true}}),
    );
    let info = rig.ok("cam.machining", json!({}));
    let op = &info["operations"][0];
    assert_eq!(op["status"], "error", "{op}");
    assert!(
        op["error"].as_str().unwrap().contains("pick them again"),
        "{op}"
    );
}
