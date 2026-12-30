#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The geometry toolkit builds what the old program's toolkit built: the same volume, area, box,
//! centre of mass and counts of solids, faces, edges and vertices, for every recipe in
//! `oracle/toolkit.json` (made by `oracle/export_toolkit.py`), and refuses what it refused.

use std::path::PathBuf;

use serde_json::Value;
use sf_script::geometry::{self as geo, Axis, PathLine, Profile, Solid, V3};

#[derive(Clone)]
enum Val {
    Solid(Solid),
    Profile(Profile),
    Path(PathLine),
    Num(f64),
    Text(String),
    List(Vec<Val>),
}

fn num(v: &Val) -> f64 {
    match v {
        Val::Num(n) => *n,
        _ => panic!("a number was expected"),
    }
}

fn v3(v: &Val) -> V3 {
    let Val::List(l) = v else {
        panic!("three numbers were expected")
    };
    [num(&l[0]), num(&l[1]), num(&l[2])]
}

fn axis(v: &Val) -> Axis {
    match v {
        Val::Text(t) => Axis::Named(t.clone()),
        other => Axis::Vector(v3(other)),
    }
}

fn solid(v: &Val) -> Solid {
    match v {
        Val::Solid(s) => s.clone(),
        _ => panic!("a solid was expected"),
    }
}

fn value(node: &Value) -> Result<Val, String> {
    match node {
        Value::Number(n) => Ok(Val::Num(n.as_f64().unwrap())),
        Value::String(s) => Ok(Val::Text(s.clone())),
        Value::Bool(b) => Ok(Val::Num(f64::from(u8::from(*b)))),
        Value::Array(a) => Ok(Val::List(a.iter().map(value).collect::<Result<_, _>>()?)),
        Value::Object(_) => build(node),
        Value::Null => Err("null".to_owned()),
    }
}

fn points2(v: &Val) -> Vec<[f64; 2]> {
    let Val::List(l) = v else { panic!() };
    l.iter()
        .map(|p| {
            let Val::List(p) = p else { panic!() };
            [num(&p[0]), num(&p[1])]
        })
        .collect()
}

fn points3(v: &Val) -> Vec<V3> {
    let Val::List(l) = v else { panic!() };
    l.iter().map(v3).collect()
}

fn flatten(v: &Val, out: &mut Vec<Solid>) {
    match v {
        Val::Solid(s) => out.push(s.clone()),
        Val::List(l) => l.iter().for_each(|x| flatten(x, out)),
        _ => panic!("a solid was expected"),
    }
}

fn build(node: &Value) -> Result<Val, String> {
    let args: Vec<Val> = node["args"]
        .as_array()
        .map(|a| a.iter().map(value).collect::<Result<_, _>>())
        .transpose()?
        .unwrap_or_default();
    let name = node["f"].as_str().unwrap();
    if let Some(on) = node.get("on") {
        let target = build(on)?;
        return match (name, target) {
            ("move", Val::Solid(s)) => s
                .translate(num(&args[0]), num(&args[1]), num(&args[2]))
                .map(Val::Solid),
            ("move_to", Val::Solid(s)) => s
                .move_to(num(&args[0]), num(&args[1]), num(&args[2]))
                .map(Val::Solid),
            ("rotate", Val::Solid(s)) => s
                .rotate(&axis(&args[0]), num(&args[1]), v3(&args[2]))
                .map(Val::Solid),
            ("mirror", Val::Solid(s)) => {
                let Val::Text(plane) = &args[0] else { panic!() };
                s.mirror(plane, v3(&args[1])).map(Val::Solid)
            }
            ("scale", Val::Solid(s)) => s.scale(num(&args[0]), v3(&args[1])).map(Val::Solid),
            ("fillet", Val::Solid(s)) => s.fillet(num(&args[0])).map(Val::Solid),
            ("chamfer", Val::Solid(s)) => s.chamfer(num(&args[0])).map(Val::Solid),
            ("repeat", Val::Solid(s)) => s
                .repeat(
                    num(&args[0]) as i64,
                    num(&args[1]),
                    num(&args[2]),
                    num(&args[3]),
                )
                .map(Val::Solid),
            ("repeat_around", Val::Solid(s)) => s
                .repeat_around(
                    num(&args[0]) as i64,
                    &axis(&args[1]),
                    num(&args[2]),
                    v3(&args[3]),
                )
                .map(Val::Solid),
            ("join", Val::Solid(s)) => s.join(&solid(&args[0])).map(Val::Solid),
            ("cut", Val::Solid(s)) => s.cut(&solid(&args[0])).map(Val::Solid),
            ("common", Val::Solid(s)) => s.common(&solid(&args[0])).map(Val::Solid),
            ("extrude", Val::Profile(p)) => p.extrude(num(&args[0]), num(&args[1])).map(Val::Solid),
            ("revolve", Val::Profile(p)) => {
                p.revolve(num(&args[0]), &axis(&args[1])).map(Val::Solid)
            }
            ("sweep", Val::Profile(p)) => {
                let Val::Path(path) = &args[0] else { panic!() };
                p.sweep(path).map(Val::Solid)
            }
            ("profile_move", Val::Profile(p)) => {
                p.translate(num(&args[0]), num(&args[1])).map(Val::Profile)
            }
            (other, _) => panic!("no method {other} on that"),
        };
    }
    match name {
        "box" => geo::box_(
            num(&args[0]),
            num(&args[1]),
            num(&args[2]),
            num(&args[3]) != 0.0,
        )
        .map(Val::Solid),
        "cylinder" => geo::cylinder(num(&args[0]), num(&args[1]), &axis(&args[2])).map(Val::Solid),
        "cone" => {
            geo::cone(num(&args[0]), num(&args[1]), num(&args[2]), &axis(&args[3])).map(Val::Solid)
        }
        "sphere" => geo::sphere(num(&args[0])).map(Val::Solid),
        "torus" => geo::torus(num(&args[0]), num(&args[1]), &axis(&args[2])).map(Val::Solid),
        "tube" => {
            geo::tube(num(&args[0]), num(&args[1]), num(&args[2]), &axis(&args[3])).map(Val::Solid)
        }
        "rod" => geo::rod(v3(&args[0]), v3(&args[1]), num(&args[2])).map(Val::Solid),
        "beam" => {
            geo::beam(v3(&args[0]), v3(&args[1]), num(&args[2]), num(&args[3])).map(Val::Solid)
        }
        "circle" => geo::circle(num(&args[0])).map(Val::Profile),
        "rect" => geo::rect(num(&args[0]), num(&args[1]), num(&args[2]) != 0.0).map(Val::Profile),
        "polygon" => geo::polygon(&points2(&args[0])).map(Val::Profile),
        "regular" => geo::regular(num(&args[0]) as i64, num(&args[1])).map(Val::Profile),
        "path" => geo::path(&points3(&args[0]), num(&args[1])).map(Val::Path),
        "arc" => geo::arc(v3(&args[0]), v3(&args[1]), v3(&args[2])).map(Val::Path),
        "helix" => geo::helix(num(&args[0]), num(&args[1]), num(&args[2])).map(Val::Path),
        "union" => {
            let mut all = Vec::new();
            flatten(&args[0], &mut all);
            geo::union(&all).map(Val::Solid)
        }
        other => panic!("no constructor {other}"),
    }
}

struct Described {
    volume: f64,
    area: f64,
    bbox: [f64; 6],
    centre: V3,
    counts: [usize; 4],
}

fn describe(s: &Solid) -> Option<Described> {
    let shape = s.shape.as_ref().filter(|x| !x.is_null())?;
    let p = shape.properties().unwrap();
    let b = p.bbox.unwrap();
    Some(Described {
        volume: p.volume,
        area: p.area,
        bbox: [b.min[0], b.min[1], b.min[2], b.max[0], b.max[1], b.max[2]],
        centre: p.centre,
        counts: [p.solids, p.faces, p.edges, p.vertices],
    })
}

fn close(a: f64, b: f64, rel: f64, abs: f64) -> bool {
    (a - b).abs() <= abs.max(rel * a.abs().max(b.abs()))
}

/// One recipe where the old toolkit handed back loose faces as if they were built: a fillet of 8
/// on a box 10 high left 0 solids in a box from -39 to 69. It is refused here, with the reason.
fn a_blend_that_left_no_solid(name: &str, want: &Value) -> bool {
    let is = name == "fillet_too_big";
    assert!(!is || want["solids"] == 0, "the fixture changed: {want}");
    is
}

#[test]
fn every_recipe_builds_what_the_old_toolkit_built_and_refuses_what_it_refused() {
    sf_kernel::init();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oracle/toolkit.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let (mut bad, mut built, mut refused) = (Vec::new(), 0, 0);
    for c in &cases {
        let name = c["name"].as_str().unwrap();
        let want = &c["result"];
        let got = build(&c["recipe"]);
        if a_blend_that_left_no_solid(name, want) {
            refused += 1;
            if !matches!(&got, Err(e) if format!("{e:?}").contains("too large for these edges")) {
                bad.push(format!("{name}: should be refused as too large"));
            }
            continue;
        }
        if want.get("error").is_some() {
            refused += 1;
            if got.is_ok() {
                bad.push(format!(
                    "{name}: the old toolkit refused ({}) and this built it",
                    want["error"]
                ));
            }
            continue;
        }
        built += 1;
        let Ok(Val::Solid(s)) = got else {
            bad.push(format!(
                "{name}: refused here ({:?}) and built there",
                got.err()
            ));
            continue;
        };
        if want["empty"] == true {
            if !s.is_empty() {
                bad.push(format!("{name}: should be empty"));
            }
            continue;
        }
        let Some(d) = describe(&s) else {
            bad.push(format!("{name}: empty here"));
            continue;
        };
        let f = |k: &str| want[k].as_f64().unwrap();
        let arr = |k: &str| -> Vec<f64> {
            want[k]
                .as_array()
                .unwrap()
                .iter()
                .map(|x| x.as_f64().unwrap())
                .collect()
        };
        if !close(d.volume, f("volume"), 1e-9, 1e-9) {
            bad.push(format!(
                "{name}: volume {} against {}",
                d.volume,
                f("volume")
            ));
        }
        if !close(d.area, f("area"), 1e-9, 1e-9) {
            bad.push(format!("{name}: area {} against {}", d.area, f("area")));
        }
        for (i, (a, b)) in d.bbox.iter().zip(arr("bbox")).enumerate() {
            if !close(*a, b, 1e-9, 1e-7) {
                bad.push(format!("{name}: box[{i}] {a} against {b}"));
            }
        }
        for (i, (a, b)) in d.centre.iter().zip(arr("centre")).enumerate() {
            if !close(*a, b, 1e-9, 1e-7) {
                bad.push(format!("{name}: centre[{i}] {a} against {b}"));
            }
        }
        let counts = [
            want["solids"].as_u64().unwrap(),
            want["faces"].as_u64().unwrap(),
            want["edges"].as_u64().unwrap(),
            want["vertices"].as_u64().unwrap(),
        ];
        if d.counts.map(|x| x as u64) != counts {
            bad.push(format!(
                "{name}: solids/faces/edges/vertices {:?} against {counts:?}",
                d.counts
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
    assert!(
        built >= 90 && refused >= 15,
        "{built} built, {refused} refused"
    );
}

// ---- the same recipes, written as scripts

fn lit(v: &Value) -> String {
    match v {
        Value::Number(n) => {
            let f = n.as_f64().unwrap();
            if n.to_string().contains(['.', 'e', 'E']) {
                sf_core::params::py_float_repr(f)
            } else {
                format!("{}", f as i64)
            }
        }
        Value::String(s) => format!("{s:?}"),
        Value::Bool(b) => b.to_string(),
        Value::Array(a) => format!("[{}]", a.iter().map(lit).collect::<Vec<_>>().join(", ")),
        Value::Object(_) => script(v),
        Value::Null => "()".to_owned(),
    }
}

/// A recipe as the script an agent would write.
fn script(node: &Value) -> String {
    let args: Vec<String> = node["args"]
        .as_array()
        .map(|a| a.iter().map(lit).collect())
        .unwrap_or_default();
    let name = node["f"].as_str().unwrap();
    if let Some(on) = node.get("on") {
        let target = script(on);
        return match name {
            "join" => format!("({target}) + ({})", args[0]),
            "cut" => format!("({target}) - ({})", args[0]),
            "common" => format!("({target}) & ({})", args[0]),
            "profile_move" => format!("({target}).move({})", args.join(", ")),
            other => format!("({target}).{other}({})", args.join(", ")),
        };
    }
    format!("{name}({})", args.join(", "))
}

#[test]
fn the_same_recipes_written_as_scripts_build_the_same_solids() {
    use sf_script::{Limits, RhaiHost};
    sf_kernel::init();
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../oracle/toolkit.json");
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let host = RhaiHost::new(Limits::code_feature());
    let mut bad = Vec::new();
    for c in &cases {
        let name = c["name"].as_str().unwrap();
        let want = &c["result"];
        let source = format!("result({});", script(&c["recipe"]));
        let got = host.build_solid(&source, &[]);
        if a_blend_that_left_no_solid(name, want) {
            if !matches!(&got, Err(e) if e.to_string().contains("too large for these edges")) {
                bad.push(format!("{name}: should be refused as too large"));
            }
            continue;
        }
        if want.get("error").is_some() {
            if let Ok(b) = &got
                && b.solid.is_some()
            {
                bad.push(format!(
                    "{name}: the old toolkit refused this and the script built it: {source}"
                ));
            }
            continue;
        }
        let built = match got {
            Ok(b) => b.solid,
            Err(e) => {
                bad.push(format!("{name}: {e}\n    {source}"));
                continue;
            }
        };
        if want["empty"] == true {
            if built.is_some() {
                bad.push(format!("{name}: should be empty"));
            }
            continue;
        }
        let Some(d) = built.as_ref().and_then(describe) else {
            bad.push(format!("{name}: nothing came of {source}"));
            continue;
        };
        let f = |k: &str| want[k].as_f64().unwrap();
        if !close(d.volume, f("volume"), 1e-9, 1e-9) || !close(d.area, f("area"), 1e-9, 1e-9) {
            bad.push(format!(
                "{name}: volume {} area {} against {} {}",
                d.volume,
                d.area,
                f("volume"),
                f("area")
            ));
        }
        let counts = [
            want["solids"].as_u64().unwrap(),
            want["faces"].as_u64().unwrap(),
            want["edges"].as_u64().unwrap(),
            want["vertices"].as_u64().unwrap(),
        ];
        if d.counts.map(|x| x as u64) != counts {
            bad.push(format!("{name}: counts {:?} against {counts:?}", d.counts));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {} differ:\n{}",
        bad.len(),
        cases.len(),
        bad.join("\n")
    );
}
