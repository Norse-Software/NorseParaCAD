#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The flexible solve in the window, used as a person uses it: a copy of a sub-assembly made
//! flexible in the Flexible dialog, then an Angle made in its dialog between a face of the lever
//! in the other (rigid) copy and the same face of the lever inside the flexible copy: the lever
//! inside turns by the angle through the copy's hinge. `hinge`: a pin (radius 4) and a lever (60 x
//! 10 x 5, its hole on the pin, from x = -5 to 55, y = -5 to 5); the box of the turned copy is
//! worked out here from the lever's corners.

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
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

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

#[allow(dead_code)]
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

/// Open a drop-down list and press the entry in it (not a label of the same text elsewhere, such
/// as the component's line in the model tree).
fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    let before: Vec<egui::Rect> = h.query_all_by_label(entry).map(|n| n.rect()).collect();
    press(h, egui::accesskit::Role::ComboBox, list);
    let at = h
        .query_all_by_label(entry)
        .map(|n| n.rect())
        .find(|r| !before.contains(r))
        .unwrap_or_else(|| panic!("{entry} is not in the list {list}"))
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-flex-gui-{}-{n}", std::process::id()));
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
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    for (file, f, more) in [
        ("pin", json!({"kind": "cylinder", "a": 4, "b": 40}), vec![]),
        (
            "lever",
            json!({"kind": "box", "a": 60, "b": 10, "c": 5}),
            vec![
                json!({"kind": "cylinder", "a": 4, "b": 15, "operation": "cut", "origin": [5, 5, -5]}),
            ],
        ),
    ] {
        let d = call(&h, "part.new", json!({}))["doc"].clone();
        for g in std::iter::once(f).chain(more) {
            let mut a = g.clone();
            a["doc"] = d.clone();
            call(&h, "feature.add_primitive", a);
        }
        call(
            &h,
            "document.save",
            json!({"doc": d, "path": format!("{file}.sforge"), "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": d, "discard": true}));
    }
    let sub = call(&h, "assembly.new", json!({}))["doc"].clone();
    call(
        &h,
        "assembly.place",
        json!({"doc": sub, "path": "pin.sforge"}),
    );
    call(
        &h,
        "assembly.place",
        json!({"doc": sub, "path": "lever.sforge", "position": [-5, -5, 10]}),
    );
    call(
        &h,
        "assembly.joint",
        json!({"doc": sub, "kind": "revolute", "name": "Hinge", "limits": {"min": -120, "max": 120},
               "a": {"occurrence": "pin:1", "face": {"where": {"type": "cylinder"}}},
               "b": {"occurrence": "lever:1", "face": {"where": {"type": "cylinder"}}}}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": sub, "path": "hinge.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": sub, "discard": true}));
    call(&h, "assembly.new", json!({}));
    call(&h, "assembly.place", json!({"path": "hinge.sforge"}));
    call(
        &h,
        "assembly.place",
        json!({"path": "hinge.sforge", "position": [0, 100, 0], "grounded": true}),
    );
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.bodies.len() == 2)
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

fn hinge_box(a: f64, at: [f64; 2]) -> ([f64; 2], [f64; 2]) {
    let (c, s) = (a.to_radians().cos(), a.to_radians().sin());
    let mut lo = [-4.0f64, -4.0];
    let mut hi = [4.0f64, 4.0];
    for (x, y) in [(-5.0, -5.0), (55.0, -5.0), (55.0, 5.0), (-5.0, 5.0)] {
        let p = [c * x - s * y, s * x + c * y];
        for k in 0..2 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (
        [lo[0] + at[0], lo[1] + at[1]],
        [hi[0] + at[0], hi[1] + at[1]],
    )
}

#[test]
fn an_angle_made_in_its_dialog_turns_the_lever_inside_the_flexible_copy() {
    let mut h = window();
    // the second copy made flexible, its hinge where it is
    press(&mut h, egui::accesskit::Role::Button, "Flexible");
    choose(&mut h, "Sub-assembly", "hinge:2");
    type_into(&mut h, "Joint of the sub-assembly", "Hinge");
    type_into(&mut h, "Where it stands in this copy", "0");
    settled_preview(&mut h);
    press(&mut h, egui::accesskit::Role::Button, "OK");
    settle(&mut h, "flexible", |a| a.shell.dialog.is_none());
    h.run_steps(5);
    // the angle: the side of the lever in the rigid copy, and the same side inside the flexible one
    press(&mut h, egui::accesskit::Role::Button, "Angle");
    let side = |y0: f64| {
        move |p: [f64; 3]| (p[1] - y0).abs() < 1e-6 && p[2] > 10.0 - 1e-6 && p[0] > -5.0 - 1e-6
    };
    select_face(&mut h, "hinge:1", side(-5.0));
    use_for(&mut h, "First face or edge (stays)");
    select_face(&mut h, "hinge:2", side(95.0));
    use_for(&mut h, "Second face or edge (moves)");
    type_into(&mut h, "Angle (degrees)", "30");
    settled_preview(&mut h);
    press(&mut h, egui::accesskit::Role::Button, "OK");
    settle(&mut h, "the lever turned", |a| {
        a.shell.dialog.is_none()
            && a.shell.docs[a.shell.active].bodies.iter().any(|b| {
                b.name == "hinge:2"
                    && sf_viewport::bounds_of(std::slice::from_ref(b))
                        .is_some_and(|(lo, hi)| hi[1] - lo[1] > 20.0)
            })
    });
    h.run_steps(3);
    // turned 30 one way or the other: the box says which
    let (lo, hi) = sf_viewport::bounds_of(std::slice::from_ref(body(&h, "hinge:2"))).unwrap();
    let fits = |a: f64| {
        let (wl, wh) = hinge_box(a, [0.0, 100.0]);
        (0..2).all(|k| (lo[k] - wl[k]).abs() < 0.05 && (hi[k] - wh[k]).abs() < 0.05)
    };
    assert!(fits(30.0) || fits(-30.0), "{lo:?} {hi:?}");
    // the rigid copy is as it was
    let (lo, hi) = sf_viewport::bounds_of(std::slice::from_ref(body(&h, "hinge:1"))).unwrap();
    let (wl, wh) = hinge_box(0.0, [0.0, 0.0]);
    assert!((0..2).all(|k| (lo[k] - wl[k]).abs() < 0.05 && (hi[k] - wh[k]).abs() < 0.05));
}
