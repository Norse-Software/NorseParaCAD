#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The surface tools (F13.6) in the window, used as a person would: Patch from four edges picked
//! in the view, Copy Surface from five picked faces, Stitch of the two ticked in the dialog into a
//! closed solid with the box's volume; Extend Surface and Thicken Surface on the patch chosen in
//! the dialog. The expected numbers are worked out here from the box's sizes.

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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4 * b.abs().max(1.0)
}

/// A window on a part that is a box 10 x 20 x 30, the Surface tab in front.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-surface-gui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    // the Surface tab
    h.state_mut().shell.ribbon_tab = sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "Surface")
        .unwrap();
    h.run_steps(3);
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

fn body_named<'a>(h: &'a Harness<'static, App>, name: &str) -> &'a sf_viewport::Body {
    h.state().shell.docs[0]
        .bodies
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no body {name}"))
}

fn select(h: &mut Harness<'static, App>, body: &str, e: sf_viewport::Element) {
    let id = body_named(h, body).id;
    h.state_mut().shell.docs[0].selected = Some((id, Some(e)));
    h.run_steps(2);
}

fn measured(h: &Harness<'static, App>, name: &str) -> Value {
    let m = call(h, "part.measure", json!({}));
    m["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["name"] == name)
        .unwrap_or_else(|| panic!("no {name}: {m}"))
        .clone()
}

fn ok_and_wait(h: &mut Harness<'static, App>, what: &str, body: &'static str) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
    button(h, "OK");
    settle(h, what, |a| {
        a.shell.dialog.is_none() && a.shell.docs[0].bodies.iter().any(|b| b.name == body)
    });
    h.run_steps(3);
}

/// Patch: the four edges of the box's top picked one by one, named Lid.
fn patch_the_top(h: &mut Harness<'static, App>) {
    button(h, "Patch");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().spec.button,
        "Patch"
    );
    let tops: Vec<u32> = body_named(h, "Solid1")
        .edges
        .iter()
        .enumerate()
        .filter(|(_, l)| l.iter().all(|p| (p[2] - 30.0).abs() < 1e-6))
        .map(|(k, _)| k as u32)
        .collect();
    assert_eq!(tops.len(), 4);
    for k in tops {
        select(h, "Solid1", sf_viewport::Element::Edge(k));
        button(h, "Add selected edge");
    }
    type_into(h, "Name of the surface", "Lid");
    ok_and_wait(h, "the lid", "Lid");
}

#[test]
fn patch_copy_and_stitch_close_the_box_into_a_solid_of_its_volume() {
    let mut h = window();
    patch_the_top(&mut h);
    let lid = measured(&h, "Lid");
    assert!(near(lid["area"].as_f64().unwrap(), 200.0), "{lid}");
    assert_eq!(lid["solids"], 0);
    // Copy Surface: the five faces that are not the top
    button(&mut h, "Copy Surface");
    let sides: Vec<u32> = body_named(&h, "Solid1")
        .faces
        .iter()
        .enumerate()
        .filter(|(_, m)| {
            m.as_ref()
                .is_some_and(|m| !m.positions.chunks(3).all(|p| (p[2] - 30.0).abs() < 1e-6))
        })
        .map(|(k, _)| k as u32)
        .collect();
    assert_eq!(sides.len(), 5);
    for k in sides {
        select(&mut h, "Solid1", sf_viewport::Element::Face(k));
        button(&mut h, "Add selected face");
    }
    type_into(&mut h, "Name of the surface", "Skin");
    ok_and_wait(&mut h, "the skin", "Skin");
    // Stitch: tick both surfaces; a solid when they close
    button(&mut h, "Stitch");
    for n in ["Skin", "Lid"] {
        h.get_by_role_and_label(
            egui::accesskit::Role::CheckBox,
            &format!("Surfaces to stitch: {n}"),
        )
        .click();
        h.run_steps(2);
    }
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| !d.inflight && d.previews > 0)
    });
    button(&mut h, "OK");
    settle(&mut h, "stitched", |a| {
        a.shell.dialog.is_none() && !a.shell.docs[0].bodies.iter().any(|b| b.name == "Lid")
    });
    let skin = measured(&h, "Skin");
    assert!(
        near(skin["volume"].as_f64().unwrap(), 10.0 * 20.0 * 30.0),
        "{skin}"
    );
    assert_eq!(skin["solids"], 1);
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

#[test]
fn extend_and_thicken_the_patch_from_their_dialogs() {
    let mut h = window();
    patch_the_top(&mut h);
    button(&mut h, "Extend Surface");
    choose(&mut h, "Surface", "Lid");
    type_into(&mut h, "Extend by (mm)", "5");
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| !d.inflight && d.previews > 0)
    });
    button(&mut h, "OK");
    settle(&mut h, "extended", |a| a.shell.dialog.is_none());
    // 10 x 20 grown 5 past every edge: 20 x 30
    let t = Instant::now();
    while !near(measured(&h, "Lid")["area"].as_f64().unwrap(), 600.0) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{}",
            measured(&h, "Lid")
        );
        h.step();
    }
    button(&mut h, "Thicken Surface");
    choose(&mut h, "Surface", "Lid");
    type_into(&mut h, "Thickness (mm)", "3");
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| !d.inflight && d.previews > 0)
    });
    button(&mut h, "OK");
    settle(&mut h, "thickened", |a| a.shell.dialog.is_none());
    let t = Instant::now();
    while measured(&h, "Lid")["solids"] != 1 {
        assert!(t.elapsed() < Duration::from_secs(20));
        h.step();
    }
    // 600 x 3
    assert!(near(
        measured(&h, "Lid")["volume"].as_f64().unwrap(),
        1800.0
    ));
}

#[test]
fn trim_surface_cuts_a_round_hole_where_a_pin_goes_through_the_patch() {
    let mut h = window();
    patch_the_top(&mut h);
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 40, "origin": [5, 10, 10], "operation": "new", "body_name": "Pin"}),
    );
    settle(&mut h, "the pin", |a| {
        a.shell.docs[0].bodies.iter().any(|b| b.name == "Pin")
    });
    button(&mut h, "Trim Surface");
    choose(&mut h, "Surface", "Lid");
    choose(&mut h, "Trimmed by", "Pin");
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| !d.inflight && d.previews > 0)
    });
    button(&mut h, "OK");
    settle(&mut h, "trimmed", |a| a.shell.dialog.is_none());
    // the top, 10 x 20, less the pin's circle of radius 3
    let want = 200.0 - std::f64::consts::PI * 9.0;
    let t = Instant::now();
    while !near(measured(&h, "Lid")["area"].as_f64().unwrap(), want) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{}",
            measured(&h, "Lid")
        );
        h.step();
    }
}
