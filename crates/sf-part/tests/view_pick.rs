#![allow(clippy::unwrap_used, clippy::expect_used)]
//! view.pick and view.select_window: picking in a view.render picture by its pixels. A box 20 x 10
//! x 5 seen from the top, parallel, 800 x 600, no axes. Where its corners land is worked out here
//! from how view.render frames a picture (the box's centre in the middle; the taller of the box's
//! height and its width over the aspect, times 1.15, fills the picture's height), not taken from
//! the code under test.

use serde_json::{Value, json};
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;

fn setup() -> (CommandRegistry, Session) {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    let mut s = Session::new();
    assert_eq!(r.call(&mut s, "part.new", json!({})).0["ok"], json!(true));
    let made = r
        .call(
            &mut s,
            "feature.add_primitive",
            json!({"a": 20, "b": 10, "c": 5}),
        )
        .0;
    assert_eq!(made["ok"], json!(true), "{made}");
    (r, s)
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

const W: f64 = 800.0;
const H: f64 = 600.0;

/// The pixel of the world point (x, y) in the top view of the box.
fn px(x: f64, y: f64) -> (f64, f64) {
    // the picture is 1.15 x max(10, 20 / (800 / 600)) = 17.25 mm tall
    let s = H / (1.15 * f64::max(10.0, 20.0 / (W / H)));
    (W / 2.0 + (x - 10.0) * s, H / 2.0 - (y - 5.0) * s)
}

fn view() -> Value {
    json!({"view": "top", "width": W as u32, "height": H as u32, "axes": false})
}

fn with(mut base: Value, extra: Value) -> Value {
    for (k, v) in extra.as_object().unwrap() {
        base[k] = v.clone();
    }
    base
}

/// The number of the face model.faces finds with this description.
fn face(r: &CommandRegistry, s: &mut Session, filter: Value) -> u64 {
    let v = r.call(s, "model.faces", json!({"where": filter})).0;
    let list = ok(&v)["faces"].as_array().unwrap().clone();
    assert_eq!(list.len(), 1, "{filter}: {list:?}");
    list[0]["index"].as_u64().unwrap()
}

#[test]
fn a_pixel_gives_everything_under_it_front_to_back() {
    let (r, mut s) = setup();
    // the box must be where the framing above assumes
    let pic = ok(&r.call(&mut s, "view.render", view()).0).clone();
    assert_eq!(
        pic["bounds"],
        json!({"min": [0.0, 0.0, 0.0], "max": [20.0, 10.0, 5.0]})
    );
    let top = face(&r, &mut s, json!({"facing": "top"}));
    let bottom = face(&r, &mut s, json!({"facing": "bottom"}));
    let (x, y) = px(10.0, 5.0);
    let got = ok(&r
        .call(&mut s, "view.pick", with(view(), json!({"x": x, "y": y})))
        .0)
    .clone();
    let found = got["found"].as_array().unwrap();
    assert_eq!(found.len(), 2, "{got}");
    assert_eq!(
        (found[0]["kind"].clone(), found[0]["face"].as_u64()),
        (json!("face"), Some(top))
    );
    assert_eq!(found[1]["face"].as_u64(), Some(bottom));
    // the bottom is 5 mm further along the view
    let depth = |k: usize| found[k]["depth"].as_f64().unwrap();
    assert!((depth(1) - depth(0) - 5.0).abs() < 1e-6, "{got}");

    // on the left side (x = 0): the top's edge first, then the top, the bottom's edge, the bottom
    // and the side face (seen edge on, the line of sight runs along it and does not cross it)
    let (x, y) = px(0.0, 5.0);
    let at_side = with(view(), json!({"x": x + 1.0, "y": y}));
    let got = ok(&r.call(&mut s, "view.pick", at_side.clone()).0).clone();
    let kinds: Vec<&str> = got["found"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["edge", "face", "edge", "face"], "{got}");
    assert_eq!(got["found"][1]["face"].as_u64(), Some(top));
    // the faces only, the edges only, the body once
    let only = |f: &str, s: &mut Session| {
        ok(&r
            .call(s, "view.pick", with(at_side.clone(), json!({"filter": f})))
            .0)["found"]
            .as_array()
            .unwrap()
            .clone()
    };
    let faces = only("faces", &mut s);
    assert_eq!(
        faces.iter().map(|v| v["face"].as_u64()).collect::<Vec<_>>(),
        [Some(top), Some(bottom)]
    );
    assert!(only("edges", &mut s).iter().all(|v| v["kind"] == "edge"));
    assert_eq!(only("edges", &mut s).len(), 2);
    let bodies = only("bodies", &mut s);
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0]["kind"], "body");
    // nowhere near the box: nothing
    let empty = ok(&r
        .call(&mut s, "view.pick", with(view(), json!({"x": 5, "y": 5})))
        .0)
    .clone();
    assert_eq!(empty["count"], json!(0));
}

#[test]
fn a_rectangle_selects_what_is_inside_or_what_it_crosses() {
    let (r, mut s) = setup();
    let count = |s: &mut Session, extra: Value| -> (String, usize) {
        let v = ok(&r.call(s, "view.select_window", with(view(), extra)).0).clone();
        (
            v["mode"].as_str().unwrap().to_owned(),
            v["found"].as_array().unwrap().len(),
        )
    };
    // round the whole box, left to right: a window with all 6 faces, 12 edges, 1 body
    let (a, b) = px(-1.0, 11.0);
    let (c, d) = px(21.0, -1.0);
    let all = [a, b, c, d];
    assert_eq!(
        count(&mut s, json!({"rect": all, "select": "faces"})),
        ("window".into(), 6)
    );
    assert_eq!(count(&mut s, json!({"rect": all, "select": "edges"})).1, 12);
    assert_eq!(count(&mut s, json!({"rect": all, "select": "bodies"})).1, 1);
    // round the left half (x from -1 to 10): wholly inside are the left face (seen edge on, a
    // line at x = 0) and its four edges; a crossing also has the top, bottom, front and back faces
    // and the four edges along X that it cuts
    let (a, b) = px(-1.0, 11.0);
    let (c, d) = px(10.0, -1.0);
    let half = [a, b, c, d];
    assert_eq!(count(&mut s, json!({"rect": half})), ("window".into(), 1));
    let left = face(&r, &mut s, json!({"facing": "left"}));
    let v = ok(&r
        .call(
            &mut s,
            "view.select_window",
            with(view(), json!({"rect": half})),
        )
        .0)
    .clone();
    assert_eq!(v["found"][0]["face"].as_u64(), Some(left));
    assert_eq!(count(&mut s, json!({"rect": half, "select": "edges"})).1, 4);
    assert_eq!(
        count(&mut s, json!({"rect": half, "mode": "crossing"})),
        ("crossing".into(), 5)
    );
    assert_eq!(
        count(
            &mut s,
            json!({"rect": half, "mode": "crossing", "select": "edges"})
        )
        .1,
        8
    );
    // drawn from right to left it is a crossing by itself
    let back = [c, d, a, b];
    assert_eq!(count(&mut s, json!({"rect": back})), ("crossing".into(), 5));
}

#[test]
fn bad_sizes_and_numbers_are_refused() {
    let (r, mut s) = setup();
    let e = r
        .call(&mut s, "view.pick", json!({"width": 0, "x": 1, "y": 1}))
        .0;
    assert_eq!(e["error"]["code"], "invalid_input", "{e}");
    let e = r
        .call(&mut s, "view.pick", json!({"x": 1, "y": 1, "radius": -1}))
        .0;
    assert_eq!(e["error"]["code"], "invalid_input", "{e}");
    let e = r
        .call(&mut s, "view.select_window", json!({"rect": [0, 0, 1]}))
        .0;
    assert_eq!(e["ok"], json!(false), "{e}");
}
