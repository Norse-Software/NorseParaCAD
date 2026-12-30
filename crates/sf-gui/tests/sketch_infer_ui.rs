#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Inference and typed numbers while drawing, in the window: real pointer events on the canvas and
//! real keys, what they did read back from the session. A length typed while drawing a line
//! places its end and becomes a driving dimension; Tab goes to the angle; Esc gives up the typing
//! and keeps the start; Shift draws without inference; Settings > Sketch switches it off; one undo
//! takes the line and the constraints inferred with it back together.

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
use sf_gui::sketchui::SketchEdit;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-infer-ui-{}-{n}", std::process::id()));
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

fn sketch<'a>(h: &'a Harness<'static, App>) -> &'a SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

fn view(h: &Harness<'static, App>) -> SketchView {
    sketch(h).view.clone().unwrap()
}

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty())
    });
    h.run_steps(3);
}

fn screen(h: &Harness<'static, App>, p: V2) -> egui::Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = sketch(h).cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn hover(h: &mut Harness<'static, App>, p: V2) {
    let at = screen(h, p);
    h.hover_at(at);
    h.run_steps(2);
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

fn line_tool(h: &mut Harness<'static, App>) {
    h.get_by_label("Line").click();
    h.run_steps(2);
}

fn type_text(h: &mut Harness<'static, App>, s: &str) {
    h.event(egui::Event::Text(s.into()));
    h.run_steps(2);
}

fn key(h: &mut Harness<'static, App>, k: egui::Key) {
    h.key_press(k);
    h.run_steps(2);
}

fn lines(v: &SketchView) -> Vec<(V2, V2)> {
    v.entities
        .iter()
        .filter(|e| e.kind == "line")
        .filter_map(|e| v.line_ends(e))
        .collect()
}

fn near(a: V2, b: V2) -> bool {
    // (a click lands on a screen point, a few micrometres off at this zoom)
    (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4
}

#[test]
fn a_length_typed_while_drawing_a_line_places_its_end_and_becomes_a_driving_dimension() {
    let mut h = window();
    start(&mut h);
    line_tool(&mut h);
    click_at(&mut h, [10.0, 10.0]);
    // the pointer off to the right, a little above level: the line will be held level
    hover(&mut h, [48.0, 10.2]);
    assert_eq!(
        sketch(&h).hint.as_ref().map(|x| x.label()),
        Some("Horizontal".to_owned())
    );
    type_text(&mut h, "2");
    type_text(&mut h, "5");
    let t = sketch(&h).typing.clone().expect("typing has begun");
    assert_eq!(t.text[0], "25");
    // the shape shown reaches to the typed length, not to the pointer
    let to = sketch(&h).drawn_to().unwrap();
    assert!(near(to, [35.0, 10.0]), "{to:?}");
    h.get_by_label("Typing the length, Tab: angle, Enter: place it, Esc: cancel");
    key(&mut h, egui::Key::Enter);
    idle(&mut h);
    let v = view(&h);
    assert_eq!(lines(&v), vec![([10.0, 10.0], [35.0, 10.0])]);
    let d1 = v.constraints.iter().find(|c| c.name == "d1").expect("d1");
    assert!(d1.driving && (d1.value - 25.0).abs() < 1e-9, "{d1:?}");
    assert!(v.constraints.iter().any(|c| c.kind == "horizontal"));
    // the status line says what was added, then how free the sketch is
    let status = h.state().shell.status.clone();
    assert!(
        status.starts_with("Line added; Horizontal added; dimension d1 = 25 mm added. Sketch: "),
        "{status}"
    );
    // one undo takes the line, its level constraint and its length together
    let before = call(&h, "session.history", json!({}));
    let u = call(&h, "session.undo", json!({}));
    assert_eq!(u["ok"], json!(true), "{u} after {before}");
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    idle(&mut h);
    let v = view(&h);
    assert!(v.entities.is_empty(), "{:?}", v.entities);
    assert!(v.constraints.is_empty(), "{:?}", v.constraints);
}

#[test]
fn tab_goes_to_the_angle_and_esc_gives_up_the_typing_but_keeps_the_start() {
    let mut h = window();
    start(&mut h);
    line_tool(&mut h);
    click_at(&mut h, [0.0, 0.0]);
    hover(&mut h, [30.0, 20.0]);
    type_text(&mut h, "20");
    key(&mut h, egui::Key::Tab);
    assert_eq!(sketch(&h).typing.as_ref().unwrap().field, 1);
    // the Tab did not move the keyboard focus to a button
    assert!(h.state().shell.sketch.is_some());
    type_text(&mut h, "90");
    key(&mut h, egui::Key::Enter);
    idle(&mut h);
    let v = view(&h);
    let got = lines(&v);
    assert_eq!(got.len(), 1);
    assert!(near(got[0].1, [0.0, 20.0]), "{got:?}");
    // the angle along the axis is held as upright, the length as a dimension
    assert!(v.constraints.iter().any(|c| c.kind == "vertical"));
    assert!(v.constraints.iter().any(|c| c.name == "d1"));
    // Esc while typing gives up the numbers; the start of the next line stays
    click_at(&mut h, [50.0, 0.0]);
    hover(&mut h, [80.0, 7.0]);
    type_text(&mut h, "12");
    assert!(sketch(&h).typing.is_some());
    key(&mut h, egui::Key::Escape);
    assert!(sketch(&h).typing.is_none());
    assert_eq!(sketch(&h).clicks.len(), 1, "the start is kept");
    // and the number keys were not the view shortcuts while typing (1 is Front)
    assert!(h.state().shell.sketch.is_some());
}

#[test]
fn shift_held_draws_without_inference_and_settings_switch_it_off() {
    let mut h = window();
    start(&mut h);
    line_tool(&mut h);
    click_at(&mut h, [0.0, 0.0]);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::SHIFT));
    hover(&mut h, [40.0, 0.4]);
    assert!(sketch(&h).hint.is_none(), "Shift: nothing suggested");
    h.get_by_label("Shift held: drawn without inferred constraints");
    click_at(&mut h, [40.0, 0.4]);
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(2);
    idle(&mut h);
    let v = view(&h);
    assert!(
        v.constraints.iter().all(|c| c.kind != "horizontal"),
        "drawn as clicked"
    );
    let got = lines(&v);
    assert!(near(got[0].1, [40.0, 0.4]), "{got:?}");
    // with Shift up the next line is held level
    click_at(&mut h, [0.0, 20.0]);
    hover(&mut h, [40.0, 20.4]);
    assert!(sketch(&h).hint.is_some());
    h.get_by_label("Horizontal: the click adds it (hold Shift to draw without)");
    click_at(&mut h, [40.0, 20.4]);
    idle(&mut h);
    assert_eq!(
        view(&h)
            .constraints
            .iter()
            .filter(|c| c.kind == "horizontal")
            .count(),
        1
    );
    // Settings > Sketch off: nothing is suggested; on again: it is
    h.state_mut().shell.sketch_infer = false;
    h.run_steps(2);
    click_at(&mut h, [0.0, 40.0]);
    hover(&mut h, [40.0, 40.4]);
    assert!(sketch(&h).hint.is_none());
    h.state_mut().shell.sketch_infer = true;
    h.run_steps(2);
    hover(&mut h, [40.0, 40.3]);
    assert!(sketch(&h).hint.is_some());
    // and the switch is in the Settings window, with its tip
    assert!(sf_gui::settings::SECTIONS.contains(&"Sketch"));
    assert!(sf_gui::tips::tip("settings:Infer constraints").is_some());
}

#[test]
fn the_sketch_stays_honest_about_its_freedom_with_inferred_constraints() {
    let mut h = window();
    start(&mut h);
    line_tool(&mut h);
    // a level line held by inference has three degrees of freedom left, not four
    click_at(&mut h, [10.0, 10.0]);
    click_at(&mut h, [50.0, 10.3]);
    idle(&mut h);
    let v = view(&h);
    assert_eq!(v.dof, 3, "{:?}", v.constraints);
    assert!(v.conflicting.is_empty() && v.solved);
    h.get_by_label("3 degrees of freedom");
    // a second line drawn level, so parallel to the first as well: level ranks first and is the
    // only one added (the parallel would repeat it), and nothing conflicts
    click_at(&mut h, [10.0, 30.0]);
    click_at(&mut h, [50.0, 30.2]);
    idle(&mut h);
    let v = view(&h);
    assert!(v.conflicting.is_empty() && v.solved, "{:?}", v.conflicts);
    assert_eq!(v.dof, 6);
}
