#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A mesh brought into a part with the mouse: Import, the file, the unit in the dialog, OK. Then
//! it is hidden and shown with its eye, clicked in the view, measured, changed, and refused to a
//! feature. The file is a box of 1 x 2 x 3 made here, in inches: 25.4 x 50.8 x 76.2 mm.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_bridge::meshes::is_mesh;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

const BLOCK: &str = "v 0 0 0\nv 1 0 0\nv 1 2 0\nv 0 2 0\nv 0 0 3\nv 1 0 3\nv 1 2 3\nv 0 2 3\n\
    f 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n";
const INCH: f64 = 25.4;

static N: AtomicUsize = AtomicUsize::new(0);

/// How many bodies the view shows, the preview of the dialog included.
fn shown(a: &App) -> usize {
    a.shell.docs[0].shown_bodies().len()
}

struct Bench {
    h: Harness<'static, App>,
    dir: PathBuf,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Bench {
    fn new() -> Bench {
        let n = N.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("sf-mesh-ui-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("block.obj"), BLOCK).unwrap();
        let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
        d.session = true;
        let mut shell = Shell::new(vec![d]);
        shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
        shell.last_folder = Some(dir.clone());
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .with_step_dt(0.05)
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
        h.run_steps(3);
        let mut b = Bench { h, dir };
        b.settle("the part", |a| a.shell.docs[0].id.is_some());
        b.h.run_steps(3);
        b
    }

    fn settle(&mut self, what: &str, ok: impl Fn(&App) -> bool) {
        let t = Instant::now();
        while !ok(self.h.state()) {
            assert!(
                t.elapsed() < Duration::from_secs(20),
                "waited for {what}; {}",
                self.h.state().shell.status
            );
            std::thread::sleep(Duration::from_millis(15));
            self.h.step();
        }
    }

    fn call(&self, name: &str, args: Value) -> Value {
        let live = self.h.state().shell.live.as_ref().unwrap();
        live.host.call_as("test", name, args)
    }

    fn press(&mut self, label: &str) {
        self.h
            .get_all_by_role_and_label(Role::Button, label)
            .last()
            .unwrap_or_else(|| panic!("a button {label}"))
            .click();
        self.h.run_steps(4);
    }

    fn doc(&self) -> &Doc {
        &self.h.state().shell.docs[0]
    }

    /// Import, the file block.obj, inches, OK.
    fn import(&mut self) {
        self.h.state_mut().shell.ribbon_tab = 1;
        self.h.run_steps(3);
        self.press("Import");
        self.h.get_by_label("File block.obj").click();
        self.h.run_steps(3);
        self.press("Open");
        assert!(self.h.state().shell.picking.is_none(), "the file is chosen");
        self.h.get_by_role_and_label(Role::TextInput, "Mesh file");
        // the mesh is seen while its unit is chosen: 1 x 2 x 3 mm first
        self.settle("the preview", |a| shown(a) == 1);
        self.h
            .get_by_role_and_label(Role::ComboBox, "Unit of the file")
            .click();
        self.h.run_steps(3);
        self.h.get_by_label("Inches").click();
        self.h.run_steps(3);
        self.press("OK");
        assert!(self.h.state().shell.dialog.is_none(), "OK closes it");
        self.settle("the mesh in inches", |a| {
            a.shell.docs[0]
                .bounds
                .is_some_and(|(lo, hi)| (hi[2] - lo[2] - 3.0 * INCH).abs() < 1e-3)
        });
        self.h.run_steps(30);
    }

    fn mesh(&self) -> Value {
        self.call("part.meshes", json!({}))["result"]["meshes"][0].clone()
    }

    /// Where a point of the model is on the screen.
    fn on_screen(&self, p: [f64; 3]) -> egui::Pos2 {
        let rect = self.h.state().shell.viewport_rects[&0];
        let (x, y, _) = self
            .doc()
            .camera
            .project(p, f64::from(rect.width()), f64::from(rect.height()))
            .expect("in front of the camera");
        egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
    }

    fn click(&mut self, at: egui::Pos2) {
        self.h.hover_at(at);
        self.h.step();
        self.h.drag_at(at);
        self.h.step();
        self.h.drop_at(at);
        self.h.run_steps(3);
    }

    fn fit(&mut self) {
        self.h
            .get_all_by_role_and_label(Role::Button, "Fit")
            .next()
            .unwrap()
            .click();
        self.h.run_steps(30);
    }
}

#[test]
fn a_mesh_is_brought_in_with_the_mouse_in_inches_and_is_one_step_to_undo() {
    let mut b = Bench::new();
    b.import();
    let m = b.mesh();
    let v = 6.0 * INCH.powi(3);
    assert!((m["volume"].as_f64().unwrap() - v).abs() < 1e-6 * v, "{m}");
    let said = b.h.state().shell.status.clone();
    assert!(
        said.contains("block") && said.contains("12 triangles"),
        "{said}"
    );
    b.h.state_mut().shell.run_command("Undo");
    b.settle("the undo", |a| a.shell.docs[0].bodies.is_empty());
    assert_eq!(
        b.call("part.meshes", json!({}))["result"]["meshes"],
        json!([])
    );
    b.h.state_mut().shell.run_command("Redo");
    b.settle("the redo", |a| a.shell.docs[0].bodies.len() == 1);
}

#[test]
fn cancel_leaves_the_part_as_it_was() {
    let mut b = Bench::new();
    b.h.state_mut().shell.run_command("Import");
    b.h.run_steps(4);
    b.h.get_by_label("File block.obj").click();
    b.h.run_steps(3);
    b.press("Open");
    b.settle("the preview", |a| shown(a) == 1);
    b.press("Cancel");
    b.settle("nothing left", |a| shown(a) == 0);
    assert!(b.doc().features.is_empty());
}

#[test]
fn the_eye_hides_it_and_a_click_on_it_says_what_it_is() {
    let mut b = Bench::new();
    b.import();
    b.fit();
    let id = b.doc().bodies[0].id;
    assert!(is_mesh(id));
    // the middle of the top face
    let top = b.on_screen([0.5 * INCH, INCH, 3.0 * INCH]);
    b.click(top);
    assert_eq!(b.doc().selected.map(|s| s.0), Some(id));
    let said = b.h.state().shell.status.clone();
    assert!(
        said.contains("block") && said.contains("reference mesh"),
        "{said}"
    );
    // a face of it is no face for a feature: nothing is handed to one
    assert!(!b.doc().face_selected());
    assert_eq!(b.doc().element_point(), None);
    assert!(b.doc().selected_face_points().is_empty());
    // the Properties panel: 2 (2 + 3 + 6) = 22 square inches
    let rows = b.doc().properties();
    let row = |k: &str| rows.iter().find(|r| r.0 == k).unwrap().1.clone();
    assert_eq!(row("Kind"), "reference mesh, not a solid");
    let area: f64 = row("Area")
        .split(' ')
        .next()
        .unwrap()
        .replace(',', "")
        .parse()
        .unwrap();
    assert!((area - 22.0 * INCH * INCH).abs() < 0.01, "{area}");
    // hidden, a click goes through where it was
    b.press("Hide mesh block");
    assert!(b.doc().hidden.contains(&id));
    b.click(top);
    assert_eq!(b.doc().selected, None);
    b.press("Show mesh block");
    assert!(b.doc().hidden.is_empty());
    b.click(top);
    assert_eq!(b.doc().selected.map(|s| s.0), Some(id));
}

#[test]
fn two_places_on_it_are_measured_between_and_mass_properties_speaks_of_it() {
    let mut b = Bench::new();
    b.import();
    b.fit();
    b.h.state_mut().shell.run_command("Measure");
    b.h.run_steps(2);
    // two places on the top face, 10 mm apart along Y
    for y in [20.0, 30.0] {
        let at = b.on_screen([0.5 * INCH, y, 3.0 * INCH]);
        b.click(at);
    }
    let (d, _) = b.doc().measurement().expect("two points");
    // (a click falls on a whole pixel)
    assert!((d - 10.0).abs() < 0.5, "{d}");
    b.h.key_press(egui::Key::Escape);
    b.h.run_steps(3);
    b.h.state_mut().shell.run_command("Mass Properties");
    b.settle("the measures", |a| {
        a.shell.status.contains("reference mesh")
    });
    assert!(b.h.state().shell.status.contains("volume"));
}

#[test]
fn its_dialog_changes_it_without_the_file() {
    let mut b = Bench::new();
    b.import();
    std::fs::remove_file(b.dir.join("block.obj")).unwrap();
    // a double click on its row in the tree
    let at =
        b.h.get_all_by_role_and_label(Role::Button, "block")
            .find(|n| n.rect().left() < 300.0)
            .expect("its row")
            .rect()
            .center();
    b.h.hover_at(at);
    b.h.step();
    for _ in 0..2 {
        b.h.drag_at(at);
        b.h.drop_at(at);
        b.h.step();
    }
    b.settle("the dialog", |a| a.shell.dialog.is_some());
    b.h.run_steps(3);
    let field = b.h.get_by_role_and_label(Role::TextInput, "Scale");
    field.click();
    b.h.run_steps(2);
    b.h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    b.h.get_by_role_and_label(Role::TextInput, "Scale")
        .type_text("2");
    b.h.run_steps(3);
    b.press("OK");
    b.settle("twice the size", |a| {
        a.shell.docs[0]
            .bounds
            .is_some_and(|(lo, hi)| (hi[2] - lo[2] - 6.0 * INCH).abs() < 1e-3)
    });
    let v = 48.0 * INCH.powi(3);
    assert!((b.mesh()["volume"].as_f64().unwrap() - v).abs() < 1e-6 * v);
}
