#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The options of the export window with the pointer: mesh tolerance, 3MF unit and colour, and
//! the size of a PNG of a part or of a drawing sheet. What the files hold is read with the
//! readers of `sf_io::readback` (made from the file formats, not from the writers) and compared
//! with numbers worked out here.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::exportui::ExportKind;
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_io::readback::{read_3mf, read_png, read_stl};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window(size: egui::Vec2) -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("sf-exportopt-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(dir.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(size)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    (h, dir)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}; status {}",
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

fn solid(h: &mut Harness<'static, App>, args: Value) {
    call(h, "feature.add_primitive", args);
    settle(h, "the solid", |a| a.shell.docs[0].modified);
    h.run_steps(3);
}

fn open(h: &mut Harness<'static, App>, command: &str) {
    h.state_mut().shell.run_command(command);
    h.run_steps(4);
    assert!(
        h.state().shell.export.open.is_some(),
        "{}",
        h.state().shell.status
    );
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose_from(h: &mut Harness<'static, App>, combo: &str, item: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, combo)
        .click();
    h.run_steps(3);
    h.get_by_label(item).click();
    h.run_steps(3);
}

/// "Choose file..." and then the file the dialog would give; waits for the answer.
fn write(h: &mut Harness<'static, App>, title: &str, purpose: Purpose, file: PathBuf) -> Vec<u8> {
    h.get_by_label(&format!("{title}: choose file")).click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(purpose)
    );
    h.state_mut().shell.picking = None;
    h.state_mut().shell.file_picked(purpose, file.clone());
    // (a sheet with no views is written with a note about it)
    settle(h, "the answer", |a| {
        a.shell.status.starts_with("Wrote") || a.shell.status.contains("written")
    });
    let bytes = std::fs::read(&file).unwrap();
    h.state_mut().shell.status.clear();
    bytes
}

#[test]
fn a_finer_tolerance_typed_in_the_window_makes_the_triangles_it_has_to() {
    let (mut h, dir) = window(egui::vec2(1400.0, 900.0));
    // radius 10, height 20
    solid(&mut h, json!({"kind": "cylinder", "a": 10, "b": 20}));
    open(&mut h, "Export STL");
    type_into(&mut h, "Mesh tolerance", "0,001");
    let bytes = write(&mut h, "Export STL", Purpose::PartStl, dir.join("fine.stl"));
    let mesh = read_stl(&bytes).unwrap();
    // a chord of a circle of radius r lies r (1 - cos(a/2)) inside it: for at most 0.001 mm
    // the circle takes at least pi / acos(1 - 0.001/10) pieces, and the side and two ends at
    // least four triangles for each
    let pieces = (std::f64::consts::PI / (1.0_f64 - 0.001 / 10.0).acos()).ceil() as usize;
    assert!(pieces > 200);
    assert!(mesh.triangles >= 4 * pieces - 8, "{}", mesh.triangles);
    let exact = std::f64::consts::PI * 100.0 * 20.0;
    assert!(exact - mesh.volume < 2.0 * std::f64::consts::PI * 10.0 * 20.0 * 0.001);

    // out of range: said in the window, and the file cannot be asked for
    open(&mut h, "Export STL");
    type_into(&mut h, "Mesh tolerance", "9");
    h.get_by_label_contains("The tolerance needs a number from 0.001 to 5");
    h.get_by_label("Export STL: choose file").click();
    h.run_steps(3);
    assert!(h.state().shell.picking.is_none());
    assert_eq!(h.state().shell.export.open, Some(ExportKind::Mesh));
}

#[test]
fn a_3mf_takes_the_unit_and_colour_of_the_window() {
    let (mut h, dir) = window(egui::vec2(1400.0, 900.0));
    solid(&mut h, json!({"kind": "box", "a": 10, "b": 20, "c": 30}));
    open(&mut h, "Export STL");
    choose_from(&mut h, "Format", "3MF");
    choose_from(&mut h, "3MF unit", "Centimetres");
    type_into(&mut h, "3MF colour", "red");
    h.get_by_label_contains("The colour is written #rrggbb");
    type_into(&mut h, "3MF colour", "#ff8800");
    let bytes = write(&mut h, "Export STL", Purpose::Part3mf, dir.join("box.3mf"));
    let m = read_3mf(&bytes).unwrap();
    assert_eq!(m.unit, "centimeter");
    // 10 x 20 x 30 mm is 1 x 2 x 3 cm, 6 cm3
    let mut size: [f64; 3] = std::array::from_fn(|k| m.max[k] - m.min[k]);
    size.sort_by(f64::total_cmp);
    for (got, want) in size.iter().zip([1.0, 2.0, 3.0]) {
        assert!((got - want).abs() < 1e-6, "{size:?}");
    }
    assert!((m.volume - 6.0).abs() < 1e-6, "{}", m.volume);
    assert_eq!(
        m.colours
            .iter()
            .map(|c| c.to_ascii_lowercase()[..7].to_owned())
            .collect::<Vec<_>>(),
        ["#ff8800"]
    );
}

#[test]
fn a_part_picture_has_the_pixels_typed() {
    let (mut h, dir) = window(egui::vec2(1400.0, 900.0));
    solid(&mut h, json!({"kind": "box", "a": 10, "b": 20, "c": 30}));
    open(&mut h, "Export PNG");
    type_into(&mut h, "Picture width", "320");
    type_into(&mut h, "Picture height", "240");
    let bytes = write(&mut h, "Export PNG", Purpose::ExportPng, dir.join("p.png"));
    let p = read_png(&bytes).unwrap();
    assert_eq!((p.width, p.height), (320, 240));
}

#[test]
fn a_sheet_picture_takes_the_resolution_or_the_width() {
    let (mut h, dir) = window(egui::vec2(1400.0, 900.0));
    call(&h, "drawing.new", json!({"title": "Sheet"}));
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
    let sheet = call(&h, "drawing.info", json!({}))["sheets"][0].clone();
    let (w, t) = (
        sheet["width"].as_f64().unwrap(),
        sheet["height"].as_f64().unwrap(),
    );
    assert_eq!((w, t), (420.0, 297.0));

    open(&mut h, "Export PNG");
    type_into(&mut h, "Picture dots per inch", "100");
    let bytes = write(&mut h, "Export PNG", Purpose::DrawingPng, dir.join("a.png"));
    let p = read_png(&bytes).unwrap();
    // 420 mm at 100 dots per inch are 1653.5 pixels, 297 mm 1169.3
    assert!((1653..=1654).contains(&p.width), "{}", p.width);
    assert!((1169..=1170).contains(&p.height), "{}", p.height);
    assert!((p.dpi.unwrap() - 100.0).abs() < 0.05, "{:?}", p.dpi);

    open(&mut h, "Export PNG");
    h.get_by_label("Size by width").click();
    h.run_steps(3);
    type_into(&mut h, "Picture width", "1000");
    let bytes = write(&mut h, "Export PNG", Purpose::DrawingPng, dir.join("b.png"));
    let p = read_png(&bytes).unwrap();
    // 1000 x 297 / 420 = 707.1
    assert_eq!(p.width, 1000);
    assert!((707..=708).contains(&p.height), "{}", p.height);
    // and 1000 pixels over 420 mm are 60.48 dots per inch
    assert!((p.dpi.unwrap() - 1000.0 * 25.4 / 420.0).abs() < 0.05);
}

#[test]
fn the_windows_fit_1280x720_at_150_percent() {
    let (mut h, _) = window(egui::vec2(1280.0 / 1.5, 720.0 / 1.5));
    solid(&mut h, json!({"kind": "box", "a": 10, "b": 20, "c": 30}));
    open(&mut h, "Export STL");
    choose_from(&mut h, "Format", "3MF");
    let screen = h.ctx.content_rect();
    for name in ["Export STL: choose file", "Export STL: cancel"] {
        let r = h.get_by_label(name).rect();
        assert!(screen.contains_rect(r), "{name} at {r:?} in {screen:?}");
    }
}
