#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Measure tool in the window: what a click takes (corner, edge, face), the values written in
//! the document's unit (mm or inch, with the unit in the text), the Measure window with a copy
//! button on each value, and the label in the view in inches.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_core::units::LengthUnit;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::measureui::{
    self, Measured, Pick, Quantity, Row, Target, headline_text, local_rows, value_text,
};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn row(key: &str, label: &str, quantity: Quantity, value: f64, of: Option<usize>) -> Row {
    Row {
        key: key.into(),
        label: label.into(),
        quantity,
        value,
        of,
    }
}

#[test]
fn values_are_written_in_the_unit_of_the_document_with_the_unit_shown() {
    let len = row("length", "Length", Quantity::Length, 25.4, Some(0));
    assert_eq!(value_text(&len, LengthUnit::Mm), "25.400 mm");
    assert_eq!(value_text(&len, LengthUnit::Inch), "1.0000 in");
    let area = row("area", "Area", Quantity::Area, 600.0, Some(0));
    assert_eq!(value_text(&area, LengthUnit::Mm), "600.000 mm²");
    assert_eq!(value_text(&area, LengthUnit::Inch), "0.9300 in²");
    // an angle is in degrees whatever the length unit
    let angle = row("angle", "Angle", Quantity::Angle, 90.0, None);
    assert_eq!(value_text(&angle, LengthUnit::Inch), "90.00°");
    assert_eq!(value_text(&angle, LengthUnit::Mm), "90.00°");
}

#[test]
fn two_corners_give_their_distance_here_and_the_headline_follows_the_unit() {
    let pick = |p: [f64; 3]| Pick {
        body: 0,
        name: "Box".into(),
        target: Target::Vertex,
        index: None,
        point: p,
    };
    let picks = vec![pick([0.0; 3]), pick([10.0, 20.0, 30.0])];
    let rows = local_rows(&picks);
    let get = |k: &str| rows.iter().find(|r| r.key == k && r.of.is_none()).unwrap();
    assert!((get("distance").value - 1400f64.sqrt()).abs() < 1e-12);
    assert!((get("dz").value - 30.0).abs() < 1e-12);
    let m = Measured {
        picks,
        rows,
        ..Measured::default()
    };
    assert_eq!(
        headline_text(&m, LengthUnit::Mm).unwrap(),
        "Distance 37.417 mm"
    );
    assert_eq!(
        headline_text(&m, LengthUnit::Inch).unwrap(),
        "Distance 1.4731 in"
    );
    // one corner alone has no headline (its place is not a measurement)
    let one = Measured {
        rows: local_rows(&m.picks[..1]),
        picks: m.picks[..1].to_vec(),
        ..Measured::default()
    };
    assert!(headline_text(&one, LengthUnit::Mm).is_none());
}

// ------------------------------------------------------------------ in the window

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

/// A window with a part holding a box 10 x 20 x 30, fitted in the view.
fn boxed() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-measure-ui-{}-{n}", std::process::id()));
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

/// The middle of an edge of the box that a click there takes as that edge, with its length.
fn an_edge(h: &Harness<'static, App>) -> (egui::Pos2, f64) {
    let rect = h.state().shell.viewport_rects[&0];
    let doc = &h.state().shell.docs[0];
    let size = [10.0, 20.0, 30.0];
    for axis in 0..3 {
        for (a, b) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
            let mut p = [0.0; 3];
            p[axis] = size[axis] / 2.0;
            p[u] = a * size[u];
            p[v] = b * size[v];
            let Some(at) = on_screen(h, p) else { continue };
            let (px, py) = (f64::from(at.x - rect.min.x), f64::from(at.y - rect.min.y));
            let (w, ht) = (f64::from(rect.width()), f64::from(rect.height()));
            // clear of the Measure window at the right
            if at.x > rect.max.x - 360.0 {
                continue;
            }
            if measureui::pick_at(doc, px, py, w, ht).is_some_and(|p| p.target == Target::Edge) {
                return (at, size[axis]);
            }
        }
    }
    panic!("no edge of the box can be clicked");
}

fn labels(h: &Harness<'static, App>) -> Vec<String> {
    // (a label's text is its value)
    h.query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .collect()
}

#[test]
fn an_edge_picked_shows_its_length_in_the_window_and_in_inches_once_the_document_is_in_inches() {
    let mut h = boxed();
    h.state_mut().shell.run_command("Measure");
    h.run_steps(3);
    assert!(
        h.get_all_by_role(Role::Window)
            .any(|n| n.accesskit_node().label().as_deref() == Some(measureui::TITLE)),
        "the Measure window is open"
    );
    let (at, length) = an_edge(&h);
    click(&mut h, at);
    settle(&mut h, "the length of the edge", |a| {
        a.shell.docs[0]
            .measured
            .rows
            .iter()
            .any(|r| r.key == "length")
    });
    h.run_steps(3);
    let m = h.state().shell.docs[0].measured.clone();
    assert_eq!(m.picks.len(), 1);
    assert_eq!(m.picks[0].target, Target::Edge);
    let got = m.rows.iter().find(|r| r.key == "length").unwrap().value;
    assert!((got - length).abs() < 1e-9, "{got} against {length}");
    let mm = sf_core::units::length(length, LengthUnit::Mm);
    let seen = labels(&h);
    assert!(seen.iter().any(|l| l == &mm), "{mm} in {seen:?}");
    assert!(
        seen.iter().any(|l| l.starts_with("First: Edge")),
        "{seen:?}"
    );
    assert!(
        h.state().shell.status.starts_with(&format!("Length {mm}")),
        "{}",
        h.state().shell.status
    );
    // the copy button copies the value with its unit
    h.get_by_role_and_label(Role::Button, "Copy Length").click();
    h.run_steps(3);
    assert_eq!(h.state().shell.status, format!("Copied Length: {mm}"));
    // the document in inches: the window, the label in the view and the status follow
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    let r = call(
        &h,
        "document.set_units",
        json!({"doc": doc, "units": "inch"}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the unit", |a| {
        a.shell.docs[0].units == LengthUnit::Inch
    });
    h.run_steps(3);
    let inch = sf_core::units::length(length, LengthUnit::Inch);
    assert!(inch.ends_with(" in"));
    // the status bar's unit too
    h.get_by_label("in");
    let seen = labels(&h);
    assert!(seen.iter().any(|l| l == &inch), "{inch} in {seen:?}");
    // (the status line still says what was copied before)
    assert!(
        !seen
            .iter()
            .any(|l| (l.ends_with(" mm") || l == "mm") && !l.starts_with("Copied")),
        "{seen:?}"
    );
    let d = &h.state().shell.docs[0];
    assert_eq!(
        headline_text(&d.measured, d.units).unwrap(),
        format!("Length {inch}")
    );
    // the unit chosen in the window itself goes to the session
    h.get_by_role_and_label(Role::ComboBox, "Units").click();
    h.run_steps(2);
    h.get_by_label("Millimetres").click();
    settle(&mut h, "millimetres again", |a| {
        a.shell.docs[0].units == LengthUnit::Mm
    });
    // Clear forgets the picks
    h.get_by_role_and_label(Role::Button, "Clear").click();
    h.run_steps(2);
    assert!(h.state().shell.docs[0].measured.picks.is_empty());
}

#[test]
fn two_corners_clicked_give_the_distance_with_dx_dy_dz_in_the_window() {
    let mut h = boxed();
    h.state_mut().shell.run_command("Measure");
    h.run_steps(3);
    // two corners of the box that are on the screen and not under the window
    let rect = h.state().shell.viewport_rects[&0];
    let corners: Vec<([f64; 3], egui::Pos2)> = (0..8)
        .map(|k| {
            [
                f64::from(k & 1) * 10.0,
                f64::from((k >> 1) & 1) * 20.0,
                f64::from((k >> 2) & 1) * 30.0,
            ]
        })
        .filter_map(|p| on_screen(&h, p).map(|s| (p, s)))
        .filter(|(p, s)| {
            s.x < rect.max.x - 360.0 && {
                let doc = &h.state().shell.docs[0];
                measureui::pick_at(
                    doc,
                    f64::from(s.x - rect.min.x),
                    f64::from(s.y - rect.min.y),
                    f64::from(rect.width()),
                    f64::from(rect.height()),
                )
                .is_some_and(|k| k.target == Target::Vertex && k.point == *p)
            }
        })
        .collect();
    assert!(corners.len() >= 2, "{corners:?}");
    let (a, b) = (corners[0], corners[1]);
    click(&mut h, a.1);
    click(&mut h, b.1);
    h.run_steps(3);
    let d = [b.0[0] - a.0[0], b.0[1] - a.0[1], b.0[2] - a.0[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let m = &h.state().shell.docs[0].measured;
    let dist = m.rows.iter().find(|r| r.key == "distance").unwrap();
    assert!((dist.value - len).abs() < 1e-9);
    let seen = labels(&h);
    for want in ["Distance", "dX", "dY", "dZ", "Between them"] {
        assert!(seen.iter().any(|l| l == want), "{want} in {seen:?}");
    }
    assert!(
        seen.iter()
            .any(|l| l == &sf_core::units::length(len, LengthUnit::Mm)),
        "{seen:?}"
    );
    assert!(
        h.state()
            .shell
            .status
            .starts_with(&format!("Distance {len:.3} mm")),
        "{}",
        h.state().shell.status
    );
}

/// Run 6: the Measure window opens at the right of the view under the navigation cube (it
/// opened over it), stays there with two picks' rows in it, and goes when a drawing comes in
/// front (it stayed open over the sheet asking for a corner of the model).
#[test]
fn the_window_stays_under_the_cube_and_goes_when_a_drawing_is_in_front() {
    use sf_gui::dialogplace::{CUBE_CORNER, UNDER_CUBE};
    let mut h = boxed();
    h.state_mut().shell.run_command("Measure");
    h.run_steps(6);
    let area = |h: &Harness<'static, App>| {
        h.ctx
            .memory(|m| m.area_rect(egui::Id::new(measureui::WINDOW_ID)))
            .expect("the Measure window")
    };
    let view = h.state().shell.viewport_rects[&0];
    let cube = egui::Rect::from_min_max(
        egui::pos2(view.right() - CUBE_CORNER, view.top()),
        egui::pos2(view.right(), view.top() + UNDER_CUBE - 8.0),
    );
    let w = area(&h);
    assert!(!w.intersects(cube), "{w:?} over the cube corner {cube:?}");
    assert!(
        view.right() - w.right() < 24.0,
        "at the right of the view: {w:?} {view:?}"
    );
    // moved up over the cube by its title row, then closed (a place from before over the cube,
    // as in the run): opened again it is under the cube
    let from = egui::pos2(w.left() + 40.0, w.top() + 16.0);
    let to = egui::pos2(from.x, view.top() + 40.0);
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=6 {
        h.hover_at(from + (to - from) * (k as f32 / 6.0));
        h.step();
    }
    h.drop_at(to);
    h.run_steps(3);
    assert!(
        area(&h).intersects(cube),
        "moved over the cube: {:?}",
        area(&h)
    );
    h.state_mut().shell.run_command("Measure");
    h.run_steps(3);
    h.state_mut().shell.run_command("Measure");
    h.run_steps(6);
    let w = area(&h);
    assert!(
        !w.intersects(cube),
        "opened again: {w:?} over the cube corner {cube:?}"
    );
    // two faces picked: the window grows, and stays under the cube inside the view
    let rows = vec![
        row("area", "Area", Quantity::Area, 200.0, Some(0)),
        row("area", "Area", Quantity::Area, 600.0, Some(1)),
        row("distance", "Minimum distance", Quantity::Length, 0.0, None),
        row("angle", "Angle", Quantity::Angle, 90.0, None),
    ];
    let face = |k| Pick {
        body: 0,
        name: "Solid1".into(),
        target: Target::Face,
        index: Some(k),
        point: [0.0; 3],
    };
    h.state_mut().shell.docs[0].measured = Measured {
        picks: vec![face(1), face(5)],
        rows,
        ..Measured::default()
    };
    h.run_steps(8);
    let w = area(&h);
    assert!(
        !w.intersects(cube),
        "grown: {w:?} over the cube corner {cube:?}"
    );
    assert!(w.bottom() <= view.bottom() + 0.5, "{w:?} {view:?}");
    // a drawing in front: the tool goes off and its window with it
    call(&h, "drawing.new", json!({"title": "Sheet"}));
    settle(&mut h, "the drawing", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(sf_core::model::DocKind::Drawing))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(sf_core::model::DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(4);
    assert!(h.state().shell.drawing_in_front());
    assert!(!h.state().shell.measuring, "Measure went off");
    assert!(
        h.query_all_by_label_contains("Click a corner, an edge or a face")
            .next()
            .is_none(),
        "the window is gone"
    );
}
