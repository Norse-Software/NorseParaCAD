#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Several plates per document: bodies on plates, each plate exported as its own 3MF with only
//! its bodies at their plate coordinates (read back and checked against box formulas), the
//! supports, raft and brim going with the parent body, the check per plate, removing and
//! assigning, and undo, save and reopen carrying the plates. Old recipes read as one plate.

mod common;

use common::{Rig, f, near};
use serde_json::{Value, json};
use sf_print::model::Recipe;
use sf_print::threemf::{self, ThreeMf};
use sf_sculpt::export::Mesh;

/// `Solid1` 10 x 20 x 30 (raft under it), `B` 20 x 20 x 10, `C` 30 x 10 x 20 (chamfer and
/// brim). `Solid1` and `B` on plate 1 (256 x 256), `C` on plate 2 (its own bed 180 x 160).
fn setup(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.boxed(10.0, 20.0, 30.0);
    rig.add_box("B", 20.0, 20.0, 10.0, [100.0, 0.0, 0.0]);
    rig.add_box("C", 30.0, 10.0, 20.0, [200.0, 0.0, 0.0]);
    rig.ok("print.create", json!({}));
    rig.ok(
        "print.plate_add",
        json!({"bed": {"width": 180, "depth": 160}}),
    );
    rig.ok("print.assign", json!({"body": "C", "plate": 2}));
    rig.ok("print.place", json!({"body": "Solid1", "at": [60, 60]}));
    rig.ok("print.place", json!({"body": "B", "at": [150, 100]}));
    rig.ok("print.place", json!({"body": "C", "at": [90, 80]}));
    rig.ok("print.raft", json!({"body": "Solid1", "type": "anti_warp"}));
    rig.ok("print.chamfer_brim", json!({"body": "C"}));
    rig
}

fn read(rig: &Rig, name: &str) -> ThreeMf {
    threemf::read(&std::fs::read(rig.dir.join(format!("{name}.3mf"))).unwrap()).unwrap()
}

fn names(m: &ThreeMf) -> Vec<String> {
    let mut n: Vec<String> = m.objects.iter().map(|o| o.name.clone()).collect();
    n.sort();
    n
}

fn placed(m: &ThreeMf, name: &str) -> Mesh {
    let o = m.objects.iter().find(|o| o.name == name).unwrap();
    let item = m.items.iter().find(|i| i.objectid == o.id).unwrap();
    m.placed_mesh(item).unwrap()
}

fn bounds(m: &Mesh) -> ([f64; 3], [f64; 3]) {
    m.bounding_box().unwrap()
}

#[test]
fn each_plate_is_its_own_file_with_only_its_bodies_at_their_plate_coordinates() {
    let mut rig = setup("plates-export");
    let out = rig.full("print.export", json!({"path": "job", "all": true}));
    let files = out["result"]["files"].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert!(
        files[0]["file"]
            .as_str()
            .unwrap()
            .ends_with("job-plate1.3mf")
    );
    assert!(
        files[1]["file"]
            .as_str()
            .unwrap()
            .ends_with("job-plate2.3mf")
    );
    let p1 = read(&rig, "job-plate1");
    let p2 = read(&rig, "job-plate2");

    // plate 1: Solid1 and B, their raft; nothing of C
    let n1 = names(&p1);
    assert!(
        n1.iter().any(|n| n == "Solid1") && n1.iter().any(|n| n == "B"),
        "{n1:?}"
    );
    assert!(n1.iter().all(|n| !n.starts_with('C')), "{n1:?}");
    assert!(
        n1.iter().any(|n| n.starts_with("Solid1 - ")),
        "the raft goes along: {n1:?}"
    );
    // plate 2: only C and its brim
    let n2 = names(&p2);
    assert!(
        n2.iter().any(|n| n == "C") && n2.iter().any(|n| n == "C - Brim"),
        "{n2:?}"
    );
    assert!(n2.iter().all(|n| n.starts_with('C')), "{n2:?}");

    // B: 20 x 20 x 10 with its middle at (150, 100), resting on the plate
    let (lo, hi) = bounds(&placed(&p1, "B"));
    for (k, (a, b)) in [(140.0, 160.0), (90.0, 110.0), (0.0, 10.0)]
        .into_iter()
        .enumerate()
    {
        assert!(
            near(lo[k], a, 1e-6) && near(hi[k], b, 1e-6),
            "{lo:?} {hi:?}"
        );
    }
    assert!(near(placed(&p1, "B").signed_volume(), 4000.0, 1e-6));
    // Solid1: 10 x 20 x 30 at (60, 60) on its raft (1.2 up), volume unchanged
    let s = placed(&p1, "Solid1");
    let (lo, hi) = bounds(&s);
    assert!(near(lo[0], 55.0, 1e-6) && near(hi[0], 65.0, 1e-6));
    assert!(near(lo[1], 50.0, 1e-6) && near(hi[1], 70.0, 1e-6));
    assert!(
        near(lo[2], 1.2, 1e-6) && near(hi[2], 31.2, 1e-6),
        "{lo:?} {hi:?}"
    );
    assert!(near(s.signed_volume(), 6000.0, 1e-6));
    // C: 30 x 10 x 20 at (90, 80) on plate 2, chamfered 0.5 on its bottom edges
    let c = placed(&p2, "C");
    let (lo, hi) = bounds(&c);
    assert!(
        near(lo[0], 75.0, 1e-6) && near(hi[0], 105.0, 1e-6),
        "{lo:?} {hi:?}"
    );
    assert!(near(lo[1], 75.0, 1e-6) && near(hi[1], 85.0, 1e-6));
    assert!(near(lo[2], 0.0, 1e-6) && near(hi[2], 20.0, 1e-6));
    let loss = (30.0 + 10.0) * 0.25 - 4.0 / 3.0 * 0.125;
    assert!(
        near(c.signed_volume(), 6000.0 - loss, 0.05),
        "{}",
        c.signed_volume()
    );
    // the brim is round C, on plate 2 only
    let (blo, bhi) = bounds(&placed(&p2, "C - Brim"));
    assert!(blo[0] < 75.0 && bhi[0] > 105.0 && blo[2] >= -1e-9 && bhi[2] < 1.0);

    // one plate by itself, at the given name; several plates need a say
    rig.ok("print.export", json!({"path": "only2", "plate": 2}));
    assert_eq!(names(&read(&rig, "only2")), n2);
    let (code, _) = rig.err("print.export", json!({"path": "nope"}));
    assert_eq!(code, "several_plates");
    let (code, _) = rig.err("print.export", json!({"path": "nope", "plate": 3}));
    assert_eq!(code, "unknown_plate");
    let (code, _) = rig.err(
        "print.export",
        json!({"path": "nope", "plate": 1, "all": true}),
    );
    assert_eq!(code, "invalid_input");
    // an existing plate file is not replaced without overwrite
    let (code, _) = rig.err("print.export", json!({"path": "job", "all": true}));
    assert_eq!(code, "file_exists");
    rig.ok(
        "print.export",
        json!({"path": "job", "all": true, "overwrite": true}),
    );
}

#[test]
fn the_export_is_the_same_every_time() {
    let mut a = setup("plates-det-a");
    let mut b = setup("plates-det-b");
    a.ok("print.export", json!({"path": "x", "all": true}));
    b.ok("print.export", json!({"path": "x", "all": true}));
    for n in ["x-plate1", "x-plate2"] {
        let fa = std::fs::read(a.dir.join(format!("{n}.3mf"))).unwrap();
        let fb = std::fs::read(b.dir.join(format!("{n}.3mf"))).unwrap();
        assert_eq!(fa, fb, "{n}");
    }
    assert_eq!(a.ok("print.get", json!({})), a.ok("print.get", json!({})));
}

#[test]
fn the_automatic_layout_is_a_row_in_the_middle_of_each_plates_own_bed() {
    let mut rig = Rig::new("plates-layout");
    rig.boxed(10.0, 20.0, 30.0);
    rig.add_box("B", 20.0, 20.0, 10.0, [100.0, 0.0, 0.0]);
    rig.add_box("C", 30.0, 10.0, 20.0, [200.0, 0.0, 0.0]);
    rig.ok("print.create", json!({}));
    rig.ok(
        "print.plate_add",
        json!({"bed": {"width": 180, "depth": 160}}),
    );
    rig.ok("print.assign", json!({"body": "B", "plate": 2}));
    rig.ok("print.assign", json!({"body": "C", "plate": 2}));
    let g = rig.ok("print.get", json!({}));
    // plate 1 (256 x 256): Solid1 alone in the middle
    assert_eq!(Rig::body(&g, "Solid1")["centre"], json!([128.0, 128.0]));
    // plate 2 (180 x 160): B (20 wide) and C (30 wide) with 10 between: 60 in all, from x = 60
    let b = Rig::body(&g, "B");
    let c = Rig::body(&g, "C");
    assert!(
        near(f(&b["centre"][0]), 70.0, 1e-6) && near(f(&b["centre"][1]), 80.0, 1e-6),
        "{b}"
    );
    assert!(
        near(f(&c["centre"][0]), 105.0, 1e-6) && near(f(&c["centre"][1]), 80.0, 1e-6),
        "{c}"
    );
}

#[test]
fn bodies_on_different_plates_never_overlap_and_each_plate_is_checked_against_its_own_bed() {
    let mut rig = Rig::new("plates-check");
    rig.boxed(10.0, 20.0, 30.0);
    rig.add_box("B", 20.0, 20.0, 10.0, [100.0, 0.0, 0.0]);
    rig.ok("print.create", json!({}));
    rig.ok(
        "print.plate_add",
        json!({"bed": {"width": 100, "depth": 100}}),
    );
    rig.ok("print.place", json!({"body": "Solid1", "at": [50, 50]}));
    rig.ok("print.place", json!({"body": "B", "at": [50, 50]}));
    // same plate: they overlap
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("stopped"), "{c}");
    assert_eq!(c["overlaps"].as_array().unwrap().len(), 1);
    // apart on two plates: no overlap, both ready
    rig.ok("print.assign", json!({"body": "B", "plate": 2}));
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["overlaps"].as_array().unwrap().len(), 0, "{c}");
    assert_eq!(c["status"], json!("ready"), "{c}");
    let plates = c["plates"].as_array().unwrap();
    assert_eq!(plates.len(), 2);
    assert_eq!(plates[0]["bodies"], json!(["Solid1"]));
    assert_eq!(plates[1]["bodies"], json!(["B"]));
    assert_eq!(Rig::body(&c, "B")["plate"], json!(2));
    // plate 2's bed is 100 x 100: B at x = 95 pokes out of it, though 95 is inside plate 1's
    rig.ok("print.place", json!({"body": "B", "at": [95, 50]}));
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("stopped"), "{c}");
    assert_eq!(c["plates"][0]["status"], json!("ready"));
    assert_eq!(c["plates"][1]["status"], json!("stopped"));
    assert_eq!(c["plates"][1]["ready"], json!(false));
    let text = c["issues"].to_string();
    assert!(
        text.contains("Plate 2: `B` is not inside the build plate"),
        "{text}"
    );
    // the same place on plate 1 (a 256 bed) is fine
    rig.ok("print.assign", json!({"body": "B", "plate": 1}));
    rig.ok("print.place", json!({"body": "B", "at": [150, 150]}));
    let c = rig.ok("print.check", json!({}));
    assert_eq!(c["status"], json!("ready"), "{c}");
    // one plate checked alone (plate 2 is empty now)
    let c1 = rig.ok("print.check", json!({"plate": 1}));
    assert_eq!(c1["plates"].as_array().unwrap().len(), 1);
    assert_eq!(c1["bodies"].as_array().unwrap().len(), 2, "{c1}");
    let (code, _) = rig.err("print.check", json!({"plate": 2}));
    assert_eq!(code, "nothing_on_plate");
    let (code, _) = rig.err("print.check", json!({"plate": 9}));
    assert_eq!(code, "unknown_plate");
}

#[test]
fn a_plate_with_bodies_is_not_removed_unless_they_are_moved_and_assign_moves_the_body_and_its_extras()
 {
    let mut rig = setup("plates-remove");
    let (code, msg) = rig.err("print.plate_remove", json!({"number": 2}));
    assert_eq!(code, "plate_not_empty");
    assert!(msg.contains('C'), "{msg}");
    assert_eq!(
        rig.err("print.plate_remove", json!({"number": 1})).0,
        "plate_one"
    );
    assert_eq!(
        rig.err("print.plate_remove", json!({"number": 7})).0,
        "unknown_plate"
    );
    assert_eq!(
        rig.err("print.assign", json!({"body": "B", "plate": 5})).0,
        "unknown_plate"
    );
    assert_eq!(
        rig.err("print.plate_add", json!({"number": 2})).0,
        "plate_exists"
    );
    assert_eq!(
        rig.err("print.plate_remove", json!({"number": 2, "move_to": 2}))
            .0,
        "unknown_plate"
    );
    // C goes to plate 1 with its brim: the plate 1 file has it now, at the place it had
    rig.ok("print.assign", json!({"body": "C", "plate": 1}));
    rig.ok("print.export", json!({"path": "p1", "plate": 1}));
    let n = names(&read(&rig, "p1"));
    assert!(
        n.iter().any(|x| x == "C") && n.iter().any(|x| x == "C - Brim"),
        "{n:?}"
    );
    let (code, _) = rig.err("print.export", json!({"path": "p2", "plate": 2}));
    assert_eq!(code, "nothing_on_plate");
    // the empty plate goes
    let g = rig.ok("print.plate_remove", json!({"number": 2}));
    assert_eq!(g["plates"].as_array().unwrap().len(), 1);
    // remove with move_to carries the bodies over
    rig.ok("print.plate_add", json!({}));
    rig.ok("print.assign", json!({"body": "B", "plate": 2}));
    let g = rig.ok("print.plate_remove", json!({"number": 2, "move_to": 1}));
    assert_eq!(Rig::body(&g, "B")["plate"], json!(1));
}

#[test]
fn assigning_a_support_moves_its_body_and_the_support_is_in_that_plates_file() {
    let mut rig = Rig::new("plates-support");
    rig.ok("part.new", json!({}));
    rig.ok("param.set", json!({"name": "h", "expression": 20}));
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": "h"}),
    );
    rig.ok(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 4, "origin": [-15, 0, "h"]}),
    );
    rig.ok("print.place", json!({"at": [100, 100]}));
    rig.ok(
        "print.support_add",
        json!({"type": "thumbtack", "at": [87.5, 100]}),
    );
    rig.ok("print.plate_add", json!({}));
    let g = rig.ok("print.assign", json!({"support": 1, "plate": 2}));
    assert_eq!(Rig::body(&g, "Solid1")["plate"], json!(2));
    rig.ok("print.export", json!({"path": "t", "plate": 2}));
    let m = read(&rig, "t");
    let sup: Vec<_> = m
        .objects
        .iter()
        .filter(|o| o.meta("paracad:role") == Some("support"))
        .collect();
    assert!(!sup.is_empty(), "{:?}", names(&m));
    // plate 1 is empty now
    assert_eq!(
        rig.err("print.export", json!({"path": "t1", "plate": 1})).0,
        "nothing_on_plate"
    );
    // the check finds the support on plate 2 only
    let c = rig.ok("print.check", json!({"plate": 2}));
    assert_eq!(c["supports"]["count"], json!(1), "{c}");
}

#[test]
fn undo_save_and_reopen_carry_the_plates_and_an_old_file_reads_as_one_plate() {
    let mut rig = Rig::new("plates-save");
    rig.boxed(10.0, 20.0, 30.0);
    rig.add_box("B", 20.0, 20.0, 10.0, [100.0, 0.0, 0.0]);
    rig.ok("document.save", json!({"path": "old.sforge"}));
    rig.ok("print.create", json!({}));
    rig.ok("document.save", json!({"path": "one.sforge"}));
    rig.ok(
        "print.plate_add",
        json!({"bed": {"width": 200, "shape": "round"}}),
    );
    rig.ok("print.assign", json!({"body": "B", "plate": 2}));
    let want = rig.ok("print.get", json!({}));
    assert_eq!(want["plates"].as_array().unwrap().len(), 2);
    // undo goes back one step at a time
    rig.s.undo().unwrap();
    assert_eq!(
        Rig::body(&rig.ok("print.get", json!({})), "B")["plate"],
        json!(1)
    );
    rig.s.undo().unwrap();
    assert_eq!(rig.ok("print.plate_list", json!({}))["count"], json!(1));
    rig.s.redo().unwrap();
    rig.s.redo().unwrap();
    assert_eq!(rig.ok("print.get", json!({})), want);
    rig.ok("document.save", json!({"path": "two.sforge"}));

    let mut other = Rig::new("plates-save2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "two.sforge"}));
    let got = other.ok("print.get", json!({}));
    assert_eq!(got["plates"], want["plates"]);
    assert_eq!(got["bodies"], want["bodies"]);
    assert_eq!(got["plates"][1]["bed"]["shape"], json!("round"));
    assert_eq!(got["plates"][1]["bed"]["width"], json!(200.0));
    // the depth was left out: it is plate 1's
    assert_eq!(got["plates"][1]["bed"]["depth"], json!(256.0));
    // a document with a recipe from before has one plate, every body on it
    other.ok("document.open", json!({"path": "one.sforge"}));
    let g = other.ok("print.get", json!({}));
    assert_eq!(g["plates"].as_array().unwrap().len(), 1);
    assert_eq!(Rig::body(&g, "B")["plate"], json!(1));
    // no recipe at all: one plate too
    other.ok("document.open", json!({"path": "old.sforge"}));
    assert_eq!(other.ok("print.plate_list", json!({}))["count"], json!(1));
}

#[test]
fn a_recipe_written_before_plates_reads_as_plate_1_and_is_written_back_unchanged() {
    let old = json!({
        "version": 1,
        "plate": {"width": 256.0, "depth": 256.0, "height": 256.0},
        "filaments": [{"slot": 1, "name": "Filament 1", "colour": "#D9D9D9"}],
        "bodies": [{"body": "A", "include": true, "role": "model", "slot": 1,
                    "rotation": [[1.0,0.0,0.0],[0.0,1.0,0.0],[0.0,0.0,1.0]], "at": null}]
    });
    let r: Recipe = serde_json::from_value(old).unwrap();
    assert!(r.plates.is_empty());
    assert_eq!(r.bodies[0].plate, 1);
    assert_eq!(r.plate_numbers(), vec![1]);
    r.validate().unwrap();
    let back = serde_json::to_value(&r).unwrap();
    assert!(back.get("plates").is_none(), "{back}");
    assert!(back["bodies"][0].get("plate").is_none(), "{back}");
    // a body on a plate that does not exist is refused
    let mut bad = r.clone();
    bad.bodies[0].plate = 3;
    assert!(bad.validate().unwrap_err().contains("plate 3"));
    let mut dup = r.clone();
    dup.plates = vec![
        sf_print::model::PlateSpec {
            number: 2,
            bed: None,
        },
        sf_print::model::PlateSpec {
            number: 2,
            bed: None,
        },
    ];
    assert!(dup.validate().unwrap_err().contains("twice"));
}

#[test]
fn plate_set_changes_a_bed_and_the_list_says_who_shares_plate_1() {
    let mut rig = Rig::new("plates-set");
    rig.boxed(10.0, 20.0, 30.0);
    rig.ok("print.plate_add", json!({}));
    let l = rig.ok("print.plate_list", json!({}));
    assert_eq!(l["plates"][1]["same_as_plate_1"], json!(true));
    assert_eq!(l["plates"][1]["number"], json!(2));
    rig.ok(
        "print.plate_set",
        json!({"number": 2, "bed": {"width": 90, "front": "north"}}),
    );
    let l = rig.ok("print.plate_list", json!({}));
    assert_eq!(l["plates"][1]["same_as_plate_1"], json!(false));
    assert_eq!(l["plates"][1]["bed"]["width"], json!(90.0));
    assert_eq!(l["plates"][1]["bed"]["front"], json!("north"));
    // plate 1 changes the recipe's plate; plate 2 without its own bed follows it
    rig.ok(
        "print.plate_set",
        json!({"number": 2, "same_as_plate_1": true}),
    );
    rig.ok(
        "print.plate_set",
        json!({"number": 1, "bed": {"depth": 100}}),
    );
    let l = rig.ok("print.plate_list", json!({}));
    assert_eq!(l["plates"][1]["bed"]["depth"], json!(100.0));
    assert_eq!(
        rig.err(
            "print.plate_set",
            json!({"number": 1, "same_as_plate_1": true})
        )
        .0,
        "invalid_input"
    );
    assert_eq!(
        rig.err("print.plate_set", json!({"number": 2})).0,
        "invalid_input"
    );
    // the lowest free number is used: remove 2, add again, it is 2 again; 3 is asked for
    rig.ok("print.plate_remove", json!({"number": 2}));
    let l = rig.ok("print.plate_add", json!({"number": 3}));
    assert_eq!(l["plates"][1]["number"], json!(3));
    let l = rig.ok("print.plate_add", json!({}));
    assert_eq!(l["plates"][1]["number"], json!(2));
    let _: Value = l;
}
