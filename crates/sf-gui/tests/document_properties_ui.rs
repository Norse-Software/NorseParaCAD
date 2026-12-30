#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Document Properties window with the pointer (File > Document > Document Properties).
//! The part is a box width x 30 x 20 of density 7.85 g/cm³; masses are worked out here:
//! 40 * 30 * 20 = 24000 mm³ = 24 cm³, 24 * 7.85 = 188.4 g = 0.1884 kg.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-docprops-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0, 950.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    // a row that came or went makes the window taller or lower, and it moves: the next click is
    // made when it has come to rest
    h.run_steps(5);
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{r}");
    r
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(2);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

/// Press a button of the File tab (Document Properties is in its Document group).
fn file_button(h: &mut Harness<'static, App>, label: &str) {
    let tab = sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "File")
        .unwrap();
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    press(h, label);
}

fn shown(h: &Harness<'static, App>, name: &str) -> String {
    h.state()
        .shell
        .props_ui
        .row(name)
        .map(|r| r.shown.clone())
        .unwrap_or_default()
}

fn block(h: &mut Harness<'static, App>) {
    call(h, "param.set", json!({"name": "width", "expression": 40}));
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": 30, "c": 20}),
    );
    call(
        h,
        "part.set_material",
        json!({"material": "Test steel", "density": 7.85}),
    );
    settle(h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
}

#[test]
fn properties_are_typed_worked_out_added_and_removed_in_their_window() {
    let (mut h, _) = window();
    block(&mut h);
    file_button(&mut h, "Document Properties");
    settle(&mut h, "the list", |a| a.shell.props_ui.loaded);
    h.run_steps(3);
    // the mass of the model, never typed
    assert_eq!(shown(&h, "Mass"), "0.1884 kg");
    assert_eq!(shown(&h, "Material"), "Test steel");

    // a standard text and a computed cost, then Apply
    type_in(&mut h, "PartNumber value", "BR-7");
    type_in(&mut h, "Cost unit", "EUR");
    type_in(&mut h, "Cost expression", "Mass * 4");
    press(&mut h, "Apply");
    // 0.1884 x 4 = 0.7536
    settle(&mut h, "the cost", |a| {
        a.shell
            .props_ui
            .row("Cost")
            .is_some_and(|r| r.shown == "0.7536 EUR")
    });
    assert_eq!(shown(&h, "PartNumber"), "BR-7");

    // a new number property in grams from the mass
    type_in(&mut h, "New property name", "Grams");
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "New property type")
        .click();
    h.run_steps(3);
    h.get_by_label("Type Number").click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.props_ui.new_type,
        Some(sf_core::properties::PropertyType::Number)
    );
    type_in(&mut h, "New property unit", "g");
    type_in(&mut h, "New property expression", "Mass");
    press(&mut h, "Add property");
    settle(&mut h, "the grams", |a| {
        a.shell
            .props_ui
            .row("Grams")
            .is_some_and(|r| r.shown == "188.4 g")
    });

    // a wrong name: the window says why
    type_in(&mut h, "New property name", "9lives");
    press(&mut h, "Add property");
    settle(&mut h, "the refusal", |a| a.shell.props_ui.error.is_some());
    assert!(
        h.state()
            .shell
            .props_ui
            .error
            .as_deref()
            .unwrap()
            .contains("not a valid property name")
    );

    // a parameter change reaches the properties: width 50 gives 30000 mm³ x 7.85 = 235.5 g
    call(&h, "param.set", json!({"name": "width", "expression": 50}));
    let l = call(&h, "part.property_get", json!({"key": "Grams"}));
    assert_eq!(l["result"]["property"]["value"], json!("235.5 g"));

    // remove one with its cross
    press(&mut h, "Remove Grams");
    settle(&mut h, "the removal", |a| {
        a.shell.props_ui.loaded && a.shell.props_ui.row("Grams").is_none()
    });
    let l = call(&h, "part.property_list", json!({}));
    let rows = l["result"]["properties"].as_array().unwrap();
    assert!(rows.iter().all(|p| p["key"] != "Grams"));
    assert_eq!(
        rows.iter().find(|p| p["key"] == "PartNumber").unwrap()["value"],
        json!("BR-7")
    );
    let cost = rows.iter().find(|p| p["key"] == "Cost").unwrap();
    assert_eq!(cost["expression"], json!("Mass * 4"));
    // width 50: 0.2355 kg x 4 = 0.942
    assert_eq!(cost["value"], json!("0.942 EUR"));

    // a typed value in OK closes the window and is kept
    type_in(&mut h, "Revision value", "C");
    press(&mut h, "OK");
    settle(&mut h, "the window to close", |a| !a.shell.props_ui.open);
    let r = call(&h, "part.property_get", json!({"key": "Revision"}));
    assert_eq!(r["result"]["property"]["value"], json!("C"));
}

/// Real-window run, 22 Dec 2026: the description of an example part made the window wider than the
/// view, with the names cut off at the left and OK at the right.
#[test]
fn a_long_text_goes_on_over_more_lines_and_the_window_stays_inside_the_view() {
    for size in [egui::vec2(1600.0, 900.0), egui::vec2(1280.0, 720.0)] {
        let (mut h, _) = window();
        h.set_size(size);
        h.run_steps(4);
        block(&mut h);
        let long = "Round flange, 80 mm across, 8 thick, 20 mm bore and six 6 mm bolt holes on a \
                    56 mm circle: a circular pattern of one hole, made to be read in full here.";
        call(
            &h,
            "part.property_set",
            json!({"key": "Description", "type": "text", "value": long}),
        );
        file_button(&mut h, "Document Properties");
        settle(&mut h, "the list", |a| a.shell.props_ui.loaded);
        h.run_steps(8);
        let view = h.state().shell.dialog_room().0;
        let win = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new("document_properties")))
            .expect("the window");
        assert!(
            win.left() >= view.left() - 1.0 && win.right() <= view.right() + 1.0,
            "{size:?}: the window {win:?} in the view {view:?}"
        );
        for (role, label) in [
            (egui::accesskit::Role::Button, "OK"),
            (egui::accesskit::Role::Button, "Cancel"),
            (egui::accesskit::Role::TextInput, "Description value"),
        ] {
            let r = h.get_by_role_and_label(role, label).rect();
            assert!(view.contains_rect(r), "{size:?}: {label} {r:?} in {view:?}");
        }
        // the field keeps the width it is meant to have, and the text is all there
        let f = h
            .get_by_role_and_label(egui::accesskit::Role::TextInput, "Description value")
            .rect();
        assert!(f.width() > 100.0, "{size:?}: {f:?}");
        let s = h.get_by_label(&format!("Description shows {long}")).rect();
        assert!(s.width() <= 241.0 && s.height() > 30.0, "{size:?}: {s:?}");
        press(&mut h, "OK");
        settle(&mut h, "the window to close", |a| !a.shell.props_ui.open);
    }
}
