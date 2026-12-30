#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 1.3 in the window, with real pointer events: a line end lined up with a point the pointer
//! was moved onto is held level with it; the "Infer constraints" switch over the canvas turns it
//! off and on; geometry is coloured free, held or over-constrained, with a key and a badge that
//! says which; and a sketch an extrude has used is shown with the eye, picked in the view, drawn
//! while picked even when hidden, and shared by a second extrude.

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
use sf_gui::sketchui::{SketchEdit, free_colour, over_colour};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
/// One window at a time: several graphics devices at once in one process can crash it.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-lineup-ui-{}-{n}", std::process::id()));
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
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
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

fn edit<'a>(h: &'a Harness<'static, App>) -> &'a SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

fn view(h: &Harness<'static, App>) -> SketchView {
    edit(h).view.clone().unwrap()
}

fn idle(h: &mut Harness<'static, App>) {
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
    let cam = edit(h).cam;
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

fn send(h: &mut Harness<'static, App>, name: &str, mut args: Value) -> Value {
    args["sketch"] = json!(edit(h).feature);
    let r = call(h, name, args);
    h.state_mut().shell.sketch.as_mut().unwrap().dirty = true;
    h.run_steps(2);
    idle(h);
    r
}

fn line_tool(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Line")
        .click();
    h.run_steps(2);
}

/// How many line paths are drawn in this colour.
fn paths_in(h: &Harness<'static, App>, colour: egui::Color32) -> usize {
    fn count(s: &egui::epaint::Shape, colour: egui::Color32, n: &mut usize) {
        match s {
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| count(s, colour, n)),
            egui::epaint::Shape::Path(p) => {
                if let egui::epaint::ColorMode::Solid(c) = p.stroke.color
                    && c == colour
                {
                    *n += 1;
                }
            }
            _ => {}
        }
    }
    let mut n = 0;
    for c in &h.output().shapes {
        count(&c.shape, colour, &mut n);
    }
    n
}

#[test]
fn a_line_end_lined_up_with_a_point_the_pointer_was_on_is_held_level_with_it() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    start(&mut h);
    let p = send(&mut h, "sketch.add_point", json!({"at": [30, 12]}))["points"][0]
        .as_u64()
        .unwrap();
    line_tool(&mut h);
    // the pointer goes near the point, then onto it: the point is taken to line up with
    hover(&mut h, [25.0, 5.0]);
    hover(&mut h, [30.0, 12.0]);
    assert_eq!(edit(&h).acquired.first(), Some(&p));
    // the start of the line, far left and a little under the point's height
    let off = 2.0 / edit(&h).cam.scale;
    hover(&mut h, [-20.0, 12.0 - off]);
    let hint = edit(&h).hint.clone().expect("lined up");
    assert_eq!(hint.label(), "Level with a point");
    h.get_by_label("Level with a point: the click adds it (hold Shift to draw without)");
    let start = edit(&h).hover.unwrap().at;
    assert!((start[1] - 12.0).abs() < 1e-9, "{start:?}");
    click_at(&mut h, [-20.0, 12.0 - off]);
    click_at(&mut h, [-35.0, 40.0]);
    idle(&mut h);
    let v = view(&h);
    let held = v
        .constraints
        .iter()
        .find(|c| c.kind == "horizontal" && c.entities.is_empty())
        .unwrap_or_else(|| panic!("{:?}", v.constraints));
    assert!(held.points.contains(&p), "{held:?}");
    let other = *held.points.iter().find(|q| **q != p).unwrap();
    assert!((v.point(other).unwrap().at[1] - 12.0).abs() < 1e-9);
    // the status line says what was added
    assert!(
        h.state().shell.status.contains("Horizontal added"),
        "{}",
        h.state().shell.status
    );
}

#[test]
fn the_switch_over_the_canvas_draws_without_constraints_and_with_them_again() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    start(&mut h);
    line_tool(&mut h);
    let switch = sf_gui::sketchui::INFER_SWITCH;
    assert!(h.state().shell.sketch_infer);
    h.get_by_label(switch).click();
    h.run_steps(2);
    assert!(!h.state().shell.sketch_infer, "switched off");
    assert!(!edit(&h).infer);
    assert_eq!(
        h.state().shell.status,
        "Inference off: shapes are drawn without constraints"
    );
    click_at(&mut h, [10.0, 10.0]);
    hover(&mut h, [50.0, 10.3]);
    assert!(edit(&h).hint.is_none());
    click_at(&mut h, [50.0, 10.3]);
    idle(&mut h);
    assert!(
        view(&h).constraints.is_empty(),
        "{:?}",
        view(&h).constraints
    );
    // on again: a nearly level line is held level
    h.get_by_label(switch).click();
    h.run_steps(2);
    assert!(h.state().shell.sketch_infer && edit(&h).infer);
    click_at(&mut h, [10.0, 30.0]);
    click_at(&mut h, [50.0, 30.3]);
    idle(&mut h);
    assert_eq!(
        view(&h)
            .constraints
            .iter()
            .filter(|c| c.kind == "horizontal")
            .count(),
        1
    );
    // the same switch as Settings > Sketch, with its tips
    assert!(sf_gui::tips::tip("sketch:Infer constraints").is_some());
}

#[test]
fn free_held_and_over_constrained_geometry_have_their_colours_and_the_badge_says_so() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    start(&mut h);
    let dark = h.state().shell.dark;
    let (free, over) = (free_colour(dark), over_colour(dark));
    // a free line (not from the origin)
    line_tool(&mut h);
    h.get_by_label(sf_gui::sketchui::INFER_SWITCH).click();
    h.run_steps(2);
    click_at(&mut h, [10.0, 10.0]);
    click_at(&mut h, [40.0, 25.0]);
    idle(&mut h);
    h.run_steps(2);
    assert!(paths_in(&h, free) >= 1, "the free line");
    assert_eq!(paths_in(&h, over), 0);
    h.get_by_label("4 degrees of freedom");
    h.get_by_label("Colours: violet free, ink held, red over-constrained");
    // held level, 30 long and upright: the constraints conflict, the line turns red
    let v = view(&h);
    let line = v.entities.iter().find(|e| e.kind == "line").unwrap().id;
    send(
        &mut h,
        "sketch.constrain",
        json!({"kind": "horizontal", "entities": [line]}),
    );
    let ends = v
        .entities
        .iter()
        .find(|e| e.id == line)
        .unwrap()
        .points
        .clone();
    send(
        &mut h,
        "sketch.constrain",
        json!({"kind": "distance", "points": ends, "value": 30}),
    );
    send(
        &mut h,
        "sketch.constrain",
        json!({"kind": "vertical", "entities": [line]}),
    );
    h.run_steps(2);
    let v = view(&h);
    assert!(!v.conflicting.is_empty(), "{:?}", v.constraints);
    assert!(paths_in(&h, over) >= 1, "the over-constrained line is red");
    assert!(
        h.query_by_label_contains("Over-constrained:").is_some(),
        "the badge"
    );
    // red stays with Free Colour off: it is something to put right
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Free Colour")
        .click();
    h.run_steps(3);
    assert!(paths_in(&h, over) >= 1);
    // taking the upright one out: the line is no longer red
    let upright = v
        .constraints
        .iter()
        .find(|c| c.kind == "vertical")
        .unwrap()
        .id;
    send(
        &mut h,
        "sketch.remove_constraint",
        json!({"constraint": upright}),
    );
    h.run_steps(2);
    assert_eq!(paths_in(&h, over), 0);
}

#[test]
fn a_used_sketch_shown_with_the_eye_and_picked_is_drawn_and_shared_by_a_second_extrude() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let mut h = window();
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [0, 0], "radius": 20}),
    );
    // an open line beside the circle: no region, so it is drawn but no body covers it
    call(
        &h,
        "sketch.add_line",
        json!({"sketch": s, "from": [40, 0], "to": [80, 0]}),
    );
    let e = call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 10}),
    );
    assert_eq!(e["built"], json!(true), "{e}");
    settle(&mut h, "the body", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    // the view looks at all of it
    let rect = h.get_by_label("3D view").rect();
    h.state_mut().shell.docs[0].camera.fit(
        ([-150.0; 3], [150.0; 3]),
        f64::from(rect.width()) / f64::from(rect.height()),
        1.1,
    );
    h.run_steps(4);
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.id == s)
        .unwrap()
        .name
        .clone();
    assert!(
        h.state().shell.docs[0].sketch3d.painted.is_empty(),
        "a used sketch is hidden"
    );
    // the eye in the Model tree shows it; a click on its dashed lines in the view picks it,
    // and the status line says it can be used again
    h.get_by_label(&format!("Show sketch {name}")).click();
    h.run_steps(4);
    let dashes = h.state().shell.docs[0].sketch3d.painted.clone();
    assert!(!dashes.is_empty(), "shown with the eye");
    // the dash furthest from the middle of them all is on the line, clear of the body
    let n = dashes.len() as f32;
    let mid = dashes
        .iter()
        .fold(egui::Vec2::ZERO, |m, d| m + d.a.to_vec2() / n);
    let on = dashes
        .iter()
        .max_by(|x, y| {
            (x.a.to_vec2() - mid)
                .length()
                .total_cmp(&(y.a.to_vec2() - mid).length())
        })
        .copied()
        .unwrap();
    let at = on.a + (on.b - on.a) * 0.5;
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(4);
    assert_eq!(h.state().shell.docs[0].selected_feature, Some(s));
    assert_eq!(
        h.state().shell.status,
        sf_gui::sketch3d::shared_words(&name)
    );
    // hidden again with the eye, it is still drawn while it is picked
    h.get_by_label(&format!("Hide sketch {name}")).click();
    h.run_steps(4);
    let row = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.id == s)
        .unwrap()
        .clone();
    assert!(!h.state().shell.docs[0].sketch3d.visible(&row));
    assert!(
        !h.state().shell.docs[0].sketch3d.painted.is_empty(),
        "the picked sketch is drawn"
    );
    // Extrude starts with it; OK builds a second feature from the same sketch
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    // the ribbon button (the Model tree has a row of the same name further down)
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Extrude")
        .min_by(|x, y| x.rect().top().total_cmp(&y.rect().top()))
        .unwrap()
        .click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["sketch_id"],
        json!(s)
    );
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
    });
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    settle(&mut h, "the second extrude", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .filter(|f| f.kind == "extrude")
            .count()
            == 2
    });
    let info = call(&h, "sketch.info", json!({"sketch": s}));
    let users = info["used_by"].as_array().unwrap();
    assert_eq!(users.len(), 2, "{info}");
    assert!(users.iter().all(|u| u["type"] == json!("extrude")));
    // the eye of the sketch has its short tip and the long one
    assert!(sf_gui::tips::tip("tree:Sketch eye").is_some());
}
