#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sketch as a person coming from another parametric modeller expects it: the axes take
//! constraints, a box dragged on empty space selects, dimensions preview, move and can show only
//! their number. Real pointer events.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{SketchView, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sketch-wishes-{}-{n}", std::process::id()));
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

fn edit<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::sketchui::SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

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

/// Draw with the session's commands, and let the window read the sketch again.
fn send(
    h: &mut Harness<'static, App>,
    name: &str,
    mut args: serde_json::Value,
) -> serde_json::Value {
    args["sketch"] = serde_json::json!(edit(h).feature);
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], serde_json::json!(true), "{name}: {r}");
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    h.run_steps(2);
    idle(h);
    r["result"].clone()
}

#[test]
fn a_point_is_put_on_an_axis_and_two_are_mirrored_in_one() {
    let mut h = window();
    start(&mut h);
    send(
        &mut h,
        "sketch.add_point",
        serde_json::json!({"at": [12, 20]}),
    );
    press(&mut h, "Coincident");
    click_at(&mut h, [12.0, 20.0]);
    click_at(&mut h, [0.0, -17.0]);
    idle(&mut h);
    let p = view(&h)
        .points
        .iter()
        .map(|p| p.at)
        .find(|p| (p[1] - 20.0).abs() < 1.0)
        .unwrap();
    assert!(p[0].abs() < 1e-6, "on the Y axis: {p:?}");
    assert_eq!(n_kind(&h, "point_on"), 1);
    press(&mut h, "Coincident");
    // Symmetric about the Y axis
    send(
        &mut h,
        "sketch.add_point",
        serde_json::json!({"at": [-15, 8]}),
    );
    send(
        &mut h,
        "sketch.add_point",
        serde_json::json!({"at": [22, 12]}),
    );
    press(&mut h, "Symmetric");
    click_at(&mut h, [-15.0, 8.0]);
    click_at(&mut h, [22.0, 12.0]);
    click_at(&mut h, [0.0, -17.0]);
    idle(&mut h);
    assert_eq!(n_kind(&h, "symmetric"), 1);
    let at: Vec<V2> = view(&h)
        .points
        .iter()
        .map(|p| p.at)
        .filter(|p| p[1] > 5.0 && p[1] < 15.0)
        .collect();
    assert_eq!(at.len(), 2, "{at:?}");
    assert!((at[0][0] + at[1][0]).abs() < 1e-6, "mirrored: {at:?}");
    assert!((at[0][1] - at[1][1]).abs() < 1e-6, "mirrored: {at:?}");
    // one line stands for the Y axis, however often it is used
    assert_eq!(
        view(&h)
            .entities
            .iter()
            .filter(|e| e.kind == "line")
            .count(),
        1
    );
}

/// 6.10: Format > Show Formulas switches between "30 = a" and "30".
#[test]
fn a_dimension_shows_its_formula_or_only_its_number() {
    let mut h = window();
    start(&mut h);
    let shown = |h: &Harness<'static, App>| {
        let c = view(h)
            .constraints
            .iter()
            .find(|c| c.is_dimension())
            .unwrap()
            .clone();
        sf_gui::sketchdim::text_of(&c, edit(h).show_formulas)
    };
    send(
        &mut h,
        "sketch.add_circle",
        serde_json::json!({"center": [0, 0], "radius": 10}),
    );
    let circle = view(&h)
        .entities
        .iter()
        .find(|e| e.kind == "circle")
        .unwrap()
        .id;
    send(
        &mut h,
        "sketch.constrain",
        serde_json::json!({"kind": "radius", "entities": [circle], "expression": "5*4"}),
    );
    assert_eq!(shown(&h), "R20 = 5*4");
    press(&mut h, "Show Formulas");
    assert_eq!(shown(&h), "R20");
    assert!(!h.state().shell.sketch_formulas, "kept for the next sketch");
    press(&mut h, "Show Formulas");
    assert_eq!(shown(&h), "R20 = 5*4");
}

/// 6.8: a box to the right takes what is inside, a box to the left what it touches.
#[test]
fn a_box_dragged_on_empty_space_selects() {
    use sf_gui::sketchedit::Pick;
    let mut h = window();
    start(&mut h);
    send(
        &mut h,
        "sketch.add_line",
        serde_json::json!({"from": [-30, 10], "to": [-10, 10]}),
    );
    send(
        &mut h,
        "sketch.add_line",
        serde_json::json!({"from": [5, 10], "to": [30, 10]}),
    );
    let lines = |h: &Harness<'static, App>| {
        edit(h)
            .selection
            .iter()
            .filter(|p| matches!(p, Pick::Entity(_)))
            .count()
    };
    // round the first line and the left end of the second
    drag_over(&mut h, [-35.0, 18.0], [10.0, 4.0]);
    assert_eq!(lines(&h), 1, "{:?}", edit(&h).selection);
    assert_eq!(edit(&h).selection.len(), 4, "the line and three points");
    drag_over(&mut h, [10.0, 18.0], [-35.0, 4.0]);
    assert_eq!(lines(&h), 2, "{:?}", edit(&h).selection);
    // a click on nothing clears
    click_at(&mut h, [20.0, -15.0]);
    assert!(edit(&h).selection.is_empty());
}

/// 6.7: the pointer lines up with the origin and with points, with the grid snap off.
#[test]
fn a_line_end_lines_up_with_the_origin_and_with_points() {
    let mut h = window();
    start(&mut h);
    assert!(!edit(&h).snap_grid);
    send(
        &mut h,
        "sketch.add_point",
        serde_json::json!({"at": [20, 15]}),
    );
    tool(&mut h, "Line");
    let reach = 3.0 / edit(&h).cam.scale;
    // nearly on the Y axis and nearly level with the point
    let at = screen(&h, [reach, 15.0 - reach]);
    h.hover_at(at);
    h.run_steps(2);
    let to = edit(&h).hover.unwrap().at;
    assert!(to[0].abs() < 1e-9 && (to[1] - 15.0).abs() < 1e-9, "{to:?}");
    let guides = sf_gui::sketchinfer::guides(&view(&h), &edit(&h).clicks, to);
    assert_eq!(guides.len(), 2, "{guides:?}");
    // Shift draws freely
    h.input_mut()
        .events
        .push(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    h.hover_at(at + egui::vec2(0.5, 0.0));
    h.run_steps(2);
    assert!(edit(&h).hover.unwrap().at[0].abs() > 1e-9);
}

/// 6.1: a new part is empty and shows its origin planes.
#[test]
fn a_new_part_is_empty_and_shows_its_origin_planes() {
    let h = window();
    assert!(h.state().shell.docs[0].bodies.is_empty());
    assert!(h.state().shell.docs[0].features.is_empty());
    assert!(h.state().shell.docs[0].params.is_empty());
    assert!(h.state().shell.docs[0].sketch3d.origin_shown);
}

fn n_kind(h: &Harness<'static, App>, kind: &str) -> usize {
    view(h)
        .constraints
        .iter()
        .filter(|c| c.kind == kind)
        .count()
}

/// 6.11: a dimension from a point to a line is placed like any other (extension lines that follow
/// the pointer, the box), and its number can be dragged afterwards; where it stands is kept.
#[test]
fn a_point_to_line_dimension_follows_the_pointer_and_can_be_dragged() {
    let mut h = window();
    start(&mut h);
    send(
        &mut h,
        "sketch.add_line",
        serde_json::json!({"from": [-20, -10], "to": [20, -10]}),
    );
    send(
        &mut h,
        "sketch.add_point",
        serde_json::json!({"at": [4, 14]}),
    );
    press(&mut h, "Dimension");
    click_at(&mut h, [4.0, 14.0]);
    click_at(&mut h, [-12.0, -10.0]);
    let v = view(&h);
    let drawn = |at: V2| {
        let p = sf_gui::sketchdim::target(&v, &edit(&h).dim.picks, at).unwrap();
        sf_gui::sketchdim::drawn(&v, p.kind, &p.points, &p.entities, at, 24.0, None).unwrap()
    };
    let there = drawn([12.0, 3.0]);
    assert_eq!(
        there.lines.len(),
        3,
        "two extension lines and the dimension line"
    );
    assert!((there.text[0] - 12.0).abs() < 1e-6, "{:?}", there.text);
    assert!((drawn([-7.0, 3.0]).text[0] + 7.0).abs() < 1e-6);
    click_at(&mut h, [12.0, 3.0]);
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    // the point stays on its side of the line: nothing jumps when the number is accepted
    assert!(
        view(&h)
            .points
            .iter()
            .any(|p| (p.at[0] - 4.0).abs() < 1e-3 && (p.at[1] - 14.0).abs() < 1e-3),
        "{:?}",
        view(&h).points
    );
    let c = view(&h)
        .constraints
        .iter()
        .find(|c| c.kind == "distance_pl")
        .unwrap()
        .clone();
    let at = sf_gui::sketchdim::label_position(edit(&h), &c).unwrap();
    assert!((at[0] - 12.0).abs() < 0.5, "{at:?}");
    drag_over(&mut h, at, [-9.0, 3.0]);
    let c = view(&h)
        .constraints
        .iter()
        .find(|x| x.id == c.id)
        .unwrap()
        .clone();
    let kept = c.label.expect("kept in the file");
    let moved = sf_gui::sketchdim::label_position(edit(&h), &c).unwrap();
    assert!((moved[0] + 9.0).abs() < 0.5, "{moved:?} {kept:?}");
}

/// Real-window run of 2026-12-08: a formula is kept while the dimension is a reference.
#[test]
fn a_formula_comes_back_when_a_reference_dimension_drives_again() {
    let mut h = window();
    start(&mut h);
    send(
        &mut h,
        "sketch.add_circle",
        serde_json::json!({"center": [0, 0], "radius": 10}),
    );
    idle(&mut h);
    press(&mut h, "Dimension");
    click_at(&mut h, [10.0, 0.0]);
    click_at(&mut h, [18.0, 8.0]);
    h.run_steps(3);
    h.event(egui::Event::Text("30*2".into()));
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    let dim = |h: &Harness<'static, App>| {
        view(h)
            .constraints
            .into_iter()
            .find(|c| c.is_dimension())
            .expect("the dimension")
    };
    let c = dim(&h);
    assert!(!c.expression.is_empty(), "{c:?}");
    let tick = format!("{} driving", c.name);
    h.get_by_label(&tick).click();
    h.run_steps(3);
    idle(&mut h);
    assert!(!dim(&h).driving && dim(&h).expression.is_empty());
    h.get_by_label(&tick).click();
    h.run_steps(3);
    idle(&mut h);
    assert!(dim(&h).driving);
    assert_eq!(dim(&h).expression, c.expression);
}

#[test]
fn the_dimension_box_opens_beside_the_dimension() {
    let canvas = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(700.0, 500.0));
    let size = egui::vec2(240.0, 170.0);
    for corner in [[20.0, 20.0], [300.0, 200.0], [560.0, 420.0], [60.0, 400.0]] {
        let figure = egui::Rect::from_min_size(corner.into(), egui::vec2(100.0, 60.0));
        let at = sf_gui::sketchdim::beside(figure, size, canvas);
        let b = egui::Rect::from_min_size(at, size);
        assert!(
            canvas.contains_rect(b) && !b.intersects(figure),
            "{figure:?} {b:?}"
        );
    }
}

#[test]
fn escape_closes_the_more_buttons_menu_in_a_sketch() {
    let mut h = window();
    start(&mut h);
    h.set_size(egui::vec2(900.0, 700.0));
    h.run_steps(6);
    press(&mut h, "More buttons");
    let open = |h: &Harness<'static, App>| egui::Popup::is_any_open(&h.ctx);
    assert!(open(&h));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!open(&h));
    assert!(h.state().shell.sketch.is_some(), "the sketch is still open");
}

/// Real-window run of 2026-12-08: the value field of a dimension in the list takes a
/// parameter's name, and a panel opened beside the sketch cuts nothing off.
#[test]
fn the_list_field_takes_a_name_and_a_narrower_canvas_zooms_out() {
    let mut h = window();
    start(&mut h);
    send(
        &mut h,
        "sketch.add_circle",
        serde_json::json!({"center": [0, 0], "radius": 10}),
    );
    idle(&mut h);
    press(&mut h, "Dimension");
    click_at(&mut h, [10.0, 0.0]);
    click_at(&mut h, [18.0, 8.0]);
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    let name = view(&h)
        .constraints
        .into_iter()
        .find(|c| c.is_dimension())
        .unwrap()
        .name;
    let field = format!("{name} value");
    h.get_by_label(&field).click();
    h.run_steps(3);
    // (the name clicked in the table: the field has lost the focus by then)
    h.get_by_label("Sketch canvas").hover();
    h.ctx.memory_mut(|m| {
        if let Some(id) = m.focused() {
            m.surrender_focus(id);
        }
    });
    h.run_steps(2);
    assert!(sf_gui::exprfield::offer(&h.ctx, "width"));
    h.run_steps(3);
    assert_eq!(h.get_by_label(&field).value().as_deref(), Some("width"));
    let scale = edit(&h).cam.scale;
    h.set_size(egui::vec2(1000.0, 800.0));
    h.run_steps(4);
    assert!(edit(&h).cam.scale < scale, "{} {scale}", edit(&h).cam.scale);
}

/// Wish 6.13 (2026-12-09): the New dimension box is wide enough for a formula and its corner can
/// be dragged to make it wider.
#[test]
fn the_new_dimension_box_is_wide_and_can_be_made_wider_by_its_corner() {
    let mut h = window();
    start(&mut h);
    send(
        &mut h,
        "sketch.add_circle",
        serde_json::json!({"center": [0, 0], "radius": 10}),
    );
    idle(&mut h);
    press(&mut h, "Dimension");
    click_at(&mut h, [10.0, 0.0]);
    click_at(&mut h, [18.0, 8.0]);
    h.run_steps(4);
    let id = egui::Id::new(sf_gui::sketchdim::DIMENSION_WINDOW);
    let rect = |h: &Harness<'static, App>| h.ctx.memory(|m| m.area_rect(id)).expect("the box");
    let first = rect(&h);
    assert!(first.width() >= 340.0, "{first:?}");
    let field = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Dimension value")
        .rect();
    assert!(
        field.width() >= first.width() - 90.0,
        "{field:?} in {first:?}"
    );
    // the corner: the box and its field grow
    let corner = first.right_bottom() - egui::vec2(3.0, 3.0);
    h.hover_at(corner);
    h.step();
    h.drag_at(corner);
    h.step();
    for k in 1..=6 {
        h.hover_at(corner + egui::vec2(25.0 * k as f32, 0.0));
        h.step();
    }
    h.drop_at(corner + egui::vec2(150.0, 0.0));
    h.run_steps(4);
    let wider = rect(&h);
    assert!(
        wider.width() > first.width() + 80.0,
        "{first:?} -> {wider:?}"
    );
    let field2 = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Dimension value")
        .rect();
    assert!(field2.width() > field.width() + 80.0);
}
