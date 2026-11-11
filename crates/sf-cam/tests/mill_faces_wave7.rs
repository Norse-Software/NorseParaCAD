#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining, wave 7: picked faces at several heights in one operation, faces at one height that
//! touch merged into one region, tilted faces (refused with the way to turn the work coordinates
//! to them, and machined once that is done), and cutting down to a picked face (the floor of a
//! pocket). Each against what is worked out by hand here, not by the planner: the length of every
//! pass from the offsets of rectangles, the heights of the cutting moves, the area a tool can
//! reach in a region (the region less (1 - pi/4) r^2 in every convex corner), the volume a run
//! of the program over a grid of stock takes away, and the floor of the pocket in the part.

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
        let dir = std::env::temp_dir().join(format!("sf-mill7-{label}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Session::new();
        s.project_dir = Some(dir);
        s.attach_registry(Rc::clone(&r));
        Rig { r, s }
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

    /// A box 60 x 50 x 10 with its top at z 0, the work zero on XY, `stock_top` of stock above
    /// it, and a 6 mm flat end mill as T1.
    fn block(&mut self, stock_top: f64) -> Value {
        self.ok("part.new", json!({}));
        let id = self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
        );
        self.ok(
            "cam.setup",
            json!({"origin": "plane:XY", "stock_top": stock_top, "stock_side": 2}),
        );
        self.ok(
            "cam.add_tool",
            json!({"from_library": "6 mm flat end mill", "number": 1}),
        );
        id
    }

    /// Cut a rectangle from `a` to `b` down `depth` from the top (z 0).
    fn cut(&mut self, a: [f64; 2], b: [f64; 2], depth: f64) {
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_rectangle",
            json!({"sketch": sk, "corner1": a, "corner2": b}),
        );
        self.ok(
            "feature.add_extrude",
            json!({"sketch_id": sk, "distance": depth, "operation": "cut", "reversed": true}),
        );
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

fn moves(rig: &mut Rig, args: Value) -> Vec<Value> {
    let mut a = args;
    a["detail"] = json!("moves");
    rig.ok("cam.toolpath", a)["moves"]
        .as_array()
        .unwrap()
        .clone()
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

/// The moves run over a grid of stock whose top is `top` (cells of `cell` over the stock round the
/// 60 x 50 part): the heights left.
fn cut_stock(ms: &[Value], top: f64, cell: f64) -> HeightMap {
    let tool = flat6();
    let mut stock = HeightMap::new(-2.0, -2.0, 62.0, 52.0, cell, top);
    let steps: Vec<(Step, &Tool)> = ms.iter().map(|m| (step_of(m), &tool)).collect();
    simulate(&mut stock, None, &steps, 0.01);
    stock
}

/// The area of the cells cut to at most `z` (and not lower than `z` less a hair) for which
/// `inside` holds.
fn area_at(map: &HeightMap, z: f64, inside: impl Fn([f64; 2]) -> bool) -> f64 {
    let mut n = 0usize;
    for j in 0..map.ny {
        for i in 0..map.nx {
            let c = map.centre(i, j);
            if inside(c) && map.at(i, j) <= z + 1e-9 && map.at(i, j) >= z - 1e-6 {
                n += 1;
            }
        }
    }
    n as f64 * map.cell * map.cell
}

fn in_rect(p: [f64; 2], r: [f64; 4]) -> bool {
    p[0] > r[0] && p[0] < r[2] && p[1] > r[1] && p[1] < r[3]
}

/// The uncut bit in one convex 90 degree corner of a pocket cut with a tool of radius r.
fn corner(r: f64) -> f64 {
    (1.0 - PI / 4.0) * r * r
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
        assert_eq!(m.get("centre").is_some(), g.arc.is_some(), "move {k}");
    }
}

// ------------------------------------------------------------------ several heights

/// The box with its right half (x from 30) cut down 4: a face 30 x 50 at z 0 and one at z -4.
fn step_block(rig: &mut Rig, stock_top: f64) {
    rig.block(stock_top);
    rig.cut([30.0, -5.0], [65.0, 55.0], 4.0);
}

const HIGH: [f64; 4] = [0.0, 0.0, 30.0, 50.0];
const LOW: [f64; 4] = [30.0, 0.0, 60.0, 50.0];

#[test]
fn faces_at_two_heights_are_pocketed_each_from_its_own_height_the_higher_first() {
    let mut rig = Rig::new("heights");
    // a mm of stock on top, so the tool has to rise above the stock, not only above the face
    step_block(&mut rig, 1.0);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": [45.0, 25.0, -4.0]}, {"near": [15.0, 25.0, 0.0]}],
               "depth": 2, "stepover": 1, "finish": false}),
    );
    let facts = &made["plan"]["facts"];
    // the higher face first, though it was picked second
    assert_eq!(facts["levels"], json!([-2.0, -6.0]), "{facts}");
    // each face 30 x 50: rectangles 3, 4 ... 14 from the walls, sum (160 - 8 d) = 1104 mm
    let one: f64 = (3..=14).map(|d| 160.0 - 8.0 * f64::from(d)).sum();
    assert!(near(one, 1104.0, 1e-12));
    assert_eq!(facts["passes"], json!([12, 12]), "{facts}");
    assert!(near(f(&facts["loop_length"]), 2.0 * one, 1e-6), "{facts}");
    let hs = facts["heights"].as_array().unwrap();
    assert_eq!(hs.len(), 2);
    assert_eq!((f(&hs[0]["z"]), f(&hs[0]["top"])), (0.0, 0.0));
    assert_eq!((f(&hs[1]["z"]), f(&hs[1]["top"])), (-4.0, -4.0));
    assert!(near(f(&hs[1]["loop_length"]), one, 1e-6));
    // every cutting move is over its own face, at its own level, and all of the higher one come
    // first; between them the tool goes up above the stock (top 1, retract 2) before it crosses
    let ms = moves(&mut rig, json!({}));
    let level = |m: &Value| {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        (m["motion"] == "feed" && near(a[2], b[2], 1e-9)).then_some(b[2])
    };
    let last_high = ms
        .iter()
        .rposition(|m| level(m).is_some_and(|z| near(z, -2.0, 1e-9)))
        .unwrap();
    let first_low = ms
        .iter()
        .position(|m| level(m).is_some_and(|z| near(z, -6.0, 1e-9)))
        .unwrap();
    assert!(last_high < first_low);
    for (k, m) in ms.iter().enumerate() {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        if let Some(z) = level(m) {
            let mid = (a[0] + b[0]) / 2.0;
            if near(z, -2.0, 1e-9) {
                assert!(mid <= 30.0 - 3.0 + 1e-9, "move {k} off the high face: {m}");
            } else {
                assert!(near(z, -6.0, 1e-9), "move {k} at an odd level: {m}");
                assert!(mid >= 30.0 + 3.0 - 1e-9, "move {k} off the low face: {m}");
            }
        }
        // a rapid going across from one face to the other is at least the retract height above
        // the stock
        if m["motion"] == "rapid" && (a[0] < 30.0) != (b[0] < 30.0) {
            assert!(a[2] >= 3.0 - 1e-9 && b[2] >= 3.0 - 1e-9, "move {k}: {m}");
        }
    }
    let highest_between = ms[last_high..first_low]
        .iter()
        .map(|m| f(&m["to"][2]))
        .fold(f64::MIN, f64::max);
    assert!(near(highest_between, 3.0, 1e-9), "{highest_between}");
    // what is cut, on a 0.1 mm grid of stock shaped like the part: the high face to -2, the low
    // one to -6, each the face less its four corners, and nothing outside the faces
    let tool = flat6();
    let mut stock = HeightMap::new(-2.0, -2.0, 62.0, 52.0, 0.1, 0.0);
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            if stock.centre(i, j)[0] > 30.0 {
                stock.h[j * stock.nx + i] = -4.0;
            }
        }
    }
    let steps: Vec<(Step, &Tool)> = ms.iter().map(|m| (step_of(m), &tool)).collect();
    simulate(&mut stock, None, &steps, 0.01);
    let want = 1500.0 - 4.0 * corner(3.0);
    let high = area_at(&stock, -2.0, |p| in_rect(p, HIGH));
    let low = area_at(&stock, -6.0, |p| in_rect(p, LOW));
    assert!(near(high, want, 1.0), "{high} vs {want}");
    assert!(near(low, want, 1.0), "{low} vs {want}");
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let c = stock.centre(i, j);
            let h = stock.at(i, j);
            let floor = if c[0] > 30.0 { -6.0 } else { -2.0 };
            assert!(h >= floor - 1e-9, "cut below the floor at {c:?}: {h}");
            if !in_rect(c, [0.0, 0.0, 60.0, 50.0]) {
                assert!(h >= (if c[0] > 30.0 { -4.0 } else { 0.0 }) - 1e-9, "{c:?}");
            }
        }
    }
    // read back in all five dialects
    for dialect in ["generic", "grbl", "mach3", "linuxcnc", "marlin"] {
        let text = rig.ok("cam.post", json!({"dialect": dialect}))["text"]
            .as_str()
            .unwrap()
            .to_owned();
        let read = gcode_reader::run(&text, sf_cam::mill::program::PECK_CLEAR);
        same_path(&ms, &read, 1.5e-3);
    }
}

#[test]
fn a_contour_of_faces_at_two_heights_goes_round_each_outline_at_its_height() {
    let mut rig = Rig::new("hcontour");
    step_block(&mut rig, 0.0);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "faces": [{"near": [15.0, 25.0, 0.0]}, {"near": [45.0, 25.0, -4.0]}],
               "depth": 1, "side": "outside", "finish": false, "entry": "helix"}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["levels"], json!([-1.0, -5.0]), "{facts}");
    // 3 mm round a 30 x 50 rectangle: 160 + 2 pi 3, once at each height
    let ring = 160.0 + TAU * 3.0;
    assert!(near(f(&facts["loop_length"]), 2.0 * ring, 1e-6), "{facts}");
    assert_eq!(facts["loops"], 2);
    // the cutting moves at -1 keep 3 mm from the high face's outline, at -5 from the low one's
    let ms = moves(&mut rig, json!({}));
    let from_rect = |p: [f64; 3], r: [f64; 4]| {
        let dx = (r[0] - p[0]).max(p[0] - r[2]).max(0.0);
        let dy = (r[1] - p[1]).max(p[1] - r[3]).max(0.0);
        dx.hypot(dy)
    };
    let (mut at_high, mut at_low) = (0, 0);
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let b = p3(&m["to"]);
        let a = p3(&m["from"]);
        // the flat round of the helix at the level is beside the path, not on it
        let helix = m
            .get("centre")
            .is_some_and(|c| !near((b[0] - f(&c[0])).hypot(b[1] - f(&c[1])), 3.0, 1e-6));
        if !near(a[2], b[2], 1e-9) || helix {
            continue;
        }
        if near(b[2], -1.0, 1e-9) {
            assert!(near(from_rect(b, HIGH), 3.0, 1e-6), "{m}");
            at_high += 1;
        } else if near(b[2], -5.0, 1e-9) {
            assert!(near(from_rect(b, LOW), 3.0, 1e-6), "{m}");
            at_low += 1;
        }
    }
    assert!(at_high >= 8 && at_low >= 8, "{at_high} {at_low}");
    // the helix of the lower outline comes down from 0.5 above the top of the stock (0), not
    // from the face, since the stock may still be there
    let entries = facts["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{facts}");
    assert!(near(f(&entries[1]["from"]), 0.5, 1e-9), "{entries:?}");
}

#[test]
fn a_start_height_away_from_every_face_is_said_not_to_be_used() {
    let mut rig = Rig::new("htop");
    step_block(&mut rig, 0.0);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "faces": [{"near": [15.0, 25.0, 0.0]}, {"near": [45.0, 25.0, -4.0]}],
               "depth": 1, "top": 5}),
    );
    assert_eq!(made["plan"]["facts"]["levels"], json!([-1.0, -5.0]));
    let w: Vec<&str> = made["plan"]["warnings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(
        w.iter().any(
            |w| w.contains("each is cut from its own height (z=0, z=-4)")
                && w.contains("start height of 5 is not used")
        ),
        "{w:?}"
    );
    // the top of the part, as the dialog fills the field, is one of the faces: nothing to say
    let quiet = rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "faces": [{"near": [15.0, 25.0, 0.0]}, {"near": [45.0, 25.0, -4.0]}],
               "depth": 1, "top": 0}),
    );
    assert!(
        quiet["plan"]["warnings"].as_array().unwrap().is_empty(),
        "{quiet}"
    );
}

// ------------------------------------------------------------------ faces that touch

/// Two bodies side by side, their tops at z 0: A [0, 30] x [0, 50] and B [30, 60] x [15, 35]; B's
/// side lies along the middle of A's (a T seen from above): one T split at x = 30.
fn t_block(rig: &mut Rig) {
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 20, "c": 10, "origin": [30, 15, -10]}),
    );
    rig.ok(
        "feature.add_split",
        json!({"plane": "YZ", "offset": 30, "keep": "both"}),
    );
    rig.ok(
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 2}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
}

fn in_t(p: [f64; 2]) -> bool {
    in_rect(p, [0.0, 0.0, 30.0, 50.0]) || in_rect(p, [29.0, 15.0, 60.0, 35.0])
}

const T_FACES: [[f64; 3]; 2] = [[15.0, 25.0, 0.0], [45.0, 25.0, 0.0]];

#[test]
fn faces_that_touch_are_one_region_and_the_edge_they_share_is_not_cut() {
    let mut rig = Rig::new("merge");
    t_block(&mut rig);
    let faces: Vec<Value> = T_FACES.iter().map(|p| json!({"near": p})).collect();
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": faces, "depth": 2, "stepover": 1.5, "finish": false}),
    );
    // two faces picked, kept as two
    assert_eq!(made["operation"]["faces"].as_array().unwrap().len(), 2);
    let facts = &made["plan"]["facts"];
    // one region, no island, one height
    assert_eq!(facts["passes"].as_array().unwrap().len(), 1, "{facts}");
    assert_eq!(facts["islands"], 0);
    assert_eq!(facts["levels"], json!([-2.0]));
    let ms = moves(&mut rig, json!({}));
    // no cutting move runs along the shared edge (x = 30, y 15 ... 35) at the tool's radius from
    // it on either side, as the wall passes of two separate regions would
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        if m.get("centre").is_some() || !near(a[0], b[0], 1e-9) {
            continue;
        }
        let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
        let along = near(a[0], 27.0, 1e-6) || near(a[0], 33.0, 1e-6);
        assert!(
            !(along && y1 > 16.0 && y0 < 34.0),
            "along the shared edge: {m}"
        );
    }
    // what is cut, on a 0.05 mm grid: the T (2100 mm2) less its six convex corners, all at -2,
    // nothing outside it
    let stock = cut_stock(&ms, 0.0, 0.05);
    let want = 2100.0 - 6.0 * corner(3.0);
    let got = area_at(&stock, -2.0, in_t);
    assert!(near(got, want, 0.6), "{got} vs {want}");
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let c = stock.centre(i, j);
            let inside =
                in_rect(c, [-0.05, -0.05, 30.05, 50.05]) || in_rect(c, [29.0, 14.95, 60.05, 35.05]);
            if !inside {
                assert!(stock.at(i, j) >= -1e-9, "cut outside the faces at {c:?}");
            }
        }
    }
    // the same region with stock left on the walls: nothing stands along the shared edge (the
    // wall of two pockets side by side would be 2 x 0.5 thick there)
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "leave": 0.5}),
    );
    let ms = moves(&mut rig, json!({}));
    let stock = cut_stock(&ms, 0.0, 0.05);
    for k in 0..=40 {
        let y = 17.0 + 16.0 * f64::from(k) / 40.0;
        for x in [29.6, 30.0, 30.4] {
            assert!(
                stock.sample(x, y) <= -2.0 + 1e-9,
                "left standing at ({x}, {y}): {}",
                stock.sample(x, y)
            );
        }
    }
}

#[test]
fn a_contour_and_a_trace_of_faces_that_touch_go_round_the_outline_they_make_together() {
    let mut rig = Rig::new("mergec");
    t_block(&mut rig);
    let faces: Vec<Value> = T_FACES.iter().map(|p| json!({"near": p})).collect();
    let c = rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "faces": faces, "depth": 1, "side": "outside", "finish": false}),
    );
    // the T is 220 round; 3 outside, each of its two inner corners takes 3 off both sides, and
    // the quarter arcs round its six outer corners add one and a half turns of radius 3
    let want = 220.0 - 4.0 * 3.0 + 1.5 * TAU * 3.0;
    assert_eq!(c["plan"]["facts"]["loops"], 1, "{c}");
    assert!(
        near(f(&c["plan"]["facts"]["loop_length"]), want, 1e-6),
        "{c} vs {want}"
    );
    let t = rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "faces": faces, "depth": 0.5}),
    );
    // one path, the outline of the T and nothing along the shared edge
    assert_eq!(t["plan"]["facts"]["paths"], 1, "{t}");
    assert!(
        near(f(&t["plan"]["facts"]["loop_length"]), 220.0, 1e-6),
        "{t}"
    );
}

#[test]
fn outlines_meeting_along_part_of_an_edge_merge_into_the_outline_round_both() {
    use sf_cam::mill::commands::{chain, merge_pieces};
    use sf_cam::mill::geom::{Seg, area, length};
    let rect = |x0: f64, y0: f64, x1: f64, y1: f64| {
        vec![
            Seg::line([x0, y0], [x1, y0]),
            Seg::line([x1, y0], [x1, y1]),
            Seg::line([x1, y1], [x0, y1]),
            Seg::line([x0, y1], [x0, y0]),
        ]
    };
    // A's right side (0 ... 50) has B's left side (15 ... 35) along its middle: a T
    let mut pieces = rect(0.0, 0.0, 30.0, 50.0);
    pieces.extend(rect(30.0, 15.0, 60.0, 35.0));
    let (loops, open) = chain(merge_pieces(pieces));
    assert!(open.is_empty());
    assert_eq!(loops.len(), 1);
    assert!(near(length(&loops[0]), 220.0, 1e-9));
    assert!(near(area(&loops[0]).abs(), 2100.0, 1e-9));
    // two that share a whole side, and a circle shared by a disc and the ring round it
    let mut pieces = rect(0.0, 0.0, 30.0, 50.0);
    pieces.extend(rect(30.0, 0.0, 60.0, 50.0));
    pieces.push(Seg::circle([15.0, 25.0], 5.0));
    pieces.push(Seg::circle([15.0, 25.0], 5.0).reversed());
    let (loops, open) = chain(merge_pieces(pieces));
    assert!(open.is_empty());
    assert_eq!(loops.len(), 1);
    assert!(near(area(&loops[0]).abs(), 3000.0, 1e-9));
    // apart: nothing goes
    let mut pieces = rect(0.0, 0.0, 10.0, 10.0);
    pieces.extend(rect(20.0, 0.0, 30.0, 10.0));
    assert_eq!(merge_pieces(pieces).len(), 8);
}

// ------------------------------------------------------------------ tilted faces

#[test]
fn a_tilted_face_is_refused_with_the_way_to_turn_the_work_coordinates_and_is_cut_once_turned() {
    let mut rig = Rig::new("tilted");
    rig.block(0.0);
    // the top front edge (y 0, z 0) cut off 8 mm: a face 60 x 8 sqrt 2, tilted 45 degrees
    rig.ok(
        "feature.add_chamfer",
        json!({"edges": [{"near": [30.0, 0.0, 0.0]}], "distance": 8}),
    );
    let pick = json!([{"near": [30.0, 4.0, -4.0]}]);
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": pick, "depth": 1}),
    );
    assert!(e.contains("tilted 45° from the XY plane"), "{e}");
    assert!(e.contains("add a work plane that lies on the face"), "{e}");
    // a work plane on the face, through three of its corners: now it is named
    rig.ok(
        "feature.add_workplane",
        json!({"name": "Slope", "kind": "three_points",
               "p1": [0, 0, -8], "p2": [60, 0, -8], "p3": [0, 8, 0]}),
    );
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": pick, "depth": 1}),
    );
    assert!(
        e.contains("set the work zero in Machine Setup to plane:Slope"),
        "{e}"
    );
    // the bottom looks down, away from the tool
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": [30.0, 25.0, -10.0]}], "depth": 1}),
    );
    assert!(e.contains("looks down, away from the tool"), "{e}");
    // turned: the work Z is the face's normal and the face lies at z 0
    rig.ok("cam.setup", json!({"origin": "plane:Slope"}));
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": pick, "depth": 1, "stepover": 2, "finish": false}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["levels"], json!([-1.0]), "{facts}");
    // the face is 60 by w = 8 sqrt 2; rectangles 3 and 5 in: 2 (54 + w - 6) + 2 (50 + w - 10)
    let w = 8.0 * 2f64.sqrt();
    let want = 2.0 * (54.0 + w - 6.0) + 2.0 * (50.0 + w - 10.0);
    assert_eq!(facts["passes"], json!([2]), "{facts}");
    assert!(
        near(f(&facts["loop_length"]), want, 1e-6),
        "{facts} vs {want}"
    );
    // in the part's own coordinates every cutting move lies 1 mm under the face, along its
    // outward normal (0, -1, 1) / sqrt 2, and within the face
    let tp = rig.ok("cam.toolpath", json!({}));
    let n = [0.0, -(0.5f64.sqrt()), 0.5f64.sqrt()];
    let mut checked = 0;
    for run in tp["paths"].as_array().unwrap() {
        if run["kind"] != "feed" {
            continue;
        }
        for q in run["points"].as_array().unwrap() {
            let q = p3(q);
            // the face's plane goes through (0, 0, -8)
            let h = q[0] * n[0] + q[1] * n[1] + (q[2] + 8.0) * n[2];
            if near(h, -1.0, 1e-4) {
                // along the face, from its lower edge: (0, 1, 1) / sqrt 2
                let s = (q[1] + (q[2] + 8.0)) * 0.5f64.sqrt();
                assert!((3.0 - 1e-4..=w - 3.0 + 1e-4).contains(&s), "{q:?} {s}");
                assert!((3.0 - 1e-4..=57.0 + 1e-4).contains(&q[0]), "{q:?}");
                checked += 1;
            } else {
                // only the ways down are elsewhere, and above the cut
                assert!(h > -1.0, "{q:?} {h}");
            }
        }
    }
    assert!(checked > 8, "{checked}");
}

// ------------------------------------------------------------------ down to the face

#[test]
fn the_floor_of_a_pocket_is_cut_down_to_by_itself_from_the_top_of_the_stock() {
    let mut rig = Rig::new("floor");
    rig.block(1.0);
    rig.cut([10.0, 10.0], [50.0, 40.0], 5.0);
    // a start height and a depth given are not used
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "faces": [{"near": [30.0, 25.0, -5.0]}], "down_to_face": true,
               "top": 50, "depth": 99, "stepdown": 2.5, "finish": false}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(made["operation"]["down_to_face"], true);
    assert_eq!(facts["down_to_face"], true);
    // from the top of the stock (1) to the floor (-5) in steps of 2.5
    assert_eq!(facts["levels"], json!([-1.5, -4.0, -5.0]), "{facts}");
    assert_eq!(f(&facts["top"]), 1.0);
    assert!(
        made["plan"]["warnings"].as_array().unwrap().is_empty(),
        "{made}"
    );
    let ms = moves(&mut rig, json!({}));
    let lowest = ms.iter().map(|m| f(&m["to"][2])).fold(f64::MAX, f64::min);
    assert!(near(lowest, -5.0, 1e-9), "{lowest}");
    // the whole floor less its corners is cut to -5, and nothing else is cut
    let stock = cut_stock(&ms, 1.0, 0.05);
    let floor = [10.0, 10.0, 50.0, 40.0];
    let got = area_at(&stock, -5.0, |p| in_rect(p, floor));
    let want = 1200.0 - 4.0 * corner(3.0);
    assert!(near(got, want, 0.6), "{got} vs {want}");
    let removed: f64 = stock
        .h
        .iter()
        .map(|h| (1.0 - h) * stock.cell * stock.cell)
        .sum();
    assert!(
        near(removed, want * 6.0, 4.0),
        "{removed} vs {}",
        want * 6.0
    );
    // the planner's own simulation against the part finds no gouge
    let sim = rig.ok("cam.simulate", json!({"cell": 0.2}));
    assert_eq!(sim["gouges"], 0, "{sim}");
    // off again: the depth is measured from the face as before
    let back = rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "down_to_face": false, "top": null, "depth": 2}),
    );
    assert_eq!(back["operation"]["down_to_face"], false);
}

#[test]
fn a_stepped_pocket_is_cut_down_to_both_floors_the_lower_from_the_upper_floor() {
    let mut rig = Rig::new("stepped");
    rig.block(1.0);
    rig.cut([10.0, 10.0], [50.0, 40.0], 5.0);
    // a second pocket 20 x 10 in the floor, 3 deeper
    rig.cut([20.0, 20.0], [40.0, 30.0], 8.0);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "down_to_face": true, "finish": false,
               "faces": [{"near": [30.0, 25.0, -8.0]}, {"near": [12.0, 25.0, -5.0]}]}),
    );
    let facts = &made["plan"]["facts"];
    let hs = facts["heights"].as_array().unwrap();
    assert_eq!(hs.len(), 2, "{facts}");
    // the upper floor (a ring round the lower pocket) from the top of the stock; its hole is
    // filled by the lower floor, so it is no island
    assert_eq!((f(&hs[0]["z"]), f(&hs[0]["top"])), (-5.0, 1.0), "{facts}");
    assert_eq!(hs[0]["islands"], 0, "{facts}");
    // the lower from the upper floor, 3 deep
    assert_eq!((f(&hs[1]["z"]), f(&hs[1]["top"])), (-8.0, -5.0), "{facts}");
    assert!(near(f(&hs[1]["depth"]), 3.0, 1e-9));
    assert_eq!(facts["levels"], json!([-5.0, -8.0]));
    let ms = moves(&mut rig, json!({}));
    // no rapid goes down into the lower pocket below the retract height over the upper floor
    // (-3) before it is cut, and the tool comes down there to -3, not to the stock's 3
    let first_low = ms
        .iter()
        .position(|m| m["motion"] == "feed" && near(f(&m["to"][2]), -8.0, 1e-9))
        .unwrap();
    let down = ms[..first_low]
        .iter()
        .rev()
        .find(|m| m["motion"] == "rapid")
        .unwrap();
    assert!(near(f(&down["to"][2]), -3.0, 1e-9), "{down}");
    // cut: the 40 x 30 to -5 and the 20 x 10 to -8, each less its corners; the volume from the
    // stock top 1
    let stock = cut_stock(&ms, 1.0, 0.05);
    let upper = 1200.0 - 4.0 * corner(3.0);
    let lower = 200.0 - 4.0 * corner(3.0);
    let at_lower = area_at(&stock, -8.0, |p| in_rect(p, [20.0, 20.0, 40.0, 30.0]));
    assert!(near(at_lower, lower, 0.5), "{at_lower} vs {lower}");
    let at_upper = area_at(&stock, -5.0, |p| {
        in_rect(p, [10.0, 10.0, 50.0, 40.0]) && !in_rect(p, [20.0, 20.0, 40.0, 30.0])
    });
    assert!(
        near(at_upper, 1200.0 - 200.0 - 4.0 * corner(3.0), 0.6),
        "{at_upper}"
    );
    let removed: f64 = stock
        .h
        .iter()
        .map(|h| (1.0 - h) * stock.cell * stock.cell)
        .sum();
    let want = upper * 6.0 + lower * 3.0;
    assert!(near(removed, want, 4.0), "{removed} vs {want}");
    let sim = rig.ok("cam.simulate", json!({"cell": 0.2}));
    assert_eq!(sim["gouges"], 0, "{sim}");
    // on a helix the lower floor's way down starts 0.5 above the upper floor, where the material
    // now is, not above the stock
    let helix = rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "entry": "helix"}),
    );
    let entries = helix["plan"]["facts"]["entries"]
        .as_array()
        .unwrap()
        .clone();
    let last = entries.last().unwrap();
    assert!(near(f(&last["level"]), -8.0, 1e-9), "{entries:?}");
    assert!(near(f(&last["from"]), -4.5, 1e-9), "{entries:?}");
    assert!(near(f(&entries[0]["from"]), 1.5, 1e-9), "{entries:?}");
    // the top face is at the top of the stock when no stock is on top: nothing to cut there
    rig.ok("cam.setup", json!({"stock_top": 0}));
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "down_to_face": true, "faces": [{"near": [5.0, 5.0, 0.0]}]}),
    );
    assert!(e.contains("nothing above it to cut down"), "{e}");
}

#[test]
fn cutting_down_to_a_face_with_a_sketch_says_it_works_on_faces() {
    let mut rig = Rig::new("floorsk");
    rig.block(0.0);
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [10, 10], "corner2": [50, 40]}),
    );
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "down_to_face": true, "depth": 2}),
    );
    assert_eq!(made["plan"]["facts"]["levels"], json!([-2.0]));
    assert!(
        made["plan"]["warnings"]
            .as_array()
            .unwrap()
            .iter()
            .any(|w| w.as_str().unwrap().contains("works on picked faces")),
        "{made}"
    );
}

#[test]
fn an_adaptive_clearing_cuts_down_to_a_floor_and_faces_at_two_heights() {
    let mut rig = Rig::new("adaptive7");
    rig.block(0.0);
    rig.cut([10.0, 10.0], [50.0, 40.0], 4.0);
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "adaptive", "faces": [{"near": [30.0, 25.0, -4.0]}], "down_to_face": true,
               "stepdown": 2, "stepover": 1.5}),
    );
    assert_eq!(
        made["plan"]["facts"]["levels"],
        json!([-2.0, -4.0]),
        "{made}"
    );
    let ms = moves(&mut rig, json!({}));
    let stock = cut_stock(&ms, 0.0, 0.1);
    // inside the floor, 3.2 from its walls, everything is down to -4; nothing outside is cut
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let c = stock.centre(i, j);
            if in_rect(c, [13.2, 13.2, 46.8, 36.8]) {
                assert!(
                    near(stock.at(i, j), -4.0, 1e-6),
                    "{c:?}: {}",
                    stock.at(i, j)
                );
            }
            if !in_rect(c, [9.95, 9.95, 50.05, 40.05]) {
                assert!(stock.at(i, j) >= -1e-9, "{c:?}");
            }
        }
    }
    // a stepped pocket: two heights with regions of their own shapes, each cleared by its own
    // plan; the lower one only inside its 20 x 10
    rig.cut([20.0, 20.0], [40.0, 30.0], 7.0);
    let two = rig.ok(
        "cam.set_operation",
        json!({"operation": "Adaptive 1",
               "faces": [{"near": [12.0, 25.0, -4.0]}, {"near": [30.0, 25.0, -7.0]}]}),
    );
    assert_eq!(
        two["plan"]["facts"]["levels"],
        json!([-2.0, -4.0, -6.0, -7.0]),
        "{two}"
    );
    let ms = moves(&mut rig, json!({}));
    let stock = cut_stock(&ms, 0.0, 0.1);
    for j in 0..stock.ny {
        for i in 0..stock.nx {
            let c = stock.centre(i, j);
            if !in_rect(c, [19.95, 19.95, 40.05, 30.05]) {
                assert!(stock.at(i, j) >= -4.0 - 1e-9, "{c:?}: {}", stock.at(i, j));
            } else if in_rect(c, [23.2, 23.2, 36.8, 26.8]) {
                assert!(
                    near(stock.at(i, j), -7.0, 1e-6),
                    "{c:?}: {}",
                    stock.at(i, j)
                );
            }
        }
    }
}
