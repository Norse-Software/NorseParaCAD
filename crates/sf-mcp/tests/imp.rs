#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A small figure to try sculpting on, made only through the commands: a round body with rows of
//! scales, a round head with eyes, brow, nostrils, a mouth and teeth, and two stub wings with folds.
//! It is small on purpose (a dragon with millions of triangles filled the memory of the machine).
//! The animal looks along +Y, is symmetric in X and has Z up; sizes are in millimetres.
//!
//! The tests work the numbers out here (radii, depths, counts); the `#[ignore]`d generator writes
//! the finished project into `examples/imp/`.

mod common;

use std::f64::consts::{PI, TAU};
use std::path::Path;

use common::{Client, scratch};
use serde_json::{Value, json};

const BODY_R: f64 = 25.0;
const HEAD_R: f64 = 14.0;

fn on_sphere(r: f64, dir: [f64; 3]) -> [f64; 3] {
    let l = (dir[0] * dir[0] + dir[1] * dir[1] + dir[2] * dir[2]).sqrt();
    [r * dir[0] / l, r * dir[1] / l, r * dir[2] / l]
}

struct Stroke<'a> {
    layer: &'a str,
    at: [f64; 3],
    radius: f64,
    depth: f64,
    kind: &'a str,
    mirror_x: bool,
}

fn stroke(c: &mut Client, doc: &str, s: &Stroke) -> Value {
    let mut args = json!({
        "doc": doc, "layer": s.layer, "at_point": s.at, "radius": s.radius,
        "depth": s.depth, "brush": {"kind": s.kind},
    });
    if s.mirror_x {
        args["symmetry"] = json!({"mirror": ["x"]});
    }
    c.ok("sculpt_stroke", args)
}

fn draw(c: &mut Client, doc: &str, layer: &str, at: [f64; 3], radius: f64, depth: f64) {
    stroke(
        c,
        doc,
        &Stroke {
            layer,
            at,
            radius,
            depth,
            kind: "draw",
            mirror_x: false,
        },
    );
}

/// Many `draw` strokes (all on one layer) as one command: one undo step and one rebuild.
fn draw_many(c: &mut Client, doc: &str, layer: &str, strokes: &[([f64; 3], f64, f64)]) {
    let list: Vec<Value> = strokes
        .iter()
        .map(|(at, radius, depth)| {
            json!({"layer": layer, "at_point": at, "radius": radius, "depth": depth})
        })
        .collect();
    let t0 = std::time::Instant::now();
    c.ok("sculpt_strokes", json!({"doc": doc, "strokes": list}));
    eprintln!(
        "{} strokes on {layer}: {:.2} s",
        list.len(),
        t0.elapsed().as_secs_f64()
    );
}

fn make_part(c: &mut Client, title: &str, prim: Value) -> String {
    let doc = c.ok("part_new", json!({"title": title}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    let mut args = prim;
    args["doc"] = json!(doc);
    c.ok("feature_add_primitive", args);
    doc
}

fn skin(c: &mut Client, doc: &str, name: &str, resolution: u32) {
    c.ok(
        "sculpt_create",
        json!({"doc": doc, "name": name, "frame": {"kind": "body"}, "resolution": resolution}),
    );
}

fn layer(c: &mut Client, doc: &str, name: &str, mode: &str) {
    c.ok("sculpt_layer_add", json!({"doc": doc, "name": name}));
    c.ok(
        "sculpt_layer_set_mode",
        json!({"doc": doc, "layer": name, "mode": mode}),
    );
}

/// The body: a sphere with staggered rows of small scales (like roof tiles), the rows closer
/// to the poles with fewer scales. Returns the number of scales.
fn scaly_body(c: &mut Client) -> (String, usize) {
    let doc = make_part(
        c,
        "imp_body",
        json!({"kind": "sphere", "a": BODY_R, "body_name": "Body"}),
    );
    skin(c, &doc, "Skin", 64);
    layer(c, &doc, "Scales", "keep_depth");
    let (spacing, rows) = (5.0, 11);
    let mut scales = Vec::new();
    for row in 0..rows {
        let theta = PI * (row as f64 + 0.5) / rows as f64; // from the top pole to the bottom
        let ring = TAU * BODY_R * theta.sin();
        let n = (ring / spacing).round().max(1.0) as usize;
        let shift = if row % 2 == 0 { 0.0 } else { 0.5 };
        for k in 0..n {
            let phi = TAU * (k as f64 + shift) / n as f64;
            let at = on_sphere(
                BODY_R,
                [
                    theta.sin() * phi.cos(),
                    theta.sin() * phi.sin(),
                    theta.cos(),
                ],
            );
            scales.push((at, 2.6, 0.9));
        }
    }
    let count = scales.len();
    draw_many(c, &doc, "Scales", &scales);
    c.ok(
        "document_save",
        json!({"doc": doc, "path": "imp_body", "overwrite": true}),
    );
    (doc, count)
}

/// The head: eye sockets with an eyeball in each, a brow ridge, nostrils, a mouth line and a row
/// of teeth below it. Everything made on the right side is mirrored to the left by symmetry in X.
fn head(c: &mut Client) -> String {
    let doc = make_part(
        c,
        "imp_head",
        json!({"kind": "sphere", "a": HEAD_R, "body_name": "Head"}),
    );
    skin(c, &doc, "Skin", 80);
    layer(c, &doc, "Eyes", "keep_proportions");
    let eye = on_sphere(HEAD_R, [0.42, 0.85, 0.32]);
    let mut s = Stroke {
        layer: "Eyes",
        at: eye,
        radius: 4.2,
        depth: -1.6,
        kind: "draw",
        mirror_x: true,
    };
    stroke(c, &doc, &s); // the socket
    s.radius = 2.6;
    s.depth = 1.5;
    s.kind = "inflate";
    stroke(c, &doc, &s); // the eyeball
    layer(c, &doc, "Brow", "keep_proportions");
    for k in 0..4 {
        let t = k as f64 / 3.0;
        s = Stroke {
            layer: "Brow",
            at: on_sphere(HEAD_R, [0.2 + 0.5 * t, 0.78 - 0.12 * t, 0.62 - 0.1 * t]),
            radius: 2.2,
            depth: 1.1,
            kind: "draw",
            mirror_x: true,
        };
        stroke(c, &doc, &s);
    }
    layer(c, &doc, "Nostrils", "keep_depth");
    s = Stroke {
        layer: "Nostrils",
        at: on_sphere(HEAD_R, [0.12, 1.0, 0.08]),
        radius: 1.1,
        depth: -0.9,
        kind: "draw",
        mirror_x: true,
    };
    stroke(c, &doc, &s);
    layer(c, &doc, "Mouth", "keep_depth");
    for k in 0..9 {
        let t = k as f64 / 8.0 - 0.5; // -0.5 to 0.5 across the front
        draw(
            c,
            &doc,
            "Mouth",
            on_sphere(HEAD_R, [t * 1.5, 0.95, -0.22 - 0.5 * t * t]),
            1.3,
            -0.8,
        );
    }
    layer(c, &doc, "Teeth", "keep_depth");
    for k in 0..7 {
        let t = k as f64 / 6.0 - 0.5;
        draw(
            c,
            &doc,
            "Teeth",
            on_sphere(HEAD_R, [t * 1.4, 0.93, -0.33 - 0.5 * t * t]),
            0.8,
            1.8,
        );
    }
    c.ok(
        "document_save",
        json!({"doc": doc, "path": "imp_head", "overwrite": true}),
    );
    doc
}

const FOLD_RADIUS: f64 = 1.1;
const FOLD_DEPTH: f64 = 0.55;

/// Where along a fold line (0 at the shoulder, 1 at the rim) the ridge starts. The five lines
/// fan out from one point, 5 mm apart in z at the far end, so near the shoulder their strokes
/// would pile up into one spike; from 0.3 on they are 1.5 mm apart, more than a radius.
const FOLD_START: f64 = 0.3;

/// The centres of the strokes of the five fold lines of the wing, fanning out from the shoulder
/// on the +X face (x = 0.75): along each line they are at most 0.6 x the radius apart, so the
/// strokes run together into a ridge. A line stops short of the lower edge of the plate (z = -11).
fn fold_centres() -> Vec<Vec<[f64; 3]>> {
    fold_centres_with(0.6 * FOLD_RADIUS)
}

/// The same lines with the strokes at most `spacing` apart.
fn fold_centres_with(spacing: f64) -> Vec<Vec<[f64; 3]>> {
    (0..5)
        .map(|k| {
            let t = k as f64 / 4.0; // 0..1 across the fan
            let end_z = -7.0 + (-3.0 + 20.0 * t) - 1.5;
            let length = (20.0f64.powi(2) + (end_z + 7.0).powi(2)).sqrt() * (1.0 - FOLD_START);
            let n = (length / spacing).ceil() as usize;
            (0..=n)
                .map(|i| {
                    let u = FOLD_START + (1.0 - FOLD_START) * i as f64 / n as f64;
                    [
                        0.75,
                        -9.0 + 20.0 * u,
                        -7.0 + (-3.0 + 20.0 * t) * u - 1.5 * u,
                    ]
                })
                .filter(|p| p[2] >= -10.2)
                .collect()
        })
        .collect()
}

/// A stub wing: a flat plate with fold ridges fanning out from the shoulder.
fn wing(c: &mut Client) -> String {
    let doc = make_part(
        c,
        "imp_wing",
        json!({"kind": "box", "a": 1.5, "b": 26.0, "c": 22.0, "centred": true, "body_name": "Wing"}),
    );
    skin(c, &doc, "Skin", 48);
    layer(c, &doc, "Folds", "keep_proportions");
    let folds: Vec<_> = fold_centres()
        .into_iter()
        .flatten()
        .map(|p| (p, FOLD_RADIUS, FOLD_DEPTH))
        .collect();
    draw_many(c, &doc, "Folds", &folds);
    c.ok(
        "document_save",
        json!({"doc": doc, "path": "imp_wing", "overwrite": true}),
    );
    doc
}

fn assemble(c: &mut Client) -> String {
    let asm = c.ok("assembly_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for (file, name, pos) in [
        ("imp_body", "body", [0.0, 0.0, 0.0]),
        ("imp_head", "head", [0.0, 22.0, 24.0]),
        ("imp_wing", "wing_r", [27.0, -3.0, 8.0]),
    ] {
        c.ok(
            "assembly_place",
            json!({"doc": asm, "path": format!("{file}.sforge"), "name": name, "position": pos}),
        );
    }
    let m = c.ok(
        "assembly_mirror_components",
        json!({"doc": asm, "components": ["wing_r"], "plane": "YZ"}),
    );
    let left = m["mirrored"][0]["mirror"].as_str().unwrap().to_owned();
    c.ok(
        "assembly_set_component",
        json!({"doc": asm, "occurrence": left, "name": "wing_l"}),
    );
    asm
}

fn picture(c: &mut Client, asm: &str, eye: [f64; 3], target: [f64; 3], path: &str) {
    c.ok("document_activate", json!({"doc": asm}));
    let r = c.ok(
        "view_render_realistic",
        json!({"width": 1000, "height": 700, "samples": 8, "path": path, "overwrite": true,
               "view": {"eye": eye, "target": target}}),
    );
    assert!(r.to_string().contains(".png"), "{r}");
}

fn build(dir: &Path) -> (Client, String, usize) {
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let (_, scales) = scaly_body(&mut c);
    head(&mut c);
    wing(&mut c);
    let asm = assemble(&mut c);
    (c, asm, scales)
}

fn volume_of(c: &mut Client, doc: &str) -> f64 {
    let l = c.ok("sculpt_list", json!({"doc": doc}));
    l["sculpts"][0]["volume"].as_f64().unwrap()
}

#[test]
fn the_imp_is_built_and_its_sculpts_follow_the_formulas() {
    let dir = scratch("imp");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let (body, scales) = scaly_body(&mut c);
    // the scales are raised: more volume than the bare sphere, and no more than every scale
    // adding its whole cone of height 0.9 and radius 2.6 (a smooth bump is less than a cone)
    let sphere = 4.0 / 3.0 * PI * BODY_R.powi(3);
    let v = volume_of(&mut c, &body);
    let cone = PI * 2.6_f64.powi(2) * 0.9 / 3.0;
    assert!(scales > 100, "{scales} scales");
    assert!(v > sphere * 0.99, "{v} vs {sphere}");
    assert!(v < sphere + scales as f64 * cone * 2.5, "{v}");
    // the skin is closed
    let h = c.ok("sculpt_health", json!({"doc": body}));
    assert_eq!(h["health"]["watertight"], json!(true));
    c.finish();
}

#[test]
fn the_eyes_are_mirror_images_and_the_sockets_are_cut_in() {
    let dir = scratch("imp-head");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = head(&mut c);
    let m = c.ok("sculpt_mesh", json!({"doc": doc, "include_mesh": true}));
    let pts: Vec<[f64; 3]> = m["points"]
        .as_array()
        .expect("the points")
        .iter()
        .map(|p| [0, 1, 2].map(|k| p[k].as_f64().unwrap()))
        .collect();
    assert!(pts.len() > 1000, "{} points", pts.len());
    let r = |p: &[f64; 3]| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    // the eyes are made once and mirrored by symmetry in X: the skin grid itself is not
    // symmetric, so compare the deepest point of each socket (the nearest skin point to the
    // eye centre on each side): the same depth within a fraction of the grid size
    let eye = on_sphere(HEAD_R, [0.42, 0.85, 0.32]);
    let deepest = |at: [f64; 3]| {
        pts.iter()
            .filter(|p| {
                ((p[0] - at[0]).powi(2) + (p[1] - at[1]).powi(2) + (p[2] - at[2]).powi(2)).sqrt()
                    < 0.6
            })
            .map(r)
            .fold(f64::MAX, f64::min)
    };
    let (right, left) = (deepest(eye), deepest([-eye[0], eye[1], eye[2]]));
    assert!(right < HEAD_R - 0.02, "right eye at {right}");
    assert!((right - left).abs() < 0.05, "right {right} left {left}");
    // the socket (cut in 1.6) has an eyeball (pushed out 1.5) in it: at the centre the surface is
    // 0.1 under the sphere, and at the rim of the socket's brush it is back on the sphere
    let nearest = pts
        .iter()
        .min_by(|a, b| {
            let d = |p: &&[f64; 3]| {
                (p[0] - eye[0]).powi(2) + (p[1] - eye[1]).powi(2) + (p[2] - eye[2]).powi(2)
            };
            d(a).partial_cmp(&d(b)).unwrap()
        })
        .unwrap();
    assert!(
        r(nearest) < HEAD_R - 0.02 && r(nearest) > HEAD_R - 0.3,
        "centre of the eye at radius {}",
        r(nearest)
    );
    // 2.9 to 3.1 mm from the centre of the eye is inside the socket (radius 4.2) and outside the
    // eyeball (radius 2.6): the cut is 1.6 x (1 - (d / 4.2)^2)^2, from 0.438 at 2.9 mm to 0.331 at
    // 3.1 mm; the lowest skin point in the ring is near the deeper end
    let ring = pts
        .iter()
        .filter(|p| {
            let d = ((p[0] - eye[0]).powi(2) + (p[1] - eye[1]).powi(2) + (p[2] - eye[2]).powi(2))
                .sqrt();
            (2.9..3.1).contains(&d)
        })
        .map(r)
        .fold(f64::MAX, f64::min);
    let cut = |d: f64| 1.6 * (1.0 - (d / 4.2) * (d / 4.2)).powi(2);
    assert!(
        ring > HEAD_R - cut(2.9) - 0.03 && ring < HEAD_R - cut(3.1) + 0.03,
        "the ring of the socket is at {ring}, wanted between {} and {}",
        HEAD_R - cut(2.9),
        HEAD_R - cut(3.1)
    );
    let h = c.ok("sculpt_health", json!({"doc": doc}));
    assert_eq!(h["health"]["watertight"], json!(true));
    c.finish();
}

fn smooth(t: f64) -> f64 {
    (1.0 - t * t).powi(2)
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// The lift the fold strokes give a point of the +X face: every stroke adds
/// `depth * (1 - (d / radius)^2)^2` within its radius (the strokes of one layer add up).
fn fold_lift(at: [f64; 3], centres: &[[f64; 3]]) -> f64 {
    centres
        .iter()
        .map(|c| {
            let d = dist3(at, *c);
            if d < FOLD_RADIUS {
                FOLD_DEPTH * smooth(d / FOLD_RADIUS)
            } else {
                0.0
            }
        })
        .sum()
}

/// The height of the eye above the sphere (negative = under it) at distance `d` from the centre
/// of the eye, worked out from the two strokes: the socket cuts `1.6 (1 - (d / 4.2)^2)^2` and the
/// eyeball (inflate, pushed along the averaged normal) lifts `1.5 (1 - (d / 2.6)^2)^2`.
fn eye_height(d: f64) -> f64 {
    let lift = |depth: f64, radius: f64| {
        if d < radius {
            depth * smooth(d / radius)
        } else {
            0.0
        }
    };
    lift(1.5, 2.6) - lift(1.6, 4.2)
}

#[test]
fn the_eyeball_is_a_smooth_dome_without_a_tip_in_the_middle() {
    let dir = scratch("imp-eye");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = head(&mut c);
    let m = c.ok("sculpt_mesh", json!({"doc": doc, "include_mesh": true}));
    let pts: Vec<[f64; 3]> = m["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| [0, 1, 2].map(|k| p[k].as_f64().unwrap()))
        .collect();
    let eye = on_sphere(HEAD_R, [0.42, 0.85, 0.32]);
    let r = |p: &[f64; 3]| (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
    // 1. the formula: the dome is 0.1 under the sphere at the centre (1.5 - 1.6) and falls away
    // from there (the dome is highest in the middle, and smooth: the slope is 0 at the centre)
    assert!((eye_height(0.0) + 0.1).abs() < 1e-12);
    let top = (0..=260)
        .map(|i| eye_height(i as f64 * 0.01))
        .fold(f64::MIN, f64::max);
    assert!((top - eye_height(0.0)).abs() < 1e-12, "top {top}");
    assert!(eye_height(0.05) > eye_height(0.0) - 0.002);
    // 2. the skin: every point within 2.4 mm of the centre of the eye is at the height the formula
    // gives, within 0.16 (measured worst 0.148: the push is along the averaged normal, so points slide
    // sideways on the steep wall of the socket, and the skin grid is about 0.5 mm)
    let (mut n, mut worst, mut centre_max) = (0, 0.0f64, f64::MIN);
    for p in &pts {
        let d = dist3(*p, eye);
        if d < 2.4 {
            n += 1;
            let h = r(p) - HEAD_R;
            worst = worst.max((h - eye_height(d)).abs());
            if d < 0.6 {
                centre_max = centre_max.max(h);
            }
        }
    }
    eprintln!("{n} points in the dome, worst {worst:.3}, centre max {centre_max:.3}");
    assert!(n > 40, "{n} points in the dome");
    assert!(worst < 0.16, "the dome is off the formula by {worst}");
    // 3. no tip: the centre (within 0.6 mm) is not higher than the dome's top (-0.1) + 0.05
    assert!(
        centre_max < eye_height(0.0) + 0.05,
        "tip of {centre_max} in the middle of the eyeball"
    );
    c.finish();
}

#[test]
fn the_wing_folds_are_continuous_ridges_made_by_one_command() {
    // 1. the strokes along a line are at most 0.6 x the radius apart, and the ridge they add up to
    // (of one line alone) is level to within 10 % between the ends, where with the old spacing (7 steps over the
    // line, about 3 mm) it was a row of dots
    let lines = fold_centres();
    let all: Vec<[f64; 3]> = lines.iter().flatten().copied().collect();
    assert!(lines.iter().all(|l| l.len() > 10), "{lines:?}");
    for line in &lines {
        for w in line.windows(2) {
            assert!(dist3(w[0], w[1]) <= 0.6 * FOLD_RADIUS + 1e-9);
        }
    }
    // different lines do not pile up: strokes of two lines are at least a radius apart
    for (i, l) in lines.iter().enumerate() {
        for m in &lines[i + 1..] {
            for p in l {
                for q in m {
                    assert!(dist3(*p, *q) >= FOLD_RADIUS, "{p:?} and {q:?} pile up");
                }
            }
        }
    }
    let ridge = |line: &[[f64; 3]], all: &[[f64; 3]]| {
        // sample along the line between the strokes, leaving a radius at both ends
        let (first, last) = (line[0], *line.last().unwrap());
        let len = dist3(first, last);
        let n = 400;
        let mut lo = f64::MAX;
        let mut hi: f64 = 0.0;
        for i in 0..=n {
            let s = i as f64 / n as f64;
            let at = [0, 1, 2].map(|k| first[k] + s * (last[k] - first[k]));
            let from_end = (s * len).min((1.0 - s) * len);
            if from_end < FOLD_RADIUS {
                continue;
            }
            let l = fold_lift(at, all);
            lo = lo.min(l);
            hi = hi.max(l);
        }
        lo / hi
    };
    for line in &lines {
        let r = ridge(line, line);
        assert!(r > 0.9, "the ridge varies between {r} and 1 of its top");
    }
    // the same lines with the old spacing are far from level: the test can tell
    let old = fold_centres_with(20.0 / 7.0);
    assert!(ridge(&old[2], &old[2]) < 0.3);
    // 2. the skin does what the formula says: every point of the +X face, away from the rim,
    // rises by the sum of the strokes (computed here, point by point)
    let dir = scratch("imp-wing");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let doc = make_part(
        &mut c,
        "imp_wing",
        json!({"kind": "box", "a": 1.5, "b": 26.0, "c": 22.0, "centred": true, "body_name": "Wing"}),
    );
    skin(&mut c, &doc, "Skin", 48);
    layer(&mut c, &doc, "Folds", "keep_proportions");
    let get = |c: &mut Client| -> Vec<[f64; 3]> {
        let m = c.ok("sculpt_mesh", json!({"doc": doc, "include_mesh": true}));
        m["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| [0, 1, 2].map(|k| p[k].as_f64().unwrap()))
            .collect()
    };
    let before = get(&mut c);
    let folds: Vec<_> = all.iter().map(|p| (*p, FOLD_RADIUS, FOLD_DEPTH)).collect();
    draw_many(&mut c, &doc, "Folds", &folds);
    let after = get(&mut c);
    let steps_made = c.ok("sculpt_list", json!({"doc": doc}));
    assert_eq!(
        steps_made["sculpts"][0]["layers"][0]["strokes"],
        json!(all.len())
    );
    let mut checked = 0;
    let mut lifted = 0;
    for (b, a) in before.iter().zip(&after) {
        if (b[0] - 0.75).abs() > 1e-9 || b[1].abs() > 12.0 || b[2].abs() > 10.0 {
            continue;
        }
        let want = fold_lift(*b, &all);
        assert!(
            (a[0] - b[0] - want).abs() < 1e-6,
            "{b:?}: {} against {want}",
            a[0] - b[0]
        );
        checked += 1;
        if want > 0.3 {
            lifted += 1;
        }
    }
    assert!(
        checked > 300 && lifted > 60,
        "{checked} checked, {lifted} lifted"
    );
    c.finish();
}

#[test]
#[ignore = "writes examples/imp"]
fn write_the_imp_example() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/imp");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let (mut c, asm, scales) = build(&dir);
    eprintln!("{scales} scales");
    c.ok(
        "document_save",
        json!({"doc": asm, "path": "Imp", "overwrite": true}),
    );
    let out = |n: &str| dir.join(n).to_string_lossy().into_owned();
    picture(
        &mut c,
        &asm,
        [70.0, -95.0, 55.0],
        [0.0, 8.0, 14.0],
        &out("imp_three_quarter.png"),
    );
    picture(
        &mut c,
        &asm,
        [0.0, 100.0, 40.0],
        [0.0, 22.0, 24.0],
        &out("imp_face.png"),
    );
    assert!(c.finish().success());
}
