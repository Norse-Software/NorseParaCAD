#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A dragon, built the way an agent builds anything: only through the commands. Parametric
//! parts (body, neck, head, jaw, tail, wing, horn, spine, leg links, foot, claw) are made and
//! saved as documents of their own, placed in one assembly and held to each other with joints
//! and mates. Global parameters (`scale`, `wingspan`, `tail_length` ...) are set in every part,
//! so the whole animal can be resized and rebuilt.
//!
//! The animal stands along +Y (the head end), is symmetric in X (right is +X) and has Z up.
//! The tests work every number out from the parameters with formulas written here, and the
//! `#[ignore]`d generator writes the finished project into `examples/dragon/`.
//!
//! Design values (at `scale` 1, millimetres): body 800 long and 300 across, neck reaching 400
//! forward and 200 up in an S-curve, head 260, tail 600 tapering to a tenth, wings 2400 across.

mod common;

use std::collections::BTreeMap;
use std::f64::consts::{PI, TAU};
use std::path::Path;

use common::{Client, scratch};
use serde_json::{Value, json};

// ----------------------------------------------------------------------------- helpers

type Sk = (i64, i64); // sketch id, its origin point

/// The global parameters, as design values at scale 1. Every part receives all of them (the
/// ones it does not use are harmless), so one call resizes the animal.
const GLOBALS: [(&str, &str); 13] = [
    ("scale", "1"),
    ("girth", "300"),
    ("body_length", "800"),
    ("neck_length", "400"),
    ("neck_rise", "200"),
    ("head_length", "260"),
    ("tail_length", "600"),
    ("tail_tip", "0.12"),
    ("wingspan", "2400"),
    ("spine_height", "45"),
    ("horn_length", "70"),
    ("leg_upper", "150"),
    ("leg_lower", "170"),
];

fn near(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol * a.abs().max(b.abs()).max(1.0)
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or_else(|| panic!("not a number: {v}"))
}

fn new_part(c: &mut Client, title: &str) -> String {
    let doc = c.ok("part_new", json!({"title": title}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for (name, expr) in GLOBALS {
        c.ok(
            "param_set",
            json!({"doc": doc, "name": name, "expression": expr, "unit": ""}),
        );
    }
    doc
}

fn param(c: &mut Client, doc: &str, name: &str, expr: &str) {
    c.ok(
        "param_set",
        json!({"doc": doc, "name": name, "expression": expr, "unit": ""}),
    );
}

fn sketch(c: &mut Client, doc: &str, plane: &str) -> Sk {
    let r = c.ok("sketch_new", json!({"doc": doc, "plane": plane}));
    (
        r["sketch"].as_i64().unwrap(),
        r["origin_point"].as_i64().unwrap(),
    )
}

fn dim(c: &mut Client, doc: &str, s: Sk, kind: &str, points: &[i64], expr: &str) {
    c.ok(
        "sketch_constrain",
        json!({"doc": doc, "sketch": s.0, "kind": kind, "points": points, "expression": expr}),
    );
}

/// Hold a sketch point at (x, y) measured from the sketch origin; each is an expression.
fn put(c: &mut Client, doc: &str, s: Sk, p: i64, x: &str, y: &str) {
    if x == "0" && y == "0" {
        c.ok(
            "sketch_constrain",
            json!({"doc": doc, "sketch": s.0, "kind": "coincident", "points": [s.1, p]}),
        );
    } else {
        dim(c, doc, s, "distance_x", &[s.1, p], x);
        dim(c, doc, s, "distance_y", &[s.1, p], y);
    }
}

/// A closed polygon whose corners are held by expressions, so it follows the parameters. It is
/// first drawn as a rough ring of points; the (linear) dimensions then move each corner.
fn poly(c: &mut Client, doc: &str, s: Sk, pts: &[(&str, &str)]) {
    let n = pts.len();
    let ring: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let a = TAU * i as f64 / n as f64;
            [100.0 * a.cos(), 100.0 * a.sin()]
        })
        .collect();
    let r = c.ok(
        "sketch_add_polyline",
        json!({"doc": doc, "sketch": s.0, "points": ring, "closed": true}),
    );
    let ids: Vec<i64> = r["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_i64().unwrap())
        .collect();
    assert_eq!(ids.len(), n, "{r}");
    for (id, (x, y)) in ids.iter().zip(pts) {
        put(c, doc, s, *id, x, y);
    }
}

/// A circle with its centre and radius held by expressions.
fn circle(c: &mut Client, doc: &str, s: Sk, at: (&str, &str), radius: &str) {
    let r = c.ok(
        "sketch_add_circle",
        json!({"doc": doc, "sketch": s.0, "center": [13.0, 7.0], "radius": 5.0}),
    );
    let p = r["points"][0].as_i64().unwrap();
    let e = r["entities"][0].as_i64().unwrap();
    put(c, doc, s, p, at.0, at.1);
    c.ok(
        "sketch_constrain",
        json!({"doc": doc, "sketch": s.0, "kind": "radius", "entities": [e], "expression": radius}),
    );
}

fn built(r: &Value) -> i64 {
    assert_eq!(r["built"], json!(true), "the feature did not build: {r}");
    r["feature"].as_i64().unwrap()
}

fn extrude(
    c: &mut Client,
    doc: &str,
    s: Sk,
    dist: &str,
    extent: &str,
    op: &str,
    body: &str,
) -> i64 {
    let mut a =
        json!({"doc": doc, "sketch_id": s.0, "distance": dist, "extent": extent, "operation": op});
    if !body.is_empty() {
        a["body_name"] = json!(body);
    }
    built(&c.ok("feature_add_extrude", a))
}

fn revolve_y(c: &mut Client, doc: &str, s: Sk, body: &str) -> i64 {
    built(&c.ok(
        "feature_add_revolve",
        json!({"doc": doc, "sketch_id": s.0, "axis": "Y", "body_name": body}),
    ))
}

/// A construction plane `offset` (an expression) along the normal of `base`.
fn plane(c: &mut Client, doc: &str, name: &str, base: &str, offset: &str) {
    c.ok(
        "feature_add_workplane",
        json!({"doc": doc, "name": name, "base": base, "offset": offset}),
    );
}

/// Volume of each body of a part, by name, and the total.
fn volumes(c: &mut Client, doc: &str) -> (BTreeMap<String, f64>, f64) {
    let m = c.ok("part_measure", json!({"doc": doc}));
    let by_name = m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| (b["name"].as_str().unwrap().to_owned(), f(&b["volume"])))
        .collect();
    (by_name, f(&m["total_volume"]))
}

/// Colour a part, as the assembly pictures show it (`#rrggbb`).
fn paint(c: &mut Client, doc: &str, hex: &str) {
    c.ok(
        "part_set_appearance",
        json!({"doc": doc, "appearance": hex}),
    );
}

/// Colour one body of a part, as a picture of the part alone shows it.
fn paint_body(c: &mut Client, doc: &str, body: &str, hex: &str) {
    let rgb: Vec<u32> = (0..3)
        .map(|i| u32::from_str_radix(&hex[1 + 2 * i..3 + 2 * i], 16).unwrap())
        .collect();
    c.ok(
        "part_set_surface",
        json!({"doc": doc, "body": body, "colour": rgb, "gloss": 0.25}),
    );
}

fn save(c: &mut Client, doc: &str, name: &str) {
    c.ok(
        "document_save",
        json!({"doc": doc, "path": name, "overwrite": true}),
    );
}

/// Area of a polygon from its corners, by the shoelace formula.
fn area(p: &[(f64, f64)]) -> f64 {
    let n = p.len();
    (0..n)
        .map(|i| p[i].0 * p[(i + 1) % n].1 - p[(i + 1) % n].0 * p[i].1)
        .sum::<f64>()
        .abs()
        / 2.0
}

/// Volume of a cone frustum: radii `a` and `b`, height `h`.
fn frustum(a: f64, b: f64, h: f64) -> f64 {
    PI * h / 3.0 * (a * a + a * b + b * b)
}

// ----------------------------------------------------------------------------- the parts

/// The volumes measured on the parts while they were built, for the tests to compare with
/// formulas.
#[derive(Default)]
struct Measured {
    body_core: f64,
    body_full: f64,
    neck: f64,
    head_core: f64,
    head_full: f64,
    jaw: f64,
    tail: f64,
    membrane: f64,
    horn: f64,
    spine: f64,
    upper: f64,
    lower: f64,
    foot: f64,
    claw: f64,
}

struct Parts {
    docs: BTreeMap<&'static str, String>,
    m: Measured,
}

fn build_body(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon body");
    // the torso: a barrel with tapering ends, turned about the Y axis
    let s = sketch(c, &d, "XY");
    poly(
        c,
        &d,
        s,
        &[
            ("0", "0"),
            ("girth*scale/4", "0"),
            ("girth*scale/2", "body_length*scale/4"),
            ("girth*scale/2", "body_length*scale*3/4"),
            ("girth*scale/4", "body_length*scale"),
            ("0", "body_length*scale"),
        ],
    );
    revolve_y(c, &d, s, "Torso");
    m.body_core = volumes(c, &d).1;

    // shoulder pins (along Y) on a web, for the wings; the right one first, then mirrored
    plane(c, &d, "ShoulderPlane", "XZ", "-0.65*body_length*scale");
    let web = sketch(c, &d, "ShoulderPlane");
    poly(
        c,
        &d,
        web,
        &[
            ("girth*scale*0.3", "70*scale-18*scale"),
            ("girth*scale/2+25*scale", "70*scale-18*scale"),
            ("girth*scale/2+25*scale", "70*scale+18*scale"),
            ("girth*scale*0.3", "70*scale+18*scale"),
        ],
    );
    let f_web = extrude(c, &d, web, "100*scale", "symmetric", "join", "");
    let pin = sketch(c, &d, "ShoulderPlane");
    circle(
        c,
        &d,
        pin,
        ("girth*scale/2+25*scale", "70*scale"),
        "18*scale",
    );
    let f_pin = extrude(c, &d, pin, "100*scale", "symmetric", "join", "");

    // hip axles (along X, through the body), a hind and a fore one
    let ax = sketch(c, &d, "YZ");
    circle(
        c,
        &d,
        ax,
        ("body_length*scale*0.28", "-45*scale"),
        "16*scale",
    );
    circle(
        c,
        &d,
        ax,
        ("body_length*scale*0.72", "-45*scale"),
        "16*scale",
    );
    extrude(c, &d, ax, "girth*scale+60*scale", "symmetric", "join", "");

    // a low ridge along the back with a flat top, where the spines stand
    plane(c, &d, "RidgeBase", "XY", "girth*scale/2-15*scale");
    let rg = sketch(c, &d, "RidgeBase");
    poly(
        c,
        &d,
        rg,
        &[
            ("-20*scale", "body_length*scale*0.12"),
            ("20*scale", "body_length*scale*0.12"),
            ("20*scale", "body_length*scale*0.88"),
            ("-20*scale", "body_length*scale*0.88"),
        ],
    );
    extrude(c, &d, rg, "21*scale", "distance", "join", "");

    // the other shoulder
    built(&c.ok(
        "feature_add_mirror",
        json!({"doc": d, "plane": "YZ", "scope": "features", "parents": [f_web, f_pin]}),
    ));
    m.body_full = volumes(c, &d).1;
    paint(c, &d, "#3f7d4a");
    save(c, &d, "body");
    d
}

fn build_neck(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon neck");
    param(c, &d, "nth", "2*atan(neck_rise/neck_length)"); // each of the two arcs turns this much
    param(c, &d, "nR", "neck_length*scale/(2*sin(nth))"); // and has this radius
    // the path: two tangent arcs, an S that leaves the body level and arrives level, higher up
    let path = sketch(c, &d, "YZ");
    let (a, h) = (400.0f64, 200.0f64);
    let th = 2.0 * (h / a).atan();
    let r = a / (2.0 * th.sin());
    let deg = th.to_degrees();
    let a1 = c.ok(
        "sketch_add_arc",
        json!({"doc": d, "sketch": path.0, "center": [0.0, r], "radius": r,
               "start_deg": -90.0, "end_deg": -90.0 + deg}),
    );
    let a2 = c.ok(
        "sketch_add_arc",
        json!({"doc": d, "sketch": path.0, "center": [a, h - r], "radius": r,
               "start_deg": 90.0, "end_deg": 90.0 + deg}),
    );
    let pt = |v: &Value, i: usize| v["points"][i].as_i64().unwrap();
    // arc points are [centre, start, end]; the second arc ends where the first does
    assert_eq!(pt(&a1, 2), pt(&a2, 2), "the arcs share a point: {a1} {a2}");
    put(c, &d, path, pt(&a1, 0), "0", "nR");
    dim(
        c,
        &d,
        path,
        "distance_x",
        &[path.1, pt(&a1, 2)],
        "nR*sin(nth)",
    );
    put(
        c,
        &d,
        path,
        pt(&a2, 0),
        "neck_length*scale",
        "neck_rise*scale-nR",
    );
    put(
        c,
        &d,
        path,
        pt(&a2, 1),
        "neck_length*scale",
        "neck_rise*scale",
    );
    let prof = sketch(c, &d, "XZ");
    circle(c, &d, prof, ("0", "0"), "girth*scale/4");
    built(&c.ok(
        "feature_add_sweep",
        json!({"doc": d, "sketch_id": prof.0, "path_id": path.0, "body_name": "Neck"}),
    ));
    m.neck = volumes(c, &d).1;
    paint(c, &d, "#4a8f55");
    save(c, &d, "neck");
    d
}

fn build_head(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon head");
    param(c, &d, "lh", "head_length*scale");
    let s = sketch(c, &d, "XY");
    poly(
        c,
        &d,
        s,
        &[
            ("0", "0"),
            ("girth*scale/4", "0"),
            ("girth*scale*0.29", "0.2*lh"),
            ("girth*scale*0.2", "0.6*lh"),
            ("girth*scale*0.1", "lh"),
            ("0", "lh"),
        ],
    );
    revolve_y(c, &d, s, "Skull");
    m.head_core = volumes(c, &d).1;
    // the jaw hinge: a pin along X on a thin fin below the skull
    let pin = sketch(c, &d, "YZ");
    circle(c, &d, pin, ("0.18*lh", "-98*scale"), "12*scale");
    extrude(c, &d, pin, "120*scale", "symmetric", "join", "");
    let fin = sketch(c, &d, "YZ");
    poly(
        c,
        &d,
        fin,
        &[
            ("0.18*lh-14*scale", "-98*scale"),
            ("0.18*lh+14*scale", "-98*scale"),
            ("0.18*lh+14*scale", "-60*scale"),
            ("0.18*lh-14*scale", "-60*scale"),
        ],
    );
    extrude(c, &d, fin, "20*scale", "symmetric", "join", "");
    // four posts on the crown for the horns, a body of their own so that the skull changing
    // shape does not disturb the circles the horns stand on
    plane(c, &d, "CrownPlane", "XY", "50*scale");
    let bs = sketch(c, &d, "CrownPlane");
    for (i, (x, y)) in [
        ("38*scale", "50*scale"),
        ("-38*scale", "50*scale"),
        ("38*scale", "95*scale"),
        ("-38*scale", "95*scale"),
    ]
    .into_iter()
    .enumerate()
    {
        let r = c.ok(
            "sketch_add_circle",
            json!({"doc": d, "sketch": bs.0, "center": [60.0 * (i as f64 - 1.5), 20.0 * (i as f64) + 30.0], "radius": 5.0}),
        );
        let p = r["points"][0].as_i64().unwrap();
        let e = r["entities"][0].as_i64().unwrap();
        put(c, &d, bs, p, x, y);
        c.ok(
            "sketch_constrain",
            json!({"doc": d, "sketch": bs.0, "kind": "radius", "entities": [e], "expression": "14*scale"}),
        );
    }
    extrude(c, &d, bs, "35*scale", "distance", "new", "HornPosts");
    m.head_full = volumes(c, &d).1;
    paint(c, &d, "#4a8f55");
    save(c, &d, "head");
    d
}

fn build_jaw(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon jaw");
    param(c, &d, "jl", "0.79*head_length*scale");
    let s = sketch(c, &d, "YZ");
    poly(
        c,
        &d,
        s,
        &[
            ("-28*scale", "-26*scale"),
            ("-28*scale", "30*scale"),
            ("jl", "62*scale"),
            ("jl", "40*scale"),
            ("0.5*jl", "-26*scale"),
        ],
    );
    circle(c, &d, s, ("0", "0"), "12*scale");
    extrude(c, &d, s, "70*scale", "symmetric", "join", "Jaw");
    m.jaw = volumes(c, &d).1;
    paint(c, &d, "#6b3f2a");
    save(c, &d, "jaw");
    d
}

fn build_tail(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon tail");
    let root = sketch(c, &d, "XZ");
    circle(c, &d, root, ("0", "0"), "girth*scale/4");
    plane(c, &d, "TailEnd", "XZ", "tail_length*scale"); // the XZ normal points to -Y
    let tip = sketch(c, &d, "TailEnd");
    circle(c, &d, tip, ("0", "0"), "girth*scale/4*tail_tip");
    built(&c.ok(
        "feature_add_loft",
        json!({"doc": d, "sections": [root.0, tip.0], "ruled": true, "body_name": "Tail"}),
    ));
    m.tail = volumes(c, &d).1;
    paint(c, &d, "#3f7d4a");
    save(c, &d, "tail");
    d
}

/// A wing in its own frame: the shoulder pin hole at the origin, the arm out along +X, the
/// trailing edge towards -Y. `wl` is how far its tip reaches from the hole.
fn build_wing(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon wing");
    // The wing reaches `wingspan/2 - girth/2` from the body's side; the hinge is 25 out from it.
    param(c, &d, "wl", "(wingspan-girth)/2*scale-25*scale");
    param(c, &d, "hw", "12*scale");
    let hub = sketch(c, &d, "XZ");
    circle(c, &d, hub, ("0", "0"), "30*scale");
    extrude(c, &d, hub, "60*scale", "symmetric", "join", "WingBones");

    // the membrane first as its own body (a thin plate with scalloped edge)
    let fr: [(f64, f64); 9] = [
        (0.0, 0.0),
        (0.38, 0.12),
        (1.0, -0.10),
        (0.88, -0.22),
        (0.80, -0.45),
        (0.64, -0.40),
        (0.52, -0.62),
        (0.28, -0.40),
        (0.0, -0.40),
    ];
    let ex: Vec<(String, String)> = fr
        .iter()
        .map(|(x, y)| (format!("{x}*wl"), format!("{y}*wl")))
        .collect();
    let pts: Vec<(&str, &str)> = ex.iter().map(|(x, y)| (x.as_str(), y.as_str())).collect();
    let ms = sketch(c, &d, "XY");
    poly(c, &d, ms, &pts);
    extrude(c, &d, ms, "4*scale", "symmetric", "new", "Membrane");

    // the bones: arm, and three fingers from the wrist, each a thin slanted bar
    let w = (0.38, 0.12);
    type Bone = ((f64, f64), (f64, f64), bool);
    let bones: [Bone; 4] = [
        ((0.0, 0.0), w, false),
        (w, (1.0, -0.10), false),
        (w, (0.80, -0.45), true),
        (w, (0.52, -0.62), true),
    ];
    for (p, q, across_x) in bones {
        // the bar is as wide as `hw` either side of its centre line, along X or along Y
        let corner = |pt: (f64, f64), sign: &str| {
            let (x, y) = (format!("{}*wl", pt.0), format!("{}*wl", pt.1));
            if across_x {
                (format!("{x}{sign}hw"), y)
            } else {
                (x, format!("{y}{sign}hw"))
            }
        };
        let cs = [
            corner(p, "-"),
            corner(q, "-"),
            corner(q, "+"),
            corner(p, "+"),
        ];
        let pts: Vec<(&str, &str)> = cs.iter().map(|(x, y)| (x.as_str(), y.as_str())).collect();
        let bs = sketch(c, &d, "XY");
        poly(c, &d, bs, &pts);
        extrude(c, &d, bs, "14*scale", "symmetric", "join", "WingBones");
    }
    // the hole for the shoulder pin, along Y through the hub
    let hole = sketch(c, &d, "XZ");
    circle(c, &d, hole, ("0", "0"), "18*scale");
    extrude(c, &d, hole, "100*scale", "symmetric", "cut", "");
    let (by, _) = volumes(c, &d);
    m.membrane = by["Membrane"];
    paint(c, &d, "#9a4a3a");
    paint_body(c, &d, "WingBones", "#2f5d38");
    paint_body(c, &d, "Membrane", "#a0463c");
    save(c, &d, "wing");
    d
}

fn build_horn(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon horn");
    built(&c.ok(
        "feature_add_primitive",
        json!({"doc": d, "kind": "cone", "a": "14*scale", "b": "2*scale", "c": "horn_length*scale",
               "operation": "new", "body_name": "Horn"}),
    ));
    m.horn = volumes(c, &d).1;
    paint(c, &d, "#e8dcc0");
    save(c, &d, "horn");
    d
}

fn build_spine(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon spine");
    let s = sketch(c, &d, "YZ");
    poly(
        c,
        &d,
        s,
        &[("0", "0"), ("0", "spine_height*scale"), ("-50*scale", "0")],
    );
    extrude(c, &d, s, "12*scale", "symmetric", "join", "Spine");
    m.spine = volumes(c, &d).1;
    paint(c, &d, "#e8dcc0");
    save(c, &d, "spine");
    d
}

/// The measures of a leg link (millimetres at scale 1).
#[derive(Clone, Copy)]
struct Link<'a> {
    /// The part's name and the parameter that says how long the link is.
    name: &'a str,
    half_w: f64,
    hole: f64,
    pin: f64,
    thick: f64,
    pin_len: f64,
    colour: &'a str,
}

/// A leg link: a flat bar with a hole at its top end (the joint to the part above) and a pin
/// across its lower end (the joint to the part below).
fn build_link(c: &mut Client, l: &Link) -> (String, f64) {
    let Link {
        name,
        half_w,
        hole,
        pin,
        thick,
        pin_len,
        colour,
    } = *l;
    let len = name;
    let d = new_part(c, &format!("Dragon {name}"));
    let hw = format!("{half_w}*scale");
    let s = sketch(c, &d, "YZ");
    poly(
        c,
        &d,
        s,
        &[
            (&format!("-{hw}"), &format!("-{len}*scale-{half_w}*scale")),
            (&hw, &format!("-{len}*scale-{half_w}*scale")),
            (&hw, &format!("{half_w}*scale")),
            (&format!("-{hw}"), &format!("{half_w}*scale")),
        ],
    );
    circle(c, &d, s, ("0", "0"), &format!("{hole}*scale"));
    extrude(
        c,
        &d,
        s,
        &format!("{thick}*scale"),
        "symmetric",
        "join",
        name,
    );
    let p = sketch(c, &d, "YZ");
    circle(
        c,
        &d,
        p,
        ("0", &format!("-{len}*scale")),
        &format!("{pin}*scale"),
    );
    extrude(
        c,
        &d,
        p,
        &format!("{pin_len}*scale"),
        "symmetric",
        "join",
        "",
    );
    let v = volumes(c, &d).1;
    paint(c, &d, colour);
    save(c, &d, name);
    (d, v)
}

fn build_foot(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon foot");
    let s = sketch(c, &d, "YZ");
    poly(
        c,
        &d,
        s,
        &[
            ("-30*scale", "-30*scale"),
            ("80*scale", "-30*scale"),
            ("80*scale", "0"),
            ("40*scale", "22*scale"),
            ("-30*scale", "22*scale"),
        ],
    );
    circle(c, &d, s, ("0", "0"), "11*scale");
    extrude(c, &d, s, "60*scale", "symmetric", "join", "Foot");
    m.foot = volumes(c, &d).1;
    paint(c, &d, "#6b3f2a");
    save(c, &d, "foot");
    d
}

fn build_claw(c: &mut Client, m: &mut Measured) -> String {
    let d = new_part(c, "Dragon claw");
    let s = sketch(c, &d, "YZ");
    poly(
        c,
        &d,
        s,
        &[("0", "0"), ("0", "28*scale"), ("40*scale", "0")],
    );
    extrude(c, &d, s, "12*scale", "symmetric", "join", "Claw");
    m.claw = volumes(c, &d).1;
    paint(c, &d, "#e8dcc0");
    save(c, &d, "claw");
    d
}

fn build_parts(c: &mut Client) -> Parts {
    let mut m = Measured::default();
    let mut docs = BTreeMap::new();
    docs.insert("body", build_body(c, &mut m));
    docs.insert("neck", build_neck(c, &mut m));
    docs.insert("head", build_head(c, &mut m));
    docs.insert("jaw", build_jaw(c, &mut m));
    docs.insert("tail", build_tail(c, &mut m));
    docs.insert("wing", build_wing(c, &mut m));
    docs.insert("horn", build_horn(c, &mut m));
    docs.insert("spine", build_spine(c, &mut m));
    let (d, v) = build_link(
        c,
        &Link {
            name: "leg_upper",
            half_w: 22.0,
            hole: 16.0,
            pin: 13.0,
            thick: 28.0,
            pin_len: 84.0,
            colour: "#3f7d4a",
        },
    );
    docs.insert("leg_upper", d);
    m.upper = v;
    let (d, v) = build_link(
        c,
        &Link {
            name: "leg_lower",
            half_w: 18.0,
            hole: 13.0,
            pin: 11.0,
            thick: 28.0,
            pin_len: 84.0,
            colour: "#4a8f55",
        },
    );
    docs.insert("leg_lower", d);
    m.lower = v;
    docs.insert("foot", build_foot(c, &mut m));
    docs.insert("claw", build_claw(c, &mut m));
    Parts { docs, m }
}

// ----------------------------------------------------------------------------- the assembly

fn face(occ: &str, filter: Value) -> Value {
    json!({"occurrence": occ, "face": {"where": filter}})
}

fn face_near(occ: &str, p: [f64; 3]) -> Value {
    json!({"occurrence": occ, "face": {"near": p}})
}

/// A circular edge of radius `r` whose centre has `value` on `axis`.
fn ring(occ: &str, r: f64, axis: &str, value: f64) -> Value {
    json!({"occurrence": occ, "edge": {"where":
        {"type": "circle", "radius": r, "at": {"axis": axis, "value": value, "tolerance": 1.0}}}})
}

/// A circular edge of radius `r` whose centre is at `p` (it is found by a point on the circle).
fn ring_at(occ: &str, r: f64, p: [f64; 3]) -> Value {
    json!({"occurrence": occ, "edge": {"where":
        {"type": "circle", "radius": r, "near": [p[0] + r, p[1], p[2]], "within": 0.5}}})
}

fn cyl(occ: &str, r: f64) -> Value {
    face(occ, json!({"type": "cylinder", "radius": r}))
}

fn plane_facing(occ: &str, facing: &str) -> Value {
    face(occ, json!({"type": "plane", "facing": facing}))
}

struct Asm<'a> {
    c: &'a mut Client,
    doc: String,
}

impl Asm<'_> {
    fn place(&mut self, file: &str, name: &str, pos: [f64; 3]) {
        self.c.ok(
            "assembly_place",
            json!({"doc": self.doc, "path": format!("{file}.sforge"), "name": name, "position": pos}),
        );
    }

    fn constrain(&mut self, kind: &str, a: Value, b: Value, offset: Value, flip: bool) -> Value {
        let r = self.c.ok(
            "assembly_constrain",
            json!({"doc": self.doc, "kind": kind, "a": a, "b": b, "offset": offset, "flip": flip}),
        );
        assert_eq!(r["report"]["ok"], json!(true), "{kind}: {r}");
        r
    }

    fn joint(
        &mut self,
        kind: &str,
        a: Value,
        b: Value,
        name: &str,
        limits: Option<(f64, f64)>,
    ) -> i64 {
        let mut args =
            json!({"doc": self.doc, "kind": kind, "a": a, "b": b, "name": name, "offset": 0.0});
        if let Some((lo, hi)) = limits {
            args["limits"] = json!({"min": lo, "max": hi});
        }
        let r = self.c.ok("assembly_joint", args);
        assert_eq!(r["report"]["ok"], json!(true), "{name}: {r}");
        r["joint"].as_i64().unwrap()
    }
}

/// For a look while developing: where every component is.
#[allow(dead_code)]
fn show(info: &Value) {
    eprintln!("report: {}", info["report"]["message"]);
    for o in info["occurrences"].as_array().unwrap() {
        let r = |v: &Value| {
            v.as_array()
                .unwrap()
                .iter()
                .map(|x| format!("{:.1}", f(x)))
                .collect::<Vec<_>>()
                .join(",")
        };
        eprintln!(
            "{:10} at [{}] turn {:.1} about [{}] box [{}] .. [{}]",
            o["name"].as_str().unwrap(),
            r(&o["placement"]["position"]),
            f(&o["placement"]["rotation"]["angle_deg"]),
            r(&o["placement"]["rotation"]["axis"]),
            r(&o["bbox"]["min"]),
            r(&o["bbox"]["max"]),
        );
    }
}

fn occurrence<'a>(info: &'a Value, name: &str) -> &'a Value {
    info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap_or_else(|| panic!("no occurrence {name}"))
}

fn bbox_of(info: &Value, name: &str) -> ([f64; 3], [f64; 3]) {
    let b = &occurrence(info, name)["bbox"];
    (
        [0, 1, 2].map(|i| f(&b["min"][i])),
        [0, 1, 2].map(|i| f(&b["max"][i])),
    )
}

/// The joints and mates of one leg: hip, knee and ankle turn about X; the first claw stands
/// on the front of the foot, and the other two are a pattern of it. `side` is 1 for the right
/// of the animal and -1 for the left (the left leg is a mirror image of the right one, so
/// its claws step the other way round).
fn leg_constraints(a: &mut Asm, tag: &str, y_hip: f64, side: f64) {
    let (up, lo, ft, cl) = (
        format!("upper_{tag}"),
        format!("lower_{tag}"),
        format!("foot_{tag}"),
        format!("claw_{tag}"),
    );
    a.joint(
        "revolute",
        face_near("body", [side * 165.0, y_hip, -45.0 + 16.0]),
        cyl(&up, 16.0),
        &format!("Hip_{tag}"),
        Some((-40.0, 40.0)),
    );
    // each pin sticks out of its bar both ways; the knee takes the one on the +X side of the
    // upper leg and the ankle the one on the -X side of the lower leg, so the foot ends up in line
    // with the upper leg again and the lower leg stands beside it
    a.joint(
        "revolute",
        face_near(&up, [28.0, 13.0, -150.0]),
        cyl(&lo, 13.0),
        &format!("Knee_{tag}"),
        Some((-10.0, 70.0)),
    );
    a.joint(
        "revolute",
        face_near(&lo, [-28.0, 11.0, -170.0]),
        cyl(&ft, 11.0),
        &format!("Ankle_{tag}"),
        Some((-40.0, 40.0)),
    );
    a.constrain(
        "mate",
        plane_facing(&ft, "back"),
        plane_facing(&cl, "front"),
        json!(0),
        false,
    );
    a.constrain(
        "flush",
        plane_facing(&ft, "bottom"),
        plane_facing(&cl, "bottom"),
        json!(0),
        false,
    );
    a.constrain(
        "flush",
        plane_facing(&ft, "left"),
        plane_facing(&cl, "left"),
        json!("-4*scale"),
        false,
    );
    a.c.ok(
        "assembly_pattern",
        json!({"doc": a.doc, "component": cl, "mode": "rectangular", "count1": 3, "spacing1": 20.0,
               "direction1": if side > 0.0 { "x" } else { "-x" }, "name": format!("claws_{tag}")}),
    );
}

/// A right leg placed, constrained, and mirrored to the left with its own constraints.
fn legs(a: &mut Asm, which: &str, y_hip: f64) {
    let (tr, tl) = (format!("{which}r"), format!("{which}l"));
    a.place("leg_upper", &format!("upper_{tr}"), [160.0, y_hip, -45.0]);
    a.place("leg_lower", &format!("lower_{tr}"), [188.0, y_hip, -195.0]);
    a.place("foot", &format!("foot_{tr}"), [160.0, y_hip, -365.0]);
    a.place("claw", &format!("claw_{tr}"), [140.0, y_hip + 80.0, -395.0]);
    leg_constraints(a, &tr, y_hip, 1.0);
    let names: Vec<String> = ["upper", "lower", "foot", "claw"]
        .iter()
        .map(|n| format!("{n}_{tr}"))
        .collect();
    let m = a.c.ok(
        "assembly_mirror_components",
        json!({"doc": a.doc, "components": names, "plane": "YZ"}),
    );
    for (n, pair) in ["upper", "lower", "foot", "claw"]
        .iter()
        .zip(m["mirrored"].as_array().unwrap())
    {
        a.c.ok(
            "assembly_set_component",
            json!({"doc": a.doc, "occurrence": pair["mirror"], "name": format!("{n}_{tl}")}),
        );
    }
    leg_constraints(a, &tl, y_hip, -1.0);
}

fn build_assembly(c: &mut Client, _p: &Parts) -> String {
    let doc = c.ok("assembly_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "param_set",
        json!({"doc": doc, "name": "scale", "expression": "1", "unit": ""}),
    );
    c.ok(
        "param_set",
        json!({"doc": doc, "name": "spine_count", "expression": "7", "unit": ""}),
    );
    let mut a = Asm {
        c,
        doc: doc.clone(),
    };
    a.place("body", "body", [0.0, 0.0, 0.0]);
    a.place("neck", "neck", [0.0, 800.0, 0.0]);
    a.place("head", "head", [0.0, 1200.0, 200.0]);
    a.place("tail", "tail", [0.0, 0.0, 0.0]);
    a.place("jaw", "jaw", [0.0, 1200.0 + 0.18 * 260.0, 102.0]);
    // the body to the neck, the neck to the head and the tail to the body: each pair of
    // circles (the same size, on the same axis) is put together
    a.constrain(
        "insert",
        ring("body", 75.0, "y", 800.0),
        ring("neck", 75.0, "y", 0.0),
        json!(0),
        false,
    );
    a.constrain(
        "insert",
        ring("neck", 75.0, "y", 400.0),
        ring("head", 75.0, "y", 0.0),
        json!(0),
        false,
    );
    a.constrain(
        "insert",
        ring("body", 75.0, "y", 0.0),
        ring("tail", 75.0, "y", 0.0),
        json!(0),
        false,
    );
    // the jaw hangs on the pin under the skull and may open 45 degrees (a positive turn: the pin
    // runs along -X)
    a.joint(
        "revolute",
        cyl("head", 12.0),
        cyl("jaw", 12.0),
        "JawHinge",
        Some((-2.0, 45.0)),
    );
    // the wings: the right one on its shoulder pin, then its mirror image on the left pin
    a.place("wing", "wing_r", [175.0, 0.65 * 800.0, 70.0]);
    a.joint(
        "revolute",
        face_near("body", [193.0, 520.0, 70.0]),
        cyl("wing_r", 18.0),
        "ShoulderRight",
        Some((-80.0, 60.0)),
    );
    let m = a.c.ok(
        "assembly_mirror_components",
        json!({"doc": a.doc, "components": ["wing_r"], "plane": "YZ"}),
    );
    let left = m["mirrored"][0]["mirror"].as_str().unwrap().to_owned();
    a.c.ok(
        "assembly_set_component",
        json!({"doc": a.doc, "occurrence": left, "name": "wing_l"}),
    );
    a.joint(
        "revolute",
        face_near("body", [-193.0, 520.0, 70.0]),
        cyl("wing_l", 18.0),
        "ShoulderLeft",
        Some((-60.0, 80.0)),
    );
    // horns on the crown posts, two in a row (a pattern) on each side (which way
    // round they stand is read from the circles: the horn goes away from the post)
    a.place("horn", "horn_r", [38.0, 1250.0, 285.0]);
    a.constrain(
        "insert",
        ring_at("head", 14.0, [38.0, 50.0, 85.0]),
        ring("horn_r", 14.0, "z", 0.0),
        json!(0),
        false,
    );
    let m = a.c.ok(
        "assembly_mirror_components",
        json!({"doc": a.doc, "components": ["horn_r"], "plane": "YZ"}),
    );
    let left = m["mirrored"][0]["mirror"].as_str().unwrap().to_owned();
    a.c.ok(
        "assembly_set_component",
        json!({"doc": a.doc, "occurrence": left, "name": "horn_l"}),
    );
    a.constrain(
        "insert",
        ring_at("head", 14.0, [-38.0, 50.0, 85.0]),
        ring("horn_l", 14.0, "z", 0.0),
        json!(0),
        false,
    );
    for h in ["horn_r", "horn_l"] {
        a.c.ok(
            "assembly_pattern",
            json!({"doc": a.doc, "component": h, "mode": "rectangular", "count1": 2,
                   "spacing1": 45.0, "direction1": "y", "name": format!("{h}_row")}),
        );
    }
    // the spines: one on the ridge of the back, repeated backwards
    a.place("spine", "spine_1", [0.0, 684.0, 156.0]);
    a.constrain(
        "mate",
        face(
            "body",
            json!({"type": "plane", "facing": "top", "at": {"axis": "z", "value": 156.0}}),
        ),
        plane_facing("spine_1", "bottom"),
        json!(0),
        false,
    );
    a.constrain(
        "flush",
        face(
            "body",
            json!({"type": "plane", "facing": "left", "at": {"axis": "x", "value": -20.0}}),
        ),
        plane_facing("spine_1", "left"),
        json!("-14*scale"),
        false,
    );
    a.constrain(
        "flush",
        face(
            "body",
            json!({"type": "plane", "facing": "back", "at": {"axis": "y", "value": 704.0}}),
        ),
        plane_facing("spine_1", "back"),
        json!("-20*scale"),
        false,
    );
    a.c.ok(
        "assembly_pattern",
        json!({"doc": a.doc, "component": "spine_1", "mode": "rectangular", "count1": 7,
               "spacing1": 55.0, "direction1": "-y", "name": "spine_row"}),
    );
    legs(&mut a, "h", 0.28 * 800.0);
    legs(&mut a, "f", 0.72 * 800.0);
    doc
}

// ----------------------------------------------------------------------------- tests

#[test]
fn the_parts_are_the_size_the_formulas_say() {
    let dir = scratch("dragon-parts");
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let p = build_parts(&mut c);
    let m = &p.m;
    let (r, lb, ln, lh) = (150.0f64, 800.0f64, 400.0f64, 260.0f64);

    // the barrel: two frusta (75 -> 150 over a quarter, the same at the other end) and a
    // cylinder over the middle half
    let body = 2.0 * frustum(r / 2.0, r, lb / 4.0) + PI * r * r * lb / 2.0;
    assert!(near(m.body_core, body, 1e-6), "{} {body}", m.body_core);
    assert!(
        m.body_full > m.body_core,
        "the pins and the ridge add material"
    );

    // the neck: a circle swept along an S of two arcs: volume = area x path length
    let (rise, run, rn) = (200.0f64, ln, r / 2.0);
    let th = 2.0 * (rise / run).atan();
    let arc_r = run / (2.0 * th.sin());
    let path = 2.0 * arc_r * th;
    assert!(
        near(m.neck, PI * rn * rn * path, 1e-4),
        "{} {}",
        m.neck,
        PI * rn * rn * path
    );

    // the skull: three frusta
    let (r0, r1, r2, r3) = (75.0, 87.0, 60.0, 30.0);
    let head = frustum(r0, r1, 0.2 * lh) + frustum(r1, r2, 0.4 * lh) + frustum(r2, r3, 0.4 * lh);
    assert!(near(m.head_core, head, 1e-6), "{} {head}", m.head_core);
    assert!(m.head_full > m.head_core);

    // the jaw: a polygon prism with a round hole
    let jl = 0.79 * lh;
    let poly = [
        (-28.0, -26.0),
        (-28.0, 30.0),
        (jl, 62.0),
        (jl, 40.0),
        (0.5 * jl, -26.0),
    ];
    let jaw = (area(&poly) - PI * 12.0 * 12.0) * 70.0;
    assert!(near(m.jaw, jaw, 1e-6), "{} {jaw}", m.jaw);

    // the tail: a frustum from the root radius to 12 percent of it
    let tail = frustum(75.0, 75.0 * 0.12, 600.0);
    assert!(near(m.tail, tail, 1e-6), "{} {tail}", m.tail);

    // the wing membrane: the scalloped polygon times 4 thick
    let wl = (2400.0 - 300.0) / 2.0 - 25.0;
    let fr = [
        (0.0, 0.0),
        (0.38, 0.12),
        (1.0, -0.10),
        (0.88, -0.22),
        (0.80, -0.45),
        (0.64, -0.40),
        (0.52, -0.62),
        (0.28, -0.40),
        (0.0, -0.40),
    ];
    let pts: Vec<(f64, f64)> = fr.iter().map(|(x, y)| (x * wl, y * wl)).collect();
    assert!(
        near(m.membrane, area(&pts) * 4.0, 1e-6),
        "{} {}",
        m.membrane,
        area(&pts) * 4.0
    );

    // horn: a cone 14 -> 2 over 70; spine: a right triangle 50 x 45 and 12 thick
    assert!(near(m.horn, frustum(14.0, 2.0, 70.0), 1e-6));
    assert!(near(m.spine, 0.5 * 50.0 * 45.0 * 12.0, 1e-6));

    // leg bar: 44 wide, (150 + 22) + 22 long, 28 thick, a hole of radius 16 and a pin of 13 that
    // sticks out 28 beyond each side (the part of it inside the bar is already counted)
    let upper = (44.0 * (150.0 + 44.0) - PI * 16.0 * 16.0) * 28.0 + 2.0 * 28.0 * PI * 13.0 * 13.0;
    assert!(near(m.upper, upper, 1e-6), "{} {upper}", m.upper);
    let lower = (36.0 * (170.0 + 36.0) - PI * 13.0 * 13.0) * 28.0 + 2.0 * 28.0 * PI * 11.0 * 11.0;
    assert!(near(m.lower, lower, 1e-6), "{} {lower}", m.lower);
    let foot_poly = [
        (-30.0, -30.0),
        (80.0, -30.0),
        (80.0, 0.0),
        (40.0, 22.0),
        (-30.0, 22.0),
    ];
    assert!(near(m.foot, (area(&foot_poly) - PI * 121.0) * 60.0, 1e-6));
    assert!(near(m.claw, 0.5 * 40.0 * 28.0 * 12.0, 1e-6));
    assert!(c.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}

// ----------------------------------------------------------------------------- the whole animal

/// A session with the dragon built in it: the parts as documents and files, the assembly open.
struct World {
    c: Client,
    parts: Parts,
    asm: String,
}

impl World {
    fn new(project: &Path) -> World {
        let mut c = Client::start(&["--project", project.to_str().unwrap()]);
        let parts = build_parts(&mut c);
        let asm = build_assembly(&mut c, &parts);
        World { c, parts, asm }
    }

    fn info(&mut self) -> Value {
        self.c.ok("assembly_info", json!({"doc": self.asm}))
    }

    /// The assembly builds with nothing wrong: every mate and joint is satisfied.
    fn check(&mut self, what: &str) -> Value {
        let info = self.info();
        assert_satisfied(&info, what);
        assert_joints(&mut self.c, &self.asm.clone(), what);
        info
    }

    fn measure(&mut self) -> Value {
        self.c.ok("assembly_measure", json!({"doc": self.asm}))
    }

    /// Set a global parameter in every part (the parts that do not use it do not care), and in
    /// the assembly when it has one of that name. One step to undo. The parts are saved after.
    fn set_global(&mut self, name: &str, expr: &str) {
        self.c.ok(
            "session_begin_group",
            json!({"label": format!("Set {name}")}),
        );
        let docs: Vec<String> = self.parts.docs.values().cloned().collect();
        for d in &docs {
            param(&mut self.c, d, name, expr);
        }
        if name == "scale" {
            param(&mut self.c, &self.asm.clone(), name, expr);
        }
        self.c.ok("session_end_group", json!({}));
        self.save_parts();
    }

    fn save_parts(&mut self) {
        let docs: Vec<(&str, String)> = self
            .parts
            .docs
            .iter()
            .map(|(k, v)| (*k, v.clone()))
            .collect();
        for (name, d) in docs {
            save(&mut self.c, &d, name);
        }
    }

    /// Turn on every part's own look of the wing: raise (negative for the right wing) the
    /// shoulder joints.
    fn drive(&mut self, joint: &str, value: f64) -> Value {
        self.c.ok(
            "assembly_drive_joint",
            json!({"doc": self.asm, "joint": joint, "value": value}),
        )
    }

    /// The whole animal and each of its parts as one measure of mass and centre of mass, with
    /// only the named components visible.
    fn centre_of_only(&mut self, names: &[&str]) -> Value {
        let info = self.info();
        let all: Vec<String> = info["occurrences"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o["name"].as_str().unwrap().to_owned())
            .collect();
        for n in &all {
            if !names.contains(&n.as_str()) {
                self.c.ok(
                    "assembly_set_component",
                    json!({"doc": self.asm, "occurrence": n, "visible": false}),
                );
            }
        }
        let m = self.measure();
        for n in &all {
            if !names.contains(&n.as_str()) {
                self.c.ok(
                    "assembly_set_component",
                    json!({"doc": self.asm, "occurrence": n, "visible": true}),
                );
            }
        }
        m
    }
}

/// Everything the assembly says it keeps: it built, nothing is missing, no constraint has an
/// error, every joint is intact.
fn assert_satisfied(info: &Value, what: &str) {
    assert_eq!(
        info["report"]["ok"],
        json!(true),
        "{what}: {}",
        info["report"]
    );
    assert_eq!(info["report"]["errors"], json!([]), "{what}");
    assert_eq!(info["report"]["missing"], json!([]), "{what}");
    // and every mate found its geometry again, rather than standing on what it remembered
    assert!(
        info["report"].get("stale").is_none(),
        "{what}: {}",
        info["report"]
    );
    for k in info["constraints"].as_array().unwrap() {
        assert!(k.get("error").is_none(), "{what}: {k}");
    }
}

/// Every joint says its constraints are intact.
fn assert_joints(c: &mut Client, asm: &str, what: &str) {
    let r = c.ok("assembly_joints", json!({"doc": asm}));
    let joints = r["joints"].as_array().unwrap();
    assert!(!joints.is_empty(), "{what}");
    for j in joints {
        assert_eq!(j["intact"], json!(true), "{what}: {j}");
    }
}

fn picture(
    c: &mut Client,
    asm: &str,
    eye: [f64; 3],
    target: [f64; 3],
    path: &str,
    size: (u32, u32),
    samples: u32,
) {
    c.ok("document_activate", json!({"doc": asm}));
    let r = c.ok(
        "view_render_realistic",
        json!({"width": size.0, "height": size.1, "samples": samples, "path": path, "overwrite": true,
               "view": {"eye": eye, "target": target}}),
    );
    assert!(r.to_string().contains(".png"), "{r}");
}

fn joint_value(info: &Value, name: &str) -> f64 {
    let j = info["joints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["name"] == name)
        .unwrap();
    f(&j["value"])
}

#[test]
fn the_dragon_follows_its_parameters_and_keeps_its_joints() {
    let dir = scratch("dragon");
    let mut w = World::new(&dir);
    let info = w.check("as built");
    assert_eq!(info["occurrences"].as_array().unwrap().len(), 42);

    // The small parts stand where the mates say. The spines stand on the flat of the ridge
    // (z = 156), 14 in from its side and 20 in from its back end (y = 704), then 55 apart; each
    // is 12 thick and 45 tall.
    for k in 0..7 {
        let name = if k == 0 {
            "spine_1".to_owned()
        } else {
            format!("spine_1:{k}")
        };
        let (lo, hi) = bbox_of(&info, &name);
        assert!(
            near(lo[0], -6.0, 1e-6) && near(hi[0], 6.0, 1e-6),
            "{name} is on the middle line"
        );
        assert!(
            near(hi[1], 684.0 - 55.0 * f64::from(k), 1e-6),
            "{name} back end {hi:?}"
        );
        assert!(
            near(lo[2], 156.0, 1e-6) && near(hi[2], 156.0 + 45.0, 1e-6),
            "{name} {lo:?} {hi:?}"
        );
    }
    // the horns stand on the posts of the crown (z = 85 over the head's origin at 200), 14 across
    // at the foot and 70 tall, a row of two on each side, 45 apart, the left a mirror of the right
    for (name, x0, y0) in [
        ("horn_r", 38.0, 1250.0),
        ("horn_l", -38.0, 1250.0),
        ("horn_r:1", 38.0, 1295.0),
        ("horn_l:1", -38.0, 1295.0),
    ] {
        let (lo, hi) = bbox_of(&info, name);
        assert!(
            near(lo[2], 285.0, 1e-6) && near(hi[2], 355.0, 1e-6),
            "{name} {lo:?} {hi:?}"
        );
        assert!(
            near((lo[0] + hi[0]) / 2.0, x0, 1e-6),
            "{name} {lo:?} {hi:?}"
        );
        assert!(
            near((lo[1] + hi[1]) / 2.0, y0, 1e-6),
            "{name} {lo:?} {hi:?}"
        );
    }
    // the claws of every foot stand on the front of it, on the floor of it, three across it 20 apart
    for tag in ["hr", "hl", "fr", "fl"] {
        let foot = bbox_of(&info, &format!("foot_{tag}"));
        let mut xs = Vec::new();
        for n in [
            format!("claw_{tag}"),
            format!("claw_{tag}:1"),
            format!("claw_{tag}:2"),
        ] {
            let (lo, hi) = bbox_of(&info, &n);
            assert!(
                near(lo[1], foot.1[1], 1e-6),
                "{n} stands on the front of the foot"
            );
            assert!(
                near(lo[2], foot.0[2], 1e-6),
                "{n} stands on the floor of the foot"
            );
            assert!(
                lo[0] > foot.0[0] && hi[0] < foot.1[0],
                "{n} is within the width of the foot"
            );
            xs.push((lo[0] + hi[0]) / 2.0);
        }
        xs.sort_by(f64::total_cmp);
        assert!(
            near(xs[1] - xs[0], 20.0, 1e-6) && near(xs[2] - xs[1], 20.0, 1e-6),
            "{tag}: {xs:?}"
        );
        let c = (foot.0[0] + foot.1[0]) / 2.0;
        assert!(
            near(xs[1], c, 1e-6),
            "{tag}: the middle claw is in the middle of the foot"
        );
    }

    // The size: every length is a parameter. Y: tail + body + neck + head. X: two wings and the
    // body between them.
    let (tail, body, neck, head, girth, wingspan) = (600.0, 800.0, 400.0, 260.0, 300.0, 2400.0);
    let wing_length = (wingspan - girth) / 2.0;
    let m = w.measure();
    let (lo, hi) = (
        [0, 1, 2].map(|i| f(&m["bbox"]["min"][i])),
        [0, 1, 2].map(|i| f(&m["bbox"]["max"][i])),
    );
    assert!(
        near(hi[1] - lo[1], tail + body + neck + head, 1e-6),
        "{lo:?} {hi:?}"
    );
    assert!(near(lo[1], -tail, 1e-6) && near(hi[1], body + neck + head, 1e-6));
    assert!(
        near(hi[0] - lo[0], 2.0 * wing_length + girth, 1e-6),
        "{lo:?} {hi:?}"
    );
    assert!(near(hi[0], wingspan / 2.0, 1e-6) && near(lo[0], -wingspan / 2.0, 1e-6));

    // The animal is symmetric: the centre of mass of the pair of wings, and of the whole, lies in
    // the plane x = 0 (the pair is a mirror image)
    let pair = w.centre_of_only(&["wing_r", "wing_l"]);
    assert!(f(&pair["centre_of_mass"][0]).abs() < 1e-6, "{pair}");
    assert!(near(
        f(&pair["volume"]),
        2.0 * w_membrane_and_bones(&mut w.c, &w.parts),
        1e-6
    ));
    assert!(f(&m["centre_of_mass"][0]).abs() < 1e-6, "{m}");
    // and the mass is the sum of what the parts weigh (volumes measured while they were built)
    let q = &w.parts.m;
    let leg_claws = 3.0 * q.claw;
    let legs = 4.0 * (q.upper + q.lower + q.foot + leg_claws);
    let sum = q.body_full
        + q.neck
        + q.head_full
        + q.jaw
        + q.tail
        + 2.0 * w_membrane_and_bones(&mut w.c, &w.parts)
        + 4.0 * q.horn
        + 7.0 * q.spine
        + legs;
    assert!(
        near(f(&m["volume"]), sum, 1e-6),
        "{} {sum}",
        f(&m["volume"])
    );

    // the shoulder joint: the right wing is raised 40 degrees; the tip then stands at
    // pivot height + reach x sin(40) + the half thickness of the bar x cos(40) (the tip is a
    // 14 thick bar). Turning about +Y carries +X downwards, so up is minus.
    let pivot_z = 70.0;
    let reach = wing_length - 25.0;
    let (sin, cos) = (40.0f64.to_radians().sin(), 40.0f64.to_radians().cos());
    let before = bbox_of(&info, "wing_r").1[2];
    assert!(
        near(before, pivot_z + 30.0, 1e-6),
        "flat wing top is the hub: {before}"
    );
    w.drive("ShoulderRight", -40.0);
    w.drive("ShoulderLeft", 40.0);
    let raised = w.check("wings raised");
    assert!(near(joint_value(&raised, "ShoulderRight"), -40.0, 1e-9));
    let top_r = bbox_of(&raised, "wing_r").1[2];
    let top_l = bbox_of(&raised, "wing_l").1[2];
    let want = pivot_z + reach * sin + 7.0 * cos;
    assert!(
        near(top_r, want, 1e-6),
        "right wing tip {top_r}, formula {want}"
    );
    assert!(
        near(top_l, want, 1e-6),
        "left wing tip {top_l}, formula {want}"
    );
    // the pair is still a mirror image with both raised
    let pair = w.centre_of_only(&["wing_r", "wing_l"]);
    assert!(f(&pair["centre_of_mass"][0]).abs() < 1e-6, "{pair}");
    // a wing cannot be raised past its limit (80 degrees)
    let refused = w.c.err(
        "assembly_drive_joint",
        json!({"doc": w.asm, "joint": "ShoulderRight", "value": -90.0}),
    );
    assert!(refused.to_string().contains("limit"), "{refused}");
    w.drive("ShoulderRight", 0.0);
    w.drive("ShoulderLeft", 0.0);
    assert!(near(
        bbox_of(&w.info(), "wing_r").1[2],
        pivot_z + 30.0,
        1e-6
    ));

    // the jaw: opened 30 degrees about the pin, its lowest corner is where rotating the corners says
    // the hinge axis is the pin's, which runs along -X, so a positive turn opens the mouth
    let joints = w.c.ok("assembly_joints", json!({"doc": w.asm}));
    let hinge = joints["joints"]
        .as_array()
        .unwrap()
        .iter()
        .find(|j| j["name"] == "JawHinge")
        .unwrap();
    assert!(
        near(f(&hinge["axis"]["direction"][0]), -1.0, 1e-9),
        "{hinge}"
    );
    w.drive("JawHinge", 30.0);
    let open = w.check("jaw open");
    let jl = 0.79 * head;
    let corners = [
        (-28.0, -26.0),
        (-28.0, 30.0),
        (jl, 62.0),
        (jl, 40.0),
        (0.5 * jl, -26.0),
    ];
    let a = (-30.0f64).to_radians();
    let lowest = corners
        .iter()
        .map(|(y, z)| y * a.sin() + z * a.cos())
        .fold(f64::MAX, f64::min);
    let hinge_z = 200.0 - 98.0;
    assert!(
        near(bbox_of(&open, "jaw").0[2], hinge_z + lowest, 1e-6),
        "{:?} {}",
        bbox_of(&open, "jaw"),
        hinge_z + lowest
    );
    let refused = w.c.err(
        "assembly_drive_joint",
        json!({"doc": w.asm, "joint": "JawHinge", "value": 50.0}),
    );
    assert!(refused.to_string().contains("limit"), "{refused}");
    w.drive("JawHinge", 0.0);

    // the tail grows from 600 to 900: the animal gets 300 longer behind, and still holds together
    let before = w.measure();
    w.c.ok("session_begin_group", json!({"label": "Longer tail"}));
    let tail_doc = w.parts.docs["tail"].clone();
    param(&mut w.c, &tail_doc, "tail_length", "900");
    w.c.ok("session_end_group", json!({}));
    save(&mut w.c, &tail_doc, "tail");
    let after = w.measure();
    w.check("longer tail");
    assert!(
        near(
            f(&before["bbox"]["min"][1]) - f(&after["bbox"]["min"][1]),
            300.0,
            1e-6
        ),
        "{before} {after}"
    );
    assert!(
        near(
            f(&after["bbox"]["max"][1]),
            f(&before["bbox"]["max"][1]),
            1e-9
        ),
        "the head did not move"
    );
    let tail_vol = frustum(75.0, 75.0 * 0.12, 900.0);
    let tail_now = after["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["occurrence"] == "tail")
        .unwrap()["volume"]
        .clone();
    assert!(near(f(&tail_now), tail_vol, 1e-6));
    // undo the parameter change: the part has its old value, and after saving the animal its old length
    w.c.ok("session_undo", json!({}));
    let p = w.c.ok("param_list", json!({"doc": tail_doc}));
    let tl = p["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == "tail_length")
        .unwrap()["value"]
        .clone();
    assert!(near(f(&tl), 600.0, 1e-12), "{tl}");
    save(&mut w.c, &tail_doc, "tail");
    let back = w.measure();
    assert!(near(f(&back["bbox"]["min"][1]), -600.0, 1e-6), "{back}");
    w.check("tail back");

    // a picture of it can be taken (small and quick here; the generator below makes the big ones)
    let asm_doc = w.asm.clone();
    for (name, eye, target) in VIEWS {
        picture(&mut w.c, &asm_doc, eye, target, name, (160, 100), 1);
        let png = std::fs::read(dir.join(format!("{name}.png"))).unwrap();
        assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n");
        assert!(png.len() > 1500, "{name} looks empty: {} bytes", png.len());
    }

    // save the assembly, open it in a new process, and find the same animal
    w.c.ok(
        "document_save",
        json!({"doc": asm_doc, "path": "Dragon", "overwrite": true}),
    );
    let saved = w.measure();
    assert!(w.c.finish().success());
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let opened = c.ok("document_open", json!({"path": "Dragon.sforge"}));
    assert_eq!(opened["kind"], "assembly");
    let again = c.ok("assembly_measure", json!({}));
    for key in ["volume", "area", "mass_g"] {
        assert!(
            near(f(&again[key]), f(&saved[key]), 1e-9),
            "{key}: {} {}",
            again[key],
            saved[key]
        );
    }
    for i in 0..3 {
        assert!((f(&again["centre_of_mass"][i]) - f(&saved["centre_of_mass"][i])).abs() < 1e-6);
        assert!((f(&again["bbox"]["min"][i]) - f(&saved["bbox"]["min"][i])).abs() < 1e-6);
        assert!((f(&again["bbox"]["max"][i]) - f(&saved["bbox"]["max"][i])).abs() < 1e-6);
    }
    let info2 = c.ok("assembly_info", json!({}));
    assert_satisfied(&info2, "reopened");
    assert_joints(&mut c, opened["doc"].as_str().unwrap(), "reopened");
    assert_eq!(info2["occurrences"].as_array().unwrap().len(), 42);
    assert!(c.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The volume of one wing (the bones and the membrane), from the part itself.
fn w_membrane_and_bones(c: &mut Client, parts: &Parts) -> f64 {
    volumes(c, &parts.docs["wing"]).1
}

#[test]
fn other_parameters_move_the_right_parts_and_nothing_comes_apart() {
    let dir = scratch("dragon-params");
    let mut w = World::new(&dir);
    w.check("as built");
    let y_span = |m: &Value| f(&m["bbox"]["max"][1]) - f(&m["bbox"]["min"][1]);
    let x_span = |m: &Value| f(&m["bbox"]["max"][0]) - f(&m["bbox"]["min"][0]);
    let m0 = w.measure();
    assert!(near(y_span(&m0), 600.0 + 800.0 + 400.0 + 260.0, 1e-6));

    // a longer neck pushes the head (and what hangs on it) forward by the difference
    w.set_global("neck_length", "500");
    let info = w.check("longer neck");
    let m1 = w.measure();
    assert!(near(y_span(&m1), y_span(&m0) + 100.0, 1e-6), "{m1}");
    assert!(
        near(bbox_of(&info, "head").0[1], 1300.0, 1e-6),
        "the head starts where the neck ends: {:?}",
        bbox_of(&info, "head")
    );
    // the neck's volume is still the area times the length of the two arcs (rise 200, run 500)
    let th = 2.0 * (200.0f64 / 500.0).atan();
    let arc = 500.0 / (2.0 * th.sin());
    let neck = m1["parts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["occurrence"] == "neck")
        .unwrap()["volume"]
        .clone();
    assert!(
        near(f(&neck), PI * 75.0 * 75.0 * 2.0 * arc * th, 1e-4),
        "{neck}"
    );
    w.set_global("neck_length", "400");

    // a wider wingspan moves the tips and nothing else out of place
    w.set_global("wingspan", "3000");
    w.check("wider wings");
    let m2 = w.measure();
    assert!(near(x_span(&m2), 3000.0, 1e-6), "{m2}");
    w.set_global("wingspan", "2400");

    // a fatter body: the span between the tips stays (the wing is measured from the body's side),
    // the legs and the wings follow the new sides
    w.set_global("girth", "360");
    w.check("fatter body");
    let m3 = w.measure();
    assert!(near(x_span(&m3), 2400.0, 1e-6), "{m3}");
    let body = bbox_of(&w.info(), "body");
    assert!(
        near(body.1[0], 180.0 + 25.0 + 18.0, 1e-6),
        "the pin moved out with the side: {body:?}"
    );
    w.set_global("girth", "300");
    let back = w.measure();
    assert!(near(f(&back["volume"]), f(&m0["volume"]), 1e-9));
}

/// Change the spacing of every pattern by the same factor as the animal (a pattern's spacing is
/// a plain number, so an agent that rescales the animal rescales it too).
fn respace_patterns(w: &mut World, factor: f64) {
    let table = [
        ("horn_r_row", 45.0),
        ("horn_l_row", 45.0),
        ("spine_row", 55.0),
    ];
    for (name, spacing) in table {
        w.c.ok(
            "assembly_update_pattern",
            json!({"doc": w.asm, "pattern": name, "spacing1": spacing * factor}),
        );
    }
    for tag in ["hr", "hl", "fr", "fl"] {
        w.c.ok(
            "assembly_update_pattern",
            json!({"doc": w.asm, "pattern": format!("claws_{tag}"), "spacing1": 20.0 * factor}),
        );
    }
}

#[test]
fn the_whole_dragon_is_rescaled_by_one_parameter() {
    let dir = scratch("dragon-scale");
    let mut w = World::new(&dir);
    let m0 = w.measure();
    for factor in [0.9, 0.8, 0.7, 0.6, 0.55, 0.5] {
        w.set_global("scale", &factor.to_string());
        respace_patterns(&mut w, factor);
        w.check(&format!("scale {factor}"));
        let m = w.measure();
        // lengths scale with the parameter, volumes with its cube
        assert!(
            near(f(&m["volume"]), f(&m0["volume"]) * factor.powi(3), 1e-6),
            "{factor}: {m}"
        );
        // the box: x and y are set by the planar ends of the wings, the tail and the head and
        // follow the factor exactly; the top by the spines and horns. The lowest point is a claw
        // on a leg whose joints are free to swing a little, so it is only checked loosely.
        let box_of = |m: &Value, k: &str, i: usize| f(&m["bbox"][k][i]);
        for i in 0..2 {
            for k in ["min", "max"] {
                let (a, b) = (box_of(&m, k, i), box_of(&m0, k, i) * factor);
                assert!((a - b).abs() < 1e-3, "{factor} axis {i} {k}: {a} {b}");
            }
        }
        assert!(
            (box_of(&m, "max", 2) - box_of(&m0, "max", 2) * factor).abs() < 1e-3,
            "{factor}: top"
        );
        assert!(
            near(box_of(&m, "min", 2), box_of(&m0, "min", 2) * factor, 0.02),
            "{factor}: lowest"
        );
    }
}

#[test]
fn a_big_jump_in_scale_is_reported_rather_than_hidden() {
    let dir = scratch("dragon-jump");
    let mut w = World::new(&dir);
    w.check("as built");
    // half the size in one go: the mates can no longer find the faces they were made on (the
    // references tolerate a few percent per rebuild), so the assembly says which ones stand on
    // what they remembered instead of calling itself built
    w.set_global("scale", "0.5");
    let info = w.info();
    let stale = info["report"]["stale"]
        .as_array()
        .expect("the report names the stale mates");
    assert!(stale.len() >= 10, "{}", info["report"]);
    for expected in ["Insert:1", "ShoulderRight Insert:1", "Hip_hr Insert:1"] {
        assert!(
            stale.iter().any(|s| s == expected),
            "{expected} in {stale:?}"
        );
    }
    // and the parts stand where they were: the neck was not brought to the shrunken body
    assert!(near(bbox_of(&info, "neck").0[1], 800.0, 1e-9));
}

// ----------------------------------------------------------------------------- the example

/// The three standard views of the animal: from the front (the head end), from the side, and
/// from a corner. Each is a camera: where the eye is and what it looks at.
const VIEWS: [(&str, [f64; 3], [f64; 3]); 3] = [
    ("dragon_front", [0.0, 3600.0, 260.0], [0.0, 430.0, 0.0]),
    ("dragon_side", [3300.0, 460.0, 120.0], [0.0, 430.0, 0.0]),
    (
        "dragon_three_quarter",
        [1900.0, 3100.0, 2300.0],
        [0.0, 430.0, 0.0],
    ),
];

/// Writes the project the README describes into `examples/dragon/`: the parts, the assembly
/// `Dragon.sforge` (wings a little raised, the mouth a little open) and three pictures. Run it
/// by name when the dragon changes:
/// `cargo test -p sf-mcp --test dragon write_the_dragon_example -- --ignored`
#[test]
#[ignore = "writes into examples/dragon/; run by name"]
fn write_the_dragon_example() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/dragon");
    std::fs::create_dir_all(&dir).unwrap();
    let dir = dir.canonicalize().unwrap();
    let mut w = World::new(&dir);
    w.check("as built");
    w.drive("ShoulderRight", -20.0);
    w.drive("ShoulderLeft", 20.0);
    w.drive("JawHinge", 14.0);
    w.check("posed");
    let asm = w.asm.clone();
    w.c.ok(
        "document_save",
        json!({"doc": asm, "path": "Dragon", "overwrite": true}),
    );
    for (name, eye, target) in VIEWS {
        picture(&mut w.c, &asm, eye, target, name, (1200, 800), 24);
    }
    assert!(w.c.finish().success());
    for f in [
        "Dragon.sforge",
        "dragon_front.png",
        "dragon_side.png",
        "dragon_three_quarter.png",
    ] {
        assert!(dir.join(f).exists(), "{f}");
    }
}
