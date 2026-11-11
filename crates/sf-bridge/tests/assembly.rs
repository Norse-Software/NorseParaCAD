#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the bridge tells the window about an assembly: its components, its constraints and how the
//! solver found it, as the session says it.

use serde_json::json;
use sf_bridge::scene_of;
use sf_mcp::start_session;

#[test]
fn an_assembly_scene_lists_components_constraints_and_the_freedom_left() {
    let dir = std::env::temp_dir().join(format!("sf-bridge-asm-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = start_session(Some(dir));
    for (n, size) in [("plate", [80, 60, 6]), ("post", [6, 6, 40])] {
        let d = h.call("part.new", json!({}))["result"]["doc"].clone();
        h.call(
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
        );
        assert_eq!(
            h.call(
                "document.save",
                json!({"doc": d, "path": format!("{n}.sforge"), "overwrite": true})
            )["ok"],
            json!(true)
        );
    }
    let a = h.call("assembly.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for n in ["plate", "post"] {
        assert_eq!(
            h.call(
                "assembly.place",
                json!({"doc": a, "path": format!("{n}.sforge")})
            )["ok"],
            json!(true)
        );
    }
    let doc = a.clone();
    let before = h.run(move |s, _| scene_of(s, &doc)).unwrap();
    let info = before
        .assembly
        .clone()
        .expect("an assembly says what it holds");
    assert_eq!(info.components.len(), 2);
    assert_eq!(info.components[0].name, "plate:1");
    assert!(
        info.components[0].grounded && !info.components[1].grounded,
        "the first is held, the others free"
    );
    assert_eq!(info.components[0].file, "plate.sforge");
    assert!(info.constraints.is_empty());
    assert_eq!(before.bodies.len(), 2);
    // one constraint: the free component can still move, three ways
    let r = h.call(
        "assembly.constrain",
        json!({"doc": a, "kind": "mate",
        "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
        "b": {"occurrence": "post:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let doc = a.clone();
    let after = h.run(move |s, _| scene_of(s, &doc)).unwrap();
    let info = after.assembly.unwrap();
    assert_eq!(info.constraints.len(), 1);
    let c = &info.constraints[0];
    assert_eq!(
        (
            c.kind.as_str(),
            c.name.as_str(),
            c.a.name.as_str(),
            c.b.name.as_str()
        ),
        ("mate", "Mate:1", "plate:1", "post:1")
    );
    assert_eq!(
        (c.a.piece.as_str(), c.offset.as_str(), c.flip, c.suppressed),
        ("face", "0", false, false)
    );
    assert_eq!(c.does, "Faces turned towards each other.");
    assert_eq!(info.report.dof, Some(3), "{:?}", info.report);
    assert!(info.report.ok);
    // the post stands on the plate: 6 up
    assert!(
        (info.components[1].position[2] - 6.0).abs() < 1e-6,
        "{:?}",
        info.components[1].position
    );
    // a part has no assembly info
    let p = h.call("part.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(
        h.run(move |s, _| scene_of(s, &p))
            .unwrap()
            .assembly
            .is_none()
    );
}

#[test]
fn an_assembly_scene_lists_patterns_joints_and_marks_copies_and_mirror_images() {
    let dir = std::env::temp_dir().join(format!("sf-bridge-ops-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = start_session(Some(dir));
    let save = |file: &str, parts: Vec<serde_json::Value>| {
        let d = h.call("part.new", json!({}))["result"]["doc"].clone();
        for mut p in parts {
            p["doc"] = d.clone();
            assert_eq!(h.call("feature.add_primitive", p)["ok"], json!(true));
        }
        assert_eq!(
            h.call(
                "document.save",
                json!({"doc": d, "path": file, "overwrite": true})
            )["ok"],
            json!(true)
        );
    };
    save(
        "pin.sforge",
        vec![json!({"kind": "cylinder", "a": 4, "b": 40})],
    );
    save(
        "lever.sforge",
        vec![
            json!({"kind": "cylinder", "a": 8, "b": 5}),
            json!({"a": 60, "b": 10, "c": 5, "origin": [0, -5, 0]}),
        ],
    );
    save(
        "post.sforge",
        vec![json!({"kind": "box", "a": 6, "b": 6, "c": 40})],
    );
    let a = h.call("assembly.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for (f, at) in [
        ("pin.sforge", [0, 0, 0]),
        ("lever.sforge", [-3, 2, 10]),
        ("post.sforge", [30, 30, 0]),
    ] {
        let r = h.call(
            "assembly.place",
            json!({"doc": a, "path": f, "position": at}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    // a linear pattern of the post: 3 instances 20 apart, and a mirror image of the pin
    let r = h.call(
        "assembly.pattern",
        json!({"doc": a, "component": "post:1", "mode": "rectangular", "count1": 3,
        "spacing1": 20, "direction1": "x"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = h.call(
        "assembly.mirror_components",
        json!({"doc": a, "components": ["pin:1"], "plane": "YZ"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = h.call(
        "assembly.joint",
        json!({"doc": a, "kind": "revolute", "limits": {"min": 0, "max": 90},
        "a": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}},
        "b": {"occurrence": "lever:1", "face": {"where": {"type": "cylinder"}}}}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = h.call(
        "assembly.drive_joint",
        json!({"doc": a, "joint": "Revolute:1", "value": 30}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let doc = a.clone();
    let scene = h.run(move |s, _| scene_of(s, &doc)).unwrap();
    let info = scene.assembly.unwrap();
    // the pattern: its name, source, layout and the copies it made
    assert_eq!(info.patterns.len(), 1);
    let p = &info.patterns[0];
    assert_eq!(
        (
            p.name.as_str(),
            p.mode.as_str(),
            p.source.as_str(),
            p.instances
        ),
        ("Pattern:1", "rectangular", "post:1", 3)
    );
    assert_eq!(p.copies, ["post:2", "post:3"]);
    assert_eq!(
        (p.count1, p.spacing1, p.count2),
        (Some(3), Some(20.0), Some(1))
    );
    assert!(!p.suppressed && p.count.is_none());
    // the copies say which pattern made them; the mirror image says what it is
    let comp = |n: &str| info.components.iter().find(|c| c.name == n).unwrap();
    assert_eq!(comp("post:2").pattern.as_deref(), Some("Pattern:1"));
    assert_eq!(comp("post:3").pattern.as_deref(), Some("Pattern:1"));
    assert!(comp("post:1").pattern.is_none() && !comp("post:1").mirrored);
    assert!(comp("pin:2").mirrored && comp("pin:2").pattern.is_none());
    assert!(!comp("pin:1").mirrored);
    // the joint: kind, the two sides, and the turn it was driven to
    assert_eq!(info.joints.len(), 1);
    let j = &info.joints[0];
    assert_eq!(
        (j.name.as_str(), j.kind.as_str(), j.a.as_str(), j.b.as_str()),
        ("Revolute:1", "revolute", "pin:1", "lever:1")
    );
    assert!((j.value - 30.0).abs() < 1e-9 && j.slide == 0.0, "{j:?}");
}

#[test]
fn the_live_view_draws_each_component_in_the_look_of_its_part() {
    let dir = std::env::temp_dir().join(format!("sf-bridge-asm-look-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = start_session(Some(dir));
    // two parts with a look of their own, and one that says nothing
    for (n, look) in [
        ("red", Some("#CC2200")),
        ("blue", Some("#336699")),
        ("plain", None),
    ] {
        let d = h.call("part.new", json!({}))["result"]["doc"].clone();
        h.call(
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": 10, "b": 10, "c": 10}),
        );
        if let Some(look) = look {
            let r = h.call("part.set_appearance", json!({"doc": d, "appearance": look}));
            assert_eq!(r["ok"], json!(true), "{r}");
        }
        assert_eq!(
            h.call(
                "document.save",
                json!({"doc": d, "path": format!("{n}.sforge"), "overwrite": true})
            )["ok"],
            json!(true)
        );
    }
    let a = h.call("assembly.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for n in ["plain", "red", "blue"] {
        let r = h.call(
            "assembly.place",
            json!({"doc": a, "path": format!("{n}.sforge")}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    let doc = a.clone();
    let scene = h.run(move |s, _| scene_of(s, &doc)).unwrap();
    let colour = |name: &str| {
        scene
            .bodies
            .iter()
            .find(|b| b.name == name)
            .unwrap_or_else(|| panic!("{name}"))
            .colour
    };
    assert_eq!(colour("red:1"), [0xCC, 0x22, 0x00]);
    assert_eq!(colour("blue:1"), [0x33, 0x66, 0x99]);
    // a part that says nothing keeps the palette colour of its place in the list
    assert_eq!(colour("plain:1"), sf_bridge::PALETTE[0]);
}

#[test]
fn the_live_view_of_an_assembly_with_a_sub_assembly_is_drawn_and_the_session_lives_on() {
    let dir = std::env::temp_dir().join(format!("sf-bridge-asm-sub-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let h = start_session(Some(dir));
    for n in ["pin", "lever"] {
        let d = h.call("part.new", json!({}))["result"]["doc"].clone();
        h.call(
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": 10, "b": 10, "c": 10}),
        );
        let r = h.call(
            "document.save",
            json!({"doc": d, "path": format!("{n}.sforge"), "overwrite": true}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
        h.call("document.close", json!({"doc": d, "discard": true}));
    }
    // a sub-assembly: its file names no material and no appearance
    let sub = h.call("assembly.new", json!({}))["result"]["doc"].clone();
    for n in ["pin", "lever"] {
        let r = h.call(
            "assembly.place",
            json!({"doc": sub, "path": format!("{n}.sforge")}),
        );
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    let r = h.call(
        "document.save",
        json!({"doc": sub, "path": "hinge.sforge", "overwrite": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    h.call("document.close", json!({"doc": sub, "discard": true}));
    let a = h.call("assembly.new", json!({}))["result"]["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    for path in ["hinge.sforge", "pin.sforge"] {
        let r = h.call("assembly.place", json!({"doc": a, "path": path}));
        assert_eq!(r["ok"], json!(true), "{r}");
    }
    let doc = a.clone();
    let scene = h
        .run(move |s, _| scene_of(s, &doc))
        .expect("the session draws the assembly");
    assert!(scene.bodies.len() >= 2, "{}", scene.bodies.len());
    // and it still answers afterwards
    assert_eq!(h.call("assembly.bom", json!({"doc": a}))["ok"], json!(true));
}
