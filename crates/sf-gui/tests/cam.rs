#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A cutting sheet in the window: the stock, the parts laid on it and the path of the tool, the
//! parts picked up and moved with the pointer, and the windows for the stock and the tool.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// A window on a session with a plate (60 x 40 x 5, a hole of 10) saved as a part and an empty
/// cutting sheet in front: 200 x 100, 5 thick, a margin of 5, a cutter of 4.
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-cam-ui-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 60, "b": 40, "c": 5}),
    );
    let s = call(&h, "sketch.new", json!({"doc": d, "plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_circle",
        json!({"doc": d, "sketch": s, "center": [20, 20], "radius": 5}),
    );
    call(
        &h,
        "feature.add_hole",
        json!({"doc": d, "sketch_id": s, "diameter": 10}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": d, "path": "plate.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    let c = call(&h, "cam.new", json!({}))["doc"].clone();
    call(
        &h,
        "cam.set_sheet",
        json!({"doc": c, "width": 200, "height": 100, "thickness": 5, "margin": 5}),
    );
    call(&h, "cam.set_tool", json!({"doc": c, "diameter": 4}));
    settle(&mut h, "the sheet", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(DocKind::Cam) && d.cam.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Cam))
        .unwrap();
    h.state_mut().shell.show_document(at);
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
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn pic(h: &Harness<'static, App>) -> sf_cam::commands::Picture {
    h.state().shell.docs[h.state().shell.active]
        .cam
        .clone()
        .expect("a sheet")
}

fn wait_parts(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the parts", |a| {
        a.shell.docs[a.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| p.parts.len() == n)
    });
    h.run_steps(3);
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

fn on_screen(h: &Harness<'static, App>, p: [f64; 2]) -> egui::Pos2 {
    let rect = h.get_by_label("Cutting sheet").rect();
    let cam = h.state().shell.sheet_cam[&h.state().shell.active];
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

#[test]
fn an_empty_sheet_says_what_the_stock_and_the_tool_are() {
    let (h, _) = window();
    h.get_by_label("Cutting sheet");
    h.get_by_label("None yet. Add a part.");
    h.get_by_label_contains("Stock 200 x 100 x 5 mm, margin 5 mm");
    h.get_by_label_contains("Tool 4 mm");
    let p = pic(&h);
    assert_eq!(
        (p.width, p.height, p.margin, p.tool_diameter),
        (200.0, 100.0, 5.0, 4.0)
    );
}

#[test]
fn a_part_is_added_from_a_file_laid_out_and_its_cuts_are_listed_hole_first() {
    let (mut h, project) = window();
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::Place, project.join("plate.sforge"));
    wait_parts(&mut h, 1);
    let p = pic(&h);
    assert_eq!(p.parts[0].loops.len(), 2);
    assert_eq!(p.cuts.len(), 2);
    h.get_by_label_contains("1. ");
    h.get_by_label_contains("2. ");
    assert!(
        !p.cuts[0].outer && p.cuts[1].outer,
        "holes before the outline"
    );
    assert!(
        p.used_percent > 10.0 && p.used_percent < 15.0,
        "{}",
        p.used_percent
    );
    // the toolpath can be hidden
    assert!(h.state().shell.show_toolpath);
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Toolpath")
        .click();
    h.run_steps(3);
    assert!(!h.state().shell.show_toolpath);
    // the G-code button opens the Sheet G-code dialog (it used to say "not made yet")
    assert!(h.state().shell.machine.dialog.is_none());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "G-code")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.machine.dialog.is_some());
    h.get_by_label("Sheet G-code");
}

#[test]
fn a_part_is_picked_up_with_the_pointer_and_put_down_where_the_pointer_lets_go() {
    let (mut h, project) = window();
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::Place, project.join("plate.sforge"));
    wait_parts(&mut h, 1);
    let part = pic(&h).parts[0].clone();
    // press on the solid of the plate, off the hole; pull it 30 right and 20 up (on the sheet)
    let outer = part.loops.iter().find(|l| l.outer).unwrap();
    let (x0, y0) = (
        outer.points.iter().map(|p| p[0]).fold(f64::MAX, f64::min),
        outer.points.iter().map(|p| p[1]).fold(f64::MAX, f64::min),
    );
    let grab = [x0 + 6.0, y0 + 6.0];
    let to = [grab[0] + 30.0, grab[1] + 20.0];
    let (a, b) = (on_screen(&h, grab), on_screen(&h, to));
    h.hover_at(a);
    h.step();
    h.drag_at(a);
    h.step();
    for k in 1..=4 {
        h.hover_at(a + (b - a) * (k as f32 / 4.0));
        h.run_steps(2);
    }
    assert!(h.state().shell.cam_drag.is_some(), "the part is held");
    h.drop_at(b);
    h.run_steps(3);
    settle(&mut h, "moved", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| (p.parts[0].position[0] - part.position[0]).abs() > 10.0)
    });
    let now = pic(&h).parts[0].clone();
    // (one pixel of the pointer is a fraction of a millimetre)
    assert!(
        (now.position[0] - part.position[0] - 30.0).abs() < 1.0,
        "{:?} {:?}",
        now.position,
        part.position
    );
    assert!((now.position[1] - part.position[1] - 20.0).abs() < 1.0);
    // and a press where there is no part pans the sheet instead, leaving the part
    let empty = on_screen(&h, [150.0, 80.0]);
    h.hover_at(empty);
    h.step();
    h.drag_at(empty);
    h.step();
    h.hover_at(empty + egui::vec2(40.0, 10.0));
    h.run_steps(2);
    assert!(h.state().shell.cam_drag.is_none());
    h.drop_at(empty + egui::vec2(40.0, 10.0));
    h.run_steps(3);
    assert!((pic(&h).parts[0].position[0] - now.position[0]).abs() < 1e-6);
}

#[test]
fn the_fields_and_boxes_of_a_part_move_turn_mirror_leave_out_and_remove_it() {
    let (mut h, project) = window();
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::Place, project.join("plate.sforge"));
    wait_parts(&mut h, 1);
    let name = pic(&h).parts[0].name.clone();
    type_into(&mut h, &format!("{name} X"), "120");
    h.key_press(egui::Key::Enter);
    settle(&mut h, "x", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| (p.parts[0].position[0] - 120.0).abs() < 1e-6)
    });
    type_into(&mut h, &format!("{name} Y"), "55");
    h.key_press(egui::Key::Enter);
    settle(&mut h, "y", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| (p.parts[0].position[1] - 55.0).abs() < 1e-6)
    });
    assert!(
        (pic(&h).parts[0].position[0] - 120.0).abs() < 1e-6,
        "x stays"
    );
    type_into(&mut h, &format!("{name} turn"), "90");
    h.key_press(egui::Key::Enter);
    settle(&mut h, "turn", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| (p.parts[0].rotation - 90.0).abs() < 1e-6)
    });
    // turned a quarter, the 60 x 40 plate is 40 wide and 60 high on the sheet
    let outer = pic(&h).parts[0]
        .loops
        .iter()
        .find(|l| l.outer)
        .unwrap()
        .clone();
    let span = |k: usize| {
        let (lo, hi) = outer
            .points
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[k]), b.max(p[k])));
        hi - lo
    };
    assert!(
        (span(0) - 40.0).abs() < 1e-3 && (span(1) - 60.0).abs() < 1e-3,
        "{} {}",
        span(0),
        span(1)
    );
    // where the hole is, from the middle of the outline: left of it, turned a quarter or not
    let hole_side = |h: &Harness<'static, App>| {
        let part = &pic(h).parts[0];
        let centre = |l: &sf_cam::commands::PictureLoop| {
            let n = l.points.len() as f64;
            [
                l.points.iter().map(|p| p[0]).sum::<f64>() / n,
                l.points.iter().map(|p| p[1]).sum::<f64>() / n,
            ]
        };
        let (o, hl) = (
            centre(part.loops.iter().find(|l| l.outer).unwrap()),
            centre(part.loops.iter().find(|l| !l.outer).unwrap()),
        );
        [hl[0] - o[0], hl[1] - o[1]]
    };
    let before = hole_side(&h);
    assert!(
        before[0].abs() > 1.0 || before[1].abs() > 1.0,
        "the hole is off the middle: {before:?}"
    );
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, &format!("{name} mirrored"))
        .click();
    settle(&mut h, "mirror", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| p.parts[0].mirror)
    });
    // (mirrored across the Y axis before it is turned: the hole's x flips in the part's own frame;
    // turned a quarter, that is its y here)
    let after = hole_side(&h);
    assert!(
        (after[1] + before[1]).abs() < 1.0 && (after[0] - before[0]).abs() < 1.0,
        "{before:?} {after:?}"
    );
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, &format!("{name} left out"))
        .click();
    settle(&mut h, "left out", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| p.parts[0].suppressed)
    });
    assert!(pic(&h).cuts.is_empty(), "a part left out is not cut");
    // none of the controls reaches under the sheet
    let canvas = h.get_by_label("Cutting sheet").rect();
    for role in [
        egui::accesskit::Role::CheckBox,
        egui::accesskit::Role::Button,
        egui::accesskit::Role::TextInput,
    ] {
        for n in h.get_all_by_role(role) {
            let r = n.rect();
            if r.left() < canvas.left() - 1.0 && r.top() > canvas.top() {
                assert!(
                    r.right() <= canvas.left() + 1.0,
                    "{:?} {r:?}",
                    n.accesskit_node().label()
                );
            }
        }
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, &format!("Remove {name}"))
        .click();
    wait_parts(&mut h, 0);
}

#[test]
fn the_stock_and_the_tool_are_set_in_their_windows_and_the_path_follows_the_tool() {
    let (mut h, project) = window();
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::Place, project.join("plate.sforge"));
    wait_parts(&mut h, 1);
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Sheet")
        .click();
    h.run_steps(3);
    // the window starts with the stock there is
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Width of the stock (mm)")
            .value()
            .as_deref(),
        Some("200")
    );
    type_into(&mut h, "Width of the stock (mm)", "300");
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    // the preview has the wider stock; the sheet has not changed yet
    assert_eq!(
        h.state().shell.docs[h.state().shell.active]
            .cam_preview
            .as_ref()
            .map(|p| p.width),
        Some(300.0)
    );
    assert_eq!(pic(&h).width, 200.0);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    settle(&mut h, "wider", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| p.width == 300.0)
    });
    // a margin that leaves no room is refused in the window
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Sheet")
        .click();
    h.run_steps(3);
    type_into(&mut h, "Margin for the clamps (mm)", "-3");
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    assert!(h.state().shell.dialog.as_ref().unwrap().error.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    // the tool: a cutter of 10 puts the path 5 outside the part
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Tool")
        .click();
    h.run_steps(3);
    assert_eq!(
        h.get_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Diameter of the cutter (mm)"
        )
        .value()
        .as_deref(),
        Some("4")
    );
    type_into(&mut h, "Diameter of the cutter (mm)", "10");
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    settle(&mut h, "the tool", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| p.tool_diameter == 10.0)
    });
    let outer_cut = pic(&h).cuts.iter().find(|c| c.outer).unwrap().clone();
    let xs: Vec<f64> = outer_cut.lines.iter().flatten().map(|p| p[0]).collect();
    let width =
        xs.iter().cloned().fold(f64::MIN, f64::max) - xs.iter().cloned().fold(f64::MAX, f64::min);
    assert!((70.0 - 1e-6..80.0).contains(&width), "60 + 2 x 5: {width}");
}

#[test]
fn laying_out_again_puts_the_parts_where_the_layout_puts_them() {
    let (mut h, project) = window();
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::Place, project.join("plate.sforge"));
    wait_parts(&mut h, 1);
    let first = pic(&h).parts[0].position;
    call(
        &h,
        "cam.move_part",
        json!({"part": 1, "position": [150, 70]}),
    );
    settle(&mut h, "moved by hand", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| (p.parts[0].position[0] - 150.0).abs() < 1e-6)
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Lay out again")
        .click();
    settle(&mut h, "laid out", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| (p.parts[0].position[0] - first[0]).abs() < 1e-6)
    });
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    // the Nest button of the ribbon does the same
    call(
        &h,
        "cam.move_part",
        json!({"part": 1, "position": [150, 70]}),
    );
    settle(&mut h, "by hand again", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| (p.parts[0].position[0] - 150.0).abs() < 1e-6)
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Nest")
        .click();
    settle(&mut h, "nested", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| (p.parts[0].position[0] - first[0]).abs() < 1e-6)
    });
}

#[test]
fn a_part_left_out_cannot_be_picked_up() {
    let (mut h, project) = window();
    h.state_mut()
        .shell
        .file_picked(sf_gui::files::Purpose::Place, project.join("plate.sforge"));
    wait_parts(&mut h, 1);
    // a place on the solid of the plate, then the plate left out
    let part = pic(&h).parts[0].clone();
    let outer = part.loops.iter().find(|l| l.outer).unwrap();
    let low = |k: usize| outer.points.iter().map(|p| p[k]).fold(f64::MAX, f64::min);
    let inside = [low(0) + 5.0, low(1) + 5.0];
    assert!(
        h.state()
            .shell
            .cam_part_at(h.state().shell.active, inside)
            .is_some()
    );
    call(&h, "cam.set_part", json!({"part": 1, "suppressed": true}));
    settle(&mut h, "left out", |s| {
        s.shell.docs[s.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| p.parts[0].suppressed)
    });
    h.run_steps(3);
    assert!(
        h.state()
            .shell
            .cam_part_at(h.state().shell.active, inside)
            .is_none()
    );
    let a = on_screen(&h, inside);
    h.hover_at(a);
    h.step();
    h.drag_at(a);
    h.step();
    h.hover_at(a + egui::vec2(30.0, 0.0));
    h.run_steps(2);
    assert!(h.state().shell.cam_drag.is_none());
    h.drop_at(a);
    h.run_steps(2);
}

#[test]
fn a_big_stock_is_written_without_an_exponent_and_the_file_dialog_is_for_the_sheet() {
    let (mut h, _) = window();
    let c = h.state().shell.docs[h.state().shell.active]
        .id
        .clone()
        .unwrap();
    call(
        &h,
        "cam.set_sheet",
        json!({"doc": c, "width": 1500, "height": 3000, "thickness": 3, "margin": 5}),
    );
    settle(&mut h, "the big sheet", |a| {
        a.shell.docs[a.shell.active]
            .cam
            .as_ref()
            .is_some_and(|p| p.width == 1500.0)
    });
    h.run_steps(3);
    h.get_by_label_contains("Stock 1500 x 3000 x 3 mm, margin 5 mm");
    assert!(h.query_by_label_contains("e+0").is_none());
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add a part")
        .click();
    h.run_steps(4);
    assert!(h.state().shell.picking.is_some());
    assert!(
        h.query_by_label("Add a part to the sheet").is_some(),
        "the dialog is named for the sheet"
    );
    assert!(h.query_by_label("Place component").is_none());
}

#[test]
fn plain_mm_has_no_exponent_and_no_trailing_zeros() {
    use sf_gui::camui::plain_mm;
    assert_eq!(plain_mm(1500.0), "1500");
    assert_eq!(plain_mm(3000.0), "3000");
    assert_eq!(plain_mm(3.175), "3.175");
    assert_eq!(plain_mm(0.5), "0.5");
    assert_eq!(plain_mm(0.0), "0");
    assert_eq!(plain_mm(-0.0), "0");
}
