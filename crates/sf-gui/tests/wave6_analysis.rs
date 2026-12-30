#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Frequencies and Tolerance Stack windows done with the mouse (wave 6, agent 6.4).
//!
//! Frequencies: a beam 10 x 100 x 5 is opened from the Inspect tab, its end face is clicked in the
//! view and clamped with the window's own button, Run lists the modes, and the first two are
//! checked against the hand-book formula of a cantilever, worked out here from the material's
//! numbers (not by the code under test). The chosen mode is drawn over the view and swings while
//! Animate is on; a row of the table chooses another mode; Save report writes the table.
//!
//! Tolerance Stack: a chain of two dimensions is typed in the fields, Run gives the worst case and
//! the root sum of squares (checked against sums done by hand), the Monte Carlo histogram is drawn
//! with the bars below the lower limit marked, rows are added and taken away, and Save report
//! writes it all. The movement of a point in a mode and the bars of a histogram are checked
//! against numbers worked out by hand.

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

/// The index of the Inspect tab among the tabs of a part.
const INSPECT: usize = 2;

const DISCLAIMER: &str = "Indicative result, not a certification";

/// A part with a box 10 x 100 x 5 from the origin (a beam along y), fitted in the view, and the
/// project folder of its session.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-wave6-an-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let folder = project.clone();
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
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 100, "c": 5}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    (h, folder)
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
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.remove_cursor();
    h.step();
    h.run_steps(3);
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn select_face(h: &mut Harness<'static, App>, p: [f64; 3]) {
    let at = on_screen(h, p);
    press(h, at);
    assert!(
        h.state().shell.docs[0].face_selected(),
        "no face was picked at {p:?}"
    );
}

/// Click a button of a window, scrolled into sight first.
fn click(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .scroll_to_me();
    h.run_steps(8);
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .scroll_to_me();
    h.run_steps(5);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

/// Type `text` into the field named `name` in place of what is there.
fn type_in(h: &mut Harness<'static, App>, name: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, name)
        .scroll_to_me();
    h.run_steps(5);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, name)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, name)
        .type_text(text);
    h.run_steps(3);
}

fn label_with(h: &Harness<'static, App>, text: &str) -> Option<String> {
    h.query_all_by_role(egui::accesskit::Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .find(|v| v.contains(text))
}

/// The name of a row of the mode table that holds `text`.
fn row_with(h: &Harness<'static, App>, text: &str) -> Option<String> {
    h.query_all_by(|n| n.label().is_some_and(|l| l.contains(text)))
        .filter_map(|n| n.accesskit_node().label())
        .next()
}

fn open(h: &mut Harness<'static, App>, button: &str) {
    h.state_mut().shell.ribbon_tab = INSPECT;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, button)
        .click();
    h.run_steps(5);
}

/// The first natural frequency of a cantilever, Hz: `(1.8751^2 / 2 pi) sqrt(E I / (rho A L^4))`
/// (E in MPa, I in mm^4, rho in g/cm^3, A in mm^2, L in mm; rho is made t/mm^3 so the root is
/// in 1/s).
fn cantilever_hz(e: f64, i: f64, rho: f64, a: f64, l: f64) -> f64 {
    let beta = 1.875_104_f64;
    let rho_t = rho * 1e-9;
    beta * beta / (2.0 * std::f64::consts::PI) * (e * i / (rho_t * a * l.powi(4))).sqrt()
}

#[test]
fn the_frequencies_of_a_clamped_beam_are_found_with_the_mouse_and_its_mode_shape_swings() {
    let (mut h, project) = window();
    open(&mut h, "Frequencies");
    assert!(h.state().shell.stress.freq.open);
    assert!(label_with(&h, DISCLAIMER).is_some());
    settle(&mut h, "the setup", |a| a.shell.stress.setup.is_some());
    h.run_steps(3);
    assert!(label_with(&h, "No support yet").is_some());
    // the part has no material yet: one is chosen in the window
    settle(&mut h, "the materials", |a| {
        !a.shell.stress.materials.is_empty()
    });
    h.run_steps(3);
    choose(&mut h, "Beam material", "Steel S235");
    settle(&mut h, "the material", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["material_used"] == "Steel S235")
    });
    // nothing selected: the support buttons are grey
    let fix = h.get_by_role_and_label(egui::accesskit::Role::Button, "Fix selected face");
    assert!(fix.accesskit_node().is_disabled());
    // the end face at y = 0 is clamped
    select_face(&mut h, [5.0, 0.0, 2.5]);
    click(&mut h, "Fix selected face");
    settle(&mut h, "the support", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["supports"].as_array().map_or(0, Vec::len) == 1)
    });
    h.run_steps(3);
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.add_support");
    assert_eq!(args["kind"], "fixed");
    assert!(label_with(&h, "1 support (shared with the Stress check)").is_some());
    // Run
    let before = h.state().shell.stress.freq.answers;
    click(&mut h, "Run");
    settle(&mut h, "the frequencies", |a| {
        a.shell.stress.freq.answers > before
    });
    h.run_steps(5);
    let f = &h.state().shell.stress.freq;
    assert!(f.error.is_none(), "{:?}", f.error);
    let (name, args) = f.last.clone().unwrap();
    assert_eq!(name, "analysis.frequency");
    assert_eq!(args["modes"], json!(6));
    let r = f.result.clone().expect("a result");
    assert_eq!(r["disclaimer"], DISCLAIMER);
    // the hand-book cantilever, from the material the answer names
    let e = r["part"]["youngs_modulus_mpa"].as_f64().unwrap();
    let rho = r["part"]["density_g_per_cm3"].as_f64().unwrap();
    let (b, t, l) = (10.0, 5.0, 100.0);
    let weak = cantilever_hz(e, b * t * t * t / 12.0, rho, b * t, l);
    let stiff = cantilever_hz(e, t * b * b * b / 12.0, rho, b * t, l);
    let hz = |k: usize| r["modes"][k]["frequency_hz"].as_f64().unwrap();
    assert!(
        (hz(0) / weak - 1.0).abs() < 0.01,
        "{} against {weak}",
        hz(0)
    );
    assert!(
        (hz(1) / stiff - 1.0).abs() < 0.01,
        "{} against {stiff}",
        hz(1)
    );
    assert_eq!(r["modes"][0]["kind"], "bending");
    // the table on screen says the same
    let row = row_with(&h, "Mode 1:").expect("the first row");
    assert!(row.contains("Hz, bending"), "{row}");
    let shown: f64 = row["Mode 1: ".len()..]
        .split(' ')
        .next()
        .unwrap()
        .parse()
        .unwrap();
    assert!((shown / weak - 1.0).abs() < 0.01, "{row}");
    assert!(label_with(&h, "100.0 mm long").is_some());
    // the mode shape is drawn over the view, and swings
    h.run_steps(2);
    let f = &h.state().shell.stress.freq;
    assert!(f.painted > 0);
    let (p0, s0) = (f.far_point.unwrap(), f.swing);
    h.run_steps(7);
    let f = &h.state().shell.stress.freq;
    assert!(f.painted > 0);
    assert_ne!(f.swing, s0, "the shape stands still while Animate is on");
    assert_ne!(f.far_point.unwrap(), p0);
    // Animate off: the shape stands at its largest swing
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Animate")
        .click();
    h.run_steps(3);
    assert_eq!(h.state().shell.stress.freq.swing, 1.0);
    // another row chooses another mode
    let second = row_with(&h, "Mode 2:").unwrap();
    h.get_by_label(second.as_str()).click();
    h.run_steps(3);
    assert_eq!(h.state().shell.stress.freq.mode, 1);
    assert!(h.state().shell.stress.freq.painted > 0);
    // Show mode shape off and on
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show mode shape")
        .click();
    h.run_steps(3);
    assert_eq!(h.state().shell.stress.freq.painted, 0);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Show mode shape")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.stress.freq.painted > 0);
    // Save report: the file dialog, then the place it gives
    click(&mut h, "Save report");
    h.run_steps(5);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(sf_gui::files::Purpose::ExportAnalysis)
    );
    h.state_mut().shell.picking = None;
    let target = project.join("beam-frequencies.txt");
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::ExportAnalysis, target.clone());
    h.run_steps(3);
    let text = std::fs::read_to_string(&target).unwrap();
    assert!(text.contains(DISCLAIMER), "{text}");
    assert!(text.contains("Natural frequencies"), "{text}");
    assert!(
        text.lines()
            .any(|l| l.starts_with("1 ") && l.contains("bending")),
        "{text}"
    );
    assert!(label_with(&h, "Report saved").is_some());
    // another support makes the result old
    select_face(&mut h, [5.0, 100.0, 2.5]);
    click(&mut h, "Pin selected face");
    settle(&mut h, "the second support", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["supports"].as_array().map_or(0, Vec::len) == 2)
    });
    h.run_steps(3);
    assert!(label_with(&h, "have changed since").is_some());
    assert_eq!(h.state().shell.stress.freq.painted, 0);
    click(&mut h, "Close");
    assert!(!h.state().shell.stress.freq.open);
}

#[test]
fn the_button_is_grey_for_an_assembly() {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-wave6-asm-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Assembly1.sforge", Kind::Assembly, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    assert_eq!(
        shell.why_grey("Frequencies").as_deref(),
        Some("Needs a part: open or make one")
    );
    assert!(shell.why_grey("Tolerance Stack").is_none());
}

#[test]
fn a_tolerance_stack_is_typed_run_and_saved_with_the_mouse() {
    let (mut h, project) = window();
    open(&mut h, "Tolerance Stack");
    assert!(h.state().shell.stress.stack.open);
    assert!(label_with(&h, DISCLAIMER).is_some());
    // nothing typed yet: Run is grey
    let run = h.get_by_role_and_label(egui::accesskit::Role::Button, "Run");
    assert!(run.accesskit_node().is_disabled());
    type_in(&mut h, "Name 1", "Housing");
    type_in(&mut h, "Nominal 1", "50");
    type_in(&mut h, "Upper 1", "0.1");
    type_in(&mut h, "Lower 1", "-0.1");
    type_in(&mut h, "Name 2", "Shaft");
    type_in(&mut h, "Nominal 2", "49,8");
    type_in(&mut h, "Upper 2", "0");
    type_in(&mut h, "Lower 2", "-0.05");
    choose(&mut h, "Direction 2", "Takes away (-)");
    choose(&mut h, "Direction 1", "Adds (+)");
    type_in(&mut h, "Lower limit", "0.15");
    choose(&mut h, "Monte Carlo", "10 000 samples");
    // a third row, then taken away again
    click(&mut h, "Add dimension");
    assert_eq!(h.state().shell.stress.stack.rows.len(), 3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove 3")
        .click();
    h.run_steps(3);
    assert_eq!(h.state().shell.stress.stack.rows.len(), 2);
    let before = h.state().shell.stress.stack.answers;
    click(&mut h, "Run");
    settle(&mut h, "the stack-up", |a| {
        a.shell.stress.stack.answers > before
    });
    h.run_steps(5);
    let s = &h.state().shell.stress.stack;
    assert!(s.error.is_none(), "{:?}", s.error);
    let (name, args) = s.last.clone().unwrap();
    assert_eq!(name, "analysis.stackup");
    assert_eq!(args["dimensions"][1]["direction"], "-");
    assert_eq!(args["dimensions"][1]["nominal"], json!(49.8));
    assert_eq!(args["samples"], json!(10_000));
    let r = s.result.clone().unwrap();
    // by hand: the gap is 50 - 49.8 = 0.2; at worst 49.9 - 49.8 = 0.1 and 50.1 - 49.75 = 0.35;
    // the middles 50 and 49.775 give 0.225, +- sqrt(0.1^2 + 0.025^2) by root sum of squares
    let near = |v: &Value, x: f64| (v.as_f64().unwrap() - x).abs() < 1e-6;
    assert!(near(&r["nominal"], 0.2), "{}", r["nominal"]);
    assert!(near(&r["worst_case"]["min"], 0.1));
    assert!(near(&r["worst_case"]["max"], 0.35));
    let half = (0.1f64 * 0.1 + 0.025 * 0.025).sqrt();
    assert!(near(&r["rss"]["min"], 0.225 - half));
    assert!(near(&r["rss"]["max"], 0.225 + half));
    assert!(
        label_with(&h, "Worst case: 0.1000 to 0.3500 mm, outside the limits").is_some(),
        "{:?}",
        label_with(&h, "Worst case")
    );
    assert!(label_with(&h, "Nominal closing dimension: 0.2000 mm").is_some());
    let rss = format!(
        "Root sum of squares: {:.4} to {:.4} mm",
        0.225 - half,
        0.225 + half
    );
    assert!(label_with(&h, &rss).is_some(), "{rss}");
    assert!(label_with(&h, "Housing:").is_some());
    assert!(label_with(&h, "Monte Carlo (10000 samples, seed 1)").is_some());
    // the histogram, with the bars below the lower limit marked
    let bars = h.state().shell.stress.stack.bars.clone();
    assert!(!bars.is_empty());
    assert!(bars.iter().any(|b| b.1) && bars.iter().any(|b| !b.1));
    let node = h
        .query_all_by_role(egui::accesskit::Role::Image)
        .filter_map(|n| n.accesskit_node().label())
        .find(|l| l.starts_with("Histogram of 10000"));
    assert!(node.is_some());
    // a changed field makes the result old
    type_in(&mut h, "Lower limit", "0.1");
    assert!(label_with(&h, "The chain has changed since").is_some());
    // Save report
    click(&mut h, "Save report");
    h.run_steps(5);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(sf_gui::files::Purpose::ExportAnalysis)
    );
    h.state_mut().shell.picking = None;
    let target = project.join("stack.txt");
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::ExportAnalysis, target.clone());
    h.run_steps(3);
    let text = std::fs::read_to_string(&target).unwrap();
    assert!(text.contains(DISCLAIMER), "{text}");
    assert!(text.contains("Worst case: 0.1000 to 0.3500 mm"), "{text}");
    assert!(text.contains("Shaft"), "{text}");
    assert!(text.contains("Histogram (bin from, count)"), "{text}");
    assert!(label_with(&h, "Report saved").is_some());
    // Esc closes it
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.stress.stack.open);
}

#[test]
fn a_point_moves_with_the_beam_as_a_rigid_section() {
    use sf_gui::frequencyui::ModeShape;
    // a beam from (0,0,0) to (100,0,0); the far end moves 1 along z, the near end keeps still
    let m = ModeShape {
        nodes: vec![[0.0, 0.0, 0.0], [100.0, 0.0, 0.0]],
        elements: vec![[0, 1]],
        shape: vec![[0.0; 6], [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]],
    };
    // a quarter along, on the line: a quarter of the movement
    let d = m.movement_at([25.0, 0.0, 0.0]).unwrap();
    assert!((d[2] - 0.25).abs() < 1e-12 && d[0].abs() < 1e-12, "{d:?}");
    // past the end it keeps the end's movement
    let d = m.movement_at([130.0, 0.0, 0.0]).unwrap();
    assert!((d[2] - 1.0).abs() < 1e-12, "{d:?}");
    // a turn of 0.01 about z at both ends: a point 3 off the line at y = 3 moves -0.03 along x
    // (the turn times the arm, square to both)
    let m = ModeShape {
        shape: vec![[0.0, 0.0, 0.0, 0.0, 0.0, 0.01]; 2],
        ..m
    };
    let d = m.movement_at([50.0, 3.0, 0.0]).unwrap();
    assert!((d[0] + 0.03).abs() < 1e-12, "{d:?}");
    assert!(d[1].abs() < 1e-12 && d[2].abs() < 1e-12, "{d:?}");
    // a turn about x: the point at z = 2 moves -0.02 along y
    let m = ModeShape {
        shape: vec![[0.0, 0.0, 0.0, 0.01, 0.0, 0.0]; 2],
        ..m
    };
    let d = m.movement_at([50.0, 0.0, 2.0]).unwrap();
    assert!((d[1] + 0.02).abs() < 1e-12, "{d:?}");
    assert!((m.size() - 100.0).abs() < 1e-12);
}

#[test]
fn the_bars_of_a_histogram_stand_where_their_bins_are() {
    use sf_gui::stackupui::{axis_range, histogram_bars};
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(110.0, 100.0));
    // 0 to 10 in five bins of 2, a lower limit at 2.5: the axis runs from -0.5 to 10.5
    let (lo, hi) = axis_range(0.0, 10.0, (Some(2.5), None));
    assert!((lo + 0.5).abs() < 1e-12 && (hi - 10.5).abs() < 1e-12);
    let bars = histogram_bars(0.0, 10.0, &[1, 2, 4, 2, 0], (Some(2.5), None), rect);
    // the empty bin draws no bar
    assert_eq!(bars.len(), 4);
    // 110 points for 11 mm: 10 points a mm, 0 at x = 5
    let (b0, out0) = bars[0];
    assert!(
        (b0.min.x - 5.0).abs() < 1e-4 && (b0.max.x - 25.0).abs() < 1e-4,
        "{b0:?}"
    );
    assert!(
        (b0.min.y - 75.0).abs() < 1e-4 && (b0.max.y - 100.0).abs() < 1e-4,
        "{b0:?}"
    );
    assert!(out0, "the bin from 0 to 2 is below 2.5");
    let (b2, out2) = bars[2];
    assert!(
        (b2.min.x - 45.0).abs() < 1e-4 && (b2.max.x - 65.0).abs() < 1e-4,
        "{b2:?}"
    );
    assert!(
        b2.min.y.abs() < 1e-4,
        "the highest bar is as high as the histogram"
    );
    assert!(!out2);
    // an upper limit at 7 puts the bin from 8 to 10 outside, not the one from 6 to 8
    let bars = histogram_bars(0.0, 10.0, &[1, 1, 1, 1, 1], (None, Some(7.0)), rect);
    assert!(!bars[3].1 && bars[4].1);
}

#[test]
fn what_is_typed_becomes_the_command_and_wrong_fields_say_why() {
    use sf_gui::stackupui::{DimRow, stack_args};
    let rows = vec![
        DimRow {
            name: "A".into(),
            nominal: "20".into(),
            upper: "0.2".into(),
            lower: "".into(),
            minus: false,
            uniform: true,
        },
        DimRow {
            name: "".into(),
            nominal: "5,5".into(),
            upper: "".into(),
            lower: "-0.1".into(),
            minus: true,
            uniform: false,
        },
    ];
    let a = stack_args(&rows, "0", "", 0).unwrap();
    assert_eq!(a["dimensions"][0]["distribution"], "uniform");
    assert_eq!(a["dimensions"][0]["lower"], json!(0.0));
    assert_eq!(a["dimensions"][1]["name"], "D2");
    assert_eq!(a["dimensions"][1]["nominal"], json!(5.5));
    assert_eq!(a["dimensions"][1]["direction"], "-");
    assert_eq!(a["lower_limit"], json!(0.0));
    assert!(a.get("upper_limit").is_none() && a.get("samples").is_none());
    let mut bad = rows.clone();
    bad[0].nominal = "x".into();
    assert!(
        stack_args(&bad, "", "", 0)
            .unwrap_err()
            .contains("A nominal")
    );
    let mut bad = rows.clone();
    bad[0].upper = "-0.3".into();
    bad[0].lower = "0.1".into();
    assert!(stack_args(&bad, "", "", 0).unwrap_err().contains("below"));
    assert!(stack_args(&rows, "1", "0.5", 0).is_err());
}

/// Both windows, with a result, stay whole in a 1280x720 window at 150 % interface size, and
/// their Run, Close and Save report stay in sight.
#[test]
fn the_windows_stay_whole_at_1280_by_720_at_150_percent() {
    let (mut h, _) = window();
    h.set_size(egui::vec2(1280.0, 720.0));
    h.state_mut().shell.ui_scale = 1.5;
    h.run_steps(10);
    call(
        &h,
        "analysis.set_options",
        json!({"material": "Steel S235"}),
    );
    call(
        &h,
        "analysis.add_support",
        json!({"kind": "fixed", "face": {"near": [5.0, 0.0, 2.5]}}),
    );
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
    let whole = |h: &Harness<'static, App>, win: egui::Rect, what: &str| {
        assert!(
            screen.expand(0.5).contains_rect(win),
            "{what}: {win:?} is cut off"
        );
        for b in ["Run", "Close", "Save report"] {
            let r = h
                .get_by_role_and_label(egui::accesskit::Role::Button, b)
                .rect();
            assert!(
                win.contains_rect(r),
                "{what}: {b} at {r:?} is outside {win:?}"
            );
        }
    };
    open(&mut h, "Frequencies");
    settle(&mut h, "the setup", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["supports"].as_array().map_or(0, Vec::len) == 1)
    });
    h.run_steps(3);
    let before = h.state().shell.stress.freq.answers;
    click(&mut h, "Run");
    settle(&mut h, "the frequencies", |a| {
        a.shell.stress.freq.answers > before
    });
    h.run_steps(10);
    assert!(h.state().shell.stress.freq.result.is_some());
    let win = h.state().shell.stress.freq.window_rect.unwrap();
    whole(&h, win, "Frequencies");
    click(&mut h, "Close");
    open(&mut h, "Tolerance Stack");
    {
        let s = &mut h.state_mut().shell.stress.stack;
        for (row, n) in s.rows.iter_mut().zip(["50", "49.8"]) {
            row.nominal = n.into();
            row.upper = "0.1".into();
            row.lower = "-0.1".into();
        }
    }
    h.run_steps(3);
    let before = h.state().shell.stress.stack.answers;
    click(&mut h, "Run");
    settle(&mut h, "the stack-up", |a| {
        a.shell.stress.stack.answers > before
    });
    h.run_steps(10);
    let win = h.state().shell.stress.stack.window_rect.unwrap();
    whole(&h, win, "Tolerance Stack");
}
