#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sketch parity commands: the Point tool and its helpers, the arc variants, the arc length
//! and symmetric dimensions, reference dimensions made as such, and the list of conflicts.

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
    (r, s)
}

fn run(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    r.call(s, name, args).0
}

fn ok(v: &Value) -> &Value {
    assert_eq!(v["ok"], json!(true), "{v}");
    &v["result"]
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn new_sketch(r: &CommandRegistry, s: &mut Session) -> i64 {
    ok(&run(r, s, "sketch.new", json!({})))["sketch"]
        .as_i64()
        .unwrap()
}

fn info(r: &CommandRegistry, s: &mut Session, sk: i64) -> Value {
    ok(&run(r, s, "sketch.info", json!({"sketch": sk}))).clone()
}

fn point_at(info: &Value, id: u64) -> (f64, f64) {
    let p = info["points"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == json!(id))
        .unwrap();
    (p["at"][0].as_f64().unwrap(), p["at"][1].as_f64().unwrap())
}

fn first(v: &Value, key: &str) -> u64 {
    v[key][0].as_u64().unwrap()
}

#[test]
fn the_point_command_makes_a_sketch_point_and_its_helpers() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // a free point is an entity of its own
    let p = ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [12.0, -3.0]}),
    ))
    .clone();
    let i = info(&r, &mut s, sk);
    let e = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == p["entities"][0])
        .unwrap();
    assert_eq!(e["kind"], json!("point"));
    assert_eq!(e["at"], json!([12.0, -3.0]));
    // a bare point has no entity
    let bare = ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [1.0, 1.0], "entity": false}),
    ))
    .clone();
    assert!(bare["entities"].as_array().unwrap().is_empty());
    // on a circle: held on it by a constraint, the distance from the centre stays the radius
    let c = ok(&run(
        &r,
        &mut s,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [50.0, 0.0], "radius": 8.0}),
    ))
    .clone();
    let on = ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [58.0, 0.0], "on_entity": first(&c, "entities")}),
    ))
    .clone();
    assert!(on["constraint"].is_u64());
    // the midpoint of a line follows it
    let l = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0.0, 20.0], "to": [10.0, 24.0]}),
    ))
    .clone();
    let m = ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "midpoint_of": first(&l, "entities")}),
    ))
    .clone();
    let i = info(&r, &mut s, sk);
    let (mx, my) = point_at(&i, first(&m, "points"));
    assert!(near(mx, 5.0) && near(my, 22.0), "{mx},{my}");
    // the centre of the circle is a point entity on the circle's own centre point
    let cc = ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "centre_of": first(&c, "entities")}),
    ))
    .clone();
    assert_eq!(cc["points"][0], c["points"][0]);
    // nonsense is refused
    let bad = run(&r, &mut s, "sketch.add_point", json!({"sketch": sk}));
    assert_eq!(bad["ok"], json!(false));
    let bad = run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "midpoint_of": first(&c, "entities")}),
    );
    assert_eq!(bad["ok"], json!(false), "a circle has no midpoint");
    let bad = run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "midpoint_of": 1, "centre_of": 2}),
    );
    assert_eq!(bad["ok"], json!(false));
    // undo takes the last point away again
    let before = info(&r, &mut s, sk)["entities"].as_array().unwrap().len();
    ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [3.0, 3.0]}),
    ));
    assert_eq!(
        info(&r, &mut s, sk)["entities"].as_array().unwrap().len(),
        before + 1
    );
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(
        info(&r, &mut s, sk)["entities"].as_array().unwrap().len(),
        before
    );
}

#[test]
fn the_arc_commands_draw_the_arcs_their_formulas_give() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    // through three points of the circle of radius 10 about (2, 3): 0, 90 and 180 degrees
    let a = ok(&run(
        &r,
        &mut s,
        "sketch.add_arc_three_points",
        json!({"sketch": sk, "start": [12.0, 3.0], "through": [2.0, 13.0], "end": [-8.0, 3.0]}),
    ))
    .clone();
    let i = info(&r, &mut s, sk);
    let e = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == a["entities"][0])
        .unwrap();
    assert!(near(e["radius"].as_f64().unwrap(), 10.0));
    assert!(
        near(e["center"][0].as_f64().unwrap(), 2.0) && near(e["center"][1].as_f64().unwrap(), 3.0)
    );
    assert!(
        near(e["start_deg"].as_f64().unwrap(), 0.0) && near(e["end_deg"].as_f64().unwrap(), 180.0)
    );
    // a line, then a tangent arc from its end
    let l = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0.0, -30.0], "to": [20.0, -30.0]}),
    ))
    .clone();
    let t = ok(&run(
        &r,
        &mut s,
        "sketch.add_arc_tangent",
        json!({"sketch": sk, "from_entity": first(&l, "entities"), "to": [30.0, -20.0]}),
    ))
    .clone();
    let i = info(&r, &mut s, sk);
    let e = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == t["entities"][0])
        .unwrap();
    // from (20,-30) heading +x to (30,-20): a quarter circle of radius 10 about (20,-20)
    assert!(near(e["radius"].as_f64().unwrap(), 10.0));
    assert!(
        near(e["center"][0].as_f64().unwrap(), 20.0)
            && near(e["center"][1].as_f64().unwrap(), -20.0)
    );
    assert!(t["constraint"].is_u64());
    // an end on the line ahead is refused
    let bad = run(
        &r,
        &mut s,
        "sketch.add_arc_tangent",
        json!({"sketch": sk, "from_entity": first(&l, "entities"), "to": [40.0, -30.0]}),
    );
    assert_eq!(bad["ok"], json!(false));
    let bad = run(
        &r,
        &mut s,
        "sketch.add_arc_three_points",
        json!({"sketch": sk, "start": [0.0, 0.0], "through": [1.0, 1.0], "end": [2.0, 2.0]}),
    );
    assert_eq!(bad["ok"], json!(false));
}

#[test]
fn arc_length_and_symmetric_dimensions_are_commands() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let arc = ok(&run(
        &r,
        &mut s,
        "sketch.add_arc",
        json!({"sketch": sk, "center": [0.0, 0.0], "radius": 10.0, "start_deg": 0.0, "end_deg": 60.0}),
    ))
    .clone();
    let id = first(&arc, "entities");
    let pts: Vec<u64> = arc["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_u64().unwrap())
        .collect();
    let origin = info(&r, &mut s, sk)["points"][0]["id"].as_u64().unwrap();
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "coincident", "points": [origin, pts[0]]}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "radius", "entities": [id], "value": 10.0}),
    ));
    let d = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "arc_length", "entities": [id], "value": 25.0}),
    ))
    .clone();
    assert!(d["name"].is_string());
    let i = info(&r, &mut s, sk);
    let e = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == json!(id))
        .unwrap();
    let sweep = (e["end_deg"].as_f64().unwrap() - e["start_deg"].as_f64().unwrap()).to_radians();
    assert!(near(10.0 * sweep, 25.0), "length {}", 10.0 * sweep);
    // a line has no arc length
    let l = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0.0, 30.0], "to": [5.0, 30.0]}),
    ))
    .clone();
    let bad = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "arc_length", "entities": [first(&l, "entities")], "value": 5.0}),
    );
    assert_eq!(bad["ok"], json!(false));
    // the symmetric dimension: twice the distance of a point from the axis line
    let axis = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [100.0, -10.0], "to": [100.0, 10.0], "construction": true}),
    ))
    .clone();
    for p in axis["points"].as_array().unwrap() {
        ok(&run(
            &r,
            &mut s,
            "sketch.constrain",
            json!({"sketch": sk, "kind": "fix", "points": [p]}),
        ));
    }
    let p = ok(&run(
        &r,
        &mut s,
        "sketch.add_point",
        json!({"sketch": sk, "at": [90.0, 0.0]}),
    ))
    .clone();
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_sym", "points": [first(&p, "points")], "entities": [first(&axis, "entities")], "value": 30.0}),
    ));
    let i = info(&r, &mut s, sk);
    let (x, _) = point_at(&i, first(&p, "points"));
    assert!(near((100.0 - x).abs(), 15.0), "x = {x}");
}

#[test]
fn a_reference_dimension_is_made_as_such_and_follows_the_geometry() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let rect = ok(&run(
        &r,
        &mut s,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [40, 20]}),
    ))
    .clone();
    let pts: Vec<u64> = rect["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p.as_u64().unwrap())
        .collect();
    let driver = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance_x", "points": [pts[0], pts[1]], "value": 40.0}),
    ))
    .clone();
    // a reference dimension needs no number
    let reference = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": [pts[0], pts[1]], "driving": false}),
    ))
    .clone();
    assert_eq!(reference["driving"], json!(false));
    let value_of = |i: &Value, id: &Value| {
        i["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| &c["id"] == id)
            .unwrap()
            .clone()
    };
    let i = info(&r, &mut s, sk);
    assert!(near(
        value_of(&i, &reference["constraint"])["value"]
            .as_f64()
            .unwrap(),
        40.0
    ));
    // the driver changes, the reference follows, nothing conflicts
    let changed = run(
        &r,
        &mut s,
        "sketch.set_dimension",
        json!({"sketch": sk, "constraint": driver["constraint"], "value": 55.0}),
    );
    assert!(
        ok(&changed)["status"]["conflicting_constraints"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let i = info(&r, &mut s, sk);
    assert!(near(
        value_of(&i, &reference["constraint"])["value"]
            .as_f64()
            .unwrap(),
        55.0
    ));
    // a number that is not a dimension cannot be a reference
    let bad = run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "coincident", "points": [pts[0], pts[2]], "driving": false}),
    );
    assert_eq!(bad["ok"], json!(false));
    // made to drive, it holds the measured number
    ok(&run(
        &r,
        &mut s,
        "sketch.set_driving",
        json!({"sketch": sk, "constraint": reference["constraint"], "driving": true}),
    ));
    ok(&run(
        &r,
        &mut s,
        "sketch.set_driving",
        json!({"sketch": sk, "constraint": driver["constraint"], "driving": false}),
    ));
    let i = info(&r, &mut s, sk);
    assert!(near(
        value_of(&i, &reference["constraint"])["value"]
            .as_f64()
            .unwrap(),
        55.0
    ));
    assert_eq!(
        value_of(&i, &reference["constraint"])["driving"],
        json!(true)
    );
}

#[test]
fn the_status_lists_the_conflicting_constraints_with_what_they_are() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let l = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 0], "to": [10, 0]}),
    ))
    .clone();
    let other = ok(&run(
        &r,
        &mut s,
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 30], "to": [8, 30]}),
    ))
    .clone();
    let p: Vec<u64> = l["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect();
    let q: Vec<u64> = other["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_u64().unwrap())
        .collect();
    ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": q, "value": 8}),
    ));
    let d1 = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": p, "value": 10}),
    ))
    .clone();
    let d2 = ok(&run(
        &r,
        &mut s,
        "sketch.constrain",
        json!({"sketch": sk, "kind": "distance", "points": p, "value": 20}),
    ))
    .clone();
    let status = &ok(&run(&r, &mut s, "sketch.info", json!({"sketch": sk})))["status"].clone();
    let conflicts = status["conflicts"].as_array().unwrap();
    assert_eq!(conflicts.len(), 2, "{status}");
    let named: Vec<&Value> = conflicts.iter().map(|c| &c["name"]).collect();
    assert!(
        named.contains(&&d1["name"]) && named.contains(&&d2["name"]),
        "{status}"
    );
    let text = conflicts.iter().find(|c| c["name"] == d2["name"]).unwrap()["description"]
        .as_str()
        .unwrap();
    assert!(text.contains("20") && text.contains("distance"), "{text}");
    // offering "delete this one" is sketch.remove_constraint
    let fixed = run(
        &r,
        &mut s,
        "sketch.remove_constraint",
        json!({"sketch": sk, "constraint": d2["constraint"]}),
    );
    assert!(
        ok(&fixed)["status"]["conflicts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(ok(&fixed)["status"]["solved"], json!(true));
}

#[test]
fn a_dxf_file_is_read_into_the_sketch_in_one_undoable_step() {
    let (r, mut s) = setup();
    let sk = new_sketch(&r, &mut s);
    let dir = std::env::temp_dir().join(format!("sf-dxf-in-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let pairs = |items: &[(i64, &str)]| -> String {
        items.iter().map(|(c, v)| format!("{c}\n{v}\n")).collect()
    };
    let mut text = pairs(&[
        (0, "SECTION"),
        (2, "HEADER"),
        (9, "$INSUNITS"),
        (70, "1"),
        (0, "ENDSEC"),
        (0, "SECTION"),
        (2, "ENTITIES"),
    ]);
    text += &pairs(&[
        (0, "LWPOLYLINE"),
        (8, "plate"),
        (90, "4"),
        (70, "1"),
        (10, "0"),
        (20, "0"),
        (10, "2"),
        (20, "0"),
        (10, "2"),
        (20, "1"),
        (10, "0"),
        (20, "1"),
        (0, "CIRCLE"),
        (8, "holes"),
        (10, "1"),
        (20, "0.5"),
        (40, "0.25"),
        (0, "SPLINE"),
        (8, "plate"),
    ]);
    text += &pairs(&[(0, "ENDSEC"), (0, "EOF")]);
    let path = dir.join("plate.dxf");
    std::fs::write(&path, text).unwrap();
    let path = path.to_str().unwrap();
    let before = info(&r, &mut s, sk)["entities"].as_array().unwrap().len();
    let got = ok(&run(
        &r,
        &mut s,
        "sketch.import_dxf",
        json!({"sketch": sk, "path": path}),
    ))
    .clone();
    // inches from the file: 2 x 1 in is 50.8 x 25.4 mm; the spline is said to be left out
    assert_eq!(
        (got["lines"].as_u64(), got["circles"].as_u64()),
        (Some(4), Some(1))
    );
    assert!(near(got["unit_mm"].as_f64().unwrap(), 25.4));
    assert_eq!(got["skipped"]["SPLINE"], json!(1));
    let i = info(&r, &mut s, sk);
    let circle = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == json!("circle"))
        .unwrap();
    assert!(near(circle["radius"].as_f64().unwrap(), 0.25 * 25.4));
    assert!(
        near(circle["center"][0].as_f64().unwrap(), 25.4)
            && near(circle["center"][1].as_f64().unwrap(), 12.7)
    );
    // the outline is a profile with the hole in it: the plate's area less the hole's
    let regions = ok(&run(&r, &mut s, "part.regions", json!({"sketch": sk})))["regions"].clone();
    let areas: Vec<f64> = regions
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["area"].as_f64().unwrap())
        .collect();
    let plate = 50.8 * 25.4;
    let hole = std::f64::consts::PI * (0.25_f64 * 25.4).powi(2);
    assert!(
        areas.iter().any(|a| (a - (plate - hole)).abs() < 1e-3),
        "{areas:?}"
    );
    // one undo takes it all away
    ok(&run(&r, &mut s, "session.undo", json!({})));
    assert_eq!(
        info(&r, &mut s, sk)["entities"].as_array().unwrap().len(),
        before
    );
    ok(&run(&r, &mut s, "session.redo", json!({})));
    // millimetres by choice, a layer, an offset and a factor
    ok(&run(&r, &mut s, "session.undo", json!({})));
    let got = ok(&run(
        &r,
        &mut s,
        "sketch.import_dxf",
        json!({"sketch": sk, "path": path, "units": "mm", "layers": ["holes"], "offset": [10.0, 20.0], "scale": 2.0}),
    ))
    .clone();
    assert_eq!(
        (got["lines"].as_u64(), got["circles"].as_u64()),
        (Some(0), Some(1))
    );
    let i = info(&r, &mut s, sk);
    let circle = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == json!("circle"))
        .unwrap();
    assert!(near(circle["radius"].as_f64().unwrap(), 0.5));
    assert!(
        near(circle["center"][0].as_f64().unwrap(), 12.0)
            && near(circle["center"][1].as_f64().unwrap(), 21.0)
    );
    // not a DXF, a missing file and a bad unit are refused
    let junk = dir.join("junk.dxf");
    std::fs::write(&junk, "not a drawing\nat all\n").unwrap();
    for args in [
        json!({"sketch": sk, "path": junk.to_str().unwrap()}),
        json!({"sketch": sk, "path": dir.join("none.dxf").to_str().unwrap()}),
        json!({"sketch": sk, "path": path, "units": "furlong"}),
        json!({"sketch": sk, "path": path, "layers": ["nowhere"]}),
    ] {
        assert_eq!(
            run(&r, &mut s, "sketch.import_dxf", args)["ok"],
            json!(false)
        );
    }
}
