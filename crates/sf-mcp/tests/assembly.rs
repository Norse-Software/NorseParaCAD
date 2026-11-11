#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The acceptance test of F7: an agent builds an assembly from parts, over MCP, looks at it,
//! changes a part and a parameter and finds the assembly following, saves it somewhere else
//! and opens it in a new process, and opens a large assembly the old program made.
//!
//! The brief:
//!
//! > A base plate 80 mm wide, 60 deep and 6 thick, and two posts 6 x 6 and `height` tall
//! > (a parameter of the post), standing on the plate 10 mm in from its left edge, one
//! > 12 mm and one 48 mm from the front edge. Check that nothing overlaps, count the parts
//! > and weigh the whole. Then make the posts 50 tall, and move them in from the edge by a
//! > parameter. Save it in a folder of its own.
//!
//! The "agent" is a script that makes the calls a careful one would. What is checked is what
//! the server says back and the assembly that comes out, against formulas.

mod common;

use std::path::Path;

use base64::Engine as _;
use common::{Client, png_size, raw_call, scratch};
use serde_json::{Value, json};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-5 * a.abs().max(b.abs()).max(1.0)
}

fn look(c: &mut Client, tool: &str, args: Value, name: &str) -> Value {
    let r = raw_call(c, tool, args.clone());
    assert_eq!(r["isError"], json!(false), "{tool} {args}: {r}");
    let blocks = r["content"].as_array().unwrap();
    assert_eq!(blocks[1]["type"], "image", "{tool} gave no picture");
    let png = base64::engine::general_purpose::STANDARD
        .decode(blocks[1]["data"].as_str().unwrap())
        .unwrap();
    let (w, h) = png_size(&png);
    let result = &r["structuredContent"]["result"];
    assert_eq!(
        (u64::from(w), u64::from(h)),
        (
            result["image"]["width"].as_u64().unwrap(),
            result["image"]["height"].as_u64().unwrap()
        )
    );
    if let Some(folder) = std::env::var_os("SF_PICTURES") {
        let _ = std::fs::create_dir_all(&folder);
        std::fs::write(Path::new(&folder).join(format!("{name}.png")), &png).unwrap();
    }
    result.clone()
}

fn bbox(info: &Value, name: &str) -> ([f64; 3], [f64; 3]) {
    let o = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap_or_else(|| panic!("no {name} in {info}"));
    let v = |k: &str| [0, 1, 2].map(|i| o["bbox"][k][i].as_f64().unwrap());
    (v("min"), v("max"))
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i], b[i]))
}

fn side(occurrence: &str, facing: &str) -> Value {
    json!({"occurrence": occurrence, "face": {"where": {"facing": facing}}})
}

/// Hold a post to the plate: its bottom on the plate's top, its left face a distance from the
/// plate's left edge and its front face a distance from the plate's front edge.
fn stand(c: &mut Client, asm: &str, post: &str, from_left: &str, from_front: &str) {
    let c1 = c.ok(
        "assembly_constrain",
        json!({"doc": asm, "kind": "mate", "a": side("plate:1", "top"), "b": side(post, "bottom")}),
    );
    assert_eq!(c1["report"]["ok"], true, "{c1}");
    // flush: the same way, in a plane that many millimetres from the plate's face (inwards
    // is against the plate's outward normal)
    c.ok(
        "assembly_constrain",
        json!({"doc": asm, "kind": "flush", "offset": from_left,
               "a": side("plate:1", "left"), "b": side(post, "left")}),
    );
    c.ok(
        "assembly_constrain",
        json!({"doc": asm, "kind": "flush", "offset": from_front,
               "a": side("plate:1", "front"), "b": side(post, "front")}),
    );
}

#[test]
fn an_agent_builds_an_assembly_from_parts_changes_a_part_and_finds_it_following() {
    let dir = scratch("assembly");
    let project = dir.to_str().unwrap();
    let mut c = Client::start(&["--project", project]);

    // the parts, made and saved as an agent makes them
    c.ok("part_new", json!({"title": "Plate"}));
    c.ok("feature_add_primitive", json!({"a": 80, "b": 60, "c": 6}));
    c.ok("document_save", json!({"path": "plate"}));
    let post_doc = c.ok("part_new", json!({"title": "Post"}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok("param_set", json!({"name": "height", "expression": 30}));
    c.ok(
        "feature_add_primitive",
        json!({"a": 6, "b": 6, "c": "height"}),
    );
    c.ok("document_save", json!({"path": "post"}));

    // the assembly: the plate first (held where it is), the posts left lying about
    let asm = c.ok("assembly_new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    c.ok(
        "session_begin_group",
        json!({"label": "Build the assembly"}),
    );
    let first = c.ok(
        "assembly_place",
        json!({"doc": asm, "path": "plate.sforge"}),
    );
    assert_eq!(first["occurrences"][0]["grounded"], true);
    for at in [[200, 0, 0], [300, 0, 0]] {
        let p = c.ok(
            "assembly_place",
            json!({"doc": asm, "path": "post.sforge", "position": at}),
        );
        assert_eq!(
            p["occurrences"].as_array().unwrap().last().unwrap()["grounded"],
            false
        );
    }
    // a slip: "the top face" of the plate is one face, but a post has two ends that look
    // different: asking for an ambiguous one is refused and says why
    let slip = c.err(
        "assembly_constrain",
        json!({"doc": asm, "kind": "mate", "a": side("plate:1", "top"),
               "b": {"occurrence": "post:1", "face": {"where": {"type": "plane"}}}}),
    );
    assert_eq!(slip["code"], "ambiguous_pick", "{slip}");
    stand(&mut c, &asm, "post:1", "-10", "-12");
    stand(&mut c, &asm, "post:2", "-10", "-48");
    c.ok("session_end_group", json!({}));

    let info = c.ok("assembly_info", json!({"doc": asm}));
    assert_eq!(info["report"]["ok"], true, "{info}");
    assert_eq!(
        info["report"]["dof"], 0,
        "both posts are held in every way: {info}"
    );
    assert_eq!(info["constraints"].as_array().unwrap().len(), 6);
    let (lo, hi) = bbox(&info, "post:1");
    assert!(
        close3(lo, [10.0, 12.0, 6.0]) && close3(hi, [16.0, 18.0, 36.0]),
        "{lo:?} {hi:?}"
    );
    let (lo, hi) = bbox(&info, "post:2");
    assert!(
        close3(lo, [10.0, 48.0, 6.0]) && close3(hi, [16.0, 54.0, 36.0]),
        "{lo:?} {hi:?}"
    );

    // look at it, check nothing overlaps, count and weigh
    let pic = look(
        &mut c,
        "assembly_render",
        json!({"doc": asm, "view": "iso", "axes": false}),
        "10-assembly",
    );
    assert_eq!(
        pic["components_drawn"],
        json!(["plate:1", "post:1", "post:2"])
    );
    look(
        &mut c,
        "assembly_render",
        json!({"doc": asm, "view": "top", "axes": false}),
        "11-assembly-top",
    );
    let touching = c.ok("assembly_interference", json!({"doc": asm}));
    assert_eq!(touching["overlaps"], json!([]), "{touching}");
    let bom = c.ok("assembly_bom", json!({"doc": asm}));
    let rows = bom["rows"].as_array().unwrap();
    assert_eq!(
        (
            rows[0]["part_number"].as_str().unwrap(),
            rows[0]["quantity"].as_i64().unwrap()
        ),
        ("plate", 1)
    );
    assert_eq!(
        (
            rows[1]["part_number"].as_str().unwrap(),
            rows[1]["quantity"].as_i64().unwrap()
        ),
        ("post", 2)
    );
    let m = c.ok("assembly_measure", json!({"doc": asm}));
    assert!(
        near(
            m["volume"].as_f64().unwrap(),
            80.0 * 60.0 * 6.0 + 2.0 * 6.0 * 6.0 * 30.0
        ),
        "{m}"
    );

    // the posts are made taller in their own part, and the assembly follows when it is next built
    c.ok("document_activate", json!({"doc": post_doc}));
    c.ok("param_set", json!({"name": "height", "expression": 50}));
    c.ok("document_save", json!({"path": "post", "overwrite": true}));
    let taller = c.ok("assembly_info", json!({"doc": asm}));
    assert_eq!(taller["report"]["ok"], true, "{taller}");
    let (lo, hi) = bbox(&taller, "post:1");
    assert!(
        close3(lo, [10.0, 12.0, 6.0]) && close3(hi, [16.0, 18.0, 56.0]),
        "{lo:?} {hi:?}"
    );
    let m = c.ok("assembly_measure", json!({"doc": asm}));
    assert!(
        near(
            m["volume"].as_f64().unwrap(),
            80.0 * 60.0 * 6.0 + 2.0 * 6.0 * 6.0 * 50.0
        ),
        "{m}"
    );
    look(
        &mut c,
        "assembly_render",
        json!({"doc": asm, "view": "iso", "axes": false}),
        "12-taller-posts",
    );

    // a parameter of the assembly moves the posts in from the edge
    c.ok(
        "param_set",
        json!({"doc": asm, "name": "inset", "expression": 10}),
    );
    for k in ["Flush:1", "Flush:3"] {
        c.ok(
            "assembly_set_constraint",
            json!({"doc": asm, "constraint": k, "offset": "-inset"}),
        );
    }
    c.ok(
        "param_set",
        json!({"doc": asm, "name": "inset", "expression": 25}),
    );
    let moved = c.ok("assembly_info", json!({"doc": asm}));
    assert_eq!(moved["report"]["ok"], true, "{moved}");
    let (lo, hi) = bbox(&moved, "post:1");
    assert!(
        near(lo[0], 25.0) && near(hi[0], 31.0),
        "post 1 is in from the left edge by the parameter: {lo:?}"
    );
    assert!(near(bbox(&moved, "post:2").0[0], 25.0));
    assert!(near(lo[1], 12.0), "the front offsets were not changed");

    // the building was one step to undo, however many calls it took: take back what came
    // after it, then the building itself, and do it all again
    let mut taken = 0;
    loop {
        let history = c.ok("session_history", json!({}));
        if history["undo"].as_array().unwrap().last().unwrap() == "Build the assembly" {
            break;
        }
        c.ok("session_undo", json!({}));
        taken += 1;
    }
    c.ok("session_undo", json!({}));
    assert_eq!(
        c.ok("assembly_info", json!({"doc": asm}))["occurrences"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    for _ in 0..=taken {
        c.ok("session_redo", json!({}));
    }
    let redone = c.ok("assembly_info", json!({"doc": asm}));
    assert!(near(bbox(&redone, "post:1").0[0], 25.0), "{redone}");

    // saved in a folder of its own, away from the parts
    std::fs::create_dir_all(dir.join("out")).unwrap();
    let saved = c.ok("document_save", json!({"doc": asm, "path": "out/bracket"}));
    assert_eq!(
        saved["path"],
        dir.join("out/bracket.sforge").display().to_string()
    );
    let again = c.ok("assembly_info", json!({"doc": asm}));
    assert_eq!(
        again["occurrences"][0]["file"], "../plate.sforge",
        "its parts are one folder up"
    );
    assert!(c.finish().success());

    // a new process opens it, and it finds everything
    let mut c = Client::start(&["--project", project]);
    let opened = c.ok("document_open", json!({"path": "out/bracket.sforge"}));
    assert_eq!(opened["kind"], "assembly");
    let back = c.ok("assembly_info", json!({}));
    assert_eq!(back["report"]["ok"], true, "{back}");
    let (lo, hi) = bbox(&back, "post:2");
    assert!(near(lo[0], 25.0) && near(hi[2], 56.0), "{lo:?} {hi:?}");
    assert!(c.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Copy a folder, as a person brings an old project into a new one.
fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let target = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &target);
        } else {
            std::fs::copy(e.path(), &target).unwrap();
        }
    }
}

#[test]
fn a_large_assembly_from_the_old_program_opens_builds_and_is_the_size_it_was() {
    let dir = scratch("excavator");
    copy_dir(
        &common::oracle("examples/excavator"),
        &dir.join("excavator"),
    );
    let mut c = Client::start(&["--project", dir.to_str().unwrap()]);
    let opened = c.ok("document_open", json!({"path": "excavator/Excavator.adat"}));
    assert_eq!(opened["kind"], "assembly");
    assert_eq!(opened["converted_from_old_format"], true);
    let info = c.ok("assembly_info", json!({}));
    assert_eq!(info["report"]["ok"], true, "{}", info["report"]);
    assert_eq!(info["report"]["placed"], 48);
    assert_eq!(info["occurrences"].as_array().unwrap().len(), 48);

    // what the old program measured the same assembly to be
    let fx: Value =
        serde_json::from_str(&std::fs::read_to_string(common::oracle("rebuilds.json")).unwrap())
            .unwrap();
    let want = &fx["example_excavator"]["facts"];
    let m = c.ok("assembly_measure", json!({}));
    let volume = want["shape"]["volume"].as_f64().unwrap();
    assert!(
        (m["volume"].as_f64().unwrap() - volume).abs() <= 1e-6 * volume,
        "{} against {volume}",
        m["volume"]
    );
    let bom = c.ok("assembly_bom", json!({}));
    assert_eq!(
        bom["rows"].as_array().unwrap().len(),
        want["bom"].as_array().unwrap().len()
    );
    assert_eq!(
        bom["rows"].as_array().unwrap().len(),
        26,
        "26 different parts"
    );
    let counted: i64 = bom["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["quantity"].as_i64().unwrap())
        .sum();
    assert_eq!(counted, 48);
    look(
        &mut c,
        "assembly_render",
        json!({"view": "iso", "axes": false, "width": 900, "height": 600}),
        "13-excavator",
    );
    assert!(c.finish().success());
    let _ = std::fs::remove_dir_all(&dir);
}
