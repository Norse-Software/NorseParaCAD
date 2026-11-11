#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining a part, against what can be worked out by hand: the exact offsets (lines stay
//! lines, corners the tool goes round become arcs of the tool's radius), the passes of a pocket,
//! the length round a contour, the pecks of a drilling cycle, the feeds from the cutting data, the
//! volume a simulation removes; and every program read back by a G-code reader written for the
//! tests (`gcode_reader`), its moves compared with the planned path.

mod gcode_reader;

use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use serde_json::{Value, json};
use sf_cam::mill::geom::{self, Seg, area, length, offset, oriented};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

struct Rig {
    r: Rc<CommandRegistry>,
    s: Session,
    dir: std::path::PathBuf,
}

fn scratch(label: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sf-mill-{label}-{}", std::process::id()));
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

    /// A block 60 x 50 x 10 whose top is at z 0 (so a sketch on XY lies on its top), and a
    /// sketch with a 40 x 30 rectangle from (10, 10). The work zero is the XY plane.
    fn block_with_rectangle(&mut self) -> Value {
        self.ok("part.new", json!({}));
        self.ok(
            "feature.add_primitive",
            json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
        );
        let sk = self.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
        self.ok(
            "sketch.add_rectangle",
            json!({"sketch": sk, "corner1": [10, 10], "corner2": [50, 40]}),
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

/// The planned moves of the whole program, in the work coordinates.
fn planned(rig: &mut Rig) -> Vec<Value> {
    rig.ok("cam.toolpath", json!({"detail": "moves"}))["moves"]
        .as_array()
        .unwrap()
        .clone()
}

/// The program read back gives the planned moves: the same ends, the same kind, the same arc
/// centres (within the 0.001 mm the text keeps, or `tol`).
fn same_path(moves: &[Value], read: &gcode_reader::Run, tol: f64) {
    let got: Vec<&gcode_reader::Mv> = read.moves.iter().collect();
    // the reader starts nowhere: the program lifts to the clearance height and goes across to
    // the first place before the plan's first move
    let skip = got.len().saturating_sub(moves.len());
    assert!(got[..skip].iter().all(|m| m.rapid));
    assert!(
        got.len() >= moves.len() && skip <= 2,
        "{} moves read, {} planned",
        got.len(),
        moves.len()
    );
    for (k, (m, g)) in moves.iter().zip(&got[skip..]).enumerate() {
        let to: Vec<f64> = m["to"].as_array().unwrap().iter().map(f).collect();
        for i in 0..3 {
            assert!(
                near(to[i], g.to[i], tol),
                "move {k}: planned {:?}, read {:?}",
                to,
                g.to
            );
        }
        assert_eq!(m["motion"] == "rapid", g.rapid, "move {k} kind");
        match (m.get("centre"), g.arc) {
            (Some(c), Some((gc, ccw))) => {
                assert!(
                    near(f(&c[0]), gc[0], tol) && near(f(&c[1]), gc[1], tol),
                    "move {k} centre"
                );
                assert_eq!(m["ccw"].as_bool().unwrap(), ccw, "move {k} direction");
            }
            (None, None) => {}
            _ => panic!("move {k}: one is an arc, the other is not: {m} {g:?}"),
        }
    }
}

// ------------------------------------------------------------------ the offsets, by hand

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Seg> {
    vec![
        Seg::line([x0, y0], [x1, y0]),
        Seg::line([x1, y0], [x1, y1]),
        Seg::line([x1, y1], [x0, y1]),
        Seg::line([x0, y1], [x0, y0]),
    ]
}

#[test]
fn a_rectangle_offset_inward_keeps_sharp_corners_and_outward_rounds_them_with_the_radius() {
    let r = rect(0.0, 0.0, 40.0, 30.0);
    assert!(near(area(&r), 1200.0, 1e-9));
    // inward by 3: 34 x 24, still four lines
    let inner = offset(&[oriented(&r, true)], 3.0, true);
    assert_eq!(inner.len(), 1);
    assert_eq!(inner[0].len(), 4, "{:?}", inner[0]);
    assert!(inner[0].iter().all(|s| matches!(s, Seg::Line { .. })));
    assert!(near(area(&inner[0]), 34.0 * 24.0, 1e-6));
    assert!(near(length(&inner[0]), 2.0 * (34.0 + 24.0), 1e-6));
    let b = geom::bbox(&inner[0]);
    assert!(
        near(b[0], 3.0, 1e-9)
            && near(b[1], 3.0, 1e-9)
            && near(b[2], 37.0, 1e-9)
            && near(b[3], 27.0, 1e-9)
    );
    // the region is on the left, so the material is on the right: counter-clockwise inside
    assert!(area(&inner[0]) > 0.0);
    // outward by 3 round the outside: four lines and four quarter arcs of radius 3
    let outer = offset(&[oriented(&r, false)], 3.0, false);
    assert_eq!(outer.len(), 1);
    let arcs: Vec<&Seg> = outer[0]
        .iter()
        .filter(|s| matches!(s, Seg::Arc { .. }))
        .collect();
    assert_eq!(arcs.len(), 4);
    for a in arcs {
        let Seg::Arc { r, sweep, c, .. } = a else {
            unreachable!()
        };
        assert!(near(*r, 3.0, 1e-9) && near(sweep.abs(), PI / 2.0, 1e-9));
        // about a corner of the rectangle
        assert!(
            [0.0, 40.0].iter().any(|x| near(c[0], *x, 1e-9))
                && [0.0, 30.0].iter().any(|y| near(c[1], *y, 1e-9))
        );
    }
    assert!(near(length(&outer[0]), 140.0 + TAU * 3.0, 1e-6));
    // area = rectangle + the strips + the quarter circles
    assert!(near(
        area(&outer[0]).abs(),
        1200.0 + 140.0 * 3.0 + PI * 9.0,
        1e-6
    ));
    // clockwise round the outside: the part on the right
    assert!(area(&outer[0]) < 0.0);
}

#[test]
fn every_point_of_an_offset_is_exactly_the_distance_from_the_walls_and_islands_merge() {
    // a 60 x 40 pocket with a round island of radius 5 in the middle
    let outline = oriented(&rect(0.0, 0.0, 60.0, 40.0), true);
    let island = oriented(&[Seg::circle([30.0, 20.0], 5.0)], false);
    let region = vec![outline, island];
    // apart at 3: the walls' loop and the island's (a circle of 8)
    let o = offset(&region, 3.0, true);
    assert_eq!(o.len(), 2, "{o:?}");
    let round = o.iter().find(|l| l.len() == 1).expect("the island's loop");
    assert!(near(length(round), TAU * 8.0, 1e-6));
    // at 12 the island's offset (radius 17) runs into the walls' (16 high): they join; at 14 the
    // island's offset (19) covers what the walls leave (32 x 12, its corners 17.1 from the middle)
    assert!(offset(&region, 14.0, true).is_empty());
    for d in [3.0, 7.5, 9.0, 12.0] {
        let o = offset(&region, d, true);
        assert!(!o.is_empty());
        for l in &o {
            for s in l {
                for t in [0.0, 0.25, 0.5, 0.75] {
                    let p = s.at(t);
                    let dw = geom::distance_to(&region, p);
                    assert!(near(dw, d, 1e-6), "at {d}: {p:?} is {dw} away");
                }
            }
        }
    }
    let merged = offset(&region, 12.0, true);
    assert_eq!(
        merged.len(),
        2,
        "two loops either side of the island: {}",
        merged.len()
    );
    // and a circle shrinks to a circle
    let c = offset(&[vec![Seg::circle([0.0, 0.0], 10.0)]], 3.0, true);
    assert_eq!(c.len(), 1);
    assert!(near(length(&c[0]), TAU * 7.0, 1e-9));
    // a half disc closed by its diameter: pi r^2 / 2
    let half = vec![
        Seg::arc_through([0.0, 0.0], [5.0, 0.0], [-5.0, 0.0], true),
        Seg::line([-5.0, 0.0], [5.0, 0.0]),
    ];
    assert!(near(area(&half), PI * 12.5, 1e-9));
}

// ------------------------------------------------------------------ operations on a part

#[test]
fn a_pocket_of_40_by_30_with_a_6_mm_tool_and_half_a_millimetre_stepover() {
    let mut rig = Rig::new("pocket");
    let sk = rig.block_with_rectangle();
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "tool": 1, "depth": 5, "stepover": 0.5, "finish": false}),
    );
    let facts = &made["plan"]["facts"];
    // the first pass keeps the tool's radius from the walls
    assert!(near(f(&facts["first_offset"]), 3.0, 1e-12));
    // passes at 3, 3.5 ... 14.5: at 15 the 30 mm side is used up
    let n = ((15.0_f64 - 3.0) / 0.5).ceil() as usize;
    assert_eq!(n, 24);
    assert_eq!(facts["passes"], json!([n]));
    // each pass is the rectangle less 2d each way: 2 (40 - 2d + 30 - 2d) = 140 - 8d
    let by_hand: f64 = (0..n).map(|k| 140.0 - 8.0 * (3.0 + 0.5 * k as f64)).sum();
    assert!(near(by_hand, 1680.0, 1e-9));
    assert!(near(f(&facts["loop_length"]), by_hand, 1e-6), "{facts}");
    assert_eq!(facts["levels"], json!([-5.0]));
    // the cut length adds a plunge from the retract height (2) to the floor (-5) for each pass
    let cut = f(&made["plan"]["totals"]["cut_length"]);
    assert!(near(cut, by_hand + n as f64 * 7.0, 1e-6), "{cut}");
    // the time: cut length over the feeds plus rapids over the rapid speed
    let m = rig.ok("cam.machining", json!({}));
    let feed = f(&m["tools"][0]["speeds"]["feed"]);
    let rpm = f(&m["tools"][0]["speeds"]["rpm"]);
    // aluminium: vc 150 m/min, fz 0.03 mm, 2 flutes
    assert!(near(rpm, 1000.0 * 150.0 / (PI * 6.0), 0.1), "{rpm}");
    assert!(near(feed, rpm * 2.0 * 0.03, 0.1), "{feed}");
    let plunge = feed / 3.0;
    let t = &m["operations"][0]["totals"];
    let want = by_hand / feed + n as f64 * 7.0 / plunge + f(&t["rapid_length"]) / 3000.0;
    assert!(
        near(f(&t["minutes"]), want, 1e-3),
        "{} vs {want}",
        t["minutes"]
    );
    // two levels of 2.5 when the stepdown is 3
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "stepdown": 3}),
    );
    let m = rig.ok("cam.machining", json!({}));
    assert_eq!(m["operations"][0]["facts"]["levels"], json!([-3.0, -5.0]));
}

#[test]
fn the_program_read_back_by_a_g_code_reader_is_the_planned_path() {
    let mut rig = Rig::new("readback");
    let sk = rig.block_with_rectangle();
    rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "sketch": sk, "side": "outside", "depth": 4, "stepdown": 2, "lead_in": 2}),
    );
    rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 3, "stepover": 2.4, "leave": 0.3, "lead_in": 1}),
    );
    let moves = planned(&mut rig);
    for dialect in ["generic", "grbl", "mach3", "linuxcnc", "marlin"] {
        let text = rig.ok("cam.post", json!({"dialect": dialect}))["text"]
            .as_str()
            .unwrap()
            .to_owned();
        let read = gcode_reader::run(&text, sf_cam::mill::program::PECK_CLEAR);
        same_path(&moves, &read, 1.5e-3);
        assert!(
            text.contains("G17") && text.contains("G21") && text.contains("G90"),
            "{dialect}"
        );
        assert_eq!(read.wcs, Some(54));
        // the header names the program by its name since 1 Nov 2026
        assert!(text.contains("Made by Norse ParaCAD."), "{dialect}");
        if dialect == "marlin" {
            assert!(!text.contains("M30"), "Marlin deletes a file with M30");
            assert!(text.lines().any(|l| l.starts_with(';')));
            // every cutting move carries its own feed there
            for l in text
                .lines()
                .filter(|l| l.starts_with("G1 ") || l.starts_with("G2 ") || l.starts_with("G3 "))
            {
                assert!(l.contains('F'), "{l}");
            }
        } else {
            assert!(read.ended, "{dialect} ends the program");
        }
        if matches!(dialect, "grbl" | "marlin") {
            assert!(!text.contains("M6"), "{dialect} has no tool changer");
        } else {
            assert!(text.contains("T1 M6"), "{dialect}");
        }
    }
    // the corners round the outside: quarter arcs of radius 3 about the rectangle's corners, so I
    // and J are 3 and 0 in some order from the start of each
    let text = rig.ok("cam.post", json!({}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    let read = gcode_reader::run(&text, sf_cam::mill::program::PECK_CLEAR);
    let corner_arcs: Vec<&gcode_reader::Mv> = read
        .moves
        .iter()
        .filter(|m| {
            m.arc.is_some_and(|(c, _)| {
                [10.0, 50.0].iter().any(|x| near(c[0], *x, 1e-3))
                    && [10.0, 40.0].iter().any(|y| near(c[1], *y, 1e-3))
            })
        })
        .collect();
    assert_eq!(
        corner_arcs.len(),
        4 * 2,
        "four corners on each of two levels"
    );
    for m in &corner_arcs {
        let (c, ccw) = m.arc.unwrap();
        let (i, j) = (c[0] - m.from[0], c[1] - m.from[1]);
        assert!(near(i.hypot(j), 3.0, 1e-3), "{i} {j}");
        assert!(near(i.abs().min(j.abs()), 0.0, 1e-3));
        // climb milling outside: clockwise round the part (G2)
        assert!(!ccw);
    }
    // one level round the outside is 140 + 2 pi 3 long
    let level: f64 = read
        .moves
        .iter()
        .filter(|m| !m.rapid && near(m.from[2], -2.0, 1e-6) && near(m.to[2], -2.0, 1e-6))
        .filter(|m| {
            // on the contour, not the lead arcs: both ends 3 from the rectangle, and an arc about
            // one of its corners
            let off = |p: [f64; 3]| {
                let dx = (10.0 - p[0]).max(p[0] - 50.0).max(0.0);
                let dy = (10.0 - p[1]).max(p[1] - 40.0).max(0.0);
                dx.hypot(dy)
            };
            let corner = m.arc.is_none_or(|(c, _)| {
                [10.0, 50.0].iter().any(|x| near(c[0], *x, 1e-3))
                    && [10.0, 40.0].iter().any(|y| near(c[1], *y, 1e-3))
            });
            near(off(m.from), 3.0, 1e-3) && near(off(m.to), 3.0, 1e-3) && corner
        })
        .map(gcode_reader::length)
        .sum();
    assert!(near(level, 140.0 + TAU * 3.0, 0.05), "{level}");
    // inches: the same path, every number divided by 25.4
    let inch = rig.ok("cam.post", json!({"units": "inch"}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(inch.contains("G20"));
    let read = gcode_reader::run(&inch, sf_cam::mill::program::PECK_CLEAR);
    assert!(read.inch);
    same_path(&moves, &read, 3e-3);
    // line numbers: N10, N20 ...
    let numbered = rig.ok("cam.post", json!({"line_numbers": true}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    let ns: Vec<u32> = numbered
        .lines()
        .filter_map(|l| l.strip_prefix('N')?.split(' ').next()?.parse().ok())
        .collect();
    assert!(ns.len() > 20);
    assert!(ns.windows(2).all(|w| w[1] == w[0] + 10) && ns[0] == 10);
    // arcs off: short lines only, still the same length round
    let lines = rig.ok("cam.post", json!({"arcs": false}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!lines.contains("G2 ") && !lines.contains("G3 "));
}

#[test]
fn a_peck_drilling_cycle_goes_down_in_pecks_and_the_dialects_without_cycles_write_it_out() {
    let mut rig = Rig::new("drill");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 20, "origin": [0, 0, -20]}),
    );
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    for c in [[20, 20], [40, 30]] {
        rig.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": c, "radius": 2.5}),
        );
    }
    rig.ok("cam.setup", json!({"origin": "plane:XY", "retract": 2}));
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "5 mm drill", "number": 3}),
    );
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "drill", "sketch": sk, "tool": 3, "depth": 10, "cycle": "peck", "peck": 3}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["holes"], json!(2));
    // from R (2 above the top) to -10 is 12 mm: four pecks of 3
    assert_eq!(facts["pecks"], json!(4));
    assert!(near(f(&facts["r_plane"]), 2.0, 1e-12) && near(f(&facts["bottom"]), -10.0, 1e-12));
    // nearest first from the zero
    assert_eq!(facts["order"], json!([[20.0, 20.0], [40.0, 30.0]]));
    let text = rig.ok("cam.post", json!({}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(text.contains("G99 G83 X20 Y20 Z-10 R2 Q3"), "{text}");
    assert!(text.contains("G80"));
    let read = gcode_reader::run(&text, sf_cam::mill::program::PECK_CLEAR);
    for hole in [[20.0, 20.0], [40.0, 30.0]] {
        let bottoms: Vec<f64> = read
            .moves
            .iter()
            .filter(|m| !m.rapid && near(m.to[0], hole[0], 1e-9) && near(m.to[1], hole[1], 1e-9))
            .map(|m| m.to[2])
            .collect();
        assert_eq!(bottoms, vec![-1.0, -4.0, -7.0, -10.0]);
        // peck count x peck = the depth drilled from R
        assert!(near(bottoms.len() as f64 * 3.0, 2.0 - -10.0, 1e-12));
    }
    let moves = planned(&mut rig);
    same_path(&moves, &read, 1e-3);
    // GRBL has no canned cycles: the same moves as G0 and G1
    let grbl = rig.ok("cam.post", json!({"dialect": "grbl"}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!grbl.contains("G83") && !grbl.contains("G81"));
    same_path(&moves, &gcode_reader::run(&grbl, 0.0), 1e-3);
    // and a plain drilling cycle
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Drilling 1", "cycle": "drill"}),
    );
    let text = rig.ok("cam.post", json!({}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(text.contains("G99 G81 X20 Y20 Z-10 R2"), "{text}");
}

#[test]
fn facing_rows_tabs_and_tracing_follow_their_formulas() {
    let mut rig = Rig::new("face");
    let sk = rig.block_with_rectangle();
    rig.ok("cam.setup", json!({"stock_top": 1.5}));
    // the stock is 64 x 54 (2 each side) and 1.5 above the part: face it down to the part
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "face", "tool": 1, "stepover": 4.2, "stepdown": 1}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["rows"], json!(((54.0_f64 / 4.2).ceil() as usize) + 1));
    assert_eq!(facts["levels"], json!([0.5, 0.0]));
    // a contour outside with three tabs of 4: each lifts the tool over 4 + 6 mm
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "contour", "sketch": sk, "depth": 4, "stepdown": 2, "tabs": 3, "tab_width": 4, "tab_height": 1}),
    );
    let facts = &made["plan"]["facts"];
    assert!(near(f(&facts["tab_top"]), -3.0, 1e-12));
    // only the level at -4 is under the top of the tabs (-3)
    assert!(
        near(f(&facts["tab_length"]), 3.0 * (4.0 + 6.0), 1e-6),
        "{facts}"
    );
    let moves = planned(&mut rig);
    let lifted = moves
        .iter()
        .filter(|m| {
            m["motion"] == "feed"
                && near(f(&m["from"][2]), -3.0, 1e-9)
                && near(f(&m["to"][2]), -3.0, 1e-9)
        })
        .count();
    assert!(lifted >= 3, "{lifted}");
    // tracing follows the lines with the tool's centre: 140 per level
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "sketch": sk, "depth": 1}),
    );
    assert!(near(f(&made["plan"]["facts"]["loop_length"]), 140.0, 1e-9));
    // too many tabs
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "contour", "sketch": sk, "depth": 4, "tabs": 20, "tab_width": 4}),
    );
    assert!(e.contains("tabs of 4 mm do not fit"), "{e}");
}

#[test]
fn plain_english_errors_for_what_cannot_be_machined() {
    let mut rig = Rig::new("errors");
    let sk = rig.block_with_rectangle();
    // a tool too big for the pocket
    rig.ok(
        "cam.add_tool",
        json!({"tool": {"kind": "flat", "diameter": 32, "name": "big"}, "number": 9}),
    );
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "tool": 9, "depth": 2}),
    );
    assert!(e.contains("does not fit in the pocket"), "{e}");
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "tool": 1, "depth": 2}),
    );
    assert!(e.contains("needs a sketch"), "{e}");
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "tool": 4, "depth": 2}),
    );
    assert!(e.contains("no tool T4"), "{e}");
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 2, "stepover": 7}),
    );
    assert!(e.contains("wider than the 6 mm tool"), "{e}");
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "milling", "sketch": sk}),
    );
    assert!(e.contains("not an operation"), "{e}");
    let e = rig.err("cam.add_operation", json!({"kind": "pocket", "sketch": sk}));
    assert!(e.contains("give a depth"), "{e}");
    let e = rig.err("cam.post", json!({"dialect": "fanuc"}));
    assert!(e.contains("not a dialect"), "{e}");
    let e = rig.err("cam.setup", json!({"wcs": 60}));
    assert!(e.contains("not a work offset"), "{e}");
    let e = rig.err("cam.setup", json!({"origin": "ucs:Nowhere"}));
    assert!(e.contains("work zero"), "{e}");
    let e = rig.err("cam.post", json!({}));
    assert!(e.contains("nothing to machine"), "{e}");
    let e = rig.err(
        "cam.add_tool",
        json!({"tool": {"kind": "saw", "diameter": 3}}),
    );
    assert!(e.contains("not a kind of tool"), "{e}");
    // a sketch standing upright is not 2.5D
    let side = rig.ok("sketch.new", json!({"plane": "XZ"}))["sketch"].clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": side, "center": [5, -5], "radius": 2}),
    );
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "drill", "sketch": side, "depth": 2}),
    );
    assert!(e.contains("not parallel to the XY plane"), "{e}");
    // a tool an operation uses stays
    rig.ok(
        "cam.add_operation",
        json!({"kind": "trace", "sketch": sk, "depth": 1}),
    );
    let e = rig.err("cam.remove_tool", json!({"number": 1}));
    assert!(e.contains("is used by Trace 1"), "{e}");
}

#[test]
fn undo_redo_save_and_open_carry_the_machining() {
    let mut rig = Rig::new("undo");
    let sk = rig.block_with_rectangle();
    rig.ok("cam.setup", json!({"wcs": 55}));
    rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 2}),
    );
    assert_eq!(
        rig.ok("cam.machining", json!({}))["operations"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    rig.ok("session.undo", json!({}));
    assert_eq!(
        rig.ok("cam.machining", json!({}))["operations"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    rig.ok("session.redo", json!({}));
    let m = rig.ok("cam.machining", json!({}));
    assert_eq!(m["operations"][0]["name"], "Pocket 1");
    assert_eq!(m["setup"]["wcs"], 55);
    let doc = m["doc"].as_str().unwrap().to_owned();
    rig.ok(
        "document.save",
        json!({"doc": doc, "path": "milled.sforge"}),
    );
    rig.ok("document.close", json!({"doc": doc}));
    let back = rig.ok("document.open", json!({"path": "milled.sforge"}))["doc"].clone();
    let m = rig.ok("cam.machining", json!({"doc": back}));
    assert_eq!(m["operations"][0]["name"], "Pocket 1");
    assert_eq!(m["operations"][0]["status"], "ok");
    assert_eq!(m["tools"][0]["number"], 1);
    let text = rig.ok("cam.post", json!({"doc": back}))["text"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(text.contains("G55"));
    // and the file is written in the project folder, saying it is untried
    let out = rig.ok("cam.export_gcode", json!({"doc": back, "path": "milled"}));
    let path = out["path"].as_str().unwrap();
    assert!(path.ends_with("milled.nc"));
    let written = std::fs::read_to_string(path).unwrap();
    assert!(written.contains("Not tried on a machine"));
    assert_eq!(
        rig.run("cam.export_gcode", json!({"doc": back, "path": "milled"}))["error"]["code"],
        "file_exists"
    );
    assert!(rig.dir.join("milled.nc").exists());
}

#[test]
fn the_simulation_removes_the_pocket_and_finds_gouges_and_the_holder() {
    let mut rig = Rig::new("sim");
    let sk = rig.block_with_rectangle();
    // the part has the pocket in it: 40 x 30, 5 deep
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 5, "operation": "cut", "reversed": true}),
    );
    rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 5, "stepover": 2.4}),
    );
    let sim = rig.ok("cam.simulate", json!({"cell": 0.1, "image": true}));
    // the tool cannot reach into the corners: (4 - pi) r^2 stays there
    let want = (1200.0 - (4.0 - PI) * 9.0) * 5.0;
    let got = f(&sim["removed_volume"]);
    assert!((got - want).abs() / want < 0.01, "{got} vs {want}");
    assert_eq!(sim["gouges"], 0, "{sim}");
    assert_eq!(sim["holder_collisions"], 0);
    assert_eq!(sim["rapid_collisions"], 0);
    assert_eq!(sim["ok"], true);
    assert!(near(f(&sim["lowest"]), -5.0, 1e-9));
    let img = &sim["image"];
    assert_eq!(
        img["shades"].as_array().unwrap().len(),
        (f(&img["width"]) * f(&img["height"])) as usize
    );
    // a millimetre too deep cuts into the floor of the part
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "depth": 6}),
    );
    let sim = rig.ok("cam.simulate", json!({"cell": 0.25}));
    assert!(f(&sim["gouges"]) > 100.0);
    assert!(near(f(&sim["worst_gouge"]), 1.0, 1e-6));
    assert_eq!(sim["ok"], false);
    // a tool standing only 3 mm out of its holder cannot go 5 deep
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "depth": 5}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"tool": {"kind": "flat", "diameter": 6, "stickout": 3, "holder_diameter": 16, "flute_length": 3}, "number": 1}),
    );
    let sim = rig.ok("cam.simulate", json!({"cell": 0.25}));
    assert!(f(&sim["holder_collisions"]) > 0.0, "{sim}");
}

#[test]
fn the_tool_library_is_the_starters_and_the_persons_own_file() {
    let mut rig = Rig::new("library");
    let lib = rig.dir.join("own").join("tools.json");
    let l = lib.to_str().unwrap();
    let list = rig.ok("cam.tool_library", json!({"library": l}));
    let names: Vec<&str> = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for k in ["flat", "ball", "drill", "chamfer"] {
        assert!(
            list["tools"]
                .as_array()
                .unwrap()
                .iter()
                .any(|t| t["kind"] == k),
            "{k}"
        );
    }
    assert!(names.contains(&"6 mm flat end mill"));
    rig.block_with_rectangle();
    rig.ok(
        "cam.add_tool",
        json!({"tool": {"name": "8 mm three flute", "kind": "flat", "diameter": 8, "flutes": 3}, "number": 2}),
    );
    rig.ok("cam.save_tool", json!({"number": 2, "library": l}));
    let list = rig.ok("cam.tool_library", json!({"library": l}));
    let own = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "8 mm three flute")
        .unwrap()
        .clone();
    assert_eq!(own["flutes"], 3);
    // its speeds in aluminium: n = 1000 x 150 / (pi 8), F = n x 3 x 0.03
    let n = 1000.0 * 150.0 / (PI * 8.0);
    assert!(near(f(&own["speeds"]["rpm"]), n, 0.1));
    assert!(near(f(&own["speeds"]["feed"]), n * 3.0 * 0.03, 0.1));
    // in steel: vc 60, fz 0.02
    rig.ok("cam.setup", json!({"material": "Steel"}));
    let m = rig.ok("cam.machining", json!({}));
    let t2 = m["tools"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["number"] == 2)
        .unwrap()
        .clone();
    let n = 1000.0 * 60.0 / (PI * 8.0);
    assert!(near(f(&t2["speeds"]["rpm"]), n, 0.1));
    assert!(near(f(&t2["speeds"]["feed"]), n * 3.0 * 0.02, 0.1));
    // the file is JSON a person can edit
    let text = std::fs::read_to_string(&lib).unwrap();
    assert!(serde_json::from_str::<Value>(&text).unwrap()["tools"].is_array());
}

#[test]
fn the_work_zero_follows_the_setup() {
    let mut rig = Rig::new("wcs");
    rig.block_with_rectangle();
    // the stock corner: 2 beyond the part at the sides, 1 above
    let m = rig.ok("cam.setup", json!({"origin": "stock", "stock_top": 1}));
    assert_eq!(m["frame"]["origin"], json!([-2.0, -2.0, 1.0]));
    assert_eq!(m["stock"]["min"], json!([0.0, 0.0, -11.0]));
    assert_eq!(m["stock"]["max"], json!([64.0, 54.0, 0.0]));
    assert!(near(f(&m["part_top"]), -1.0, 1e-9));
    let m = rig.ok("cam.setup", json!({"origin": "stock_centre"}));
    assert_eq!(m["frame"]["origin"], json!([30.0, 25.0, 1.0]));
}

#[test]
fn a_parallel_pass_over_a_flat_top_stays_on_it_and_over_a_step_drops_to_it() {
    let mut rig = Rig::new("parallel");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 10, "c": 10, "origin": [0, 0, -10]}),
    );
    // a step: the right half 4 lower
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 4, "origin": [10, 0, -4], "operation": "cut"}),
    );
    rig.ok(
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 0}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm ball end mill", "number": 4}),
    );
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "parallel", "tool": 4, "stepover": 2, "resolution": 0.25}),
    );
    assert!(
        near(f(&made["plan"]["facts"]["lowest"]), -4.0, 0.05),
        "{}",
        made["plan"]
    );
    let moves = planned(&mut rig);
    for m in moves.iter().filter(|m| m["motion"] == "feed") {
        let p = &m["to"];
        let (x, z) = (f(&p[0]), f(&p[2]));
        // never below the surface under the tip; on the high side flat on top (the height map's
        // cells are 0.25 mm: a ball of radius 3 over a cell's corner sits r - sqrt(r^2 - 0.177^2)
        // = 0.005 mm low at most)
        let floor = if x < 10.0 { 0.0 } else { -4.0 };
        assert!(z >= floor - 0.006, "{p}");
        if x < 10.0 - 3.0 - 0.3 && f(&p[1]) > 0.0 {
            assert!(near(z, 0.0, 0.006), "{p}");
        }
    }
    let sim = rig.ok("cam.simulate", json!({"cell": 0.25}));
    assert_eq!(sim["gouges"], 0, "{sim}");
}

#[test]
fn a_circle_inside_the_outline_is_an_island_the_pocket_goes_round() {
    let mut rig = Rig::new("island");
    let sk = rig.block_with_rectangle();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [30, 25], "radius": 5}),
    );
    let made = rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 2, "stepover": 1, "finish": false}),
    );
    assert_eq!(
        made["plan"]["facts"]["islands"],
        json!(1),
        "{}",
        made["plan"]
    );
    // the tool's centre keeps its radius (3) from the island everywhere it cuts
    let moves = planned(&mut rig);
    let mut nearest = f64::MAX;
    for m in moves.iter().filter(|m| m["motion"] == "feed") {
        let p = &m["to"];
        nearest = nearest.min((f(&p[0]) - 30.0).hypot(f(&p[1]) - 25.0));
    }
    assert!(nearest >= 8.0 - 1e-6, "{nearest}");
    // and comes right up to it: the first ring round the island is a circle of 5 + 3
    assert!(near(nearest, 8.0, 1e-6), "{nearest}");
}

#[test]
fn a_cut_that_starts_below_the_top_of_the_part_says_so_with_the_numbers() {
    let mut rig = Rig::new("startplane");
    // the sketch lies on XY at z 0; a second block takes the part's top to z 10
    let sk = rig.block_with_rectangle();
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, 0]}),
    );
    let r = rig.run(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 5}),
    );
    let want = "The sketch plane is 10 mm below the top of the part; the pocket will cut from z=0 to z=-5. Sketch on the top face, or set the start height.";
    assert_eq!(r["result"]["plan"]["warnings"], json!([want]), "{r}");
    assert_eq!(r["warnings"], json!([want]), "{r}");
    // a contour says the same with its own noun
    let r = rig.run(
        "cam.add_operation",
        json!({"kind": "contour", "sketch": sk, "depth": 3, "side": "outside"}),
    );
    assert_eq!(
        r["result"]["plan"]["warnings"][0],
        json!(
            "The sketch plane is 10 mm below the top of the part; the contour will cut from z=0 to z=-3. Sketch on the top face, or set the start height."
        )
    );
    // a start height at the top of the part: nothing to say, and the cut starts there
    let r = rig.run(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 4, "top": 10}),
    );
    assert_eq!(r["result"]["plan"]["warnings"], json!([]), "{r}");
    assert_eq!(r["result"]["plan"]["facts"]["top"], json!(10.0));
}

#[test]
fn a_pocket_the_part_model_lacks_is_told_apart_from_a_cut_too_deep() {
    let mut rig = Rig::new("lacks");
    // a plate 60 x 40 x 10 with its top at z 0 and a 40 x 30 pocket 6 deep to cut in it
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 40, "c": 10, "origin": [0, 0, -10]}),
    );
    let sk = rig.ok("sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    rig.ok(
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [10, 5], "corner2": [50, 35]}),
    );
    rig.ok(
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0, "stock_side": 2}),
    );
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    rig.ok(
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": sk, "depth": 6, "stepover": 2.4}),
    );
    let want = (1200.0 - (4.0 - PI) * 9.0) * 6.0;
    let r = rig.run("cam.simulate", json!({"cell": 0.1}));
    let sim = &r["result"];
    assert!(
        (f(&sim["gouge_volume"]) - want).abs() / want < 0.01,
        "{sim}"
    );
    assert!(
        (f(&sim["cut_below_top"]) - want).abs() / want < 0.01,
        "{sim}"
    );
    assert_eq!(sim["model_lacks_cuts"], true);
    assert_eq!(
        r["warnings"][0],
        "The part model does not contain these cuts; compare with a part that has them"
    );
    // a model with the pocket 4 deep: the program is 2 mm too deep, a real gouge
    rig.ok(
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4, "operation": "cut", "reversed": true}),
    );
    let r = rig.run("cam.simulate", json!({"cell": 0.1}));
    let sim = &r["result"];
    assert_eq!(sim["model_lacks_cuts"], false, "{sim}");
    assert!(near(f(&sim["worst_gouge"]), 2.0, 1e-6));
    assert!(
        r["warnings"][0]
            .as_str()
            .unwrap()
            .starts_with("The tool cuts into the part")
    );
    // and a program only 4 deep, as the model: nothing to say
    rig.ok(
        "cam.set_operation",
        json!({"operation": "Pocket 1", "depth": 4}),
    );
    let sim = rig.ok("cam.simulate", json!({"cell": 0.1}));
    assert_eq!(sim["gouges"], 0);
    assert_eq!(sim["model_lacks_cuts"], false);
}

#[test]
fn a_refused_sketch_says_how_far_it_is_tilted_and_a_level_one_at_any_height_is_taken() {
    let mut rig = Rig::new("tilt");
    rig.block_with_rectangle();
    rig.ok(
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    // a work plane turned 30 degrees about X, and one 25 mm above XY
    rig.ok(
        "feature.add_workplane",
        json!({"name": "Leaning", "kind": "angle", "base": "XY", "angle": 30, "about_axis": "X"}),
    );
    rig.ok(
        "feature.add_workplane",
        json!({"name": "High", "base": "XY", "offset": 25}),
    );
    for (plane, words) in [
        ("Leaning", "tilted 30° from it"),
        ("XZ", "tilted 90° from it (normal 0, -1, 0)"),
    ] {
        let sk = rig.ok("sketch.new", json!({"plane": plane}))["sketch"].clone();
        rig.ok(
            "sketch.add_circle",
            json!({"sketch": sk, "center": [20, 20], "radius": 2}),
        );
        let e = rig.err(
            "cam.add_operation",
            json!({"kind": "drill", "sketch": sk, "depth": 2}),
        );
        assert!(e.contains("not parallel to the XY plane"), "{e}");
        assert!(e.contains(words), "{plane}: {e}");
    }
    // parallel to XY but 25 mm up: taken (it is a question of the start height, not refused)
    let high = rig.ok("sketch.new", json!({"plane": "High"}))["sketch"].clone();
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": high, "center": [20, 20], "radius": 2}),
    );
    rig.ok(
        "cam.add_operation",
        json!({"kind": "drill", "sketch": high, "depth": 2}),
    );
}
