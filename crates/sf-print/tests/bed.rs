#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bed profiles: the starter list (exact figures), the file of last-used and saved beds, the
//! four commands, the front edge and shape kept in the document, and a round bed in the print
//! check. One test runs the commands (the file is chosen for the whole process); the others use
//! the file functions directly.

mod common;

use common::{Rig, f, scratch};
use serde_json::json;
use sf_print::bed::{self, Beds, Profile};
use sf_print::model::{BedShape, FrontEdge};

fn profile(name: &str, w: f64) -> Profile {
    Profile {
        name: name.into(),
        width: w,
        depth: w + 1.0,
        height: w + 2.0,
        shape: BedShape::Rectangle,
        front: FrontEdge::South,
    }
}

#[test]
fn the_starter_list_has_exactly_these_figures() {
    // typed independently of the table: a typo in the table is caught here
    let want: [(&str, f64, f64, f64); 13] = [
        ("Bambu Lab A1", 256.0, 256.0, 256.0),
        ("Bambu Lab A1 mini", 180.0, 180.0, 180.0),
        ("Bambu Lab A2L", 330.0, 320.0, 325.0),
        ("Bambu Lab P1S", 256.0, 256.0, 250.0),
        ("Bambu Lab X1 Carbon", 256.0, 256.0, 250.0),
        ("Bambu Lab P2S", 256.0, 256.0, 256.0),
        ("Bambu Lab X2D", 256.0, 256.0, 261.0),
        ("Bambu Lab H2D", 350.0, 320.0, 325.0),
        ("Bambu Lab H2S", 340.0, 320.0, 340.0),
        ("Bambu Lab H2C", 330.0, 320.0, 325.0),
        ("Prusa MK4", 250.0, 210.0, 220.0),
        ("Prusa MINI", 180.0, 180.0, 180.0),
        ("Creality Ender-3", 220.0, 220.0, 250.0),
    ];
    let got = bed::starters();
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert_eq!((g.name.as_str(), g.width, g.depth, g.height), w, "{}", w.0);
        assert_eq!((g.shape, g.front), (BedShape::Rectangle, FrontEdge::South));
    }
    assert!(got.iter().any(|p| p.name == "Bambu Lab A2L"));
    // the default plate of a new recipe is the first starter
    let d = sf_print::model::DEFAULT_PLATE;
    assert_eq!((d.width, d.depth, d.height), (256.0, 256.0, 256.0));
    assert_eq!(got[0].name, "Bambu Lab A1");
}

#[test]
fn last_used_keeps_eight_newest_first_and_saved_survive_a_reload() {
    let dir = scratch("bed-file");
    let path = dir.join("print-beds.json");
    let mut b = Beds::load(&path).unwrap();
    assert_eq!(b, Beds::default());
    for k in 0..10 {
        b.note_used(&profile(&format!("Bed {k}"), 100.0 + f64::from(k)));
    }
    assert_eq!(b.last_used.len(), 8);
    assert_eq!(b.last_used[0].name, "Bed 9");
    assert_eq!(b.last_used[7].name, "Bed 2");
    // using one again moves it to the front, no duplicate
    b.note_used(&profile("Bed 5", 105.0));
    assert_eq!(b.last_used[0].name, "Bed 5");
    assert_eq!(b.last_used.iter().filter(|p| p.name == "Bed 5").count(), 1);
    b.save(profile("Mine", 300.0)).unwrap();
    b.save(profile("Mine", 310.0)).unwrap();
    assert_eq!(b.saved.len(), 1);
    assert_eq!(b.saved[0].width, 310.0);
    b.store(&path).unwrap();
    assert_eq!(Beds::load(&path).unwrap(), b);
    // names and numbers
    for bad in ["", " x", "Custom", "custom", "Prusa MK4", &"n".repeat(61)] {
        assert!(b.save(profile(bad, 100.0)).is_err(), "{bad:?}");
    }
    let mut p = profile("Zero", 100.0);
    p.width = 0.0;
    assert!(b.save(p).is_err());
    assert!(b.delete("Prusa MK4").is_err());
    assert!(b.delete("Nope").is_err());
    b.delete("Mine").unwrap();
    assert!(b.saved.is_empty());
    // a damaged file is an error, not silently empty
    std::fs::write(&path, "{ not json").unwrap();
    assert!(Beds::load(&path).is_err());
    std::fs::write(
        &path,
        r#"{"saved":[{"name":"A","width":-1,"depth":1,"height":1}]}"#,
    )
    .unwrap();
    assert!(Beds::load(&path).is_err());
}

#[test]
fn the_commands_list_save_delete_and_use_beds_and_use_sets_the_plate() {
    let dir = scratch("bed-cmds");
    bed::set_file(Some(dir.join("print-beds.json")));
    let mut rig = Rig::new("bed-cmds-rig");
    rig.boxed(10.0, 10.0, 10.0);
    let l = rig.ok("print.bed_list", json!({}));
    assert_eq!(l["starters"].as_array().unwrap().len(), 13);
    assert!(l["last_used"].as_array().unwrap().is_empty());
    // save, list, replace
    let s = rig.ok(
        "print.bed_save",
        json!({"name": "Workshop", "width": 300, "depth": 280, "height": 400, "shape": "round", "front": "east"}),
    );
    assert_eq!(s["saved"][0]["shape"], json!("round"));
    assert_eq!(s["saved"][0]["front"], json!("east"));
    assert_eq!(
        rig.err(
            "print.bed_save",
            json!({"name": "Custom", "width": 1, "depth": 1, "height": 1})
        )
        .0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.bed_delete", json!({"name": "Prusa MK4"})).0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.bed_delete", json!({"name": "Nope"})).0,
        "unknown_bed"
    );
    // use a saved bed: the plate of the document changes, shape and front too
    let u = rig.ok("print.bed_use", json!({"name": "Workshop"}));
    assert_eq!(u["plate"]["width"], json!(300.0));
    assert_eq!(u["plate"]["depth"], json!(280.0));
    assert_eq!(u["plate"]["height"], json!(400.0));
    assert_eq!(u["plate"]["shape"], json!("round"));
    assert_eq!(u["plate"]["front"], json!("east"));
    assert_eq!(
        rig.ok("print.get", json!({}))["plate"]["front"],
        json!("east")
    );
    // a starter, then custom numbers; the last-used list is newest first
    rig.ok("print.bed_use", json!({"name": "Bambu Lab A1 mini"}));
    let c = rig.ok(
        "print.bed_use",
        json!({"width": 200, "depth": 150, "height": 100, "front": "north"}),
    );
    assert_eq!(c["plate"]["front"], json!("north"));
    assert_eq!(c["plate"]["shape"], json!("rectangle"));
    let l = rig.ok("print.bed_list", json!({}));
    let names: Vec<&str> = l["last_used"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Custom", "Bambu Lab A1 mini", "Workshop"]);
    assert_eq!(l["last_used"][0]["width"], json!(200.0));
    // the file really is on disk
    let text = std::fs::read_to_string(dir.join("print-beds.json")).unwrap();
    assert!(text.contains("Workshop"));
    // errors leave the document alone
    assert_eq!(
        rig.err("print.bed_use", json!({"name": "Nope"})).0,
        "unknown_bed"
    );
    assert_eq!(
        rig.err("print.bed_use", json!({"width": 10})).0,
        "invalid_input"
    );
    assert_eq!(
        rig.err(
            "print.bed_use",
            json!({"width": 10, "depth": 10, "height": -1})
        )
        .0,
        "invalid_input"
    );
    assert_eq!(
        rig.ok("print.get", json!({}))["plate"]["width"],
        json!(200.0)
    );
    // use is one undo step
    rig.ok("session.undo", json!({}));
    assert_eq!(
        rig.ok("print.get", json!({}))["plate"]["width"],
        json!(180.0)
    );
    // delete
    rig.ok("print.bed_delete", json!({"name": "Workshop"}));
    assert!(
        rig.ok("print.bed_list", json!({}))["saved"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // set_plate takes shape and front
    let p = rig.ok(
        "print.set_plate",
        json!({"front": "west", "shape": "round"}),
    );
    assert_eq!(p["plate"]["front"], json!("west"));
    assert_eq!(p["plate"]["shape"], json!("round"));
    bed::set_file(None);
}

#[test]
fn a_recipe_from_before_has_a_rectangle_with_the_front_south_and_round_beds_flag_corners() {
    // the old member has no shape and no front
    let old = json!({"width": 100.0, "depth": 100.0, "height": 100.0});
    let p: sf_print::model::Plate = serde_json::from_value(old).unwrap();
    assert_eq!((p.shape, p.front), (BedShape::Rectangle, FrontEdge::South));
    // contains_xy: the circle of diameter 100 in the middle of a 100 x 100 plate
    let round = sf_print::model::Plate {
        shape: BedShape::Round,
        ..p
    };
    assert!(round.contains_xy(50.0, 50.0));
    assert!(round.contains_xy(1.0, 50.0));
    assert!(!round.contains_xy(5.0, 5.0)); // the corner: 63.6 mm from the middle
    assert!(p.contains_xy(5.0, 5.0));
}

#[test]
fn print_check_flags_a_body_outside_a_round_bed_but_inside_its_rectangle() {
    let mut rig = Rig::new("bed-round-rig");
    rig.boxed(20.0, 20.0, 10.0);
    rig.ok(
        "print.create",
        json!({"plate": {"width": 100, "depth": 100, "height": 100}}),
    );
    // a 20 mm box with its middle at (14, 14): inside the rectangle, but its corner (4, 4) is
    // 65 mm from the middle of the plate, outside the circle of radius 50
    rig.ok("print.place", json!({"at": [14, 14]}));
    let r = rig.ok("print.check", json!({}));
    let on = |r: &serde_json::Value| r["bodies"][0]["on_plate"].as_bool().unwrap();
    assert!(on(&r), "{r}");
    rig.ok("print.set_plate", json!({"shape": "round"}));
    let r = rig.ok("print.check", json!({}));
    assert!(!on(&r), "{r}");
    assert_eq!(r["status"], json!("stopped"));
    // in the middle it is fine, and a body whose far corner is exactly on the circle too
    rig.ok("print.place", json!({"at": [50, 50]}));
    assert!(on(&rig.ok("print.check", json!({}))));
    // the corner of a 20 x 20 box at (50 + 10, 50 + 10) is 14.1 mm out; at x = 50 + 40 the
    // far edge is 50 away on the axis: still in; move it one mm further and it is out
    rig.ok("print.place", json!({"at": [90.0, 50.0]}));
    // its corners (100, 60) are sqrt(50^2 + 10^2) = 50.99 from the middle: out
    assert!(!on(&rig.ok("print.check", json!({}))));
    assert!(f(&rig.ok("print.get", json!({}))["plate"]["width"]) == 100.0);
}
