#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The flat pattern of a sheet-metal part with its bend table, and the assembly steps of an
//! exploded view, made in the window with the pointer (wave 4, agent 4.3): the dialogs under the
//! arrow of View Options, and the notes of the assembly order in the assembly panel.
//!
//! What comes out is checked against numbers worked out here. The bracket is a 100 x 50 plate of
//! 2 mm steel (r 2, K 0.4) with a flange 20 long bent up 90 degrees on the right edge and one 15
//! long bent down 45 degrees with r 3 on the left edge, so its blank is 100 + 20 + 15 plus the two
//! bend allowances BA = angle (radians) x (r + K t) long. The stack is a plate 20 x 20 x 10 with
//! block A on it and block B on A; its exploded view lifts B 30 and then slides A 40 along x, so
//! assembly step 1 (A) is 55 wide and step 2 (B) 20 wide, both 60 tall, seen from the front.

use std::f64::consts::PI;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::tips::{HINT, tip};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn allowance(angle_deg: f64, r: f64) -> f64 {
    angle_deg * PI / 180.0 * (r + 0.4 * 2.0)
}

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-present-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1500.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    // the bracket
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "sheetmetal.define",
        json!({"doc": d, "thickness": 2, "radius": 2, "k_factor": 0.4, "material": "steel"}),
    );
    call(
        &h,
        "feature.add_sheet_base",
        json!({"doc": d, "points": [[0.0, 0.0], [100.0, 0.0], [100.0, 50.0], [0.0, 50.0]]}),
    );
    call(
        &h,
        "feature.add_flange",
        json!({"doc": d, "edge": {"index": 1}, "length": 20, "angle": 90, "direction": "up"}),
    );
    call(
        &h,
        "feature.add_flange",
        json!({"doc": d, "edge": {"index": 3}, "length": 15, "angle": 45, "radius": 3,
               "direction": "down"}),
    );
    save(&h, &d, "bracket.sforge");
    // the stack and its exploded view
    for (file, a, b, c) in [("plate.sforge", 20, 20, 10), ("block.sforge", 10, 10, 10)] {
        let d = call(&h, "part.new", json!({}))["doc"].clone();
        call(
            &h,
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": a, "b": b, "c": c}),
        );
        save(&h, &d, file);
    }
    let a = call(&h, "assembly.new", json!({}))["doc"].clone();
    call(
        &h,
        "assembly.place",
        json!({"doc": a, "path": "plate.sforge"}),
    );
    for z in [10, 20] {
        call(
            &h,
            "assembly.place",
            json!({"doc": a, "path": "block.sforge", "position": [5, 5, z]}),
        );
    }
    let e = call(&h, "explode.new", json!({"doc": a, "name": "Service"}))["explosion"].clone();
    call(
        &h,
        "explode.add_step",
        json!({"doc": a, "explosion": e, "components": ["block:2"], "direction": [0, 0, 1],
               "distance": 30}),
    );
    call(
        &h,
        "explode.add_step",
        json!({"doc": a, "explosion": e, "components": ["block:1"], "direction": [1, 0, 0],
               "distance": 40}),
    );
    save(&h, &a, "stack.sforge");
    h
}

fn drawing(h: &mut Harness<'static, App>) {
    call(h, "drawing.new", json!({"title": "Wave 4"}));
    settle(h, "the drawing", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(DocKind::Drawing) && d.drawing.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
}

fn save(h: &Harness<'static, App>, doc: &Value, path: &str) {
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": path, "overwrite": true}),
    );
    call(h, "document.close", json!({"doc": doc, "discard": true}));
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(40),
            "waited for {what}; the status says: {}",
            h.state().shell.status
        );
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

fn sheet(h: &Harness<'static, App>) -> Value {
    call(h, "drawing.info", json!({}))["sheets"][0].clone()
}

fn wait_views(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the views", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| {
                i.sheet()
                    .is_some_and(|s| s.views.len() == n && s.views.iter().all(|v| v.size.is_some()))
            })
    });
    h.run_steps(3);
}

fn menu_entry(h: &mut Harness<'static, App>, entry: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Broken View menu")
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, entry)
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

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn settled_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
}

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

/// Hover, see the short tip with the reminder, press the wheel and see the long tip.
fn press_wheel(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str) {
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    assert!(short.len() <= 60, "{key}: {}", short.len());
    assert!(long.len() <= 330, "{key}: {}", long.len());
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(short);
    h.get_by_label(HINT);
    assert!(
        h.query_by_label(long).is_none(),
        "{key}: the long text waits"
    );
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
    h.get_by_label(long);
}

#[test]
fn a_flat_view_and_its_bend_table_are_put_on_the_sheet_from_the_windows() {
    let mut h = window();
    drawing(&mut h);
    menu_entry(&mut h, "Flat Pattern View");
    type_into(&mut h, "Sheet-metal part", "bracket.sforge");
    type_into(&mut h, "Scale (blank: fits half the frame)", "1");
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 1);
    let width = 135.0 + allowance(90.0, 2.0) + allowance(45.0, 3.0);
    let v = sheet(&h)["views"][0].clone();
    assert!(
        near(v["size"]["width"].as_f64().unwrap(), width),
        "{v} want {width}"
    );
    assert!(near(v["size"]["height"].as_f64().unwrap(), 50.0), "{v}");
    // the bend table of that view (the only one, so the window picks it)
    menu_entry(&mut h, "Bend Table");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the table", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.notes.len() == 4))
    });
    let s = sheet(&h);
    let tables = s["tables"].as_array().unwrap();
    assert_eq!(tables.len(), 1, "{tables:?}");
    let rows = tables[0]["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        rows[0],
        json!(["B1", "UP", "90\u{b0}", "2", "0.4", "4.4", "50"])
    );
    let ba2 = format!("{:.2}", allowance(45.0, 3.0));
    assert_eq!(
        rows[1],
        json!(["B2", "DOWN", "45\u{b0}", "3", "0.4", ba2, "50"])
    );
}

#[test]
fn the_assembly_steps_are_put_on_the_sheet_from_the_window_in_the_reverse_order() {
    let mut h = window();
    drawing(&mut h);
    menu_entry(&mut h, "Assembly Steps");
    type_into(&mut h, "Assembly", "stack.sforge");
    type_into(&mut h, "Exploded view (its name)", "Nope");
    settled_preview(&mut h);
    h.get_by_label_contains("no exploded view called");
    type_into(&mut h, "Exploded view (its name)", "Service");
    choose(&mut h, "Seen from", "The front");
    type_into(&mut h, "Scale (blank: fits the cells)", "1");
    type_into(&mut h, "Pictures in a row (blank: about square)", "2");
    settled_preview(&mut h);
    ok(&mut h);
    wait_views(&mut h, 2);
    let s = sheet(&h);
    let size = |name: &str| {
        let v = s["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["name"] == name)
            .unwrap_or_else(|| panic!("{name} in {s}"));
        (
            v["size"]["width"].as_f64().unwrap(),
            v["size"]["height"].as_f64().unwrap(),
        )
    };
    let (w1, h1) = size("STEP 1");
    let (w2, h2) = size("STEP 2");
    assert!(near(w1, 55.0) && near(h1, 60.0), "{w1} x {h1}");
    assert!(near(w2, 20.0) && near(h2, 60.0), "{w2} x {h2}");
    let captions: Vec<String> = s["annotations"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|n| n["caption"].as_str().map(str::to_owned))
        .collect();
    assert!(
        captions.iter().any(|c| c == "Step 2: fit block:2."),
        "{captions:?}"
    );
}

#[test]
fn a_note_is_written_for_an_assembly_step_in_the_panel() {
    let mut h = window();
    let a = call(&h, "document.open", json!({"path": "stack.sforge"}))["doc"].clone();
    settle(&mut h, "the assembly", |app| {
        app.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    settle(&mut h, "the exploded view", |app| {
        app.shell.docs[app.shell.active].assembly.is_some() && app.shell.explo.views.len() == 1
    });
    h.run_steps(4);
    // step 1 of the assembly is the last exploded step: block:1
    h.get_by_label("1. Fit block:1");
    h.get_by_label("2. Fit block:2");
    let field = "Note for step 2";
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, field)
        .scroll_to_me();
    h.run_steps(3);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, field)
        .rect()
        .center();
    press_wheel(&mut h, at, "present:Step note");
    // the pointer leaves the field first, so its long tip closes
    h.hover_at(egui::pos2(700.0, 450.0));
    h.run_steps(6);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Save note 2")
        .scroll_to_me();
    h.run_steps(3);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Save note 2")
        .rect()
        .center();
    press_wheel(&mut h, at, "present:Save note");
    // away again, so the long tip does not lie over the field
    h.hover_at(egui::pos2(700.0, 450.0));
    h.run_steps(6);
    // a pointer press in the field, as a person does, then the text
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, field)
        .scroll_to_me();
    h.run_steps(4);
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, field)
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, field)
        .type_text("Press it down.");
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Save note 2")
        .click();
    let doc = a.as_str().unwrap().to_owned();
    settle(&mut h, "the note", |app| {
        app.shell
            .explo
            .step_notes
            .values()
            .any(|n| n == "Press it down.")
    });
    // the assembly keeps it (the session answers once the window's command has run)
    let t = Instant::now();
    let steps = loop {
        let s = call(
            &h,
            "presentation.steps",
            json!({"doc": doc, "explosion": "Service"}),
        );
        if s["steps"][1]["note"] == json!("Press it down.") || t.elapsed() > Duration::from_secs(20)
        {
            break s;
        }
        std::thread::sleep(Duration::from_millis(20));
        h.step();
    };
    assert_eq!(steps["steps"][1]["note"], json!("Press it down."));
    assert_eq!(steps["steps"][0]["note"], json!(""));
}

#[test]
fn the_new_entries_and_their_fields_show_their_long_tips_for_a_middle_press() {
    let mut h = window();
    drawing(&mut h);
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Broken View menu")
        .click();
    h.run_steps(3);
    for entry in ["Flat Pattern View", "Bend Table", "Assembly Steps"] {
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, entry)
            .rect()
            .center();
        press_wheel(&mut h, at, entry);
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Broken View menu")
        .click();
    h.run_steps(3);
    menu_entry(&mut h, "Assembly Steps");
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Pictures in a row (blank: about square)",
        )
        .rect()
        .center();
    press_wheel(&mut h, at, "field:view:steps.columns");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Seen from")
        .rect()
        .center();
    press_wheel(&mut h, at, "field:view:steps.orientation");
}
