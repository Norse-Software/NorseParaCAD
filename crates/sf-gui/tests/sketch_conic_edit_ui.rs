#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Trim and Offset on a parabola with real pointer events in the sketch window. The parabola is
//! drawn with the mouse (vertex at the origin, focus at (0, 5): y = x^2 / 20, from x = -20 to 20)
//! and crossed by a level line; Trim between the crossings leaves two pieces ending on the line
//! at x = +-sqrt(20 y); Offset by 1 towards the focus gives tangent arcs whose every point is
//! 1 from the parabola within 0.01 mm, measured here by a search along the curve.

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
    let project = std::env::temp_dir().join(format!("sf-conic-edit-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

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
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.pending_move.is_none())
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
}

fn tool(h: &mut Harness<'static, App>, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(2);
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

fn of_kind(v: &SketchView, kind: &str) -> Vec<u64> {
    v.entities
        .iter()
        .filter(|e| e.kind == kind)
        .map(|e| e.id)
        .collect()
}

/// The distance from `p` to y = x^2 / 20: even steps of x, then ternary search.
fn from_parabola(p: V2) -> f64 {
    let d = |x: f64| (x - p[0]).hypot(x * x / 20.0 - p[1]);
    let n = 6000;
    let (lo, hi) = (-25.0, 25.0);
    let h = (hi - lo) / f64::from(n);
    let best = (0..=n)
        .map(|i| lo + h * f64::from(i))
        .min_by(|a, b| d(*a).total_cmp(&d(*b)))
        .unwrap();
    let (mut a, mut b) = (best - h, best + h);
    for _ in 0..200 {
        let (m1, m2) = (a + (b - a) / 3.0, b - (b - a) / 3.0);
        if d(m1) < d(m2) {
            b = m2;
        } else {
            a = m1;
        }
    }
    d((a + b) / 2.0)
}

/// The parabola drawn with the mouse, and a level line across it: returns the line's height.
fn parabola_and_line(h: &mut Harness<'static, App>) -> f64 {
    start(h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Circle menu")
        .click();
    h.run_steps(4);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Parabola")
        .click();
    h.run_steps(3);
    drag_over(h, [0.0, 0.0], [0.0, 5.0]);
    click_at(h, [-20.0, 20.0]);
    click_at(h, [20.0, 20.0]);
    idle(h);
    assert_eq!(of_kind(&view(h), "parabola").len(), 1);
    tool(h, "Line");
    click_at(h, [-25.0, 5.0]);
    click_at(h, [25.0, 5.0]);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    idle(h);
    let v = view(h);
    let line = v
        .entities
        .iter()
        .find(|e| e.kind == "line")
        .expect("a line");
    let ends: Vec<V2> = line
        .points
        .iter()
        .map(|p| v.point(*p).unwrap().at)
        .collect();
    assert!(
        (ends[0][1] - 5.0).abs() < 1e-9 && (ends[1][1] - 5.0).abs() < 1e-9,
        "{ends:?}"
    );
    ends[0][1]
}

#[test]
fn trim_cuts_the_middle_out_of_a_parabola_between_the_crossings_of_a_line() {
    let mut h = window();
    let y = parabola_and_line(&mut h);
    let x = (20.0 * y).sqrt();
    tool(&mut h, "Trim");
    // a click on the curve near the vertex, between the two crossings
    click_at(&mut h, [-3.0, 0.45]);
    idle(&mut h);
    let v = view(&h);
    let pieces = of_kind(&v, "parabola");
    assert_eq!(
        pieces.len(),
        2,
        "status {:?}, tool {:?}",
        h.state().shell.status,
        h.state().shell.sketch.as_ref().unwrap().tool
    );
    let mut ends: Vec<V2> = pieces
        .iter()
        .flat_map(|id| {
            let e = v.entity(*id).unwrap();
            e.points[2..]
                .iter()
                .map(|p| v.point(*p).unwrap().at)
                .collect::<Vec<_>>()
        })
        .collect();
    ends.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let want = [[-20.0, 20.0], [-x, y], [x, y], [20.0, 20.0]];
    for (got, want) in ends.iter().zip(want) {
        assert!(
            (got[0] - want[0]).abs() < 1e-6 && (got[1] - want[1]).abs() < 1e-6,
            "{got:?} vs {want:?}"
        );
    }
    // the curve of each piece stays on y = x^2 / 20, outside the trimmed stretch
    for id in &pieces {
        for q in &v.entity(*id).unwrap().curve {
            assert!((q[1] - q[0] * q[0] / 20.0).abs() < 1e-6, "{q:?}");
            assert!(q[0].abs() >= x - 1e-6, "{q:?}");
        }
    }
    // undo brings the whole parabola back
    h.state_mut().shell.run_command("Undo");
    h.run_steps(5);
    settle(&mut h, "the undo", |a| {
        a.shell
            .sketch
            .as_ref()
            .and_then(|s| s.view.as_ref())
            .is_some_and(|v| v.entities.iter().filter(|e| e.kind == "parabola").count() == 1)
    });
}

#[test]
fn offset_of_a_parabola_by_one_towards_its_focus_is_tangent_arcs_one_away() {
    let mut h = window();
    parabola_and_line(&mut h);
    tool(&mut h, "Offset");
    type_into(&mut h, "Offset distance", "1");
    // pick the parabola, then click on the side of its focus
    click_at(&mut h, [-6.0, 1.8]);
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().selection.len(), 1);
    click_at(&mut h, [0.0, 4.0]);
    idle(&mut h);
    let v = view(&h);
    let arcs = of_kind(&v, "arc");
    assert!(arcs.len() >= 4, "{:?}", v.entities);
    let mut worst: f64 = 0.0;
    for id in &arcs {
        let e = v.entity(*id).unwrap();
        let c = v.centre(e).unwrap();
        let (a0, a1) = (e.start_deg.to_radians(), e.end_deg.to_radians());
        let sweep = (a1 - a0).rem_euclid(std::f64::consts::TAU);
        for i in 0..=50 {
            let a = a0 + sweep * f64::from(i) / 50.0;
            let q = [c[0] + e.radius * a.cos(), c[1] + e.radius * a.sin()];
            worst = worst.max((from_parabola(q) - 1.0).abs());
            // on the focus side: above the curve
            assert!(q[1] > q[0] * q[0] / 20.0, "{q:?}");
        }
    }
    assert!(worst <= 0.01, "{worst}");
    // the copy's free ends are the parabola's ends moved square off it by 1
    let ends: Vec<V2> = v
        .points
        .iter()
        .map(|p| p.at)
        .filter(|p| ((p[0] + 20.0).hypot(p[1] - 20.0) - 1.0).abs() < 1e-6)
        .collect();
    assert!(!ends.is_empty(), "no end 1 from (-20, 20)");
    h.state_mut().shell.run_command("Undo");
    h.run_steps(5);
    settle(&mut h, "the undo", |a| {
        a.shell
            .sketch
            .as_ref()
            .and_then(|s| s.view.as_ref())
            .is_some_and(|v| v.entities.iter().all(|e| e.kind != "arc"))
    });
}
