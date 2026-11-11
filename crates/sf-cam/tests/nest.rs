#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F9, step 4): layout and rebuild, from the rules and not from the old program.

mod common;

use std::collections::HashMap;

use common::root;
use serde_json::{Map, Value};
use sf_assembly::{Library, scope_of};
use sf_cam::{Cam, GAP_DIAMETERS, Rebuild, auto_arrange, move_part, placed_bbox, rebuild};

fn model() -> Map<String, Value> {
    let text = std::fs::read_to_string(root().join("oracle/nests.json")).unwrap();
    let all: Value = serde_json::from_str(&text).unwrap();
    all["the_example_nest"]["input"]
        .as_object()
        .unwrap()
        .clone()
}

fn built(cam: &mut Cam, model: &Map<String, Value>) -> Rebuild {
    sf_kernel::init();
    let base = root().join("oracle/examples/plywood-tote");
    rebuild(cam, &scope_of(model), &base, &mut Library::new())
}

fn profiles(b: &Rebuild) -> HashMap<i64, sf_cam::Profile> {
    b.parts
        .iter()
        .filter_map(|s| s.profile.clone().map(|p| (s.id, p)))
        .collect()
}

#[test]
fn arranged_parts_sit_apart_by_the_gap_and_inside_the_margin() {
    let m = model();
    let mut cam = Cam::from_model(&m);
    let b = built(&mut cam, &m);
    let n = auto_arrange(&mut cam, &profiles(&b), &scope_of(&m), false);
    assert_eq!(n, cam.parts.len());
    let (stock, tool) = (cam.stock(&scope_of(&m)), cam.tool(&scope_of(&m)));
    let b = built(&mut cam, &m);
    assert!(b.report.ok, "{:?}", b.report.errors);
    // no two parts overlap and every box clears the sheet's clamp margin
    let boxes: Vec<_> = cam
        .parts
        .iter()
        .map(|p| {
            let pr = b.state(p.id).unwrap().profile.clone().unwrap();
            let (x0, y0, x1, y1) = placed_bbox(&pr, p.position, p.rotation, p.mirror);
            (x0, y0, x1 - x0, y1 - y0)
        })
        .collect();
    for (i, a) in boxes.iter().enumerate() {
        assert!(
            a.0 >= stock.margin - 1e-6 && a.1 >= stock.margin - 1e-6,
            "{a:?}"
        );
        for c in &boxes[i + 1..] {
            let gap = GAP_DIAMETERS * tool.diameter - 1e-6;
            let apart = a.0 + a.2 + gap <= c.0
                || c.0 + c.2 + gap <= a.0
                || a.1 + a.3 + gap <= c.1
                || c.1 + c.3 + gap <= a.1;
            assert!(apart, "{a:?} and {c:?} are closer than the gap");
        }
    }
}

#[test]
fn only_new_leaves_hand_placed_parts_where_they_are() {
    let m = model();
    let mut cam = Cam::from_model(&m);
    let b = built(&mut cam, &m);
    move_part(&mut cam, 2, Some([700.0, 300.0]), None, None);
    let before: Vec<_> = cam.parts.iter().map(|p| p.position).collect();
    auto_arrange(&mut cam, &profiles(&b), &scope_of(&m), true);
    assert_eq!(cam.part(2).unwrap().position, [700.0, 300.0]);
    assert_eq!(
        cam.parts
            .iter()
            .map(|p| p.position)
            .collect::<Vec<_>>()
            .len(),
        before.len()
    );
    auto_arrange(&mut cam, &profiles(&b), &scope_of(&m), false);
    assert_ne!(cam.part(2).unwrap().position, [700.0, 300.0]);
    assert!(!cam.part(2).unwrap().manual);
}

#[test]
fn a_turn_is_kept_within_one_revolution_and_marks_the_part_by_hand() {
    let m = model();
    let mut cam = Cam::from_model(&m);
    assert!(move_part(&mut cam, 1, None, Some(450.0), None));
    assert_eq!(cam.part(1).unwrap().rotation, 90.0);
    assert!(move_part(&mut cam, 1, None, Some(-90.0), None));
    assert_eq!(cam.part(1).unwrap().rotation, 270.0);
    assert!(cam.part(1).unwrap().manual);
    assert!(!move_part(&mut cam, 999, None, Some(1.0), None));
}

#[test]
fn a_missing_file_is_reported_and_the_other_parts_still_build() {
    let mut m = model();
    m["parts"][1]["ref"]["path"] = "Nowhere.pdat".into();
    m["parts"][1]["ref"]["name"] = "Nowhere.pdat".into();
    m["parts"][1]["ref"]["label"] = "Nowhere".into();
    let mut cam = Cam::from_model(&m);
    let b = built(&mut cam, &m);
    assert!(!b.report.ok);
    assert_eq!(b.report.missing.len(), 1, "{:?}", b.report.missing);
    assert!(
        b.state(2).unwrap().error.starts_with("file not found"),
        "{}",
        b.state(2).unwrap().error
    );
    assert!(b.report.placed >= 1);
}

#[test]
fn holes_of_the_same_size_keep_the_order_of_their_keys() {
    let m = model();
    let mut cam = Cam::from_model(&m);
    let b = built(&mut cam, &m);
    // two identical holes, whose areas differ only in the last digit: the order must not
    // depend on that digit
    let keys: Vec<_> = b
        .state(2)
        .unwrap()
        .profile
        .as_ref()
        .unwrap()
        .loops
        .iter()
        .map(|l| l.key.clone())
        .collect();
    assert_eq!(keys, ["outer", "hole@-55.00,-40.00", "hole@55.00,-40.00"]);
}
