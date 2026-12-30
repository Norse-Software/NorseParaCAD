#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Materials window with the mouse: a library material makes the part (mass from density), an
//! own material is typed, kept on disk, used, painted as a look and deleted. A block 40 x 30 x 20
//! is 24 cm3, so 2700 kg/m3 weighs 24 x 2.7 = 64.8 g.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// The tests share one library file, so they take turns, each on an empty file.
fn lock() -> MutexGuard<'static, ()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    let g = L
        .get_or_init(|| Mutex::new(()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let file = std::env::temp_dir().join(format!("sf-w3mat-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    sf_part::commands::materials::use_library_file(Some(file));
    g
}

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-w3mat-proj-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn mass(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["mass_g"]
        .as_f64()
        .unwrap()
}

fn button(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_label(label).click();
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

fn open_library(h: &mut Harness<'static, App>) {
    button(h, "Material");
    button(h, "Open the Materials window");
    assert!(h.state().shell.materials_open);
}

#[test]
fn a_library_material_chosen_in_the_window_makes_the_part_and_gives_the_mass() {
    let _g = lock();
    let mut h = window();
    assert!((mass(&h) - 24.0).abs() < 1e-9);
    open_library(&mut h);
    // the search narrows the list, a click shows the properties
    type_in(&mut h, "Search the material library", "alu");
    h.get_by_label("Aluminium 6061 2700 kg/m3").click();
    h.run_steps(3);
    h.get_by_label("68.9 GPa");
    button(&mut h, "Make the part of this material");
    settle(&mut h, "the material", |a| {
        a.shell.docs[0].material == "Aluminium 6061"
    });
    assert!((mass(&h) - 24.0 * 2.7).abs() < 1e-9);
}

#[test]
fn an_own_material_is_typed_kept_used_painted_and_deleted() {
    let _g = lock();
    let mut h = window();
    open_library(&mut h);
    // Keep waits for a density: the reason is told, nothing is written
    type_in(&mut h, "Material Name", "Test alloy");
    button(&mut h, "Keep the own material");
    assert!(h.state().shell.materials.as_ref().unwrap().note_is_error);
    assert!(!sf_part::commands::materials::library_path().exists());
    type_in(&mut h, "Material Density (kg/m3)", "2700");
    // the colour field starts with the default: select it all, then type over it
    h.get_by_label("Material Colour").click();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Material Colour").type_text("#336699");
    h.run_steps(2);
    // the pattern from the list
    h.get_by_label("Material pattern").click();
    h.run_steps(2);
    h.get_by_label("brushed").click();
    h.run_steps(2);
    button(&mut h, "Keep the own material");
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(sf_part::commands::materials::library_path()).unwrap(),
    )
    .unwrap();
    assert_eq!(file["materials"][0]["name"], "Test alloy");
    assert_eq!(file["materials"][0]["density_kg_m3"], 2700.0);
    assert_eq!(file["materials"][0]["pattern"], "brushed");
    // it is in the list; make the part of it: 24 cm3 x 2.7 g/cm3
    h.get_by_label("Test alloy 2700 kg/m3").click();
    h.run_steps(3);
    button(&mut h, "Make the part of this material");
    settle(&mut h, "the material", |a| {
        a.shell.docs[0].material == "Test alloy"
    });
    assert!((mass(&h) - 64.8).abs() < 1e-9);
    // paint the look of another material on the whole part: the part is drawn in that colour
    // (#adb4bb, anodised aluminium), it is still made of the own material and the mass stays
    h.get_by_label("Aluminium 6061 2700 kg/m3").click();
    h.run_steps(3);
    button(&mut h, "Paint the look of this material");
    settle(&mut h, "the look", |a| {
        a.shell.docs[0].bodies[0]
            .surface
            .as_ref()
            .is_some_and(|s| s.colour == Some([0xad, 0xb4, 0xbb]))
    });
    assert_eq!(h.state().shell.docs[0].material, "Test alloy");
    assert!((mass(&h) - 64.8).abs() < 1e-9);
    h.get_by_label("Test alloy 2700 kg/m3").click();
    h.run_steps(3);
    // delete it: gone from the file and the list, the part keeps its density
    button(&mut h, "Delete the own material");
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(sf_part::commands::materials::library_path()).unwrap(),
    )
    .unwrap();
    assert_eq!(file["materials"], json!([]));
    assert!(h.query_by_label("Test alloy 2700 kg/m3").is_none());
    assert!((mass(&h) - 64.8).abs() < 1e-9);
}

#[test]
fn start_from_a_library_material_fills_the_form_and_paint_needs_a_part() {
    let _g = lock();
    let mut h = window();
    open_library(&mut h);
    h.get_by_label("Steel, Mild 7850 kg/m3").click();
    h.run_steps(3);
    button(&mut h, "Start an own material from this one");
    let d = &h.state().shell.materials.as_ref().unwrap().draft;
    assert_eq!(
        (d.density.as_str(), d.youngs.as_str(), d.name.as_str()),
        ("7850", "210", "Steel, Mild (own)")
    );
    // a library material cannot be deleted: the button is grey
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Delete the own material")
            .accesskit_node()
            .is_disabled()
    );
}
