#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The export window of the File tab (`exportui.rs`): Export STL asks for the format and the
//! quality, says the unit, then opens the file dialog; the file written takes those choices and
//! the status line says its name, its triangle count and whether it is closed. Export STEP says
//! what the file holds and in which unit. A window with a session, no GPU.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::exportui::{ExportKind, MeshFormat};
use sf_gui::files::Purpose;
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("sf-exportwin-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn window() -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(4);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

#[test]
fn export_stl_asks_for_format_and_quality_then_writes_a_closed_mesh_and_says_so() {
    let dir = scratch("stl");
    let mut h = window();
    h.state_mut().shell.run_command("Cylinder");
    settle(&mut h, "the cylinder", |a| a.shell.docs[0].modified);
    h.state_mut().shell.run_command("Export STL");
    h.run_steps(4);
    assert_eq!(h.state().shell.export.open, Some(ExportKind::Mesh));
    // the window says the unit, since STL has none
    h.get_by_label_contains("STL has no unit");
    h.get_by_label("Quality Fine").click();
    h.run_steps(3);
    assert_eq!(
        h.state().shell.export.quality,
        sf_assembly::cad_export::Quality::Fine
    );
    h.get_by_label("Export STL: choose file").click();
    h.run_steps(3);
    assert!(h.state().shell.export.open.is_none());
    assert_eq!(
        h.state().shell.picking.as_ref().map(|p| p.purpose),
        Some(Purpose::PartStl)
    );
    h.state_mut().shell.picking = None;
    let file = dir.join("pin.stl");
    h.state_mut()
        .shell
        .file_picked(Purpose::PartStl, file.clone());
    settle(&mut h, "the answer", |a| {
        a.shell.status.starts_with("Wrote")
    });
    let status = h.state().shell.status.clone();
    assert!(status.starts_with("Wrote pin.stl: "), "{status}");
    assert!(
        status.contains("triangles, closed (watertight), fine quality"),
        "{status}"
    );
    let bytes = std::fs::read(&file).unwrap();
    let n = u32::from_le_bytes(bytes[80..84].try_into().unwrap());
    // the count in the status line is the file's (written in groups of three)
    let said: String = status["Wrote pin.stl: ".len()..]
        .split(" triangles")
        .next()
        .unwrap()
        .replace(' ', "");
    assert_eq!(said.parse::<u32>().unwrap(), n, "{status}");
}

#[test]
fn text_stl_is_chosen_in_the_window_and_esc_closes_it() {
    let dir = scratch("text");
    let mut h = window();
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| a.shell.docs[0].modified);
    h.state_mut().shell.run_command("Export STL");
    h.run_steps(3);
    h.state_mut().shell.export.format = MeshFormat::StlText;
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(
        h.state().shell.export.open.is_none(),
        "Esc closes the window"
    );
    let file = dir.join("box.stl");
    h.state_mut()
        .shell
        .file_picked(Purpose::PartStl, file.clone());
    settle(&mut h, "the file", |_| file.exists());
    settle(&mut h, "the answer", |a| {
        a.shell.status.starts_with("Wrote")
    });
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("solid "), "a text STL");
    assert!(text.contains("facet normal"));
}

#[test]
fn export_step_says_what_the_file_holds_and_its_unit() {
    let dir = scratch("step");
    let mut h = window();
    h.state_mut().shell.run_command("Box");
    settle(&mut h, "the box", |a| a.shell.docs[0].modified);
    h.state_mut().shell.run_command("Export STEP");
    h.run_steps(4);
    assert_eq!(h.state().shell.export.open, Some(ExportKind::Step));
    h.get_by_label(sf_gui::exportui::FACE_COLOUR_NOTE);
    h.get_by_label_contains("Unit: millimetres");
    h.get_by_label("Export STEP: cancel").click();
    h.run_steps(3);
    assert!(h.state().shell.export.open.is_none());
    let file = dir.join("block.step");
    h.state_mut()
        .shell
        .file_picked(Purpose::ExportStep, file.clone());
    settle(&mut h, "the answer", |a| {
        a.shell.status.starts_with("Wrote")
    });
    let status = h.state().shell.status.clone();
    assert!(
        status.starts_with("Wrote block.step: 1 body(ies) with names and colours, mm"),
        "{status}"
    );
    assert!(
        std::fs::read_to_string(&file)
            .unwrap()
            .starts_with("ISO-10303-21;")
    );
}
