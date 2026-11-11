#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Path and Cam in the window, used as a person uses them: the ribbon button pressed with the
//! pointer, an edge and a face picked in the view and taken with *Use the selected face or edge*,
//! a value typed, the preview, OK. A base plate (120 x 60 x 6, its top at z = 0, from x = -40 to
//! 80, y = -30 to 30); a pin (radius 2) follows its front edge a quarter of the way along; a cam
//! (a disc of radius 20, its centre 5 from the axis it turns about) pushes a roller (radius 3)
//! along the X axis to `x = 5 cos a + sqrt(23^2 - 25 sin^2 a)`, worked out here.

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
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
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
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

/// A press and release of the left button where a control is: real pointer events.
fn press(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    let at = h.get_by_role_and_label(role, label).rect().center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    press(h, egui::accesskit::Role::TextInput, label);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn window(with: &[(&str, [f64; 3], bool)]) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-pathcam-gui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    for (file, f) in [
        (
            "base",
            json!({"kind": "box", "a": 120, "b": 60, "c": 6, "origin": [-40, -30, -6]}),
        ),
        ("pin", json!({"kind": "cylinder", "a": 2, "b": 10})),
        (
            "cam",
            json!({"kind": "cylinder", "a": 20, "b": 5, "origin": [5, 0, 0]}),
        ),
        ("roller", json!({"kind": "cylinder", "a": 3, "b": 10})),
    ] {
        let d = call(&h, "part.new", json!({}))["doc"].clone();
        let mut a = f.clone();
        a["doc"] = d.clone();
        call(&h, "feature.add_primitive", a);
        call(
            &h,
            "document.save",
            json!({"doc": d, "path": format!("{file}.sforge"), "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": d, "discard": true}));
    }
    call(&h, "assembly.new", json!({}));
    call(&h, "assembly.place", json!({"path": "base.sforge"}));
    for (file, at, grounded) in with {
        call(
            &h,
            "assembly.place",
            json!({"path": format!("{file}.sforge"), "position": at, "grounded": grounded}),
        );
    }
    let want = 1 + with.len();
    settle(&mut h, "the assembly", move |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.bodies.len() == want)
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h
}

fn body<'a>(h: &'a Harness<'static, App>, name: &str) -> &'a sf_viewport::Body {
    let a = h.state().shell.active;
    h.state().shell.docs[a]
        .bodies
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no body {name}"))
}

/// Select the edge of a component whose every point passes `on` (and that has more than `least`
/// points: a circle rather than a seam).
fn select_edge(
    h: &mut Harness<'static, App>,
    name: &str,
    least: usize,
    on: impl Fn([f64; 3]) -> bool,
) {
    let (id, k) = {
        let b = body(h, name);
        let k = b
            .edges
            .iter()
            .position(|e| e.len() > least && e.iter().all(|p| on(*p)))
            .unwrap_or_else(|| panic!("no such edge of {name}"));
        (b.id, k as u32)
    };
    let a = h.state().shell.active;
    h.state_mut().shell.docs[a].selected = Some((id, Some(sf_viewport::Element::Edge(k))));
    h.run_steps(2);
}

fn select_face(h: &mut Harness<'static, App>, name: &str, on: impl Fn([f64; 3]) -> bool) {
    let (id, k) = {
        let b = body(h, name);
        let k = b
            .faces
            .iter()
            .position(|f| {
                f.as_ref()
                    .is_some_and(|m| m.positions.chunks(3).all(|p| on([p[0], p[1], p[2]])))
            })
            .unwrap_or_else(|| panic!("no such face of {name}"));
        (b.id, k as u32)
    };
    let a = h.state().shell.active;
    h.state_mut().shell.docs[a].selected = Some((id, Some(sf_viewport::Element::Face(k))));
    h.run_steps(2);
}

fn use_for(h: &mut Harness<'static, App>, field: &str) {
    press(
        h,
        egui::accesskit::Role::Button,
        &format!("Use the selected face or edge for {field}"),
    );
}

fn settled_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
}

fn placed_at(h: &Harness<'static, App>, name: &str) -> [f64; 3] {
    let info = call(h, "assembly.info", json!({}));
    let o = info["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap()
        .clone();
    let p = o["placement"]["position"].as_array().unwrap();
    [0, 1, 2].map(|i| p[i].as_f64().unwrap())
}

#[test]
fn a_pin_is_put_a_quarter_of_the_way_along_an_edge_from_the_path_dialog() {
    let mut h = window(&[("pin", [0.0, 0.0, 30.0], false)]);
    press(&mut h, egui::accesskit::Role::Button, "Path");
    assert_eq!(h.state().shell.dialog.as_ref().unwrap().spec.button, "Path");
    // the front top edge of the plate, and the pin's bottom circle
    select_edge(&mut h, "base:1", 1, |p| {
        (p[1] + 30.0).abs() < 1e-6 && p[2].abs() < 1e-6
    });
    use_for(&mut h, "Path (an edge of a component)");
    // (the pin stands where it was placed, 30 up)
    select_edge(&mut h, "pin:1", 4, |p| {
        (p[2] - 30.0).abs() < 1e-6 && ((p[0] * p[0] + p[1] * p[1]).sqrt() - 2.0).abs() < 1e-6
    });
    use_for(&mut h, "Point that follows (a vertex, circle or axis)");
    type_into(&mut h, "Place along the path (0 to 1)", "0.25");
    settled_preview(&mut h);
    assert!(h.state().shell.dialog.as_ref().unwrap().error.is_none());
    press(&mut h, egui::accesskit::Role::Button, "OK");
    settle(&mut h, "the constraint", |a| a.shell.dialog.is_none());
    // a quarter of 120 from one end or the other of the edge
    let p = placed_at(&h, "pin:1");
    let ok = |x: f64| near(p[0], x) && near(p[1], -30.0) && near(p[2], 0.0);
    assert!(ok(-40.0 + 30.0) || ok(80.0 - 30.0), "{p:?}");
}

fn follower_x(a: f64) -> f64 {
    let a = a.to_radians();
    5.0 * a.cos() + (23.0f64.powi(2) - 25.0 * a.sin().powi(2)).sqrt()
}

#[test]
fn the_cam_dialog_puts_the_roller_on_the_cam_and_turning_the_cam_pushes_it() {
    let mut h = window(&[("cam", [0.0; 3], true), ("roller", [30.0, 0.0, 0.0], false)]);
    // the roller stands on the plate, its axis on the X axis (30 from the plate's front face)
    call(
        &h,
        "assembly.constrain",
        json!({"kind": "mate",
               "a": {"occurrence": "base:1", "face": {"near": [-30, 20, 0]}},
               "b": {"occurrence": "roller:1", "face": {"near": [0, 0, 0]}}}),
    );
    call(
        &h,
        "assembly.constrain",
        json!({"kind": "distance", "offset": -30,
               "a": {"occurrence": "base:1", "face": {"near": [20, -30, -3]}},
               "b": {"occurrence": "roller:1", "face": {"near": [3, 0, 5]}}}),
    );
    h.run_steps(5);
    press(&mut h, egui::accesskit::Role::Button, "Cam");
    // the top edge round the cam, and the roller's round face
    select_edge(&mut h, "cam:1", 4, |p| {
        (p[2] - 5.0).abs() < 1e-6
            && (((p[0] - 5.0).powi(2) + p[1] * p[1]).sqrt() - 20.0).abs() < 1e-3
    });
    use_for(&mut h, "Cam profile (an edge round the cam)");
    let roller_x = placed_at(&h, "roller:1")[0];
    select_face(&mut h, "roller:1", |p| {
        (((p[0] - roller_x).powi(2) + p[1] * p[1]).sqrt() - 3.0).abs() < 1e-3
    });
    use_for(&mut h, "Follower (a roller's axis, a circle or a tip)");
    type_into(&mut h, "Roller radius (mm)", "3");
    settled_preview(&mut h);
    assert!(
        h.state().shell.dialog.as_ref().unwrap().error.is_none(),
        "{:?}",
        h.state().shell.dialog.as_ref().unwrap().error
    );
    press(&mut h, egui::accesskit::Role::Button, "OK");
    settle(&mut h, "the constraint", |a| a.shell.dialog.is_none());
    h.run_steps(3);
    assert!(near(placed_at(&h, "roller:1")[0], follower_x(0.0)));
    // the cam turned a quarter: the roller comes in
    call(
        &h,
        "assembly.move",
        json!({"occurrence": "cam:1", "rotate": {"axis": [0, 0, 1], "angle_deg": 90}}),
    );
    assert!(near(placed_at(&h, "roller:1")[0], follower_x(90.0)));
}

#[test]
fn the_wheel_on_path_and_cam_shows_their_long_tips() {
    let mut h = window(&[]);
    for label in ["Path", "Cam"] {
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, label)
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(4);
        let (short, long) = tip(label).unwrap();
        h.get_by_label(short);
        middle(&mut h, at);
        h.run_steps(4);
        h.get_by_label(long);
        h.hover_at(egui::pos2(5.0, 990.0));
        h.run_steps(4);
    }
}
