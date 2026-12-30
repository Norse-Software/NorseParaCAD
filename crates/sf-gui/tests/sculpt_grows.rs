#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The window's own skin of a sculpt when a feature that adds faces is joined to the body (a
//! cylinder on the plate): the triangles the window draws stay as short as the skin was made,
//! and what was sculpted is where it was. (BUG-01, seen from the window.)

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn plate() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-skgrow-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Plate.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        true,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| {
        a.shell.docs[0].id.is_some() && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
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

fn longest_edge(h: &Harness<'static, App>) -> f64 {
    let s = &h.state().shell.docs[0].sculpts[0];
    s.triangles
        .iter()
        .flat_map(|t| (0..3).map(|k| (t[k], t[(k + 1) % 3])))
        .map(|(a, b)| {
            let (a, b) = (s.positions[a as usize], s.positions[b as usize]);
            (0..3)
                .map(|i| f64::from(a[i] - b[i]).powi(2))
                .sum::<f64>()
                .sqrt()
        })
        .fold(0.0, f64::max)
}

#[test]
fn a_cylinder_joined_to_a_sculpted_plate_does_not_pull_the_skin_across_the_body() {
    let mut h = plate();
    // a skin of cells 2.5 mm along the 60 mm plate
    call(
        &h,
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 24}),
    );
    call(&h, "sculpt.layer_add", json!({"name": "dents"}));
    call(
        &h,
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [10, 10, 30], "radius": 6, "depth": 2}),
    );
    settle(&mut h, "the skin", |a| !a.shell.docs[0].sculpts.is_empty());
    h.run_steps(3);
    let edge = 60.0 / 24.0;
    let before = longest_edge(&h);
    assert!(before < 2.0 * edge, "{before}");
    // a cylinder standing on the plate, joined to it
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "cylinder", "a": 8, "b": 25, "origin": [40, 20, 30]}),
    );
    // the window shows the skin of the joined body: it reaches up the cylinder
    settle(&mut h, "the joined body", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.positions.iter().any(|p| p[2] > 50.0))
    });
    h.run_steps(5);
    let after = longest_edge(&h);
    assert!(
        after < 2.0 * edge,
        "the skin has an edge of {after} (bound {})",
        2.0 * edge
    );
    let s = &h.state().shell.docs[0].sculpts[0];
    assert!(s.error.is_none(), "{:?}", s.error);
    // the skin reaches up the cylinder: it is the skin of the joined body
    let top = s.positions.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
    assert!(top > 54.0, "{top}");
}

/// BUG-07, seen from the window: a box extruded on top of the sculpted plate with what the
/// Extrude dialog sends by default (its default operation joins) gets the skin over the whole
/// joined body, and the plate's own sculpt stays where it was.
#[test]
fn an_extrude_from_the_dialog_defaults_on_top_of_a_sculpted_plate_is_covered_by_the_skin() {
    let spec = sf_gui::featuredlg::spec_of_type("extrude").expect("the Extrude dialog");
    assert_eq!(
        sf_gui::featuredlg::initial(spec)["operation"],
        json!("join"),
        "the Extrude dialog starts on Add to the part"
    );
    let mut h = plate();
    call(
        &h,
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 24}),
    );
    call(&h, "sculpt.layer_add", json!({"name": "dents"}));
    call(
        &h,
        "sculpt.stroke",
        json!({"layer": "dents", "at_point": [10, 10, 30], "radius": 6, "depth": 2}),
    );
    settle(&mut h, "the skin", |a| !a.shell.docs[0].sculpts.is_empty());
    h.run_steps(3);
    let side_before: Vec<[f32; 3]> = h.state().shell.docs[0].sculpts[0]
        .positions
        .iter()
        .copied()
        .filter(|p| p[0] < 1.0)
        .collect();
    assert!(!side_before.is_empty());
    let sk = call(&h, "sketch.new", json!({"face": {"near": [10, 10, 30]}}))["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [5, 5], "corner2": [25, 25]}),
    );
    let e = call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 25}),
    );
    assert_eq!(e["built"], json!(true), "{e}");
    settle(&mut h, "the stacked body", |a| {
        a.shell.docs[0]
            .sculpts
            .first()
            .is_some_and(|s| s.positions.iter().any(|p| p[2] > 54.0))
    });
    h.run_steps(5);
    let s = &h.state().shell.docs[0].sculpts[0];
    assert!(s.error.is_none(), "{:?}", s.error);
    assert!(longest_edge(&h) < 2.0 * 60.0 / 24.0);
}

/// BUG-12, seen from the window: a wing made as a new body that pokes into the sculpted plate is
/// under the same skin, and the window draws the wing's own faces and edges no more (they would
/// show inside the skin and through it).
#[test]
fn a_wing_poking_into_the_sculpted_plate_is_drawn_only_as_the_common_skin() {
    let mut h = plate();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 10, "c": 6, "origin": [50, 15, 12], "operation": "new"}),
    );
    settle(&mut h, "the wing", |a| a.shell.docs[0].bodies.len() == 2);
    let r = call(
        &h,
        "sculpt.create",
        json!({"name": "skin", "frame": {"kind": "body"}, "resolution": 24}),
    );
    assert_eq!(r["covers"].as_array().map(Vec::len), Some(2), "{r}");
    settle(&mut h, "the skin", |a| !a.shell.docs[0].sculpts.is_empty());
    h.run_steps(5);
    let d = &h.state().shell.docs[0];
    assert_eq!(d.sculpts[0].covers.len(), 2);
    let names: Vec<&str> = d.bodies.iter().map(|b| b.name.as_str()).collect();
    assert_eq!(d.bodies.len(), 2, "both bodies stay in the list: {names:?}");
    // the one the skin hangs on is the skin (one mesh), the other draws nothing
    let skin = d.sculpts[0].body.clone().unwrap();
    for b in &d.bodies {
        if b.name == skin {
            assert_eq!(b.faces.len(), 1, "the skin");
        } else {
            assert!(
                b.faces.is_empty() && b.edges.is_empty(),
                "{} is drawn",
                b.name
            );
        }
    }
    // the skin reaches out to the tip of the wing
    let right = d.sculpts[0]
        .positions
        .iter()
        .map(|p| p[0])
        .fold(f32::MIN, f32::max);
    assert!((right - 90.0).abs() < 1e-3, "{right}");
}
