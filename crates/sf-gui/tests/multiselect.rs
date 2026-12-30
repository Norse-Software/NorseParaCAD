#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Several faces and edges selected at once, with the mouse: Ctrl and a click adds to the
//! selection or takes out of it, a plain click starts again, a click on nothing clears. Fillet
//! rounds every selected edge, Shell opens every selected face. The 3D view's menu selects the
//! chain of edges that run on smoothly from one, the edges round a face, the faces of a body; the
//! filter in the quick bar lets a click pick only faces, edges or bodies. Volumes are checked
//! against the formulas and against the agent's commands. (F13.5c.)

mod dialog_reach;
use dialog_reach::reach;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind, Sel};
use sf_gui::live::Live;
use sf_gui::selection::{self, Filter};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::{Element, Mark};

static N: AtomicUsize = AtomicUsize::new(0);

const PI: f64 = std::f64::consts::PI;

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-multi-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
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
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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
    r
}

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap_or(0.0)
}

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2, modifiers: egui::Modifiers) {
    h.hover_at(at);
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers,
        });
    }
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    press(h, at, egui::Modifiers::NONE);
}

fn ctrl_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    press(h, at, egui::Modifiers::CTRL);
}

fn right_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
}

/// Where a point of the model is on the screen, in the 3D view as it is now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    reach(h, Some(egui::accesskit::Role::TextInput), label);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reach(h, Some(egui::accesskit::Role::ComboBox), list);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

/// A part with a box 40 x 30 x 20 standing on the origin, fitted in the view (which looks from
/// +x, -y and above).
fn boxed() -> Harness<'static, App> {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    h
}

fn set(h: &Harness<'static, App>) -> Vec<Sel> {
    h.state().shell.docs[0].selected_set()
}

/// The points of a selected edge.
fn edge_points(h: &Harness<'static, App>, s: Sel) -> Vec<[f64; 3]> {
    match s {
        (b, Some(Element::Edge(k))) => {
            h.state().shell.docs[0].body(b).unwrap().edges[k as usize].clone()
        }
        _ => panic!("not an edge: {s:?}"),
    }
}

/// The corners of a selected face's mesh.
fn face_points(h: &Harness<'static, App>, s: Sel) -> Vec<[f64; 3]> {
    match s {
        (b, Some(Element::Face(k))) => h.state().shell.docs[0].body(b).unwrap().faces[k as usize]
            .as_ref()
            .unwrap()
            .positions
            .chunks(3)
            .map(|p| [p[0], p[1], p[2]])
            .collect(),
        _ => panic!("not a face: {s:?}"),
    }
}

fn length(points: &[[f64; 3]]) -> f64 {
    points
        .windows(2)
        .map(|w| {
            (0..3)
                .map(|k| (w[1][k] - w[0][k]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .sum()
}

/// Whether an edge runs between these two points (either way round).
fn edge_runs(points: &[[f64; 3]], a: [f64; 3], b: [f64; 3]) -> bool {
    let near = |p: [f64; 3], q: [f64; 3]| (0..3).all(|k| (p[k] - q[k]).abs() < 1e-6);
    let (s, e) = (points[0], points[points.len() - 1]);
    (near(s, a) && near(e, b)) || (near(s, b) && near(e, a))
}

fn label_value(h: &Harness<'static, App>) -> String {
    h.get_by_label("Selection").value().unwrap_or_default()
}

#[test]
fn three_edges_picked_with_ctrl_are_all_rounded_at_once() {
    let mut h = boxed();
    // three edges along x that share no corner: the front top, the front bottom and the back top
    let ends = [
        ([0.0, 0.0, 20.0], [40.0, 0.0, 20.0]),
        ([0.0, 0.0, 0.0], [40.0, 0.0, 0.0]),
        ([0.0, 30.0, 20.0], [40.0, 30.0, 20.0]),
    ];
    for (a, b) in ends {
        let mid = [0, 1, 2].map(|k| (a[k] + b[k]) / 2.0);
        let at = on_screen(&h, mid);
        ctrl_click(&mut h, at);
    }
    let picked = set(&h);
    assert_eq!(picked.len(), 3, "{picked:?}");
    for (s, (a, b)) in picked.iter().zip(ends) {
        assert!(
            edge_runs(&edge_points(&h, *s), a, b),
            "{s:?} is not {a:?}-{b:?}"
        );
    }
    // the last one clicked is the one that counts most
    assert_eq!(h.state().shell.docs[0].selected, Some(picked[2]));
    // the view lights all three, the panel and the status line say so
    let lit: Vec<Sel> = h.state().shell.docs[0]
        .highlights()
        .iter()
        .filter(|m| m.mark == Mark::Selected)
        .map(|m| (m.body, m.element))
        .collect();
    assert_eq!(lit, picked);
    assert_eq!(label_value(&h), "Selected: 3 edges");
    assert!(
        h.state().shell.status.contains("3 edges"),
        "{}",
        h.state().shell.status
    );
    let lengths: Vec<f64> = picked
        .iter()
        .map(|s| length(&edge_points(&h, *s)))
        .collect();

    // Fillet takes all three with one press
    button(&mut h, 1, "Fillet");
    // (the dialog may scroll its fields under the view cube: each row is reached first, and the
    // count is also read from the dialog, since a row out of sight is not in the tree)
    let listed = |h: &Harness<'static, App>| {
        h.state().shell.dialog.as_ref().unwrap().values["edges"]
            .as_array()
            .map_or(0, Vec::len)
    };
    reach(
        &mut h,
        Some(egui::accesskit::Role::Button),
        "Add selected edges",
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edges")
        .click();
    h.run_steps(3);
    for n in 1..=3 {
        reach(&mut h, None, &format!("Remove edge {n}"));
        h.get_by_label(&format!("Remove edge {n}"));
    }
    assert!(h.query_by_label("Remove edge 4").is_none());
    assert_eq!(listed(&h), 3);
    // pressing it again adds nothing that is there already
    reach(
        &mut h,
        Some(egui::accesskit::Role::Button),
        "Add selected edges",
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edges")
        .click();
    h.run_steps(3);
    assert!(h.query_by_label("Remove edge 4").is_none());
    assert_eq!(listed(&h), 3);
    type_in(&mut h, "Radius (mm)", "3");
    ok(&mut h);
    settle(&mut h, "the fillet", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "fillet")
    });
    let r = 3.0_f64;
    let want = 24000.0 - (1.0 - PI / 4.0) * r * r * lengths.iter().sum::<f64>();
    assert!(
        (volume(&h) - want).abs() < 1e-2,
        "{} want {want}",
        volume(&h)
    );

    // the agent's command with the same three places gives the same part
    let other = sf_mcp::start_session(None);
    other.call("part.new", json!({}));
    other.call(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    let near: Vec<Value> = ends
        .iter()
        .map(|(a, b)| json!({"near": ([0, 1, 2].map(|k| (a[k] + b[k]) / 2.0))}))
        .collect();
    assert_eq!(
        other.call("feature.add_fillet", json!({"radius": 3, "edges": near}))["ok"],
        json!(true)
    );
    let v = other.call("part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap();
    assert!((v - volume(&h)).abs() < 1e-6, "{v} against {}", volume(&h));
}

#[test]
fn ctrl_click_takes_one_out_a_plain_click_starts_again_and_nothing_or_escape_clears() {
    let mut h = boxed();
    let front_top = on_screen(&h, [20.0, 0.0, 20.0]);
    let front_bottom = on_screen(&h, [20.0, 0.0, 0.0]);
    let right_top = on_screen(&h, [40.0, 15.0, 20.0]);
    for at in [front_top, front_bottom, right_top] {
        ctrl_click(&mut h, at);
    }
    let three = set(&h);
    assert_eq!(three.len(), 3);
    assert!(three.iter().all(|s| matches!(s.1, Some(Element::Edge(_)))));
    // Ctrl and a click on one that is selected takes it out
    ctrl_click(&mut h, front_bottom);
    assert_eq!(set(&h), vec![three[0], three[2]]);
    assert_eq!(label_value(&h), "Selected: 2 edges");
    // and on it again puts it back, at the end
    ctrl_click(&mut h, front_bottom);
    assert_eq!(set(&h), vec![three[0], three[2], three[1]]);
    // a face too: faces and edges may be mixed
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    ctrl_click(&mut h, top);
    assert_eq!(label_value(&h), "Selected: 1 face, 3 edges");
    // Ctrl and a click on nothing leaves it as it is
    let rect = h.state().shell.viewport_rects[&0];
    let empty = rect.min + egui::vec2(8.0, 8.0);
    ctrl_click(&mut h, empty);
    assert_eq!(set(&h).len(), 4);
    // a plain click starts again with what it is on
    click(&mut h, top);
    let one = set(&h);
    assert_eq!(one.len(), 1);
    assert!(
        face_points(&h, one[0])
            .iter()
            .all(|p| (p[2] - 20.0).abs() < 1e-9)
    );
    assert_eq!(label_value(&h), "Selected: 1 face");
    // a plain click on nothing clears
    ctrl_click(&mut h, front_top);
    assert_eq!(set(&h).len(), 2);
    click(&mut h, empty);
    assert!(set(&h).is_empty());
    assert_eq!(h.state().shell.docs[0].selected, None);
    assert_eq!(label_value(&h), "Selected: nothing");
    // Escape clears too
    ctrl_click(&mut h, front_top);
    ctrl_click(&mut h, right_top);
    assert_eq!(set(&h).len(), 2);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(set(&h).is_empty());
}

#[test]
fn shell_opens_every_selected_face() {
    let mut h = boxed();
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    let front = on_screen(&h, [20.0, 0.0, 10.0]);
    ctrl_click(&mut h, top);
    ctrl_click(&mut h, front);
    let two = set(&h);
    assert_eq!(two.len(), 2);
    assert!(
        face_points(&h, two[0])
            .iter()
            .all(|p| (p[2] - 20.0).abs() < 1e-9)
    );
    assert!(face_points(&h, two[1]).iter().all(|p| p[1].abs() < 1e-9));
    button(&mut h, 1, "Shell");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected faces")
        .click();
    h.run_steps(3);
    h.get_by_label("Remove face 2");
    ok(&mut h);
    settle(&mut h, "the shell", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "shell")
    });
    // walls 2 thick, open at the top and at the front: the box less 36 x 28 x 18
    let want = 24000.0 - 36.0 * 28.0 * 18.0;
    assert!(
        (volume(&h) - want).abs() < 1e-2,
        "{} want {want}",
        volume(&h)
    );
}

#[test]
fn the_menu_selects_the_edges_of_a_face_the_faces_of_a_body_and_a_box_edge_alone() {
    let mut h = boxed();
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    right_click(&mut h, top);
    h.get_by_label("Select all edges of this face").click();
    h.run_steps(3);
    let edges = set(&h);
    assert_eq!(edges.len(), 4, "{edges:?}");
    for s in &edges {
        let p = edge_points(&h, *s);
        assert!(p.iter().all(|q| (q[2] - 20.0).abs() < 1e-9), "{p:?}");
    }
    assert_eq!(label_value(&h), "Selected: 4 edges");
    // the edges of a box meet at right angles: the chain of one is that one alone
    let edge = on_screen(&h, [20.0, 0.0, 20.0]);
    right_click(&mut h, edge);
    h.get_by_label("Select tangent edges").click();
    h.run_steps(3);
    let chain = set(&h);
    assert_eq!(chain.len(), 1, "{chain:?}");
    assert!(edge_runs(
        &edge_points(&h, chain[0]),
        [0.0, 0.0, 20.0],
        [40.0, 0.0, 20.0]
    ));
    // all six faces of the box
    right_click(&mut h, top);
    h.get_by_label("Select all faces of this body").click();
    h.run_steps(3);
    let faces = set(&h);
    assert_eq!(faces.len(), 6);
    assert!(faces.iter().all(|s| matches!(s.1, Some(Element::Face(_)))));
    assert_eq!(label_value(&h), "Selected: 6 faces");
    // on a face, the chain entry has nothing to work on
    right_click(&mut h, top);
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Select tangent edges")
            .accesskit_node()
            .is_disabled()
    );
}

/// A box with rounded upright edges (the given corners), fitted in the view.
fn rounded(corners: &[[f64; 2]]) -> Harness<'static, App> {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    let near: Vec<Value> = corners
        .iter()
        .map(|c| json!({"near": [c[0], c[1], 10.0]}))
        .collect();
    call(
        &h,
        "feature.add_fillet",
        json!({"radius": 5, "edges": near}),
    );
    settle(&mut h, "the rounded box", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "fillet")
            && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    fit(&mut h);
    h
}

#[test]
fn the_chain_of_a_rounded_corner_runs_from_the_straight_edge_round_the_arc() {
    // one corner rounded: the front top edge runs on into the arc and the arc into the right top edge
    let mut h = rounded(&[[40.0, 0.0]]);
    let edge = on_screen(&h, [10.0, 0.0, 20.0]);
    right_click(&mut h, edge);
    h.get_by_label("Select tangent edges").click();
    h.run_steps(3);
    let chain = set(&h);
    assert_eq!(chain.len(), 3, "{chain:?}");
    let total: f64 = chain.iter().map(|s| length(&edge_points(&h, *s))).sum();
    // 35 + a quarter of a circle of 5 + 25 (the arc drawn as a polyline is a little short)
    let want = 35.0 + 25.0 + PI * 5.0 / 2.0;
    assert!((total - want).abs() < 0.01 * want, "{total} want {want}");
    for s in &chain {
        assert!(
            edge_points(&h, *s)
                .iter()
                .all(|p| (p[2] - 20.0).abs() < 1e-6)
        );
    }
    // the edge clicked counts most
    assert!(edge_runs(
        &edge_points(&h, h.state().shell.docs[0].selected.unwrap()),
        [0.0, 0.0, 20.0],
        [35.0, 0.0, 20.0]
    ));

    // all four corners rounded: the whole top rim is one chain of four lines and four arcs
    let mut h = rounded(&[[0.0, 0.0], [40.0, 0.0], [40.0, 30.0], [0.0, 30.0]]);
    let edge = on_screen(&h, [20.0, 0.0, 20.0]);
    right_click(&mut h, edge);
    h.get_by_label("Select tangent edges").click();
    h.run_steps(3);
    let chain = set(&h);
    assert_eq!(chain.len(), 8, "{chain:?}");
    let total: f64 = chain.iter().map(|s| length(&edge_points(&h, *s))).sum();
    let want = 2.0 * (30.0 + 20.0) + 2.0 * PI * 5.0;
    assert!((total - want).abs() < 0.01 * want, "{total} want {want}");
}

#[test]
fn the_filter_lets_a_click_pick_only_faces_only_edges_or_only_bodies() {
    let mut h = boxed();
    let on_edge = on_screen(&h, [20.0, 0.0, 20.0]);
    let on_face = on_screen(&h, [20.0, 15.0, 20.0]);
    // anything: the edge wins where the pointer is on it
    click(&mut h, on_edge);
    assert!(
        matches!(set(&h)[..], [(_, Some(Element::Edge(_)))]),
        "{:?}",
        set(&h)
    );

    // faces only: a click on the edge takes the face under the pointer, the top or the front
    choose(&mut h, "Selection filter", "Faces");
    assert_eq!(h.state().shell.select_filter, Filter::Faces);
    click(&mut h, on_edge);
    let s = set(&h);
    assert_eq!(s.len(), 1, "{s:?}");
    let pts = face_points(&h, s[0]);
    assert!(
        pts.iter().all(|p| (p[2] - 20.0).abs() < 1e-9) || pts.iter().all(|p| p[1].abs() < 1e-9),
        "a face beside the edge: {pts:?}"
    );
    click(&mut h, on_face);
    assert!(
        face_points(&h, set(&h)[0])
            .iter()
            .all(|p| (p[2] - 20.0).abs() < 1e-9)
    );

    // edges only: the middle of a face picks nothing, the edge is picked
    choose(&mut h, "Selection filter", "Edges");
    click(&mut h, on_face);
    assert!(set(&h).is_empty(), "{:?}", set(&h));
    click(&mut h, on_edge);
    assert!(matches!(set(&h)[..], [(_, Some(Element::Edge(_)))]));

    // bodies only: a click on a face or an edge picks the whole body
    choose(&mut h, "Selection filter", "Bodies");
    click(&mut h, on_face);
    let body = h.state().shell.docs[0].bodies[0].id;
    assert_eq!(set(&h), vec![(body, None)]);
    click(&mut h, on_edge);
    assert_eq!(set(&h), vec![(body, None)]);
    assert_eq!(label_value(&h), "Selected: 1 body");

    // and back to anything
    choose(&mut h, "Selection filter", "Anything");
    click(&mut h, on_edge);
    assert!(matches!(set(&h)[..], [(_, Some(Element::Edge(_)))]));
}

// ---------------------------------------------------------------- the pure functions

/// A polyline round a quarter circle about `c` from angle `a0`, in `n` pieces, at height `z`.
fn arc(c: [f64; 2], r: f64, a0: f64, n: usize, z: f64) -> Vec<[f64; 3]> {
    (0..=n)
        .map(|i| {
            let a = a0 + PI / 2.0 * i as f64 / n as f64;
            [c[0] + r * a.cos(), c[1] + r * a.sin(), z]
        })
        .collect()
}

#[test]
fn the_chain_follows_edges_that_run_on_smoothly_and_stops_at_corners() {
    // a square: four lines meeting at right angles
    let sq = |a: [f64; 2], b: [f64; 2]| vec![[a[0], a[1], 0.0], [b[0], b[1], 0.0]];
    let square = vec![
        sq([0.0, 0.0], [10.0, 0.0]),
        sq([10.0, 0.0], [10.0, 10.0]),
        sq([10.0, 10.0], [0.0, 10.0]),
        sq([0.0, 10.0], [0.0, 0.0]),
    ];
    for k in 0..4 {
        assert_eq!(selection::tangent_chain(&square, k, 15.0), vec![k]);
    }
    // a rounded rectangle 20 x 10 with corners of 2, its pieces in no order, the arcs drawn in
    // few pieces (so the first piece leans well off the line it meets)
    let mut rim = vec![
        sq([2.0, 0.0], [18.0, 0.0]),
        arc([18.0, 2.0], 2.0, -PI / 2.0, 3, 0.0),
        sq([20.0, 2.0], [20.0, 8.0]),
        arc([18.0, 8.0], 2.0, 0.0, 3, 0.0),
        sq([18.0, 10.0], [2.0, 10.0]),
        arc([2.0, 8.0], 2.0, PI / 2.0, 3, 0.0),
        sq([0.0, 8.0], [0.0, 2.0]),
        arc([2.0, 2.0], 2.0, PI, 3, 0.0),
    ];
    rim.swap(0, 5);
    // and an upright edge at a corner of the arc, which meets the rim square on
    rim.push(vec![[20.0, 2.0, 0.0], [20.0, 2.0, 5.0]]);
    let mut chain = selection::tangent_chain(&rim, 2, 15.0);
    assert_eq!(chain[0], 2, "the edge it starts from comes first");
    chain.sort_unstable();
    assert_eq!(chain, (0..8).collect::<Vec<_>>());
    assert_eq!(selection::tangent_chain(&rim, 8, 15.0), vec![8]);
    // a line cut in two runs on into itself; one bent by 20 degrees does not at 15, does at 25
    let bent = vec![
        vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        vec![
            [10.0, 0.0, 0.0],
            [
                10.0 + 10.0 * 20f64.to_radians().cos(),
                10.0 * 20f64.to_radians().sin(),
                0.0,
            ],
        ],
        vec![[-10.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
    ];
    let mut c = selection::tangent_chain(&bent, 0, 15.0);
    c.sort_unstable();
    assert_eq!(c, vec![0, 2]);
    assert_eq!(selection::tangent_chain(&bent, 0, 25.0).len(), 3);
    // ends that are a little apart do not meet
    let apart = vec![
        vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]],
        vec![[10.01, 0.0, 0.0], [20.0, 0.0, 0.0]],
    ];
    assert_eq!(selection::tangent_chain(&apart, 0, 15.0), vec![0]);
    assert!(selection::tangent_chain(&apart, 7, 15.0).is_empty());
}

#[test]
fn the_filter_toggle_and_words_do_what_they_say() {
    let face: Sel = (1, Some(Element::Face(2)));
    let edge: Sel = (1, Some(Element::Edge(3)));
    let body: Sel = (4, None);
    let under: Sel = (1, Some(Element::Face(9)));
    let f = |filter, pick| selection::filtered(filter, pick, || Some(under));
    assert_eq!(f(Filter::Anything, Some(edge)), Some(edge));
    assert_eq!(f(Filter::Anything, Some(face)), Some(face));
    assert_eq!(f(Filter::Faces, Some(face)), Some(face));
    assert_eq!(f(Filter::Faces, Some(edge)), Some(under));
    assert_eq!(f(Filter::Edges, Some(edge)), Some(edge));
    assert_eq!(f(Filter::Edges, Some(face)), None);
    assert_eq!(f(Filter::Bodies, Some(edge)), Some((1, None)));
    assert_eq!(f(Filter::Bodies, Some(face)), Some((1, None)));
    for filter in Filter::ALL {
        assert_eq!(f(filter, None), None);
        // a whole component (as an assembly picks) is left as it is
        assert_eq!(f(filter, Some(body)), Some(body));
    }
    let mut s = vec![face, edge];
    selection::toggle(&mut s, face);
    assert_eq!(s, vec![edge]);
    selection::toggle(&mut s, face);
    assert_eq!(s, vec![edge, face]);
    assert_eq!(selection::describe(&[]), "nothing");
    assert_eq!(selection::describe(&[edge]), "1 edge");
    assert_eq!(
        selection::describe(&[edge, edge, face, body, body]),
        "1 face, 2 edges, 2 bodies"
    );
}

#[test]
fn a_selection_set_on_its_own_is_the_whole_selection_and_the_set_has_no_twice() {
    let mut d = Doc::new("p", Kind::Part, vec![], vec![]);
    let (a, b): (Sel, Sel) = ((1, Some(Element::Edge(0))), (1, Some(Element::Edge(1))));
    d.toggle_select(a);
    d.toggle_select(b);
    assert_eq!(d.selected_set(), vec![a, b]);
    assert_eq!(d.selected, Some(b));
    // set straight (as older code does): that one alone
    d.selected = Some((2, None));
    assert_eq!(d.selected_set(), vec![(2, None)]);
    d.select(None);
    assert!(d.selected_set().is_empty() && d.selection.is_empty());
    d.select_all(vec![a, b, a]);
    assert_eq!(d.selected_set(), vec![a, b]);
}
