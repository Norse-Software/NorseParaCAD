#![allow(clippy::unwrap_used, clippy::expect_used)]
//! `print.export` writes a 3MF package that our own reader takes back: one object per body with
//! its name, filament slot (base material and colour) and role, placed by its build item where
//! the recipe says. Positions and volumes are checked against the box and cylinder formulas.

mod common;

use common::{Rig, near};
use serde_json::json;
use sf_print::threemf;
use sf_sculpt::export::health;

fn setup(label: &str) -> Rig {
    let mut rig = Rig::new(label);
    rig.boxed(10.0, 20.0, 30.0);
    rig.add_cylinder("Peg", 4.0, 12.0, [40.0, 0.0, 0.0]);
    rig.ok("print.create", json!({}));
    let first = rig.ok("print.list", json!({}))["bodies"][0]["body"]
        .as_str()
        .unwrap()
        .to_owned();
    rig.ok("print.place", json!({"body": first, "at": [100, 100]}));
    rig.ok("print.place", json!({"body": "Peg", "at": [60, 70]}));
    // lying down: the axis (Z) turns to -Y
    rig.ok("print.orient", json!({"body": "Peg", "set": [90, 0, 0]}));
    rig.ok(
        "print.set_colour",
        json!({"body": "Peg", "slot": 2, "colour": "#D62828"}),
    );
    rig.ok("print.set_role", json!({"body": "Peg", "role": "support"}));
    rig
}

fn bounds(points: &[[f64; 3]]) -> ([f64; 3], [f64; 3]) {
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    for p in points {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (lo, hi)
}

#[test]
fn the_plate_is_written_as_objects_with_names_slots_colours_roles_and_places() {
    let mut rig = setup("export");
    let out = rig.full("print.export", json!({"path": "plate"}));
    let file = rig.dir.join("plate.3mf");
    assert_eq!(out["result"]["file"], json!(file.display().to_string()));
    let back = threemf::read(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(back.unit, "millimeter");
    assert_eq!(back.objects.len(), 2);
    assert_eq!(back.items.len(), 2);
    assert!(
        back.metadata
            .iter()
            .any(|(k, v)| k == "paracad:writer" && v.starts_with("Norse ParaCAD"))
    );
    // the box: slot 1 in its default colour, a model, at (100, 100) and resting on the plate
    let bx = &back.objects[0];
    // the faces share their corners: a box is 8 points and 12 triangles (a slicer wants one
    // closed mesh, not six loose faces)
    assert_eq!(bx.mesh.points.len(), 8);
    assert_eq!(bx.mesh.triangles.len(), 12);
    assert_eq!(bx.kind, "model");
    assert_eq!(bx.meta("paracad:role"), Some("model"));
    assert_eq!(bx.meta("paracad:filament_slot"), Some("1"));
    assert_eq!(back.material_of(bx).unwrap().1, "#D9D9D9");
    let item = back.items.iter().find(|i| i.objectid == bx.id).unwrap();
    let placed = back.placed_mesh(item).unwrap();
    let (lo, hi) = bounds(&placed.points);
    for (k, (want_lo, want_hi)) in [(95.0, 105.0), (90.0, 110.0), (0.0, 30.0)]
        .into_iter()
        .enumerate()
    {
        assert!(near(lo[k], want_lo, 1e-6), "{lo:?}");
        assert!(near(hi[k], want_hi, 1e-6), "{hi:?}");
    }
    // every corner of the box mesh is a corner of that box
    for p in &placed.points {
        assert!(
            (0..3).all(|k| near(p[k], lo[k], 1e-6) || near(p[k], hi[k], 1e-6)),
            "{p:?}"
        );
    }
    assert!(near(placed.signed_volume(), 6000.0, 1e-6));
    let h = health(&placed, 1e-9);
    assert!(h.watertight && h.outward, "{h:?}");
    // the peg: slot 2 in red, a support, lying along Y with its middle at (60, 70)
    let peg = back.objects.iter().find(|o| o.name == "Peg").unwrap();
    assert_eq!(peg.meta("paracad:role"), Some("support"));
    assert_eq!(peg.meta("paracad:filament_slot"), Some("2"));
    assert_eq!(peg.meta("paracad:colour"), Some("#D62828"));
    assert_eq!(
        back.material_of(peg).unwrap(),
        &("Filament 2".to_owned(), "#D62828".to_owned())
    );
    let item = back.items.iter().find(|i| i.objectid == peg.id).unwrap();
    let placed = back.placed_mesh(item).unwrap();
    let (lo, hi) = bounds(&placed.points);
    // 2 r = 8 across and high, 12 long; the tessellation can fall short of the round sides
    // by its chord height, but never past them
    assert!(near(lo[2], 0.0, 1e-9));
    assert!(
        near(lo[1], 64.0, 1e-6) && near(hi[1], 76.0, 1e-6),
        "{lo:?} {hi:?}"
    );
    assert!(hi[2] <= 8.0 + 1e-6 && hi[2] > 7.9, "{hi:?}");
    assert!(lo[0] >= 56.0 - 1e-6 && lo[0] < 56.1 && hi[0] <= 64.0 + 1e-6 && hi[0] > 63.9);
    let v = std::f64::consts::PI * 16.0 * 12.0;
    assert!(placed.signed_volume() < v && placed.signed_volume() > 0.98 * v);
    // the axis of the model (x = 40, y = 0) is where the transform takes it: across Y, near
    // x = 60, z = 4 (off by at most the chord height, as the lowest and outermost points of
    // the tessellation decide the place), and every point is 4 from it
    let axis = item.apply([40.0, 0.0, 0.0]);
    // the base (z = 0 as modelled) is at the back end, since Z turned to -Y
    assert!(near(axis[1], 76.0, 1e-6), "{axis:?}");
    assert!(
        near(axis[0], 60.0, 0.1) && near(axis[2], 4.0, 0.1),
        "{axis:?}"
    );
    for p in &placed.points {
        let r = ((p[0] - axis[0]).powi(2) + (p[2] - axis[2]).powi(2)).sqrt();
        assert!(near(r, 4.0, 1e-6), "{p:?}");
    }
    let h = health(&placed, 1e-9);
    assert!(h.watertight && h.outward, "{h:?}");
    // the slicer hints are there, with the slots
    assert!(
        back.files
            .iter()
            .any(|f| f == "Metadata/model_settings.config")
    );
    assert!(
        back.files
            .iter()
            .any(|f| f == "Metadata/Slic3r_PE_model.config")
    );
    let mut z = zip::ZipArchive::new(std::fs::File::open(&file).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(
        &mut z.by_name("Metadata/model_settings.config").unwrap(),
        &mut text,
    )
    .unwrap();
    assert!(
        text.contains(&format!("<object id=\"{}\">", peg.id)),
        "{text}"
    );
    // the object and its one part both say filament 2; the box says 1 twice
    assert_eq!(
        text.matches("<metadata key=\"extruder\" value=\"2\"/>")
            .count(),
        2,
        "{text}"
    );
    assert_eq!(
        text.matches("<metadata key=\"extruder\" value=\"1\"/>")
            .count(),
        2,
        "{text}"
    );
    assert_eq!(out["warnings"].as_array().unwrap().len(), 1);
}

fn member(file: &std::path::Path, name: &str) -> String {
    let mut z = zip::ZipArchive::new(std::fs::File::open(file).unwrap()).unwrap();
    let mut text = String::new();
    std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut text).unwrap();
    text
}

#[test]
fn the_slicer_project_files_name_the_presets_and_one_colour_per_slot_used() {
    let mut rig = setup("project");
    rig.ok("print.export", json!({"path": "plate.3mf"}));
    let file = rig.dir.join("plate.3mf");
    let back = threemf::read(&std::fs::read(&file).unwrap()).unwrap();
    let meta = |k: &str| {
        back.metadata
            .iter()
            .find(|(n, _)| n == k)
            .map(|(_, v)| v.clone())
    };
    // the slicer takes the project only with its own Application; who wrote it is kept
    assert_eq!(
        meta("Application").as_deref(),
        Some(sf_print::slicer_hints::PROJECT_APPLICATION)
    );
    assert!(
        meta("paracad:writer")
            .unwrap()
            .starts_with("Norse ParaCAD ")
    );
    // slots 1 and 2 are used (of the four the recipe has): two filaments, two colours
    assert_eq!(back.materials[0].1.len(), 2);
    let p: serde_json::Value =
        serde_json::from_str(&member(&file, "Metadata/project_settings.config")).unwrap();
    assert_eq!(p["filament_colour"], json!(["#D9D9D9", "#D62828"]));
    assert_eq!(
        p["filament_settings_id"],
        json!(["Bambu PLA Basic @BBL A1", "Bambu PLA Basic @BBL A1"])
    );
    assert_eq!(p["printer_settings_id"], json!("Bambu Lab A1 0.4 nozzle"));
    assert_eq!(p["print_settings_id"], json!("0.20mm Standard @BBL A1"));
    assert_eq!(p["printer_model"], json!("Bambu Lab A1"));
    assert_eq!(p["from"], json!("project"));
    // another printer by its preset names
    rig.ok(
        "print.export",
        json!({"path": "other.3mf", "slicer_profile": {
            "printer_model": "M", "printer_preset": "P", "process_preset": "Q", "filament_preset": "F"}}),
    );
    let p: serde_json::Value = serde_json::from_str(&member(
        &rig.dir.join("other.3mf"),
        "Metadata/project_settings.config",
    ))
    .unwrap();
    assert_eq!(p["printer_settings_id"], json!("P"));
    assert_eq!(p["filament_settings_id"], json!(["F", "F"]));
    let (code, _) = rig.err(
        "print.export",
        json!({"path": "bad.3mf", "slicer_profile": {
            "printer_model": "", "printer_preset": "P", "process_preset": "Q", "filament_preset": "F"}}),
    );
    assert_eq!(code, "invalid_input");
    assert!(!rig.dir.join("bad.3mf").exists());
    // without the hints: a plain core file that says Norse ParaCAD wrote it
    rig.ok(
        "print.export",
        json!({"path": "plain.3mf", "writer": "norse_paracad"}),
    );
    let back = threemf::read(&std::fs::read(rig.dir.join("plain.3mf")).unwrap()).unwrap();
    let app = back
        .metadata
        .iter()
        .find(|(n, _)| n == "Application")
        .unwrap()
        .1
        .clone();
    assert!(app.starts_with("Norse ParaCAD "), "{app}");
}

#[test]
fn the_file_is_not_replaced_without_overwrite_nor_written_outside_the_project() {
    let mut rig = setup("files");
    rig.ok("print.export", json!({"path": "p.3mf"}));
    let (code, _) = rig.err("print.export", json!({"path": "p.3mf"}));
    assert_eq!(code, "file_exists");
    // without the hints the package has only the core parts
    rig.ok(
        "print.export",
        json!({"path": "p.3mf", "overwrite": true, "writer": "norse_paracad"}),
    );
    let back = threemf::read(&std::fs::read(rig.dir.join("p.3mf")).unwrap()).unwrap();
    let mut files = back.files.clone();
    files.sort();
    assert_eq!(
        files,
        vec!["3D/3dmodel.model", "[Content_Types].xml", "_rels/.rels"]
    );
    let (code, _) = rig.err("print.export", json!({"path": "../outside.3mf"}));
    assert_eq!(code, "outside_project");
    // a body left off the plate is left out of the file
    rig.ok("print.place", json!({"body": "Peg", "include": false}));
    rig.ok("print.export", json!({"path": "one.3mf"}));
    let back = threemf::read(&std::fs::read(rig.dir.join("one.3mf")).unwrap()).unwrap();
    assert_eq!(back.objects.len(), 1);
    assert!(back.objects.iter().all(|o| o.name != "Peg"));
}

#[test]
fn a_part_without_a_recipe_exports_its_bodies_in_a_row_in_slot_one() {
    let mut rig = Rig::new("plain");
    rig.boxed(10.0, 10.0, 10.0);
    rig.add_box("B", 20.0, 10.0, 5.0, [100.0, 100.0, 100.0]);
    rig.ok("print.export", json!({"path": "row"}));
    let back = threemf::read(&std::fs::read(rig.dir.join("row.3mf")).unwrap()).unwrap();
    assert_eq!(back.objects.len(), 2);
    // the row: 10 + 10 + 20 = 40 wide around x = 128, so from 108 to 148
    let a = back.placed_mesh(&back.items[0]).unwrap();
    let b = back.placed_mesh(&back.items[1]).unwrap();
    let (alo, ahi) = bounds(&a.points);
    let (blo, bhi) = bounds(&b.points);
    assert!(near(alo[0], 108.0, 1e-6) && near(ahi[0], 118.0, 1e-6));
    assert!(near(blo[0], 128.0, 1e-6) && near(bhi[0], 148.0, 1e-6));
    assert!(near(blo[2], 0.0, 1e-9) && near(bhi[2], 5.0, 1e-6));
    assert!(near(blo[1], 123.0, 1e-6) && near(bhi[1], 133.0, 1e-6));
    for o in &back.objects {
        assert_eq!(o.meta("paracad:filament_slot"), Some("1"));
    }
    // and no recipe was made by exporting
    assert_eq!(rig.ok("print.get", json!({}))["exists"], json!(false));
}

#[test]
fn the_writer_is_chosen_per_document_and_remembered_and_can_be_overridden_per_export() {
    let mut rig = setup("writer");
    let app = |rig: &Rig, name: &str| {
        let back = threemf::read(&std::fs::read(rig.dir.join(name)).unwrap()).unwrap();
        let a = back
            .metadata
            .iter()
            .find(|(k, _)| k == "Application")
            .unwrap()
            .1
            .clone();
        (a, back.files.len())
    };
    // out of the box: the slicer's name and its project files (3 core parts + 3)
    assert_eq!(
        rig.ok("print.get", json!({}))["writer"],
        json!("bambu_studio")
    );
    rig.ok("print.export", json!({"path": "a.3mf"}));
    let (a, n) = app(&rig, "a.3mf");
    assert_eq!(a, sf_print::slicer_hints::PROJECT_APPLICATION);
    assert_eq!(n, 6);
    // the document's choice: Norse ParaCAD, a plain core file
    let g = rig.ok("print.set_options", json!({"writer": "norse_paracad"}));
    assert_eq!(g["writer"], json!("norse_paracad"));
    let out = rig.full("print.export", json!({"path": "b.3mf"}));
    assert_eq!(out["result"]["writer"], json!("norse_paracad"));
    assert_eq!(out["warnings"], json!([]));
    let (a, n) = app(&rig, "b.3mf");
    assert!(a.starts_with("Norse ParaCAD "), "{a}");
    assert_eq!(n, 3);
    // one export the other way does not change the document's choice
    rig.ok(
        "print.export",
        json!({"path": "c.3mf", "writer": "bambu_studio"}),
    );
    assert_eq!(
        app(&rig, "c.3mf").0,
        sf_print::slicer_hints::PROJECT_APPLICATION
    );
    assert_eq!(
        rig.ok("print.get", json!({}))["writer"],
        json!("norse_paracad")
    );
    // undo takes the choice back; bad values are refused
    rig.s.undo().unwrap();
    assert_eq!(
        rig.ok("print.get", json!({}))["writer"],
        json!("bambu_studio")
    );
    assert_eq!(
        rig.err("print.set_options", json!({"writer": "someone"})).0,
        "invalid_input"
    );
    assert_eq!(rig.err("print.set_options", json!({})).0, "invalid_input");
    // saved and opened again, it is remembered
    rig.ok("print.set_options", json!({"writer": "norse_paracad"}));
    rig.ok("document.save", json!({"path": "w.sforge"}));
    let mut other = Rig::new("writer2");
    other.s.project_dir = Some(rig.dir.clone());
    other.ok("document.open", json!({"path": "w.sforge"}));
    assert_eq!(
        other.ok("print.get", json!({}))["writer"],
        json!("norse_paracad")
    );
    // a recipe from before the choice existed reads as the default
    let mut v = other.s.document_mut(None).unwrap().extra["print.json"].clone();
    v.as_object_mut().unwrap().remove("writer");
    other
        .s
        .document_mut(None)
        .unwrap()
        .extra
        .insert("print.json".to_owned(), v);
    assert_eq!(
        other.ok("print.get", json!({}))["writer"],
        json!("bambu_studio")
    );
}
