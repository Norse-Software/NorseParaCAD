#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rebuilding an assembly from parts made here, whose sizes and places are known by hand.

mod common;

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde_json::{Map, Value, json};
use sf_assembly::{
    Assembly, Attachment, ComponentRef, Constraint, Frame, Library, Occurrence, Placement,
    density_of, mass_g, rebuild, rows_for, scope_of,
};
use sf_core::model::{DocKind, Document};
use sf_io::sforge;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-5
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-asm-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A part that is one box.
fn box_part(dir: &Path, file: &str, a: f64, b: f64, c: f64) {
    let mut doc = Document::new(DocKind::Part);
    doc.model.insert("parameters".into(), json!([]));
    doc.model.insert(
        "features".into(),
        json!([{"id": 1, "name": "Box", "type": "primitive", "suppressed": false, "kind": "box",
                "a": a.to_string(), "b": b.to_string(), "c": c.to_string(), "operation": "join",
                "body_name": "", "centred": false, "origin": ["0", "0", "0"]}]),
    );
    doc.model.insert("material".into(), json!("Steel"));
    doc.model
        .insert("properties".into(), json!({"Description": "A block"}));
    sforge::write(&dir.join(file), &doc).unwrap();
}

fn occurrence(id: i64, file: &str, grounded: bool, at: [f64; 3]) -> Occurrence {
    Occurrence {
        id,
        reference: ComponentRef {
            path: file.to_owned(),
            name: file.to_owned(),
            label: file.trim_end_matches(".sforge").to_owned(),
            ..ComponentRef::default()
        },
        name: format!("{}:{id}", file.trim_end_matches(".sforge")),
        placement: Placement::new(at, [0.0; 3]),
        grounded_placement: None,
        grounded,
        suppressed: false,
        visible: true,
        extra: Map::new(),
    }
}

fn plane(origin: [f64; 3], direction: [f64; 3]) -> Frame {
    Frame {
        kind: "plane".into(),
        origin,
        direction,
        label: "planar face".into(),
        ..Frame::default()
    }
}

fn mate(id: i64, a: (i64, Frame), b: (i64, Frame), offset: &str) -> Constraint {
    let attach = |(occurrence, frame): (i64, Frame)| Attachment {
        occurrence,
        frame,
        ..Attachment::default()
    };
    Constraint {
        id,
        kind: "mate".into(),
        name: format!("Mate:{id}"),
        a: attach(a),
        b: attach(b),
        offset: offset.to_owned(),
        flip: false,
        suppressed: false,
        extra: Map::new(),
    }
}

fn build(asm: &mut Assembly, dir: &Path, lib: &mut Library) -> sf_assembly::Rebuild {
    sf_kernel::init();
    rebuild(asm, &Default::default(), dir, lib, 0)
}

fn assembly(occurrences: Vec<Occurrence>, constraints: Vec<Constraint>) -> Assembly {
    let mut m = Map::new();
    let mut a = Assembly::from_model(&m);
    a.occurrences = occurrences;
    a.constraints = constraints;
    m.clear();
    a
}

#[test]
fn a_block_mated_onto_another_sits_on_it_and_the_whole_has_their_volume_and_weight() {
    let dir = scratch("mate");
    box_part(&dir, "plate.sforge", 20.0, 20.0, 10.0);
    box_part(&dir, "block.sforge", 10.0, 10.0, 10.0);
    let mut asm = assembly(
        vec![
            occurrence(1, "plate.sforge", true, [0.0; 3]),
            occurrence(2, "block.sforge", false, [40.0, 30.0, 90.0]),
        ],
        // the plate's top (z = 10, looking up) against the block's bottom (z = 0, looking down), 2 apart
        vec![mate(
            1,
            (1, plane([10.0, 10.0, 10.0], [0.0, 0.0, 1.0])),
            (2, plane([5.0, 5.0, 0.0], [0.0, 0.0, -1.0])),
            "2",
        )],
    );
    let mut lib = Library::new();
    let b = build(&mut asm, &dir, &mut lib);
    assert!(b.report.ok, "{:?}", b.report);
    assert_eq!(b.report.placed, 2);
    // the block's own bottom is 2 above the plate's top
    let block = sf_assembly::placed(
        b.state(2).unwrap().shape.as_ref().unwrap(),
        &asm.occurrences[1].placement,
    )
    .unwrap();
    let bb = block.bounding_box().unwrap().unwrap();
    assert!(near(bb.min[2], 12.0) && near(bb.max[2], 22.0), "{bb:?}");
    // both bodies, side by side in one shape
    let all = b.shape.as_ref().unwrap().properties().unwrap();
    assert!(near(all.volume, 4000.0 + 1000.0), "{}", all.volume);
    assert_eq!(all.solids, 2);
    assert!(near(mass_g(all.volume, 7.85), 5.0 * 7.85));
    assert!(
        near(mass_g(all.volume, density_of(&Map::new())), 5.0),
        "the stand-in weighs 1"
    );
    // the grounded one did not move
    assert_eq!(asm.occurrences[0].placement, Placement::default());
}

#[test]
fn a_part_edited_on_disk_comes_through_on_the_next_rebuild() {
    let dir = scratch("live");
    box_part(&dir, "block.sforge", 10.0, 10.0, 10.0);
    let mut asm = assembly(vec![occurrence(1, "block.sforge", true, [0.0; 3])], vec![]);
    let mut lib = Library::new();
    let first = build(&mut asm, &dir, &mut lib);
    assert!(near(
        first.shape.as_ref().unwrap().properties().unwrap().volume,
        1000.0
    ));
    // the same file again, unchanged: the body is not built a second time
    let again = build(&mut asm, &dir, &mut lib);
    assert!(near(
        again.shape.as_ref().unwrap().properties().unwrap().volume,
        1000.0
    ));
    // edited: a later time stamp makes the library build it afresh
    box_part(&dir, "block.sforge", 10.0, 10.0, 30.0);
    let file = std::fs::File::options()
        .write(true)
        .open(dir.join("block.sforge"))
        .unwrap();
    file.set_modified(SystemTime::now() + Duration::from_secs(5))
        .unwrap();
    let edited = build(&mut asm, &dir, &mut lib);
    assert!(near(
        edited.shape.as_ref().unwrap().properties().unwrap().volume,
        3000.0
    ));
}

#[test]
fn what_is_missing_hidden_or_suppressed_is_reported_and_the_rest_is_built() {
    let dir = scratch("states");
    box_part(&dir, "plate.sforge", 20.0, 20.0, 10.0);
    let mut hidden = occurrence(2, "plate.sforge", true, [100.0, 0.0, 0.0]);
    hidden.visible = false;
    let mut off = occurrence(3, "plate.sforge", true, [200.0, 0.0, 0.0]);
    off.suppressed = true;
    let lost = occurrence(4, "gone.sforge", true, [300.0, 0.0, 0.0]);
    let mut asm = assembly(
        vec![
            occurrence(1, "plate.sforge", true, [0.0; 3]),
            hidden,
            off,
            lost,
        ],
        vec![],
    );
    let mut lib = Library::new();
    let b = build(&mut asm, &dir, &mut lib);
    assert!(!b.report.ok);
    assert_eq!(b.report.missing, vec!["gone:4".to_owned()]);
    assert_eq!(b.state(4).unwrap().error, "file not found: gone.sforge");
    // the hidden one is built and placed but not drawn; the suppressed one is neither
    assert_eq!(b.report.placed, 2);
    assert!(b.state(2).unwrap().shape.is_some() && b.state(3).unwrap().shape.is_none());
    assert!(near(
        b.shape.as_ref().unwrap().properties().unwrap().volume,
        4000.0
    ));
    assert_eq!(b.members.len(), 1);
    assert!(
        b.report
            .message()
            .starts_with("1 component(s) missing - gone:4")
    );
}

#[test]
fn an_assembly_that_places_itself_is_cut_at_the_depth_limit() {
    let dir = scratch("cycle");
    let mut asm = Assembly::from_model(&Map::new());
    asm.occurrences = vec![occurrence(1, "loop.sforge", true, [0.0; 3])];
    let mut doc = Document::new(DocKind::Assembly);
    asm.write_into(&mut doc.model);
    sforge::write(&dir.join("loop.sforge"), &doc).unwrap();
    sf_kernel::init();
    let mut lib = Library::new();
    // asked for at too deep a level, the file says why it was refused
    let refused = lib.shape(&dir.join("loop.sforge"), 9).unwrap_err();
    assert_eq!(
        refused.0,
        "loop.sforge is nested more than 8 assemblies deep - check for a component that places itself"
    );
    // from the top it ends: the deepest level cannot place it, so each level above it holds nothing
    let b = build(&mut asm, &dir, &mut lib);
    assert!(b.shape.is_none());
    assert_eq!(b.report.placed, 0);
}

#[test]
fn an_assembly_placed_in_an_assembly_brings_its_parts_and_a_parts_list_counts_them_or_not() {
    let dir = scratch("nested");
    box_part(&dir, "plate.sforge", 20.0, 20.0, 10.0);
    let mut inner = assembly(
        vec![
            occurrence(1, "plate.sforge", true, [0.0; 3]),
            occurrence(2, "plate.sforge", true, [30.0, 0.0, 0.0]),
        ],
        vec![],
    );
    let mut doc = Document::new(DocKind::Assembly);
    inner.write_into(&mut doc.model);
    sforge::write(&dir.join("pair.sforge"), &doc).unwrap();
    let _ = &mut inner;
    let mut outer = assembly(
        vec![
            occurrence(1, "pair.sforge", true, [0.0; 3]),
            occurrence(2, "plate.sforge", true, [0.0, 50.0, 0.0]),
        ],
        vec![],
    );
    let mut lib = Library::new();
    let b = build(&mut outer, &dir, &mut lib);
    assert!(b.report.ok, "{:?}", b.report);
    assert!(near(
        b.shape.as_ref().unwrap().properties().unwrap().volume,
        3.0 * 4000.0
    ));
    // as one line each: the pair, and the plate
    let flat = rows_for(&outer, &dir, false);
    assert_eq!(flat.len(), 2);
    assert_eq!((flat[0].quantity, flat[1].quantity), (1, 1));
    // opened up: three plates, in two rows' worth of one: quantity 3
    let deep = rows_for(&outer, &dir, true);
    assert_eq!(deep.len(), 1);
    assert_eq!(deep[0].quantity, 3);
    assert_eq!(deep[0].occurrences.len(), 3);
    assert_eq!(deep[0].part_number, "plate");
    assert_eq!(deep[0].description, "A block");
    assert_eq!(deep[0].material, "Steel");
    assert_eq!(deep[0].item, 1);
    let _ = (scope_of(&Map::new()), Value::Null);
}

#[test]
fn a_constraint_that_cannot_be_kept_is_marked_and_the_part_is_left_where_it_was() {
    let dir = scratch("conflict");
    box_part(&dir, "plate.sforge", 20.0, 20.0, 10.0);
    box_part(&dir, "block.sforge", 10.0, 10.0, 10.0);
    let a = (1, plane([10.0, 10.0, 10.0], [0.0, 0.0, 1.0]));
    let b = (2, plane([5.0, 5.0, 0.0], [0.0, 0.0, -1.0]));
    let mut asm = assembly(
        vec![
            occurrence(1, "plate.sforge", true, [0.0; 3]),
            occurrence(2, "block.sforge", false, [2.0, 3.0, 12.0]),
        ],
        vec![mate(1, a.clone(), b.clone(), "2"), mate(2, a, b, "9")],
    );
    let mut lib = Library::new();
    let r = build(&mut asm, &dir, &mut lib);
    assert!(!r.report.ok);
    assert_eq!(
        r.constraint_errors.get(&1).map(String::as_str),
        Some("cannot be satisfied with the others")
    );
    assert_eq!(
        r.constraint_errors.get(&2).map(String::as_str),
        Some("cannot be satisfied with the others")
    );
    // one that mentions a component that is not there
    let mut asm = assembly(
        vec![occurrence(1, "plate.sforge", true, [0.0; 3])],
        vec![mate(
            1,
            (1, plane([0.0; 3], [0.0, 0.0, 1.0])),
            (7, plane([0.0; 3], [0.0, 0.0, 1.0])),
            "0",
        )],
    );
    let r = build(&mut asm, &dir, &mut lib);
    assert_eq!(
        r.constraint_errors.get(&1).map(String::as_str),
        Some("a component it uses is not here")
    );
    assert!(
        r.report.ok,
        "a constraint that does not apply is not a failure of the build"
    );
}
