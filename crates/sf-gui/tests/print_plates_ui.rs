#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Several plates in the Print tab with real pointer events: a plate is added with the `+` tab,
//! a body is put on it with the drop-down, the tabs switch what the 3D view draws (the bodies of
//! that plate and the bed with its number), an empty plate is removed with its small x, and the
//! export buttons write the shown plate or one file per plate. What the files hold is read back
//! with the 3MF reader.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::printbed;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let v = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v["result"].clone()
}

/// The body names drawn in the 3D view (not the bed, not the supports).
fn drawn(h: &Harness<'static, App>) -> Vec<String> {
    let mut n: Vec<String> = h.state().shell.docs[0]
        .bodies
        .iter()
        .filter(|b| b.id < 0x7000_0000)
        .map(|b| b.name.clone())
        .collect();
    n.sort();
    n
}

fn bed_number(h: &Harness<'static, App>) -> Option<u32> {
    h.state().shell.docs[0]
        .plate
        .view
        .as_ref()
        .and_then(|v| v.bed.as_ref())
        .map(|b| b.number)
}

fn plates(h: &Harness<'static, App>) -> Vec<u32> {
    h.state()
        .shell
        .print_plates()
        .iter()
        .map(|p| p.number)
        .collect()
}

fn plate_of(h: &Harness<'static, App>, body: &str) -> u64 {
    let st = h.state().shell.print.state.clone().unwrap();
    st["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["body"] == json!(body))
        .unwrap()["plate"]
        .as_u64()
        .unwrap()
}

fn names_in(path: &std::path::Path) -> Vec<String> {
    let m = sf_print::threemf::read(&std::fs::read(path).unwrap()).unwrap();
    let mut n: Vec<String> = m.objects.iter().map(|o| o.name.clone()).collect();
    n.sort();
    n
}

#[test]
fn plates_are_added_filled_switched_removed_and_exported_with_the_mouse() {
    let project = std::env::temp_dir().join(format!("sf-print-plates-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.show_print = true;
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    // three bodies, placed apart on plate 1
    for (name, a, at) in [
        ("Alpha", 10.0, 40.0),
        ("Beta", 20.0, 100.0),
        ("Gamma", 30.0, 160.0),
    ] {
        call(
            &h,
            "feature.add_primitive",
            json!({"kind": "box", "a": a, "b": 20, "c": 10, "operation": "new", "body_name": name,
                   "origin": [at, 0, 0]}),
        );
    }
    settle(&mut h, "the bodies", |a| a.shell.docs[0].bodies.len() == 3);
    for (name, x) in [("Alpha", 40), ("Beta", 100), ("Gamma", 160)] {
        call(&h, "print.place", json!({"body": name, "at": [x, 100]}));
    }
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    settle(&mut h, "the bed and the strip", |a| {
        a.shell.print.state.is_some() && a.shell.docs[0].bed_shown()
    });
    h.run_steps(5);

    // one plate: its tab and the + are there, no x, and the bed says 1
    assert_eq!(plates(&h), vec![1]);
    assert_eq!(bed_number(&h), Some(1));
    assert_eq!(drawn(&h), ["Alpha", "Beta", "Gamma"]);
    h.get_by_label("Show plate 1");
    assert!(h.query_by_label("Remove plate 1").is_none());

    // + adds plate 2 and shows it (empty: the bed 2 and no bodies)
    h.get_by_label("Add plate").click();
    settle(&mut h, "plate 2", |a| a.shell.print_plates().len() == 2);
    settle(&mut h, "plate 2 drawn", |a| {
        a.shell.print_active_plate() == 2
            && a.shell.docs[0].bodies.iter().all(|b| b.id >= 0x7000_0000)
    });
    h.run_steps(5);
    assert_eq!(bed_number(&h), Some(2));
    assert!(drawn(&h).is_empty());
    h.get_by_label("Remove plate 2");

    // go back to plate 1 and put Alpha on plate 2 with the drop-down
    h.get_by_label("Show plate 1").click();
    settle(&mut h, "plate 1 drawn", |a| {
        drawn_names(a) == ["Alpha", "Beta", "Gamma"]
    });
    h.run_steps(3);
    assert_eq!(bed_number(&h), Some(1));
    // the drop-down is about Alpha (the first body)
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Body plate")
        .click();
    h.run_steps(3);
    h.get_by_label("Plate 2").click();
    settle(&mut h, "Alpha on plate 2", |a| {
        a.shell.print.state.as_ref().is_some_and(|s| {
            s["bodies"][0]["body"] == json!("Alpha") && s["bodies"][0]["plate"] == json!(2)
        })
    });
    settle(&mut h, "plate 1 without Alpha", |a| {
        drawn_names(a) == ["Beta", "Gamma"]
    });
    assert_eq!(plate_of(&h, "Alpha"), 2);
    assert_eq!(plate_of(&h, "Beta"), 1);
    // the document says the same
    let l = call(&h, "print.plate_list", json!({}));
    assert_eq!(l["plates"][1]["bodies"], json!(["Alpha"]));
    // plate 2 now has a body: no x on its tab
    h.run_steps(3);
    assert!(h.query_by_label("Remove plate 2").is_none());

    // the tab of plate 2 shows Alpha alone, on bed 2; plate 1 the other two on bed 1
    h.get_by_label("Show plate 2").click();
    settle(&mut h, "plate 2 shown", |a| drawn_names(a) == ["Alpha"]);
    h.run_steps(3);
    assert_eq!(bed_number(&h), Some(2));
    h.get_by_label("Show plate 1").click();
    settle(&mut h, "plate 1 shown", |a| {
        drawn_names(a) == ["Beta", "Gamma"]
    });
    h.run_steps(3);
    assert_eq!(bed_number(&h), Some(1));

    // a third plate, empty, is removed with its x; plate 2 has no x
    h.get_by_label("Add plate").click();
    settle(&mut h, "plate 3", |a| a.shell.print_plates().len() == 3);
    settle(&mut h, "plate 3 shown", |a| {
        a.shell.print_active_plate() == 3
    });
    h.run_steps(5);
    assert_eq!(bed_number(&h), Some(3));
    h.get_by_label("Remove plate 3").click();
    settle(&mut h, "plate 3 gone", |a| {
        a.shell.print_plates().len() == 2
    });
    settle(&mut h, "back on a plate that exists", |a| {
        a.shell.print_active_plate() == 1 && a.shell.docs[0].plate.view.is_some()
    });
    h.run_steps(5);
    assert_eq!(plates(&h), vec![1, 2]);
    assert!(h.query_by_label("Remove plate 3").is_none());
    assert_eq!(call(&h, "print.plate_list", json!({}))["count"], json!(2));

    // Export 3MF (the ribbon) writes the plate that is shown (1: Beta and Gamma)
    h.get_by_label("Show plate 1").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Export 3MF")
        .click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::ExportPrint)
    );
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportPrint, project.join("one.3mf"));
    settle(&mut h, "the file", |_| project.join("one.3mf").exists());
    assert_eq!(names_in(&project.join("one.3mf")), ["Beta", "Gamma"]);

    // and with plate 2 shown it writes plate 2 (Alpha)
    h.get_by_label("Show plate 2").click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Export 3MF")
        .click();
    h.run_steps(3);
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportPrint, project.join("two.3mf"));
    settle(&mut h, "the file", |_| project.join("two.3mf").exists());
    assert_eq!(names_in(&project.join("two.3mf")), ["Alpha"]);
    h.get_by_label("Show plate 1").click();
    h.run_steps(3);

    // Export all plates: one file for each, named -plate1 and -plate2
    h.get_by_label("Export all plates").click();
    h.run_steps(3);
    assert!(h.state().shell.print.plates.export_all);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::ExportPrint)
    );
    h.state_mut().shell.picking = None;
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportPrint, project.join("job.3mf"));
    settle(&mut h, "both files", |_| {
        project.join("job-plate1.3mf").exists() && project.join("job-plate2.3mf").exists()
    });
    assert_eq!(names_in(&project.join("job-plate1.3mf")), ["Beta", "Gamma"]);
    assert_eq!(names_in(&project.join("job-plate2.3mf")), ["Alpha"]);
    assert!(!project.join("job.3mf").exists());
    assert!(!h.state().shell.print.plates.export_all);
    // the plate 2 file has Alpha at the place it was given: 10 wide at x = 40, 20 deep at y = 100
    let m =
        sf_print::threemf::read(&std::fs::read(project.join("job-plate2.3mf")).unwrap()).unwrap();
    let item = &m.items[0];
    let mesh = m.placed_mesh(item).unwrap();
    let (lo, hi) = mesh.bounding_box().unwrap();
    assert!(
        (lo[0] - 35.0).abs() < 1e-6 && (hi[0] - 45.0).abs() < 1e-6,
        "{lo:?} {hi:?}"
    );
    assert!((lo[1] - 90.0).abs() < 1e-6 && (hi[1] - 110.0).abs() < 1e-6);
    let _ = printbed::BED_BODY;
}

fn drawn_names(a: &App) -> Vec<String> {
    let mut n: Vec<String> = a.shell.docs[0]
        .bodies
        .iter()
        .filter(|b| b.id < 0x7000_0000)
        .map(|b| b.name.clone())
        .collect();
    n.sort();
    n
}
