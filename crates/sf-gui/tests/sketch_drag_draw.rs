#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Drawing with click-drag-release: the same shapes as click-move-click, from real pointer sequences.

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
    let project = std::env::temp_dir().join(format!("sf-skdragdraw-{}-{n}", std::process::id()));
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

/// A real drag: pointer down on `from`, moves over separate frames, pointer up. `up` is where
/// the button is let go (the last move goes there too).
fn drag_over(h: &mut Harness<'static, App>, from: V2, to: V2) {
    let (from, to) = (screen(h, from), screen(h, to));
    drag_px(h, from, to);
}

fn drag_px(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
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

/// What the sketch holds, relative to `origin`: the kind of each curve and its points, sorted.
fn shapes_at(h: &Harness<'static, App>, origin: V2, known: &Known) -> Vec<String> {
    let v = view(h);
    let mut out: Vec<String> = v
        .points
        .iter()
        .filter(|p| !p.origin && !known.0.contains(&p.id))
        .map(|p| {
            format!(
                "p {:.3} {:.3}",
                p.at[0] - origin[0] + 0.0,
                p.at[1] - origin[1] + 0.0
            )
        })
        .collect();
    out.sort();
    let mut kinds: Vec<String> = v
        .entities
        .iter()
        .filter(|e| !known.1.contains(&e.id))
        .map(|e| format!("e {}", e.kind))
        .collect();
    kinds.sort();
    out.extend(kinds);
    out
}

/// The ids of the points and curves there already are.
type Known = (Vec<u64>, Vec<u64>);

fn max_id(h: &Harness<'static, App>) -> Known {
    let v = view(h);
    (
        v.points.iter().map(|p| p.id).collect(),
        v.entities.iter().map(|e| e.id).collect(),
    )
}

#[test]
fn dragging_draws_the_same_shape_as_two_clicks() {
    // (tool button, first point, second point) for the clicks; the drag is the same shape
    // 60 mm higher up, so both are on the canvas at once.
    let cases: [(&str, V2, V2); 6] = [
        ("Line", [-40.0, -40.0], [-10.0, -30.0]),
        ("Rectangle", [-40.0, -40.0], [-10.0, -30.0]),
        ("Centre Rectangle", [-40.0, -40.0], [-30.0, -35.0]),
        ("Circle", [-30.0, -30.0], [-20.0, -30.0]),
        ("Polygon", [-30.0, -30.0], [-20.0, -30.0]),
        ("Ellipse", [-30.0, -30.0], [-10.0, -30.0]),
    ];
    let mut h = window();
    start(&mut h);
    for (name, a, b) in cases {
        tool(&mut h, name);
        let before = max_id(&h);
        click_at(&mut h, a);
        click_at(&mut h, b);
        if name == "Ellipse" {
            click_at(&mut h, [a[0], a[1] + 8.0]);
        }
        idle(&mut h);
        let by_clicks = shapes_at(&h, a, &before);
        assert!(
            by_clicks.iter().any(|s| s.starts_with("e ")),
            "{name}: clicks drew nothing: {by_clicks:?}"
        );
        let up = [0.0, 60.0];
        let (a2, b2) = ([a[0] + up[0], a[1] + up[1]], [b[0] + up[0], b[1] + up[1]]);
        tool(&mut h, name);
        let before = max_id(&h);
        drag_over(&mut h, a2, b2);
        if name == "Ellipse" {
            // the third point of an ellipse is a click
            click_at(&mut h, [a2[0], a2[1] + 8.0]);
            idle(&mut h);
        }
        let by_drag = shapes_at(&h, a2, &before);
        assert_eq!(by_drag, by_clicks, "{name}: a drag is the two clicks");
        // nothing is left half drawn
        assert!(h.state().shell.sketch.as_ref().unwrap().clicks.is_empty());
    }
}

#[test]
fn a_release_within_five_pixels_goes_on_as_click_move_click() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Rectangle");
    let before = max_id(&h);
    let p1 = [-40.0, -40.0];
    let at = screen(&h, p1);
    // press and release 3 px away: that is a click, not a drag
    drag_px(&mut h, at, at + egui::vec2(3.0, 0.0));
    let sk = h.state().shell.sketch.as_ref().unwrap();
    assert_eq!(sk.clicks.len(), 1, "the first corner waits for the second");
    assert_eq!(view(&h).entities.len(), before.1.len());
    click_at(&mut h, [-10.0, -30.0]);
    idle(&mut h);
    let by_mixed = shapes_at(&h, p1, &before);
    assert_eq!(
        by_mixed.iter().filter(|s| s.starts_with("e line")).count(),
        4
    );
}

#[test]
fn a_drag_over_the_select_tool_still_moves_a_line_and_a_drag_draws_nothing_with_it() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Line");
    drag_over(&mut h, [0.0, 20.0], [40.0, 20.0]);
    tool(&mut h, "Select");
    drag_over(&mut h, [20.0, 20.0], [35.0, 45.0]);
    let v = view(&h);
    let line = v.entities.iter().find(|e| e.kind == "line").unwrap();
    let a = v.point(line.points[0]).unwrap().at;
    assert!(
        (a[0] - 15.0).abs() < 0.1 && (a[1] - 45.0).abs() < 0.1,
        "{a:?}"
    );
}

#[test]
fn a_drag_that_comes_back_to_the_start_is_not_a_shape() {
    let mut h = window();
    start(&mut h);
    tool(&mut h, "Rectangle");
    let before = max_id(&h);
    let q = screen(&h, [-60.0, -20.0]);
    h.hover_at(q);
    h.step();
    h.drag_at(q);
    h.step();
    for d in [30.0, 80.0, 40.0, 2.0] {
        h.hover_at(q + egui::vec2(d, 0.0));
        h.run_steps(2);
    }
    h.drop_at(q + egui::vec2(2.0, 0.0));
    h.run_steps(2);
    let sk = h.state().shell.sketch.as_ref().unwrap();
    assert_eq!(sk.clicks.len(), 1, "let go at the start: the corner waits");
    assert_eq!(view(&h).entities.len(), before.1.len());
}
