#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Colour regions (F16.7, F16.10g) and the zero-gap interface (F16.10h): a body is cut along a
//! region into separate solids, so the 3MF has one object per colour area with its filament slot.
//! The volumes are checked against formulas written here (a box cut at a height has the volumes
//! a x b x h; a skin under a flat face is a x b x depth; a skin under a cylinder wall is
//! pi h (R^2 - (R - d)^2)), from the triangles of the file and not from the code under test.

mod common;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::threemf::{self, ThreeMf};
use sf_sculpt::export::health;

fn export(rig: &mut Rig, name: &str) -> ThreeMf {
    rig.ok("print.export", json!({"path": name, "overwrite": true}));
    threemf::read(&std::fs::read(rig.dir.join(format!("{name}.3mf"))).unwrap()).unwrap()
}

fn volume(o: &threemf::ReadObject) -> f64 {
    o.mesh.signed_volume()
}

fn by_name<'a>(m: &'a ThreeMf, name: &str) -> &'a threemf::ReadObject {
    m.objects
        .iter()
        .find(|o| o.name == name)
        .unwrap_or_else(|| {
            panic!(
                "no object {name} in {:?}",
                m.objects.iter().map(|o| &o.name).collect::<Vec<_>>()
            )
        })
}

fn first_body(rig: &mut Rig) -> String {
    rig.ok("print.list", json!({}))["bodies"][0]["body"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn region_volume(list: &Value, id: u64) -> f64 {
    let r = list["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["id"] == json!(id))
        .unwrap();
    f(&r["volume_mm3"])
}

#[test]
fn a_box_cut_at_a_height_has_exact_volumes_and_each_part_is_its_own_closed_object() {
    let mut rig = Rig::new("height");
    rig.boxed(10.0, 20.0, 30.0);
    let body = first_body(&mut rig);
    let added = rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 12, "to": 30, "slot": 2, "name": "Top"}),
    );
    assert_eq!(added["added"], json!(1));
    let m = export(&mut rig, "h");
    assert_eq!(m.objects.len(), 2);
    let rest = by_name(&m, &body);
    let top = by_name(&m, &format!("{body} - Top"));
    // 10 x 20 x 12 and 10 x 20 x 18
    assert!(near(volume(rest), 2400.0, 1e-6), "{}", volume(rest));
    assert!(near(volume(top), 3600.0, 1e-6), "{}", volume(top));
    assert!(near(volume(rest) + volume(top), 6000.0, 1e-6));
    // slots and colours: the rest in slot 1, the region in slot 2
    assert_eq!(rest.meta("paracad:filament_slot"), Some("1"));
    assert_eq!(top.meta("paracad:filament_slot"), Some("2"));
    assert_eq!(m.material_of(top).unwrap().1, "#D62828");
    assert_eq!(top.meta("paracad:piece"), Some("region"));
    assert_eq!(top.meta("paracad:region"), Some("1"));
    assert_eq!(rest.meta("paracad:piece"), Some("rest"));
    // both stand where the whole body stood (same transform), the cut is at z = 12
    let item_rest = m.items.iter().find(|i| i.objectid == rest.id).unwrap();
    let item_top = m.items.iter().find(|i| i.objectid == top.id).unwrap();
    assert_eq!(item_rest.transform, item_top.transform);
    let placed = m.placed_mesh(item_top).unwrap();
    let (lo, hi) = placed.bounding_box().unwrap();
    assert!(
        near(lo[2], 12.0, 1e-6) && near(hi[2], 30.0, 1e-6),
        "{lo:?} {hi:?}"
    );
    // watertight: closed, no crossings
    for o in [rest, top] {
        let h = health(&o.mesh, 1e-6);
        assert!(h.watertight, "{} is not closed", o.name);
        assert_eq!(h.self_intersections, 0);
    }
    // the slicer files name both slots
    assert!(m.files.iter().any(|n| n.ends_with("model_settings.config")));
}

#[test]
fn a_band_in_the_middle_leaves_two_pieces_in_one_object_and_the_volumes_still_add_up() {
    let mut rig = Rig::new("band");
    rig.boxed(10.0, 20.0, 30.0);
    let body = first_body(&mut rig);
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 10, "to": 20, "slot": 3}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(near(region_volume(&list, 1), 2000.0, 1e-6));
    let parts = &list["split_bodies"][0]["parts"];
    let sum: f64 = parts
        .as_array()
        .unwrap()
        .iter()
        .map(|p| f(&p["volume_mm3"]))
        .sum();
    assert!(near(sum, 6000.0, 1e-3), "{sum}");
    let m = export(&mut rig, "band");
    assert!(near(volume(by_name(&m, &body)), 4000.0, 1e-6));
    assert!(near(
        volume(by_name(&m, &format!("{body} - Region 1"))),
        2000.0,
        1e-6
    ));
    assert_eq!(m.materials[0].1.len(), 3, "slots up to the highest used");
}

#[test]
fn heights_are_measured_on_the_plate_so_turning_the_body_moves_the_band() {
    let mut rig = Rig::new("turned");
    rig.boxed(10.0, 20.0, 30.0);
    let body = first_body(&mut rig);
    // lying on its side: the 20 mm side is now the height, the base is 10 x 30
    rig.ok("print.orient", json!({"set": [90, 0, 0]}));
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 0, "to": 5, "slot": 2}),
    );
    let m = export(&mut rig, "turned");
    let part = by_name(&m, &format!("{body} - Region 1"));
    assert!(
        near(volume(part), 10.0 * 30.0 * 5.0, 1e-6),
        "{}",
        volume(part)
    );
    let item = m.items.iter().find(|i| i.objectid == part.id).unwrap();
    let (lo, hi) = m.placed_mesh(item).unwrap().bounding_box().unwrap();
    assert!(
        near(lo[2], 0.0, 1e-6) && near(hi[2], 5.0, 1e-6),
        "{lo:?} {hi:?}"
    );
    // the other way up too: a band 5 mm below the top is the top 5 mm of the turned body
    rig.ok("print.orient", json!({"set": [-90, 0, 0]}));
    let m = export(&mut rig, "turned2");
    let part = by_name(&m, &format!("{body} - Region 1"));
    assert!(near(volume(part), 10.0 * 30.0 * 5.0, 1e-6));
}

#[test]
fn the_skin_under_a_flat_face_is_the_face_times_the_depth() {
    let mut rig = Rig::new("flat");
    rig.boxed(10.0, 20.0, 30.0);
    let body = first_body(&mut rig);
    let a = rig.ok(
        "print.region_add",
        json!({"mode": "faces", "faces": [{"near": [5, 10, 30]}], "slot": 2, "depth": 1.5}),
    );
    assert_eq!(a["regions"][0]["body"], json!(body));
    assert_eq!(a["regions"][0]["faces"], json!(1));
    let list = rig.ok("print.region_list", json!({}));
    assert_eq!(list["regions"][0]["faces_found"], json!(1));
    assert!(list["regions"][0]["problem"].is_null());
    let m = export(&mut rig, "flat");
    let skin = by_name(&m, &format!("{body} - Region 1"));
    assert!(
        near(volume(skin), 10.0 * 20.0 * 1.5, 1e-4),
        "{}",
        volume(skin)
    );
    assert!(near(
        volume(by_name(&m, &body)) + volume(skin),
        6000.0,
        1e-4
    ));
    // the skin is at the top of the body
    let item = m.items.iter().find(|i| i.objectid == skin.id).unwrap();
    let (lo, hi) = m.placed_mesh(item).unwrap().bounding_box().unwrap();
    assert!(
        near(lo[2], 28.5, 1e-6) && near(hi[2], 30.0, 1e-6),
        "{lo:?} {hi:?}"
    );
}

#[test]
fn the_skin_under_a_cylinder_wall_follows_the_curve() {
    let mut rig = Rig::new("round");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 8.0, "b": 12.0}),
    );
    let body = first_body(&mut rig);
    // the wall: a point on it, at the middle of the height
    rig.ok(
        "print.region_add",
        json!({"mode": "faces", "faces": [{"near": [8, 0, 6]}], "slot": 2, "depth": 2.0}),
    );
    let list = rig.ok("print.region_list", json!({}));
    assert!(list["regions"][0]["problem"].is_null(), "{list}");
    // the exact solid: pi h (R^2 - (R - d)^2)
    let want = std::f64::consts::PI * 12.0 * (64.0 - 36.0);
    assert!(
        (region_volume(&list, 1) - want).abs() / want < 1e-6,
        "{}",
        region_volume(&list, 1)
    );
    let m = export(&mut rig, "round");
    let skin = by_name(&m, &format!("{body} - Region 1"));
    // the triangles of a curve are a little inside it
    assert!(
        (volume(skin) - want).abs() / want < 0.02,
        "{}",
        volume(skin)
    );
    assert!(health(&skin.mesh, 1e-6).watertight);
    assert!(health(&by_name(&m, &body).mesh, 1e-6).watertight);
}

#[test]
fn the_angle_takes_the_faces_next_to_the_first_that_look_the_same_way() {
    let mut rig = Rig::new("angle");
    rig.ok("part.new", json!({}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 8.0, "b": 12.0}),
    );
    // the top disc alone, or with the wall (90 degrees away) and then the bottom disc too
    for (angle, found) in [(None, 1), (Some(10.0), 1), (Some(95.0), 3)] {
        let mut args =
            json!({"mode": "faces", "faces": [{"near": [1, 1, 12]}], "slot": 2, "depth": 1.0});
        if let Some(a) = angle {
            args["angle_deg"] = json!(a);
        }
        rig.ok("print.region_add", args);
        let list = rig.ok("print.region_list", json!({}));
        let last = list["regions"].as_array().unwrap().last().unwrap().clone();
        assert_eq!(last["faces_found"], json!(found), "angle {angle:?}: {last}");
    }
}

#[test]
fn a_later_region_takes_from_an_earlier_one_and_a_whole_body_region_takes_all() {
    let mut rig = Rig::new("order");
    rig.boxed(10.0, 20.0, 30.0);
    let body = first_body(&mut rig);
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 0, "to": 20, "slot": 2}),
    );
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 10, "to": 30, "slot": 3}),
    );
    let m = export(&mut rig, "order");
    // 1 owns 0 to 10, 2 owns 10 to 30, nothing is left of the rest
    assert!(near(
        volume(by_name(&m, &format!("{body} - Region 1"))),
        2000.0,
        1e-6
    ));
    assert!(near(
        volume(by_name(&m, &format!("{body} - Region 2"))),
        4000.0,
        1e-6
    ));
    assert!(
        m.objects.iter().all(|o| o.name != body),
        "an empty rest is left out: {:?}",
        m.objects
            .iter()
            .map(|o| (o.name.clone(), volume(o)))
            .collect::<Vec<_>>()
    );
    rig.ok("print.region_add", json!({"mode": "body", "slot": 4}));
    let m = export(&mut rig, "order2");
    assert_eq!(m.objects.len(), 1);
    assert!(near(volume(&m.objects[0]), 6000.0, 1e-6));
    assert_eq!(m.objects[0].meta("paracad:filament_slot"), Some("4"));
}

#[test]
fn regions_are_set_listed_removed_and_refused_when_wrong() {
    let mut rig = Rig::new("cmds");
    rig.boxed(10.0, 20.0, 30.0);
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 5, "to": 10, "slot": 2}),
    );
    let s = rig.ok(
        "print.region_set",
        json!({"id": 1, "slot": 5, "to": 15, "name": "Band"}),
    );
    assert_eq!(s["regions"][0]["slot"], json!(5));
    assert_eq!(s["regions"][0]["to"], json!(15.0));
    assert_eq!(s["regions"][0]["name"], json!("Band"));
    assert!(near(f(&s["regions"][0]["volume_mm3"]), 2000.0, 1e-6));
    let g = rig.ok("print.get", json!({}));
    assert_eq!(g["regions"][0]["colour"], json!("#F2C230"));
    for (name, args, code) in [
        (
            "print.region_add",
            json!({"mode": "height", "from": 5, "to": 4, "slot": 2}),
            "invalid_input",
        ),
        (
            "print.region_add",
            json!({"mode": "height", "from": 1, "slot": 2}),
            "invalid_input",
        ),
        (
            "print.region_add",
            json!({"mode": "height", "from": 1, "to": 2, "slot": 17}),
            "invalid_input",
        ),
        (
            "print.region_add",
            json!({"mode": "faces", "slot": 2}),
            "invalid_input",
        ),
        (
            "print.region_add",
            json!({"mode": "body", "slot": 2, "body": "Nope"}),
            "unknown_body",
        ),
        (
            "print.region_set",
            json!({"id": 9, "slot": 2}),
            "unknown_region",
        ),
        (
            "print.region_set",
            json!({"id": 1, "depth": 2}),
            "invalid_input",
        ),
        ("print.region_remove", json!({}), "invalid_input"),
        ("print.region_remove", json!({"id": 9}), "unknown_region"),
    ] {
        assert_eq!(rig.err(name, args).0, code, "{name}");
    }
    assert_eq!(
        rig.ok("print.region_list", json!({}))["regions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let r = rig.ok("print.region_remove", json!({"id": 1}));
    assert_eq!(r["removed"], json!(1));
    assert!(r["regions"].as_array().unwrap().is_empty());
    // undo brings it back
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("print.region_list", json!({}))["regions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn the_regions_survive_undo_save_and_reopen_and_the_file_is_the_same_every_time() {
    let mut rig = Rig::new("keep");
    rig.boxed(10.0, 20.0, 30.0);
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 12, "to": 30, "slot": 2}),
    );
    rig.ok(
        "print.region_add",
        json!({"mode": "faces", "faces": [{"near": [5, 10, 0]}], "slot": 3, "depth": 1}),
    );
    let one = export(&mut rig, "same");
    let bytes1 = std::fs::read(rig.dir.join("same.3mf")).unwrap();
    let _ = export(&mut rig, "same");
    let bytes2 = std::fs::read(rig.dir.join("same.3mf")).unwrap();
    assert_eq!(bytes1, bytes2, "the same part gives the same file");
    // undo of the second region, redo
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("print.region_list", json!({}))["regions"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    rig.s.redo().unwrap();
    // save, open somewhere else, export again
    rig.ok("document.save", json!({"path": "keep.sforge"}));
    let mut other = Rig::new("keep2");
    std::fs::copy(rig.dir.join("keep.sforge"), other.dir.join("keep.sforge")).unwrap();
    other.ok("document.open", json!({"path": "keep.sforge"}));
    let list = other.ok("print.region_list", json!({}));
    assert_eq!(list["regions"].as_array().unwrap().len(), 2);
    let two = export(&mut other, "again");
    assert_eq!(one.objects.len(), two.objects.len());
    for (a, b) in one.objects.iter().zip(&two.objects) {
        assert_eq!(a.name, b.name);
        assert!(near(volume(a), volume(b), 1e-6));
    }
    // a file with no regions opens as before
    let mut plain = Rig::new("keep3");
    plain.boxed(5.0, 5.0, 5.0);
    plain.ok("print.create", json!({}));
    assert!(
        plain.ok("print.get", json!({}))["regions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn a_face_region_follows_the_part_when_it_changes_and_says_so_when_it_cannot() {
    let mut rig = Rig::new("rebuild");
    rig.ok("part.new", json!({}));
    let made = rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10.0, "b": 20.0, "c": 30.0}),
    );
    let feature = made["feature"].clone();
    rig.ok(
        "print.region_add",
        json!({"mode": "faces", "faces": [{"near": [5, 10, 30]}], "slot": 2, "depth": 1}),
    );
    // the box gets taller: the top face is found again and the skin is under the new top
    rig.ok(
        "feature.update",
        json!({"feature": feature, "set": {"c": 40}}),
    );
    let m = export(&mut rig, "rb");
    let skin = m
        .objects
        .iter()
        .find(|o| o.name.ends_with("Region 1"))
        .unwrap();
    assert!(near(volume(skin), 200.0, 1e-4), "{}", volume(skin));
    let item = m.items.iter().find(|i| i.objectid == skin.id).unwrap();
    let (lo, hi) = m.placed_mesh(item).unwrap().bounding_box().unwrap();
    assert!(
        near(lo[2], 39.0, 1e-6) && near(hi[2], 40.0, 1e-6),
        "{lo:?} {hi:?}"
    );
    // the region is in print.get without working anything out
    let g = rig.ok("print.get", json!({}));
    assert_eq!(g["regions"].as_array().unwrap().len(), 1);
}

#[test]
fn a_support_body_can_give_its_top_layers_their_own_filament_with_zero_gap() {
    let mut rig = Rig::new("zerogap");
    rig.boxed(10.0, 10.0, 10.0);
    rig.add_box("Support1", 20.0, 20.0, 10.0, [50.0, 0.0, 0.0]);
    rig.ok(
        "print.set_role",
        json!({"body": "Support1", "role": "support"}),
    );
    // not a support: refused to split, warned
    let name_model = first_body(&mut rig);
    let r = rig.full(
        "print.region_interface",
        json!({"body": &name_model, "slot": 2}),
    );
    assert!(!r["warnings"].as_array().unwrap().is_empty(), "{r}");
    // switched on for a model body, nothing is split: only a support has contact layers
    let m = export(&mut rig, "zg0");
    assert!(m.objects.iter().all(|o| !o.name.ends_with("Interface")));
    rig.ok(
        "print.region_interface",
        json!({"body": &name_model, "enabled": false}),
    );
    let i = rig.ok(
        "print.region_interface",
        json!({"body": "Support1", "slot": 2, "layers": 2, "layer_height": 0.2}),
    );
    let support = i["interfaces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["body"] == json!("Support1"))
        .unwrap();
    assert_eq!(support["gap_mm"], json!(0.0));
    assert_eq!(support["slot"], json!(2));
    assert!(near(f(&support["thickness_mm"]), 0.4, 1e-9));
    let m = export(&mut rig, "zg");
    // the top 0.4 mm of the 20 x 20 x 10 support: 160 mm3, the rest 3840
    let band = by_name(&m, "Support1 - Interface");
    assert!(near(volume(band), 160.0, 1e-5), "{}", volume(band));
    assert!(near(volume(by_name(&m, "Support1")), 3840.0, 1e-5));
    assert_eq!(band.meta("paracad:filament_slot"), Some("2"));
    assert_eq!(band.meta("paracad:piece"), Some("interface"));
    assert_eq!(band.meta("paracad:interface_gap_mm"), Some("0"));
    assert_eq!(band.meta("paracad:role"), Some("support"));
    let item = m.items.iter().find(|i| i.objectid == band.id).unwrap();
    let (lo, hi) = m.placed_mesh(item).unwrap().bounding_box().unwrap();
    assert!(
        near(lo[2], 9.6, 1e-6) && near(hi[2], 10.0, 1e-6),
        "{lo:?} {hi:?}"
    );
    // switched off: the support is whole again
    rig.ok(
        "print.region_interface",
        json!({"body": "Support1", "enabled": false}),
    );
    let m = export(&mut rig, "zg2");
    assert!(m.objects.iter().all(|o| !o.name.ends_with("Interface")));
    // bad numbers
    assert_eq!(
        rig.err(
            "print.region_interface",
            json!({"body": "Support1", "layers": 0})
        )
        .0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.region_interface", json!({"body": "Support1"}))
            .0,
        "invalid_input"
    );
}

#[test]
fn the_plain_writer_keeps_the_regions_as_objects_too_and_the_preview_has_the_parts() {
    let mut rig = Rig::new("plain");
    rig.boxed(10.0, 20.0, 30.0);
    rig.ok("print.set_options", json!({"writer": "norse_paracad"}));
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "from": 12, "to": 30, "slot": 2}),
    );
    let m = export(&mut rig, "plain");
    assert_eq!(m.objects.len(), 2);
    assert!(!m.files.iter().any(|n| n.contains("Metadata")));
    let p = rig.ok("print.region_preview", json!({}));
    let parts = p["parts"].as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert!(
        parts
            .iter()
            .all(|x| !x["faces"].as_array().unwrap().is_empty())
    );
    assert!(
        parts
            .iter()
            .any(|x| x["slot"] == json!(2) && x["colour"] == json!("#D62828"))
    );
}

#[test]
fn a_region_whose_body_is_gone_says_so_and_splits_nothing() {
    let mut rig = Rig::new("gone");
    rig.boxed(10.0, 10.0, 10.0);
    let peg = rig.ok(
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3.0, "b": 8.0, "operation": "new", "body_name": "Peg", "origin": [40, 0, 0]}),
    );
    rig.ok(
        "print.region_add",
        json!({"mode": "body", "body": "Peg", "slot": 2}),
    );
    rig.ok("feature.remove", json!({"feature": peg["feature"]}));
    let list = rig.full("print.region_list", json!({}));
    let problem = list["result"]["regions"][0]["problem"].as_str().unwrap();
    assert!(problem.contains("no body called `Peg`"), "{problem}");
    assert!(
        list["result"]["split_bodies"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let m = export(&mut rig, "gone");
    assert_eq!(m.objects.len(), 1);
}

/// Not a check: writes a plate with every kind of region to the folder in `RF_SAMPLE_DIR`, to be
/// opened in a slicer by hand (`cargo test -p sf-print --test regions write_a_sample -- --ignored`).
#[test]
#[ignore = "writes a sample file for looking at in a slicer"]
fn write_a_sample_for_the_slicer() {
    let Ok(dir) = std::env::var("RF_SAMPLE_DIR") else {
        return;
    };
    let mut rig = Rig::new("sample");
    rig.boxed(40.0, 40.0, 30.0);
    rig.add_box("Support1", 20.0, 20.0, 12.0, [100.0, 0.0, 0.0]);
    rig.ok(
        "print.set_role",
        json!({"body": "Support1", "role": "support"}),
    );
    rig.ok("print.place", json!({"body": "Solid1", "at": [90, 128]}));
    rig.ok("print.place", json!({"body": "Support1", "at": [160, 128]}));
    rig.ok(
        "print.region_add",
        json!({"mode": "height", "body": "Solid1", "from": 10, "to": 20, "slot": 2}),
    );
    rig.ok(
        "print.region_add",
        json!({"mode": "faces", "faces": [{"near": [20, 20, 30]}], "slot": 3, "depth": 2}),
    );
    rig.ok(
        "print.region_interface",
        json!({"body": "Support1", "slot": 4, "layers": 2}),
    );
    for (name, writer) in [
        ("regions_bambu", "bambu_studio"),
        ("regions_plain", "norse_paracad"),
    ] {
        rig.ok("print.set_options", json!({"writer": writer}));
        let out = rig.ok("print.export", json!({"path": name, "overwrite": true}));
        std::fs::copy(
            rig.dir.join(format!("{name}.3mf")),
            std::path::Path::new(&dir).join(format!("{name}.3mf")),
        )
        .unwrap();
        eprintln!("{out}");
    }
}
