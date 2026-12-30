#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bugs found in a real-window test of the sketch: a spline is a smooth curve, the Constraints list
//! runs down the side, a dimension follows its figure, Ctrl+Z works in the sketch, and a tool
//! button is lit only while its tool is on. Real pointer and key events.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{SketchView, Tool, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sketch-fixes-{}-{n}", std::process::id()));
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

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn rectangle(h: &mut Harness<'static, App>) {
    tool(h, "Rectangle");
    click_at(h, [10.0, 10.0]);
    click_at(h, [70.0, 50.0]);
    idle(h);
    tool(h, "Select");
}

fn count_lines(h: &Harness<'static, App>) -> usize {
    view(h).entities.iter().filter(|e| e.kind == "line").count()
}

/// The distance of a place from the control polygon (the straight pieces between the points).
fn polygon_distance(p: V2, poly: &[V2]) -> f64 {
    poly.windows(2)
        .map(|w| {
            let (a, b) = (w[0], w[1]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let t =
                (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
            (p[0] - a[0] - t * dx).hypot(p[1] - a[1] - t * dy)
        })
        .fold(f64::INFINITY, f64::min)
}

// ------------------------------------------------------------------------------------ tests

#[test]
fn a_spline_is_drawn_as_a_smooth_curve_through_its_points() {
    let mut h = window();
    start(&mut h);
    let pts: [V2; 3] = [[0.0, 0.0], [30.0, 40.0], [60.0, 0.0]];
    tool(&mut h, "Spline");
    for p in pts {
        click_at(&mut h, p);
    }
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    let v = view(&h);
    let e = v.entities.iter().find(|e| e.kind == "spline").unwrap();
    let o = v.outline(e, 0);
    // it passes through every control point
    for p in pts {
        assert!(
            o.iter().any(|q| (q[0] - p[0]).hypot(q[1] - p[1]) < 1e-9),
            "{p:?} not on {o:?}"
        );
    }
    // Catmull-Rom with the end points doubled: halfway along the first piece (t = 1/2, p0 = p1 =
    // (0,0), p2 = (30,40), p3 = (60,0)) it is at x = (30/2 + 60/4 - 30/8) / 2 = 13.125 and
    // y = (40/2 + 160/4 - 120/8) / 2 = 22.5, which is 3 mm off the straight piece (3,4)/5
    let mid = [13.125, 22.5];
    assert!(
        o.iter()
            .any(|q| (q[0] - mid[0]).hypot(q[1] - mid[1]) < 1e-9)
    );
    assert!(near(polygon_distance(mid, &pts), 3.0));
    // picking follows the curve, not the polygon: the curve point is under the pointer
    assert!(v.distance_to(e, mid) < 1e-6);
    assert!(v.distance_to(e, mid) < polygon_distance(mid, &pts) - 2.9);
    // the preview while drawing is the same curve
    let shapes = sf_gui::sketchedit::shapes(Tool::Spline, &pts[..2], pts[2], 6);
    let sf_gui::sketchedit::Shape::Poly(poly) = &shapes[0] else {
        panic!("{shapes:?}");
    };
    assert!(
        poly.iter()
            .any(|q| (q[0] - mid[0]).hypot(q[1] - mid[1]) < 1e-9)
    );
}

#[test]
fn the_constraints_list_runs_down_the_side_one_row_under_the_other() {
    let mut h = window();
    start(&mut h);
    rectangle(&mut h);
    // a dimension on the bottom line
    press(&mut h, "Dimension");
    click_at(&mut h, [40.0, 10.0]);
    click_at(&mut h, [40.0, 0.0]);
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(
        view(&h).constraints.len(),
        5,
        "H, V, H, V and the dimension"
    );
    // the names of the rows (the ribbon has buttons of the same names, left of the list)
    let canvas = h.get_by_label("Sketch canvas").rect();
    let mut rows: Vec<egui::Rect> = ["Horizontal", "Vertical", "d1"]
        .iter()
        .flat_map(|name| h.query_all_by_label(name).map(|n| n.rect()))
        .filter(|r| r.min.x >= canvas.max.x)
        .collect();
    assert_eq!(rows.len(), 5, "{rows:?}");
    rows.sort_by(|a, b| a.min.y.total_cmp(&b.min.y));
    for w in rows.windows(2) {
        assert!(w[1].min.y > w[0].min.y + 1.0, "rows run down: {rows:?}");
        assert!(
            (w[1].min.x - w[0].min.x).abs() < 0.5,
            "same column: {rows:?}"
        );
    }
    // and the dimension row is one of them
    let d1 = h.get_by_label("d1").rect();
    assert!(
        rows.iter()
            .any(|r| (r.center().y - d1.center().y).abs() < 8.0)
    );
}

#[test]
fn a_dimension_follows_its_figure_when_the_figure_is_dragged() {
    let mut h = window();
    start(&mut h);
    rectangle(&mut h);
    press(&mut h, "Dimension");
    click_at(&mut h, [40.0, 10.0]);
    click_at(&mut h, [40.0, 0.0]);
    h.run_steps(3);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    idle(&mut h);
    tool(&mut h, "Select");
    let d = view(&h)
        .constraints
        .into_iter()
        .find(|c| c.is_dimension())
        .unwrap();
    assert_eq!(d.name, "d1");
    let lines_before = {
        let v = view(&h);
        let e = edit(&h);
        sf_gui::sketchdim::drawn_constraint(e, &v, &d).unwrap()
    };
    let ends_before: Vec<V2> = d
        .points
        .iter()
        .map(|p| view(&h).point(*p).unwrap().at)
        .collect();
    // drag the bottom line (the one measured) up and to the right with the Select tool
    drag_over(&mut h, [40.0, 10.0], [60.0, 20.0]);
    let v = view(&h);
    let d2 = v.constraints.iter().find(|c| c.id == d.id).unwrap().clone();
    let ends_after: Vec<V2> = d2.points.iter().map(|p| v.point(*p).unwrap().at).collect();
    let shift = [
        ends_after[0][0] - ends_before[0][0],
        ends_after[0][1] - ends_before[0][1],
    ];
    // (the solver keeps the rectangle a rectangle, so the measured line goes where it settles)
    assert!(
        shift[0] > 5.0 && shift[1] > 5.0,
        "the line moved: {shift:?}"
    );
    let to = ends_after[1];
    assert!(near(to[0] - ends_before[1][0], shift[0]) && near(to[1] - ends_before[1][1], shift[1]));
    let after = sf_gui::sketchdim::drawn_constraint(edit(&h), &v, &d2).unwrap();
    // the number and the dimension line moved by the same vector
    assert!(near(after.text[0] - lines_before.text[0], shift[0]));
    assert!(near(after.text[1] - lines_before.text[1], shift[1]));
    assert_eq!(after.lines.len(), lines_before.lines.len());
    let (a0, a1) = (&lines_before.lines, &after.lines);
    for (b, a) in a0.iter().zip(a1) {
        assert_eq!(a.len(), b.len());
        for (p, q) in b.iter().zip(a) {
            assert!(
                near(q[0] - p[0], shift[0]) && near(q[1] - p[1], shift[1]),
                "{b:?} {a:?}"
            );
        }
    }
}

#[test]
fn ctrl_z_and_ctrl_shift_z_undo_and_redo_in_the_sketch() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [30.0, 0.0]);
    idle(&mut h);
    assert_eq!(count_lines(&h), 1);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(count_lines(&h), 0, "Ctrl+Z took the line back");
    h.key_press_modifiers(
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        egui::Key::Z,
    );
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(count_lines(&h), 1, "Ctrl+Shift+Z brought it back");
}

#[test]
fn ctrl_y_redoes_too_in_the_sketch() {
    // Redo is Ctrl+Shift+Z, and many programs also take Ctrl+Y: it brings the line back here too
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [30.0, 0.0]);
    idle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(count_lines(&h), 0, "Ctrl+Z took the line back");
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Y);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(count_lines(&h), 1, "Ctrl+Y brought it back");
}

#[test]
fn undo_past_the_start_of_the_sketch_closes_the_sketch_and_says_so() {
    // Ctrl+Z once more than there are steps in the sketch takes the sketch itself away; the
    // editor must not stay open on a sketch that is gone (every tool then failed in silence)
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [30.0, 0.0]);
    idle(&mut h);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    idle(&mut h);
    assert_eq!(count_lines(&h), 0);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    h.run_steps(3);
    settle(&mut h, "the sketch editor to close", |a| {
        a.shell.sketch.is_none()
    });
    h.run_steps(3);
    let status = h.state().shell.status.clone();
    assert!(status.contains("Redo"), "{status}");
}

#[test]
fn a_tool_button_is_lit_only_while_its_tool_is_on() {
    let mut h = window();
    start(&mut h);
    // a real pointer click on the big Line button
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "Line")
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
    assert_eq!(edit(&h).tool, Tool::Line);
    let lit = |h: &Harness<'static, App>, l: &str| h.state().shell.sketch_look(l).selected;
    assert!(lit(&h, "Line") && !lit(&h, "Select"));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert_eq!(edit(&h).tool, Tool::Select);
    assert!(!lit(&h, "Line") && lit(&h, "Select"));
    // pressing the Line button again, and then Select, moves the light with the tool
    press(&mut h, "Line");
    assert!(lit(&h, "Line") && !lit(&h, "Select"));
    press(&mut h, "Select");
    assert!(!lit(&h, "Line") && lit(&h, "Select"));
}

fn n_kind(h: &Harness<'static, App>, kind: &str) -> usize {
    view(h)
        .constraints
        .iter()
        .filter(|c| c.kind == kind)
        .count()
}

/// The middle of the line that has the point nearest `near`.
fn line_middle(h: &Harness<'static, App>, near: V2) -> V2 {
    let v = view(h);
    let (a, b) = v
        .entities
        .iter()
        .filter(|e| e.kind == "line")
        .filter_map(|e| v.line_ends(e))
        .min_by(|x, y| {
            let d = |p: (V2, V2)| {
                sf_gui::sketchedit::dist(p.0, near).min(sf_gui::sketchedit::dist(p.1, near))
            };
            d(*x).total_cmp(&d(*y))
        })
        .unwrap();
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

#[test]
fn a_constraint_button_can_be_pressed_first_and_the_objects_clicked_after() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Line");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [30.0, 0.0]);
    idle(&mut h);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    tool(&mut h, "Line");
    click_at(&mut h, [45.0, 10.0]);
    click_at(&mut h, [75.0, 30.0]);
    idle(&mut h);
    tool(&mut h, "Select");
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(edit(&h).selection.is_empty());
    // nothing selected: the button can still be pressed, and it says what to click
    let coincident = h.get_by_role_and_label(egui::accesskit::Role::Button, "Coincident");
    assert!(
        !coincident.accesskit_node().is_disabled(),
        "a constraint button is not grey with nothing selected"
    );
    let before = n_kind(&h, "coincident");
    press(&mut h, "Coincident");
    assert_eq!(edit(&h).constrain, Some("coincident"));
    let status = h.state().shell.status.clone();
    assert!(status.contains("click two points"), "{status}");
    assert!(status.contains("Esc"), "{status}");
    click_at(&mut h, [30.0, 0.0]);
    let status = h.state().shell.status.clone();
    assert!(status.contains("one more point"), "{status}");
    click_at(&mut h, [45.0, 10.0]);
    idle(&mut h);
    assert_eq!(
        n_kind(&h, "coincident"),
        before + 1,
        "the two clicked points are joined"
    );
    assert_eq!(
        edit(&h).constrain,
        Some("coincident"),
        "the tool waits for the next pair"
    );
    assert!(edit(&h).selection.is_empty());
    // Esc leaves the tool
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert_eq!(edit(&h).constrain, None);
    // a tool of two lines: a click near the end of a line picks the line, not its point
    let parallel = n_kind(&h, "parallel");
    press(&mut h, "Parallel");
    let a = line_middle(&h, [0.0, 0.0]);
    let b = line_middle(&h, [75.0, 30.0]);
    click_at(&mut h, [a[0] - 14.0, a[1]]);
    click_at(&mut h, b);
    idle(&mut h);
    assert_eq!(
        n_kind(&h, "parallel"),
        parallel + 1,
        "Parallel made from two clicks"
    );
    // another tool ends it too
    tool(&mut h, "Line");
    assert_eq!(edit(&h).constrain, None);
    tool(&mut h, "Select");
    // selection first still works as before: Equal on two lines picked with Shift
    let equal = n_kind(&h, "equal");
    let a = line_middle(&h, [0.0, 0.0]);
    let b = line_middle(&h, [75.0, 30.0]);
    click_at(&mut h, a);
    let second = view(&h).pick(b, 0.5);
    assert!(matches!(second, Some(sf_gui::sketchedit::Pick::Entity(_))));
    h.state_mut()
        .shell
        .sketch
        .as_mut()
        .unwrap()
        .select(second, true);
    h.run_steps(2);
    press(&mut h, "Equal");
    idle(&mut h);
    assert_eq!(
        n_kind(&h, "equal"),
        equal + 1,
        "Equal made from the selection"
    );
    assert_eq!(
        edit(&h).constrain,
        None,
        "with a fitting selection the button does not wait"
    );
}
