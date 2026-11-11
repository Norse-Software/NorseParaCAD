#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Parameters section with the pointer: a parameter with a list of values (Multi-value...), a
//! shared parameter file (Link...), a spreadsheet saved as CSV (Import CSV...), reading them again
//! (Refresh links) and the custom document properties (Properties...). The part is a box
//! 20 x 10 x thickness; volumes are worked out here.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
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

fn window() -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-paramx-ui-{}-{n}", std::process::id()));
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
    shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    (h, project)
}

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

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap_or(0.0)
}

fn volume_is(h: &mut Harness<'static, App>, want: f64) -> f64 {
    let t = Instant::now();
    while (volume(h) - want).abs() > 1e-6 && t.elapsed() < Duration::from_secs(15) {
        h.run_steps(2);
    }
    volume(h)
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

fn slab(h: &mut Harness<'static, App>) {
    let r = call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 10, "c": "thickness"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
}

fn param<'a>(h: &'a Harness<'static, App>, name: &str) -> Option<&'a sf_bridge::Param> {
    h.state().shell.docs[0]
        .params
        .iter()
        .find(|p| p.name == name)
}

#[test]
fn a_multi_value_parameter_is_made_in_its_window_and_a_value_is_chosen_in_the_table() {
    let (mut h, _) = window();
    press(&mut h, "Multi-value");
    // too few values: the command says so in the window and nothing is made
    type_in(&mut h, "Parameter name", "thickness");
    type_in(&mut h, "Value 1", "1");
    type_in(&mut h, "Value 2", "");
    press(&mut h, "OK");
    settle(&mut h, "the answer", |a| a.shell.param_win.error.is_some());
    h.run_steps(3);
    assert!(
        h.state()
            .shell
            .param_win
            .error
            .as_deref()
            .unwrap()
            .contains("empty"),
        "{:?}",
        h.state().shell.param_win.error
    );
    assert!(param(&h, "thickness").is_none());
    type_in(&mut h, "Value 2", "1.5");
    press(&mut h, "Add value");
    type_in(&mut h, "Value 3", "2");
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Value in use")
        .click();
    h.run_steps(3);
    h.get_all_by_label("Value 2").last().unwrap().click();
    h.run_steps(3);
    press(&mut h, "OK");
    settle(&mut h, "the parameter", |a| {
        a.shell.docs[0]
            .params
            .iter()
            .any(|p| p.name == "thickness" && p.values.len() == 3 && p.value == 1.5)
    });
    h.run_steps(3);
    assert!(
        h.state().shell.param_win.kind.is_none(),
        "the window closed"
    );
    slab(&mut h);
    assert!((volume(&h) - 20.0 * 10.0 * 1.5).abs() < 1e-6);
    // the table shows a list to choose from; choosing 2 rebuilds the part
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "thickness value")
        .click();
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "2")
        .last()
        .unwrap()
        .click();
    h.run_steps(3);
    assert!((volume_is(&mut h, 400.0) - 400.0).abs() < 1e-6);
    settle(&mut h, "the choice in the table", |a| {
        a.shell.docs[0]
            .params
            .iter()
            .any(|p| p.name == "thickness" && p.selected == 2)
    });
    // one undo takes the choice back
    call(&h, "session.undo", json!({}));
    assert!((volume_is(&mut h, 300.0) - 300.0).abs() < 1e-6);
}

#[test]
fn parameters_are_linked_to_a_shared_file_read_only_and_follow_it_when_read_again() {
    let (mut h, dir) = window();
    call(
        &h,
        "param.set",
        json!({"name": "thickness", "expression": 2}),
    );
    let saved = call(&h, "param.save_shared", json!({"path": "shared"}));
    assert_eq!(saved["ok"], json!(true), "{saved}");
    call(&h, "param.remove", json!({"name": "thickness"}));
    h.run_steps(3);
    assert!(param(&h, "thickness").is_none());
    press(&mut h, "Link");
    // a file that is not there is explained
    type_in(&mut h, "Parameter file", "nothing.sfparams");
    press(&mut h, "OK");
    settle(&mut h, "the answer", |a| a.shell.param_win.error.is_some());
    h.run_steps(3);
    assert!(
        h.state()
            .shell
            .param_win
            .error
            .as_deref()
            .unwrap()
            .contains("could not read"),
        "{:?}",
        h.state().shell.param_win.error
    );
    type_in(&mut h, "Parameter file", "shared.sfparams");
    press(&mut h, "OK");
    settle(&mut h, "the link", |a| {
        a.shell.docs[0].params.iter().any(|p| p.link.is_some())
    });
    h.run_steps(3);
    let p = param(&h, "thickness").unwrap();
    assert_eq!(p.link.as_ref().unwrap().0, "shared.sfparams");
    slab(&mut h);
    assert!((volume(&h) - 400.0).abs() < 1e-6);
    // a linked parameter cannot be edited in the table
    assert!(
        h.get_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "thickness expression (linked)"
        )
        .accesskit_node()
        .is_disabled()
    );
    // the file changes; Refresh links reads it again and the part follows
    std::fs::write(
        dir.join("shared.sfparams"),
        sf_core::paramlink::shared_json(&[sf_core::paramlink::SourceParam {
            name: "thickness".into(),
            expression: "3".into(),
            unit: "mm".into(),
            comment: String::new(),
        }]),
    )
    .unwrap();
    press(&mut h, "Refresh links");
    assert!((volume_is(&mut h, 600.0) - 600.0).abs() < 1e-6);
    // the right-click menu cuts the link
    call(&h, "param.unlink", json!({"name": "thickness"}));
    settle(&mut h, "the unlinked parameter", |a| {
        a.shell.docs[0]
            .params
            .iter()
            .any(|p| p.name == "thickness" && p.link.is_none())
    });
}

#[test]
fn a_spreadsheet_is_imported_in_its_window_a_bad_row_is_explained_and_the_part_follows_the_file() {
    let (mut h, dir) = window();
    std::fs::write(
        dir.join("sizes.csv"),
        "name,value,unit,comment\nthickness,2,mm,sheet\n3d,1,mm,\n",
    )
    .unwrap();
    press(&mut h, "Import CSV");
    type_in(&mut h, "CSV file", "sizes.csv");
    press(&mut h, "OK");
    settle(&mut h, "the answer", |a| a.shell.param_win.error.is_some());
    h.run_steps(3);
    let e = h.state().shell.param_win.error.clone().unwrap();
    assert!(
        e.contains("row 3") && e.contains("`3d` is not a valid parameter name"),
        "{e}"
    );
    assert!(param(&h, "thickness").is_none());
    // the spreadsheet is corrected
    std::fs::write(
        dir.join("sizes.csv"),
        "name,value,unit,comment\nthickness,2,mm,sheet\nwidth,thickness * 10,mm,\n",
    )
    .unwrap();
    press(&mut h, "OK");
    settle(&mut h, "the import", |a| {
        a.shell.docs[0].params.len() == 2 && a.shell.param_win.kind.is_none()
    });
    h.run_steps(3);
    let w = param(&h, "width").unwrap();
    assert_eq!(w.value, 20.0);
    assert_eq!(w.link.as_ref().unwrap().1, "width");
    slab(&mut h);
    assert!((volume(&h) - 400.0).abs() < 1e-6);
    std::fs::write(
        dir.join("sizes.csv"),
        "name,value,unit,comment\nthickness,5,mm,sheet\nwidth,thickness * 10,mm,\n",
    )
    .unwrap();
    press(&mut h, "Refresh links");
    assert!((volume_is(&mut h, 1000.0) - 1000.0).abs() < 1e-6);
}

#[test]
fn document_properties_are_set_listed_and_removed_in_their_window() {
    let (mut h, _) = window();
    press(&mut h, "Properties");
    type_in(&mut h, "Property name", "9lives");
    type_in(&mut h, "Property value", "x");
    press(&mut h, "Set");
    settle(&mut h, "the answer", |a| a.shell.param_win.error.is_some());
    h.run_steps(3);
    assert!(
        h.state()
            .shell
            .param_win
            .error
            .as_deref()
            .unwrap()
            .contains("not a valid property name")
    );
    type_in(&mut h, "Property name", "Supplier");
    type_in(&mut h, "Property value", "Acme AS");
    press(&mut h, "Set");
    settle(&mut h, "the property", |a| {
        a.shell
            .param_win
            .properties
            .iter()
            .any(|(k, v)| k == "Supplier" && v == "Acme AS")
    });
    h.run_steps(3);
    let l = call(&h, "part.property_list", json!({}));
    let rows = l["result"]["properties"].as_array().unwrap();
    assert_eq!(
        rows.iter().find(|p| p["key"] == "Supplier").unwrap()["value"],
        json!("Acme AS")
    );
    press(&mut h, "Remove property Supplier");
    h.run_steps(10);
    settle(&mut h, "the removal", |a| {
        a.shell
            .param_win
            .properties
            .iter()
            .all(|(k, _)| k != "Supplier")
    });
    let l = call(&h, "part.property_list", json!({}));
    assert!(
        l["result"]["properties"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p["key"] != "Supplier")
    );
    press(&mut h, "Close");
    assert!(h.state().shell.param_win.kind.is_none());
}

#[test]
fn refresh_links_waits_until_something_is_linked_and_says_why() {
    let (mut h, _) = window();
    h.run_steps(3);
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Refresh links")
            .accesskit_node()
            .is_disabled()
    );
    for b in ["Multi-value", "Link", "Import CSV", "Properties"] {
        assert!(
            !h.get_by_role_and_label(egui::accesskit::Role::Button, b)
                .accesskit_node()
                .is_disabled(),
            "{b}"
        );
    }
}

#[test]
fn the_parameter_buttons_and_window_fields_have_a_short_tip_and_a_longer_one_on_the_wheel() {
    use sf_gui::tips::{HINT, tip};
    let (mut h, _) = window();
    let check = |h: &mut Harness<'static, App>, at: egui::Pos2, key: &str| {
        h.hover_at(at);
        h.run_steps(16);
        let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
        h.get_by_label(short);
        h.get_by_label(HINT);
        assert!(h.query_by_label(long).is_none());
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Middle,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        h.run_steps(16);
        h.get_by_label(long);
        h.hover_at(egui::pos2(5.0, 5.0));
        h.run_steps(4);
    };
    for (button, key) in [
        ("Multi-value", "params:Multi-value"),
        ("Link", "params:Link"),
        ("Import CSV", "params:Import CSV"),
        ("Properties", "params:Properties"),
    ] {
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, button)
            .rect()
            .center();
        check(&mut h, at, key);
    }
    press(&mut h, "Multi-value");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Value 1")
        .rect()
        .center();
    check(&mut h, at, "paramwin:Value");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Add value")
        .rect()
        .center();
    check(&mut h, at, "paramwin:Add value");
}
