#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Hatching and Edge Display windows with the pointer: the arrow under Broken View, pick the
//! view, choose, OK. What is painted is checked against numbers worked out here: a block 60 x 20 x
//! 20 with a hole 10 across straight down its middle, cut along its length through the hole, is two
//! pieces 25 x 20; a hatch turned to 30 degrees with its spacing (2.5) doubled has lines whose
//! direction (atan2 of their ends) is 30 degrees and whose neighbours lie 5 apart.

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
    let project = std::env::temp_dir().join(format!("sf-hatch-ui-{}-{n}", std::process::id()));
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
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 60, "b": 20, "c": 20}),
    );
    let sk = call(&h, "sketch.new", json!({"doc": d, "plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_circle",
        json!({"doc": d, "sketch": sk, "center": [30.0, 10.0], "radius": 5.0}),
    );
    call(
        &h,
        "feature.add_hole",
        json!({"doc": d, "sketch_id": sk, "diameter": 10.0}),
    );
    // and a block with its upper right edge rounded, for the tangent edges
    let r = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": r, "kind": "box", "a": 40, "b": 40, "c": 14}),
    );
    call(
        &h,
        "feature.add_fillet",
        json!({"doc": r, "radius": 4.0, "edges": [{"near": [40.0, 20.0, 14.0]}]}),
    );
    for (doc, file) in [(&d, "holed.sforge"), (&r, "round.sforge")] {
        call(
            &h,
            "document.save",
            json!({"doc": doc, "path": file, "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": doc, "discard": true}));
    }
    call(&h, "drawing.new", json!({"title": "Hatch", "size": "A3"}));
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

fn items(h: &Harness<'static, App>) -> Vec<Item> {
    let a = h.state().shell.active;
    h.state().shell.docs[a]
        .drawing
        .as_ref()
        .map(|d| d.items.clone())
        .unwrap_or_default()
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
fn a_section_is_hatched_at_the_angle_and_spacing_chosen_in_the_window() {
    let mut h = window();
    let top = call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "holed.sforge", "orientation": "top", "scale": 1, "at": [120, 200]}),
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

    menu_entry(&mut h, "Broken View menu", "Hatching");
    choose_view(&mut h, "Hatch the section", &label);
    choose(&mut h, "Pattern", "Lines at 45 degrees (steel)");
    type_into(&mut h, "Angle in degrees (blank: keep)", "30");
    type_into(&mut h, "Spacing times (blank: keep)", "2");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the hatching at 30 degrees", |a| {
        let i = a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .map(|d| d.items.clone())
            .unwrap_or_default();
        let l = hatch_in(&i, rect);
        !l.is_empty()
            && l.iter()
                .all(|(p, q)| (angle_of(*p, *q) - 30.0).abs() < 1e-6)
    });
    // neighbouring lines 2.5 x 2 = 5 apart, measured square to them
    let t = 30.0_f64.to_radians();
    let mut o: Vec<f64> = hatch_in(&items(&h), rect)
        .iter()
        .map(|(p, _)| -t.sin() * p.0 + t.cos() * p.1)
        .collect();
    o.sort_by(f64::total_cmp);
    o.dedup_by(|a, b| (*a - *b).abs() < 1e-6);
    assert!(o.len() > 5, "{o:?}");
    for w in o.windows(2) {
        let g = w[1] - w[0];
        let k = (g / 5.0).round();
        assert!(k >= 1.0 && (g - 5.0 * k).abs() < 1e-6, "gap {g}");
    }

    // the right-hand piece alone gets a cross-hatch
    menu_entry(&mut h, "Broken View menu", "Hatching");
    choose_view(&mut h, "Hatch the section", &label);
    choose(&mut h, "Pattern", "Cross-hatch");
    type_into(&mut h, "Only region number (blank: all)", "2");
    settled_preview(&mut h);
    ok(&mut h);
    let mid = (rect.0 + rect.2) / 2.0;
    settle(&mut h, "a cross-hatch on the right", |a| {
        let i = a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .map(|d| d.items.clone())
            .unwrap_or_default();
        hatch_in(&i, rect)
            .iter()
            .any(|(p, q)| p.0.min(q.0) > mid && (angle_of(*p, *q) - 120.0).abs() < 1e-6)
    });
    let lines = hatch_in(&items(&h), rect);
    // the left piece still at 30 only; the right at 30 and 120 (the cross turned with the view)
    assert!(
        lines
            .iter()
            .filter(|(p, q)| p.0.max(q.0) < mid)
            .all(|(p, q)| (angle_of(*p, *q) - 30.0).abs() < 1e-6)
    );
    assert_eq!(views(&h)[1]["kind"], "section");
}

#[test]
fn tangent_edges_and_threads_are_switched_in_the_edge_display_window() {
    let mut h = window();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "round.sforge", "orientation": "iso", "scale": 1, "at": [200, 150], "display": "visible"}),
    );
    wait_views(&mut h, 1);
    let thin = |items: &[Item]| {
        items
            .iter()
            .filter(|i| matches!(i, Item::Path { pen, .. } if (pen.width - 0.18).abs() < 1e-9 && pen.dash.is_empty()))
            .count()
    };
    let before = thin(&items(&h));
    menu_entry(&mut h, "Broken View menu", "Edge Display");
    choose(&mut h, "Tangent edges", "Thin lines");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the tangent edges", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|d| thin(&d.items) >= before + 2)
    });
    // hidden edges dashed from the same window
    let dashed = |items: &[Item]| {
        items
            .iter()
            .filter(|i| matches!(i, Item::Path { pen, .. } if !pen.dash.is_empty()))
            .count()
    };
    assert_eq!(dashed(&items(&h)), 0);
    menu_entry(&mut h, "Broken View menu", "Edge Display");
    choose(&mut h, "Hidden edges", "Dashed");
    settled_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the hidden edges", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|d| dashed(&d.items) >= 3)
    });
    assert_eq!(views(&h)[0]["display"], "hidden");
}
