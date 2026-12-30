#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A person's job done with the mouse and nothing else: a plate is sketched with the rectangle tool,
//! pushed out with Extrude, a hole is drilled from a circle sketched on its top face, and one edge
//! is rounded. The faces and the edge are picked by clicking in the 3D view, not by setting the
//! selection. What is made is compared with the volume the formulas give. (F13.0.)

mod dialog_reach;
use dialog_reach::reach;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::V2;
use sf_mcp::gate::WriteLevel;
use sf_viewport::Element;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    window_in(true)
}

/// `confined`: the session keeps to a project folder (as the check runs do); otherwise it is the
/// person's own, which writes where the person chooses.
fn window_in(confined: bool) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-walk-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let project = confined.then_some(project);
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(project, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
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

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap_or(0.0)
}

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.pending_move.is_none())
    });
    h.run_steps(3);
}

fn sketch_screen(h: &Harness<'static, App>, p: V2) -> egui::Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = h.state().shell.sketch.as_ref().unwrap().cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn click_sketch(h: &mut Harness<'static, App>, p: V2) {
    let at = sketch_screen(h, p);
    click(h, at);
}

/// Where a point of the model is on the screen, in the 3D view as it is now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    reach(h, Some(egui::accesskit::Role::TextInput), label);
    // the panel may scroll: with larger text the field can be below the fold
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .scroll_to_me();
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

/// The Fit button of the quick bar (the View tab has one too).
fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

#[test]
fn a_plate_with_a_hole_and_a_rounded_edge_is_made_with_the_mouse_alone() {
    let mut h = window();

    // 1. a sketch on the top plane, a rectangle with two clicks
    button(&mut h, 1, "Start 2D Sketch");
    h.get_by_label("XY plane (top)").click();
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-30.0, -20.0]);
    click_sketch(&mut h, [30.0, 20.0]);
    idle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    assert!(h.state().shell.sketch.is_none(), "the sketch is finished");

    // 2. Extrude 10
    button(&mut h, 1, "Extrude");
    type_in(&mut h, "Distance (mm)", "10");
    ok(&mut h);
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    let plate = 60.0 * 40.0 * 10.0;
    assert!((volume(&h) - plate).abs() < 1e-3, "{}", volume(&h));

    // 3. look from above and click the top face
    button(&mut h, 4, "Top");
    h.run_steps(30);
    fit(&mut h);
    let at = on_screen(&h, [10.0, 5.0, 10.0]);
    click(&mut h, at);
    let sel = h.state().shell.docs[0].selected;
    let top = match sel {
        Some((b, Some(Element::Face(k)))) => {
            let m = h.state().shell.docs[0].body(b).unwrap().faces[k as usize]
                .as_ref()
                .unwrap();
            m.positions.chunks(3).all(|p| (p[2] - 10.0).abs() < 1e-9)
        }
        _ => false,
    };
    assert!(top, "a click on the top face selects it, got {sel:?}");

    // 4. a sketch on that face, a circle, a hole
    button(&mut h, 1, "Start 2D Sketch");
    settle(&mut h, "the sketch on the face", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Circle").click();
    h.run_steps(2);
    click_sketch(&mut h, [0.0, 0.0]);
    click_sketch(&mut h, [8.0, 0.0]);
    idle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    button(&mut h, 1, "Hole");
    type_in(&mut h, "Diameter (mm)", "16");
    ok(&mut h);
    settle(&mut h, "the hole", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "hole")
    });
    let drilled = plate - std::f64::consts::PI * 64.0 * 10.0;
    assert!(
        (volume(&h) - drilled).abs() < 1e-2,
        "{} want {drilled}",
        volume(&h)
    );

    // 5. click an edge of the plate and round it
    fit(&mut h);
    let at = on_screen(&h, [0.0, -20.0, 10.0]);
    click(&mut h, at);
    let sel = h.state().shell.docs[0].selected;
    assert!(
        matches!(sel, Some((_, Some(Element::Edge(_))))),
        "a click on an edge selects it, got {sel:?}"
    );
    button(&mut h, 1, "Fillet");
    reach(
        &mut h,
        Some(egui::accesskit::Role::Button),
        "Add selected edge",
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    type_in(&mut h, "Radius (mm)", "3");
    ok(&mut h);
    settle(&mut h, "the fillet", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "fillet")
    });
    let rounded = drilled - (1.0 - std::f64::consts::FRAC_PI_4) * 9.0 * 60.0;
    assert!(
        (volume(&h) - rounded).abs() < 1e-2,
        "{} want {rounded}",
        volume(&h)
    );
}

/// A box 40 x 30 x 20 from the ribbon, looked at from above and fitted.
fn boxed() -> Harness<'static, App> {
    boxed_in(true)
}

fn boxed_in(confined: bool) -> Harness<'static, App> {
    let mut h = window_in(confined);
    button(&mut h, 1, "Box");
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    h
}

fn selected_face_is_at(h: &Harness<'static, App>, z: f64) -> bool {
    match h.state().shell.docs[0].selected {
        Some((b, Some(Element::Face(k)))) => h.state().shell.docs[0].body(b).unwrap().faces
            [k as usize]
            .as_ref()
            .unwrap()
            .positions
            .chunks(3)
            .all(|p| (p[2] - z).abs() < 1e-9),
        _ => false,
    }
}

#[test]
fn a_box_is_hollowed_open_at_the_face_that_was_clicked() {
    let mut h = boxed();
    // the top face, seen from the corner: a click a little inside the middle of it
    let at = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, at);
    assert!(
        selected_face_is_at(&h, 20.0),
        "{:?}",
        h.state().shell.docs[0].selected
    );
    button(&mut h, 1, "Shell");
    reach(
        &mut h,
        Some(egui::accesskit::Role::Button),
        "Add selected face",
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .click();
    h.run_steps(3);
    ok(&mut h);
    let want = 24000.0 - 36.0 * 26.0 * 18.0;
    settle(&mut h, "the shell", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "shell")
    });
    assert!((volume(&h) - want).abs() < 1e-2, "{}", volume(&h));
}

#[test]
fn an_edge_behind_the_part_is_not_picked_through_it_and_a_click_on_nothing_clears() {
    let mut h = boxed();
    // the corner of the box that is furthest from the eye is behind the box: the click lands on a
    // face, never on that hidden edge
    let hidden = on_screen(&h, [0.0, 30.0, 0.0]);
    click(&mut h, hidden);
    let sel = h.state().shell.docs[0].selected;
    assert!(
        !matches!(sel, Some((_, Some(Element::Edge(_))))),
        "a hidden edge was picked: {sel:?}"
    );
    // the edge in front is picked
    let near = on_screen(&h, [40.0, 30.0, 10.0]);
    click(&mut h, near);
    assert!(
        matches!(
            h.state().shell.docs[0].selected,
            Some((_, Some(Element::Edge(_))))
        ),
        "{:?}",
        h.state().shell.docs[0].selected
    );
    // a click on the empty background clears the selection
    let rect = h.state().shell.viewport_rects[&0];
    click(&mut h, rect.min + egui::vec2(8.0, 8.0));
    assert_eq!(h.state().shell.docs[0].selected, None);
}

#[test]
fn the_mouse_turns_pans_and_zooms_the_view_and_undo_and_redo_are_on_the_keyboard() {
    let mut h = boxed();
    let rect = h.state().shell.viewport_rects[&0];
    let start = h.state().shell.docs[0].camera;
    let c = rect.center();
    // left button drag: orbit
    h.hover_at(c);
    h.step();
    h.drag_at(c);
    h.step();
    h.hover_at(c + egui::vec2(60.0, 20.0));
    h.step();
    h.drop_at(c + egui::vec2(60.0, 20.0));
    h.run_steps(3);
    let turned = h.state().shell.docs[0].camera;
    assert!(
        turned.yaw() != start.yaw() || turned.pitch() != start.pitch(),
        "the view did not turn"
    );
    // the wheel zooms
    h.hover_at(c);
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 120.0),
        phase: egui::TouchPhase::Move,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(3);
    let zoomed = h.state().shell.docs[0].camera;
    assert!(
        (zoomed.distance - turned.distance).abs() > 1e-6,
        "the wheel did nothing"
    );
    // undo and redo with the keys: the box goes and comes back
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle(&mut h, "the undo", |a| a.shell.docs[0].bodies.is_empty());
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    );
    settle(&mut h, "the redo", |a| !a.shell.docs[0].bodies.is_empty());
}

/// A window on a session with a plate and a post saved as parts, and an empty assembly in front.
fn assembly_window() -> Harness<'static, App> {
    let mut h = window();
    for (name, size) in [("plate", [80, 60, 6]), ("post", [6, 6, 40])] {
        let d = call(&h, "part.new", json!({}))["result"]["doc"].clone();
        call(
            &h,
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
        );
        call(
            &h,
            "document.save",
            json!({"doc": d, "path": format!("{name}.sforge"), "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": d, "discard": true}));
    }
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell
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
    // both at the origin on purpose (the post stands in the plate's corner): a Place with no
    // position puts the new component beside the others
    for f in ["plate.sforge", "post.sforge"] {
        call(
            &h,
            "assembly.place",
            json!({"path": f, "position": [0, 0, 0]}),
        );
    }
    settle(&mut h, "two components", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components.len() == 2)
    });
    h.run_steps(3);
    h
}

fn click_model(h: &mut Harness<'static, App>, p: [f64; 3]) {
    let a = h.state().shell.active;
    let rect = h.state().shell.viewport_rects[&a];
    let cam = h.state().shell.docs[a].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .unwrap();
    click(h, egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32));
}

#[test]
fn a_click_in_an_assembly_names_the_component_and_in_a_mate_window_it_names_the_face() {
    let mut h = assembly_window();
    let a = h.state().shell.active;
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    // with no window open a click chooses the component, as it always did
    click_model(&mut h, [40.0, 30.0, 6.0]);
    assert!(
        matches!(h.state().shell.docs[a].selected, Some((_, None))),
        "{:?}",
        h.state().shell.docs[a].selected
    );
    // in the Mate window a click chooses the face under the pointer
    button(&mut h, 1, "Mate");
    click_model(&mut h, [40.0, 30.0, 6.0]);
    assert!(
        matches!(
            h.state().shell.docs[a].selected,
            Some((_, Some(Element::Face(_))))
        ),
        "{:?}",
        h.state().shell.docs[a].selected
    );
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        "Use the selected face or edge for First face or edge (stays)",
    )
    .click();
    h.run_steps(3);
    click_model(&mut h, [3.0, 3.0, 40.0]);
    h.get_by_role_and_label(
        egui::accesskit::Role::Button,
        "Use the selected face or edge for Second face or edge (moves)",
    )
    .click();
    h.run_steps(3);
    ok(&mut h);
    settle(&mut h, "the mate", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    let c = &h.state().shell.docs[a]
        .assembly
        .as_ref()
        .unwrap()
        .constraints[0];
    assert_eq!(c.kind, "mate");
}

/// A sketch on the front plane (x across, z up) with one rectangle drawn with two clicks.
fn front_rectangle(h: &mut Harness<'static, App>, from: V2, to: V2) {
    button(h, 1, "Start 2D Sketch");
    h.get_by_label("XZ plane (front)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(h, from);
    click_sketch(h, to);
    idle(h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
}

#[test]
fn a_ring_is_turned_from_a_rectangle_drawn_beside_the_axis() {
    let mut h = window();
    front_rectangle(&mut h, [5.0, 0.0], [10.0, 20.0]);
    button(&mut h, 1, "Revolve");
    // the default turns about the sketch's X axis; this ring stands on its Y axis
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Turn about")
        .click();
    h.run_steps(3);
    h.get_by_label("The sketch's Y axis").click();
    h.run_steps(3);
    ok(&mut h);
    settle(&mut h, "the ring", |a| !a.shell.docs[0].bodies.is_empty());
    // a tube: radii 5 and 10, 20 tall
    let want = std::f64::consts::PI * (100.0 - 25.0) * 20.0;
    assert!(
        (volume(&h) - want).abs() < 1e-2,
        "{} want {want}",
        volume(&h)
    );
}

#[test]
fn a_hole_is_copied_in_a_row_from_the_pattern_window() {
    let mut h = window();
    // a plate 60 x 40 x 10 and a hole of 16 at the middle, as in the first walkthrough
    button(&mut h, 1, "Start 2D Sketch");
    h.get_by_label("XY plane (top)").click();
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-30.0, -20.0]);
    click_sketch(&mut h, [30.0, 20.0]);
    idle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    button(&mut h, 1, "Extrude");
    type_in(&mut h, "Distance (mm)", "10");
    ok(&mut h);
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    button(&mut h, 4, "Top");
    h.run_steps(30);
    fit(&mut h);
    let at = on_screen(&h, [10.0, 5.0, 10.0]);
    click(&mut h, at);
    button(&mut h, 1, "Start 2D Sketch");
    settle(&mut h, "the sketch on the face", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Circle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-20.0, 0.0]);
    click_sketch(&mut h, [-14.0, 0.0]);
    idle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    button(&mut h, 1, "Hole");
    type_in(&mut h, "Diameter (mm)", "12");
    ok(&mut h);
    settle(&mut h, "the hole", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "hole")
    });
    // the pattern window: the hole is ticked, three copies 20 apart along x
    button(&mut h, 1, "Rectangular Pattern");
    let tick = h
        .get_all_by_role(egui::accesskit::Role::CheckBox)
        .find(|n| {
            let l = n
                .accesskit_node()
                .label()
                .unwrap_or_default()
                .to_lowercase();
            l.starts_with("features to copy") && l.contains("hole")
        })
        .expect("the hole in the list of features");
    tick.click();
    h.run_steps(3);
    ok(&mut h);
    settle(&mut h, "the pattern", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "pattern")
    });
    // holes at x = -20, 0 and 20, each 12 across and through the 10-thick plate
    let want = 60.0 * 40.0 * 10.0 - 3.0 * std::f64::consts::PI * 36.0 * 10.0;
    assert!(
        (volume(&h) - want).abs() < 1e-2,
        "{} want {want}",
        volume(&h)
    );
}

#[test]
fn every_drop_down_list_in_a_window_has_a_name() {
    let mut h = window();
    front_rectangle(&mut h, [5.0, 0.0], [10.0, 20.0]);
    for button_name in ["Revolve", "Extrude", "Hole", "Mirror"] {
        button(&mut h, 1, button_name);
        let combos: Vec<_> = h
            .query_all_by_role(egui::accesskit::Role::ComboBox)
            .collect();
        assert!(
            !combos.is_empty() || button_name == "Hole",
            "{button_name} has no drop-down?"
        );
        for c in combos {
            assert!(
                c.accesskit_node().label().is_some_and(|l| !l.is_empty()),
                "a drop-down in {button_name} has no name"
            );
        }
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
    }
}

/// The folder the test's file dialogs open in, so nothing is written anywhere else.
/// The box for a file's name in the file dialog.
fn name_box<'a>(h: &'a Harness<'static, App>) -> egui_kittest::Node<'a> {
    h.get_by_label(sf_gui::filebrowser::NAME_FIELD)
}

fn work_folder(h: &mut Harness<'static, App>, name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-walk-files-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    h.state_mut().shell.last_folder = Some(dir.clone());
    dir
}

#[test]
fn a_part_is_saved_through_the_file_dialog_closed_and_opened_again_through_it() {
    let mut h = boxed_in(false);
    let dir = work_folder(&mut h, "save");
    button(&mut h, 0, "Save As");
    h.run_steps(8);
    // the name is typed in the box at the bottom
    name_box(&h).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    name_box(&h).type_text("walk.sforge");
    h.run_steps(2);
    // the dialog's own Save button is the last one in the window (the ribbon has one too)
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Save")
        .last()
        .unwrap()
        .click();
    h.run_steps(10);
    settle(&mut h, "the file", |_| dir.join("walk.sforge").exists());
    assert!(h.state().shell.picking.is_none(), "the dialog closes");
    settle(&mut h, "the title", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.title == "walk" || d.title == "walk.sforge")
    });
    // close it, and open it again from the dialog by clicking the file in the list
    let v = volume(&h);
    call(&h, "document.close", json!({"discard": true}));
    h.run_steps(5);
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Open")
        .next()
        .unwrap()
        .click();
    h.run_steps(8);
    h.get_all_by_role(egui::accesskit::Role::Button)
        .find(|n| {
            n.accesskit_node()
                .label()
                // the dialog's entry is called "File walk.sforge" (the Home screen's list of
                // recent files has the same name without "File")
                .is_some_and(|l| l == "File walk.sforge")
        })
        .expect("the file in the list")
        .click();
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(10);
    settle(&mut h, "the part is open again", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.is_some() && !d.bodies.is_empty())
    });
    assert!((volume(&h) - v).abs() < 1e-6, "{} vs {v}", volume(&h));
}

fn right_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
}

#[test]
fn the_right_button_opens_a_menu_that_hides_the_chosen_body_and_shows_all_again() {
    let mut h = boxed();
    let at = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, at);
    assert!(h.state().shell.docs[0].selected.is_some());
    right_click(&mut h, at);
    h.get_by_label("Hide selected").click();
    h.run_steps(5);
    assert_eq!(
        h.state().shell.docs[0].hidden.len(),
        1,
        "the body is hidden"
    );
    // a hidden body is not under the pointer
    click(&mut h, at);
    assert_eq!(h.state().shell.docs[0].selected, None);
    right_click(&mut h, at);
    h.get_by_label("Show all").click();
    h.run_steps(5);
    assert!(h.state().shell.docs[0].hidden.is_empty());
    click(&mut h, at);
    assert!(
        h.state().shell.docs[0].selected.is_some(),
        "and it can be picked again"
    );
    // the menu also turns the view
    right_click(&mut h, at);
    h.get_by_label("Top").click();
    h.run_steps(30);
    assert!(h.state().shell.docs[0].camera.towards_eye()[2] > 0.99);
}

#[test]
fn a_drawing_of_the_part_that_is_open_takes_it_from_the_list_of_open_documents() {
    let mut h = boxed();
    // an unsaved part is in the list too, marked as not saved
    call(&h, "drawing.new", json!({}));
    settle(&mut h, "the drawing", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(DocKind::Drawing) && d.id.is_some())
    });
    let drawing = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(drawing);
    h.run_steps(3);
    button(&mut h, 3, "Base View");
    h.get_by_role_and_label(
        egui::accesskit::Role::ComboBox,
        "Part or assembly: an open document",
    )
    .click();
    h.run_steps(3);
    h.get_by_label_contains("(not saved)");
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    // saved, it is
    let part = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Part))
        .unwrap();
    let id = h.state().shell.docs[part].id.clone().unwrap();
    call(
        &h,
        "document.save",
        json!({"doc": id, "path": "box.sforge", "overwrite": true}),
    );
    settle(&mut h, "its file", |a| a.shell.docs[part].path.is_some());
    // a saved drawing is not a part to draw: it is not in the list
    let did = h.state().shell.docs[drawing].id.clone().unwrap();
    call(
        &h,
        "document.save",
        json!({"doc": did, "path": "sheet.sforge", "overwrite": true}),
    );
    settle(&mut h, "its file", |a| a.shell.docs[drawing].path.is_some());
    button(&mut h, 3, "Base View");
    h.get_by_role_and_label(
        egui::accesskit::Role::ComboBox,
        "Part or assembly: an open document",
    )
    .click();
    h.run_steps(3);
    let title = h.state().shell.docs[part].title.clone();
    assert_eq!(
        h.query_all_by_label("sheet.sforge")
            .filter(|n| n.rect().min.x > 1000.0 && n.rect().min.y > 100.0)
            .count(),
        0,
        "the drawing is not an entry in the list"
    );
    // (the tab has the same name; the list's entry is the first, at the right)
    h.get_all_by_label(&title).next().unwrap().click();
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.as_ref().unwrap().values["file"]
            .as_str()
            .unwrap()
            .ends_with("box.sforge")
    );
    ok(&mut h);
    settle(&mut h, "the view", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.views.len() == 1))
    });
}

/// Pick an entry of a drop-down list by its name and the words of the entry.
fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    // (Operation is a row of picture buttons, named "Operation: <what it does>")
    let picture = format!("{list}: {entry}");
    if h.query_by_role_and_label(egui::accesskit::Role::Button, &picture)
        .is_some()
    {
        h.get_by_role_and_label(egui::accesskit::Role::Button, &picture)
            .scroll_to_me();
        h.run_steps(3);
        h.get_by_role_and_label(egui::accesskit::Role::Button, &picture)
            .click();
        h.run_steps(3);
        return;
    }
    reach(h, Some(egui::accesskit::Role::ComboBox), list);
    // the panel may scroll: with larger text the box can be below the fold
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    // the list scrolls: with larger text fewer entries are in view, so bring the entry into view
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .scroll_to_me();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

/// What an M8 groove takes out of a hole of 6.8 (the tap drill) in a turn, by the basic profile.
fn groove_m8_per_turn() -> f64 {
    let (p, r_out, drill) = (1.25_f64, 4.0_f64, 6.8_f64);
    let r_in = (8.0 - 1.0825 * p) / 2.0;
    let k = 2.0 * (std::f64::consts::PI / 6.0).tan();
    let start = drill / 2.0;
    let n = 50_000;
    let mut moment = 0.0;
    for i in 0..n {
        let r = start + (r_out - start) * (f64::from(i) + 0.5) / f64::from(n);
        moment += r * (0.75 * p - (r - r_in) * k) * (r_out - start) / f64::from(n);
    }
    2.0 * std::f64::consts::PI * moment
}

#[test]
fn a_tapped_hole_with_the_thread_cut_is_made_by_choosing_the_screw_size() {
    let mut h = window();
    // a plate 60 x 40 x 10 as before, and one circle on its top for the hole
    button(&mut h, 1, "Start 2D Sketch");
    h.get_by_label("XY plane (top)").click();
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Rectangle").click();
    h.run_steps(2);
    click_sketch(&mut h, [-30.0, -20.0]);
    click_sketch(&mut h, [30.0, 20.0]);
    idle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    button(&mut h, 1, "Extrude");
    type_in(&mut h, "Distance (mm)", "10");
    ok(&mut h);
    settle(&mut h, "the plate", |a| !a.shell.docs[0].bodies.is_empty());
    button(&mut h, 4, "Top");
    h.run_steps(30);
    fit(&mut h);
    let at = on_screen(&h, [10.0, 5.0, 10.0]);
    click(&mut h, at);
    button(&mut h, 1, "Start 2D Sketch");
    settle(&mut h, "the sketch on the face", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Circle").click();
    h.run_steps(2);
    click_sketch(&mut h, [0.0, 0.0]);
    click_sketch(&mut h, [3.0, 0.0]);
    idle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
    // the Hole window: a size from the list, tapped, the thread cut
    button(&mut h, 1, "Hole");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Diameter (mm)")
            .is_some(),
        "no size chosen: the diameter is asked for"
    );
    choose(&mut h, "Thread or screw size: kind", "Metric, coarse");
    choose(&mut h, "Thread or screw size: size", "M8");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Diameter (mm)")
            .is_none(),
        "a size chosen: the table gives the diameter"
    );
    // changing one's mind: no size brings the diameter back, and a size is chosen again
    choose(&mut h, "Thread or screw size: kind", "(none)");
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Diameter (mm)")
            .is_some(),
        "no size again: the diameter is back"
    );
    choose(&mut h, "Thread or screw size: kind", "Metric, coarse");
    assert!(
        h.query_by_role_and_label(
            egui::accesskit::Role::ComboBox,
            "Thread or screw size: size"
        )
        .is_some()
    );
    choose(&mut h, "Thread or screw size: size", "M8");
    choose(&mut h, "The hole is for", "A thread is cut in it");
    h.get_by_label("Cut the thread as shape").click();
    h.run_steps(3);
    ok(&mut h);
    settle(&mut h, "the hole", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "hole")
    });
    let pi = std::f64::consts::PI;
    // through 10 mm of plate: the tap drill's cylinder and 8 turns of groove
    let want = 60.0 * 40.0 * 10.0 - (pi * 3.4 * 3.4 * 10.0 + 8.0 * groove_m8_per_turn());
    assert!(
        (volume(&h) - want).abs() < 0.5,
        "{} want {want}",
        volume(&h)
    );
    // the part lists the thread
    let t = call(&h, "part.threads", json!({}));
    assert_eq!(t["result"]["threads"][0]["designation"], "M8");
    assert_eq!(t["result"]["threads"][0]["modelled"], true);
}

#[test]
fn a_thread_is_put_on_a_shaft_by_clicking_its_round_face() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 4, "b": 30}),
    );
    settle(&mut h, "the shaft", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    // the side of the shaft that faces the eye (the view looks from +x, -y, above)
    let r = 4.0 * std::f64::consts::FRAC_1_SQRT_2;
    let at = on_screen(&h, [r, -r, 15.0]);
    click(&mut h, at);
    assert!(
        matches!(
            h.state().shell.docs[0].selected,
            Some((_, Some(Element::Face(_))))
        ),
        "{:?}",
        h.state().shell.docs[0].selected
    );
    button(&mut h, 1, "Thread");
    reach(
        &mut h,
        Some(egui::accesskit::Role::Button),
        "Add selected face",
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .click();
    h.run_steps(3);
    choose(&mut h, "Thread: kind", "Metric, coarse");
    choose(&mut h, "Thread: size", "M8");
    h.get_by_label("Cut the thread as shape").click();
    h.run_steps(3);
    ok(&mut h);
    settle(&mut h, "the thread", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "thread")
    });
    let pi = std::f64::consts::PI;
    // 30 long, the space between the ridges for 24 turns
    let r1 = (8.0 - 1.0825 * 1.25) / 2.0;
    let k = 2.0 * (pi / 6.0).tan();
    let n = 50_000;
    let mut moment = 0.0;
    for i in 0..n {
        let rr = r1 + (4.0 - r1) * (f64::from(i) + 0.5) / f64::from(n);
        let ridge = 0.75 * 1.25 - (rr - r1) * k;
        moment += rr * (1.25 - ridge) * (4.0 - r1) / f64::from(n);
    }
    let removed = 24.0 * 2.0 * pi * moment;
    let before = pi * 16.0 * 30.0;
    let got = before - volume(&h);
    assert!(
        got > 0.9 * removed && got < 1.01 * removed,
        "{got} against {removed}"
    );
}

/// The z of the lowest point of a body, by its name.
fn lowest(bodies: &[sf_viewport::Body], name: &str) -> f64 {
    let b = bodies.iter().find(|b| b.name == name).unwrap();
    b.bounds().unwrap().0[2]
}

/// Drag a slider from its left end to beyond its right end (or the other way: press near the left
/// end and pull past it), so that it ends exactly at 1 (or 0).
fn drag_slider(h: &mut Harness<'static, App>, label: &str, to_end: bool) {
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, label)
        .rect();
    let from = r.left_center() + egui::vec2(4.0, 0.0);
    let to = if to_end {
        r.right_center() + egui::vec2(60.0, 0.0)
    } else {
        r.left_center() - egui::vec2(60.0, 0.0)
    };
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    h.run_steps(3);
}

#[test]
fn an_exploded_view_is_made_with_steps_and_played_with_the_slider() {
    let mut h = assembly_window();
    let a = h.state().shell.active;
    let before = lowest(&h.state().shell.docs[a].bodies, "post:1");
    let plate_before = lowest(&h.state().shell.docs[a].bodies, "plate:1");
    // a new view, one step: the post 30 mm up
    h.get_by_role_and_label(egui::accesskit::Role::Button, "New exploded view")
        .click();
    settle(&mut h, "the view", |s| s.shell.explo.views.len() == 1);
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Move post:1")
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Move post:1")
        .click();
    h.run_steps(3);
    choose(&mut h, "Step direction", "Up (+Z)");
    type_in(&mut h, "Step distance (mm)", "30");
    // the panel scrolls: the button is below the fold until it is brought into view
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add step")
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add step")
        .click();
    settle(&mut h, "the step", |s| {
        s.shell
            .explo
            .views
            .first()
            .is_some_and(|v| v.steps.len() == 1)
    });
    h.run_steps(3);
    let step = h.state().shell.explo.views[0].steps[0].clone();
    assert_eq!(
        (step.components.clone(), step.distance),
        (vec!["post:1".to_owned()], 30.0)
    );
    // the slider all the way: the post is 30 up, the plate where it was, a trail is drawn
    drag_slider(&mut h, "Explode", true);
    settle(&mut h, "the parts pulled apart", |s| {
        !s.shell.docs[a].explosion.is_empty()
    });
    h.run_steps(3);
    assert!(
        (h.state().shell.explo.t - 1.0).abs() < 1e-9,
        "{}",
        h.state().shell.explo.t
    );
    let after = lowest(&h.state().shell.docs[a].bodies, "post:1");
    assert!(
        (after - before - 30.0).abs() < 1e-6,
        "{after} against {before} + 30"
    );
    assert!((lowest(&h.state().shell.docs[a].bodies, "plate:1") - plate_before).abs() < 1e-9);
    assert_eq!(h.state().shell.explo.trails.len(), 1);
    let t = h.state().shell.explo.trails[0];
    assert!((t.end[2] - t.start[2] - 30.0).abs() < 1e-6, "{t:?}");
    // the assembly itself did not change: the parts as built are kept
    let kept = lowest(
        h.state().shell.docs[a].assembled.as_ref().unwrap(),
        "post:1",
    );
    assert!((kept - before).abs() < 1e-9);
    // half way: half the distance
    drag_slider(&mut h, "Explode", false);
    settle(&mut h, "assembled again", |s| {
        s.shell.docs[a].explosion.is_empty()
    });
    assert!((lowest(&h.state().shell.docs[a].bodies, "post:1") - before).abs() < 1e-9);
    assert!(h.state().shell.docs[a].assembled.is_none());
    // play: it runs from assembled to pulled apart by itself
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play the view")
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Play the view")
        .click();
    h.run_steps(2);
    assert!(h.state().shell.explo.playing);
    settle(&mut h, "the end of the play", |s| {
        s.shell.explo.t >= 1.0 && !s.shell.explo.playing
    });
    settle(&mut h, "pulled apart", |s| {
        (lowest(&s.shell.docs[a].bodies, "post:1") - before - 30.0).abs() < 1e-6
    });
    // the automatic steps replace the view's steps: one for every loose part
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Automatic steps")
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Automatic steps")
        .click();
    settle(&mut h, "automatic steps", |s| {
        s.shell.explo.views[0].steps.len() == 1 && s.shell.explo.views[0].steps[0].id != step.id
    });
    // taking the step away leaves the view empty, and the parts come back together
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove step 1")
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove step 1")
        .click();
    settle(&mut h, "no steps", |s| {
        s.shell.explo.views[0].steps.is_empty()
    });
    // and the view can go
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove the view")
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove the view")
        .click();
    settle(&mut h, "no views", |s| s.shell.explo.views.is_empty());
}

#[test]
fn a_spring_is_wound_from_the_coil_window_and_the_ring_turns_about_the_world_axis() {
    let mut h = window();
    // the Coil window's own numbers: wire 2, radius 10, five turns of 5
    button(&mut h, 1, "Coil");
    type_in(&mut h, "Turns", "4");
    ok(&mut h);
    settle(&mut h, "the coil", |a| !a.shell.docs[0].bodies.is_empty());
    let pi = std::f64::consts::PI;
    let want = pi * 1.0 * 2.0 * pi * 10.0 * 4.0;
    assert!(
        (volume(&h) - want).abs() < 3e-3 * want,
        "{} want {want}",
        volume(&h)
    );
    // a left-handed one of rectangular wire, as a second body
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Coil")
        .next()
        .unwrap()
        .click();
    h.run_steps(3);
    choose(&mut h, "Wire", "Rectangular wire");
    choose(&mut h, "Winding", "Left-handed");
    choose(&mut h, "Operation", "Make a separate body");
    type_in(&mut h, "Radius of the coil (mm)", "30");
    ok(&mut h);
    settle(&mut h, "two bodies", |a| a.shell.docs[0].bodies.len() == 2);
    // the Revolve window can name a world axis
    button(&mut h, 1, "Revolve");
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Turn about");
    h.key_press(egui::Key::Escape);
}

/// A circle of radius 4 drawn on the top face of the box, the sketch finished.
fn circle_on_the_top_face(h: &mut Harness<'static, App>) {
    let at = on_screen(h, [20.0, 15.0, 20.0]);
    click(h, at);
    assert!(selected_face_is_at(h, 20.0));
    button(h, 1, "Start 2D Sketch");
    settle(h, "the sketch on the face", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_label("Circle").click();
    h.run_steps(2);
    // (the sketch's origin is the corner of the face: the middle is at 20, 15)
    click_sketch(h, [20.0, 15.0]);
    click_sketch(h, [24.0, 15.0]);
    idle(h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Finish Sketch")
        .click();
    h.run_steps(5);
}

#[test]
fn a_cut_from_a_sketch_on_a_face_goes_into_the_part_without_reversing() {
    let mut h = boxed();
    circle_on_the_top_face(&mut h);
    button(&mut h, 1, "Extrude");
    type_in(&mut h, "Distance (mm)", "5");
    choose(&mut h, "Operation", "Cut from the part");
    h.run_steps(3);
    // the dialog turned the direction for the person, and said so
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["reversed"],
        json!(true)
    );
    assert!(
        h.query_by_label_contains("so the cut goes into the part")
            .is_some()
    );
    ok(&mut h);
    settle(&mut h, "the cut", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "extrude")
    });
    // the radius the circle got (the sketch snaps to its grid): the volume is the formula of it
    let id = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "sketch")
        .unwrap()
        .id;
    let got = call(&h, "feature.get", json!({"feature": id}));
    let r = got["result"]["feature"]["sketch"]["entities"][0]["radius"]
        .as_f64()
        .unwrap();
    assert!(r > 1.0, "a circle");
    let want = 24000.0 - std::f64::consts::PI * r * r * 5.0;
    assert!(
        (volume(&h) - want).abs() < 1e-2,
        "{} want {want}",
        volume(&h)
    );
}

#[test]
fn a_cut_that_removes_nothing_says_so_in_the_status_line() {
    let mut h = boxed();
    circle_on_the_top_face(&mut h);
    button(&mut h, 1, "Extrude");
    type_in(&mut h, "Distance (mm)", "5");
    choose(&mut h, "Operation", "Cut from the part");
    // the person turns the direction back: the cut goes out into the air
    h.get_by_label("Reverse the direction").click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["reversed"],
        json!(false)
    );
    ok(&mut h);
    settle(&mut h, "the warning", |a| {
        a.shell.status == "Extrude: nothing was cut; try Reverse the direction"
    });
    assert!((volume(&h) - 24000.0).abs() < 1e-6);
}

/// Where the eight corners of the box [lo, hi] are in the view, and the size of the view.
fn corners_in_view(h: &Harness<'static, App>, lo: [f64; 3], hi: [f64; 3]) -> Vec<String> {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (w, ht) = (f64::from(rect.width()), f64::from(rect.height()));
    let mut outside = Vec::new();
    for x in [lo[0], hi[0]] {
        for y in [lo[1], hi[1]] {
            for z in [lo[2], hi[2]] {
                match cam.project([x, y, z], w, ht) {
                    Some((px, py, _)) if (0.0..=w).contains(&px) && (0.0..=ht).contains(&py) => {}
                    other => outside.push(format!("{:?} -> {other:?} in {w} x {ht}", [x, y, z])),
                }
            }
        }
    }
    outside
}

#[test]
fn fit_shows_a_body_that_was_moved_with_all_its_corners_inside_the_view() {
    let mut h = boxed();
    assert!(corners_in_view(&h, [0.0; 3], [40.0, 30.0, 20.0]).is_empty());
    button(&mut h, 1, "Move Body");
    type_in(&mut h, "Shift in X (mm)", "30");
    // while the dialog shows the moved box, Fit has the moved box in view
    // the preview of the typed shift: an earlier preview (the dialog's first, or one made while
    // only part of the number was typed) is not the moved box
    settle(&mut h, "the preview of the moved box", |a| {
        a.shell.docs[0].preview.as_ref().is_some_and(|bodies| {
            bodies
                .iter()
                .flat_map(|b| b.edges.iter().flatten())
                .map(|p| p[0])
                .fold(f64::MIN, f64::max)
                > 69.0
        })
    });
    fit(&mut h);
    let out = corners_in_view(&h, [30.0, 0.0, 0.0], [70.0, 30.0, 20.0]);
    assert!(out.is_empty(), "the preview is partly outside: {out:?}");
    ok(&mut h);
    settle(&mut h, "the move", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "move")
    });
    settle(&mut h, "the moved body", |a| {
        a.shell.docs[0].bounds.is_some_and(|b| b.0[0] > 29.0)
    });
    // the view is of another shape than the one Fit used to assume (1.5 wide to 1 high): a
    // narrow window
    h.set_size(egui::vec2(760.0, 900.0));
    h.run_steps(5);
    let rect = h.state().shell.viewport_rects[&0];
    assert!(rect.width() < rect.height(), "{rect:?}");
    fit(&mut h);
    let out = corners_in_view(&h, [30.0, 0.0, 0.0], [70.0, 30.0, 20.0]);
    assert!(out.is_empty(), "the moved box is partly outside: {out:?}");
    // and the box fills the view, it is not fitted to something else
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let xs: Vec<f64> = [30.0, 70.0]
        .iter()
        .flat_map(|&x| {
            [0.0, 30.0]
                .iter()
                .flat_map(move |&y| [0.0, 20.0].iter().map(move |&z| [x, y, z]))
        })
        .filter_map(|p| cam.project(p, f64::from(rect.width()), f64::from(rect.height())))
        .map(|(x, _, _)| x)
        .collect();
    let spread =
        xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
    assert!(spread > 0.4 * f64::from(rect.width()), "{spread}");
}

/// Is the ribbon button of this name drawn as the tool in use?
fn lit(h: &Harness<'static, App>, label: &str) -> bool {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .next()
        .unwrap()
        .accesskit_node()
        .toggled()
        == Some(egui::accesskit::Toggled::True)
}

#[test]
fn a_ribbon_button_is_lit_while_its_window_is_open_and_not_after_it_is_gone() {
    let mut h = boxed();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    assert!(!lit(&h, "Import") && !lit(&h, "Extrude"));
    // Import: lit while the file dialog is there, plain after Escape
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Import")
        .next()
        .unwrap()
        .click();
    h.run_steps(8);
    assert!(h.state().shell.picking.is_some(), "the file dialog is open");
    assert!(lit(&h, "Import"), "lit while its dialog is open");
    assert!(!lit(&h, "Extrude"), "and no other button is");
    h.key_press(egui::Key::Escape);
    h.run_steps(8);
    assert!(h.state().shell.picking.is_none(), "Escape closes it");
    assert!(!lit(&h, "Import"), "plain again after Escape");
    // a feature window: lit while it is open, plain after Cancel
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fillet")
        .next()
        .unwrap()
        .click();
    h.run_steps(5);
    assert!(lit(&h, "Fillet"));
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(5);
    assert!(!lit(&h, "Fillet"));
}

#[test]
fn measuring_an_edge_by_clicking_near_its_ends_gives_the_exact_length() {
    let mut h = boxed();
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    let length = hi[0] - lo[0];
    assert!(length > 1.0);
    h.state_mut().shell.run_command("Measure");
    h.run_steps(2);
    // the near edge of the top face; each click lands a few pixels in from its end, on the face
    let centre = on_screen(&h, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, hi[2]]);
    for x in [lo[0], hi[0]] {
        let c = on_screen(&h, [x, lo[1], hi[2]]);
        let inward = (centre - c).normalized() * 5.0;
        click(&mut h, c + inward);
    }
    let (len, _) = h.state().shell.docs[0].measurement().expect("two points");
    assert!(
        (len - length).abs() < 1e-9,
        "{len} against the edge of {length}: {:?}",
        h.state().shell.docs[0].measure
    );
    assert!(
        h.state()
            .shell
            .status
            .starts_with(&format!("Distance {length:.3} mm")),
        "{}",
        h.state().shell.status
    );
}

/// A sketch on a plane with one thing in it, made through the session.
fn quick_sketch(h: &Harness<'static, App>, plane: &str, adds: &str, args: Value) -> i64 {
    let host = &h.state().shell.live.as_ref().unwrap().host;
    let id = host.call_as("test", "sketch.new", json!({"plane": plane}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    let mut a = args;
    a["sketch"] = json!(id);
    let r = host.call_as("test", adds, a);
    assert_eq!(r["ok"], json!(true), "{r}");
    id
}

#[test]
fn the_sweep_dialog_starts_with_a_closed_profile_and_an_open_path() {
    let mut h = window();
    // an open line first, then a rectangle, then another open line last
    let line1 = quick_sketch(
        &h,
        "XZ",
        "sketch.add_line",
        json!({"from": [0, 0], "to": [0, 30]}),
    );
    let rect = quick_sketch(
        &h,
        "XY",
        "sketch.add_rectangle",
        json!({"corner1": [0, 0], "corner2": [10, 5]}),
    );
    let line2 = quick_sketch(
        &h,
        "YZ",
        "sketch.add_line",
        json!({"from": [0, 0], "to": [20, 0]}),
    );
    settle(&mut h, "the sketches", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .filter(|f| f.kind == "sketch")
            .count()
            == 3
    });
    h.run_steps(3);
    button(&mut h, 1, "Sweep");
    let d = h.state().shell.dialog.as_ref().expect("the Sweep dialog");
    assert_eq!(
        d.values.get("sketch_id").and_then(Value::as_i64),
        Some(rect)
    );
    // the first open sketch, not the last one
    assert_eq!(d.values.get("path_id").and_then(Value::as_i64), Some(line1));
    assert_ne!(line1, line2);
}

#[test]
fn the_loft_dialog_warns_when_the_sketches_cross() {
    let mut h = window();
    quick_sketch(
        &h,
        "XY",
        "sketch.add_rectangle",
        json!({"corner1": [0, 0], "corner2": [10, 5]}),
    );
    quick_sketch(
        &h,
        "XZ",
        "sketch.add_circle",
        json!({"center": [5, 5], "radius": 3}),
    );
    settle(&mut h, "the sketches", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .filter(|f| f.kind == "sketch")
            .count()
            == 2
    });
    h.run_steps(3);
    button(&mut h, 1, "Loft");
    h.get_by_label_contains("The sketches cross");
}
