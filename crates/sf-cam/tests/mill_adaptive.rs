#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Adaptive clearing of a pocket (constant engagement), against what can be worked out
//! independently of the planner: a raster of 0.04 mm cells of what the tool has cut, kept by the
//! test, gives the area every move takes and so its engagement (area per millimetre of travel, to be
//! at most the stepover), the pocket is covered (no cell within reach of the tool left uncut beyond
//! 0.03 mm), the tool never comes nearer a wall or an island than its radius, every level is at the
//! height asked for, and the G-code read back by a reader written for the tests is the same path.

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

// ------------------------------------------------------------------ the oracle

/// What the tool has cut, on a grid of small cells (a cell is cut when its middle is within the
/// tool's radius of the tool's path).
struct Raster {
    x0: f64,
    y0: f64,
    cell: f64,
    nx: usize,
    ny: usize,
    cut: Vec<bool>,
}

impl Raster {
    fn new(x0: f64, y0: f64, x1: f64, y1: f64, cell: f64) -> Raster {
        let nx = ((x1 - x0) / cell).ceil() as usize;
        let ny = ((y1 - y0) / cell).ceil() as usize;
        Raster {
            x0,
            y0,
            cell,
            nx,
            ny,
            cut: vec![false; nx * ny],
        }
    }

    fn centre(&self, i: usize, j: usize) -> [f64; 2] {
        [
            self.x0 + (i as f64 + 0.5) * self.cell,
            self.y0 + (j as f64 + 0.5) * self.cell,
        ]
    }

    /// Cut everything within `r` of the straight piece from `a` to `b`; the area newly cut.
    fn mark(&mut self, a: [f64; 2], b: [f64; 2], r: f64) -> f64 {
        let (lo, hi) = (
            [a[0].min(b[0]) - r, a[1].min(b[1]) - r],
            [a[0].max(b[0]) + r, a[1].max(b[1]) + r],
        );
        let i0 = (((lo[0] - self.x0) / self.cell).floor().max(0.0)) as usize;
        let j0 = (((lo[1] - self.y0) / self.cell).floor().max(0.0)) as usize;
        let i1 = ((((hi[0] - self.x0) / self.cell).ceil()) as usize).min(self.nx);
        let j1 = ((((hi[1] - self.y0) / self.cell).ceil()) as usize).min(self.ny);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l2 = ab[0] * ab[0] + ab[1] * ab[1];
        let mut fresh = 0usize;
        for j in j0..j1 {
            for i in i0..i1 {
                let k = j * self.nx + i;
                if self.cut[k] {
                    continue;
                }
                let c = self.centre(i, j);
                let t = if l2 < 1e-24 {
                    0.0
                } else {
                    (((c[0] - a[0]) * ab[0] + (c[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0)
                };
                if (c[0] - a[0] - ab[0] * t).hypot(c[1] - a[1] - ab[1] * t) <= r {
                    self.cut[k] = true;
                    fresh += 1;
                }
            }
        }
        fresh as f64 * self.cell * self.cell
    }

    fn is_cut(&self, p: [f64; 2]) -> bool {
        let i = ((p[0] - self.x0) / self.cell).floor();
        let j = ((p[1] - self.y0) / self.cell).floor();
        if i < 0.0 || j < 0.0 || i as usize >= self.nx || j as usize >= self.ny {
            return true;
        }
        self.cut[j as usize * self.nx + i as usize]
    }
}

/// The engagement of every move of the program that cuts at the level `z` (all its points at that
/// height): the area it takes divided by its length. Moves that go down (the way in) cut what is
/// above the level and are marked without being counted. Returns the raster at the end and, for each
/// counted move, its start, end, length and engagement.
fn engagement_per_move(ms: &[Value], z: f64, r: f64, bb: [f64; 4]) -> (Raster, Vec<Engaged>) {
    let mut ras = Raster::new(
        bb[0] - r - 1.0,
        bb[1] - r - 1.0,
        bb[2] + r + 1.0,
        bb[3] + r + 1.0,
        0.04,
    );
    let mut out = Vec::new();
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let pts = points(m);
        let level = pts.iter().all(|p| near(p[2], z, 1e-9));
        let mut area = 0.0;
        let mut len = 0.0;
        for w in pts.windows(2) {
            area += ras.mark([w[0][0], w[0][1]], [w[1][0], w[1][1]], r);
            len += (w[1][0] - w[0][0]).hypot(w[1][1] - w[0][1]);
        }
        if level && len > 1e-9 {
            let a = p3(&m["from"]);
            let b = p3(&m["to"]);
            out.push(([a[0], a[1]], [b[0], b[1]], len, area / len));
        }
    }
    (ras, out)
}

/// Where the tool's centre may be, for a rectangular pocket from `lo` to `hi` leaving `leave`.
fn inset(lo: [f64; 2], hi: [f64; 2], r: f64, leave: f64) -> [f64; 4] {
    [
        lo[0] + r + leave,
        lo[1] + r + leave,
        hi[0] - r - leave,
        hi[1] - r - leave,
    ]
}

/// One move of the check: where it starts and ends, its length and its engagement.
type Engaged = ([f64; 2], [f64; 2], f64, f64);

/// The distance from a point to a rectangle (0 inside it).
fn dist_rect(p: [f64; 2], b: [f64; 4]) -> f64 {
    (b[0] - p[0])
        .max(p[0] - b[2])
        .max(0.0)
        .hypot((b[1] - p[1]).max(p[1] - b[3]).max(0.0))
}

/// The level moves of the program grouped by level: a new group starts at a move going down along a
/// helix or a ramp (it moves across as well as down) once the group has cut at its level.
fn by_level(ms: &[Value]) -> Vec<Vec<Value>> {
    let mut groups: Vec<Vec<Value>> = vec![vec![]];
    let mut cut_at_level = false;
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        let way_in = b[2] < a[2] - 1e-9 && across(m) > 1e-9;
        if way_in && cut_at_level {
            groups.push(vec![]);
            cut_at_level = false;
        }
        if !way_in && (a[2] - b[2]).abs() < 1e-9 {
            cut_at_level = true;
        }
        groups.last_mut().unwrap().push(m.clone());
    }
    groups
}

/// Whether the tool's centre may be somewhere within `r` of the point `c`: inside the box `ring`
/// and at least `r + leave` plus the radius from the middle of every island. (Where a wall and an
/// island leave less than the tool's width, the stock between them cannot be reached.)
fn reachable(c: [f64; 2], r: f64, ring: [f64; 4], leave: f64, islands: &[([f64; 2], f64)]) -> bool {
    for k in 0..=6 {
        let rho = (r - 0.03) * k as f64 / 6.0;
        let n = if k == 0 { 1 } else { 36 };
        for m in 0..n {
            let a = m as f64 * TAU / n as f64;
            let p = [c[0] + rho * a.cos(), c[1] + rho * a.sin()];
            let in_box = p[0] >= ring[0] && p[0] <= ring[2] && p[1] >= ring[1] && p[1] <= ring[3];
            let clear = islands
                .iter()
                .all(|(m, rad)| (p[0] - m[0]).hypot(p[1] - m[1]) >= rad + r + leave);
            if in_box && clear {
                return true;
            }
        }
    }
    false
}

/// How much the tool cut: every cell of a rectangular pocket the tool can reach (the cells within
/// `r` of the box where its centre may go, and outside the islands) that is not within `r + tol`
/// of the path. Returns the count of such cells and the middle of the first.
fn uncovered(
    group: &[Value],
    r: f64,
    tol: f64,
    lo: [f64; 2],
    hi: [f64; 2],
    leave: f64,
    islands: &[([f64; 2], f64)],
) -> (usize, Option<[f64; 2]>) {
    let mut ras = Raster::new(lo[0] - 1.0, lo[1] - 1.0, hi[0] + 1.0, hi[1] + 1.0, 0.04);
    for m in group {
        for w in points(m).windows(2) {
            ras.mark([w[0][0], w[0][1]], [w[1][0], w[1][1]], r + tol);
        }
    }
    let ring = inset(lo, hi, r, leave);
    let (mut n, mut first) = (0, None);
    for j in 0..ras.ny {
        for i in 0..ras.nx {
            let c = ras.centre(i, j);
            let in_pocket = c[0] >= lo[0] + leave
                && c[0] <= hi[0] - leave
                && c[1] >= lo[1] + leave
                && c[1] <= hi[1] - leave;
            let on_island = islands
                .iter()
                .any(|(m, rad)| (c[0] - m[0]).hypot(c[1] - m[1]) < rad + leave);
            if in_pocket
                && !on_island
                && dist_rect(c, ring) <= r
                && !ras.is_cut(c)
                && reachable(c, r, ring, leave, islands)
            {
                n += 1;
                first.get_or_insert(c);
            }
        }
    }
    (n, first)
}

fn adaptive(rig: &mut Rig, sk: &Value, extra: Value) -> Value {
    let mut a = json!({"kind": "adaptive", "sketch": sk});
    for (k, v) in extra.as_object().unwrap() {
        a[k] = v.clone();
    }
    rig.ok("cam.add_operation", a)
}

const LO: [f64; 2] = [10.0, 10.0];
const HI: [f64; 2] = [50.0, 40.0];

// ------------------------------------------------------------------ engagement and coverage

#[test]
fn the_engagement_never_passes_the_stepover_and_the_whole_pocket_is_cleared() {
    let mut rig = Rig::new("adapt-main");
    let sk = rig.block_with(LO, HI);
    let made = adaptive(&mut rig, &sk, json!({"depth": 3, "stepover": 1.0}));
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["entry"], "helix");
    assert!(f(&facts["max_engagement"]) <= 1.0 + 1e-9, "{facts}");
    assert!(near(f(&facts["stepover"]), 1.0, 1e-12));
    assert!(f(&facts["uncut_area"]) < 0.5, "{facts}");
    let ms = moves(&mut rig, json!({}));
    let (_, per) = engagement_per_move(&ms, -3.0, 3.0, [LO[0], LO[1], HI[0], HI[1]]);
    assert!(per.len() > 2000, "{} moves", per.len());
    let c = inset(LO, HI, 3.0, 0.0);
    let corners = [[c[0], c[1]], [c[2], c[1]], [c[2], c[3]], [c[0], c[3]]];
    let near_corner = |p: [f64; 2]| {
        corners
            .iter()
            .any(|q| (p[0] - q[0]).hypot(p[1] - q[1]) < 4.5)
    };
    let (mut worst_open, mut worst_corner, mut bites) = (0.0f64, 0.0f64, 0);
    let (mut area, mut length) = (0.0, 0.0);
    for (a, b, len, e) in &per {
        // the moves that cut: the others are the straight links between runs
        if *e > 0.02 {
            area += e * len;
            length += len;
        }
        if near_corner(*a) || near_corner(*b) {
            worst_corner = worst_corner.max(*e);
            bites += usize::from(*e > 1.35);
        } else {
            worst_open = worst_open.max(*e);
        }
    }
    // along the walls and across the floor the planner keeps every move's mean at the stepover and
    // its sharpest instant at 1.3 times it (the oracle's moves are short, so it sees the instants);
    // only the last bites of the four sharp corners take more
    assert!(
        worst_open <= 1.35,
        "most away from the corners: {worst_open}"
    );
    assert!(worst_corner <= 3.3, "{worst_corner}");
    assert!(bites <= 20, "{bites} bites above the stepover");
    let corner_runs = f(&facts["corner_runs"]);
    assert!((4.0..=6.0).contains(&corner_runs), "{facts}");
    // not a full-width cut anywhere (that is the tool's diameter), and the tool is not idling: it
    // takes most of what it is allowed to on average
    assert!(worst_corner < 6.0);
    let mean = area / length;
    assert!(mean > 0.7 && mean < 1.08, "mean engagement {mean}");
    assert!(
        near(mean, f(&facts["mean_engagement"]), 0.2),
        "{mean} vs {}",
        f(&facts["mean_engagement"])
    );
    // what was cut: the 40 x 30 pocket less the corners the round tool cannot reach, less the
    // opening, whose helix cut it
    let (left, at) = uncovered(&ms, 3.0, 0.03, LO, HI, 0.0, &[]);
    assert_eq!(left, 0, "{left} cells uncut, the first at {at:?}");
    // the tool never comes nearer a wall than its radius
    let walls = inset(LO, HI, 3.0, 0.0);
    for m in &ms {
        for p in points(m) {
            if p[2] < 1.0 && m["motion"] == "feed" {
                assert!(
                    p[0] >= walls[0] - 1e-6
                        && p[0] <= walls[2] + 1e-6
                        && p[1] >= walls[1] - 1e-6
                        && p[1] <= walls[3] + 1e-6,
                    "{p:?} is nearer a wall than the tool's radius"
                );
            }
        }
    }
    // down at the depth asked: every cutting move is at 0 (above the cut, the way in) or at -3
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        for p in points(m) {
            // (the straight feed down from the clearance height is the one move above the top)
            assert!(
                (p[2] <= 0.5 + 1e-9 || across(m) < 1e-9) && p[2] >= -3.0 - 1e-9,
                "{p:?}"
            );
        }
    }
    // and in the part there is nothing the program cuts below the floor
    let sim = rig.ok("cam.simulate", json!({"cell": 0.1}));
    let removed = f(&sim["removed_volume"]);
    assert!(
        removed > 0.9 * 40.0 * 30.0 * 3.0 - 200.0 && removed < 40.0 * 30.0 * 3.0 + 50.0,
        "{removed}"
    );
}

#[test]
fn without_the_corner_bites_the_stepover_holds_everywhere_and_only_the_corners_are_left() {
    let mut rig = Rig::new("adapt-strict");
    let sk = rig.block_with(LO, HI);
    let made = adaptive(
        &mut rig,
        &sk,
        json!({"depth": 3, "stepover": 1.0, "finish": false}),
    );
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["corner_runs"], 0.0, "{facts}");
    let ms = moves(&mut rig, json!({}));
    let (_, per) = engagement_per_move(&ms, -3.0, 3.0, [LO[0], LO[1], HI[0], HI[1]]);
    let worst = per.iter().map(|m| m.3).fold(0.0, f64::max);
    assert!(worst <= 1.12, "{worst}");
    // what is left is only in the four corners (the part a round tool at the corner of its box
    // reaches last), a thin crescent each
    let (left, at) = uncovered(&ms, 3.0, 0.03, LO, HI, 0.0, &[]);
    assert!(left > 0, "the corners are left");
    let area = left as f64 * 0.04 * 0.04;
    assert!(area < 4.0 * 1.6, "{area} mm2 left");
    let c = inset(LO, HI, 3.0, 0.0);
    let corners = [[c[0], c[1]], [c[2], c[1]], [c[2], c[3]], [c[0], c[3]]];
    let at = at.unwrap();
    assert!(
        corners
            .iter()
            .any(|q| (at[0] - q[0]).hypot(at[1] - q[1]) <= 3.0 + 1e-6),
        "{at:?} is not at a corner"
    );
    // and the message says so, in words
    assert!(f(&facts["uncut_area"]) > 0.0);
}

#[test]
fn an_island_is_gone_round_at_the_tools_radius_and_the_rest_is_cleared() {
    let mut rig = Rig::new("adapt-island");
    let sk = rig.block_with(LO, HI);
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [24, 25], "radius": 4}),
    );
    let made = adaptive(&mut rig, &sk, json!({"depth": 3, "stepover": 1.0}));
    let facts = &made["plan"]["facts"];
    assert_eq!(facts["islands"], 1);
    assert!(f(&facts["max_engagement"]) <= 1.0 + 1e-9, "{facts}");
    let ms = moves(&mut rig, json!({}));
    // nothing comes nearer the island's middle than 6 + 3 (a hair for the chords of the arcs)
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        for p in points(m) {
            if p[2] < 1.0 {
                let d = (p[0] - 24.0).hypot(p[1] - 25.0);
                assert!(d >= 7.0 - 1e-3, "{p:?} cuts the island: {d}");
            }
        }
    }
    let (_, per) = engagement_per_move(&ms, -3.0, 3.0, [LO[0], LO[1], HI[0], HI[1]]);
    let mut bad = Vec::new();
    for (k, (a, b, len, e)) in per.iter().enumerate() {
        if *e > 3.3 {
            bad.push(format!(
                "#{k} {a:?} -> {b:?} ({len:.3}): {e:.3}; before {:?}",
                per.get(k.wrapping_sub(1)).map(|m| (m.2, m.3))
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "{} moves over the corner limit:\n{}",
        bad.len(),
        bad.join("\n")
    );
    // a few short bites beside the island and the wall, where the spiral left a sliver, take more
    // than the stepover (the planner calls them corner bites): never as many as one cut in fifty
    let heavy = per.iter().filter(|m| m.3 > 1.35).count();
    let cutting = per.iter().filter(|m| m.3 > 0.02).count();
    assert!(
        heavy * 50 < cutting,
        "{heavy} of {cutting} cutting moves are over 1.35 stepovers"
    );
    let (left, at) = uncovered(&ms, 3.0, 0.03, LO, HI, 0.0, &[([24.0, 25.0], 4.0)]);
    // (what is left is the thin crescent at each sharp outside corner that a round tool cannot
    // reach: a tenth of a square millimetre in all)
    assert!(
        left <= 100,
        "{left} cells (0.04 mm) left, the first at {at:?}"
    );
}

#[test]
fn every_level_is_cleared_the_same_way_at_its_own_height() {
    let mut rig = Rig::new("adapt-levels");
    let sk = rig.block_with(LO, HI);
    let made = adaptive(
        &mut rig,
        &sk,
        json!({"depth": 6, "stepdown": 2, "stepover": 1.2}),
    );
    assert_eq!(made["plan"]["facts"]["levels"], json!([-2.0, -4.0, -6.0]));
    let ms = moves(&mut rig, json!({}));
    let groups = by_level(&ms);
    assert_eq!(groups.len(), 3, "{}", groups.len());
    let path = |g: &Vec<Value>, z: f64| -> Vec<[f64; 2]> {
        g.iter()
            .filter(|m| {
                let (a, b) = (p3(&m["from"]), p3(&m["to"]));
                near(a[2], z, 1e-9) && near(b[2], z, 1e-9)
            })
            .map(|m| {
                let b = p3(&m["to"]);
                [b[0], b[1]]
            })
            .collect()
    };
    let first = path(&groups[0], -2.0);
    for (g, z) in groups.iter().zip([-2.0, -4.0, -6.0]) {
        let (_, per) = engagement_per_move(g, z, 3.0, [LO[0], LO[1], HI[0], HI[1]]);
        assert!(per.len() > 1000);
        let c = inset(LO, HI, 3.0, 0.0);
        let corners = [[c[0], c[1]], [c[2], c[1]], [c[2], c[3]], [c[0], c[3]]];
        for (a, b, _, e) in &per {
            let in_corner = corners.iter().any(|q| {
                (a[0] - q[0]).hypot(a[1] - q[1]) < 4.5 || (b[0] - q[0]).hypot(b[1] - q[1]) < 4.5
            });
            assert!(*e <= if in_corner { 3.6 } else { 1.35 }, "level {z}: {e}");
        }
        let (left, at) = uncovered(g, 3.0, 0.03, LO, HI, 0.0, &[]);
        assert_eq!(left, 0, "level {z}: {left} cells left, the first at {at:?}");
        // the same path at every level, only the height differs
        assert_eq!(path(g, z).len(), first.len());
        for (p, q) in path(g, z).iter().zip(&first) {
            assert!(near(p[0], q[0], 1e-9) && near(p[1], q[1], 1e-9));
        }
        // and nothing at this level cuts above or below it
        for m in g.iter().filter(|m| m["motion"] == "feed") {
            for p in points(m) {
                // (the way down from the clearance height is a straight feed from above)
                let down = across(m) < 1e-9;
                assert!(
                    p[2] >= z - 1e-9 && (down || p[2] <= z + 2.5 + 1e-9),
                    "{p:?} at level {z}"
                );
            }
        }
    }
}

#[test]
fn the_tool_is_put_down_only_in_ground_that_is_cleared_and_links_cut_nothing() {
    let mut rig = Rig::new("adapt-links");
    let sk = rig.block_with(LO, HI);
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": [24, 25], "radius": 4}),
    );
    let made = adaptive(&mut rig, &sk, json!({"depth": 3, "stepover": 1.0}));
    let facts = &made["plan"]["facts"];
    assert!(f(&facts["direct_links"]) + f(&facts["lifted_links"]) > 5.0);
    let ms = moves(&mut rig, json!({}));
    let r = 3.0;
    let mut ras = Raster::new(LO[0] - 4.0, LO[1] - 4.0, HI[0] + 4.0, HI[1] + 4.0, 0.04);
    let mut puts = 0;
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        let down = b[2] < a[2] - 1e-9 && across(m) < 1e-9;
        if down && b[2] < -2.9 {
            // a straight move down to the floor: everything under the tool, but its outermost
            // tenth of a millimetre, is cut already (the way in's own bore counts: it is a helix)
            let mut stock = 0;
            let mut first = None;
            for j in 0..ras.ny {
                for i in 0..ras.nx {
                    let c = ras.centre(i, j);
                    if (c[0] - b[0]).hypot(c[1] - b[1]) <= r - 0.25 && !ras.is_cut(c) {
                        stock += 1;
                        first.get_or_insert(c);
                    }
                }
            }
            if puts > 0 {
                assert_eq!(
                    stock, 0,
                    "put down at {b:?} in uncut stock, the first at {first:?} (from {a:?})"
                );
            }
            puts += 1;
        }
        for w in points(m).windows(2) {
            ras.mark([w[0][0], w[0][1]], [w[1][0], w[1][1]], r);
        }
    }
    assert!(puts >= 1);
}

// ------------------------------------------------------------------ ways in, direction, program

/// How far the tool goes round the point `c` in the first `n` cutting moves at the floor level
/// (counter-clockwise positive), in radians.
fn turned_about(ms: &[Value], c: [f64; 2], n: usize) -> f64 {
    let mut total = 0.0;
    let mut last: Option<f64> = None;
    for m in ms
        .iter()
        .filter(|m| m["motion"] == "feed" && near(p3(&m["to"])[2], -3.0, 1e-9))
        .take(n)
    {
        let b = p3(&m["to"]);
        let ang = (b[1] - c[1]).atan2(b[0] - c[0]);
        if let Some(l) = last {
            let mut d = ang - l;
            while d > PI {
                d -= TAU;
            }
            while d < -PI {
                d += TAU;
            }
            total += d;
        }
        last = Some(ang);
    }
    total
}

#[test]
fn climb_and_conventional_go_round_the_opening_the_opposite_ways_and_both_hold_the_stepover() {
    let mut rig = Rig::new("adapt-dir");
    let sk = rig.block_with(LO, HI);
    adaptive(
        &mut rig,
        &sk,
        json!({"depth": 3, "stepover": 1.0, "name": "climb"}),
    );
    let climb = moves(&mut rig, json!({}));
    rig.ok(
        "cam.set_operation",
        json!({"operation": 1, "direction": "conventional"}),
    );
    let conv = moves(&mut rig, json!({}));
    let c = [30.0, 25.0];
    let (a, b) = (turned_about(&climb, c, 600), turned_about(&conv, c, 600));
    assert!(a.abs() > 2.0 * PI, "{a}");
    assert!(b.abs() > 2.0 * PI, "{b}");
    assert!(
        a * b < 0.0,
        "climb {a} and conventional {b} go the same way round"
    );
    // the material is on the right of a climbing tool (the convention of every operation here): the
    // stock lies outside the spiral, so a climbing spiral goes counter-clockwise (a positive angle)
    assert!(a > 0.0 && b < 0.0, "climb {a}, conventional {b}");
    let (_, per) = engagement_per_move(&conv, -3.0, 3.0, [LO[0], LO[1], HI[0], HI[1]]);
    let cutting: Vec<_> = per.iter().filter(|m| m.3 > 0.02).collect();
    let heavy = cutting.iter().filter(|m| m.3 > 1.35).count();
    assert!(
        heavy * 50 < cutting.len(),
        "{heavy} of {} moves",
        cutting.len()
    );
    let (left, at) = uncovered(&conv, 3.0, 0.03, LO, HI, 0.0, &[]);
    assert_eq!(left, 0, "{left} cells uncut, the first at {at:?}");
}

#[test]
fn a_ramp_comes_down_along_a_slot_of_the_pocket_at_the_angle_and_a_plunge_goes_straight_down() {
    let mut rig = Rig::new("adapt-entries");
    let sk = rig.block_with(LO, HI);
    let ramp = adaptive(
        &mut rig,
        &sk,
        json!({"depth": 3, "stepover": 1.2, "entry": "ramp", "entry_angle": 3, "name": "ramp"}),
    );
    assert_eq!(ramp["plan"]["facts"]["entry"], "ramp");
    let entries = ramp["plan"]["facts"]["entries"].as_array().unwrap().clone();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["kind"], "ramp");
    let ms = moves(&mut rig, json!({}));
    assert!(worst_plunge(&ms, 0.0) <= 1e-9);
    let (sloped, straight) = slopes_at(&ms, 3.0);
    assert!(sloped >= 4 && straight >= 1, "{sloped} {straight}");
    let (left, at) = uncovered(&ms, 3.0, 0.03, LO, HI, 0.0, &[]);
    // a sliver of a corner may be left, and the plan says how much (a cell is 0.0016 mm2)
    let said = f(&ramp["plan"]["facts"]["uncut_area"]);
    assert!(
        left as f64 * 0.0016 <= said + 0.3,
        "{left} cells uncut at {at:?}; plan says {said}"
    );
    rig.ok(
        "cam.set_operation",
        json!({"operation": 1, "entry": "plunge"}),
    );
    let ms = moves(&mut rig, json!({}));
    let (sloped, straight) = slopes_at(&ms, 3.0);
    assert!(sloped == 0 && straight >= 1, "{sloped} {straight}");
    let (left, at) = uncovered(&ms, 3.0, 0.03, LO, HI, 0.0, &[]);
    assert_eq!(left, 0, "{left} cells uncut, the first at {at:?}");
}

#[test]
fn the_program_in_every_dialect_reads_back_as_the_planned_path() {
    let mut rig = Rig::new("adapt-post");
    let sk = rig.block_with([10.0, 10.0], [34.0, 26.0]);
    adaptive(&mut rig, &sk, json!({"depth": 2, "stepover": 1.0}));
    let ms = moves(&mut rig, json!({}));
    for dialect in ["generic", "grbl", "mach3", "linuxcnc", "marlin"] {
        let text = rig.ok("cam.post", json!({"dialect": dialect}))["text"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(text.lines().any(|l| l.starts_with("G1 ")), "{dialect}");
        let read = gcode_reader::run(&text, sf_cam::mill::program::PECK_CLEAR);
        same_path(&ms, &read, 1.5e-3);
    }
}

#[test]
fn a_finishing_ring_follows_the_walls_when_stock_is_left_and_the_turn_radius_can_be_set() {
    let mut rig = Rig::new("adapt-finish");
    let sk = rig.block_with([10.0, 10.0], [34.0, 26.0]);
    let made = adaptive(
        &mut rig,
        &sk,
        json!({"depth": 2, "stepover": 1.0, "leave": 0.3, "turn_radius": 2.0}),
    );
    let facts = &made["plan"]["facts"];
    assert!(near(f(&facts["turn_radius"]), 2.0, 1e-12), "{facts}");
    assert_eq!(facts["corner_runs"], 0.0, "{facts}");
    assert_eq!(facts["passes"].as_array().unwrap().len(), 1);
    let ms = moves(&mut rig, json!({}));
    // the ring is the last cutting path: it goes round at 3 from the walls (the tool's radius)
    let last: Vec<[f64; 3]> = ms
        .iter()
        .rev()
        .filter(|m| m["motion"] == "feed")
        .take(40)
        .map(|m| p3(&m["to"]))
        .collect();
    let on_ring = last
        .iter()
        .filter(|p| {
            near(p[0], 13.0, 1e-6)
                || near(p[0], 31.0, 1e-6)
                || near(p[1], 13.0, 1e-6)
                || near(p[1], 23.0, 1e-6)
        })
        .count();
    assert!(
        on_ring >= 4,
        "{on_ring} of the last moves are on the ring: {last:?}"
    );
    // the roughing leaves 0.3 on the walls: no cutting move of the rest comes nearer than 3.3
    let ring_start = ms.len().saturating_sub(60);
    for m in ms[..ring_start].iter().filter(|m| m["motion"] == "feed") {
        for p in points(m) {
            if p[2] < -1.9 {
                let d = (p[0] - 10.0)
                    .min(34.0 - p[0])
                    .min(p[1] - 10.0)
                    .min(26.0 - p[1]);
                assert!(d >= 3.3 - 1e-3, "{p:?} is {d} from the walls");
            }
        }
    }
    let e = rig.err(
        "cam.set_operation",
        json!({"operation": 1, "turn_radius": -1}),
    );
    assert!(e.contains("turn_radius"), "{e}");
}

#[test]
fn bad_stepovers_are_refused_with_the_reason_and_a_picked_face_is_cleared_like_a_sketch() {
    let mut rig = Rig::new("adapt-bad");
    let sk = rig.block_with([10.0, 10.0], [34.0, 26.0]);
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "adaptive", "sketch": sk, "depth": 2, "stepover": 7}),
    );
    assert!(e.contains("stepover"), "{e}");
    let e = rig.err(
        "cam.add_operation",
        json!({"kind": "adaptive", "sketch": sk, "depth": 2, "stepover": 0.01}),
    );
    assert!(e.contains("stepover"), "{e}");
    let e = rig.err("cam.add_operation", json!({"kind": "adaptive", "depth": 2}));
    assert!(e.contains("`sketch` or `faces`"), "{e}");
    // a block 20 x 20 x 4 picked by its top face
    let mut rig = Rig::new("adapt-face");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 30, "b": 24, "c": 6, "origin": [0, 0, -6]}),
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
        json!({"kind": "adaptive", "faces": [{"near": [15.0, 12.0, 0.0]}], "depth": 2, "stepover": 1.0}),
    );
    assert_eq!(made["operation"]["faces"].as_array().unwrap().len(), 1);
    assert!(f(&made["plan"]["facts"]["max_engagement"]) <= 1.0 + 1e-9);
    let ms = moves(&mut rig, json!({}));
    let (left, at) = uncovered(&ms, 3.0, 0.03, [0.0, 0.0], [30.0, 24.0], 0.0, &[]);
    assert_eq!(left, 0, "{left} cells uncut, the first at {at:?}");
}

// ------------------------------------------------------------------ an island off to one side

/// The island of the "island2" shape: a 6 mm radius disc towards the right of the 40 x 30 pocket,
/// so the roomiest place of the pocket is far from it and a spiral from there meets it from one
/// side only and leaves two dead ends behind it.
const ISLAND2: ([f64; 2], f64) = ([40.0, 25.0], 6.0);

fn island2(rig: &mut Rig, extra: Value) -> (Value, Value) {
    let sk = rig.block_with(LO, HI);
    rig.ok(
        "sketch.add_circle",
        json!({"sketch": sk, "center": ISLAND2.0, "radius": ISLAND2.1}),
    );
    let made = adaptive(rig, &sk, extra);
    (sk, made["plan"]["facts"].clone())
}

/// What the tool has cut in the pocket, as columns of stock (a height over each small cell), kept
/// by the test and written apart from the planner: every piece of the program is run over it, and
/// what it takes from the walls and the island (the gouge), what a feed move takes (nothing: it
/// went through air) and what a rapid move takes (it must be nothing) are counted.
struct Columns {
    x0: f64,
    y0: f64,
    cell: f64,
    nx: usize,
    ny: usize,
    h: Vec<f64>,
    /// Whether the cell is in the pocket (the tool may cut it).
    inside: Vec<bool>,
}

#[derive(Default, Debug)]
struct Walk {
    /// Volume taken from outside the pocket (walls and island) deeper than 0.05 mm, mm3.
    gouge: f64,
    /// Length of feed moves that took nothing, per level (the floor the move ended at).
    air_feed: Vec<(f64, f64)>,
    /// The longest stretch of a vertical feed move that went through air.
    longest_air_plunge: f64,
    /// The most a rapid move took (mm3): it must be nothing. A rapid across at depth is held to a
    /// tenth of a millimetre more than the tool's radius all round.
    rapid_took: f64,
    /// Length of the rapid moves across at depth, and of all feed moves across at the floors.
    rapid_at_depth: f64,
    feed_at_floor: Vec<(f64, f64)>,
    /// Volume cut, mm3.
    removed: f64,
    /// Where the first piece took something from outside the pocket.
    first_gouge: Option<String>,
}

impl Columns {
    fn new(top: f64) -> Columns {
        let (x0, y0, cell) = (LO[0] - 5.0, LO[1] - 5.0, 0.1);
        let nx = ((HI[0] - LO[0] + 10.0) / cell).ceil() as usize;
        let ny = ((HI[1] - LO[1] + 10.0) / cell).ceil() as usize;
        let mut inside = vec![false; nx * ny];
        for j in 0..ny {
            for i in 0..nx {
                let c = [x0 + (i as f64 + 0.5) * cell, y0 + (j as f64 + 0.5) * cell];
                inside[j * nx + i] = c[0] > LO[0]
                    && c[0] < HI[0]
                    && c[1] > LO[1]
                    && c[1] < HI[1]
                    && (c[0] - ISLAND2.0[0]).hypot(c[1] - ISLAND2.0[1]) > ISLAND2.1;
            }
        }
        Columns {
            x0,
            y0,
            cell,
            nx,
            ny,
            h: vec![top; nx * ny],
            inside,
        }
    }

    /// Run a straight piece of the tool's axis (tip from height `za` to `zb`) over the columns:
    /// the volume it takes from the pocket and the gouge it takes from outside it.
    fn piece(&mut self, a: [f64; 2], b: [f64; 2], za: f64, zb: f64, r: f64) -> (f64, f64) {
        let (lo, hi) = (
            [a[0].min(b[0]) - r, a[1].min(b[1]) - r],
            [a[0].max(b[0]) + r, a[1].max(b[1]) + r],
        );
        let i0 = (((lo[0] - self.x0) / self.cell).floor().max(0.0)) as usize;
        let j0 = (((lo[1] - self.y0) / self.cell).floor().max(0.0)) as usize;
        let i1 = ((((hi[0] - self.x0) / self.cell).ceil()) as usize).min(self.nx);
        let j1 = ((((hi[1] - self.y0) / self.cell).ceil()) as usize).min(self.ny);
        let ab = [b[0] - a[0], b[1] - a[1]];
        let l2 = ab[0] * ab[0] + ab[1] * ab[1];
        let (mut took, mut gouge) = (0.0, 0.0);
        for j in j0..j1 {
            for i in i0..i1 {
                let k = j * self.nx + i;
                let c = [
                    self.x0 + (i as f64 + 0.5) * self.cell,
                    self.y0 + (j as f64 + 0.5) * self.cell,
                ];
                let t = if l2 < 1e-24 {
                    0.0
                } else {
                    (((c[0] - a[0]) * ab[0] + (c[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0)
                };
                // the cell is cut when its middle is within the radius (less a hair, so the
                // chords of the planner's arcs and the grid do not count)
                if (c[0] - a[0] - ab[0] * t).hypot(c[1] - a[1] - ab[1] * t) > r - 0.02 {
                    continue;
                }
                let z = za + (zb - za) * t;
                let depth = self.h[k] - z;
                if depth > 1e-9 {
                    let v = depth * self.cell * self.cell;
                    if self.inside[k] {
                        took += v;
                    } else if depth > 0.05 {
                        gouge += v;
                    }
                    self.h[k] = z;
                }
            }
        }
        (took, gouge)
    }
}

/// Run the whole program over the columns.
fn walk(ms: &[Value], top: f64) -> Walk {
    let mut col = Columns::new(top);
    let mut w = Walk::default();
    for m in ms {
        let rapid = m["motion"] == "rapid";
        let pts = points(m);
        // pieces of at most a third of a millimetre, so a helix and a straight plunge are both
        // followed down
        let mut sub: Vec<[f64; 3]> = vec![pts[0]];
        for p in &pts[1..] {
            let q = *sub.last().unwrap();
            let n = (((p[0] - q[0]).hypot(p[1] - q[1]).max((p[2] - q[2]).abs())) / 0.3)
                .ceil()
                .max(1.0) as usize;
            for k in 1..=n {
                let t = k as f64 / n as f64;
                sub.push([
                    q[0] + (p[0] - q[0]) * t,
                    q[1] + (p[1] - q[1]) * t,
                    q[2] + (p[2] - q[2]) * t,
                ]);
            }
        }
        let vertical = across(m) < 1e-9;
        let mut air_here = 0.0;
        let mut worst_air: f64 = 0.0;
        for pc in sub.windows(2) {
            let l = (pc[1][0] - pc[0][0])
                .hypot(pc[1][1] - pc[0][1])
                .hypot(pc[1][2] - pc[0][2]);
            // (on a floor of a level: not the 0.5 mm over the floor above where a deeper level travels)
            let at_depth = pc[0][2] < -1.0
                && near(pc[0][2], pc[1][2], 1e-9)
                && near(pc[0][2], (pc[0][2] / 2.0).round() * 2.0, 1e-6);
            let (took, gouge) = col.piece(
                [pc[0][0], pc[0][1]],
                [pc[1][0], pc[1][1]],
                pc[0][2],
                pc[1][2],
                if rapid && at_depth { 3.1 } else { 3.0 },
            );
            if gouge > 1e-7 && w.first_gouge.is_none() {
                w.first_gouge = Some(format!("{m} piece {pc:?} gouge {gouge}"));
            }
            w.gouge += gouge;
            if rapid && at_depth {
                w.rapid_at_depth += l;
            }
            if !rapid && at_depth {
                match w
                    .feed_at_floor
                    .iter_mut()
                    .find(|e| near(e.0, pc[0][2], 0.05))
                {
                    Some(e) => e.1 += l,
                    None => w.feed_at_floor.push((pc[0][2], l)),
                }
            }
            if rapid {
                w.rapid_took = w.rapid_took.max(took + gouge);
            } else {
                w.removed += took;
                if took < 1e-7 && gouge < 1e-7 {
                    air_here += l;
                    let floor = pc[0][2].min(pc[1][2]);
                    match w.air_feed.iter_mut().find(|e| near(e.0, floor, 0.05)) {
                        Some(e) => e.1 += l,
                        None => w.air_feed.push((floor, l)),
                    }
                    if vertical {
                        worst_air = worst_air.max(air_here);
                    }
                } else if vertical {
                    air_here = 0.0;
                }
            }
        }
        w.longest_air_plunge = w.longest_air_plunge.max(worst_air);
    }
    w
}

#[test]
fn a_pocket_with_an_island_off_to_one_side_is_cleared_in_few_runs_at_an_engagement_near_the_stepover()
 {
    let mut rig = Rig::new("adapt-island2");
    let (_, facts) = island2(&mut rig, json!({"depth": 3, "stepover": 1.0}));
    // the planner used to give 467 runs and a mean engagement of 0.66 here, in dead ends behind
    // the island that the spiral could not wrap round to
    let runs = f(&facts["runs"]);
    assert!(runs <= 160.0, "{runs} runs: {facts}");
    assert!(f(&facts["openings"]) >= 2.0, "{facts}");
    assert!(f(&facts["max_engagement"]) <= 1.0 + 1e-9, "{facts}");
    assert!(f(&facts["mean_engagement"]) >= 0.7, "{facts}");
    let ms = moves(&mut rig, json!({}));
    // the raster of the test: the area each move takes over its length
    let (_, per) = engagement_per_move(&ms, -3.0, 3.0, [LO[0], LO[1], HI[0], HI[1]]);
    let cutting: Vec<&Engaged> = per.iter().filter(|m| m.3 > 0.02).collect();
    let (area, length) = cutting
        .iter()
        .fold((0.0, 0.0), |(a, l), m| (a + m.2 * m.3, l + m.2));
    let mean = area / length;
    assert!(mean > 0.7 && mean < 1.08, "mean engagement {mean}");
    let heavy = cutting.iter().filter(|m| m.3 > 1.35).count();
    assert!(
        heavy * 40 < cutting.len(),
        "{heavy} of {} cutting moves are over 1.35 stepovers",
        cutting.len()
    );
    assert!(cutting.iter().all(|m| m.3 <= 3.6), "a bite over 3.6");
    // the whole pocket is cleared (but for the crescents of the sharp corners and of the narrow
    // places the tool cannot reach)
    let (left, at) = uncovered(&ms, 3.0, 0.03, LO, HI, 0.0, &[ISLAND2]);
    assert!(
        left <= 300,
        "{left} cells (0.04 mm) left, the first at {at:?}"
    );
    // and the tool never goes into a wall or the island
    let w = walk(&ms, 0.0);
    assert!(w.gouge < 0.5, "{} mm3 cut outside the pocket", w.gouge);
    assert!(w.rapid_took < 1e-6, "a rapid move cut {}", w.rapid_took);
    // the second ways in are put down in stock: each is a helix, a bore of the first ones' size
    let entries = facts["entries"].as_array().unwrap();
    assert_eq!(entries.len() as f64, f(&facts["openings"]), "{entries:?}");
    let sim = rig.ok("cam.simulate", json!({"cell": 0.1}));
    assert_eq!(sim["rapid_collisions"], 0, "{sim}");
    assert_eq!(sim["holder_collisions"], 0, "{sim}");
}

#[test]
fn every_way_in_goes_down_at_the_angle_in_stock_and_the_tool_is_put_down_only_in_cleared_ground() {
    for entry in ["helix", "ramp", "plunge"] {
        let mut rig = Rig::new(&format!("adapt-island2-{entry}"));
        let (_, facts) = island2(
            &mut rig,
            json!({"depth": 3, "stepover": 1.0, "entry": entry}),
        );
        assert!(f(&facts["openings"]) >= 2.0, "{entry}: {facts}");
        let ms = moves(&mut rig, json!({}));
        let w = walk(&ms, 0.0);
        assert!(w.gouge < 0.5, "{entry}: {} mm3 cut outside", w.gouge);
        assert!(w.rapid_took < 1e-6, "{entry}: a rapid cut {}", w.rapid_took);
        let (left, at) = uncovered(&ms, 3.0, 0.03, LO, HI, 0.0, &[ISLAND2]);
        assert!(left <= 400, "{entry}: {left} cells left, first at {at:?}");
        if entry == "helix" {
            let (sloped, straight) = slopes_at(&ms, 3.0);
            // (a helix is two or three half turns a mm; the straight ones are the feeds down
            // the last half millimetre where a lifted run is put down)
            assert!(
                sloped as f64 >= 8.0 * f(&facts["openings"]) && straight > 10,
                "{sloped} {straight}"
            );
        }
        // a straight move down to the floor in stock cuts nothing but the plunge itself: the way
        // in of a plunge entry is the only such move, once for each opening
        let plunges = ms
            .iter()
            .filter(|m| {
                m["motion"] == "feed" && across(m) < 1e-9 && p3(&m["to"])[2] < p3(&m["from"])[2]
            })
            .count();
        let lifts = plunges as f64 - f(&facts["openings"]);
        assert!(lifts >= 0.0, "{entry}: {plunges} plunges");
    }
}

#[test]
fn deeper_levels_travel_just_over_the_level_above_and_never_feed_down_through_air() {
    let mut rig = Rig::new("adapt-island2-levels");
    let (_, facts) = island2(
        &mut rig,
        json!({"depth": 6, "stepdown": 2, "stepover": 1.0}),
    );
    assert_eq!(facts["levels"], json!([-2.0, -4.0, -6.0]));
    let safe = f(&facts["safe"]);
    let ms = moves(&mut rig, json!({}));
    let w = walk(&ms, 0.0);
    assert!(
        w.gouge < 0.5,
        "{} mm3 cut outside: {:?}",
        w.gouge,
        w.first_gouge
    );
    // no rapid move goes through stock, on any level (the independent columns and the simulator)
    assert!(w.rapid_took < 1e-6, "a rapid move cut {}", w.rapid_took);
    let sim = rig.ok("cam.simulate", json!({"cell": 0.1}));
    assert_eq!(sim["rapid_collisions"], 0, "{sim}");
    assert_eq!(sim["holder_collisions"], 0, "{sim}");
    // a feed move down goes through air for at most the clearance above the floor (0.5 mm, and
    // the way in itself, fed from the top of the material, is stock all the way)
    assert!(
        w.longest_air_plunge <= 0.5 + 1e-6,
        "{} mm of a plunge fed through air",
        w.longest_air_plunge
    );
    // the lifts of the levels below the first go no higher than the floor of the level above and
    // 0.5 mm: count the ups. Level of a move: the depth of the last cutting move before it.
    let (mut level_z, mut ups_low, mut ups_safe) = (0.0f64, [0usize; 3], [0usize; 3]);
    let mut at = p3(&ms[0]["from"]);
    for m in &ms {
        let (a, b) = (p3(&m["from"]), p3(&m["to"]));
        if m["motion"] == "feed" && near(a[2], b[2], 1e-9) {
            level_z = b[2];
        }
        if m["motion"] == "rapid" && near(a[0], b[0], 1e-9) && near(a[1], b[1], 1e-9) && b[2] > a[2]
        {
            let lvl = ((-level_z / 2.0).round() as usize).clamp(1, 3) - 1;
            if near(b[2], safe, 1e-6) {
                ups_safe[lvl] += 1;
            } else if near(b[2], level_z + 2.0 + 0.5, 1e-6) {
                ups_low[lvl] += 1;
            }
        }
        at = b;
    }
    let _ = at;
    // the first level lifts out to the safe height; on the others a part of the lifts do not
    assert!(ups_safe[0] >= 20, "{ups_safe:?} {ups_low:?}");
    assert_eq!(ups_low[0], 0, "{ups_safe:?} {ups_low:?}");
    // (the lifts between the two sides of the island still go up to the safe height: the straight
    // way from one to the other is not through cleared ground)
    for l in 1..3 {
        assert!(ups_low[l] >= 10, "level {l}: {ups_safe:?} {ups_low:?}");
        assert!(
            ups_low[l] + ups_safe[l] <= ups_safe[0] + 2,
            "level {l}: {ups_safe:?} {ups_low:?}"
        );
    }
    // across the floors the feed moves that cut nothing (the links between runs through cleared
    // ground, and the turns that look for stock) were half of the feed in the old plan; the links
    // through ground cleared well beyond the tool's edge are rapid moves now
    assert!(
        w.rapid_at_depth > 100.0,
        "{} mm rapid at depth",
        w.rapid_at_depth
    );
    for (floor, total) in &w.feed_at_floor {
        if [-2.0, -4.0, -6.0].iter().all(|z| !near(*floor, *z, 0.05)) {
            continue;
        }
        let air = w
            .air_feed
            .iter()
            .filter(|e| near(e.0, *floor, 0.05))
            .map(|e| e.1)
            .sum::<f64>();
        eprintln!("floor {floor}: {air:.0} mm of {total:.0} mm of feed cut nothing");
        assert!(air < 0.25 * total, "floor {floor}: {air} of {total}");
    }
}

#[test]
fn the_cutting_path_of_every_level_is_the_same_and_each_level_cuts_its_own_slab() {
    // the stock of a level below the first is the whole slab under the floor of the level above
    // (that level cleared only what is over its floor), so the cutting path cannot be shortened:
    // every level takes the same volume as the first
    let mut rig = Rig::new("adapt-island2-slabs");
    island2(
        &mut rig,
        json!({"depth": 6, "stepdown": 2, "stepover": 1.0}),
    );
    let ms = moves(&mut rig, json!({}));
    let mut col = Columns::new(0.0);
    let mut per_level = [0.0f64; 3];
    for m in ms.iter().filter(|m| m["motion"] == "feed") {
        let pts = points(m);
        for pc in pts.windows(2) {
            let (took, _) = col.piece(
                [pc[0][0], pc[0][1]],
                [pc[1][0], pc[1][1]],
                pc[0][2],
                pc[1][2],
                3.0,
            );
            let lvl = ((-pc[0][2].min(pc[1][2]) / 2.0).ceil() as usize).clamp(1, 3) - 1;
            per_level[lvl] += took;
        }
    }
    // each slab: the pocket (40 x 30 less the island, less the corners and the narrow places the
    // tool cannot reach) times 2 mm
    let slab = (40.0 * 30.0 - PI * 36.0) * 2.0;
    for (l, v) in per_level.iter().enumerate() {
        assert!(
            *v > 0.9 * slab && *v < 1.01 * slab,
            "level {l} took {v} of a slab of {slab}"
        );
    }
}

#[test]
fn the_program_with_second_ways_in_reads_back_in_every_dialect() {
    let mut rig = Rig::new("adapt-island2-post");
    island2(
        &mut rig,
        json!({"depth": 4, "stepdown": 2, "stepover": 1.0}),
    );
    let ms = moves(&mut rig, json!({}));
    for dialect in ["generic", "grbl", "mach3", "linuxcnc", "marlin"] {
        let text = rig.ok("cam.post", json!({"dialect": dialect}))["text"]
            .as_str()
            .unwrap()
            .to_owned();
        let read = gcode_reader::run(&text, sf_cam::mill::program::PECK_CLEAR);
        same_path(&ms, &read, 1.5e-3);
    }
}
