#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Measure tool used with the mouse: *Add up* and a loop of edges, a set of faces, the angle
//! unit chosen in the window, and *Copy all*. The expected numbers come from the box 10 x 20 x 30.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_core::units::{AngleUnit, LengthUnit};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::measureui::{self, Target};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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

fn boxed() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-measure-loop-{}-{n}", std::process::id()));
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
    let r = call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the box", |a| a.shell.docs[0].bounds.is_some());
    h.state_mut().shell.run_command("Fit");
    h.run_steps(10);
    h
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> Option<egui::Pos2> {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam.project(p, f64::from(rect.width()), f64::from(rect.height()))?;
    Some(egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32))
}

/// What a click at `at` takes.
fn takes(h: &Harness<'static, App>, at: egui::Pos2) -> Option<measureui::Pick> {
    let rect = h.state().shell.viewport_rects[&0];
    measureui::pick_at(
        &h.state().shell.docs[0],
        f64::from(at.x - rect.min.x),
        f64::from(at.y - rect.min.y),
        f64::from(rect.width()),
        f64::from(rect.height()),
    )
}

/// The middles of the edges of the box that a click takes as that edge (clear of the window at
/// the right): the place on screen, the axis it runs along and the edge's number.
fn clickable_edges(h: &Harness<'static, App>) -> Vec<(egui::Pos2, usize, u32)> {
    let rect = h.state().shell.viewport_rects[&0];
    let size = [10.0, 20.0, 30.0];
    let mut out: Vec<(egui::Pos2, usize, u32)> = Vec::new();
    for axis in 0..3 {
        for (a, b) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let mut p = [0.0; 3];
            p[axis] = size[axis] / 2.0;
            p[u] = a * size[u];
            p[v] = b * size[v];
            let Some(at) = on_screen(h, p) else { continue };
            if at.x > rect.max.x - 360.0 {
                continue;
            }
            if let Some(pick) = takes(h, at)
                && pick.target == Target::Edge
                && let Some(k) = pick.index
                && !out.iter().any(|(_, _, j)| *j == k)
            {
                out.push((at, axis, k));
            }
        }
    }
    out
}

fn labels(h: &Harness<'static, App>) -> Vec<String> {
    h.query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect()
}

#[test]
fn edges_clicked_with_add_up_on_give_their_total_length_and_a_set_of_faces_their_total_area() {
    let mut h = boxed();
    h.state_mut().shell.run_command("Measure");
    h.run_steps(3);
    // without Add up a third click starts again; with it the picks pile up
    h.get_by_role_and_label(Role::CheckBox, "Add up").click();
    h.run_steps(3);
    assert!(h.state().shell.docs[0].measured.sum);
    let edges = clickable_edges(&h);
    assert!(edges.len() >= 3, "{edges:?}");
    let size = [10.0, 20.0, 30.0];
    let mut expected = 0.0;
    for (at, axis, _) in edges.iter().take(4) {
        click(&mut h, *at);
        expected += size[*axis];
    }
    let n = edges.len().min(4);
    settle(&mut h, "the total length", |a| {
        a.shell.docs[0]
            .measured
            .rows
            .iter()
            .any(|r| r.key == "total_length")
    });
    h.run_steps(3);
    let m = h.state().shell.docs[0].measured.clone();
    assert_eq!(m.picks.len(), n);
    let total = m.rows.iter().find(|r| r.key == "total_length").unwrap();
    assert!(
        (total.value - expected).abs() < 1e-9,
        "{} {expected}",
        total.value
    );
    // the window says so, in the document's unit, and the label in the view leads with it
    let want = sf_core::units::length(expected, LengthUnit::Mm);
    let seen = labels(&h);
    assert!(seen.iter().any(|l| l == &want), "{want} in {seen:?}");
    assert!(seen.iter().any(|l| l == "Together"), "{seen:?}");
    assert!(
        seen.iter().any(|l| l.starts_with("Pick 3: Edge")),
        "{seen:?}"
    );
    let d = &h.state().shell.docs[0];
    assert_eq!(
        measureui::headline_text_in(&d.measured, d.system()).unwrap(),
        format!("Total length {want}")
    );
    // Copy all puts every value on the clipboard (one per line)
    h.get_by_role_and_label(Role::Button, "Copy all").click();
    h.run_steps(3);
    assert_eq!(h.state().shell.status, "Copied all values");
    let all = measureui::copy_all_text(
        &h.state().shell.docs[0].measured,
        h.state().shell.docs[0].system(),
    );
    assert!(all.contains(&format!("Total length: {want}")), "{all}");
    assert!(all.starts_with("Pick 1: Edge "), "{all}");
    // Clear keeps Add up on
    h.get_by_role_and_label(Role::Button, "Clear").click();
    h.run_steps(2);
    assert!(h.state().shell.docs[0].measured.picks.is_empty());
    assert!(h.state().shell.docs[0].measured.sum);
    // faces: the middle of the visible faces of the box
    let rect = h.state().shell.viewport_rects[&0];
    let mut faces: Vec<(egui::Pos2, f64, u32)> = Vec::new();
    for (axis, at) in [
        (2usize, 30.0),
        (1, 0.0),
        (0, 10.0),
        (1, 20.0),
        (0, 0.0),
        (2, 0.0),
    ] {
        let mut p = [5.0, 10.0, 15.0];
        p[axis] = at;
        let area = size.iter().product::<f64>() / size[axis];
        let Some(s) = on_screen(&h, p) else { continue };
        if s.x > rect.max.x - 360.0 {
            continue;
        }
        if let Some(pick) = takes(&h, s)
            && pick.target == Target::Face
            && let Some(k) = pick.index
            && !faces.iter().any(|(_, _, j)| *j == k)
        {
            faces.push((s, area, k));
        }
    }
    assert!(faces.len() >= 2, "{faces:?}");
    let mut area = 0.0;
    for (s, a, _) in &faces {
        click(&mut h, *s);
        area += a;
    }
    settle(&mut h, "the total area", |a| {
        a.shell.docs[0]
            .measured
            .rows
            .iter()
            .any(|r| r.key == "total_area")
    });
    let got = h.state().shell.docs[0]
        .measured
        .rows
        .iter()
        .find(|r| r.key == "total_area")
        .unwrap()
        .value;
    assert!((got - area).abs() < 1e-9, "{got} against {area}");
}

#[test]
fn the_angle_unit_chosen_in_the_window_is_the_one_the_angle_is_written_in() {
    let mut h = boxed();
    h.state_mut().shell.run_command("Measure");
    h.run_steps(3);
    let edges = clickable_edges(&h);
    // two edges along different axes: 90 degrees between them
    let a = edges[0];
    let b = *edges
        .iter()
        .find(|e| e.1 != a.1)
        .expect("an edge along another axis");
    click(&mut h, a.0);
    click(&mut h, b.0);
    settle(&mut h, "the angle", |s| {
        s.shell.docs[0]
            .measured
            .rows
            .iter()
            .any(|r| r.key == "angle")
    });
    h.run_steps(3);
    assert!(labels(&h).iter().any(|l| l == "90.00°"), "{:?}", labels(&h));
    h.get_by_role_and_label(Role::ComboBox, "Angles").click();
    h.run_steps(2);
    h.get_by_label("Radians").click();
    settle(&mut h, "radians", |s| {
        s.shell.docs[0].angle == AngleUnit::Radian
    });
    h.run_steps(3);
    let seen = labels(&h);
    assert!(seen.iter().any(|l| l == "1.5708 rad"), "{seen:?}");
    // the length unit stayed, and the document keeps both in its text
    assert_eq!(h.state().shell.docs[0].units, LengthUnit::Mm);
    let id = h.state().shell.docs[0].id.clone().unwrap();
    let info = call(&h, "document.info", json!({"doc": id}));
    assert_eq!(info["result"]["units"], json!("mm,rad"), "{info}");
    // and a length unit chosen after it keeps the angle
    h.get_by_role_and_label(Role::ComboBox, "Units").click();
    h.run_steps(2);
    h.get_by_label("Feet").click();
    settle(&mut h, "feet", |s| {
        s.shell.docs[0].units == LengthUnit::Foot
    });
    assert_eq!(h.state().shell.docs[0].angle, AngleUnit::Radian);
}
