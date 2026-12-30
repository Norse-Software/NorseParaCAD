#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Filament / Colour part of the Print window (F16.7, F16.10g, F16.10h) done with the mouse:
//! a height band and a face skin are added as colour regions, listed with their volumes and
//! removed, the zero-gap interface of a support body is ticked, and "Show on plate" draws the
//! bodies where they stand, in their slot colours, cut into their regions. The box is 10 x 20 x 30.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::{quiet, reach, tab};

static N: AtomicUsize = AtomicUsize::new(0);

/// A part with a box 10 x 20 x 30 from the origin, fitted in the view; and the project folder.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-print-colour-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let folder = project.clone();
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
        .with_size(egui::vec2(1400.0, 1100.0))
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
    h.get_all_by_role_and_label(Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    (h, folder)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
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

fn click(h: &mut Harness<'static, App>, label: &str) {
    reach(h, Role::Button, label).click();
    h.run_steps(3);
}

/// Tick "Show Print (preview)" in the Settings window and go to the Print tab.
fn show_print(h: &mut Harness<'static, App>) {
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.state_mut().shell.show_print = false; // the tab is on by default: start from off, as a person who switched it off
    reach(h, Role::CheckBox, "Show Print (preview)").click();
    h.run_steps(3);
    assert!(h.state().shell.show_print);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    // since F20 the Print tab switches Show on plate on by itself and draws the bed (its bodies
    // count in the view's bounds and list); this test is about the part as before
    h.state_mut().shell.print.bed.hidden = true;
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(2);
}

/// "Print Setup" brings the Printer section into view and the recipe is read; the Colour tab of
/// the Settings section (region mode, slot, brush, Add Region) is brought to the front, as a
/// person would click it (the colour window of before is a tab of the sidebar now).
fn open_window(h: &mut Harness<'static, App>) {
    click(h, "Print Setup");
    settle(h, "the recipe", |a| a.shell.print.state.is_some());
    h.run_steps(3);
    tab(h, "Colour");
}

fn regions(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "print.region_list", json!({}))["result"]["regions"]
        .as_array()
        .cloned()
        .unwrap()
}

fn choose_mode(h: &mut Harness<'static, App>, label: &str) {
    reach(h, Role::ComboBox, "Region mode").click();
    h.run_steps(3);
    h.get_all_by_label(label).last().unwrap().click();
    h.run_steps(3);
}

#[test]
fn a_height_band_is_added_listed_and_removed_with_the_mouse() {
    let (mut h, _) = window();
    show_print(&mut h);
    open_window(&mut h);
    // faces is the first mode and nothing is selected: the button is grey and says why
    let add = h.get_by_role_and_label(Role::Button, "Add Region");
    assert!(add.accesskit_node().is_disabled());
    assert!(
        h.state()
            .shell
            .print_region_why_grey()
            .unwrap()
            .contains("Select one or more faces")
    );
    choose_mode(&mut h, "Height");
    {
        let c = &mut h.state_mut().shell.print.colour;
        c.from = 12.0;
        c.to = 30.0;
        c.slot = 2;
    }
    h.run_steps(2);
    click(&mut h, "Add Region");
    settle(&mut h, "the region", |a| {
        a.shell.print.colour.regions.is_some()
            && !a.shell.print.state.as_ref().unwrap()["regions"]
                .as_array()
                .unwrap()
                .is_empty()
    });
    settle(&mut h, "the list", |a| {
        a.shell
            .print
            .colour
            .regions
            .as_ref()
            .is_some_and(|r| r["regions"][0]["volume_mm3"].is_number())
    });
    h.run_steps(3);
    // the line says what it covers and its exact volume (10 x 20 x 18)
    h.get_by_label("1 - Region 1 of Solid1: height 12 to 30 mm, slot 2, 3600 mm3");
    assert_eq!(regions(&h).len(), 1);
    click(&mut h, "Remove region 1");
    settle(&mut h, "removed", |a| {
        a.shell.print.state.as_ref().unwrap()["regions"]
            .as_array()
            .unwrap()
            .is_empty()
    });
    assert!(regions(&h).is_empty());
    h.run_steps(3);
    assert!(
        h.query_by_label("1 - Region 1 of Solid1: height 12 to 30 mm, slot 2, 3600 mm3")
            .is_none()
    );
}

#[test]
fn a_face_clicked_in_the_3d_view_gets_a_coloured_skin() {
    let (mut h, _) = window();
    show_print(&mut h);
    // the top face (z = 30) selected with a click: the point is worked out from the place of the
    // view and the camera, so they must be at rest first (under load the answers of the engine
    // and the layout of the sidebar come some frames later, and a click aimed at the old place
    // misses the face)
    at_rest(&mut h);
    // (not under the plate strip or the Print toolbar, which float over the top of the view and
    // take the click: the first point of a grid over the face that is clear of both)
    let floating: Vec<egui::Rect> = [
        h.state().shell.print.tools.bar,
        h.ctx
            .memory(|m| m.area_rect(egui::Id::new(sf_gui::printplates::STRIP))),
    ]
    .into_iter()
    .flatten()
    .map(|r| r.expand(6.0))
    .collect();
    let p = (1..10)
        .flat_map(|i| (1..20).map(move |j| [f64::from(i), f64::from(j), 30.0]))
        .map(|q| on_screen(&h, q))
        .find(|p| floating.iter().all(|b| !b.contains(*p)))
        .expect("a point of the top face clear of the strip and the toolbar");
    press(&mut h, p);
    settle(&mut h, "the face", |a| a.shell.docs[0].face_selected());
    open_window(&mut h);
    h.get_by_label("1 face(s) selected in the 3D view (Ctrl+click for more)");
    assert!(h.state().shell.print_region_why_grey().is_none());
    h.state_mut().shell.print.colour.depth = 1.5;
    h.run_steps(2);
    click(&mut h, "Add Region");
    settle(&mut h, "the list", |a| {
        a.shell
            .print
            .colour
            .regions
            .as_ref()
            .is_some_and(|r| r["regions"][0]["volume_mm3"].is_number())
    });
    // 10 x 20 x 1.5
    let r = &regions(&h)[0];
    assert_eq!(r["mode"], json!("faces"));
    assert!(
        (r["volume_mm3"].as_f64().unwrap() - 300.0).abs() < 1e-3,
        "{r}"
    );
    h.run_steps(3);
    h.get_by_label("1 - Region 1 of Solid1: 1 face(s), 1.5 mm skin, slot 2, 300 mm3");
}

#[test]
fn show_on_plate_draws_the_bodies_placed_in_their_slot_colours_and_cut_into_their_regions() {
    let (mut h, _) = window();
    show_print(&mut h);
    // standing at (30, 40) with a band in slot 2 from 12 mm up
    call(&h, "print.place", json!({"body": "Solid1", "at": [30, 40]}));
    call(
        &h,
        "print.region_add",
        json!({"mode": "height", "from": 12, "to": 30, "slot": 2}),
    );
    open_window(&mut h);
    let before = h.state().shell.docs[0].bounds.unwrap();
    assert_eq!(h.state().shell.docs[0].bodies.len(), 1);
    // the box
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    settle(&mut h, "the plate", |a| {
        a.shell.docs[0].on_plate() && a.shell.docs[0].bodies.len() == 2
    });
    let d = &h.state().shell.docs[0];
    let (lo, hi) = d.bounds.unwrap();
    // the body stands with the middle of its footprint at (30, 40), resting on the plate
    assert!(
        (lo[0] - 25.0).abs() < 1e-2 && (hi[0] - 35.0).abs() < 1e-2,
        "{lo:?} {hi:?}"
    );
    assert!(
        (lo[1] - 30.0).abs() < 1e-2 && (hi[1] - 50.0).abs() < 1e-2,
        "{lo:?} {hi:?}"
    );
    assert!(
        lo[2].abs() < 1e-2 && (hi[2] - 30.0).abs() < 1e-2,
        "{lo:?} {hi:?}"
    );
    // one part in slot 1 (grey), one in slot 2 (red), and the band starts at 12 mm
    let colours: Vec<[u8; 3]> = d.bodies.iter().map(|b| b.colour).collect();
    assert!(
        colours.contains(&[0xD9, 0xD9, 0xD9]) && colours.contains(&[0xD6, 0x28, 0x28]),
        "{colours:?}"
    );
    let red = d
        .bodies
        .iter()
        .find(|b| b.colour == [0xD6, 0x28, 0x28])
        .unwrap();
    let (rlo, rhi) = red.bounds().unwrap();
    assert!(
        (rlo[2] - 12.0).abs() < 1e-2 && (rhi[2] - 30.0).abs() < 1e-2,
        "{rlo:?} {rhi:?}"
    );
    // a change of the recipe is drawn too: the band moves
    call(&h, "print.region_set", json!({"id": 1, "from": 20}));
    h.state_mut().shell.print_open();
    h.run_steps(2);
    settle(&mut h, "the new band", |a| {
        a.shell.docs[0]
            .bodies
            .iter()
            .find(|b| b.colour == [0xD6, 0x28, 0x28])
            .and_then(|b| b.bounds())
            .is_some_and(|(lo, _)| (lo[2] - 20.0).abs() < 1e-2)
    });
    // faces cannot be selected on the plate: the button says so; switched off, the part is back
    assert!(
        h.state()
            .shell
            .print_region_why_grey()
            .unwrap()
            .contains("Show on plate")
    );
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    let d = &h.state().shell.docs[0];
    assert!(!d.on_plate());
    assert_eq!(d.bodies.len(), 1);
    assert_eq!(d.bounds.unwrap(), before);
    assert_eq!(d.bodies[0].colour, before_colour(&h));
}

fn before_colour(h: &Harness<'static, App>) -> [u8; 3] {
    h.state().shell.docs[0].bodies[0].colour
}

#[test]
fn the_zero_gap_interface_is_ticked_on_a_support_body() {
    let (mut h, _) = window();
    show_print(&mut h);
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 20, "b": 20, "c": 10, "operation": "new", "body_name": "Support1", "origin": [50, 0, 0]}),
    );
    call(
        &h,
        "print.set_role",
        json!({"body": "Support1", "role": "support"}),
    );
    h.run_steps(5);
    open_window(&mut h);
    settle(&mut h, "the support", |a| {
        a.shell
            .print
            .state
            .as_ref()
            .is_some_and(|s| s["bodies"].as_array().unwrap().len() == 2)
    });
    h.run_steps(3);
    // only the support has the box
    assert_eq!(
        h.query_all_by_role_and_label(Role::CheckBox, "Zero gap interface of Solid1")
            .count(),
        0
    );
    reach(&mut h, Role::CheckBox, "Zero gap interface of Support1").click();
    h.run_steps(3);
    settle(&mut h, "the interface", |a| {
        a.shell
            .print
            .state
            .as_ref()
            .is_some_and(|s| s["interfaces"][0]["enabled"] == json!(true))
    });
    h.run_steps(3);
    let i = &h.state().shell.print.state.as_ref().unwrap()["interfaces"][0];
    assert_eq!(i["body"], json!("Support1"));
    assert_eq!(i["gap_mm"], json!(0.0));
    // its slot has a list of its own
    h.get_by_role_and_label(Role::ComboBox, "Interface slot of Support1");
    let l = call(&h, "print.region_list", json!({}));
    let parts = l["result"]["split_bodies"][0]["parts"]
        .as_array()
        .unwrap()
        .clone();
    assert!(parts.iter().any(|p| p["kind"] == json!("interface")), "{l}");
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

/// Wait until the window is at rest: the engine has nothing left to answer, the answers are drawn,
/// and the view has kept its place and its camera for a good number of frames.
fn at_rest(h: &mut Harness<'static, App>) {
    quiet(h);
    let now = |h: &Harness<'static, App>| {
        (
            h.state().shell.viewport_rects[&0],
            h.state().shell.docs[0].camera,
        )
    };
    let t = Instant::now();
    let (mut last, mut same) = (now(h), 0);
    while same < 12 {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for the view to be at rest"
        );
        h.step();
        let n = now(h);
        if n == last {
            same += 1;
        } else {
            (last, same) = (n, 0);
        }
    }
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

#[test]
fn a_body_without_regions_is_drawn_whole_and_placed_in_the_colour_of_its_slot() {
    let (mut h, _) = window();
    show_print(&mut h);
    // lying on its side at (60, 70), in slot 3 (blue)
    call(&h, "print.place", json!({"body": "Solid1", "at": [60, 70]}));
    call(
        &h,
        "print.orient",
        json!({"body": "Solid1", "set": [90, 0, 0]}),
    );
    call(&h, "print.set_colour", json!({"body": "Solid1", "slot": 3}));
    open_window(&mut h);
    reach(&mut h, Role::CheckBox, "Show on plate").click();
    h.run_steps(3);
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    let d = &h.state().shell.docs[0];
    assert_eq!(d.bodies.len(), 1);
    assert_eq!(d.bodies[0].colour, [0x1D, 0x70, 0xB8]);
    // turned a quarter about X: 10 wide, 30 deep, 20 high
    let (lo, hi) = d.bounds.unwrap();
    for (k, (a, b)) in [(55.0, 65.0), (55.0, 85.0), (0.0, 20.0)]
        .into_iter()
        .enumerate()
    {
        assert!(
            (lo[k] - a).abs() < 1e-2 && (hi[k] - b).abs() < 1e-2,
            "{lo:?} {hi:?}"
        );
    }
}
