#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Dimensions in the sketch, with the mouse: the Dimension tool (pick, place, type), a double click
//! on the number of a dimension, expressions and parameters, Escape, and wrong text. What was done
//! is read from the solved sketch and checked with the formula of the shape, not with the code.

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
use sf_gui::sketchedit::{SketchView, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sketch-dim-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 900.0))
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

fn tool(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(2);
}

fn info(h: &Harness<'static, App>, feature: i64) -> Value {
    call(h, "sketch.info", json!({"sketch": feature}))["result"].clone()
}

fn feature(h: &Harness<'static, App>) -> i64 {
    h.state().shell.sketch.as_ref().unwrap().feature
}

// --------------------------------------------------------------------------------- helpers

/// A button of the Sketch tab of the ribbon.
fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn edit<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::sketchui::SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

/// The dimensions of the sketch as it is solved now.
fn dims(h: &Harness<'static, App>) -> Vec<sf_gui::sketchedit::SCons> {
    view(h)
        .constraints
        .into_iter()
        .filter(|c| c.is_dimension())
        .collect()
}

/// The ends of every line, as the solver has them.
fn lines(h: &Harness<'static, App>) -> Vec<(V2, V2)> {
    let v = view(h);
    v.entities
        .iter()
        .filter(|e| e.kind == "line")
        .map(|e| v.line_ends(e).unwrap())
        .collect()
}

fn length((a, b): (V2, V2)) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn move_to(h: &mut Harness<'static, App>, p: V2) {
    let at = screen(h, p);
    h.hover_at(at);
    h.run_steps(2);
}

/// A double click: two clicks within three tenths of a second (a frame is a twentieth here).
fn double_click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        h.drag_at(at);
        h.drop_at(at);
        h.step();
    }
    h.run_steps(3);
}

/// Double-click the number of the dimension that stands at `id`.
fn double_click_number(h: &mut Harness<'static, App>, id: u64) {
    let c = dims(h).into_iter().find(|c| c.id == id).unwrap();
    let p = sf_gui::sketchdim::label_position(edit(h), &c).expect("the number has a place");
    let at = screen(h, p);
    double_click_at(h, at);
}

fn box_text(h: &Harness<'static, App>) -> Option<String> {
    h.query_by_label("Dimension value")
        .map(|n| n.value().unwrap_or_default())
}

/// Type into the box (its text is selected when it opens) and press Enter.
fn type_and_enter(h: &mut Harness<'static, App>, text: &str) {
    h.get_by_label("Dimension value").type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn draw_line(h: &mut Harness<'static, App>, a: V2, b: V2) {
    tool(h, "Line");
    click_at(h, a);
    click_at(h, b);
    idle(h);
    tool(h, "Select");
}

// ------------------------------------------------------------------------------------ tests

#[test]
fn the_dimension_tool_sizes_a_line_to_40_and_a_double_click_on_its_number_makes_it_55() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [0.0, 0.0], [30.0, 0.0]);
    press(&mut h, "Dimension");
    assert!(edit(&h).dim.armed, "the tool is on");
    // one click on the line picks it; nothing is asked for yet
    click_at(&mut h, [15.0, 0.0]);
    assert_eq!(edit(&h).dim.picks.len(), 1);
    assert!(box_text(&h).is_none());
    // moving below the line shows the horizontal measure, and the click sets it
    move_to(&mut h, [15.0, -10.0]);
    click_at(&mut h, [15.0, -10.0]);
    h.run_steps(3);
    assert_eq!(box_text(&h).as_deref(), Some("30"), "the number it has now");
    type_and_enter(&mut h, "40");
    idle(&mut h);
    let d = dims(&h);
    assert_eq!(d.len(), 1);
    assert_eq!(
        d[0].kind, "distance_x",
        "below the line is the horizontal one"
    );
    assert!(near(d[0].value, 40.0));
    let l = lines(&h);
    assert!(near(length(l[0]), 40.0), "the line is 40 long: {l:?}");
    assert!(box_text(&h).is_none(), "the box is closed");
    // the tool stays on for the next dimension
    assert!(edit(&h).dim.armed);
    // the number stands where it was put, and a double click on it opens the box with 40
    let id = d[0].id;
    tool(&mut h, "Select");
    assert!(!edit(&h).dim.armed);
    double_click_number(&mut h, id);
    assert_eq!(box_text(&h).as_deref(), Some("40"));
    type_and_enter(&mut h, "55");
    idle(&mut h);
    let l = lines(&h);
    assert!(near(length(l[0]), 55.0), "the line is 55 long: {l:?}");
    assert!(near(dims(&h)[0].value, 55.0));
    assert_eq!(dims(&h).len(), 1, "the dimension was changed, not added");
}

#[test]
fn a_line_is_sized_along_itself_when_the_dimension_is_put_to_the_side_of_neither_end() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [10.0, 10.0], [40.0, 50.0]);
    press(&mut h, "Dimension");
    click_at(&mut h, [25.0, 30.0]);
    // away from both spans of the line: the direct distance (a 3-4-5 line is 50 long)
    click_at(&mut h, [60.0, 0.0]);
    h.run_steps(3);
    assert_eq!(box_text(&h).as_deref(), Some("50"));
    type_and_enter(&mut h, "60");
    idle(&mut h);
    assert_eq!(dims(&h)[0].kind, "distance");
    let l = lines(&h);
    assert!(near(length(l[0]), 60.0), "{l:?}");
}

#[test]
fn a_circle_is_given_its_diameter_by_the_tool() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Circle");
    click_at(&mut h, [30.0, 30.0]);
    click_at(&mut h, [40.0, 30.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    press(&mut h, "Dimension");
    // a click on the circle (at the top of it, not on a point)
    click_at(&mut h, [30.0, 40.0]);
    click_at(&mut h, [60.0, 60.0]);
    h.run_steps(3);
    assert_eq!(
        box_text(&h).as_deref(),
        Some("20"),
        "across, not the radius"
    );
    type_and_enter(&mut h, "36");
    idle(&mut h);
    let d = dims(&h);
    assert_eq!(d[0].kind, "diameter");
    let v = view(&h);
    let r = v
        .entities
        .iter()
        .find(|e| e.kind == "circle")
        .unwrap()
        .radius;
    assert!(near(2.0 * r, 36.0), "the circle is 36 across, radius {r}");
    // the number stands where the dimension was put (60, 60), not where it would go by itself
    let at = sf_gui::sketchdim::label_position(edit(&h), &d[0]).unwrap();
    assert!(near(at[0], 60.0) && near(at[1], 60.0), "{at:?}");
    // and a double click on it makes it 24 across
    double_click_number(&mut h, d[0].id);
    assert_eq!(box_text(&h).as_deref(), Some("36"));
    // a size of nothing, or less, is refused with a message, and the circle stays as it is
    for bad in ["0", "-3"] {
        h.get_by_label("Dimension value").type_text(bad);
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert!(box_text(&h).is_some(), "{bad}: the box stays");
        assert!(edit(&h).dim.message.contains("more than zero"), "{bad}");
        h.get_by_label("Dimension value").focus();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    }
    idle(&mut h);
    let r = view(&h)
        .entities
        .iter()
        .find(|e| e.kind == "circle")
        .unwrap()
        .radius;
    assert!(near(2.0 * r, 36.0), "radius {r}");
    type_and_enter(&mut h, "24");
    idle(&mut h);
    let v = view(&h);
    let r = v
        .entities
        .iter()
        .find(|e| e.kind == "circle")
        .unwrap()
        .radius;
    assert!(near(2.0 * r, 24.0), "radius {r}");
}

#[test]
fn two_points_are_given_the_distance_between_them() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [10.0, 10.0], [30.0, 10.0]);
    draw_line(&mut h, [50.0, 40.0], [70.0, 60.0]);
    press(&mut h, "Dimension");
    click_at(&mut h, [30.0, 10.0]);
    click_at(&mut h, [50.0, 40.0]);
    assert_eq!(edit(&h).dim.picks.len(), 2);
    // outside both spans: the direct distance, 20 across and 30 up
    click_at(&mut h, [60.0, 0.0]);
    h.run_steps(3);
    let want = 20.0_f64.hypot(30.0);
    let shown: f64 = box_text(&h).unwrap().parse().unwrap();
    assert!((shown - want).abs() < 1e-3, "{shown} against {want}");
    type_and_enter(&mut h, "50");
    idle(&mut h);
    let d = dims(&h);
    assert_eq!(d[0].kind, "distance");
    let v = view(&h);
    let a = v.point(d[0].points[0]).unwrap().at;
    let b = v.point(d[0].points[1]).unwrap().at;
    assert!(near((b[0] - a[0]).hypot(b[1] - a[1]), 50.0), "{a:?} {b:?}");
}

#[test]
fn what_is_typed_may_be_a_parameter_or_an_expression_and_the_dimension_follows_the_parameter() {
    let mut h = window();
    start(&mut h);
    let f = feature(&h);
    assert_eq!(
        call(&h, "param.set", json!({"name": "w", "expression": "24"}))["ok"],
        json!(true)
    );
    // the window learns the parameters from the session
    settle(&mut h, "the parameter", |a| {
        a.shell.docs[0].params.iter().any(|p| p.name == "w")
    });
    draw_line(&mut h, [0.0, 0.0], [30.0, 0.0]);
    press(&mut h, "Dimension");
    click_at(&mut h, [15.0, 0.0]);
    click_at(&mut h, [15.0, -10.0]);
    h.run_steps(3);
    type_and_enter(&mut h, "w");
    idle(&mut h);
    assert_eq!(dims(&h)[0].expression, "w");
    assert!(near(length(lines(&h)[0]), 24.0));
    // the parameter is changed: the dimension goes with it
    assert_eq!(
        call(&h, "param.set", json!({"name": "w", "expression": "30"}))["ok"],
        json!(true)
    );
    let i = info(&h, f);
    let e = i["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["kind"] == "line")
        .unwrap();
    assert!(near(e["length"].as_f64().unwrap(), 30.0), "{e}");
    // an expression is typed in the box of the dimension: half of w, and one more
    tool(&mut h, "Select");
    let id = dims(&h)[0].id;
    double_click_number(&mut h, id);
    assert_eq!(
        box_text(&h).as_deref(),
        Some("w"),
        "the box shows the expression"
    );
    type_and_enter(&mut h, "w / 2 + 1");
    idle(&mut h);
    assert!(near(length(lines(&h)[0]), 16.0), "{:?}", lines(&h));
    assert_eq!(dims(&h)[0].expression, "w / 2 + 1");
}

#[test]
fn escape_gives_up_at_every_step_and_nothing_is_changed() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [0.0, 0.0], [30.0, 0.0]);
    press(&mut h, "Dimension");
    click_at(&mut h, [15.0, 0.0]);
    click_at(&mut h, [15.0, -10.0]);
    h.run_steps(3);
    assert!(box_text(&h).is_some());
    h.get_by_label("Dimension value").type_text("99");
    h.run_steps(2);
    let sent = edit(&h).sent;
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(box_text(&h).is_none(), "the box is gone");
    assert!(dims(&h).is_empty(), "no dimension was made");
    assert_eq!(edit(&h).sent, sent, "nothing was sent");
    assert!(near(length(lines(&h)[0]), 30.0));
    // Escape again takes back the picks (none now), then the tool
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!edit(&h).dim.armed);
    // a dimension that is there: Escape in its box leaves it as it was
    press(&mut h, "Dimension");
    click_at(&mut h, [15.0, 0.0]);
    click_at(&mut h, [15.0, -10.0]);
    h.run_steps(3);
    type_and_enter(&mut h, "30");
    idle(&mut h);
    tool(&mut h, "Select");
    let id = dims(&h)[0].id;
    double_click_number(&mut h, id);
    assert_eq!(box_text(&h).as_deref(), Some("30"));
    h.get_by_label("Dimension value").type_text("77");
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    idle(&mut h);
    assert!(box_text(&h).is_none());
    assert!(near(dims(&h)[0].value, 30.0));
    assert!(near(length(lines(&h)[0]), 30.0));
}

#[test]
fn a_wrong_text_gives_a_message_and_changes_nothing() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [0.0, 0.0], [30.0, 0.0]);
    press(&mut h, "Dimension");
    click_at(&mut h, [15.0, 0.0]);
    click_at(&mut h, [15.0, -10.0]);
    h.run_steps(3);
    type_and_enter(&mut h, "40");
    idle(&mut h);
    tool(&mut h, "Select");
    let id = dims(&h)[0].id;
    double_click_number(&mut h, id);
    for wrong in ["forty", "2 +", "nope * 2", ""] {
        h.get_by_label("Dimension value").focus();
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        if wrong.is_empty() {
            h.key_press(egui::Key::Delete);
        } else {
            h.get_by_label("Dimension value").type_text(wrong);
        }
        h.run_steps(2);
        let sent = edit(&h).sent;
        h.key_press(egui::Key::Enter);
        h.run_steps(3);
        assert!(
            box_text(&h).is_some(),
            "{wrong:?}: the box stays open for another try"
        );
        assert!(
            !edit(&h).dim.message.is_empty(),
            "{wrong:?}: there is a message"
        );
        assert!(
            h.state().shell.status.contains("valid")
                || h.state().shell.status.contains("Type a number")
                || h.state().shell.status.contains("more than zero"),
            "{wrong:?}: status {:?}",
            h.state().shell.status
        );
        assert!(
            h.query_all_by_label(&edit(&h).dim.message.clone()).count() >= 1,
            "the message is shown"
        );
        assert_eq!(edit(&h).sent, sent, "{wrong:?}: nothing was sent");
        assert!(near(dims(&h)[0].value, 40.0));
        assert!(near(length(lines(&h)[0]), 40.0));
    }
    // then a right one in the same box
    h.get_by_label("Dimension value").focus();
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label("Dimension value").type_text("45");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    assert!(near(length(lines(&h)[0]), 45.0));
    assert!(edit(&h).dim.message.is_empty());
}

#[test]
fn picks_that_cannot_be_dimensioned_together_say_so() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Circle");
    click_at(&mut h, [30.0, 30.0]);
    click_at(&mut h, [40.0, 30.0]);
    idle(&mut h);
    draw_line(&mut h, [60.0, 10.0], [90.0, 10.0]);
    press(&mut h, "Dimension");
    click_at(&mut h, [30.0, 40.0]);
    // a point of the line next to the circle: a circle and a point are not measured together
    click_at(&mut h, [60.0, 10.0]);
    assert!(
        h.state()
            .shell
            .status
            .contains("cannot be dimensioned together"),
        "{:?}",
        h.state().shell.status
    );
    assert!(box_text(&h).is_none());
    assert!(dims(&h).is_empty());
}

#[test]
fn the_pointer_over_a_dimension_or_its_row_lights_what_it_measures_and_a_click_on_the_name_edits_it()
 {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [0.0, 0.0], [30.0, 0.0]);
    draw_line(&mut h, [0.0, 40.0], [30.0, 40.0]);
    press(&mut h, "Dimension");
    click_at(&mut h, [15.0, 0.0]);
    click_at(&mut h, [15.0, -10.0]);
    h.run_steps(3);
    type_and_enter(&mut h, "30");
    idle(&mut h);
    tool(&mut h, "Select");
    let d = dims(&h)[0].clone();
    let v = view(&h);
    let measured = v
        .entities
        .iter()
        .find(|e| v.line_ends(e).is_some_and(|(a, _)| a[1].abs() < 1e-6))
        .unwrap()
        .id;
    let other = v.entities.iter().find(|e| e.id != measured).unwrap().id;
    // nothing lit while the pointer is elsewhere
    move_to(&mut h, [200.0, 200.0]);
    assert_eq!(edit(&h).dim.hover, None);
    // over the number: the dimension is the hot one, and so is the line it measures
    let at = sf_gui::sketchdim::label_position(edit(&h), &d).unwrap();
    move_to(&mut h, at);
    assert_eq!(edit(&h).dim.hover, Some(d.id));
    let (ents, pts) = sf_gui::sketchdim::hot(edit(&h), &view(&h));
    assert!(
        ents.contains(&measured) || pts.len() == 2,
        "{ents:?} {pts:?}"
    );
    assert!(!ents.contains(&other));
    // over its row in the list
    move_to(&mut h, [200.0, 200.0]);
    let row = h.get_by_label(&d.name).rect().center();
    h.hover_at(row);
    h.run_steps(3);
    assert_eq!(edit(&h).dim.row_hover, Some(d.id));
    // a click on its name takes the number to be typed over, and Enter sets it
    h.get_by_label(&d.name).click();
    h.run_steps(3);
    h.get_by_label(&format!("{} value", d.name)).type_text("47");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    let l = lines(&h);
    let first = l.iter().find(|(a, _)| a[1].abs() < 1e-6).unwrap();
    assert!(near(length(*first), 47.0), "{l:?}");
}

#[test]
fn the_dimension_is_drawn_where_it_was_put_and_follows_the_pointer_while_it_is_placed() {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [0.0, 0.0], [30.0, 0.0]);
    let v = view(&h);
    let line = v.entities.iter().find(|e| e.kind == "line").unwrap();
    // below the line: the horizontal measure, its dimension line at the height of the pointer
    let d = sf_gui::sketchdim::drawn(
        &v,
        "distance_x",
        &line.points,
        &[],
        [15.0, -10.0],
        30.0,
        None,
    )
    .unwrap();
    let dim_line = d.lines.last().unwrap();
    assert!(
        dim_line.iter().all(|p| (p[1] + 10.0).abs() < 1e-9),
        "{dim_line:?}"
    );
    let xs: Vec<f64> = dim_line.iter().map(|p| p[0]).collect();
    assert!(xs.contains(&0.0) && xs.contains(&30.0));
    assert!(near(d.text[0], 15.0) && near(d.text[1], -10.0));
    // beside it: the vertical one is a column at the pointer
    let side =
        sf_gui::sketchdim::drawn(&v, "distance_y", &line.points, &[], [40.0, 0.0], 0.0, None)
            .unwrap();
    assert!(side.lines.last().unwrap().iter().all(|p| near(p[0], 40.0)));
    // while the tool places it the kind follows the pointer
    let pick = [sf_gui::sketchedit::Pick::Entity(line.id)];
    let t = |c: V2| sf_gui::sketchdim::target(&v, &pick, c).unwrap();
    assert_eq!(t([15.0, -10.0]).kind, "distance_x");
    assert_eq!(
        t([40.0, 0.0]).kind,
        "distance",
        "a level line has no vertical measure"
    );
    let slanted = {
        draw_line(&mut h, [10.0, 20.0], [40.0, 50.0]);
        view(&h)
    };
    let l2 = slanted
        .entities
        .iter()
        .filter(|e| e.kind == "line")
        .nth(1)
        .unwrap();
    let pick = [sf_gui::sketchedit::Pick::Entity(l2.id)];
    let t = |c: V2| sf_gui::sketchdim::target(&slanted, &pick, c).unwrap();
    assert_eq!(t([25.0, 100.0]).kind, "distance_x");
    assert_eq!(t([100.0, 35.0]).kind, "distance_y");
    assert_eq!(t([100.0, 100.0]).kind, "distance");
    assert!(near(t([25.0, 100.0]).value.unwrap(), 30.0));
    assert!(near(t([100.0, 100.0]).value.unwrap(), 30.0_f64.hypot(30.0)));
    // the prompt says what to do
    press(&mut h, "Dimension");
    assert!(
        sf_gui::sketchdim::prompt(edit(&h))
            .unwrap()
            .contains("click a line")
    );
    click_at(&mut h, [25.0, 35.0]);
    move_to(&mut h, [25.0, 100.0]);
    assert!(
        sf_gui::sketchdim::prompt(edit(&h))
            .unwrap()
            .contains("move to place")
    );
}

#[test]
fn a_click_on_an_end_of_the_picked_line_places_the_dimension_and_wrong_text_in_the_list_changes_nothing()
 {
    let mut h = window();
    start(&mut h);
    draw_line(&mut h, [0.0, 0.0], [30.0, 0.0]);
    press(&mut h, "Dimension");
    click_at(&mut h, [15.0, 0.0]);
    // the end of the line is part of the line: the click puts the dimension there
    click_at(&mut h, [30.0, 0.0]);
    h.run_steps(3);
    assert_eq!(
        edit(&h).dim.picks.len(),
        0,
        "the picks went into the dimension"
    );
    assert_eq!(box_text(&h).as_deref(), Some("30"));
    type_and_enter(&mut h, "35");
    idle(&mut h);
    assert!(near(length(lines(&h)[0]), 35.0));
    // the number in the list takes only what is valid
    tool(&mut h, "Select");
    let name = dims(&h)[0].name.clone();
    let label = format!("{name} value");
    h.get_by_label(&name).click();
    h.run_steps(3);
    h.get_by_label(&label).type_text("forty");
    h.run_steps(2);
    let sent = edit(&h).sent;
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    assert!(
        h.state().shell.status.contains("not a valid value"),
        "{:?}",
        h.state().shell.status
    );
    assert_eq!(edit(&h).sent, sent, "nothing was sent");
    assert!(near(dims(&h)[0].value, 35.0));
    assert!(
        dims(&h)[0].expression.is_empty(),
        "no broken expression was stored"
    );
    // Escape in the list gives an edit up
    h.get_by_label(&name).click();
    h.run_steps(3);
    h.get_by_label(&label).type_text("99");
    h.run_steps(2);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    idle(&mut h);
    assert!(near(dims(&h)[0].value, 35.0));
    assert_eq!(h.get_by_label(&label).value().as_deref(), Some("35"));
}

/// A rectangle 60 x 40 from the origin, drawn with the tool, and the Select tool back.
fn rectangle(h: &mut Harness<'static, App>) {
    tool(h, "Rectangle");
    click_at(h, [0.0, 0.0]);
    click_at(h, [60.0, 40.0]);
    idle(h);
    tool(h, "Select");
}

#[test]
fn the_height_of_a_rectangle_is_dimensioned_after_its_width_by_the_side_edge() {
    let mut h = window();
    start(&mut h);
    rectangle(&mut h);
    press(&mut h, "Dimension");
    // the width: the top edge, the number placed above it
    click_at(&mut h, [30.0, 40.0]);
    click_at(&mut h, [30.0, 52.0]);
    assert_eq!(box_text(&h).as_deref(), Some("60"));
    type_and_enter(&mut h, "50");
    idle(&mut h);
    // the tool is still on: the right edge, then a place to the right of it
    assert!(edit(&h).dim.armed);
    let right = lines(&h)
        .iter()
        .map(|l| l.0[0].max(l.1[0]))
        .fold(f64::MIN, f64::max);
    assert!(
        near(right, 50.0),
        "the width of 50 moved the right edge (the left one is on the origin): {right}"
    );
    click_at(&mut h, [right, 20.0]);
    assert_eq!(edit(&h).dim.picks.len(), 1);
    click_at(&mut h, [right + 12.0, 20.0]);
    assert_eq!(box_text(&h).as_deref(), Some("40"), "the height it has now");
    type_and_enter(&mut h, "30");
    idle(&mut h);
    let d = dims(&h);
    assert_eq!(d.len(), 2);
    assert_eq!(
        d[1].kind, "distance_y",
        "to the side of the line is the vertical one"
    );
    let ys: Vec<f64> = lines(&h).iter().flat_map(|l| [l.0[1], l.1[1]]).collect();
    let high =
        ys.iter().cloned().fold(f64::MIN, f64::max) - ys.iter().cloned().fold(f64::MAX, f64::min);
    assert!(near(high, 30.0), "the rectangle is 30 high: {high}");
}

#[test]
fn a_press_on_dimension_while_the_tool_is_on_switches_it_off_and_says_so_and_a_selected_edge_then_asks()
 {
    let mut h = window();
    start(&mut h);
    rectangle(&mut h);
    press(&mut h, "Dimension");
    click_at(&mut h, [30.0, 40.0]);
    click_at(&mut h, [30.0, 52.0]);
    type_and_enter(&mut h, "50");
    idle(&mut h);
    // (the rectangle was drawn from the origin and stays on it: the right edge moved to 50)
    let right = 50.0;
    // pressing it again to begin the next dimension turns the tool off, and the status says so
    press(&mut h, "Dimension");
    assert!(!edit(&h).dim.armed);
    assert!(
        h.state().shell.status.contains("the tool is off"),
        "{:?}",
        h.state().shell.status
    );
    // a click on the side edge now only selects it ...
    click_at(&mut h, [right, 20.0]);
    assert!(box_text(&h).is_none());
    assert_eq!(edit(&h).selection.len(), 1);
    // ... and the button then asks for its number straight away
    press(&mut h, "Dimension");
    assert_eq!(box_text(&h).as_deref(), Some("40"));
    type_and_enter(&mut h, "35");
    idle(&mut h);
    assert_eq!(dims(&h).len(), 2);
}
