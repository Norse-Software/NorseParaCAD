#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Section Parts window with the pointer, and a component's own hatch in the Hatching window:
//! the arrow under Broken View, pick the section, choose, OK. The housing is 40 wide with a screw
//! 6 across in its middle: drawn whole, no hatch line is painted within 3 of the middle of the
//! view; cut, there are some.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_bridge::Item;
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

type Pt = (f64, f64);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-secparts-ui-{}-{n}", std::process::id()));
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
    // a housing 40 x 40 x 14 with a hole 5 across through its middle, and an M6 screw in it
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 40, "c": 14}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "cylinder", "a": 2.5, "b": 20, "origin": [20, 20, -3], "operation": "cut"}),
    );
    let save = |h: &Harness<'static, App>, doc: &Value, file: &str| {
        call(
            h,
            "document.save",
            json!({"doc": doc, "path": file, "overwrite": true}),
        );
        call(h, "document.close", json!({"doc": doc, "discard": true}));
    };
    save(&h, &d, "housing.sforge");
    let d = call(
        &h,
        "catalog.make",
        json!({"kind": "iso4762", "size": "M6", "length": 20, "path": "screw.sforge", "overwrite": true}),
    )["doc"]
        .clone();
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    let d = call(&h, "assembly.new", json!({}))["doc"].clone();
    call(
        &h,
        "assembly.place",
        json!({"doc": d, "path": "housing.sforge"}),
    );
    call(
        &h,
        "assembly.place",
        json!({"doc": d, "path": "screw.sforge", "position": [20, 20, 14]}),
    );
    save(&h, &d, "asm.sforge");
    call(&h, "drawing.new", json!({"title": "Parts", "size": "A3"}));
    settle(&mut h, "the drawing", |a| {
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
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}; the status says: {}; the window: {:?}",
            h.state().shell.status,
            h.state().shell.dialog.as_ref().map(|d| (
                d.error.clone(),
                d.missing.clone(),
                d.values.clone()
            ))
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

fn views(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "drawing.info", json!({}))["sheets"][0]["views"]
        .as_array()
        .unwrap()
        .clone()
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

/// Press an entry under the arrow of a large button of the Manage tab.
fn menu_entry(h: &mut Harness<'static, App>, arrow: &str, entry: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, arrow)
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

/// Pick a view in a window's list (the sheet's list of views has a button of the same name lower
/// down: the entry of the open list is the first).
fn choose_view(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .next()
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

fn rect_of(v: &Value) -> (f64, f64, f64, f64) {
    let (x, y) = (v["at"][0].as_f64().unwrap(), v["at"][1].as_f64().unwrap());
    let (w, h) = (
        v["size"]["width"].as_f64().unwrap(),
        v["size"]["height"].as_f64().unwrap(),
    );
    (x - w / 2.0, y - h / 2.0, x + w / 2.0, y + h / 2.0)
}

/// The thin straight lines painted inside a rectangle of the sheet (the hatching).
fn hatch_in(items: &[Item], r: (f64, f64, f64, f64)) -> Vec<(Pt, Pt)> {
    let inside =
        |p: Pt| p.0 >= r.0 - 1e-6 && p.0 <= r.2 + 1e-6 && p.1 >= r.1 - 1e-6 && p.1 <= r.3 + 1e-6;
    items
        .iter()
        .filter_map(|i| match i {
            Item::Line { a, b, pen }
                if (pen.width - 0.18).abs() < 1e-9 && inside(*a) && inside(*b) =>
            {
                Some((*a, *b))
            }
            _ => None,
        })
        .collect()
}

fn angle_of(a: Pt, b: Pt) -> f64 {
    let r = (b.1 - a.1).atan2(b.0 - a.0).to_degrees().rem_euclid(180.0);
    if (r - 180.0).abs() < 1e-9 { 0.0 } else { r }
}

#[test]
fn a_person_cuts_the_screw_leaves_it_whole_again_and_hatches_one_component() {
    let mut h = window();
    let top = call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "asm.sforge", "orientation": "top", "scale": 1, "at": [120, 200]}),
    )["view"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "section", "parent": top, "at": [120, 90]}),
    );
    wait_views(&mut h, 2);
    let sec = views(&h)[1].clone();
    let label = sec["label"].as_str().unwrap().to_owned();
    let rect = rect_of(&sec);
    assert!((rect.2 - rect.0 - 40.0).abs() < 1e-3 && (rect.3 - rect.1 - 26.0).abs() < 1e-3);
    // (the middle of the view is the axis of the screw)
    let inside = |a: &App| {
        let i = a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .map(|d| d.items.clone())
            .unwrap_or_default();
        let l = hatch_in(&i, rect);
        assert!(!l.is_empty(), "the housing is always hatched");
        l.iter()
            .filter(|(p, q)| ((p.0 + q.0) / 2.0 - 120.0).abs() < 2.9)
            .count()
    };
    assert_eq!(inside(h.state()), 0, "the screw is whole to begin with");

    menu_entry(&mut h, "Broken View menu", "Section Parts");
    choose_view(&mut h, "Change the section", &label);
    choose(&mut h, "Bolts, nuts, washers and pins", "Cut like the rest");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the screw cut and hatched", |a| inside(a) > 3);
    assert_eq!(views(&h)[1]["parts"][1]["state"], "cut");

    // named, it is whole whatever the rule for fasteners says
    menu_entry(&mut h, "Broken View menu", "Section Parts");
    choose_view(&mut h, "Change the section", &label);
    type_into(&mut h, "Leave whole (names, with commas)", "screw:1");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the screw whole again", |a| inside(a) == 0);

    // the housing alone at 60 degrees
    menu_entry(&mut h, "Broken View menu", "Hatching");
    choose_view(&mut h, "Hatch the section", &label);
    type_into(&mut h, "Angle in degrees (blank: keep)", "60");
    type_into(&mut h, "Only component (its name; blank: all)", "housing:1");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the housing at 60 degrees", |a| {
        let i = a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .map(|d| d.items.clone())
            .unwrap_or_default();
        let l = hatch_in(&i, rect);
        !l.is_empty()
            && l.iter()
                .all(|(p, q)| (angle_of(*p, *q) - 60.0).abs() < 1e-6)
    });
}
