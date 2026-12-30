#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Part Family window (F13.7, opened from the button under the parameters) used with the pointer: columns chosen from the parameters, rows
//! added and typed in, a row activated (the part takes its size), OK, the window opened again;
//! and an assembly placing a copy of the part as another variant through the *Variant* dialog.
//! The volumes are w x d x h from the table.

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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

/// A window on a session with a part in front: a box w x d x h, the parameters 20, 10, 5.
/// Its folder is a new one for each test.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-family-gui-{}-{n}", std::process::id()));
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
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    for (n, v) in [("w", 20), ("d", 10), ("h", 5)] {
        call(&h, "param.set", json!({"name": n, "expression": v}));
    }
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": "w", "b": "d", "c": "h"}),
    );
    settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn button(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn volume(h: &Harness<'static, App>, doc: Option<&str>) -> f64 {
    let mut a = json!({});
    if let Some(d) = doc {
        a["doc"] = json!(d);
    }
    call(h, "part.measure", a)["bodies"][0]["volume"]
        .as_f64()
        .unwrap()
}

fn add_column(h: &mut Harness<'static, App>, p: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Add column")
        .click();
    h.run_steps(3);
    h.get_by_label(&format!("Add column {p}")).click();
    h.run_steps(3);
}

/// The table made in the window: columns w and h, rows small (10, 5) and wide (40, 5).
fn make_table(h: &mut Harness<'static, App>) {
    // the button under the parameters in the Properties panel
    h.state_mut().shell.run_command("Parameters");
    h.run_steps(4);
    button(h, "Part Family");
    settle(h, "the table read", |a| {
        a.shell.family.as_ref().is_some_and(|f| f.loaded)
    });
    h.run_steps(2);
    add_column(h, "w");
    add_column(h, "h");
    button(h, "Add row");
    button(h, "Add row");
    for (row, name, w, hh) in [(1, "small", "10", "5"), (2, "wide", "40", "5")] {
        type_into(h, &format!("Row {row} name"), name);
        type_into(h, &format!("Row {row} w"), w);
        type_into(h, &format!("Row {row} h"), hh);
    }
}

#[test]
fn the_table_is_made_with_the_pointer_and_a_row_activated_gives_its_size() {
    let mut h = window();
    assert!(near(volume(&h, None), 1000.0));
    make_table(&mut h);
    let f = h.state().shell.family.clone().unwrap();
    assert_eq!(f.columns, ["w", "h"]);
    // a new row starts with the part's present values: d is not a column, w and h were 20 and 5
    assert_eq!(f.rows[1].1, ["40", "5"]);
    button(&mut h, "Activate row 2");
    settle(&mut h, "wide", |a| {
        a.shell
            .family
            .as_ref()
            .is_some_and(|f| f.active.as_deref() == Some("wide"))
    });
    // 40 x 10 x 5
    assert!(near(volume(&h, None), 2000.0));
    // the active row's button says so and cannot be pressed again
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Activate row 2")
            .accesskit_node()
            .is_disabled()
    );
    button(&mut h, "Activate row 1");
    settle(&mut h, "small", |a| {
        a.shell
            .family
            .as_ref()
            .is_some_and(|f| f.active.as_deref() == Some("small"))
    });
    assert!(near(volume(&h, None), 500.0));
    // a column taken out and put back; OK keeps the table and closes the window
    button(&mut h, "Remove column h");
    assert_eq!(h.state().shell.family.as_ref().unwrap().columns, ["w"]);
    add_column(&mut h, "h");
    type_into(&mut h, "Row 2 h", "8");
    button(&mut h, "OK");
    settle(&mut h, "closed", |a| a.shell.family.is_none());
    let l = call(&h, "part.family_list", json!({}));
    assert_eq!(l["variants"], json!(["small", "wide"]));
    assert_eq!(l["family"]["rows"][1]["values"]["h"], json!("8"));
    // opened again: the rows are there
    button(&mut h, "Part Family");
    settle(&mut h, "read", |a| {
        a.shell.family.as_ref().is_some_and(|f| f.loaded)
    });
    h.run_steps(2);
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Row 2 name")
            .value()
            .as_deref(),
        Some("wide")
    );
    button(&mut h, "Activate row 2");
    settle(&mut h, "wide", |a| {
        a.shell
            .family
            .as_ref()
            .is_some_and(|f| f.active.as_deref() == Some("wide"))
    });
    assert!(near(volume(&h, None), 40.0 * 10.0 * 8.0));
    // a bad cell is said in the window and nothing changes
    type_into(&mut h, "Row 1 w", "nonsense +");
    button(&mut h, "OK");
    settle(&mut h, "the error", |a| {
        a.shell.family.as_ref().is_some_and(|f| f.error.is_some())
    });
    // (the window is centred: in the first frame with the error line Cancel is drawn a line lower
    // than where it comes to rest in the next, and a click aimed there misses. When the answer
    // is slow, that first frame is the one `settle` returns on.)
    h.run_steps(2);
    assert!(h.state().shell.family.is_some());
    button(&mut h, "Cancel");
    assert!(h.state().shell.family.is_none());
    // undo takes the activation back
    call(&h, "session.undo", json!({}));
    assert!(near(volume(&h, None), 500.0));
}

#[test]
fn a_copy_in_an_assembly_is_made_the_wide_variant_in_its_dialog() {
    let mut h = window();
    make_table(&mut h);
    button(&mut h, "OK");
    settle(&mut h, "closed", |a| a.shell.family.is_none());
    let part = h.state().shell.docs[0].id.clone().unwrap();
    call(
        &h,
        "document.save",
        json!({"doc": part, "path": "block.sforge", "overwrite": true}),
    );
    let id = call(&h, "assembly.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.as_deref() == Some(id.as_str()))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.id.as_deref() == Some(id.as_str()))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    call(&h, "assembly.place", json!({"path": "block.sforge"}));
    call(
        &h,
        "assembly.place",
        json!({"path": "block.sforge", "position": [0, 50, 0]}),
    );
    settle(&mut h, "the bodies", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 2
    });
    h.get_by_label("block:2").click();
    h.run_steps(3);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    button(&mut h, "Variant");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().spec.button,
        "Variant"
    );
    // the variant is chosen from a list of the part's family table, not typed
    settle(&mut h, "the variants", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| {
            d.values
                .get("_variants")
                .and_then(Value::as_array)
                .is_some_and(|l| l.len() == 2)
        })
    });
    h.run_steps(3);
    assert!(
        h.query_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Variant (blank: as the file has it)"
        )
        .is_none()
    );
    h.get_by_role_and_label(
        egui::accesskit::Role::ComboBox,
        "Variant (blank: as the file has it)",
    )
    .click();
    h.run_steps(3);
    assert!(
        h.query_by_label("small").is_some()
            && h.query_by_label("(the part as its file has it)").is_some()
    );
    h.get_by_label("wide").click();
    h.run_steps(3);
    button(&mut h, "OK");
    let x_span = |a: &App, n: &str| {
        a.shell.docs[a.shell.active]
            .bodies
            .iter()
            .find(|b| b.name == n)
            .and_then(|b| sf_viewport::bounds_of(std::slice::from_ref(b)))
            .map(|(lo, hi)| hi[0] - lo[0])
    };
    settle(&mut h, "the wide copy", |a| {
        x_span(a, "block:2").is_some_and(|w| near(w, 40.0))
    });
    // the other copy is the part as its file has it: 20 wide
    assert!(near(x_span(h.state(), "block:1").unwrap(), 20.0));
    let i = call(&h, "assembly.info", json!({}));
    assert_eq!(i["occurrences"][1]["variant"], "wide");
}

#[test]
fn a_part_without_a_family_table_keeps_the_typed_variant_field() {
    let mut h = window();
    // the block has no table here: save it as it is and place it
    let part = h.state().shell.docs[0].id.clone().unwrap();
    call(
        &h,
        "document.save",
        json!({"doc": part, "path": "plain.sforge", "overwrite": true}),
    );
    let id = call(&h, "assembly.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.as_deref() == Some(id.as_str()))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.id.as_deref() == Some(id.as_str()))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    call(&h, "assembly.place", json!({"path": "plain.sforge"}));
    settle(&mut h, "the body", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 1
    });
    h.get_by_label("plain:1  (grounded)").click();
    h.run_steps(3);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    button(&mut h, "Variant");
    // the answer (an empty list) is in; the field is still text, and a wrong name is refused
    settle(&mut h, "the list", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.values.get("_variants").is_some())
    });
    h.run_steps(3);
    type_into(&mut h, "Variant (blank: as the file has it)", "wide");
    assert!(
        h.query_by_role_and_label(
            egui::accesskit::Role::ComboBox,
            "Variant (blank: as the file has it)"
        )
        .is_none()
    );
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

/// Open one of the lists by its name and choose from it.
fn choose(h: &mut Harness<'static, App>, list: &str, item: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_by_label(item).click();
    h.run_steps(3);
}

fn activate(h: &mut Harness<'static, App>, row: usize, name: &'static str) {
    button(h, &format!("Activate row {row}"));
    settle(h, name, |a| {
        a.shell
            .family
            .as_ref()
            .is_some_and(|f| f.pending.is_none() && f.active.as_deref() == Some(name))
    });
    h.run_steps(2);
}

fn mass(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["bodies"][0]["mass_g"]
        .as_f64()
        .unwrap()
}

/// A hole of diameter 4 through the middle of the box (20 x 10 x 5).
fn drill(h: &Harness<'static, App>) {
    let sk = call(h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": sk, "center": [10, 5], "radius": 1}),
    );
    call(
        h,
        "feature.add_hole",
        json!({"sketch_id": sk, "diameter": 4, "name": "Bore"}),
    );
}

#[test]
fn a_variant_without_the_hole_and_of_another_material_is_made_with_the_pointer() {
    use std::f64::consts::PI;
    let mut h = window();
    drill(&h);
    let hole = PI * 4.0 * 5.0;
    assert!(near(volume(&h, None), 1000.0 - hole));
    h.state_mut().shell.run_command("Parameters");
    h.run_steps(4);
    button(&mut h, "Part Family");
    settle(&mut h, "the table read", |a| {
        a.shell.family.as_ref().is_some_and(|f| f.loaded)
    });
    h.run_steps(2);
    button(&mut h, "Add row");
    choose(&mut h, "Add feature", "Add feature Bore");
    button(&mut h, "Add material");
    // a row added after the columns starts as the part is now: the hole is on
    button(&mut h, "Add row");
    let f = h.state().shell.family.clone().unwrap();
    assert_eq!(f.ticks, [[true], [true]]);
    assert_eq!(f.materials[1].0, "Generic");
    type_into(&mut h, "Row 1 name", "plain");
    type_into(&mut h, "Row 2 name", "bored");
    tick(&mut h, "Row 1 Bore");
    choose(&mut h, "Row 1 material", "Brass");
    choose(&mut h, "Row 2 material", "Copper");
    activate(&mut h, 1, "plain");
    let density = |n: &str| sf_core::materials::material(n).unwrap().density;
    assert!(near(volume(&h, None), 1000.0));
    assert!(near(mass(&h), density("Brass")));
    activate(&mut h, 2, "bored");
    assert!(near(volume(&h, None), 1000.0 - hole));
    assert!(near(mass(&h), (1.0 - hole / 1000.0) * density("Copper")));
    button(&mut h, "OK");
    settle(&mut h, "closed", |a| a.shell.family.is_none());

    // opened again the ticks and materials are there; the feature is deleted meanwhile by an
    // agent, and the window says so at the column and for the variant that needs it
    call(&h, "feature.remove", json!({"feature": "Bore"}));
    button(&mut h, "Part Family");
    settle(&mut h, "read", |a| {
        a.shell.family.as_ref().is_some_and(|f| f.loaded)
    });
    h.run_steps(2);
    let f = h.state().shell.family.clone().unwrap();
    assert_eq!(f.ticks, [[false], [true]]);
    assert_eq!(f.materials[0].0, "Brass");
    assert!(h.query_by_label("Bore (deleted)").is_some());
    assert!(
        f.problems.iter().any(|p| p.starts_with("bored:")),
        "{:?}",
        f.problems
    );
    // its column taken out, the table can be kept again
    button(&mut h, "Remove column Bore");
    button(&mut h, "Remove column Material");
    button(&mut h, "OK");
    settle(&mut h, "refused: nothing to differ in", |a| {
        a.shell.family.as_ref().is_some_and(|f| f.error.is_some())
    });
    h.run_steps(2);
    button(&mut h, "Add material");
    button(&mut h, "OK");
    settle(&mut h, "closed", |a| a.shell.family.is_none());
    let l = call(&h, "part.family_list", json!({}));
    assert_eq!(l["family"]["features"], json!([]));
    assert_eq!(l["family"]["rows"][0]["material"], "Copper");
}

#[test]
fn the_variants_of_an_assembly_are_made_with_the_pointer() {
    let mut h = window();
    let part = h.state().shell.docs[0].id.clone().unwrap();
    call(
        &h,
        "document.save",
        json!({"doc": part, "path": "block.sforge", "overwrite": true}),
    );
    let id = call(&h, "assembly.new", json!({}))["doc"]
        .as_str()
        .unwrap()
        .to_owned();
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.as_deref() == Some(id.as_str()))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.id.as_deref() == Some(id.as_str()))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    for y in [0, 50] {
        call(
            &h,
            "assembly.place",
            json!({"path": "block.sforge", "position": [0, y, 0]}),
        );
    }
    settle(&mut h, "the bodies", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 2
    });
    h.state_mut().shell.run_command("Parameters");
    h.run_steps(4);
    button(&mut h, "Assembly Variants");
    settle(&mut h, "the table read", |a| {
        a.shell.family.as_ref().is_some_and(|f| f.loaded)
    });
    h.run_steps(2);
    // an assembly's table has components only
    assert!(h.query_by_label("Add material").is_none());
    choose(&mut h, "Add component", "Add component block:2");
    button(&mut h, "Add row");
    button(&mut h, "Add row");
    type_into(&mut h, "Row 1 name", "one");
    type_into(&mut h, "Row 2 name", "two");
    tick(&mut h, "Row 1 block:2");
    activate(&mut h, 1, "one");
    settle(&mut h, "one block is drawn", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 1
    });
    activate(&mut h, 2, "two");
    settle(&mut h, "both are drawn", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 2
    });
    button(&mut h, "OK");
    settle(&mut h, "closed", |a| a.shell.family.is_none());
    let l = call(&h, "assembly.family_list", json!({}));
    assert_eq!(l["variants"], json!(["one", "two"]));
    assert_eq!(l["active"], "two");
}

#[test]
fn taking_out_a_row_or_a_column_leaves_the_others_as_they_were() {
    use sf_gui::partfamily::{FamilyForm, Switch};
    let switch = |id: i64, name: &str| Switch {
        id,
        name: name.to_owned(),
        deleted: false,
    };
    let mut f = FamilyForm {
        rows: ["a", "b", "c"].map(|n| (n.to_owned(), Vec::new())).to_vec(),
        available: vec![(switch(3, "Bore"), true), (switch(7, "Slot"), false)],
        part_material: ("Brass".to_owned(), Some(8.5)),
        ..Default::default()
    };
    // a new column starts as each feature is in the part now
    f.add_switch(&switch(3, "Bore"));
    f.add_switch(&switch(7, "Slot"));
    f.add_switch(&switch(7, "Slot"));
    assert_eq!(f.ticks, [[true, false], [true, false], [true, false]]);
    f.add_material();
    f.ticks[1] = vec![false, true];
    f.materials[2] = ("Copper".to_owned(), None);
    f.remove_row(0);
    f.remove_switch(0);
    let a = f.args(None);
    assert_eq!(a["features"], json!([7]));
    assert_eq!(
        a["rows"],
        json!([
            {"name": "b", "values": {}, "features": {"7": true}, "material": "Brass", "density": 8.5},
            {"name": "c", "values": {}, "features": {"7": false}, "material": "Copper"}
        ])
    );
}
