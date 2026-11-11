#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The feature windows: Extrude, Revolve, Sweep, Loft, Hole, Fillet, Chamfer, Shell, Mirror,
//! patterns, Plane, Move. Each is filled in as a person fills it in; the preview is measured with
//! a volume computed here from the mesh and compared with a formula; OK is compared with the
//! command an agent would give; Cancel and Escape leave nothing.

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
use sf_viewport::Body;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-features-{}-{n}", std::process::id()));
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
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

/// The volume of the closed surface of some bodies: a third of the sum, over the triangles, of the
/// distance from the origin along the outward normal times the area.
fn mesh_volume(bodies: &[Body]) -> f64 {
    let mut v = 0.0;
    for b in bodies {
        for f in b.faces.iter().flatten() {
            let p = |i: u32| {
                let o = i as usize * 3;
                [f.positions[o], f.positions[o + 1], f.positions[o + 2]]
            };
            let n = |i: u32| {
                let o = i as usize * 3;
                [f.normals[o], f.normals[o + 1], f.normals[o + 2]]
            };
            for t in f.indices.chunks(3) {
                let (a, b2, c) = (p(t[0]), p(t[1]), p(t[2]));
                let u = [b2[0] - a[0], b2[1] - a[1], b2[2] - a[2]];
                let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let cr = [
                    u[1] * w[2] - u[2] * w[1],
                    u[2] * w[0] - u[0] * w[2],
                    u[0] * w[1] - u[1] * w[0],
                ];
                let area = 0.5 * (cr[0] * cr[0] + cr[1] * cr[1] + cr[2] * cr[2]).sqrt();
                let nn: Vec<[f64; 3]> = t.iter().map(|i| n(*i)).collect();
                let mut avg = [0.0; 3];
                for k in 0..3 {
                    avg[k] = nn.iter().map(|x| x[k]).sum::<f64>();
                }
                let len = (avg[0] * avg[0] + avg[1] * avg[1] + avg[2] * avg[2]).sqrt();
                let centroid = [
                    (a[0] + b2[0] + c[0]) / 3.0,
                    (a[1] + b2[1] + c[1]) / 3.0,
                    (a[2] + b2[2] + c[2]) / 3.0,
                ];
                let d = (centroid[0] * avg[0] + centroid[1] * avg[1] + centroid[2] * avg[2]) / len;
                v += d * area / 3.0;
            }
        }
    }
    v
}

fn preview_volume(h: &Harness<'static, App>) -> Option<f64> {
    h.state().shell.docs[0]
        .preview
        .as_ref()
        .map(|b| mesh_volume(b))
}

fn real_volume(h: &Harness<'static, App>) -> f64 {
    mesh_volume(&h.state().shell.docs[0].bodies)
}

fn sketch_with(h: &Harness<'static, App>, plane: &str, f: impl FnOnce(i64)) -> i64 {
    let id = call(h, "sketch.new", json!({"plane": plane}))["sketch"]
        .as_i64()
        .unwrap();
    f(id);
    id
}

fn open(h: &mut Harness<'static, App>, button: &str) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, button)
        .click();
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
}

/// Wait until the preview of what is in the window has come back.
fn next_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
}

fn field<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    field(h, label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    field(h, label).type_text(text);
    h.run_steps(3);
}

fn ok(h: &mut Harness<'static, App>) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn features(h: &Harness<'static, App>) -> Vec<(i64, String)> {
    h.state().shell.docs[0]
        .features
        .iter()
        .map(|f| (f.id, f.kind.clone()))
        .collect()
}

fn undo_depth(h: &Harness<'static, App>) -> usize {
    h.state().shell.live.as_ref().unwrap().undo.len()
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3 * b.abs().max(1.0)
}

#[test]
fn extrude_shows_what_it_would_make_changes_with_the_fields_and_makes_it_on_ok() {
    let mut h = window();
    let s = sketch_with(&h, "XY", |s| {
        call(
            &h,
            "sketch.add_rectangle",
            json!({"sketch": s, "corner1": [0, 0], "corner2": [40, 30]}),
        );
    });
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    let (feats, depth, modified) = (
        features(&h),
        undo_depth(&h),
        h.state().shell.docs[0].modified,
    );
    open(&mut h, "Extrude");
    // the sketch just drawn is chosen, and the part is shown as it would be
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().values["sketch_id"],
        json!(s)
    );
    next_preview(&mut h);
    let v = preview_volume(&h).expect("a preview");
    assert!(close(v, 40.0 * 30.0 * 10.0), "{v}");
    // typing a distance changes the preview
    type_in(&mut h, "Distance (mm)", "25");
    next_preview(&mut h);
    assert!(
        close(preview_volume(&h).unwrap(), 40.0 * 30.0 * 25.0),
        "{:?}",
        preview_volume(&h)
    );
    // the preview is tinted so that it is not taken for the part, and it is asked for once per change
    assert!(
        h.state().shell.docs[0]
            .preview
            .as_ref()
            .unwrap()
            .iter()
            .all(|b| b.colour == sf_gui::docs::PREVIEW_COLOUR)
    );
    let asked = h.state().shell.dialog.as_ref().unwrap().previews;
    std::thread::sleep(Duration::from_millis(250));
    h.run_steps(4);
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().previews,
        asked,
        "nothing changed, nothing asked"
    );
    // while all that happened the part was not touched: no body, no new feature, no undo step
    assert!(h.state().shell.docs[0].bodies.is_empty());
    assert_eq!(
        (
            features(&h),
            undo_depth(&h),
            h.state().shell.docs[0].modified
        ),
        (feats, depth, modified)
    );
    // OK makes it
    ok(&mut h);
    settle(&mut h, "the extrusion", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    assert!(h.state().shell.dialog.is_none() && h.state().shell.docs[0].preview.is_none());
    assert!(close(real_volume(&h), 30000.0), "{}", real_volume(&h));
    // the same as the agent's command, in another session: same volume, same feature
    let other = sf_mcp::start_session(None);
    other.call("part.new", json!({}));
    let o = other.call("sketch.new", json!({"plane": "XY"}))["result"]["sketch"].clone();
    other.call(
        "sketch.add_rectangle",
        json!({"sketch": o, "corner1": [0, 0], "corner2": [40, 30]}),
    );
    assert_eq!(
        other.call(
            "feature.add_extrude",
            json!({"sketch_id": o, "distance": 25})
        )["ok"],
        json!(true)
    );
    let theirs = other.call("feature.get", json!({"feature": 2}))["result"]["feature"].clone();
    let ours = call(
        &h,
        "feature.get",
        json!({"feature": features(&h).last().unwrap().0}),
    )["feature"]
        .clone();
    for k in [
        "type",
        "distance",
        "extent",
        "operation",
        "reversed",
        "taper",
    ] {
        assert_eq!(ours[k], theirs[k], "{k}");
    }
    // and Undo takes it back
    h.state_mut().shell.run_command("Undo");
    settle(&mut h, "undone", |a| a.shell.docs[0].bodies.is_empty());
}

#[test]
fn cancel_and_escape_leave_nothing_behind_and_a_missing_sketch_says_so() {
    let mut h = window();
    open(&mut h, "Extrude");
    // no sketch to extrude: the window says so and OK waits
    h.get_by_label("Choose: Sketch.");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.dialog.is_none());
    // with a sketch, a preview that is then cancelled is gone
    let s = sketch_with(&h, "XY", |s| {
        call(
            &h,
            "sketch.add_circle",
            json!({"sketch": s, "center": [0, 0], "radius": 10}),
        );
    });
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    let (feats, depth) = (features(&h), undo_depth(&h));
    open(&mut h, "Extrude");
    next_preview(&mut h);
    assert!(h.state().shell.docs[0].preview.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.dialog.is_none() && h.state().shell.docs[0].preview.is_none());
    assert_eq!((features(&h), undo_depth(&h)), (feats, depth));
    // a preview that comes back after the window was closed is not shown
    open(&mut h, "Extrude");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Cancel")
        .click();
    h.run_steps(3);
    std::thread::sleep(Duration::from_millis(300));
    h.run_steps(3);
    assert!(h.state().shell.docs[0].preview.is_none());
}

#[test]
fn what_the_session_finds_wrong_is_said_in_the_window_and_ok_waits() {
    let mut h = window();
    // a profile that crosses the axis it is turned about
    let s = sketch_with(&h, "XY", |s| {
        call(
            &h,
            "sketch.add_rectangle",
            json!({"sketch": s, "corner1": [-10, -5], "corner2": [10, 5]}),
        );
    });
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    open(&mut h, "Revolve");
    next_preview(&mut h);
    let e = h
        .state()
        .shell
        .dialog
        .as_ref()
        .unwrap()
        .error
        .clone()
        .expect("an error");
    assert!(!e.is_empty());
    h.get_by_label(&e);
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    assert!(h.state().shell.docs[0].preview.is_none());
}

#[test]
fn revolve_sweep_and_loft_make_the_shapes_their_formulas_say() {
    // revolve: a rectangle 15 long, 10 to 20 from the axis, turned about the axis
    let mut h = window();
    let s = sketch_with(&h, "XY", |s| {
        call(
            &h,
            "sketch.add_rectangle",
            json!({"sketch": s, "corner1": [0, 10], "corner2": [15, 20]}),
        );
    });
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    open(&mut h, "Revolve");
    next_preview(&mut h);
    let want = std::f64::consts::PI * (20.0f64.powi(2) - 10.0f64.powi(2)) * 15.0;
    assert!(
        close(preview_volume(&h).unwrap(), want),
        "{:?} {want}",
        preview_volume(&h)
    );
    ok(&mut h);
    settle(&mut h, "the ring", |a| !a.shell.docs[0].bodies.is_empty());
    assert!(close(real_volume(&h), want));

    // sweep: a circle of radius 5 along a line 30 long
    let mut h = window();
    let profile = sketch_with(&h, "XY", |s| {
        call(
            &h,
            "sketch.add_circle",
            json!({"sketch": s, "center": [0, 0], "radius": 5}),
        );
    });
    let path = sketch_with(&h, "XZ", |s| {
        call(
            &h,
            "sketch.add_line",
            json!({"sketch": s, "from": [0, 0], "to": [0, 30]}),
        );
    });
    settle(&mut h, "the sketches", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == path)
    });
    h.run_steps(3);
    open(&mut h, "Sweep");
    let d = h.state().shell.dialog.as_ref().unwrap();
    assert_eq!(
        (d.values["sketch_id"].clone(), d.values["path_id"].clone()),
        (json!(profile), json!(path)),
        "the profile is the first sketch with a closed region and the path the first open one"
    );
    h.state_mut()
        .shell
        .dialog
        .as_mut()
        .unwrap()
        .values
        .insert("sketch_id".into(), json!(profile));
    h.state_mut()
        .shell
        .dialog
        .as_mut()
        .unwrap()
        .values
        .insert("path_id".into(), json!(path));
    next_preview(&mut h);
    next_preview(&mut h);
    let want = std::f64::consts::PI * 25.0 * 30.0;
    assert!(
        close(preview_volume(&h).unwrap(), want),
        "{:?} {want}",
        preview_volume(&h)
    );
    ok(&mut h);
    settle(&mut h, "the pipe", |a| !a.shell.docs[0].bodies.is_empty());
    assert!(close(real_volume(&h), want));

    // loft: a square of 20 and a square of 10, 20 apart
    let mut h = window();
    call(
        &h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 20}),
    );
    let a = sketch_with(&h, "XY", |s| {
        call(
            &h,
            "sketch.add_rectangle",
            json!({"sketch": s, "corner1": [0, 0], "corner2": [20, 20]}),
        );
    });
    let wp = call(&h, "feature.get", json!({"feature": "Work Plane"}))["feature"]["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let b = sketch_with(&h, &wp, |s| {
        call(
            &h,
            "sketch.add_rectangle",
            json!({"sketch": s, "corner1": [5, 5], "corner2": [15, 15]}),
        );
    });
    settle(&mut h, "the sketches", |x| {
        x.shell.docs[0].features.iter().any(|f| f.id == b)
    });
    h.run_steps(3);
    open(&mut h, "Loft");
    let sections = h.state().shell.dialog.as_ref().unwrap().values["sections"].clone();
    assert_eq!(sections, json!([a, b]));
    next_preview(&mut h);
    let want = 20.0 / 3.0 * (400.0 + 100.0 + 200.0);
    assert!(
        close(preview_volume(&h).unwrap_or(0.0), want),
        "{:?} {want}",
        preview_volume(&h)
    );
    ok(&mut h);
    settle(&mut h, "the loft", |x| !x.shell.docs[0].bodies.is_empty());
    assert!(close(real_volume(&h), want));
}

/// A part with the 40 x 30 x 20 box standing on the origin.
fn boxed() -> Harness<'static, App> {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    h
}

/// Select the edge of the box that runs along x at y = z = 0.
fn select_edge(h: &mut Harness<'static, App>) {
    let (body, k) = {
        let b = &h.state().shell.docs[0].bodies[0];
        let k = b
            .edges
            .iter()
            .position(|l| {
                let (a, z) = (l.first().unwrap(), l.last().unwrap());
                a[1].abs() < 1e-9
                    && a[2].abs() < 1e-9
                    && z[1].abs() < 1e-9
                    && z[2].abs() < 1e-9
                    && (a[0] - z[0]).abs() > 39.0
            })
            .expect("the edge along x");
        (b.id, k as u32)
    };
    h.state_mut().shell.docs[0].selected = Some((body, Some(sf_viewport::Element::Edge(k))));
    h.run_steps(2);
}

fn select_face_at_top(h: &mut Harness<'static, App>) {
    let (body, k) = {
        let b = &h.state().shell.docs[0].bodies[0];
        let k = b
            .faces
            .iter()
            .position(|f| {
                f.as_ref()
                    .is_some_and(|m| m.positions.chunks(3).all(|p| (p[2] - 20.0).abs() < 1e-9))
            })
            .expect("the top");
        (b.id, k as u32)
    };
    h.state_mut().shell.docs[0].selected = Some((body, Some(sf_viewport::Element::Face(k))));
    h.run_steps(2);
}

#[test]
fn fillet_and_chamfer_take_the_selected_edge_and_cut_what_their_formulas_say() {
    let box_v = 24000.0;
    let mut h = boxed();
    open(&mut h, "Fillet");
    // nothing chosen yet: it says so, and "add" is grey
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
            .accesskit_node()
            .is_disabled()
    );
    select_edge(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    type_in(&mut h, "Radius (mm)", "3");
    next_preview(&mut h);
    let want = box_v - (1.0 - std::f64::consts::FRAC_PI_4) * 9.0 * 40.0;
    assert!(
        close(preview_volume(&h).unwrap(), want),
        "{:?} {want}",
        preview_volume(&h)
    );
    assert!(close(real_volume(&h), box_v), "the part is not touched");
    ok(&mut h);
    settle(&mut h, "the fillet", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "fillet")
    });
    settle(&mut h, "rebuilt", |a| {
        close(mesh_volume(&a.shell.docs[0].bodies), want)
    });
    // the agent's command gives the same part
    let other = sf_mcp::start_session(None);
    other.call("part.new", json!({}));
    other.call(
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    assert_eq!(
        other.call(
            "feature.add_fillet",
            json!({"radius": 3, "edges": [{"near": [20, 0, 0]}]})
        )["ok"],
        json!(true)
    );
    let v = other.call("part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap();
    assert!(close(v, want), "{v}");

    let mut h = boxed();
    open(&mut h, "Chamfer");
    select_edge(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    type_in(&mut h, "Distance (mm)", "2");
    next_preview(&mut h);
    let want = box_v - 0.5 * 4.0 * 40.0;
    assert!(
        close(preview_volume(&h).unwrap(), want),
        "{:?}",
        preview_volume(&h)
    );
    // every edge instead of the one: the list goes, the whole box is chamfered
    h.get_by_label("Every edge").click();
    h.run_steps(3);
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
            .is_none()
    );
    next_preview(&mut h);
    assert!(preview_volume(&h).unwrap() < want - 100.0);
}

#[test]
fn shell_hollows_a_box_open_at_the_selected_face() {
    let mut h = boxed();
    open(&mut h, "Shell");
    select_face_at_top(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected face")
        .click();
    h.run_steps(3);
    next_preview(&mut h);
    next_preview(&mut h);
    // walls 2 thick all round and under, open at the top: what is left is the box less 36 x 26 x 18
    let want = 24000.0 - 36.0 * 26.0 * 18.0;
    assert!(
        close(preview_volume(&h).unwrap(), want),
        "{:?} {want}",
        preview_volume(&h)
    );
    ok(&mut h);
    settle(&mut h, "the shell", |a| {
        close(mesh_volume(&a.shell.docs[0].bodies), want)
    });
}

#[test]
fn hole_drills_at_the_circles_of_a_sketch() {
    let mut h = boxed();
    let s = sketch_with(&h, "XY", |s| {
        call(
            &h,
            "sketch.add_circle",
            json!({"sketch": s, "center": [20, 15], "radius": 2}),
        );
    });
    settle(&mut h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s)
    });
    h.run_steps(3);
    open(&mut h, "Hole");
    type_in(&mut h, "Diameter (mm)", "6");
    next_preview(&mut h);
    let want = 24000.0 - std::f64::consts::PI * 9.0 * 20.0;
    assert!(
        close(preview_volume(&h).unwrap(), want),
        "{:?} {want}",
        preview_volume(&h)
    );
    // not through: the depth is asked for, and the hole is that deep
    h.get_by_label("Through the whole part").click();
    h.run_steps(3);
    type_in(&mut h, "Depth (mm)", "8");
    next_preview(&mut h);
    let want = 24000.0 - std::f64::consts::PI * 9.0 * 8.0;
    assert!(
        close(preview_volume(&h).unwrap(), want),
        "{:?} {want}",
        preview_volume(&h)
    );
    ok(&mut h);
    settle(&mut h, "the hole", |a| {
        close(mesh_volume(&a.shell.docs[0].bodies), want)
    });
}

#[test]
fn mirror_patterns_plane_and_move() {
    // mirror the box in the XY plane: a box twice as tall
    let mut h = boxed();
    open(&mut h, "Mirror");
    next_preview(&mut h);
    assert!(
        close(preview_volume(&h).unwrap(), 48000.0),
        "{:?}",
        preview_volume(&h)
    );
    ok(&mut h);
    settle(&mut h, "mirrored", |a| {
        close(mesh_volume(&a.shell.docs[0].bodies), 48000.0)
    });

    // a row of three boxes 50 apart (the box is 40 long): three times the volume
    let mut h = boxed();
    open(&mut h, "Rectangular Pattern");
    // nothing to copy chosen yet
    h.get_by_label("Choose: Features to copy.");
    h.get_by_label("Features to copy: Box").click();
    h.run_steps(3);
    type_in(&mut h, "Distance, first direction (mm)", "50");
    next_preview(&mut h);
    assert!(
        close(preview_volume(&h).unwrap(), 72000.0),
        "{:?}",
        preview_volume(&h)
    );
    ok(&mut h);
    settle(&mut h, "the row", |a| {
        close(mesh_volume(&a.shell.docs[0].bodies), 72000.0)
    });

    // three posts round the Z axis
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 5, "b": 10, "origin": [30, 0, 0]}),
    );
    settle(&mut h, "the post", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    open(&mut h, "Circular Pattern");
    h.get_by_label(&format!(
        "Features to copy: {}",
        h.state().shell.docs[0].features[0].name
    ))
    .click();
    h.run_steps(3);
    type_in(&mut h, "Number of copies", "3");
    next_preview(&mut h);
    let want = 3.0 * std::f64::consts::PI * 25.0 * 10.0;
    // (a round post is drawn with flat facets, so the volume of the picture is a little under)
    let seen = preview_volume(&h).unwrap();
    assert!(seen < want && seen > want * 0.85, "{seen} {want}");
    ok(&mut h);
    settle(&mut h, "the ring of posts", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "pattern")
    });
    let exact = call(&h, "part.measure", json!({}))["bodies"][0]["volume"]
        .as_f64()
        .unwrap();
    assert!(close(exact, want), "{exact} {want}");

    // a plane 15 above the XY plane, tilted not at all
    let mut h = boxed();
    open(&mut h, "Plane");
    type_in(&mut h, "Distance (mm)", "15");
    next_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the plane", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.kind == "workplane")
    });
    let f = call(&h, "feature.get", json!({"feature": "Work Plane"}))["feature"].clone();
    assert_eq!(
        (f["offset"].clone(), f["base"].clone()),
        (json!("15"), json!("XY"))
    );

    // move the box 5 along x
    let mut h = boxed();
    open(&mut h, "Move Body");
    type_in(&mut h, "Shift in X (mm)", "5");
    next_preview(&mut h);
    let moved = h.state().shell.docs[0].preview.as_ref().unwrap();
    let (lo, _) = sf_viewport::bounds_of(moved).unwrap();
    assert!((lo[0] - 5.0).abs() < 1e-6, "{lo:?}");
    assert!(close(preview_volume(&h).unwrap(), 24000.0));
    ok(&mut h);
    settle(&mut h, "moved", |a| {
        a.shell.docs[0]
            .bounds
            .is_some_and(|(lo, _)| (lo[0] - 5.0).abs() < 1e-6)
    });
}

#[test]
fn a_feature_is_changed_from_its_window_and_what_is_left_alone_stays() {
    let mut h = boxed();
    // a fillet on the edge along x
    open(&mut h, "Fillet");
    select_edge(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add selected edge")
        .click();
    h.run_steps(3);
    type_in(&mut h, "Radius (mm)", "3");
    next_preview(&mut h);
    ok(&mut h);
    settle(&mut h, "the fillet", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "fillet")
    });
    let fillet = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "fillet")
        .unwrap()
        .id;
    let want3 = 24000.0 - (1.0 - std::f64::consts::FRAC_PI_4) * 9.0 * 40.0;
    settle(&mut h, "rebuilt", |a| {
        close(mesh_volume(&a.shell.docs[0].bodies), want3)
    });
    // change it: its window has the radius it has, and says the edge stays as it is
    h.state_mut().shell.feature_edit_request(fillet);
    settle(&mut h, "its window", |a| a.shell.dialog.is_some());
    h.run_steps(3);
    assert_eq!(field(&h, "Radius (mm)").value().as_deref(), Some("3"));
    h.get_by_label("As it is now. Add one to choose again.");
    type_in(&mut h, "Radius (mm)", "5");
    next_preview(&mut h);
    let want5 = 24000.0 - (1.0 - std::f64::consts::FRAC_PI_4) * 25.0 * 40.0;
    assert!(
        close(preview_volume(&h).unwrap(), want5),
        "{:?} {want5}",
        preview_volume(&h)
    );
    // the real part is still the one with the radius 3 until OK
    assert!(close(real_volume(&h), want3));
    let depth = undo_depth(&h);
    ok(&mut h);
    settle(&mut h, "radius 5", |a| {
        close(mesh_volume(&a.shell.docs[0].bodies), want5)
    });
    assert_eq!(undo_depth(&h), depth + 1, "one step");
    // the same fillet has the same edge still
    let f = call(&h, "feature.get", json!({"feature": fillet}))["feature"].clone();
    assert_eq!(f["radius"], json!("5"));
    assert_eq!(f["refs"].as_array().map(Vec::len), Some(1));
}

#[test]
fn a_double_click_on_a_feature_in_the_tree_opens_its_window() {
    let mut h = boxed();
    let s = sketch_with(&h, "XY", |s| {
        call(
            &h,
            "sketch.add_rectangle",
            json!({"sketch": s, "corner1": [0, 0], "corner2": [10, 10]}),
        );
    });
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": s, "distance": 7, "operation": "new"}),
    );
    settle(&mut h, "the extrusion", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "extrude")
    });
    h.run_steps(3);
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "extrude")
        .unwrap()
        .name
        .clone();
    let row = h
        .get_all_by_label_contains(&name)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .expect("the row of the extrusion");
    let at = row.rect().center();
    // two clicks, one frame each (a frame is a twentieth of a second here: a double click is two
    // within three tenths)
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        h.drag_at(at);
        h.drop_at(at);
        h.step();
    }
    h.run_steps(2);
    settle(&mut h, "its window", |a| a.shell.dialog.is_some());
    h.run_steps(3);
    assert_eq!(field(&h, "Distance (mm)").value().as_deref(), Some("7"));
}

/// Double-click the row with this name in the tree.
fn open_row(h: &mut Harness<'static, App>, name: &str) {
    let row = h
        .get_all_by_label_contains(name)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .expect("the row in the tree");
    let at = row.rect().center();
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        h.drag_at(at);
        h.drop_at(at);
        h.step();
    }
    h.run_steps(2);
    settle(h, "its window", |a| a.shell.dialog.is_some());
    h.run_steps(3);
}

#[test]
fn the_sizes_of_a_box_are_changed_in_its_window_with_the_mouse() {
    let mut h = boxed();
    assert!((mesh_volume(&h.state().shell.docs[0].bodies) - 40.0 * 30.0 * 20.0).abs() < 1e-6);
    open_row(&mut h, "Box");
    // the window shows the box as it was made, with the words of a box
    assert_eq!(field(&h, "Length X (mm)").value().as_deref(), Some("40"));
    assert_eq!(field(&h, "Width Y (mm)").value().as_deref(), Some("30"));
    assert_eq!(field(&h, "Height Z (mm)").value().as_deref(), Some("20"));
    type_in(&mut h, "Length X (mm)", "55");
    ok(&mut h);
    settle(&mut h, "the longer box", |a| {
        (mesh_volume(&a.shell.docs[0].bodies) - 55.0 * 30.0 * 20.0).abs() < 1e-3
    });
    // the status line says it was changed, not renamed
    assert_eq!(h.state().shell.status, "Feature changed");
    // one box still, not a second one: the feature was changed, not added
    assert_eq!(
        features(&h).iter().filter(|f| f.1 == "primitive").count(),
        1
    );
}

#[test]
fn a_cylinder_is_edited_with_the_words_of_a_cylinder() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 10, "b": 30}),
    );
    settle(&mut h, "the cylinder", |a| {
        !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    open_row(&mut h, "Cylinder");
    assert_eq!(field(&h, "Radius (mm)").value().as_deref(), Some("10"));
    assert_eq!(field(&h, "Height (mm)").value().as_deref(), Some("30"));
    // a box's words are not there
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::TextInput, "Length X (mm)")
            .is_none()
    );
    type_in(&mut h, "Radius (mm)", "20");
    ok(&mut h);
    // the volume of a cylinder: pi r^2 h, the mesh a little under it
    settle(&mut h, "the wider cylinder", |a| {
        let v = mesh_volume(&a.shell.docs[0].bodies);
        let want = std::f64::consts::PI * 400.0 * 30.0;
        v > want * 0.98 && v <= want * 1.0001
    });
}

#[test]
fn a_new_box_is_drawn_in_its_own_colour_with_no_preview_and_nothing_selected() {
    // The amber of a first body is the first colour of the palette, not the orange of a preview
    // and not a selection: once the command has finished nothing is highlighted.
    let h = boxed();
    let d = &h.state().shell.docs[0];
    assert!(d.preview.is_none(), "no preview is left behind");
    assert!(d.selected_set().is_empty(), "nothing is selected");
    assert_eq!(d.bodies[0].colour, sf_gui::docs::PALETTE[0]);
    assert_ne!(d.bodies[0].colour, sf_gui::docs::PREVIEW_COLOUR);
    assert!(d.hovered.is_none(), "nothing is hovered");
}
