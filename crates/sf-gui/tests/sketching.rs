#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Drawing a sketch in the window: the tools, the constraints, the dimensions, dragging, deleting.
//! The clicks are real pointer events on the canvas; what they did is read from the session, and a
//! sketch drawn by hand is compared with one made by the commands an agent would use.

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
use sf_gui::sketchedit::{SketchView, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sketching-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2100.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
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

/// Start a sketch on the XY plane through the ribbon and the plane window.
fn start(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
}

fn view(h: &Harness<'static, App>) -> SketchView {
    h.state()
        .shell
        .sketch
        .as_ref()
        .unwrap()
        .view
        .clone()
        .unwrap()
}

fn idle(h: &mut Harness<'static, App>) {
    // everything sent has come back and the sketch has been read again
    settle(h, "the session to be free", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| {
            !s.busy
                && !s.dirty
                && s.queue.is_empty()
                && s.pending_move.is_none()
                && s.pending_shift.is_none()
        })
    });
    h.run_steps(3);
}

fn screen(h: &Harness<'static, App>, p: V2) -> egui::Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = h.state().shell.sketch.as_ref().unwrap().cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_at(h: &mut Harness<'static, App>, p: V2) {
    let at = screen(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

/// Press a tool's button. A tool under the arrow of a larger button (Centre Rectangle under
/// Rectangle, the ellipse under Circle, the other arcs under Arc) is chosen from that button's
/// menu, as a person does.
fn tool(h: &mut Harness<'static, App>, name: &str) {
    let parent = sf_gui::ribbon::groups("Sketch")
        .iter()
        .flat_map(|g| g.items.iter())
        .find(|i| {
            sf_gui::ribbon::drop_down(i.label)
                .iter()
                .any(|e| e.0 == name)
        })
        .map(|i| i.label);
    if let Some(parent) = parent {
        h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("{parent} menu"))
            .click();
        h.run_steps(4);
        h.get_by_role_and_label(egui::accesskit::Role::Button, name)
            .click();
    } else {
        h.get_by_label(name).click();
    }
    h.run_steps(2);
}

fn info(h: &Harness<'static, App>, feature: i64) -> Value {
    call(h, "sketch.info", json!({"sketch": feature}))["result"].clone()
}

fn feature(h: &Harness<'static, App>) -> i64 {
    h.state().shell.sketch.as_ref().unwrap().feature
}

#[test]
fn a_sketch_is_started_from_the_ribbon_on_a_plane_and_a_line_is_two_clicks() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    // it is in the part as a feature, and the canvas has the plane's name
    assert!(
        h.state().shell.docs[0]
            .features
            .iter()
            .any(|x| x.id == f && x.kind == "sketch")
    );
    assert_eq!(view(&h).plane_name, "XY");
    h.get_by_label("Sketch canvas");
    tool(&mut h, "Line");
    click_at(&mut h, [20.0, 10.0]);
    assert!(view(&h).entities.is_empty(), "one click draws nothing yet");
    click_at(&mut h, [60.0, 10.0]);
    idle(&mut h);
    let i = info(&h, f);
    let line = &i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "line")
        .unwrap()
        .clone();
    assert_eq!(
        (line["from"].clone(), line["to"].clone()),
        (json!([20.0, 10.0]), json!([60.0, 10.0]))
    );
    assert_eq!(line["length"], json!(40.0));
    assert_eq!(view(&h).entities.len(), 1);
    // drawn level, it is held level (inferred while drawing, on by default), and the window
    // says how free it is: 4 for the two ends, less the one the level constraint holds
    assert!(view(&h).constraints.iter().any(|c| c.kind == "horizontal"));
    h.get_by_label("3 degrees of freedom");
}

#[test]
fn a_sketch_drawn_by_hand_is_the_sketch_the_commands_make() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Rectangle");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [40.0, 30.0]);
    idle(&mut h);
    tool(&mut h, "Circle");
    click_at(&mut h, [20.0, 15.0]);
    click_at(&mut h, [25.0, 15.0]);
    idle(&mut h);
    let hand = info(&h, f);
    // the same, made as an agent would make it, in another part
    let other = sf_mcp::start_session(None);
    assert_eq!(
        other.call_as("t", "part.new", json!({"title": "Q"}))["ok"],
        json!(true)
    );
    let s = other.call_as("t", "sketch.new", json!({"plane": "XY"}))["result"]["sketch"].clone();
    for (n, a) in [
        (
            "sketch.add_rectangle",
            json!({"sketch": s, "corner1": [0.0, 0.0], "corner2": [40.0, 30.0], "weld": true}),
        ),
        (
            "sketch.add_circle",
            json!({"sketch": s, "center": [20.0, 15.0], "radius": 5.0, "weld": true}),
        ),
    ] {
        assert_eq!(other.call_as("t", n, a)["ok"], json!(true));
    }
    let agent = other.call_as("t", "sketch.info", json!({"sketch": s}))["result"].clone();
    // ids and the feature number differ in nothing that matters: compare what is drawn
    let strip = |v: &Value| {
        let mut out = vec![];
        for e in v["entities"].as_array().unwrap() {
            let mut e = e.clone();
            e.as_object_mut().unwrap().remove("id");
            e.as_object_mut().unwrap().remove("points");
            out.push(e.to_string());
        }
        out.sort();
        (
            out,
            v["constraints"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| c["kind"].to_string())
                .collect::<Vec<_>>(),
            v["status"]["degrees_of_freedom"].clone(),
            v["closed_regions"].clone(),
            v["points"].as_array().unwrap().len(),
        )
    };
    assert_eq!(strip(&hand), strip(&agent));
    assert_eq!(strip(&hand).3, json!(2));
    // the window joins what it draws to the points it was drawn on (as an agent does with
    // `weld`, changed on purpose 3 Nov 2026): the corner on the origin is the origin, so the
    // rectangle has 3 free corners (6) less 4 (level and upright sides) = 2, and the circle 3
    assert_eq!(strip(&hand).2, json!(5));
    assert_eq!(strip(&hand).4, 5, "origin, three corners and the centre");
}

fn count(v: &Value, kind: &str) -> usize {
    v["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .count()
}

#[test]
fn every_drawing_tool_draws_with_the_clicks_it_asks_for() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Arc");
    for p in [[0.0, 0.0], [10.0, 0.0], [0.0, 10.0]] {
        click_at(&mut h, p);
    }
    idle(&mut h);
    assert_eq!(count(&info(&h, f), "arc"), 1);
    tool(&mut h, "Slot");
    for p in [[30.0, 0.0], [60.0, 0.0], [45.0, 5.0]] {
        click_at(&mut h, p);
    }
    idle(&mut h);
    assert_eq!(count(&info(&h, f), "arc"), 3, "a slot has two round ends");
    tool(&mut h, "Polygon");
    click_at(&mut h, [0.0, 40.0]);
    click_at(&mut h, [10.0, 40.0]);
    idle(&mut h);
    assert!(count(&info(&h, f), "line") >= 2 + 6);
    // a polyline goes on until Enter, and a click on its start closes it
    tool(&mut h, "Polyline");
    for p in [[40.0, 40.0], [60.0, 40.0], [60.0, 55.0]] {
        click_at(&mut h, p);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    let lines_after_open = count(&info(&h, f), "line");
    tool(&mut h, "Polyline");
    for p in [[-40.0, 20.0], [-20.0, 20.0], [-20.0, 35.0], [-40.0, 20.0]] {
        click_at(&mut h, p);
    }
    idle(&mut h);
    assert_eq!(
        count(&info(&h, f), "line"),
        lines_after_open + 3,
        "closed by clicking the start"
    );
    // a spline likewise
    tool(&mut h, "Spline");
    for p in [[-60.0, 50.0], [-50.0, 60.0], [-40.0, 50.0]] {
        click_at(&mut h, p);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(count(&info(&h, f), "spline"), 1);
    // the centre rectangle
    tool(&mut h, "Centre Rectangle");
    click_at(&mut h, [-40.0, -40.0]);
    click_at(&mut h, [-30.0, -35.0]);
    idle(&mut h);
    assert!(view(&h).points.iter().any(|p| p.at == [-50.0, -45.0]));
}

#[test]
fn escape_takes_back_the_clicks_then_the_tool_then_the_selection() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Line");
    click_at(&mut h, [20.0, 10.0]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().clicks.len(), 1);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    let s = h.state().shell.sketch.as_ref().unwrap();
    assert!(s.clicks.is_empty() && s.tool != sf_gui::sketchedit::Tool::Select);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(
        h.state().shell.sketch.as_ref().unwrap().tool,
        sf_gui::sketchedit::Tool::Select
    );
    // nothing was drawn by all that
    assert!(view(&h).entities.is_empty());
}

#[test]
fn constraints_are_made_from_what_is_selected_and_the_buttons_say_when_they_do_not_fit() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [40.0, 5.0]);
    idle(&mut h);
    click_at_free(&mut h, [200.0, 200.0]);
    tool(&mut h, "Select");
    // nothing is selected: the buttons can still be pressed (since BUG-35 a button pressed
    // first waits for its objects to be clicked; they were grey before)
    assert!(
        !h.get_by_role_and_label(egui::accesskit::Role::Button, "Horizontal")
            .accesskit_node()
            .is_disabled()
    );
    // the line is selected by a click on it
    click_at(&mut h, [20.0, 2.5]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 1);
    let before = view(&h).dof;
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Horizontal")
        .click();
    h.run_steps(2);
    idle(&mut h);
    let v = view(&h);
    assert!(v.dof < before);
    assert!(v.constraints.iter().any(|c| c.kind == "horizontal"));
    let line = v.entities.iter().find(|e| e.kind == "line").unwrap();
    let (a, b) = v.line_ends(line).unwrap();
    assert!((a[1] - b[1]).abs() < 1e-6, "the line is level");
    // it shows in the list, and deleting it frees the line again
    let id = v
        .constraints
        .iter()
        .find(|c| c.kind == "horizontal")
        .unwrap()
        .id;
    h.get_by_label(&format!("Delete Horizontal {id}")).click();
    h.run_steps(2);
    idle(&mut h);
    assert!(!view(&h).constraints.iter().any(|c| c.kind == "horizontal"));
    assert_eq!(
        info(&h, f)["status"]["degrees_of_freedom"]
            .as_u64()
            .unwrap() as usize,
        before
    );
}

/// A click that lands on nothing (to drop the selection).
fn click_at_free(h: &mut Harness<'static, App>, p: V2) {
    click_at(h, p);
}

#[test]
fn a_dimension_asks_for_its_number_and_the_geometry_follows_it_and_the_list_changes_it() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [40.0, 0.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    click_at(&mut h, [20.0, 0.0]);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Dimension")
        .click();
    h.run_steps(3);
    // the window starts with what the line measures now
    h.get_by_label("Dimension value");
    assert_eq!(
        h.get_by_label("Dimension value").value().as_deref(),
        Some("40")
    );
    h.get_by_label("Dimension value").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Dimension value").type_text("25");
    h.run_steps(2);
    h.get_by_label("Set dimension").click();
    h.run_steps(2);
    idle(&mut h);
    let v = view(&h);
    let d = v.constraints.iter().find(|c| c.kind == "distance").unwrap();
    assert!(d.is_dimension() && (d.value - 25.0).abs() < 1e-9, "{d:?}");
    let line = v.entities.iter().find(|e| e.kind == "line").unwrap();
    let (a, b) = v.line_ends(line).unwrap();
    assert!(((b[0] - a[0]).hypot(b[1] - a[1]) - 25.0).abs() < 1e-6);
    // changed from the list with Enter: a number, then an expression over a parameter
    let name = d.name.clone();
    let label = format!("{name} value");
    h.get_by_label(&label).focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label(&label).type_text("30");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    idle(&mut h);
    let l = view(&h);
    let (a, b) = l
        .line_ends(l.entities.iter().find(|e| e.kind == "line").unwrap())
        .unwrap();
    assert!(((b[0] - a[0]).hypot(b[1] - a[1]) - 30.0).abs() < 1e-6);
    assert!(
        l.constraints
            .iter()
            .find(|c| c.is_dimension())
            .unwrap()
            .expression
            .is_empty(),
        "a number is a number"
    );
    assert_eq!(
        call(
            &h,
            "param.set",
            json!({"name": "w", "expression": "12 * 2"})
        )["ok"],
        json!(true)
    );
    // the window checks what is typed against the parameters it knows: it has to have them
    settle(&mut h, "the parameter", |a| {
        a.shell.docs[0].params.iter().any(|p| p.name == "w")
    });
    h.get_by_label(&label).focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label(&label).type_text("w");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    idle(&mut h);
    let l = view(&h);
    let (a, b) = l
        .line_ends(l.entities.iter().find(|e| e.kind == "line").unwrap())
        .unwrap();
    assert!(
        ((b[0] - a[0]).hypot(b[1] - a[1]) - 24.0).abs() < 1e-6,
        "the dimension follows the parameter"
    );
    assert_eq!(
        l.constraints
            .iter()
            .find(|c| c.is_dimension())
            .unwrap()
            .expression,
        "w"
    );
    let _ = f;
}

#[test]
fn a_point_is_dragged_with_the_pointer_and_the_constraints_hold() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 20.0]);
    click_at(&mut h, [40.0, 20.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    let from = screen(&h, [40.0, 20.0]);
    let to = screen(&h, [60.0, 35.0]);
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=4 {
        let t = k as f32 / 4.0;
        h.hover_at(from + (to - from) * t);
        h.run_steps(2);
    }
    h.drop_at(to);
    h.run_steps(2);
    idle(&mut h);
    let v = view(&h);
    assert!(
        v.points
            .iter()
            .any(|p| (p.at[0] - 60.0).abs() < 1e-6 && (p.at[1] - 35.0).abs() < 1e-6),
        "{:?}",
        v.points
    );
    // the origin cannot be dragged
    let o = screen(&h, [0.0, 0.0]);
    let away = screen(&h, [10.0, 10.0]);
    h.hover_at(o);
    h.step();
    h.drag_at(o);
    h.step();
    h.hover_at(away);
    h.run_steps(2);
    assert!(
        h.state().shell.sketch.as_ref().unwrap().drag.is_none(),
        "the origin is not picked up"
    );
    h.drop_at(away);
    h.run_steps(2);
    idle(&mut h);
    assert!(
        view(&h)
            .points
            .iter()
            .any(|p| p.origin && p.at == [0.0, 0.0])
    );
}

#[test]
fn delete_removes_the_selected_curve_and_undo_brings_it_back() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Circle");
    click_at(&mut h, [20.0, 20.0]);
    click_at(&mut h, [30.0, 20.0]);
    idle(&mut h);
    assert_eq!(count(&info(&h, f), "circle"), 1);
    tool(&mut h, "Select");
    click_at(&mut h, [30.0, 20.0]);
    h.key_press(egui::Key::Delete);
    h.run_steps(2);
    idle(&mut h);
    assert_eq!(count(&info(&h, f), "circle"), 0);
    // Undo is the session's, and the canvas follows
    h.state_mut().shell.run_command("Undo");
    settle(&mut h, "the circle back", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| s.view.as_ref().is_some_and(|v| !v.entities.is_empty()))
    });
    assert_eq!(count(&info(&h, f), "circle"), 1);
}

#[test]
fn what_an_agent_draws_in_the_sketch_shows_in_the_canvas_and_the_window_keeps_to_the_order() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    assert_eq!(
        call(
            &h,
            "sketch.add_circle",
            json!({"sketch": f, "center": [10, 10], "radius": 4})
        )["ok"],
        json!(true)
    );
    settle(&mut h, "the agent's circle", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| s.view.as_ref().is_some_and(|v| v.entities.len() == 1))
    });
    // several shapes in one go come out in the order they were clicked
    tool(&mut h, "Line");
    for (a, b) in [
        ([0.0, 0.0], [5.0, 0.0]),
        ([10.0, 5.0], [15.0, 5.0]),
        ([20.0, 10.0], [25.0, 10.0]),
    ] {
        click_at(&mut h, a);
        click_at(&mut h, b);
    }
    idle(&mut h);
    let v = view(&h);
    let ends: Vec<f64> = v
        .entities
        .iter()
        .filter(|e| e.kind == "line")
        .map(|e| v.line_ends(e).unwrap().0[0])
        .collect();
    assert_eq!(ends, vec![0.0, 10.0, 20.0]);
}

#[test]
fn finishing_leaves_the_sketch_in_the_part_and_it_can_be_edited_again_from_the_tree() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Rectangle");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [40.0, 30.0]);
    idle(&mut h);
    h.get_by_label("Finish Sketch").click();
    h.run_steps(3);
    assert!(h.state().shell.sketch.is_none());
    h.get_by_label("3D view");
    assert!(h.state().shell.docs[0].features.iter().any(|x| x.id == f));
    // the tree row opens it again
    h.state_mut().shell.sketch_enter(f);
    settle(&mut h, "the sketch again", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    assert_eq!(count(&info(&h, f), "line"), 4);
    assert_eq!(view(&h).regions, Some(1));
}

fn boxed_part() -> Harness<'static, App> {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| {
        a.shell.docs[0].bounds.is_some() && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    h
}

#[test]
fn a_sketch_is_started_on_the_selected_face_and_lies_in_it() {
    let mut h = boxed_part();
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    // the face whose nodes all lie at the top
    let (body, k) = {
        let d = &h.state().shell.docs[0];
        let b = &d.bodies[0];
        let k = b
            .faces
            .iter()
            .position(|f| {
                f.as_ref()
                    .is_some_and(|m| m.positions.chunks(3).all(|p| (p[2] - hi[2]).abs() < 1e-9))
            })
            .expect("a top face");
        (b.id, k as u32)
    };
    h.state_mut().shell.docs[0].selected = Some((body, Some(sf_viewport::Element::Face(k))));
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    // a face that is already chosen is the one to draw on: no question about planes
    assert!(h.query_by_label("XY plane (top)").is_none());
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    let v = view(&h);
    assert!((v.origin[2] - hi[2]).abs() < 1e-9, "{v:?}");
    assert!(
        v.normal[2] > 0.99,
        "looking down on the outside of the face: {:?}",
        v.normal
    );
    let _ = lo;
}

#[test]
fn a_click_on_the_shadow_of_an_edge_draws_that_edge_in_the_sketch() {
    let mut h = boxed_part();
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    start(&mut h);
    let f = feature(&h);
    let s = h.state().shell.sketch.as_ref().unwrap();
    // looking down on the plane the box casts a rectangle of its footprint
    // the four edges along the top and the four along the bottom; the four upright ones fall to
    // a point and are left out
    assert_eq!(s.ghosts.len(), 8);
    assert!(s.ghosts.iter().all(|g| {
        g.pts
            .windows(2)
            .map(|w| sf_gui::sketchedit::dist(w[0], w[1]))
            .sum::<f64>()
            > 1.0
    }));
    for g in &s.ghosts {
        for p in &g.pts {
            assert!(
                p[0] >= lo[0] - 1e-9
                    && p[0] <= hi[0] + 1e-9
                    && p[1] >= lo[1] - 1e-9
                    && p[1] <= hi[1] + 1e-9
            );
        }
    }
    tool(&mut h, "Project Geometry");
    // the edge along the bottom: from (lo.x, lo.y) to (hi.x, lo.y)
    click_at(&mut h, [(lo[0] + hi[0]) / 2.0, lo[1]]);
    h.run_steps(2);
    idle(&mut h);
    let i = info(&h, f);
    let lines: Vec<&Value> = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "line")
        .collect();
    assert!(!lines.is_empty(), "{i}");
    let near = |a: &Value, p: [f64; 2]| {
        (a[0].as_f64().unwrap() - p[0]).abs() < 1e-6 && (a[1].as_f64().unwrap() - p[1]).abs() < 1e-6
    };
    assert!(
        lines.iter().any(
            |l| (near(&l["from"], [lo[0], lo[1]]) && near(&l["to"], [hi[0], lo[1]]))
                || (near(&l["to"], [lo[0], lo[1]]) && near(&l["from"], [hi[0], lo[1]]))
        ),
        "{lines:?}"
    );
    // a click where there is no edge says so and draws nothing
    let before = view(&h).entities.len();
    click_at(&mut h, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]);
    h.run_steps(2);
    idle(&mut h);
    assert_eq!(view(&h).entities.len(), before);
    assert!(
        h.state().shell.status.contains("no edge"),
        "{}",
        h.state().shell.status
    );
}

#[test]
fn construction_and_auto_constrain_are_passed_on_to_what_is_drawn() {
    let mut h = window();
    start(&mut h);
    h.get_by_label("Construction").click();
    h.get_by_label("Auto-constrain").click();
    h.run_steps(2);
    tool(&mut h, "Line");
    click_at(&mut h, [10.0, 10.0]);
    click_at(&mut h, [50.0, 11.0]);
    idle(&mut h);
    let v = view(&h);
    let l = v.entities.iter().find(|e| e.kind == "line").unwrap();
    assert!(l.construction, "guide geometry");
    assert!(
        v.constraints.iter().any(|c| c.kind == "horizontal"),
        "nearly level: made level"
    );
    assert_eq!(v.regions, Some(0), "a guide encloses nothing");
}

#[test]
fn a_sketch_saved_in_a_file_is_edited_again_after_the_file_is_opened() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Rectangle");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [40.0, 30.0]);
    idle(&mut h);
    h.get_by_label("Finish Sketch").click();
    h.run_steps(3);
    let r = call(
        &h,
        "document.save",
        json!({"path": "plate.sforge", "overwrite": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let path = r["result"]["path"].as_str().unwrap().to_owned();
    // close the document, so that what is opened next can only come from the file
    h.state_mut().shell.close_document(0, false);
    settle(&mut h, "the document closed", |a| {
        !a.shell
            .docs
            .iter()
            .any(|d| d.features.iter().any(|f| f.kind == "sketch"))
    });
    let r = call(&h, "document.open", json!({"path": path}));
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the file", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.features.iter().any(|f| f.kind == "sketch"))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.features.iter().any(|f| f.kind == "sketch"))
        .unwrap();
    h.state_mut().shell.show_document(at);
    let id = h.state().shell.docs[at]
        .features
        .iter()
        .find(|f| f.kind == "sketch")
        .unwrap()
        .id;
    h.state_mut().shell.sketch_enter(id);
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    assert_eq!(
        view(&h)
            .entities
            .iter()
            .filter(|e| e.kind == "line")
            .count(),
        4
    );
    // and drawn into
    tool(&mut h, "Circle");
    click_at(&mut h, [20.0, 15.0]);
    click_at(&mut h, [25.0, 15.0]);
    idle(&mut h);
    assert_eq!(view(&h).regions, Some(2));
}

#[test]
fn shift_adds_to_the_selection_and_a_click_on_the_same_curve_takes_it_out_again() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [40.0, 5.0]);
    click_at(&mut h, [0.0, 30.0]);
    click_at(&mut h, [40.0, 40.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    click_at(&mut h, [20.0, 2.5]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 1);
    // without shift a click replaces the selection
    click_at(&mut h, [20.0, 35.0]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 1);
    // with it, it adds
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    h.run_steps(1);
    click_at(&mut h, [20.0, 2.5]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Parallel")
        .click();
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(3);
    idle(&mut h);
    assert!(
        info(&h, f)["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["kind"] == "parallel")
    );
    // shift on a curve that is selected takes it out
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    h.run_steps(1);
    click_at(&mut h, [20.0, 2.5]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 1);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(1);
    // a click on nothing clears it
    click_at(&mut h, [-30.0, -30.0]);
    assert!(
        h.state()
            .shell
            .sketch
            .as_ref()
            .unwrap()
            .selection
            .is_empty()
    );
}

#[test]
fn when_a_command_fails_those_waiting_behind_it_are_dropped() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    {
        let e = h.state_mut().shell.sketch.as_mut().unwrap();
        e.send(
            "sketch.add_line",
            json!({"from": [1.0, 1.0], "to": [1.0, 1.0]}),
        );
        e.send(
            "sketch.add_circle",
            json!({"center": [10.0, 10.0], "radius": 3.0}),
        );
    }
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(
        count(&info(&h, f), "circle"),
        0,
        "the circle was behind a line that failed"
    );
    // the line's failure is said, in plain words with the session's reason
    let said = h.state().shell.status.clone();
    assert!(
        said.starts_with("Could not ")
            && said.contains("two different ends")
            && !said.contains("sketch."),
        "{said}"
    );
}

#[test]
fn the_grid_button_turns_the_snap_to_the_grid_on_and_off_in_a_sketch_and_says_so_outside_one() {
    let mut h = window();
    h.state_mut().shell.run_command("Grid");
    assert!(h.state().shell.status.contains("open a sketch first"));
    start(&mut h);
    // off in a new sketch (changed on purpose 3 Nov 2026, tester feedback: it was on)
    assert!(!h.state().shell.sketch.as_ref().unwrap().snap_grid);
    h.state_mut().shell.run_command("Grid");
    assert!(h.state().shell.sketch.as_ref().unwrap().snap_grid);
    h.state_mut().shell.run_command("Grid");
    assert!(!h.state().shell.sketch.as_ref().unwrap().snap_grid);
}

/// A real drag: pointer down on `from`, moves over separate frames, pointer up.
fn drag_over(h: &mut Harness<'static, App>, from: V2, to: V2) {
    let (from, to) = (screen(h, from), screen(h, to));
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=6 {
        let t = k as f32 / 6.0;
        h.hover_at(from + (to - from) * t);
        h.run_steps(2);
    }
    h.drop_at(to);
    h.run_steps(2);
    idle(h);
}

fn line_ends(h: &Harness<'static, App>) -> (V2, V2) {
    let v = view(h);
    let e = v
        .entities
        .iter()
        .find(|e| matches!(e.kind.as_str(), "line"))
        .unwrap();
    (
        v.point(e.points[0]).unwrap().at,
        v.point(e.points[1]).unwrap().at,
    )
}

#[test]
fn a_line_and_a_circle_are_dragged_whole_and_the_dimensions_hold() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 20.0]);
    click_at(&mut h, [40.0, 20.0]);
    idle(&mut h);
    // a dimension: the line stays 40 long however it is dragged
    let f = feature(&h);
    let ids: Vec<u64> = view(&h)
        .points
        .iter()
        .filter(|p| !p.origin)
        .map(|p| p.id)
        .collect();
    call(
        &h,
        "sketch.constrain",
        json!({"sketch": f, "kind": "distance", "points": ids, "value": 40}),
    );
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(&mut h);
    tool(&mut h, "Select");
    // the body of the line, away from both ends
    drag_over(&mut h, [20.0, 20.0], [35.0, 45.0]);
    let (a, b) = line_ends(&h);
    assert!(
        (a[0] - 15.0).abs() < 0.1 && (a[1] - 45.0).abs() < 0.1,
        "{a:?} {b:?}"
    );
    assert!(
        (b[0] - 55.0).abs() < 0.1 && (b[1] - 45.0).abs() < 0.1,
        "{a:?} {b:?}"
    );
    // an end of the line is dragged round: the length of 40 still holds
    drag_over(&mut h, b, [55.0, 90.0]);
    let (a, b) = line_ends(&h);
    assert!(
        ((a[0] - b[0]).hypot(a[1] - b[1]) - 40.0).abs() < 1e-3,
        "{a:?} {b:?}"
    );
    // a circle is taken by its rim and carried with its size
    tool(&mut h, "Circle");
    click_at(&mut h, [-30.0, -30.0]);
    click_at(&mut h, [-20.0, -30.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    drag_over(&mut h, [-30.0, -20.0], [-30.0, -10.0]);
    let v = view(&h);
    let c = v.entities.iter().find(|e| e.kind == "circle").unwrap();
    let centre = v.point(c.points[0]).unwrap().at;
    assert!(
        (centre[0] + 30.0).abs() < 0.1 && (centre[1] + 20.0).abs() < 0.1,
        "{centre:?}"
    );
}

#[test]
fn the_shadow_of_a_moved_body_falls_where_the_body_now_is() {
    let mut h = boxed_part();
    call(&h, "feature.add_move", json!({"dx": 30}));
    settle(&mut h, "the box moved", |a| {
        a.shell.docs[0]
            .bounds
            .is_some_and(|(lo, _)| (lo[0] - 30.0).abs() < 1e-6)
    });
    h.run_steps(3);
    let (lo, hi) = h.state().shell.docs[0].bounds.unwrap();
    assert!((hi[0] - 70.0).abs() < 1e-6, "{lo:?} {hi:?}");
    let (body, k) = {
        let d = &h.state().shell.docs[0];
        let b = &d.bodies[0];
        let k = b
            .faces
            .iter()
            .position(|f| {
                f.as_ref()
                    .is_some_and(|m| m.positions.chunks(3).all(|p| (p[2] - hi[2]).abs() < 1e-9))
            })
            .expect("a top face");
        (b.id, k as u32)
    };
    h.state_mut().shell.docs[0].selected = Some((body, Some(sf_viewport::Element::Face(k))));
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    let v = view(&h);
    let s = h.state().shell.sketch.as_ref().unwrap();
    // (a sketch on a face has its origin at the face's corner, which moved with the body:
    // the shadow is 0..40 in the sketch's own numbers and 30..70 in space)
    assert!((v.origin[0] - 30.0).abs() < 1e-9, "{v:?}");
    assert_eq!(s.ghosts.len(), 8);
    // in the sketch's own coordinates the shadow is the footprint of the body in space, seen
    // from the plane's origin and axes: check it against the formula for every shadow point
    let b = &h.state().shell.docs[0].bodies[0];
    let want: Vec<V2> = b
        .edges
        .iter()
        .flat_map(|l| l.iter().map(|p| v.to_plane(*p)))
        .collect();
    for g in &s.ghosts {
        for p in &g.pts {
            assert!(
                want.iter()
                    .any(|w| (w[0] - p[0]).abs() < 1e-9 && (w[1] - p[1]).abs() < 1e-9),
                "{p:?}"
            );
        }
    }
    // and mapped back to space the shadow is at x 30..70, not 0..40
    let xs: Vec<f64> = s
        .ghosts
        .iter()
        .flat_map(|g| {
            g.pts.iter().map(|p| {
                v.origin[0]
                    + p[0] * v.xdir[0]
                    + p[1] * {
                        let n = v.normal;
                        let x = v.xdir;
                        n[1] * x[2] - n[2] * x[1]
                    }
            })
        })
        .collect();
    let (mn, mx) = xs
        .iter()
        .fold((f64::MAX, f64::MIN), |a, x| (a.0.min(*x), a.1.max(*x)));
    assert!(
        (mn - 30.0).abs() < 1e-6 && (mx - 70.0).abs() < 1e-6,
        "{mn} {mx} {v:?}"
    );
}
