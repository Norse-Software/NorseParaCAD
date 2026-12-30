#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The fields of the dialogs against the commands they make: every field is one the command takes,
//! the values the dialog starts with make a command that works, what is not asked for is not
//! sent, and a feature read back gives the values it was made from.

use serde_json::{Value, json};
use sf_gui::featuredlg::*;

fn session() -> (sf_core::host::SessionHost, i64, i64, i64) {
    let h = sf_mcp::start_session(None);
    h.call("part.new", json!({}));
    h.call(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    let sk = |plane: &str, f: &dyn Fn(i64) -> (&'static str, Value)| {
        let id = h.call("sketch.new", json!({"plane": plane}))["result"]["sketch"]
            .as_i64()
            .unwrap();
        let (n, mut a) = f(id);
        a["sketch"] = json!(id);
        assert_eq!(h.call(n, a)["ok"], json!(true));
        id
    };
    let rect = sk("XY", &|_| {
        (
            "sketch.add_rectangle",
            json!({"corner1": [0, 10], "corner2": [15, 20]}),
        )
    });
    let circle = sk("XY", &|_| {
        (
            "sketch.add_circle",
            json!({"center": [20, 15], "radius": 3}),
        )
    });
    let line = sk("XZ", &|_| {
        ("sketch.add_line", json!({"from": [0, 0], "to": [0, 30]}))
    });
    (h, rect, circle, line)
}

#[test]
fn every_dialog_makes_a_command_that_works_from_its_first_values() {
    for spec in SPECS {
        if spec.target == Target::Cam {
            a_sheet_dialog_makes_a_command_that_works(spec);
            continue;
        }
        if spec.target == Target::Drawing {
            a_drawing_dialog_makes_a_command_that_works(spec);
            continue;
        }
        if spec.target == Target::Assembly {
            an_assembly_dialog_makes_a_command_that_works(spec);
            continue;
        }
        if spec.feature_type == "thread" {
            a_thread_dialog_makes_a_command_that_works(spec);
            continue;
        }
        // a flange and a bend need a sheet-metal part (and an edge that is clicked): their
        // dialogs are tried in sheetmetal.rs, with the mouse (F13.9)
        if matches!(
            spec.feature_type,
            "sheet_flange" | "sheet_hem" | "sheet_bend"
        ) {
            continue;
        }
        // a combine needs two bodies to pick from: tried with the mouse in feature_dialogs_parity.rs
        if spec.feature_type == "combine" {
            continue;
        }
        let (h, rect, circle, line) = session();
        let mut v = initial(spec);
        // fill in what the command needs and the dialog cannot guess
        let mut sketches = spec
            .fields
            .iter()
            .filter(|f| matches!(f.kind, FieldKind::Sketch | FieldKind::SketchOrSpace));
        let first = if spec.feature_type == "hole" {
            circle
        } else {
            rect
        };
        if let Some(f) = sketches.next() {
            v.insert(f.key.into(), json!(first));
        }
        if let Some(f) = sketches.next() {
            // a sweep: the profile is a circle, the path the line
            v.insert(f.key.into(), json!(line));
            v.insert("sketch_id".into(), json!(circle));
        }
        for f in spec.fields {
            match f.kind {
                FieldKind::Sketches => {
                    v.insert(f.key.into(), json!([rect, circle]));
                }
                FieldKind::Features => {
                    v.insert(f.key.into(), json!([1]));
                }
                FieldKind::Edges => {
                    v.insert(f.key.into(), json!([[20.0, 0.0, 0.0]]));
                }
                FieldKind::Faces => {
                    v.insert(f.key.into(), json!([[20.0, 15.0, 20.0]]));
                }
                // (the work-geometry windows: an edge or a face that is needed, here the front
                // bottom edge and the top face; a plane tangent to a flat face is added and says
                // when it is built that the face is not round)
                FieldKind::Edge if f.required => {
                    v.insert(f.key.into(), json!([20.0, 0.0, 0.0]));
                }
                FieldKind::Face if f.required => {
                    v.insert(f.key.into(), json!([20.0, 15.0, 20.0]));
                }
                FieldKind::Code => {
                    v.insert(f.key.into(), json!("result(box(10, 10, 10));"));
                }
                FieldKind::Text if f.required => {
                    v.insert(f.key.into(), json!("nothing.step"));
                }
                _ => {}
            }
        }
        if matches!(spec.feature_type, "import" | "mesh") {
            continue; // needs a file: tried with the real one in the window's tests
        }
        let a = args(spec, &v).unwrap_or_else(|e| panic!("{}: {e}", spec.button));
        let r = h.call(spec.command, a.clone());
        assert_eq!(r["ok"], json!(true), "{} {a}: {r}", spec.button);
        // and read back, the feature has the values the dialog was given
        let id = r["result"]["feature"]
            .as_i64()
            .or_else(|| r["result"]["id"].as_i64());
        let got = h.call("feature.get", json!({"feature": id.unwrap_or(5)}));
        assert_eq!(got["ok"], json!(true), "{}: {got}", spec.button);
        let back = from_feature(spec, &got["result"]["feature"]);
        for f in visible(spec, &v) {
            if matches!(
                f.kind,
                FieldKind::Edges | FieldKind::Faces | FieldKind::Face | FieldKind::Edge
            ) {
                continue;
            }
            let (mine, theirs) = (&v[f.key], &back[f.key]);
            // (changed with the sheet-metal windows, F13.9: a sheet base left blank in its radius
            // and K-factor is given the thickness and the rules table's value by the command, so
            // the feature has numbers where the dialog had none; the numbers are checked in
            // sheetmetal.rs)
            if spec.feature_type == "sheet_base"
                && f.kind == FieldKind::OptNumber
                && mine == &json!("")
            {
                continue;
            }
            let same = match (mine, theirs) {
                (Value::String(a), Value::String(b)) => {
                    a == b || a.parse::<f64>().ok() == b.parse::<f64>().ok()
                }
                (a, b) => a == b,
            };
            assert!(same, "{}.{}: {mine} became {theirs}", spec.button, f.key);
        }
    }
}

#[test]
fn what_is_not_asked_for_is_not_sent_and_what_is_typed_is_a_number_or_an_expression() {
    let hole = spec_for("Hole").unwrap();
    let mut v = initial(hole);
    v.insert("sketch_id".into(), json!(3));
    let a = args(hole, &v).unwrap();
    assert!(a.get("depth").is_none(), "through: no depth");
    assert!(a.get("cb_depth").is_none() && a.get("cs_angle").is_none());
    assert_eq!(a["diameter"], json!(5), "5, not 5.0");
    v.insert("through".into(), json!(false));
    assert_eq!(args(hole, &v).unwrap()["depth"], json!(10));
    v.insert("hole_type".into(), json!("countersink"));
    let a = args(hole, &v).unwrap();
    assert_eq!(
        (a["cb_diameter"].clone(), a["cs_angle"].clone()),
        (json!(10), json!(90))
    );
    assert!(a.get("cb_depth").is_none());
    v.insert("hole_type".into(), json!("counterbore"));
    let a = args(hole, &v).unwrap();
    assert!(a.get("cb_depth").is_some() && a.get("cs_angle").is_none());
    // numbers and expressions
    v.insert("diameter".into(), json!(" 2.5 "));
    assert_eq!(args(hole, &v).unwrap()["diameter"], json!(2.5));
    v.insert("diameter".into(), json!("width / 4"));
    assert_eq!(args(hole, &v).unwrap()["diameter"], json!("width / 4"));
    v.insert("diameter".into(), json!("  "));
    assert!(args(hole, &v).unwrap_err().contains("needs a number"));
    // a sketch is needed
    v.insert("diameter".into(), json!("5"));
    v.insert("sketch_id".into(), Value::Null);
    assert_eq!(
        args(hole, &v).unwrap_err(),
        "Choose: Sketch with the hole centres."
    );
    // the fixed field of a pattern goes with it
    let rect = spec_for("Rectangular Pattern").unwrap();
    let mut p = initial(rect);
    assert!(args(rect, &p).is_err(), "nothing to copy");
    p.insert("parents".into(), json!([4]));
    let a = args(rect, &p).unwrap();
    assert_eq!(
        (a["mode"].clone(), a["parents"].clone(), a["dir2"].clone()),
        (json!("rectangular"), json!([4]), json!("Y"))
    );
    let circ = spec_for("Circular Pattern").unwrap();
    let mut c = initial(circ);
    c.insert("parents".into(), json!([4]));
    let a = args(circ, &c).unwrap();
    assert_eq!(
        (a["mode"].clone(), a["axis"].clone()),
        (json!("circular"), json!("Z"))
    );
    assert!(a.get("angle").is_none(), "the whole turn: no angle");
    // edges and faces are sent as the places they were taken at; none chosen means none sent
    let fillet = spec_for("Fillet").unwrap();
    let mut f = initial(fillet);
    f.insert("edges".into(), json!([[20.0, 0.0, 0.0]]));
    assert_eq!(
        args(fillet, &f).unwrap()["edges"],
        json!([{"near": [20.0, 0.0, 0.0]}])
    );
    f.insert("edges".into(), json!([]));
    assert_eq!(args(fillet, &f).unwrap_err(), "Choose: Edges.");
    f.insert("edges".into(), json!([[20.0, 0.0, 0.0]]));
    f.insert("all_edges".into(), json!(true));
    assert!(
        args(fillet, &f).unwrap().get("edges").is_none(),
        "every edge: no list"
    );
    f.insert("all_edges".into(), json!(false));
    f.insert("edges".into(), Value::Null);
    assert!(
        args(fillet, &f).unwrap().get("edges").is_none(),
        "left as it is"
    );
}

#[test]
fn a_change_sends_only_what_differs_and_every_button_has_its_dialog() {
    let ext = spec_for("Extrude").unwrap();
    let feature = json!({"type": "extrude", "sketch_id": 2, "distance": "10", "extent": "distance",
                         "operation": "join", "reversed": false, "taper": "0", "id": 3});
    let mut v = from_feature(ext, &feature);
    assert_eq!(v["distance"], json!("10"));
    assert_eq!(
        changes(ext, &v, &feature).unwrap(),
        json!({}),
        "nothing changed, nothing sent"
    );
    v.insert("distance".into(), json!("12"));
    v.insert("reversed".into(), json!(true));
    assert_eq!(
        changes(ext, &v, &feature).unwrap(),
        json!({"distance": 12, "reversed": true})
    );
    v.insert("distance".into(), json!("10.0"));
    v.insert("reversed".into(), json!(false));
    assert_eq!(changes(ext, &v, &feature).unwrap(), json!({}), "10.0 is 10");
    // the buttons of the ribbon that make features all have a dialog, and each kind has one to change it
    for b in [
        "Extrude",
        "Revolve",
        "Sweep",
        "Loft",
        "Hole",
        "Fillet",
        "Chamfer",
        "Shell",
        "Mirror",
        "Rectangular Pattern",
        "Circular Pattern",
        "Plane",
        "Move Body",
    ] {
        assert!(spec_for(b).is_some(), "{b}");
    }
    for t in [
        "extrude",
        "revolve",
        "sweep",
        "loft",
        "hole",
        "fillet",
        "chamfer",
        "shell",
        "mirror",
        "pattern",
        "workplane",
        "move",
        "import",
    ] {
        assert!(spec_of_type(t).is_some(), "{t}");
    }
    assert!(spec_for("Box").is_none());
}

/// The dialogs of an assembly: the same, in an assembly of a plate and a post.
fn an_assembly_dialog_makes_a_command_that_works(spec: &Spec) {
    let dir = std::env::temp_dir().join(format!("sf-featuredlg-asm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = sf_mcp::start_session(Some(dir));
    for (n, size) in [("plate", [80, 60, 6]), ("post", [6, 6, 40])] {
        let d = h.call("part.new", json!({}))["result"]["doc"].clone();
        h.call(
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
        );
        h.call(
            "document.save",
            json!({"doc": d, "path": format!("{n}.sforge"), "overwrite": true}),
        );
    }
    let a = h.call("assembly.new", json!({}))["result"]["doc"].clone();
    for n in ["plate", "post"] {
        h.call(
            "assembly.place",
            json!({"doc": a, "path": format!("{n}.sforge")}),
        );
    }
    let mut v = initial(spec);
    for f in spec.fields {
        match (f.kind, f.key) {
            (FieldKind::Side, "a") => {
                v.insert(
                    "a".into(),
                    json!({"occurrence": "plate:1", "face": {"where": {"facing": "top"}}}),
                );
            }
            (FieldKind::Side, _) => {
                v.insert(
                    f.key.into(),
                    json!({"occurrence": "post:1", "face": {"where": {"facing": "bottom"}}}),
                );
            }
            (FieldKind::Component, _) => {
                v.insert(f.key.into(), json!("post:1"));
            }
            _ => {}
        }
    }
    let mut args = args(spec, &v).unwrap_or_else(|e| panic!("{}: {e}", spec.button));
    args["doc"] = a;
    let r = h.call(spec.command, args.clone());
    let fine = r["ok"] == json!(true) || r["error"]["code"] == json!("cannot_pair");
    assert!(fine, "{} {args}: {r}", spec.button);
}

#[test]
fn a_position_needs_exactly_three_numbers() {
    let mv = spec_for("Move Component").unwrap();
    let mut v = initial(mv);
    v.insert("occurrence".into(), json!("post:1"));
    assert_eq!(args(mv, &v).unwrap()["position"], json!([0.0, 0.0, 0.0]));
    v.insert("position".into(), json!(["1", "2"]));
    assert!(args(mv, &v).unwrap_err().contains("three numbers"));
    v.insert("position".into(), json!(["1", "2", "3", "4"]));
    assert!(args(mv, &v).unwrap_err().contains("three numbers"));
    v.insert("position".into(), json!(["1", "x", "3"]));
    assert!(args(mv, &v).unwrap_err().contains("three numbers"));
    v.insert("position".into(), json!([" 1 ", "2.5", "-3"]));
    assert_eq!(args(mv, &v).unwrap()["position"], json!([1.0, 2.5, -3.0]));
    // the component must be named
    v.insert("occurrence".into(), serde_json::Value::Null);
    assert_eq!(args(mv, &v).unwrap_err(), "Choose: Component.");
}

/// The dialogs of a drawing: the same, on a drawing of a block, with a view to start from.
fn a_drawing_dialog_makes_a_command_that_works(spec: &Spec) {
    let dir = std::env::temp_dir().join(format!("sf-featuredlg-drw-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = sf_mcp::start_session(Some(dir));
    let d = h.call("part.new", json!({}))["result"]["doc"].clone();
    h.call(
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    h.call(
        "document.save",
        json!({"doc": d, "path": "block.sforge", "overwrite": true}),
    );
    let a = h.call("assembly.new", json!({}))["result"]["doc"].clone();
    h.call("assembly.place", json!({"doc": a, "path": "block.sforge"}));
    h.call(
        "document.save",
        json!({"doc": a, "path": "asm.sforge", "overwrite": true}),
    );
    let dr = h.call("drawing.new", json!({}))["result"]["doc"].clone();
    let base = h.call(
        "drawing.add_view",
        json!({"doc": dr, "kind": "base", "file": "asm.sforge", "orientation": "front"}),
    )["result"]["view"]
        .clone();
    let mut v = initial(spec);
    for f in spec.fields {
        match f.kind {
            FieldKind::View => {
                v.insert(f.key.into(), base.clone());
            }
            FieldKind::File => {
                v.insert(
                    f.key.into(),
                    json!(if spec.command == "drawing.add_balloon" {
                        "block.sforge"
                    } else {
                        "asm.sforge"
                    }),
                );
            }
            _ => {}
        }
    }
    if spec.button == "Detail View" {
        v.insert("centre".into(), json!(["-20", "-10"]));
        v.insert("radius".into(), json!("8"));
    }
    let mut args = args(spec, &v).unwrap_or_else(|e| panic!("{}: {e}", spec.button));
    args["doc"] = dr;
    let r = h.call(spec.command, args.clone());
    assert_eq!(r["ok"], json!(true), "{} {args}: {r}", spec.button);
}

/// The dialogs of a cutting sheet: the starting values make a command the sheet takes.
fn a_sheet_dialog_makes_a_command_that_works(spec: &Spec) {
    let h = sf_mcp::start_session(None);
    let c = h.call("cam.new", json!({}))["result"]["doc"].clone();
    let v = initial(spec);
    let mut args = args(spec, &v).unwrap_or_else(|e| panic!("{}: {e}", spec.button));
    args["doc"] = c;
    let r = h.call(spec.command, args.clone());
    assert_eq!(r["ok"], json!(true), "{} {args}: {r}", spec.button);
    // a margin or a width that is not allowed is the session's to refuse
    if spec.button == "Sheet" {
        let mut bad = v.clone();
        bad.insert("width".into(), json!("-5"));
        let mut args = args_of(spec, &bad);
        args["doc"] = h.call("cam.new", json!({}))["result"]["doc"].clone();
        assert_eq!(h.call(spec.command, args)["ok"], json!(false));
    }
}

fn args_of(spec: &Spec, v: &Values) -> Value {
    args(spec, v).unwrap()
}

/// The Thread dialog needs a round face: a shaft of 8 across, and the face picked by a point on it.
fn a_thread_dialog_makes_a_command_that_works(spec: &Spec) {
    let h = sf_mcp::start_session(None);
    h.call("part.new", json!({}));
    h.call(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 4, "b": 30}),
    );
    let mut v = initial(spec);
    // nothing is made until a thread is chosen (the face is asked of the session, which says if it
    // is missing)
    assert!(args(spec, &v).unwrap_err().contains("Thread is needed"));
    v.insert("face".into(), json!([4.0, 0.0, 10.0]));
    v.insert("standard".into(), json!("M8"));
    v.insert("modelled".into(), json!(true));
    v.insert("length".into(), json!("12"));
    let a = args(spec, &v).unwrap();
    assert_eq!(a["standard"], "M8");
    assert!(a.get("from_top").is_some() || a.get("modelled").is_some());
    let r = h.call(spec.command, a.clone());
    assert_eq!(r["ok"], json!(true), "{a}: {r}");
    let id = r["result"]["feature"].as_i64().unwrap();
    let got = h.call("feature.get", json!({"feature": id}));
    let back = from_feature(spec, &got["result"]["feature"]);
    assert_eq!(back["standard"], json!("M8"));
    assert_eq!(back["modelled"], json!(true));
    assert_eq!(back["length"], json!("12"));
}

#[test]
fn a_hole_for_a_thread_asks_for_the_screw_and_not_the_diameter() {
    let hole = spec_for("Hole").unwrap();
    let mut v = initial(hole);
    v.insert("sketch_id".into(), json!(3));
    let keys = |v: &serde_json::Map<String, Value>| -> Vec<&str> {
        visible(hole, v).iter().map(|f| f.key).collect()
    };
    // no thread: the diameter and the kind of hole, and nothing about screws
    let k = keys(&v);
    assert!(k.contains(&"diameter") && k.contains(&"hole_type"));
    assert!(!k.contains(&"purpose") && !k.contains(&"fit") && !k.contains(&"thread_length"));
    let a = args(hole, &v).unwrap();
    assert!(a.get("standard").is_none() && a.get("purpose").is_none());
    // a screw size: the sizes come from the tables, so the diameter and the recesses go
    v.insert("standard".into(), json!("M6"));
    let k = keys(&v);
    assert!(!k.contains(&"diameter") && !k.contains(&"hole_type") && !k.contains(&"cb_depth"));
    assert!(k.contains(&"purpose") && k.contains(&"fit") && k.contains(&"head"));
    assert!(
        !k.contains(&"thread_length") && !k.contains(&"modelled"),
        "a bolt goes through it"
    );
    let a = args(hole, &v).unwrap();
    assert_eq!(
        (
            a["standard"].clone(),
            a["purpose"].clone(),
            a["fit"].clone(),
            a["head"].clone()
        ),
        (
            json!("M6"),
            json!("clearance"),
            json!("medium"),
            json!("none")
        )
    );
    assert!(a.get("diameter").is_none());
    // tapped: the thread, and not the fit or the head
    v.insert("purpose".into(), json!("tapped"));
    let k = keys(&v);
    assert!(k.contains(&"thread_length") && k.contains(&"modelled"));
    assert!(!k.contains(&"fit") && !k.contains(&"head"));
    let a = args(hole, &v).unwrap();
    assert_eq!(a["purpose"], "tapped");
    assert!(a.get("fit").is_none());
    // taking the thread away brings the diameter back
    v.insert("standard".into(), json!(""));
    assert!(keys(&v).contains(&"diameter"));
}

#[test]
fn a_hole_made_from_the_dialog_for_each_kind_of_screw_hole_is_the_hole_the_command_makes() {
    let hole = spec_for("Hole").unwrap();
    for (extra, drill) in [
        (json!({"standard": "M6"}), 6.6),
        (json!({"standard": "M6", "head": "socket_cap"}), 6.6),
        (
            json!({"standard": "M6", "head": "countersunk", "fit": "close"}),
            6.4,
        ),
        (json!({"standard": "M8", "purpose": "tapped"}), 6.8),
        (
            json!({"standard": "M8", "purpose": "tapped", "modelled": true, "thread_length": "10"}),
            6.8,
        ),
    ] {
        let (h, _, circle, _) = session();
        let mut v = initial(hole);
        v.insert("sketch_id".into(), json!(circle));
        for (k, x) in extra.as_object().unwrap() {
            v.insert(k.clone(), x.clone());
        }
        let a = args(hole, &v).unwrap();
        let r = h.call(hole.command, a.clone());
        assert_eq!(r["ok"], json!(true), "{a}: {r}");
        let th = h.call("part.threads", json!({}));
        assert_eq!(
            th["result"]["threads"][0]["hole_diameter"],
            json!(drill),
            "{a}"
        );
        let got = h.call("feature.get", json!({"feature": r["result"]["feature"]}));
        let back = from_feature(hole, &got["result"]["feature"]);
        assert_eq!(back["standard"], v["standard"], "{a}");
    }
}

// ------------------------------------------------------------------ the variants of the part features

fn set(v: &mut Values, k: &str, x: Value) {
    v.insert(k.into(), x);
}

#[test]
fn a_chamfer_sends_the_fields_of_its_mode_and_no_others() {
    let spec = spec_for("Chamfer").unwrap();
    let mut v = initial(spec);
    set(&mut v, "edges", json!([[20.0, 0.0, 20.0]]));
    let a = args_of(spec, &v);
    assert_eq!(a["mode"], json!("equal"));
    for k in ["distance2", "angle", "flip"] {
        assert!(a.get(k).is_none(), "{k} in {a}");
    }
    set(&mut v, "mode", json!("two_distances"));
    set(&mut v, "distance2", json!("4"));
    set(&mut v, "flip", json!(true));
    let a = args_of(spec, &v);
    assert_eq!(
        (a["distance2"].clone(), a["flip"].clone()),
        (json!(4), json!(true))
    );
    assert!(a.get("angle").is_none(), "{a}");
    set(&mut v, "mode", json!("distance_angle"));
    set(&mut v, "angle", json!("30"));
    let a = args_of(spec, &v);
    assert_eq!(
        (a["angle"].clone(), a["flip"].clone()),
        (json!(30), json!(true))
    );
    assert!(a.get("distance2").is_none(), "{a}");
    // each of them is a command that works
    let (h, ..) = session();
    for mode in ["equal", "two_distances", "distance_angle"] {
        // the values the window starts with, in each mode, are a chamfer
        let mut v = initial(spec);
        set(&mut v, "edges", json!([[20.0, 0.0, 20.0]]));
        set(&mut v, "mode", json!(mode));
        let a = args_of(spec, &v);
        let r = h.call("feature.add_chamfer", a.clone());
        assert_eq!(r["ok"], json!(true), "{a}: {r}");
        // every mode starts at a leg of 1 on each face: a prism of 1/2 * 1 * 1 * 40 comes off
        let got = r["result"]["bodies"][0]["volume"].as_f64().unwrap();
        assert!((got - (24000.0 - 20.0)).abs() < 1e-6, "{mode}: {got}");
        h.call("session.undo", json!({}));
    }
    // a blank number is asked for
    set(&mut v, "mode", json!("two_distances"));
    set(&mut v, "distance2", json!(""));
    assert!(args(spec, &v).is_err());
}

#[test]
fn a_fillet_sends_its_second_radius_only_when_it_is_typed_and_not_for_every_edge() {
    let spec = spec_for("Fillet").unwrap();
    let mut v = initial(spec);
    set(&mut v, "edges", json!([[20.0, 0.0, 20.0]]));
    assert!(args_of(spec, &v).get("radius_end").is_none(), "blank");
    set(&mut v, "radius_end", json!("4"));
    assert_eq!(args_of(spec, &v)["radius_end"], json!(4));
    set(&mut v, "radius_end", json!("x"));
    assert!(args(spec, &v).is_err(), "a word is not a radius");
    set(&mut v, "radius_end", json!("4"));
    set(&mut v, "all_edges", json!(true));
    assert!(args_of(spec, &v).get("radius_end").is_none());
    assert!(visible(spec, &v).iter().all(|f| f.key != "radius_end"));
    // read back from the file, where it is a number or an expression
    for stored in [json!(4), json!("4")] {
        let f = json!({"type": "fillet", "radius": "2", "radius_end": stored, "all_edges": false});
        assert_eq!(from_feature(spec, &f)["radius_end"], json!("4"));
    }
}

#[test]
fn turn_about_the_construction_line_sends_no_axis_and_a_line_or_an_edge_name_theirs() {
    let spec = spec_for("Revolve").unwrap();
    let (h, rect, ..) = session();
    // a sketch with one construction line, on the front plane, and a rectangle beside it
    let sk = h.call("sketch.new", json!({"plane": "XZ"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    let r = h.call(
        "sketch.add_line",
        json!({"sketch": sk, "from": [0, 0], "to": [20, 20], "construction": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    h.call(
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [10, 0], "corner2": [15, 5]}),
    );
    let mut v = initial(spec);
    set(&mut v, "sketch_id", json!(sk));
    set(&mut v, "axis", json!("construction"));
    // a body of its own: the box is in the part too
    set(&mut v, "operation", json!("new"));
    let a = args_of(spec, &v);
    for k in ["axis", "axis_line", "axis_edge"] {
        assert!(a.get(k).is_none(), "{k} in {a}");
    }
    let r = h.call("feature.add_revolve", a);
    assert_eq!(r["ok"], json!(true), "{r}");
    let want = 2.0 * std::f64::consts::PI * (10.0 / 2.0_f64.sqrt()) * 25.0;
    let got = h.call("part.measure", json!({}))["result"]["bodies"][1]["volume"]
        .as_f64()
        .unwrap();
    assert!((got - want).abs() < 1e-3, "{got} want {want}");
    h.call("session.undo", json!({}));

    // the sketch's own axes and the world's are still sent as they were
    for word in ["X", "Y", "world_x", "world_y", "world_z"] {
        set(&mut v, "axis", json!(word));
        assert_eq!(args_of(spec, &v)["axis"], json!(word));
    }
    // a line: its number, and no axis; blank is asked for
    set(&mut v, "axis", json!("line"));
    assert!(args(spec, &v).is_err());
    set(&mut v, "axis_line", json!("3"));
    let a = args_of(spec, &v);
    assert_eq!(a["axis_line"], json!(3));
    assert!(a.get("axis").is_none(), "{a}");
    let r = h.call("feature.add_revolve", a);
    assert_eq!(r["ok"], json!(true), "{r}");
    h.call("session.undo", json!({}));
    // an edge: a place near it; none yet is asked for; the one the feature has is kept
    set(&mut v, "axis", json!("edge"));
    assert!(args(spec, &v).unwrap_err().contains("Edge to turn about"));
    set(&mut v, "axis_edge", json!([40.0, 0.0, 10.0]));
    let a = args_of(spec, &v);
    assert_eq!(a["axis_edge"], json!({"near": [40.0, 0.0, 10.0]}));
    assert!(
        a.get("axis").is_none() && a.get("axis_line").is_none(),
        "{a}"
    );
    set(&mut v, "axis_edge", json!("kept"));
    assert!(args_of(spec, &v).get("axis_edge").is_none());
    // the fields of the other ways are not asked for
    set(&mut v, "axis", json!("X"));
    let keys: Vec<&str> = visible(spec, &v).iter().map(|f| f.key).collect();
    assert!(!keys.contains(&"axis_line") && !keys.contains(&"axis_edge"));
    let _ = rect;
}

#[test]
fn a_revolve_read_back_says_how_its_axis_is_named_and_a_change_drops_the_old_way() {
    let spec = spec_for("Revolve").unwrap();
    let base = |extra: Value| {
        let mut f = json!({"type": "revolve", "sketch_id": 2, "angle": "360", "operation": "join",
                           "reversed": false, "both": false, "body_name": ""});
        for (k, x) in extra.as_object().unwrap() {
            f[k] = x.clone();
        }
        f
    };
    // no axis in the file: the sketch's guide line
    let none = base(json!({}));
    let v = from_feature(spec, &none);
    assert_eq!(v["axis"], json!("construction"));
    assert_eq!(
        changes(spec, &v, &none).unwrap(),
        json!({}),
        "nothing changed"
    );
    // a line, by either of its old and new names
    for f in [
        base(json!({"axis_line": 7})),
        base(json!({"axis": "entity", "axis_entity": 7})),
    ] {
        let v = from_feature(spec, &f);
        assert_eq!(
            (v["axis"].clone(), v["axis_line"].clone()),
            (json!("line"), json!("7"))
        );
    }
    let line = base(json!({"axis_line": 7}));
    assert_eq!(
        changes(spec, &from_feature(spec, &line), &line).unwrap(),
        json!({})
    );
    // an edge the part kept: not asked for again
    let edge = base(json!({"axis_ref": {"kind": "edge", "index": 3}}));
    let v = from_feature(spec, &edge);
    assert_eq!(
        (v["axis"].clone(), v["axis_edge"].clone()),
        (json!("edge"), json!("kept"))
    );
    assert_eq!(changes(spec, &v, &edge).unwrap(), json!({}));
    // a world axis stays one
    let w = base(json!({"axis": "world_z"}));
    assert_eq!(from_feature(spec, &w)["axis"], json!("world_z"));
    // to the guide line from each of the others: the old name is cleared
    let mut to_guide = from_feature(spec, &w);
    set(&mut to_guide, "axis", json!("construction"));
    assert_eq!(changes(spec, &to_guide, &w).unwrap(), json!({"axis": null}));
    let mut v = from_feature(spec, &line);
    set(&mut v, "axis", json!("construction"));
    assert_eq!(
        changes(spec, &v, &line).unwrap(),
        json!({"axis_line": null})
    );
    let mut v = from_feature(spec, &edge);
    set(&mut v, "axis", json!("construction"));
    assert_eq!(
        changes(spec, &v, &edge).unwrap(),
        json!({"axis_edge": null})
    );
    // from the guide line to a line or a world axis: the new name alone
    let mut v = from_feature(spec, &none);
    set(&mut v, "axis", json!("world_x"));
    assert_eq!(
        changes(spec, &v, &none).unwrap(),
        json!({"axis": "world_x"})
    );
    set(&mut v, "axis", json!("line"));
    set(&mut v, "axis_line", json!("9"));
    assert_eq!(changes(spec, &v, &none).unwrap(), json!({"axis_line": 9}));
}

#[test]
fn a_chamfer_or_fillet_changed_to_a_simpler_form_clears_what_the_form_no_longer_has() {
    let ch = spec_for("Chamfer").unwrap();
    let f = json!({"type": "chamfer", "distance": "3", "mode": "two_distances",
                   "distance2": "5", "flip": true, "all_edges": false});
    let mut v = from_feature(ch, &f);
    assert_eq!(v["mode"], json!("two_distances"));
    assert_eq!(v["distance2"], json!("5"));
    assert_eq!(v["flip"], json!(true));
    assert_eq!(changes(ch, &v, &f).unwrap(), json!({}));
    set(&mut v, "mode", json!("equal"));
    assert_eq!(
        changes(ch, &v, &f).unwrap(),
        json!({"mode": "equal", "distance2": null, "flip": false})
    );
    let f = json!({"type": "chamfer", "distance": "3", "mode": "distance_angle", "angle": "30", "all_edges": false});
    let mut v = from_feature(ch, &f);
    set(&mut v, "mode", json!("two_distances"));
    assert_eq!(
        changes(ch, &v, &f).unwrap(),
        json!({"mode": "two_distances", "distance2": 1, "flip": false, "angle": null})
    );
    let fi = spec_for("Fillet").unwrap();
    let f = json!({"type": "fillet", "radius": "2", "radius_end": "4", "all_edges": false});
    let mut v = from_feature(fi, &f);
    assert_eq!(changes(fi, &v, &f).unwrap(), json!({}));
    set(&mut v, "radius_end", json!(""));
    assert_eq!(changes(fi, &v, &f).unwrap(), json!({"radius_end": null}));
    // a feature made without them has nothing to clear
    let plain = json!({"type": "fillet", "radius": "2", "all_edges": false});
    let v = from_feature(fi, &plain);
    assert_eq!(changes(fi, &v, &plain).unwrap(), json!({}));
}

#[test]
fn a_field_can_be_asked_for_by_not_a_value_or_by_one_of_several() {
    let dr = spec_for("Draft").unwrap();
    let mut v = initial(dr);
    let shown = |v: &Values| -> Vec<&str> { visible(dr, v).iter().map(|f| f.key).collect() };
    assert_eq!(v["neutral"], json!("bottom"));
    assert!(!shown(&v).contains(&"neutral_offset"));
    for plane in ["XY", "XZ", "YZ"] {
        set(&mut v, "neutral", json!(plane));
        assert!(shown(&v).contains(&"neutral_offset"), "{plane}");
    }
    set(&mut v, "neutral", json!("top"));
    assert!(!shown(&v).contains(&"neutral_offset"));
    // not "equal": the tick box that goes with the other modes
    let ch = spec_for("Chamfer").unwrap();
    let mut v = initial(ch);
    let flip = |v: &Values| visible(ch, v).iter().any(|f| f.key == "flip");
    assert!(!flip(&v));
    set(&mut v, "mode", json!("two_distances"));
    assert!(flip(&v));
    set(&mut v, "mode", json!("distance_angle"));
    assert!(flip(&v));
    // and a value that is only "not" is still the empty test
    let hole = spec_for("Hole").unwrap();
    let mut v = initial(hole);
    assert!(visible(hole, &v).iter().any(|f| f.key == "diameter"));
    set(&mut v, "standard", json!("M6"));
    assert!(visible(hole, &v).iter().all(|f| f.key != "diameter"));
}

#[test]
fn draft_split_and_thicken_have_their_dialogs_and_send_what_the_commands_take() {
    for (button, kind) in [
        ("Draft", "draft"),
        ("Split", "split"),
        ("Thicken", "thicken"),
    ] {
        assert_eq!(spec_for(button).unwrap().feature_type, kind);
        assert!(spec_of_type(kind).is_some());
    }
    let (h, ..) = session();
    // draft: the four sides of the box (a point on each), pulled up, from the bottom
    let spec = spec_for("Draft").unwrap();
    let mut v = initial(spec);
    assert!(args(spec, &v).is_err(), "faces are needed");
    set(
        &mut v,
        "faces",
        json!([
            [20.0, 0.0, 10.0],
            [40.0, 15.0, 10.0],
            [20.0, 30.0, 10.0],
            [0.0, 15.0, 10.0]
        ]),
    );
    let a = args_of(spec, &v);
    assert_eq!(a["pull_direction"], json!("z"));
    assert_eq!(a["angle_deg"], json!(5));
    assert_eq!(a["neutral"], json!("bottom"));
    assert!(a.get("neutral_offset").is_none(), "{a}");
    for dir in ["z", "-z", "x", "-x", "y", "-y"] {
        set(&mut v, "pull_direction", json!(dir));
        let r = h.call("feature.add_draft", args_of(spec, &v));
        // a draft of a box about a plane through a face: the command may refuse the direction,
        // but never the shape of the arguments
        assert!(
            r["ok"] == json!(true) || r["error"]["code"] != json!("invalid_input"),
            "{dir}: {r}"
        );
        if r["ok"] == json!(true) {
            h.call("session.undo", json!({}));
        }
    }
    // split
    let spec = spec_for("Split").unwrap();
    let mut v = initial(spec);
    let a = args_of(spec, &v);
    assert_eq!(a, json!({"plane": "XY", "offset": 0, "keep": "both"}));
    set(&mut v, "keep", json!("above"));
    set(&mut v, "offset", json!("8"));
    set(&mut v, "body_name", json!("Solid1"));
    let a = args_of(spec, &v);
    assert_eq!(a["body_name"], json!("Solid1"));
    assert_eq!(h.call("feature.add_split", a)["ok"], json!(true));
    // thicken
    let spec = spec_for("Thicken").unwrap();
    let mut v = initial(spec);
    assert!(args(spec, &v).is_err());
    set(&mut v, "faces", json!([[20.0, 15.0, 20.0]]));
    set(&mut v, "thickness", json!("3"));
    let a = args_of(spec, &v);
    assert_eq!(
        (
            a["direction"].clone(),
            a["operation"].clone(),
            a["thickness"].clone()
        ),
        (json!("outward"), json!("new"), json!(3))
    );
}

#[test]
fn a_loft_warns_for_sketches_that_cross_or_share_a_plane_and_not_for_parallel_ones() {
    let up = [0.0, 0.0, 1.0];
    // two parallel planes 30 apart (one facing the other way): fine
    assert_eq!(
        loft_warning(&[([0.0, 0.0, 0.0], up), ([0.0, 0.0, 30.0], [0.0, 0.0, -1.0])]),
        None
    );
    // a plane tilted 10 degrees is still roughly parallel
    let t = 10.0_f64.to_radians();
    assert_eq!(
        loft_warning(&[([0.0; 3], up), ([0.0, 0.0, 30.0], [t.sin(), 0.0, t.cos()])]),
        None
    );
    // one on top and one on the front cross each other
    let w = loft_warning(&[([0.0; 3], up), ([0.0; 3], [0.0, -1.0, 0.0])]).unwrap();
    assert!(w.starts_with("The sketches cross"), "{w}");
    // a pair that is parallel but then one that is not: the later pair is found
    assert!(
        loft_warning(&[
            ([0.0; 3], up),
            ([0.0, 0.0, 10.0], up),
            ([0.0, 0.0, 20.0], [1.0, 0.0, 0.0])
        ])
        .is_some()
    );
    // the same plane twice leaves no height
    let w = loft_warning(&[([0.0; 3], up), ([5.0, 5.0, 0.0], up)]).unwrap();
    assert!(w.contains("same plane"), "{w}");
    assert_eq!(loft_warning(&[([0.0; 3], up)]), None);
}

#[test]
fn a_sweep_starts_with_the_first_closed_sketch_as_profile_and_the_first_open_as_path() {
    // ids 1 (open), 2 (closed), 3 (open), 4 (closed)
    let s = [(1, Some(0)), (2, Some(1)), (3, Some(0)), (4, Some(2))];
    assert_eq!(sweep_defaults(&s), (Some(2), Some(1)));
    // nothing closed: no profile; nothing open: no path
    assert_eq!(sweep_defaults(&[(1, Some(0))]), (None, Some(1)));
    assert_eq!(sweep_defaults(&[(1, Some(3))]), (Some(1), None));
    assert_eq!(sweep_defaults(&[]), (None, None));
    assert_eq!(sweep_defaults(&[(1, None)]), (None, None));
}
