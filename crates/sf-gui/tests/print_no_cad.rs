#![allow(clippy::unwrap_used, clippy::expect_used)]
//! No CAD creation in the Print tab (F20): while the Print tab is in front, "Start 2D
//! Sketch" and every command that makes or changes geometry is grey (not hidden) with the reason
//! "Switch to the 3D Model tab", on every path that can reach them: the ribbon rule, the radial
//! quick menu (all sets), "Repeat last", what a key press runs, and the list menu has none. A
//! face can still be picked for the print tools. On the 3D Model tab the same commands work again.
//! Real pointer events; the picking is done on the processor (no graphics card needed).

use std::time::{Duration, Instant};

use eframe::egui::{self, Modifiers, Pos2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::actions::{PRINT_TAB_WHY, creates_cad};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::quickmenu::{self, Context};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

/// Every label the rule covers, written out here (not read from the code under test).
const CAD: [&str; 55] = [
    "Start 2D Sketch",
    "Extrude",
    "Revolve",
    "Sweep",
    "Loft",
    "Box",
    "Cylinder",
    "Sphere",
    "Cone",
    "Coil",
    "Torus",
    "Code",
    "Hole",
    "Fillet",
    "Chamfer",
    "Shell",
    "Draft",
    "Split",
    "Thicken",
    "Combine",
    "Rib",
    "Emboss",
    "Scale",
    "Delete Face",
    "Move Face",
    "Replace Face",
    "Split Face",
    "Thread",
    "Plane",
    "Rectangular Pattern",
    "Circular Pattern",
    "Mirror",
    "Move Body",
    "Sheet Base",
    "Flange",
    "Hem",
    "Contour Flange",
    "Corner",
    "Cut-out",
    "Form",
    "Convert to Sheet Metal",
    "Bend",
    "Unfold",
    "Weld",
    "Weld Prep",
    "Frame",
    "Boss",
    "Rest",
    "Snap Hook",
    "Lip",
    "Groove",
    "Vent",
    "Mould Split",
    "Insert Template",
    "Derive Part",
];

fn window() -> Harness<'static, App> {
    let project = std::env::temp_dir().join(format!("sf-print-nocad-{}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.show_print = true;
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
    h.run_steps(3);
    h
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

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn status(h: &Harness<'static, App>) -> String {
    h.state().shell.status.clone()
}

/// A part with a box, fitted, on the 3D Model tab.
fn boxed() -> Harness<'static, App> {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    h
}

fn to_print_tab(h: &mut Harness<'static, App>) {
    h.get_by_label("Print").click();
    h.run_steps(3);
    assert!(h.state().shell.on_print_tab());
    // Show on plate is on by default there; the picture is the plate; the face picks below need
    // the part as modelled, which is what the print tools ask for (Lay Flat)
    settle(h, "the plate", |a| a.shell.docs[0].on_plate());
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(5);
    assert!(
        !h.state().shell.docs[0].on_plate(),
        "on_plate flag {}",
        h.state().shell.print.colour.on_plate
    );
}

fn to_model_tab(h: &mut Harness<'static, App>) {
    h.get_by_label("3D Model").click();
    h.run_steps(3);
    assert!(!h.state().shell.on_print_tab());
}

fn press_and_move(h: &mut Harness<'static, App>, from: Pos2, to: Pos2, modifiers: Modifiers) {
    h.hover_at(from);
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers,
    });
    h.step();
    for k in 1..=5 {
        h.hover_at(from + (to - from) * (k as f32 / 5.0));
        h.step();
    }
    h.run_steps(2);
}

fn release(h: &mut Harness<'static, App>, at: Pos2, modifiers: Modifiers) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers,
    });
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(4);
}

fn sector_of(ctx: Context, label: &str) -> usize {
    quickmenu::row(ctx)
        .iter()
        .position(|s| s.is_some_and(|s| s.label == label))
        .unwrap_or_else(|| panic!("{label} is not in the {} set", ctx.name()))
}

const COMPASS: [(f32, f32); 8] = [
    (0.0, -1.0),
    (1.0, -1.0),
    (1.0, 0.0),
    (1.0, 1.0),
    (0.0, 1.0),
    (-1.0, 1.0),
    (-1.0, 0.0),
    (-1.0, -1.0),
];

fn stroke(k: usize) -> egui::Vec2 {
    vec2(COMPASS[k].0, COMPASS[k].1).normalized() * 70.0
}

#[test]
fn the_rule_lists_exactly_the_creation_commands_and_the_ribbon_of_the_tab_has_none() {
    // the words the user reads
    assert_eq!(PRINT_TAB_WHY, "Switch to the 3D Model tab");
    for l in CAD {
        assert!(creates_cad(l), "{l}");
    }
    // not everything is creation: views, files, measuring and the print tools stay
    for l in [
        "Fit",
        "Top",
        "Measure",
        "Save",
        "Undo",
        "Section",
        "Appearance",
        "Print Setup",
        "Lay Flat",
        "Export 3MF",
        "Supports",
    ] {
        assert!(!creates_cad(l), "{l}");
    }
    // the Print tab's own buttons are none of them creation
    for g in sf_gui::ribbon::groups("Print") {
        for i in g.items {
            assert!(!creates_cad(i.label), "{} is in the Print tab", i.label);
        }
    }
    // no key has a creation command
    for (a, _) in sf_gui::shortcuts::ACTIONS {
        assert!(!creates_cad(a), "{a} has a key");
    }
}

#[test]
fn every_creation_command_is_grey_with_the_reason_in_the_print_tab_and_works_again_in_3d_model() {
    let mut h = boxed();
    // on the 3D Model tab: nothing is grey for the reason of the tab
    for l in CAD {
        assert_ne!(
            h.state().shell.why_grey(l).as_deref(),
            Some(PRINT_TAB_WHY),
            "{l} on the 3D Model tab"
        );
    }
    let open_before: Vec<bool> = CAD.iter().map(|l| h.state().shell.can_run(l)).collect();
    assert!(
        open_before[0],
        "Start 2D Sketch can be pressed on the 3D Model tab"
    );
    to_print_tab(&mut h);
    for l in CAD {
        assert_eq!(
            h.state().shell.why_grey(l).as_deref(),
            Some(PRINT_TAB_WHY),
            "{l} in the Print tab"
        );
        assert!(!h.state().shell.can_run(l), "{l}");
    }
    // the print tools and the views are not touched
    for l in ["Fit", "Top", "Measure", "Print Setup", "Export 3MF"] {
        assert_ne!(
            h.state().shell.why_grey(l).as_deref(),
            Some(PRINT_TAB_WHY),
            "{l}"
        );
    }
    to_model_tab(&mut h);
    let now: Vec<bool> = CAD.iter().map(|l| h.state().shell.can_run(l)).collect();
    assert_eq!(now, open_before, "the same buttons work again");
}

#[test]
fn a_key_or_repeat_that_runs_start_sketch_does_nothing_in_the_print_tab_and_says_why() {
    let mut h = boxed();
    to_print_tab(&mut h);
    // what a key, the quick menu and Repeat last all call
    let steps = h.state().shell.live.as_ref().unwrap().undo.len();
    h.state_mut().shell.run_command("Start 2D Sketch");
    h.run_steps(3);
    assert!(!h.state().shell.plane_open, "no plane window");
    assert!(h.state().shell.sketch.is_none());
    assert!(h.state().shell.dialog.is_none());
    assert_eq!(status(&h), format!("Start 2D Sketch: {PRINT_TAB_WHY}"));
    h.state_mut().shell.run_command("Extrude");
    h.run_steps(3);
    assert!(h.state().shell.dialog.is_none());
    assert_eq!(status(&h), format!("Extrude: {PRINT_TAB_WHY}"));
    // the command bus saw nothing: no new undo step
    assert_eq!(h.state().shell.live.as_ref().unwrap().undo.len(), steps);
    // on the 3D Model tab the same call works
    to_model_tab(&mut h);
    h.state_mut().shell.run_command("Start 2D Sketch");
    h.run_steps(3);
    assert!(h.state().shell.plane_open, "the plane window opens");
    // Repeat last: Extrude was given on the 3D Model tab, then the Print tab is in front
    h.state_mut().shell.plane_open = false;
    h.state_mut().shell.run_command("Extrude");
    h.run_steps(3);
    assert!(h.state().shell.dialog.is_some());
    h.state_mut().shell.dialog = None;
    to_print_tab(&mut h);
    let why = h
        .state()
        .shell
        .quick_state(quickmenu::Act::Repeat, None)
        .unwrap_err();
    assert_eq!(why, PRINT_TAB_WHY);
}

#[test]
fn the_radial_menu_greys_every_creation_sector_with_the_reason_and_a_face_can_still_be_picked() {
    let mut h = boxed();
    to_print_tab(&mut h);
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    // the face set: sketch on face, extrude, fillet, hole, shell, draft
    let k = sector_of(Context::Face, "Extrude");
    press_and_move(&mut h, top, top + stroke(k), Modifiers::NONE);
    assert_eq!(h.state().shell.quick.as_ref().unwrap().ctx, Context::Face);
    // picking a face still works in the Print tab (for Lay Flat, colour regions)
    assert!(h.state().shell.docs[0].face_selected());
    for label in [
        "Sketch on face",
        "Extrude",
        "Fillet",
        "Hole",
        "Shell",
        "Draft",
    ] {
        let name = format!("Quick menu sector {label}");
        let node = h.get_by_label(&name);
        assert!(node.accesskit_node().is_disabled(), "{label} is grey");
        let items = h.state().shell.quick_items(Context::Face, None);
        let i = sector_of(Context::Face, label);
        assert_eq!(
            items[i].as_ref().unwrap().why.as_deref(),
            Some(PRINT_TAB_WHY),
            "{label}"
        );
    }
    // the others of the set are as before ("Appearance" is not creation)
    assert!(
        !h.get_by_label("Quick menu sector Appearance")
            .accesskit_node()
            .is_disabled()
    );
    // letting go in a grey sector does nothing and says why
    let to = top + stroke(k);
    release(&mut h, to, Modifiers::NONE);
    assert!(h.state().shell.dialog.is_none());
    assert_eq!(status(&h), format!("Extrude: {PRINT_TAB_WHY}"));
    // and the print tool that needs the picked face is available: Lay Flat
    assert!(h.state().shell.print_why_grey("Lay Flat").is_none());
    // the other sets, by their items
    for (ctx, labels) in [
        (Context::Edge, vec!["Fillet", "Chamfer"]),
        (Context::Body, vec!["Move", "Split", "Mirror"]),
        (Context::Empty, vec!["Create sketch"]),
    ] {
        let items = h.state().shell.quick_items(ctx, None);
        for l in labels {
            let it = items[sector_of(ctx, l)].as_ref().unwrap();
            assert!(!it.enabled, "{} {l}", ctx.name());
            assert_eq!(it.why.as_deref(), Some(PRINT_TAB_WHY), "{} {l}", ctx.name());
        }
        // what is not creation keeps working
        let fit = quickmenu::row(ctx)
            .iter()
            .position(|s| s.is_some_and(|s| s.label == "Hide"));
        if let Some(i) = fit {
            assert!(items[i].as_ref().unwrap().why.as_deref() != Some(PRINT_TAB_WHY));
        }
    }
    // the 3D Model tab: the same sectors work
    to_model_tab(&mut h);
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    press_and_move(&mut h, top, top + stroke(k), Modifiers::NONE);
    let node = h.get_by_label("Quick menu sector Extrude");
    assert!(!node.accesskit_node().is_disabled());
    release(&mut h, top + stroke(k), Modifiers::NONE);
    assert!(
        h.state().shell.dialog.is_some(),
        "Extrude opened its window: {}",
        status(&h)
    );
}

#[test]
fn the_list_menu_has_no_creation_entry() {
    let mut h = boxed();
    to_print_tab(&mut h);
    // the right-hand panel the tab opens (printright.rs) narrows the view so that the box's top
    // lies partly under the plate strip and the tool bar: it is put away for this click test
    h.state_mut().shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    h.run_steps(5);
    let count = |h: &Harness<'static, App>, l: &str| h.query_all_by_label(l).count();
    let before: Vec<usize> = CAD.iter().map(|l| count(&h, l)).collect();
    // a point of the box's top clear of the plate strip and the Print toolbar, which float over
    // the top of the view and take the click
    let floating: Vec<egui::Rect> = [
        h.state().shell.print.tools.bar,
        h.ctx
            .memory(|m| m.area_rect(egui::Id::new(sf_gui::printplates::STRIP))),
    ]
    .into_iter()
    .flatten()
    .map(|r| r.expand(6.0))
    .collect();
    let at = (1..8)
        .flat_map(|i| (1..6).map(move |j| [f64::from(i) * 5.0, f64::from(j) * 5.0, 20.0]))
        .map(|q| on_screen(&h, q))
        .find(|p| floating.iter().all(|b| !b.contains(*p)))
        .expect("a point of the box's top clear of the strip and the toolbar");
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(4);
    // the list menu is open (its own entries are there) and it added no entry with the name of a
    // creation command
    assert!(
        h.query_by_label("Show all").is_some(),
        "the list menu is open"
    );
    for (l, n) in CAD.iter().zip(before) {
        assert_eq!(count(&h, l), n, "the list menu has an entry {l}");
    }
}
