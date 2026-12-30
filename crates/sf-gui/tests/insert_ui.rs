#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A screw put in its hole with the pointer, held to the assembly's planes from the lists, and
//! checked for collisions. The plate is 40 x 40 x 14 with a tapped M6 hole at (20, 20); the screw
//! is an ISO 4762 M6 x 20 (head 6 high), lying beside it with its head down. In its thread it
//! shares the ring from 5 to 6 across over 14 mm with the plate: pi (9 - 6.25) 14 = 120.95 mm3.

mod crisp_common;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use crisp_common::CpuRenderer;
use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const FIRST: &str = "First round edge (stays)";
const SECOND: &str = "Second round edge (moves)";

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-2
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}: {}; {:?}",
            h.state().shell.status,
            h.state()
                .shell
                .dialog
                .as_ref()
                .map(|d| (&d.error, &d.values))
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let live = h.state().shell.live.as_ref().unwrap();
    let r = live.host.call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.run_steps(2);
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, role: Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run_steps(3);
    let at = h.get_by_role_and_label(role, label).rect().center();
    click_at(h, at);
}

/// Open a list and press an entry of it.
fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    let before: Vec<egui::Rect> = h.query_all_by_label(entry).map(|n| n.rect()).collect();
    press(h, Role::ComboBox, list);
    let at = h
        .query_all_by_label(entry)
        .map(|n| n.rect())
        .find(|r| !before.contains(r))
        .unwrap_or_else(|| panic!("{entry} is not in the list {list}"))
        .center();
    click_at(h, at);
}

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-insertui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_step_dt(0.05)
        .renderer(CpuRenderer::default())
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 40, "c": 14}),
    );
    call(
        &h,
        "feature.add_workplane",
        json!({"doc": d, "name": "Top", "base": "XY", "offset": 14}),
    );
    let sk = call(&h, "sketch.new", json!({"doc": d, "plane": "Top"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_circle",
        json!({"doc": d, "sketch": sk, "center": [20, 20], "radius": 2}),
    );
    call(
        &h,
        "feature.add_hole",
        json!({"doc": d, "sketch_id": sk, "standard": "M6", "purpose": "tapped"}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": d, "path": "plate.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    call(
        &h,
        "catalog.make",
        json!({"kind": "iso4762", "size": "M6", "length": 20, "path": "screw.sforge"}),
    );
    call(&h, "assembly.new", json!({}));
    call(
        &h,
        "assembly.place",
        json!({"path": "plate.sforge", "name": "Plate", "position": [0, 0, 0]}),
    );
    // head down: the circle under its head can be seen from above
    call(
        &h,
        "assembly.place",
        json!({"path": "screw.sforge", "name": "Screw", "position": [60, 20, 6],
               "rotate": {"axis": [1, 0, 0], "angle_deg": 180}}),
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
    h.run_steps(5);
    h.state_mut().shell.run_command("Fit");
    h.run_steps(3);
    h.state_mut().shell.finish_move_of(at);
    h.run_steps(3);
    h
}

/// Click the circle round (`x`, `y`) at height `z` where it is seen: on its near side, or (`far`)
/// on the other.
fn click_circle(h: &mut Harness<'static, App>, x: f64, y: f64, z: f64, r: f64, far: bool) {
    let at = {
        let s = &h.state().shell;
        let v = s.viewport_rects[&s.active];
        let (w, hh) = (f64::from(v.width()), f64::from(v.height()));
        let cam = s.docs[s.active].camera;
        let (_, dir) = cam.ray(w / 2.0, hh / 2.0, w, hh);
        let l = dir[0].hypot(dir[1]);
        let k = if far { r / l } else { -r / l };
        let (px, py, _) = cam
            .project([x + k * dir[0], y + k * dir[1], z], w, hh)
            .unwrap();
        v.min + egui::vec2(px as f32, py as f32)
    };
    click_at(h, at);
    let s = &h.state().shell;
    assert!(
        matches!(
            s.docs[s.active].selected,
            Some((_, Some(sf_viewport::Element::Edge(_))))
        ),
        "an edge is selected: {:?}",
        s.docs[s.active].selected
    );
}

/// From where to where the screw stands, as the view shows it (the preview, when there is one).
fn screw(a: &App) -> Option<(f64, f64)> {
    let d = &a.shell.docs[a.shell.active];
    let shown = d.shown_bodies();
    let b = shown.iter().find(|b| b.name == "Screw")?;
    let (lo, hi) = sf_viewport::bounds_of(std::slice::from_ref(b))?;
    (near(lo[0] + hi[0], 40.0) && near(lo[1] + hi[1], 40.0)).then_some((lo[2], hi[2]))
}

fn stands(lo: f64, hi: f64) -> impl Fn(&App) -> bool {
    move |a| screw(a).is_some_and(|(p, q)| near(p, lo) && near(q, hi))
}

/// Insert, with both circles clicked in the view.
fn insert(h: &mut Harness<'static, App>) {
    press(h, Role::Button, "Insert");
    click_circle(h, 20.0, 20.0, 14.0, 2.5, true);
    press(
        h,
        Role::Button,
        &format!("Use the selected face or edge for {FIRST}"),
    );
    click_circle(h, 60.0, 20.0, 6.0, 3.0, false);
    press(
        h,
        Role::Button,
        &format!("Use the selected face or edge for {SECOND}"),
    );
}

#[test]
fn a_screw_clicked_into_its_hole_goes_in_shank_first_and_can_be_turned_over() {
    let mut h = window();
    insert(&mut h);
    settle(&mut h, "the shank in the hole", stands(-6.0, 20.0));
    press(&mut h, Role::CheckBox, "Turn it over");
    settle(&mut h, "it turned over", stands(8.0, 34.0));
    press(&mut h, Role::CheckBox, "Turn it over");
    settle(&mut h, "it back again", stands(-6.0, 20.0));
    press(&mut h, Role::Button, "OK");
    settle(&mut h, "the constraint", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    settle(&mut h, "the screw in its hole", stands(-6.0, 20.0));

    // the check: no collision, and the thread listed by its name
    press(&mut h, Role::Button, "Interference");
    settle(&mut h, "the check", |a| a.shell.overlaps.is_some());
    h.get_by_label("1 thread(s) in their holes. These are not collisions.");
    assert_eq!(
        h.state().shell.status,
        "No components overlap; 1 thread(s) in their holes"
    );
    press(&mut h, Role::Button, "Screw in Plate: M6 (121.0 mm\u{b3})");
    assert_eq!(
        h.state().shell.selected_component().map(|c| c.name.clone()),
        Some("Screw".to_owned())
    );

    // one step to undo
    call(&h, "session.undo", json!({}));
    settle(&mut h, "undo", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.is_empty())
    });
}

#[test]
fn a_part_is_held_to_the_assemblys_planes_from_the_lists() {
    let mut h = window();
    let (a, b) = ("First face or edge (stays)", "Second face or edge (moves)");
    press(&mut h, Role::Button, "Flush");
    // which of them cannot be asked before whose
    choose(&mut h, &format!("Plane or axis of, for {a}"), "Assembly");
    choose(&mut h, &format!("Plane or axis for {a}"), "XY plane");
    h.get_by_label("Assembly, XY plane");
    // the plane on top of the head is one of the screw's own work planes
    choose(&mut h, &format!("Plane or axis of, for {b}"), "Screw");
    choose(&mut h, &format!("Plane or axis for {b}"), "Head top");
    h.get_by_label("Screw, Head top");
    let low = |a: &App| {
        let d = &a.shell.docs[a.shell.active];
        d.shown_bodies()
            .iter()
            .find(|b| b.name == "Screw")
            .and_then(|b| sf_viewport::bounds_of(std::slice::from_ref(b)))
            .map(|(lo, hi)| (lo[2], hi[2]))
    };
    // the top of the head at 0, the rest (26 long in all) under it
    settle(&mut h, "the preview", move |a| {
        low(a).is_some_and(|(p, q)| near(p, -26.0) && near(q, 0.0))
    });
    press(&mut h, Role::Button, "OK");
    settle(&mut h, "the constraint", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1 && i.report.ok)
    });
    let info = h.state().shell.docs[h.state().shell.active]
        .assembly
        .clone()
        .unwrap();
    assert_eq!(info.constraints[0].a.name, "Assembly");
    // opened again from its row, the dialog holds the same planes, and another can be chosen
    h.get_by_label("Flush:1: Assembly to Screw").scroll_to_me();
    h.run_steps(3);
    let c = info.constraints[0].clone();
    h.state_mut().shell.constraint_edit_open(&c);
    h.run_steps(3);
    h.get_by_label("Assembly, XY plane");
    h.get_by_label("Screw, Head top");
    choose(&mut h, &format!("Plane or axis for {b}"), "XY plane");
    press(&mut h, Role::Button, "OK");
    // the screw's own origin is under its head
    settle(&mut h, "the other plane", move |a| {
        a.shell.dialog.is_none() && low(a).is_some_and(|(p, q)| near(p, -20.0) && near(q, 6.0))
    });
}
