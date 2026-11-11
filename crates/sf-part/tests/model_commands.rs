#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Looking at faces and edges and choosing some of them, checked against a plate with
//! two round holes whose every number can be worked out by hand.

mod common;

use std::f64::consts::PI;

use common::near;
use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::model::{DocKind, Document};
use sf_core::session::Session;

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

fn code(v: &Value) -> &str {
    assert_eq!(v["ok"], json!(false), "{v}");
    v["error"]["code"].as_str().unwrap()
}

/// 100 x 60 x 10, with a hole of radius 6 at x = 30 and another at x = 70, both at y = 30.
fn plate(r: &CommandRegistry, s: &mut Session) {
    ok(&run(
        r,
        s,
        "feature.add_primitive",
        json!({"a": 100, "b": 60, "c": 10}),
    ));
    for x in [30, 70] {
        ok(&run(
            r,
            s,
            "feature.add_primitive",
            json!({"kind": "cylinder", "a": 6, "b": 20, "operation": "cut", "origin": [x, 30, -5]}),
        ));
    }
}

fn faces(r: &CommandRegistry, s: &mut Session, filter: Value) -> Vec<Value> {
    ok(&run(r, s, "model.faces", json!({"where": filter})))["faces"]
        .as_array()
        .unwrap()
        .clone()
}

fn edges(r: &CommandRegistry, s: &mut Session, filter: Value) -> Vec<Value> {
    ok(&run(r, s, "model.edges", json!({"where": filter})))["edges"]
        .as_array()
        .unwrap()
        .clone()
}

fn f(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap()
}

// ------------------------------------------------------------------ faces

#[test]
fn the_faces_of_a_plate_are_listed_with_what_they_are() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let all = ok(&run(&r, &mut s, "model.faces", json!({}))).clone();
    assert_eq!(
        (
            all["total_faces"].clone(),
            all["matching"].clone(),
            all["truncated"].clone()
        ),
        (json!(8), json!(8), json!(false))
    );
    let list = all["faces"].as_array().unwrap();
    let of_kind = |k: &str| list.iter().filter(|x| x["type"] == k).count();
    assert_eq!((of_kind("plane"), of_kind("cylinder")), (6, 2));
    let hole_area = 2.0 * PI * 6.0 * 10.0;
    for h in list.iter().filter(|x| x["type"] == "cylinder") {
        assert!(
            near(f(h, "radius"), 6.0) && near(f(h, "area"), hole_area),
            "{h}"
        );
        assert!(
            h["axis"][2].as_f64().unwrap().abs() > 0.999,
            "the hole runs along Z: {h}"
        );
        assert_eq!(
            h["edges"].as_array().unwrap().len(),
            3,
            "two rims and a seam"
        );
        assert!(h.get("normal").is_none(), "only flat faces have a normal");
    }
    // every flat face has an outward normal along an axis, and the areas are what they should be
    let mut planar: Vec<(Vec<i64>, f64)> = list
        .iter()
        .filter(|x| x["type"] == "plane")
        .map(|x| {
            (
                x["normal"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_f64().unwrap().round() as i64)
                    .collect(),
                f(x, "area"),
            )
        })
        .collect();
    planar.sort_by(|a, b| a.0.cmp(&b.0));
    let top = 6000.0 - 2.0 * PI * 36.0;
    let want = vec![
        (vec![-1, 0, 0], 600.0),
        (vec![0, -1, 0], 1000.0),
        (vec![0, 0, -1], top),
        (vec![0, 0, 1], top),
        (vec![0, 1, 0], 1000.0),
        (vec![1, 0, 0], 600.0),
    ];
    assert_eq!(planar.len(), 6);
    for ((n, a), (wn, wa)) in planar.iter().zip(&want) {
        assert!(n == wn && near(*a, *wa), "{n:?} {a} against {wn:?} {wa}");
    }
    let one = &list[0];
    assert!(one["bbox"]["min"].is_array() && one["centre"].is_array() && one["body"] == "Solid1");
}

#[test]
fn faces_are_narrowed_by_what_they_look_like_and_where_they_are() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let top = 6000.0 - 2.0 * PI * 36.0;
    let one = |s: &mut Session, w: Value| {
        let l = faces(&r, s, w.clone());
        assert_eq!(l.len(), 1, "{w}: {l:?}");
        l[0].clone()
    };
    assert!(near(f(&one(&mut s, json!({"facing": "top"})), "area"), top));
    assert!(near(
        f(&one(&mut s, json!({"facing": "bottom"})), "area"),
        top
    ));
    assert!(near(
        f(&one(&mut s, json!({"facing": "front"})), "area"),
        1000.0
    ));
    assert!(near(
        f(&one(&mut s, json!({"facing": "back"})), "area"),
        1000.0
    ));
    let left = one(&mut s, json!({"facing": "left"}));
    let right = one(&mut s, json!({"facing": "right"}));
    assert!(near(f(&left, "area"), 600.0) && near(f(&right, "area"), 600.0));
    assert_eq!(
        (
            left["centre"][0].as_f64().unwrap(),
            right["centre"][0].as_f64().unwrap()
        ),
        (0.0, 100.0),
        "left is at x = 0 and right at x = 100"
    );
    assert!(near(
        f(&one(&mut s, json!({"normal": [1, 0, 0]})), "area"),
        600.0
    ));
    assert!(near(
        f(
            &one(
                &mut s,
                json!({"at": {"axis": "z", "value": 10}, "type": "plane"})
            ),
            "area"
        ),
        top
    ));
    assert_eq!(
        faces(
            &r,
            &mut s,
            json!({"at": {"axis": "z", "value": 5, "tolerance": 0.001}})
        )
        .len(),
        6,
        "the four sides and the two holes"
    );
    assert_eq!(faces(&r, &mut s, json!({"type": "cylinder"})).len(), 2);
    assert_eq!(
        faces(&r, &mut s, json!({"type": "cylinder", "radius": 6})).len(),
        2
    );
    assert_eq!(
        faces(&r, &mut s, json!({"type": "cylinder", "radius": 5})).len(),
        0
    );
    assert_eq!(faces(&r, &mut s, json!({"type": "sphere"})).len(), 0);
    assert_eq!(faces(&r, &mut s, json!({"type": "other"})).len(), 0);
    assert_eq!(
        faces(&r, &mut s, json!({"area_min": 5000.0})).len(),
        2,
        "top and bottom"
    );
    assert_eq!(
        faces(&r, &mut s, json!({"area_max": 700.0, "type": "plane"})).len(),
        2,
        "the two ends"
    );
    // a point on the wall of the first hole
    let hole = one(&mut s, json!({"near": [30, 24, 5], "within": 0.1}));
    assert_eq!(hole["type"], "cylinder");
    assert!(
        near(hole["centre"][0].as_f64().unwrap(), 30.0),
        "the hole at x = 30"
    );
    assert!(
        faces(&r, &mut s, json!({"near": [50, 30, 5], "within": 1.0})).is_empty(),
        "between the holes there is material, not a face"
    );
    // a tilted description: the top face is within 5 degrees of facing up, not 5 of facing +x
    assert_eq!(
        faces(
            &r,
            &mut s,
            json!({"normal": [0.05, 0, 1.0], "angle_deg": 5})
        )
        .len(),
        1
    );
    assert_eq!(
        faces(&r, &mut s, json!({"normal": [0.5, 0, 1.0], "angle_deg": 5})).len(),
        0
    );
    assert_eq!(
        faces(
            &r,
            &mut s,
            json!({"normal": [0.5, 0, 1.0], "angle_deg": 30})
        )
        .len(),
        1
    );
}

#[test]
fn faces_and_edges_know_each_other() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let fl = faces(&r, &mut s, json!({}));
    let el = edges(&r, &mut s, json!({}));
    for face in &fl {
        for e in face["edges"].as_array().unwrap() {
            let edge = &el[e.as_u64().unwrap() as usize];
            assert!(
                edge["faces"].as_array().unwrap().contains(&face["index"]),
                "face {} lists edge {e}, which does not list it",
                face["index"]
            );
        }
    }
    for edge in &el {
        for fc in edge["faces"].as_array().unwrap() {
            assert!(
                fl[fc.as_u64().unwrap() as usize]["edges"]
                    .as_array()
                    .unwrap()
                    .contains(&edge["index"])
            );
        }
    }
    // the edges that bound the faces, numbered in the same way: filters by edge and by face agree
    let top = faces(&r, &mut s, json!({"facing": "top"}))[0]["index"]
        .as_u64()
        .unwrap();
    let around = edges(&r, &mut s, json!({"of_face": top}));
    assert_eq!(around.len(), 6, "four sides and two holes");
    let back = faces(&r, &mut s, json!({"edge": around[0]["index"]}));
    assert_eq!(back.len(), 2, "an edge bounds two faces");
    assert!(back.iter().any(|x| x["index"] == top));
    assert!(
        back.iter()
            .all(|x| x["edges"].as_array().unwrap().contains(&around[0]["index"]))
    );
    assert_eq!(faces(&r, &mut s, json!({"edge": 999})).len(), 0);
}

// ------------------------------------------------------------------ edges

#[test]
fn the_edges_of_a_plate_are_listed_with_what_they_are() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let all = ok(&run(&r, &mut s, "model.edges", json!({}))).clone();
    assert_eq!(all["total_edges"], 18);
    let list = all["edges"].as_array().unwrap();
    let of_kind = |k: &str| list.iter().filter(|x| x["type"] == k).count();
    assert_eq!(
        (of_kind("line"), of_kind("circle")),
        (14, 4),
        "twelve box edges and a seam in each hole; two rims for each"
    );
    for c in list.iter().filter(|x| x["type"] == "circle") {
        assert!(
            near(f(c, "radius"), 6.0) && near(f(c, "length"), 2.0 * PI * 6.0),
            "{c}"
        );
        assert_eq!(c["faces"].as_array().unwrap().len(), 2);
        assert!(c["circle_centre"].is_array() && c["axis"].is_array());
    }
    for l in list.iter().filter(|x| x["type"] == "line") {
        let d: Vec<f64> = l["direction"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c.as_f64().unwrap())
            .collect();
        assert!(
            near((d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt(), 1.0),
            "a unit vector: {l}"
        );
    }
    let sum: f64 = list.iter().map(|x| f(x, "length")).sum();
    let box_edges = 4.0 * 100.0 + 4.0 * 60.0 + 4.0 * 10.0;
    assert!(
        near(sum, box_edges + 4.0 * 2.0 * PI * 6.0 + 2.0 * 10.0),
        "{sum}"
    );
}

#[test]
fn edges_are_narrowed_by_direction_length_place_and_the_faces_they_join() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let count = |s: &mut Session, w: Value| edges(&r, s, w).len();
    assert_eq!(
        count(&mut s, json!({"direction": "z"})),
        6,
        "four corners and two seams, all 10 long"
    );
    assert_eq!(
        count(
            &mut s,
            json!({"direction": "z", "length_min": 9.9, "length_max": 10.1})
        ),
        6
    );
    assert_eq!(count(&mut s, json!({"direction": "x"})), 4);
    assert_eq!(count(&mut s, json!({"direction": "y"})), 4);
    assert_eq!(count(&mut s, json!({"direction": [1, 0, 0]})), 4);
    assert_eq!(
        count(&mut s, json!({"direction": [0, 0, -1]})),
        6,
        "either way round"
    );
    assert_eq!(count(&mut s, json!({"direction": [-1, 0, 0]})), 4);
    assert_eq!(count(&mut s, json!({"direction": [1, 1, 0]})), 0);
    assert_eq!(
        count(&mut s, json!({"direction": [1, 0.04, 0], "angle_deg": 5})),
        4,
        "a little off still counts"
    );
    assert_eq!(count(&mut s, json!({"type": "circle"})), 4);
    assert_eq!(count(&mut s, json!({"type": "circle", "radius": 6})), 4);
    assert_eq!(count(&mut s, json!({"type": "circle", "radius": 7})), 0);
    assert_eq!(
        count(&mut s, json!({"type": "line", "length_min": 99.0})),
        4
    );
    assert_eq!(count(&mut s, json!({"type": "bspline"})), 0);
    assert_eq!(
        count(&mut s, json!({"at": {"axis": "z", "value": 10}})),
        6,
        "the four top edges and the two top rims"
    );
    assert_eq!(count(&mut s, json!({"at": {"axis": "z", "value": 0}})), 6);
}

#[test]
fn the_edge_between_two_faces_and_the_edges_near_a_point_are_found() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let top = faces(&r, &mut s, json!({"facing": "top"}))[0]["index"]
        .as_u64()
        .unwrap();
    let front = faces(&r, &mut s, json!({"facing": "front"}))[0]["index"]
        .as_u64()
        .unwrap();
    let joint = edges(&r, &mut s, json!({"between": [top, front]}));
    assert_eq!(joint.len(), 1);
    assert!(near(f(&joint[0], "length"), 100.0));
    assert_eq!(joint[0]["centre"], json!([50.0, 0.0, 10.0]));
    assert_eq!(
        edges(&r, &mut s, json!({"between": [top, top]})).len(),
        0,
        "a face does not meet itself"
    );
    assert_eq!(edges(&r, &mut s, json!({"between": [front, 99]})).len(), 0);
    // the rim of the first hole at the top, from a point 1 mm above it
    let rim = edges(
        &r,
        &mut s,
        json!({"near": [30, 24, 11], "within": 1.5, "type": "circle"}),
    );
    assert_eq!(rim.len(), 1, "{rim:?}");
    assert!(
        near(rim[0]["circle_centre"][2].as_f64().unwrap(), 10.0)
            && near(rim[0]["circle_centre"][0].as_f64().unwrap(), 30.0)
    );
}

// ------------------------------------------------------------------ picks

#[test]
fn a_pick_is_a_number_a_point_or_a_description() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let top = faces(&r, &mut s, json!({"facing": "top"}))[0]["index"]
        .as_u64()
        .unwrap();
    let picked = ok(&run(&r, &mut s, "model.pick", json!({
        "faces": [{"index": top}, {"near": [50, 30, 12]}, {"where": {"type": "cylinder"}}],
        "edges": [{"where": {"direction": "z", "at": {"axis": "x", "value": 0}}}, {"near": [50, 0, 10]}],
    }))).clone();
    // the number and the point name the same face, which is listed once, then the two holes
    let fl = picked["faces"].as_array().unwrap();
    assert_eq!(fl.len(), 3, "{fl:?}");
    assert_eq!(fl[0]["index"], top);
    assert!(fl[1..].iter().all(|x| x["type"] == "cylinder"));
    let el = picked["edges"].as_array().unwrap();
    assert_eq!(
        el.len(),
        3,
        "two corner edges at x = 0, and the one nearest (50, 0, 10)"
    );
    assert!(el.iter().any(|e| e["centre"] == json!([50.0, 0.0, 10.0])));
}

#[test]
fn a_pick_that_does_not_fit_says_so_and_how_to_look() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let none = run(
        &r,
        &mut s,
        "model.pick",
        json!({"faces": [{"where": {"type": "sphere"}}]}),
    );
    assert_eq!(code(&none), "no_match");
    assert!(
        none["error"]["hint"]
            .as_str()
            .unwrap()
            .contains("model.faces")
    );
    let gone = run(&r, &mut s, "model.pick", json!({"edges": [{"index": 99}]}));
    assert_eq!(code(&gone), "invalid_input");
    assert!(
        gone["error"]["message"]
            .as_str()
            .unwrap()
            .contains("18 edges")
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "model.pick",
            json!({"faces": [{"index": 8}]})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(&r, &mut s, "model.pick", json!({}))),
        "invalid_input"
    );
    // a misspelt description is refused, not read as "everything"
    let typo = run(
        &r,
        &mut s,
        "model.faces",
        json!({"where": {"facng": "top"}}),
    );
    assert_eq!(code(&typo), "invalid_input");
    assert!(typo["error"]["message"].as_str().unwrap().contains("facng"));
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "model.pick",
            json!({"faces": [{"where": {"type": "cylindr"}}]})
        )),
        "invalid_input"
    );
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "model.pick",
            json!({"faces": [{"nearby": [1, 2, 3]}]})
        )),
        "invalid_input"
    );
}

#[test]
fn a_point_equally_near_two_faces_picks_the_lower_number() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 10, "b": 10, "c": 10}),
    ));
    // on the edge where two faces meet: both are 0 away
    let both = faces(&r, &mut s, json!({"near": [5, 0, 10], "within": 0.001}));
    assert_eq!(both.len(), 2);
    let lowest = both
        .iter()
        .map(|x| x["index"].as_u64().unwrap())
        .min()
        .unwrap();
    let picked = ok(&run(
        &r,
        &mut s,
        "model.pick",
        json!({"faces": [{"near": [5, 0, 10]}]}),
    ))
    .clone();
    assert_eq!(picked["faces"][0]["index"], lowest);
}

// ------------------------------------------------------------------ the part

#[test]
fn the_part_before_a_feature_has_the_faces_it_had_then() {
    let (r, mut s) = setup();
    plate(&r, &mut s); // features 1 (the plate), 2 (a hole called Cylinder) and 3 (Cylinder1)
    let total = |s: &mut Session, args: Value| {
        ok(&run(&r, s, "model.faces", args))["total_faces"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(total(&mut s, json!({})), 8);
    assert_eq!(
        total(&mut s, json!({"before": 2})),
        6,
        "before the first hole: the plate"
    );
    assert_eq!(
        total(&mut s, json!({"before": 3})),
        7,
        "before the second: one hole"
    );
    assert_eq!(
        total(&mut s, json!({"before": "Cylinder1"})),
        7,
        "by name too"
    );
    // before the plate itself there is nothing
    assert_eq!(
        code(&run(&r, &mut s, "model.faces", json!({"before": 1}))),
        "no_shape"
    );
    assert_eq!(
        code(&run(&r, &mut s, "model.faces", json!({"before": "Ghost"}))),
        "unknown_feature"
    );
    let e = ok(&run(&r, &mut s, "model.edges", json!({"before": 3}))).clone();
    assert_eq!(e["total_edges"], 15, "twelve and a hole's three");
    assert_eq!(
        ok(&run(&r, &mut s, "model.edges", json!({"before": 2})))["total_edges"],
        12
    );
    // a pick can be made against that earlier part, too
    let p = ok(&run(
        &r,
        &mut s,
        "model.pick",
        json!({"before": 3, "faces": [{"where": {"facing": "top"}}]}),
    ))
    .clone();
    assert!(near(
        p["faces"][0]["area"].as_f64().unwrap(),
        6000.0 - 36.0 * PI
    ));
}

#[test]
fn faces_and_edges_say_which_body_they_belong_to() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 10, "b": 10, "c": 10, "body_name": "Base"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 5, "operation": "new", "origin": [40, 0, 0], "body_name": "Ball"}),
    ));
    let all = faces(&r, &mut s, json!({}));
    assert_eq!(all.len(), 7);
    let in_body = |b: &str| all.iter().filter(|x| x["body"] == b).count();
    assert_eq!((in_body("Base"), in_body("Ball")), (6, 1));
    assert_eq!(faces(&r, &mut s, json!({"body": "Ball"})).len(), 1);
    assert_eq!(faces(&r, &mut s, json!({"body": "Ghost"})).len(), 0);
    assert_eq!(edges(&r, &mut s, json!({"body": "Base"})).len(), 12);
    assert_eq!(
        faces(&r, &mut s, json!({"type": "sphere"}))[0]["radius"],
        json!(5.0)
    );
}

#[test]
fn a_long_list_is_cut_short_and_says_so() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let r1 = run(&r, &mut s, "model.edges", json!({"limit": 5}));
    let res = ok(&r1);
    assert_eq!(
        (
            res["edges"].as_array().unwrap().len(),
            res["matching"].clone(),
            res["truncated"].clone()
        ),
        (5, json!(18), json!(true))
    );
    assert!(r1["warnings"][0].as_str().unwrap().contains("Narrow it"));
    let full = ok(&run(&r, &mut s, "model.edges", json!({"limit": 99999}))).clone();
    assert_eq!(full["edges"].as_array().unwrap().len(), 18);
    assert_eq!(full["truncated"], json!(false));
}

#[test]
fn a_part_with_nothing_in_it_and_a_document_that_is_not_a_part_are_refused() {
    let (r, mut s) = setup();
    assert_eq!(code(&run(&r, &mut s, "model.faces", json!({}))), "no_shape");
    assert_eq!(code(&run(&r, &mut s, "model.edges", json!({}))), "no_shape");
    assert_eq!(
        code(&run(
            &r,
            &mut s,
            "model.pick",
            json!({"faces": [{"index": 0}]})
        )),
        "no_shape"
    );
    s.add_document(Document::new(DocKind::Assembly), None);
    for name in ["model.faces", "model.edges"] {
        assert_eq!(
            code(&run(&r, &mut s, name, json!({}))),
            "not_a_part",
            "{name}"
        );
    }
}

#[test]
fn numbers_are_clean_and_the_commands_are_described() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let text = serde_json::to_string(&run(&r, &mut s, "model.faces", json!({}))).unwrap();
    assert!(
        !text.contains("-0.0"),
        "no negative zeros: {}",
        &text[..text.len().min(300)]
    );
    let listing = ok(&run(
        &r,
        &mut s,
        "commands.list",
        json!({"module": "model"}),
    ))
    .clone();
    let list = listing["commands"].as_array().unwrap();
    // faces, edges, pick and (wave 4) face_owner
    assert_eq!(list.len(), 4);
    for c in list {
        assert_eq!(c["kind"], "read", "{}", c["name"]);
        assert!(
            c["description"].as_str().unwrap().len() > 150,
            "{}",
            c["name"]
        );
    }
    let faces = list.iter().find(|c| c["name"] == "model.faces").unwrap();
    let schema = faces["input_schema"].to_string();
    for word in [
        "facing",
        "normal",
        "area_min",
        "near",
        "within",
        "radius",
        "angle_deg",
        "before",
        "limit",
    ] {
        assert!(schema.contains(word), "model.faces lacks {word}");
    }
    let edges = list.iter().find(|c| c["name"] == "model.edges").unwrap();
    let schema = edges["input_schema"].to_string();
    for word in ["direction", "length_min", "of_face", "between", "circle"] {
        assert!(schema.contains(word), "model.edges lacks {word}");
    }
}

#[test]
fn faces_can_be_counted_in_part_and_the_limit_is_kept_within_bounds() {
    let (r, mut s) = setup();
    plate(&r, &mut s);
    let short = run(&r, &mut s, "model.faces", json!({"limit": 3}));
    let res = ok(&short);
    assert_eq!(
        (
            res["faces"].as_array().unwrap().len(),
            res["matching"].clone(),
            res["truncated"].clone()
        ),
        (3, json!(8), json!(true))
    );
    assert!(
        short["warnings"][0]
            .as_str()
            .unwrap()
            .contains("8 faces fit")
    );
    let none = ok(&run(&r, &mut s, "model.faces", json!({"limit": 0}))).clone();
    assert_eq!(
        none["faces"].as_array().unwrap().len(),
        1,
        "at least one is shown"
    );
    assert_eq!(
        ok(&run(&r, &mut s, "model.edges", json!({"limit": 0})))["edges"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn a_radius_means_the_round_face_it_is_the_radius_of() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "cone", "a": 8, "b": 3, "c": 12, "body_name": "Cone"}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 5, "operation": "new", "origin": [40, 0, 0]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "torus", "a": 20, "b": 4, "operation": "new", "origin": [100, 0, 0]}),
    ));
    assert_eq!(
        faces(&r, &mut s, json!({"radius": 5})).len(),
        1,
        "the sphere"
    );
    assert_eq!(
        faces(&r, &mut s, json!({"radius": 4})).len(),
        1,
        "the torus's tube"
    );
    assert_eq!(
        faces(&r, &mut s, json!({"radius": 8})).len(),
        0,
        "a cone's radius changes along it, so it has none to match"
    );
    let cone = faces(&r, &mut s, json!({"type": "cone"}));
    assert_eq!(cone.len(), 1);
    assert!(
        near(f(&cone[0], "radius"), 8.0),
        "but it says the radius where it starts"
    );
    assert_eq!(faces(&r, &mut s, json!({"type": "torus"})).len(), 1);
}

#[test]
fn numbers_are_rounded_to_what_means_something() {
    let (r, mut s) = setup();
    ok(&run(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"a": 30, "b": 20, "c": 10}),
    ));
    // turned a quarter of a turn about Z, the numbers come out with noise in the last places
    ok(&run(&r, &mut s, "feature.add_move", json!({"rz": 90})));
    let right = faces(&r, &mut s, json!({"normal": [0, 1, 0]}));
    assert_eq!(right.len(), 1);
    // the face that looked along +X now looks along +Y: it lies at y = 30 and spans x from -20 to 0
    assert_eq!(right[0]["centre"], json!([-10.0, 30.0, 5.0]));
    assert_eq!(right[0]["normal"], json!([0.0, 1.0, 0.0]));
    let all = serde_json::to_string(&run(&r, &mut s, "model.edges", json!({}))).unwrap();
    for noise in ["e-1", "e-0", "9999999", "0000001"] {
        assert!(!all.contains(noise), "noise {noise} in the numbers");
    }
}
