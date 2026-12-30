#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Print Drawing window, driven with the pointer: a drawing of a plate 60 x 40 x 10 seen from
//! above at full size, on two sheets (the first A3, the second A4). The PDF that comes out is read
//! back with a reader of its own: the matrix before `cm` gives the scale, the strokes give the
//! lengths, and the plate's 60 mm edge must be 60 mm on the paper at 1:1 (and 60 x 0.5 at 1:2).
//! The paper sizes are worked out here: A2 is 594 x 420 mm, 1683.78 x 1190.551 points.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::tips::{HINT, tip};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    window_sized(egui::vec2(1500.0, 900.0))
}

fn window_sized(size: egui::Vec2) -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-printdrawing-ui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 60, "b": 40, "c": 10}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": d, "path": "plate.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    call(&h, "drawing.new", json!({"title": "Print"}));
    settle(&mut h, "the drawing", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(DocKind::Drawing) && d.drawing.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "plate.sforge", "orientation": "top", "scale": 1.0,
               "at": [200.0, 150.0]}),
    );
    call(
        &h,
        "drawing.add_sheet",
        json!({"size": "A4", "name": "Notes"}),
    );
    h.run_steps(5);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}; the status says: {}",
            h.state().shell.status
        );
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

fn pointer_away(h: &mut Harness<'static, App>) {
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    pointer_away(h);
    h.get_by_role_and_label(role, label).click();
    h.run_steps(5);
}

fn button(h: &mut Harness<'static, App>, label: &str) {
    press(h, egui::accesskit::Role::Button, label);
}

fn radio(h: &mut Harness<'static, App>, label: &str) {
    press(h, egui::accesskit::Role::RadioButton, label);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    pointer_away(h);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

/// Wait until the window shows a line with these words (the answer to the plan command).
fn shows(h: &mut Harness<'static, App>, words: &str) {
    let t = Instant::now();
    while h.query_all_by_label_contains(words).next().is_none() {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {words:?}; the status says: {}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn open_window(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 0; // File
    h.run_steps(3);
    button(h, "Print Drawing");
    shows(h, "Page 1:");
}

/// The matrix before `cm` of the first page and its horizontal strokes' lengths on the paper, mm.
fn paper_lengths(pdf: &[u8]) -> Vec<f64> {
    let text = String::from_utf8_lossy(pdf).into_owned();
    let tok: Vec<&str> = text.split_whitespace().collect();
    let cm = tok.iter().position(|t| *t == "cm").expect("a matrix");
    let scale: f64 = tok[cm - 6].parse().unwrap();
    let mut out = Vec::new();
    for i in 5..tok.len() {
        if tok[i] == "l" && tok[i - 3] == "m" {
            let p: Vec<Option<f64>> = [i - 5, i - 4, i - 2, i - 1]
                .iter()
                .map(|&k| tok[k].parse().ok())
                .collect();
            if let [Some(x1), Some(y1), Some(x2), Some(y2)] = p[..]
                && (y1 - y2).abs() < 1e-6
            {
                out.push((x2 - x1).abs() * scale / (72.0 / 25.4));
            }
        }
    }
    out
}

fn has(lengths: &[f64], mm: f64, tol: f64) -> bool {
    lengths.iter().any(|l| (l - mm).abs() <= tol)
}

fn read(project: &std::path::Path, name: &str) -> Vec<u8> {
    std::fs::read(project.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
}

#[test]
fn the_window_prints_both_sheets_at_true_size_and_the_edge_is_60_mm() {
    let (mut h, project) = window();
    open_window(&mut h);
    // the first look: fit on A4 with 10 mm margins: A3 on A4 = 190 / 297 = 63.97 %
    shows(&mut h, "Page 2:");
    shows(&mut h, "at 64.0 %");
    // the A4 sheet on A4: min(277 / 297, 190 / 210) = 90.5 %
    shows(&mut h, "at 90.5 %");
    // true size on A2 paper (A3 fits it inside the margins)
    radio(&mut h, "Paper A2");
    radio(&mut h, "Print at true size");
    shows(&mut h, "at 100.0 %");
    assert!(h.query_all_by_label_contains("cut off").next().is_none());
    type_into(&mut h, "PDF file name", "plate-print");
    button(&mut h, "Print to PDF");
    settle(&mut h, "the PDF", |_| {
        project.join("plate-print.pdf").exists()
    });
    let pdf = read(&project, "plate-print.pdf");
    let text = String::from_utf8_lossy(&pdf).into_owned();
    assert!(text.contains("/Count 2"), "both sheets");
    assert!(text.contains("/MediaBox [0 0 1683.78 1190.551]"));
    let lens = paper_lengths(&pdf);
    assert!(has(&lens, 60.0, 0.1), "{lens:?}");
    // a second press does not replace the file; the note says why
    button(&mut h, "Print to PDF");
    shows(&mut h, "already exists");
    // with the box ticked it does, and now at 1:2 on the current sheet only
    press(
        &mut h,
        egui::accesskit::Role::CheckBox,
        "Replace a file of the same name",
    );
    radio(&mut h, "Print the current sheet");
    radio(&mut h, "Print at a scale of your own");
    type_into(&mut h, "Print scale", "1:2");
    shows(&mut h, "at 50.0 %");
    button(&mut h, "Print to PDF");
    settle(&mut h, "the half size PDF", |_| {
        String::from_utf8_lossy(&read(&project, "plate-print.pdf")).contains("/Count 1")
    });
    let lens = paper_lengths(&read(&project, "plate-print.pdf"));
    assert!(has(&lens, 30.0, 0.05), "{lens:?}");
}

#[test]
fn a_range_a_bad_range_and_a_sheet_that_does_not_fit() {
    let (mut h, _project) = window();
    open_window(&mut h);
    radio(&mut h, "Print a range of sheets");
    type_into(&mut h, "Sheet range", "2");
    shows(&mut h, "Page 1: Notes");
    assert!(h.query_all_by_label_contains("Page 2:").next().is_none());
    type_into(&mut h, "Sheet range", "7");
    shows(&mut h, "outside the sheets");
    // all sheets, true size on A4: the A3 sheet is cut off, and the window says so
    radio(&mut h, "Print all sheets");
    radio(&mut h, "Print at true size");
    shows(&mut h, "cut off at the edges");
}

#[test]
fn the_controls_have_tips_and_the_wheel_opens_the_long_one() {
    let (mut h, _project) = window();
    open_window(&mut h);
    for (role, label, key) in [
        (
            egui::accesskit::Role::Button,
            "Print to PDF",
            "printdrawing:Print",
        ),
        (
            egui::accesskit::Role::RadioButton,
            "Print at true size",
            "printdrawing:True size",
        ),
        (
            egui::accesskit::Role::RadioButton,
            "Paper A3",
            "printdrawing:Paper",
        ),
    ] {
        let at = h.get_by_role_and_label(role, label).rect().center();
        let (short, long) = tip(key).unwrap();
        h.hover_at(at);
        h.run_steps(4);
        h.get_by_label(short);
        h.get_by_label(HINT);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Middle,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        h.run_steps(2);
        assert!(
            h.query_by_label(long).is_some(),
            "{key}: the long tip is shown"
        );
        pointer_away(&mut h);
    }
}

#[test]
fn the_window_is_whole_and_the_button_works_at_150_percent_in_1280_by_720() {
    let (mut h, project) = window_sized(egui::vec2(1280.0, 720.0));
    h.state_mut().shell.ui_scale = 1.5;
    h.run_steps(5);
    open_window(&mut h);
    h.run_steps(10);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
    for (role, label) in [
        (egui::accesskit::Role::Button, "Print to PDF"),
        (egui::accesskit::Role::TextInput, "PDF file name"),
        (
            egui::accesskit::Role::CheckBox,
            "Replace a file of the same name",
        ),
        (egui::accesskit::Role::RadioButton, "Print all sheets"),
    ] {
        let r = h.get_by_role_and_label(role, label).rect();
        assert!(screen.contains_rect(r), "{label} is cut off: {r:?}");
    }
    type_into(&mut h, "PDF file name", "small");
    button(&mut h, "Print to PDF");
    settle(&mut h, "the PDF", |_| project.join("small.pdf").exists());
}
