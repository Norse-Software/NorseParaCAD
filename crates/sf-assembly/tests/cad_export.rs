#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The File tab's exports, driven as the window drives them: a part as an STL or 3MF mesh
//! (`part.export_mesh`), a part and an assembly as STEP with names, colours, placements and
//! the document's unit (`part.export_step`, `assembly.export_step`). Every file is read back: the
//! mesh is checked closed and its volume against the solid's; the STEP files through the
//! kernel's own readers (product tree and plain shape).

use std::path::PathBuf;

use serde_json::{Value, json};
use sf_assembly::cad_export::closed_check;
use sf_core::command::{CommandRegistry, register_core};
use sf_core::session::Session;
use sf_kernel::Kind;
use sf_kernel::products;
use sf_sculpt::export::{Mesh, weld_vertices};

fn registry() -> CommandRegistry {
    sf_kernel::init();
    let mut r = CommandRegistry::new();
    register_core(&mut r);
    sf_io::commands::register(&mut r);
    sf_part::commands::register(&mut r);
    sf_assembly::commands::register(&mut r);
    r
}

fn project(name: &str) -> (CommandRegistry, Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("sf-cadexport-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = Session::new();
    s.project_dir = Some(dir.clone());
    (registry(), s, dir)
}

fn ok(r: &CommandRegistry, s: &mut Session, name: &str, args: Value) -> Value {
    let v = r.call(s, name, args).0;
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

fn near(a: f64, b: f64, rel: f64) -> bool {
    (a - b).abs() <= rel * a.abs().max(b.abs()).max(1.0)
}

/// A plate with a big round hole through it: flat and curved faces, a known volume.
fn holed_block(r: &CommandRegistry, s: &mut Session) -> f64 {
    ok(r, s, "part.new", json!({}));
    ok(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 200, "b": 150, "c": 20}),
    );
    // a hole big enough that the distance from the surface, not the 8 degree limit between
    // facets, decides how many triangles each quality makes
    ok(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 60, "b": 40, "operation": "cut", "origin": [100, 75, -10]}),
    );
    let m = ok(r, s, "part.measure", json!({}));
    m["bodies"][0]["volume"].as_f64().unwrap()
}

/// A binary STL read back as a mesh (points not yet welded).
fn read_binary_stl(bytes: &[u8]) -> Mesh {
    let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap()) as usize;
    assert_eq!(bytes.len(), 84 + 50 * n, "the size fits the triangle count");
    let f = |at: usize| f64::from(f32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()));
    let mut m = Mesh::default();
    for t in 0..n {
        let base = 84 + 50 * t + 12;
        let i = m.points.len() as u32;
        for c in 0..3 {
            let at = base + 12 * c;
            m.points.push([f(at), f(at + 4), f(at + 8)]);
        }
        m.triangles.push([i, i + 1, i + 2]);
    }
    m
}

fn read_ascii_stl(text: &str) -> Mesh {
    let mut m = Mesh::default();
    for line in text.lines() {
        if let Some(rest) = line.trim().strip_prefix("vertex ") {
            let v: Vec<f64> = rest
                .split_whitespace()
                .map(|x| x.parse().unwrap())
                .collect();
            m.points.push([v[0], v[1], v[2]]);
        }
    }
    let n = m.points.len() as u32 / 3;
    m.triangles = (0..n).map(|t| [3 * t, 3 * t + 1, 3 * t + 2]).collect();
    m
}

/// Closed and outward, and the volume within `rel` of the solid's.
fn check_closed(m: &Mesh, solid: f64, rel: f64, what: &str) {
    // the file's single-precision corners are welded as a reader would
    let w = weld_vertices(m, 1e-4);
    assert_eq!(
        closed_check(&w),
        (0, 0),
        "{what}: every edge used twice, once each way"
    );
    let v = w.signed_volume();
    assert!(v > 0.0, "{what}: wound outwards");
    assert!(
        near(v, solid, rel),
        "{what}: mesh volume {v} vs solid {solid}"
    );
}

#[test]
fn a_part_is_written_as_a_closed_stl_at_each_quality() {
    let (r, mut s, dir) = project("stl");
    let solid = holed_block(&r, &mut s);
    // the window has meshed the part already, at its own quality
    ok(&r, &mut s, "part.rebuild", json!({}));
    let mut counts = Vec::new();
    for (q, rel) in [("coarse", 1e-2), ("normal", 2e-3), ("fine", 5e-4)] {
        let out = ok(
            &r,
            &mut s,
            "part.export_mesh",
            json!({"path": format!("block-{q}"), "quality": q}),
        );
        let path = dir.join(format!("block-{q}.stl"));
        assert_eq!(out["path"], path.display().to_string(), "`.stl` is added");
        assert_eq!(out["watertight"], json!(true), "{out}");
        assert_eq!(out["unit"], "mm");
        assert!(near(out["volume_solid"].as_f64().unwrap(), solid, 1e-9));
        let bytes = std::fs::read(&path).unwrap();
        let m = read_binary_stl(&bytes);
        assert_eq!(m.triangles.len() as u64, out["triangles"].as_u64().unwrap());
        check_closed(&m, solid, rel, q);
        counts.push(m.triangles.len());
    }
    assert!(
        counts[0] < counts[1] && counts[1] < counts[2],
        "finer quality, more triangles: {counts:?}"
    );
}

#[test]
fn text_stl_and_3mf_are_written_too_and_a_file_is_not_replaced_unasked() {
    let (r, mut s, dir) = project("formats");
    let solid = holed_block(&r, &mut s);
    let out = ok(
        &r,
        &mut s,
        "part.export_mesh",
        json!({"path": "text.stl", "ascii": true}),
    );
    assert_eq!(out["ascii"], json!(true));
    let text = std::fs::read_to_string(dir.join("text.stl")).unwrap();
    assert!(
        text.starts_with("solid ")
            && text
                .trim_end()
                .lines()
                .last()
                .unwrap()
                .starts_with("endsolid ")
    );
    let m = read_ascii_stl(&text);
    assert_eq!(m.triangles.len() as u64, out["triangles"].as_u64().unwrap());
    check_closed(&m, solid, 2e-3, "text STL");

    let out = ok(
        &r,
        &mut s,
        "part.export_mesh",
        json!({"path": "print", "format": "3mf"}),
    );
    assert_eq!(out["watertight"], json!(true));
    let bytes = std::fs::read(dir.join("print.3mf")).unwrap();
    assert!(bytes.starts_with(b"PK"), "a ZIP container");

    let again = r
        .call(
            &mut s,
            "part.export_mesh",
            json!({"path": "print", "format": "3mf"}),
        )
        .0;
    assert_eq!(again["error"]["code"], "file_exists");
}

/// Two parts saved in the project, an assembly with the plate once and the pin twice (once
/// turned), and the assembly's own measure.
fn bracket(r: &CommandRegistry, s: &mut Session) -> Value {
    ok(r, s, "part.new", json!({}));
    ok(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 5}),
    );
    ok(
        r,
        s,
        "part.set_appearance",
        json!({"appearance": "#c03020"}),
    );
    ok(r, s, "document.save", json!({"path": "plate"}));
    ok(r, s, "part.new", json!({}));
    ok(
        r,
        s,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 25}),
    );
    ok(
        r,
        s,
        "part.set_appearance",
        json!({"appearance": "#2060c0"}),
    );
    ok(r, s, "document.save", json!({"path": "pin"}));
    ok(r, s, "assembly.new", json!({}));
    ok(r, s, "assembly.place", json!({"path": "plate.sforge"}));
    ok(
        r,
        s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [10, 10, 5]}),
    );
    ok(
        r,
        s,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [30, 20, 5],
               "rotate": {"axis": [1, 0, 0], "angle_deg": 90}}),
    );
    ok(r, s, "assembly.measure", json!({}))
}

#[test]
fn an_assembly_is_written_as_a_step_product_structure_and_read_back_the_same() {
    let (r, mut s, dir) = project("asm-step");
    let measure = bracket(&r, &mut s);
    let out = ok(
        &r,
        &mut s,
        "assembly.export_step",
        json!({"path": "bracket"}),
    );
    assert_eq!(out["structure"], "assembly");
    assert_eq!(
        (out["products"].as_u64(), out["instances"].as_u64()),
        (Some(2), Some(3))
    );
    assert_eq!(out["units"], "mm");
    let path = dir.join("bracket.step");
    assert_eq!(
        products::survey(&path).0,
        3,
        "three NEXT_ASSEMBLY_USAGE_OCCURRENCE"
    );

    // the product tree: one top assembly, the pin one product placed twice, names and colours
    let tree = products::read_products(&path).unwrap();
    assert_eq!(tree.roots.len(), 1);
    let top = &tree.products[tree.roots[0]];
    assert_eq!(top.components.len(), 3);
    assert_eq!(tree.distinct_parts(tree.roots[0]).len(), 2);
    let names: Vec<&str> = top.components.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["plate:1", "pin:1", "pin:2"]);
    let pin = &tree.products[top.components[1].product];
    assert_eq!(top.components[1].product, top.components[2].product);
    assert_eq!((pin.name.as_str(), pin.colour.as_str()), ("pin", "#2060c0"));
    assert_eq!(tree.products[top.components[0].product].colour, "#c03020");

    // read as one shape: the solids and the volume of the assembly, where it stands
    let whole = sf_kernel::io::read_step(&path).unwrap();
    assert_eq!(
        whole.count(Kind::Solid) as u64,
        measure["solids"].as_u64().unwrap()
    );
    let p = whole.properties().unwrap();
    let want = measure["volume"].as_f64().unwrap();
    assert!(near(p.volume, want, 1e-6), "{} vs {want}", p.volume);
    let bb = p.bbox.unwrap();
    for k in 0..3 {
        assert!(near(
            bb.min[k],
            measure["bbox"]["min"][k].as_f64().unwrap(),
            1e-6
        ));
        assert!(near(
            bb.max[k],
            measure["bbox"]["max"][k].as_f64().unwrap(),
            1e-6
        ));
    }
}

#[test]
fn an_assembly_in_inches_is_written_in_inches_at_the_same_size() {
    let (r, mut s, dir) = project("asm-inch");
    let measure = bracket(&r, &mut s);
    ok(&r, &mut s, "document.set_units", json!({"units": "inch"}));
    let out = ok(
        &r,
        &mut s,
        "assembly.export_step",
        json!({"path": "bracket"}),
    );
    assert_eq!(out["units"], "inch");
    let path = dir.join("bracket.step");
    assert!(std::fs::read_to_string(&path).unwrap().contains("INCH"));
    let whole = sf_kernel::io::read_step(&path).unwrap();
    let want = measure["volume"].as_f64().unwrap();
    assert!(near(whole.properties().unwrap().volume, want, 1e-6));
    // and millimetres when asked
    let out = ok(
        &r,
        &mut s,
        "assembly.export_step",
        json!({"path": "bracket-mm", "units": "mm"}),
    );
    assert_eq!(out["units"], "mm");
}

#[test]
fn a_part_step_keeps_the_names_and_colours_of_its_bodies() {
    let (r, mut s, dir) = project("part-step");
    ok(&r, &mut s, "part.new", json!({}));
    ok(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 10}),
    );
    ok(
        &r,
        &mut s,
        "feature.add_primitive",
        json!({"kind": "sphere", "a": 5, "origin": [30, 0, 0], "operation": "new", "body_name": "Ball"}),
    );
    ok(
        &r,
        &mut s,
        "part.set_appearance",
        json!({"appearance": "#336699"}),
    );
    ok(
        &r,
        &mut s,
        "part.set_surface",
        json!({"body": "Ball", "colour": [200, 40, 40]}),
    );
    ok(&r, &mut s, "document.save", json!({"path": "twobody"}));
    let out = ok(&r, &mut s, "part.export_step", json!({"path": "twobody"}));
    assert_eq!(out["bodies"], 2);
    assert_eq!(out["coloured_bodies"], 2);
    assert_eq!(out["name"], "twobody");
    let tree = products::read_products(&dir.join("twobody.step")).unwrap();
    let top = &tree.products[tree.roots[0]];
    assert_eq!(top.name, "twobody");
    let mut got: Vec<(String, String)> = top
        .components
        .iter()
        .map(|c| {
            let p = &tree.products[c.product];
            (p.name.clone(), p.colour.clone())
        })
        .collect();
    got.sort();
    let first = got.iter().find(|(n, _)| n != "Ball").unwrap().clone();
    assert_eq!(first.1, "#336699", "the part's colour on the first body");
    assert!(
        got.contains(&("Ball".to_owned(), "#c82828".to_owned())),
        "{got:?}"
    );

    // one body: one product named after the part, in its colour
    let one = ok(
        &r,
        &mut s,
        "part.export_step",
        json!({"path": "ball", "body": "Ball"}),
    );
    assert_eq!(one["bodies"], 1);
    let tree = products::read_products(&dir.join("ball.step")).unwrap();
    let p = &tree.products[tree.roots[0]];
    assert_eq!((p.name.as_str(), p.colour.as_str()), ("twobody", "#c82828"));
}
