#![allow(clippy::unwrap_used, clippy::expect_used)]
//! *Use as default* in the Measure window: a new document starts in the units chosen, and the
//! choice is kept in a file the next start reads. One test only: the default is the program's.

use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::units::{AngleUnit, LengthUnit, UnitSystem};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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

#[test]
fn use_as_default_gives_new_documents_the_units_and_keeps_them_in_a_file() {
    let dir = std::env::temp_dir().join(format!("sf-default-units-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("units.json");
    sf_gui::measureui::set_default_units_path(file.clone());
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(dir.clone()),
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
    h.state_mut().shell.run_command("Measure");
    h.run_steps(3);
    h.get_by_role_and_label(Role::ComboBox, "Units").click();
    h.run_steps(2);
    h.get_by_label("Inches").click();
    settle(&mut h, "inches", |a| {
        a.shell.docs[0].units == LengthUnit::Inch
    });
    h.get_by_role_and_label(Role::ComboBox, "Angles").click();
    h.run_steps(2);
    h.get_by_label("Gradians").click();
    settle(&mut h, "gradians", |a| {
        a.shell.docs[0].angle == AngleUnit::Gradian
    });
    h.get_by_role_and_label(Role::Button, "Use as default")
        .click();
    h.run_steps(3);
    let chosen = UnitSystem::new(LengthUnit::Inch, AngleUnit::Gradian);
    assert_eq!(sf_core::units::default_system(), chosen);
    // kept for the next start
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.contains("inch,gon"), "{text}");
    sf_core::units::set_default_system(UnitSystem::default());
    assert!(sf_gui::measureui::load_default_units());
    assert_eq!(sf_core::units::default_system(), chosen);
    // a document made now starts in them; one that was open keeps its own
    let r = call(&h, "part.new", json!({}));
    let new_id = r["result"]["doc"].as_str().unwrap().to_owned();
    let info = call(&h, "document.info", json!({"doc": new_id}));
    assert_eq!(info["result"]["units"], json!("inch,gon"), "{info}");
    sf_core::units::set_default_system(UnitSystem::default());
    let _ = std::fs::remove_dir_all(dir);
}
