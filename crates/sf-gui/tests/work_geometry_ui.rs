#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]
//! Work geometry and the new patterns, made from their windows with real pointer events: the
//! plane through (0,0,10), (1,0,10), (0,1,10) is z = 10; an axis through two points runs along
//! their difference; where it meets a plane is worked out here; a coordinate system brings planes
//! a sketch can be drawn on; five posts 20 apart along a 100 mm path are at x = 10 ... 90; three
//! sketch points get three copies; a count of floor(width / pitch) follows the parameters. Each is
//! opened again from the tree, undone and redone, saved and opened again.

mod dialog_reach;
use dialog_reach::reach;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const PI: f64 = std::f64::consts::PI;

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-parity-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(2000.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    (h, project)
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
    // OK is for what the session has tried: wait for the last preview
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
    });
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

/// Close the window without making anything, once the session has answered the last try (a try
/// that is still running when the test ends keeps the process from ending).
fn cancel(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| !d.inflight)
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    reach(h, Some(egui::accesskit::Role::TextInput), label);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    if text.is_empty() {
        h.key_press(egui::Key::Backspace);
    } else {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
            .type_text(text);
    }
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

fn tick(h: &mut Harness<'static, App>, label: &str) {
    reach(h, Some(egui::accesskit::Role::CheckBox), label);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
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

/// One body as the part measures it.
#[derive(Debug, Clone, Copy)]
struct Measured {
    volume: f64,
    min: [f64; 3],
    max: [f64; 3],
}

fn measure(h: &Harness<'static, App>, doc: Option<&str>) -> Vec<Measured> {
    let args = doc.map_or_else(|| json!({}), |d| json!({"doc": d}));
    call(h, "part.measure", args)["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            let v3 = |k: &str| {
                let a = &b["bbox"][k];
                [0, 1, 2].map(|i| a[i].as_f64().unwrap())
            };
            Measured {
                volume: b["volume"].as_f64().unwrap(),
                min: v3("min"),
                max: v3("max"),
            }
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-3 * b.abs().max(1.0)
}

fn is_box(m: &Measured, min: [f64; 3], max: [f64; 3]) -> bool {
    (0..3).all(|i| (m.min[i] - min[i]).abs() < 1e-3 && (m.max[i] - max[i]).abs() < 1e-3)
}

/// Wait until the part's bodies satisfy a condition (a change is made on the session and read back).
fn wait_bodies(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&[Measured]) -> bool) {
    let t = Instant::now();
    loop {
        let now = measure(h, None);
        if ok(&now) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: {now:?}"
        );
        h.run_steps(2);
    }
}

fn feature_id(h: &mut Harness<'static, App>, kind: &str) -> i64 {
    let want = kind.to_owned();
    settle(h, "the feature", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == want)
    });
    h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == kind)
        .unwrap()
        .id
}

fn stored(h: &mut Harness<'static, App>, kind: &str) -> Value {
    let id = feature_id(h, kind);
    call(h, "feature.get", json!({"feature": id}))["result"]["feature"].clone()
}

fn values(h: &Harness<'static, App>) -> serde_json::Map<String, Value> {
    h.state()
        .shell
        .dialog
        .as_ref()
        .expect("a dialog")
        .values
        .clone()
}

/// A double click on a feature in the tree, and the window that opens with it.
fn reopen(h: &mut Harness<'static, App>, kind: &str) {
    // (the session has made the feature before the window has its list: wait for the row)
    let want = kind.to_owned();
    settle(h, "the feature in the tree", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == want)
    });
    h.run_steps(20);
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == kind)
        .unwrap()
        .name
        .clone();
    let row = h
        .get_all_by_label_contains(&name)
        .find(|n| {
            n.rect().left() < 300.0
                && n.rect().top() > 200.0
                && n.accesskit_node().role() == egui::accesskit::Role::Button
                // (the eye in front of a work feature has the name in its label too)
                && !n.accesskit_node().label().is_some_and(|l| l.starts_with("Hide") || l.starts_with("Show"))
        })
        .unwrap_or_else(|| panic!("the row of {name}"));
    let at = row.rect().center();
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        h.step();
    }
    h.run_steps(2);
    settle(h, "its window", |a| a.shell.dialog.is_some());
    h.run_steps(3);
}

/// A rectangle sketch on the XY plane, 20 x 10 from the origin; its feature number.
fn rect_sketch(h: &mut Harness<'static, App>, w: f64, d: f64) -> i64 {
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_rectangle",
        json!({"sketch": s, "corner1": [0, 0], "corner2": [w, d]}),
    );
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    s
}

/// The n-th "Add selected face" button (a dialog with several face fields has several).
fn add_face(h: &mut Harness<'static, App>, n: usize) {
    reach(h, Some(egui::accesskit::Role::Button), "Add selected face");
    if let Some(node) = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .nth(n)
    {
        node.scroll_to_me();
    }
    h.run_steps(10);
    let nodes: Vec<_> = h
        .query_all_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .collect();
    nodes
        .get(n)
        .unwrap_or_else(|| panic!("face button {n} of {}", nodes.len()))
        .click();
    h.run_steps(3);
}

fn undo(h: &mut Harness<'static, App>) {
    h.state_mut().shell.run_command("Undo");
    h.run_steps(3);
}

fn redo(h: &mut Harness<'static, App>) {
    h.state_mut().shell.run_command("Redo");
    h.run_steps(3);
}

/// Save the part, open the file as a second document and measure it there.
fn saved_and_reopened(h: &mut Harness<'static, App>, project: &std::path::Path) -> Vec<Measured> {
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": "parity.sforge", "overwrite": true}),
    );
    let path = project.join("parity.sforge");
    let opened = call(h, "document.open", json!({"path": path.to_string_lossy()}));
    let other = opened["result"]["doc"].as_str().unwrap().to_owned();
    let m = measure(h, Some(&other));
    call(h, "document.close", json!({"doc": other, "discard": true}));
    m
}

// ------------------------------------------------------------------ helpers of this file

/// The other work features are under the arrow of the Plane button.
/// An entry of a drop-down in the window of a feature (the Model tree on the left has the same
/// names, so only what is in the window counts).
fn pick(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reach(h, Some(egui::accesskit::Role::ComboBox), list);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .rfind(|n| n.rect().left() > 300.0)
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn menu(h: &mut Harness<'static, App>, entry: &str) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Plane menu")
        .click();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, entry)
        .click();
    h.run_steps(3);
}

fn geometry(h: &Harness<'static, App>) -> Value {
    call(h, "part.work_geometry", json!({}))["result"].clone()
}

fn find<'a>(list: &'a Value, key: &str, name: &str) -> &'a Value {
    list[key]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x["name"] == name)
        .unwrap_or_else(|| panic!("no {key} called {name} in {list}"))
}

fn v3(v: &Value) -> [f64; 3] {
    [0, 1, 2].map(|i| v[i].as_f64().unwrap())
}

fn close3(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| (a[i] - b[i]).abs() < 1e-6)
}

fn wait_geometry(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&Value) -> bool) -> Value {
    let t = Instant::now();
    loop {
        let g = geometry(h);
        if ok(&g) {
            return g;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: {g}"
        );
        h.run_steps(2);
    }
}

fn type_point(h: &mut Harness<'static, App>, label: &str, at: [&str; 3]) {
    for (axis, v) in ["X", "Y", "Z"].iter().zip(at) {
        type_in(h, &format!("{label} {axis}"), v);
    }
}

/// Save the part, open the file as a second document and read its work geometry there.
fn geometry_reopened(h: &mut Harness<'static, App>, project: &std::path::Path) -> Value {
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": "workgeo.sforge", "overwrite": true}),
    );
    let path = project.join("workgeo.sforge");
    let opened = call(h, "document.open", json!({"path": path.to_string_lossy()}));
    let other = opened["result"]["doc"].as_str().unwrap().to_owned();
    let g = call(h, "part.work_geometry", json!({"doc": other}))["result"].clone();
    call(h, "document.close", json!({"doc": other, "discard": true}));
    g
}

/// Where the round faces of the part are: the (x, y) of the axis of each, sorted.
fn posts(h: &Harness<'static, App>) -> Vec<(f64, f64)> {
    let f =
        call(h, "model.faces", json!({"where": {"type": "cylinder"}}))["result"]["faces"].clone();
    let mut out: Vec<(f64, f64)> = f
        .as_array()
        .unwrap()
        .iter()
        .map(|x| {
            (
                x["centre"][0].as_f64().unwrap(),
                x["centre"][1].as_f64().unwrap(),
            )
        })
        .collect();
    out.sort_by(|a, b| a.partial_cmp(b).unwrap());
    out
}

fn same(found: &[(f64, f64)], want: &[(f64, f64)]) {
    assert_eq!(found.len(), want.len(), "{found:?} vs {want:?}");
    for (a, b) in found.iter().zip(want) {
        assert!(
            (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6,
            "{found:?} vs {want:?}"
        );
    }
}

fn wait_posts(h: &mut Harness<'static, App>, what: &str, want: &[(f64, f64)]) {
    let t = Instant::now();
    loop {
        let now = posts(h);
        if now.len() == want.len()
            && now
                .iter()
                .zip(want)
                .all(|(a, b)| (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6)
        {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: {now:?} wanted {want:?}"
        );
        h.run_steps(2);
    }
}

fn post(h: &mut Harness<'static, App>, x: f64, y: f64) {
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 3, "b": 10, "origin": [x, y, 0]}),
    );
    settle(h, "the post", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
}

fn painted(h: &Harness<'static, App>, name: &str) -> bool {
    let doc = &h.state().shell.docs[0];
    let Some(id) = doc.features.iter().find(|f| f.name == name).map(|f| f.id) else {
        return false;
    };
    doc.sketch3d.work_painted.iter().any(|p| p.feature == id)
}

// ------------------------------------------------------------------ planes

#[test]
fn a_plane_through_three_points_is_z_equals_ten_and_survives_every_round_trip() {
    let (mut h, project) = window();
    menu(&mut h, "Plane from 3 Points");
    type_point(&mut h, "First point", ["0", "0", "10"]);
    type_point(&mut h, "Second point", ["1", "0", "10"]);
    type_point(&mut h, "Third point", ["0", "1", "10"]);
    ok(&mut h);
    // while the window was open the plane was drawn as a preview
    let g = wait_geometry(&mut h, "the plane", |g| {
        g["planes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Work Plane")
    });
    let p = find(&g, "planes", "Work Plane");
    assert!(
        close3(v3(&p["normal"]).map(f64::abs), [0.0, 0.0, 1.0]),
        "{p}"
    );
    assert!((v3(&p["origin"])[2] - 10.0).abs() < 1e-9, "{p}");
    assert_eq!(stored(&mut h, "workplane")["kind"], json!("three_points"));
    // it is drawn in the view, and the eye in the tree turns it off and on
    h.run_steps(5);
    assert!(painted(&h, "Work Plane"));
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::Button,
            "Hide work feature Work Plane",
        )
        .rect()
        .center();
    click(&mut h, at);
    h.run_steps(5);
    assert!(!painted(&h, "Work Plane"));
    let at = h
        .get_by_role_and_label(
            egui::accesskit::Role::Button,
            "Show work feature Work Plane",
        )
        .rect()
        .center();
    click(&mut h, at);
    h.run_steps(5);
    assert!(painted(&h, "Work Plane"));

    // opened again from the tree with what it was made from, and moved up to z = 12
    reopen(&mut h, "workplane");
    assert_eq!(values(&h)["kind"], json!("three_points"));
    assert_eq!(values(&h)["p3"], json!(["0", "1", "10"]));
    type_point(&mut h, "First point", ["0", "0", "12"]);
    type_point(&mut h, "Second point", ["1", "0", "12"]);
    type_point(&mut h, "Third point", ["0", "1", "12"]);
    ok(&mut h);
    wait_geometry(&mut h, "z = 12", |g| {
        (v3(&find(g, "planes", "Work Plane")["origin"])[2] - 12.0).abs() < 1e-9
    });
    undo(&mut h);
    wait_geometry(&mut h, "undo", |g| {
        (v3(&find(g, "planes", "Work Plane")["origin"])[2] - 10.0).abs() < 1e-9
    });
    redo(&mut h);
    wait_geometry(&mut h, "redo", |g| {
        (v3(&find(g, "planes", "Work Plane")["origin"])[2] - 12.0).abs() < 1e-9
    });
    let again = geometry_reopened(&mut h, &project);
    let p = find(&again, "planes", "Work Plane");
    assert!((v3(&p["origin"])[2] - 12.0).abs() < 1e-9, "{p}");
}

#[test]
fn the_window_shows_the_plane_it_will_make_before_ok() {
    let (mut h, _) = window();
    menu(&mut h, "Plane from 3 Points");
    type_point(&mut h, "First point", ["0", "0", "5"]);
    type_point(&mut h, "Second point", ["1", "0", "5"]);
    type_point(&mut h, "Third point", ["0", "1", "5"]);
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
            && a.shell.docs[0].sketch3d.work_preview.is_some()
    });
    h.run_steps(5);
    let doc = &h.state().shell.docs[0];
    assert!(
        doc.features.iter().all(|f| f.kind != "workplane"),
        "nothing is made yet"
    );
    assert!(
        doc.sketch3d.work_painted.iter().any(|p| p.kind == "plane"),
        "the preview is drawn"
    );
    cancel(&mut h);
    h.run_steps(5);
    assert!(h.state().shell.docs[0].sketch3d.work_preview.is_none());
    assert!(h.state().shell.docs[0].sketch3d.work_painted.is_empty());
}

#[test]
fn the_angle_the_tangent_and_the_middle_plane_are_what_their_formulas_say() {
    let (mut h, _) = window();
    // XY turned 90 degrees about the Y axis stands on its edge: its normal is +x
    menu(&mut h, "Angle Plane");
    type_in(&mut h, "Angle (degrees)", "90");
    pick(&mut h, "Turn about the axis", "Y axis");
    ok(&mut h);
    let g = wait_geometry(&mut h, "the plane", |g| {
        g["planes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Work Plane")
    });
    assert!(
        close3(
            v3(&find(&g, "planes", "Work Plane")["normal"]),
            [1.0, 0.0, 0.0]
        ),
        "{g}"
    );

    // halfway between XY and a plane 10 above it is the plane z = 5
    call(
        &h,
        "feature.add_workplane",
        json!({"name": "High", "offset": 10}),
    );
    menu(&mut h, "Mid-plane");
    pick(&mut h, "Second plane", "High");
    pick(&mut h, "First plane", "XY plane");
    ok(&mut h);
    let g = wait_geometry(&mut h, "the middle plane", |g| {
        g["planes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Work Plane1")
    });
    let p = find(&g, "planes", "Work Plane1");
    assert!((v3(&p["origin"])[2] - 5.0).abs() < 1e-9, "{p}");

    // a plane touching a cylinder of radius 10 on the side towards (20, 0, 5) is x = 10
    let (mut h, _) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 30}),
    );
    settle(&mut h, "the cylinder", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    fit(&mut h);
    let side = on_screen(&h, [0.0, -10.0, 15.0]);
    click(&mut h, side);
    menu(&mut h, "Tangent Plane");
    add_face(&mut h, 0);
    type_point(&mut h, "Near this place", ["20", "0", "5"]);
    ok(&mut h);
    let g = wait_geometry(&mut h, "the tangent plane", |g| {
        g["planes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "Work Plane")
    });
    let p = find(&g, "planes", "Work Plane");
    assert!(
        close3(v3(&p["normal"]), [1.0, 0.0, 0.0]) && (v3(&p["origin"])[0] - 10.0).abs() < 1e-9,
        "{p}"
    );
}

// ------------------------------------------------------------------ axes and points

#[test]
fn an_axis_through_two_points_and_the_point_where_it_meets_a_plane() {
    let (mut h, project) = window();
    menu(&mut h, "Work Axis");
    type_point(&mut h, "From the point", ["1", "2", "3"]);
    type_point(&mut h, "To the point", ["1", "2", "13"]);
    ok(&mut h);
    let g = wait_geometry(&mut h, "the axis", |g| {
        !g["axes"].as_array().unwrap().is_empty()
    });
    let a = find(&g, "axes", "Work Axis");
    assert!(close3(v3(&a["direction"]), [0.0, 0.0, 1.0]), "{a}");
    assert!(close3(v3(&a["origin"]), [1.0, 2.0, 3.0]), "{a}");
    feature_id(&mut h, "work_axis");
    h.run_steps(5);
    assert!(painted(&h, "Work Axis"));

    // the point where that axis meets the XY plane is (1, 2, 0)
    menu(&mut h, "Work Point");
    choose(&mut h, "Make the point", "Where an axis meets a plane");
    pick(&mut h, "Axis", "Work Axis");
    choose(&mut h, "Plane", "XY plane");
    ok(&mut h);
    let g = wait_geometry(&mut h, "the point", |g| {
        !g["points"].as_array().unwrap().is_empty()
    });
    assert!(
        close3(v3(&find(&g, "points", "Work Point")["at"]), [1.0, 2.0, 0.0]),
        "{g}"
    );
    feature_id(&mut h, "work_point");
    h.run_steps(5);
    assert!(painted(&h, "Work Point"));

    // the axis is changed to point along x: the point goes where the line meets the plane at all
    // (it never does: the line is parallel to the plane), and says so
    reopen(&mut h, "work_axis");
    assert_eq!(values(&h)["mode"], json!("two_points"));
    assert_eq!(values(&h)["to"], json!(["1", "2", "13"]));
    type_point(&mut h, "To the point", ["6", "2", "3"]);
    ok(&mut h);
    wait_geometry(&mut h, "x axis", |g| {
        (v3(&find(g, "axes", "Work Axis")["direction"])[0] - 1.0).abs() < 1e-9
    });
    let rebuilt = call(&h, "part.rebuild", json!({}))["result"].to_string();
    assert!(rebuilt.contains("parallel to the plane"), "{rebuilt}");
    undo(&mut h);
    wait_geometry(&mut h, "undo", |g| {
        (v3(&find(g, "axes", "Work Axis")["direction"])[2] - 1.0).abs() < 1e-9
    });
    redo(&mut h);
    wait_geometry(&mut h, "redo", |g| {
        (v3(&find(g, "axes", "Work Axis")["direction"])[0] - 1.0).abs() < 1e-9
    });
    let again = geometry_reopened(&mut h, &project);
    assert!(
        close3(
            v3(&find(&again, "axes", "Work Axis")["direction"]),
            [1.0, 0.0, 0.0]
        ),
        "{again}"
    );
}

#[test]
fn a_point_on_the_edge_of_a_box_picked_with_the_mouse_is_where_the_formula_says() {
    let (mut h, _) = window();
    call(&h, "param.set", json!({"name": "width", "expression": 40}));
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    menu(&mut h, "Work Point");
    choose(&mut h, "Make the point", "Halfway along an edge");
    // the long edge at the front and the bottom, picked with the pointer
    let at = on_screen(&h, [20.0, 0.0, 0.0]);
    click(&mut h, at);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    ok(&mut h);
    let g = wait_geometry(&mut h, "the point", |g| {
        !g["points"].as_array().unwrap().is_empty()
    });
    assert!(
        close3(
            v3(&find(&g, "points", "Work Point")["at"]),
            [20.0, 0.0, 0.0]
        ),
        "{g}"
    );
    // the box grows to 64: the point follows the edge to its middle
    call(&h, "param.set", json!({"name": "width", "expression": 64}));
    wait_geometry(&mut h, "the new middle", |g| {
        close3(v3(&find(g, "points", "Work Point")["at"]), [32.0, 0.0, 0.0])
    });
}

// ------------------------------------------------------------------ coordinate systems

#[test]
fn a_coordinate_system_brings_planes_to_draw_on_and_survives_every_round_trip() {
    let (mut h, project) = window();
    menu(&mut h, "UCS");
    type_point(&mut h, "Origin", ["5", "5", "5"]);
    type_in(&mut h, "Direction of X X", "0");
    type_in(&mut h, "Direction of X Y", "1");
    type_in(&mut h, "Direction of Y X", "-1");
    type_in(&mut h, "Direction of Y Y", "0");
    ok(&mut h);
    let g = wait_geometry(&mut h, "the system", |g| {
        !g["coordinate_systems"].as_array().unwrap().is_empty()
    });
    let u = find(&g, "coordinate_systems", "UCS");
    // z = x cross y = (0, 1, 0) x (-1, 0, 0) = (0, 0, 1)
    assert!(
        close3(v3(&u["z"]), [0.0, 0.0, 1.0]) && close3(v3(&u["origin"]), [5.0; 3]),
        "{u}"
    );
    feature_id(&mut h, "ucs");
    h.run_steps(5);
    assert!(painted(&h, "UCS"));

    // a sketch is started on the plane "UCS XY" from the window that asks which plane
    button(&mut h, 1, "Start 2D Sketch");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "UCS XY")
        .click();
    h.run_steps(3);
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "sketch")
    });
    let s = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "sketch")
        .unwrap()
        .clone();
    assert_eq!(s.plane, Some(([5.0, 5.0, 5.0], [0.0, 0.0, 1.0])));
    // a 10 by 20 rectangle in the system's X and Y, pushed 5: u is world y, v is world -x
    call(
        &h,
        "sketch.add_polyline",
        json!({"sketch": s.id, "points": [[0, 0], [10, 0], [10, 20], [0, 20]], "closed": true}),
    );
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": s.id, "distance": 5}),
    );
    wait_bodies(&mut h, "the block", |b| {
        b.len() == 1 && near(b[0].volume, 1000.0)
    });
    let b = measure(&h, None);
    assert!(is_box(&b[0], [-15.0, 5.0, 5.0], [5.0, 15.0, 10.0]), "{b:?}");

    // opened again from the tree, undone and redone, saved and opened again
    reopen(&mut h, "ucs");
    assert_eq!(values(&h)["x_dir"], json!(["0", "1", "0"]));
    cancel(&mut h);
    undo(&mut h);
    undo(&mut h);
    h.run_steps(5);
    redo(&mut h);
    redo(&mut h);
    wait_bodies(&mut h, "redo", |b| {
        b.len() == 1 && near(b[0].volume, 1000.0)
    });
    let again = geometry_reopened(&mut h, &project);
    assert!(
        close3(v3(&find(&again, "planes", "UCS XY")["origin"]), [5.0; 3]),
        "{again}"
    );
}

// ------------------------------------------------------------------ patterns

#[test]
fn five_posts_along_a_100_mm_path_twenty_apart_stand_at_10_30_50_70_90() {
    let (mut h, project) = window();
    post(&mut h, 10.0, 20.0);
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_line",
        json!({"sketch": s, "from": [10, 20], "to": [110, 20]}),
    );
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    button(&mut h, 1, "Rectangular Pattern");
    choose(&mut h, "Pattern type", "Along a path");
    h.get_by_label("Features to copy: Cylinder").click();
    h.run_steps(3);
    type_in(&mut h, "Number of copies", "5");
    type_in(&mut h, "Distance along the path (mm)", "20");
    ok(&mut h);
    let want = [
        (10.0, 20.0),
        (30.0, 20.0),
        (50.0, 20.0),
        (70.0, 20.0),
        (90.0, 20.0),
    ];
    wait_posts(&mut h, "five posts", &want);
    let f = stored(&mut h, "pattern");
    assert_eq!(
        (f["mode"].clone(), f["path_id"].clone()),
        (json!("path"), json!(s))
    );

    // opened again, three copies instead
    reopen(&mut h, "pattern");
    assert_eq!(values(&h)["mode"], json!("path"));
    assert_eq!(values(&h)["count1"], json!("5"));
    type_in(&mut h, "Number of copies", "3");
    ok(&mut h);
    wait_posts(&mut h, "three posts", &want[..3]);
    undo(&mut h);
    wait_posts(&mut h, "undo", &want);
    redo(&mut h);
    wait_posts(&mut h, "redo", &want[..3]);
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        &h,
        "document.save",
        json!({"doc": doc, "path": "posts.sforge", "overwrite": true}),
    );
    let opened = call(
        &h,
        "document.open",
        json!({"path": project.join("posts.sforge").to_string_lossy()}),
    );
    let other = opened["result"]["doc"].as_str().unwrap().to_owned();
    let n = call(
        &h,
        "model.faces",
        json!({"doc": other, "where": {"type": "cylinder"}}),
    )["result"]["faces"]
        .as_array()
        .unwrap()
        .len();
    call(&h, "document.close", json!({"doc": other, "discard": true}));
    assert_eq!(n, 3);
}

#[test]
fn a_pattern_from_three_sketch_points_places_three_copies_at_those_points() {
    let (mut h, _) = window();
    post(&mut h, 10.0, 0.0);
    let s = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    for at in [[10, 0], [30, 5], [50, 20]] {
        call(&h, "sketch.add_point", json!({"sketch": s, "at": at}));
    }
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    button(&mut h, 1, "Rectangular Pattern");
    choose(&mut h, "Pattern type", "At the points of a sketch");
    h.get_by_label("Features to copy: Cylinder").click();
    h.run_steps(3);
    ok(&mut h);
    wait_posts(
        &mut h,
        "three posts",
        &[(10.0, 0.0), (30.0, 5.0), (50.0, 20.0)],
    );
    // with the original at the origin of the sketch every point gets a copy, shifted by the
    // point from the origin: the post at (10, 0) stays, and copies stand at (10, 0) + each point
    reopen(&mut h, "pattern");
    choose(
        &mut h,
        "Where the original is",
        "The sketch origin is where the original is",
    );
    ok(&mut h);
    wait_posts(
        &mut h,
        "four posts",
        &[(10.0, 0.0), (20.0, 0.0), (40.0, 5.0), (60.0, 20.0)],
    );
}

#[test]
fn a_count_of_floor_width_over_pitch_follows_the_parameters() {
    let (mut h, _) = window();
    call(&h, "param.set", json!({"name": "width", "expression": 100}));
    call(&h, "param.set", json!({"name": "pitch", "expression": 20}));
    post(&mut h, 0.0, 0.0);
    open_pattern(&mut h);
    type_in(
        &mut h,
        "Copies in the first direction",
        "floor(width / pitch)",
    );
    type_in(&mut h, "Distance, first direction (mm)", "pitch");
    ok(&mut h);
    let row = |n: usize, pitch: f64| -> Vec<(f64, f64)> {
        (0..n).map(|i| (pitch * i as f64, 0.0)).collect()
    };
    wait_posts(&mut h, "five posts", &row(5, 20.0));
    for (width, pitch) in [
        (130.0f64, 20.0f64),
        (119.0, 20.0),
        (120.0, 15.0),
        (30.0, 40.0),
    ] {
        call(
            &h,
            "param.set",
            json!({"name": "width", "expression": width}),
        );
        call(
            &h,
            "param.set",
            json!({"name": "pitch", "expression": pitch}),
        );
        let n = (width / pitch).floor().max(1.0) as usize;
        wait_posts(&mut h, "the posts", &row(n, pitch));
    }
}

fn open_pattern(h: &mut Harness<'static, App>) {
    button(h, 1, "Rectangular Pattern");
    h.get_by_label("Features to copy: Cylinder").click();
    h.run_steps(3);
}

#[test]
fn a_pattern_placed_in_a_coordinate_system_runs_along_its_axes() {
    let (mut h, _) = window();
    // the system's X runs along the world's y
    call(
        &h,
        "feature.add_ucs",
        json!({"name": "Jig", "origin": [0, 0, 0], "x_dir": [0, 1, 0], "y_dir": [-1, 0, 0]}),
    );
    post(&mut h, 0.0, 0.0);
    open_pattern(&mut h);
    pick(&mut h, "Placed in the coordinate system", "Jig");
    type_in(&mut h, "Distance, first direction (mm)", "20");
    ok(&mut h);
    wait_posts(
        &mut h,
        "three posts",
        &[(0.0, 0.0), (0.0, 20.0), (0.0, 40.0)],
    );
    let f = stored(&mut h, "pattern");
    assert_eq!(f["placement"], json!("Jig"));
}

#[test]
fn a_circular_pattern_round_a_work_axis_turns_about_that_line() {
    let (mut h, _) = window();
    call(
        &h,
        "feature.add_work_axis",
        json!({"name": "Spindle", "from": [50, 50, 0], "to": [50, 50, 1]}),
    );
    post(&mut h, 60.0, 50.0);
    button(&mut h, 1, "Circular Pattern");
    h.get_by_label("Features to copy: Cylinder").click();
    h.run_steps(3);
    pick(&mut h, "Or round the work axis", "Spindle");
    type_in(&mut h, "Number of copies", "4");
    ok(&mut h);
    wait_posts(
        &mut h,
        "four posts",
        &[(40.0, 50.0), (50.0, 40.0), (50.0, 60.0), (60.0, 50.0)],
    );
    reopen(&mut h, "pattern");
    assert_eq!(values(&h)["about"], json!("Spindle"));
    cancel(&mut h);
}
