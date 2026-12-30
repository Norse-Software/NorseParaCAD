#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A constraint changed, suppressed and deleted from its row in the Assembly panel; a
//! sub-assembly with a sub-assembly inside it placed through the file dialog (three levels); a
//! part made adaptive in its dialog. Real pointer presses throughout. Where things must end up is
//! worked out here from the sizes of the boxes: a plate 80 x 60 x 6 (z from 0 to 6) and a post
//! 6 x 6 x 40 mated to its top face with offset `d` stands from z = 6 + d to 46 + d; mated to the
//! plate's bottom face it is turned over under it, from z = -d - 40 to -d.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const ROW: &str = "Seat: plate:1 to post:1";

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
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

/// A press and release of the left button where a control is: real pointer events.
fn press(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    let at = h.get_by_role_and_label(role, label).rect().center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    press(h, egui::accesskit::Role::TextInput, label);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

/// Open a drop-down list and press the entry in it.
fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    let before: Vec<egui::Rect> = h.query_all_by_label(entry).map(|n| n.rect()).collect();
    press(h, egui::accesskit::Role::ComboBox, list);
    let at = h
        .query_all_by_label(entry)
        .map(|n| n.rect())
        .find(|r| !before.contains(r))
        .unwrap_or_else(|| panic!("{entry} is not in the list {list}"))
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

/// Two presses of the left button where a control is, a frame apart: a double click.
fn double_click(h: &mut Harness<'static, App>, label: &str) {
    let at = h.get_by_label(label).rect().center();
    h.hover_at(at);
    h.step();
    for _ in 0..2 {
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
    }
    h.run_steps(3);
}

fn settled_preview(h: &mut Harness<'static, App>) {
    settle(h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_none_or(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
}

fn box_part(h: &Harness<'static, App>, file: &str, a: Value, b: f64, c: f64, param: Option<f64>) {
    let d = call(h, "part.new", json!({}))["doc"].clone();
    if let Some(v) = param {
        call(
            h,
            "param.set",
            json!({"doc": d, "name": "len", "expression": format!("{v}")}),
        );
    }
    call(
        h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": a, "b": b, "c": c}),
    );
    call(
        h,
        "document.save",
        json!({"doc": d, "path": format!("{file}.sforge"), "overwrite": true}),
    );
    call(h, "document.close", json!({"doc": d, "discard": true}));
}

/// A window on a project with the plate, the post, a wall and an adaptive-ready plate (`len`)
/// saved as parts, and an empty assembly in front, on the Assembly tab.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-cedit-gui-{}-{n}", std::process::id()));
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
    shell.last_folder = Some(project);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    box_part(&h, "plate", json!(80), 60.0, 6.0, None);
    box_part(&h, "post", json!(6), 6.0, 40.0, None);
    box_part(&h, "wall", json!(10), 40.0, 40.0, None);
    box_part(&h, "beam", json!("len"), 20.0, 20.0, Some(50.0));
    h
}

/// The assembly made by the session put in front, with `n` bodies.
fn in_front(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.bodies.len() == n)
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .rposition(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
}

fn plate_and_post(h: &mut Harness<'static, App>, doc: Option<&Value>) {
    let with = |mut v: Value| {
        if let Some(d) = doc {
            v["doc"] = d.clone();
        }
        v
    };
    call(
        h,
        "assembly.place",
        with(json!({"path": "plate.sforge", "grounded": true})),
    );
    call(
        h,
        "assembly.place",
        with(json!({"path": "post.sforge", "position": [10, 10, 20]})),
    );
    call(
        h,
        "assembly.constrain",
        with(json!({"kind": "mate", "name": "Seat",
               "a": {"occurrence": "plate:1", "face": {"near": [40, 30, 6]}},
               "b": {"occurrence": "post:1", "face": {"near": [3, 3, 0]}}})),
    );
}

fn bounds(h: &Harness<'static, App>, name: &str) -> ([f64; 3], [f64; 3]) {
    let a = h.state().shell.active;
    let b = h.state().shell.docs[a]
        .bodies
        .iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no body {name}"));
    sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
}

fn post_z(h: &Harness<'static, App>) -> (f64, f64) {
    let (lo, hi) = bounds(h, "post:1");
    (lo[2], hi[2])
}

fn wait_post(h: &mut Harness<'static, App>, what: &str, want: (f64, f64)) {
    settle(h, what, |a| {
        let d = &a.shell.docs[a.shell.active];
        d.bodies.iter().any(|b| {
            b.name == "post:1"
                && sf_viewport::bounds_of(std::slice::from_ref(b))
                    .is_some_and(|(lo, hi)| near(lo[2], want.0) && near(hi[2], want.1))
        })
    });
    h.run_steps(3);
}

fn seat(h: &Harness<'static, App>) -> Option<sf_bridge::AssemblyConstraint> {
    let a = h.state().shell.active;
    h.state().shell.docs[a]
        .assembly
        .as_ref()?
        .constraints
        .iter()
        .find(|c| c.name == "Seat")
        .cloned()
}

/// Select the face of a body whose nodes all lie at this height.
fn select_face_at(h: &mut Harness<'static, App>, name: &str, z: f64) {
    let a = h.state().shell.active;
    let (id, k) = {
        let b = h.state().shell.docs[a]
            .bodies
            .iter()
            .find(|b| b.name == name)
            .unwrap();
        let k = b
            .faces
            .iter()
            .position(|f| {
                f.as_ref()
                    .is_some_and(|m| m.positions.chunks(3).all(|p| (p[2] - z).abs() < 1e-6))
            })
            .unwrap_or_else(|| panic!("no face of {name} at z = {z}"));
        (b.id, k as u32)
    };
    h.state_mut().shell.docs[a].selected = Some((id, Some(sf_viewport::Element::Face(k))));
    h.run_steps(2);
}

#[test]
fn a_constraint_is_changed_from_its_menu_and_by_a_double_click_and_undo_takes_it_back() {
    let mut h = window();
    call(&h, "assembly.new", json!({}));
    plate_and_post(&mut h, None);
    in_front(&mut h, 2);
    wait_post(&mut h, "the post on the plate", (6.0, 46.0));
    // the row's menu: Edit opens the Mate dialog filled with what it holds
    h.get_by_label(ROW).click_secondary();
    h.run_steps(3);
    press(&mut h, egui::accesskit::Role::Button, "Seat menu Edit");
    let d = h.state().shell.dialog.as_ref().expect("the dialog");
    assert_eq!(d.spec.button, "Mate");
    assert!(d.editing.is_some());
    assert_eq!(
        h.get_by_role_and_label(
            egui::accesskit::Role::TextInput,
            "Distance between the faces (mm)"
        )
        .value()
        .as_deref(),
        Some("0")
    );
    type_into(&mut h, "Distance between the faces (mm)", "4");
    settled_preview(&mut h);
    // the preview shows it raised; the real post has not moved
    let shown = h.state().shell.docs[h.state().shell.active]
        .preview
        .as_ref()
        .expect("a preview")
        .iter()
        .find(|b| b.name == "post:1")
        .cloned()
        .unwrap();
    let (lo, _) = sf_viewport::bounds_of(std::slice::from_ref(&shown)).unwrap();
    assert!(near(lo[2], 10.0), "{lo:?}");
    assert!(near(post_z(&h).0, 6.0));
    press(&mut h, egui::accesskit::Role::Button, "OK");
    wait_post(&mut h, "the offset", (10.0, 50.0));
    let c = seat(&h).unwrap();
    assert_eq!(c.offset, "4");
    let constraints = h.state().shell.docs[h.state().shell.active]
        .assembly
        .as_ref()
        .unwrap()
        .constraints
        .len();
    assert_eq!(constraints, 1, "changed, not made again");
    // a double click on the row: the plate's bottom face picked instead of its top
    double_click(&mut h, ROW);
    assert!(h.state().shell.dialog.is_some());
    select_face_at(&mut h, "plate:1", 0.0);
    press(
        &mut h,
        egui::accesskit::Role::Button,
        "Use the selected face or edge for First face or edge (stays)",
    );
    settled_preview(&mut h);
    press(&mut h, egui::accesskit::Role::Button, "OK");
    wait_post(&mut h, "the post under the plate", (-44.0, -4.0));
    // undo takes the pick back, then the offset
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    wait_post(&mut h, "undone once", (10.0, 50.0));
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    wait_post(&mut h, "undone twice", (6.0, 46.0));
}

#[test]
fn a_constraint_is_suppressed_put_back_and_deleted_from_its_menu() {
    let mut h = window();
    call(&h, "assembly.new", json!({}));
    plate_and_post(&mut h, None);
    in_front(&mut h, 2);
    wait_post(&mut h, "the post on the plate", (6.0, 46.0));
    h.get_by_label(ROW).click_secondary();
    h.run_steps(3);
    press(&mut h, egui::accesskit::Role::Button, "Seat menu Suppress");
    settle(&mut h, "suppressed", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.iter().any(|c| c.suppressed))
    });
    h.run_steps(3);
    // left out, the post goes where it is put
    call(
        &h,
        "assembly.move",
        json!({"occurrence": "post:1", "position": [10, 10, 70]}),
    );
    wait_post(&mut h, "the post moved", (70.0, 110.0));
    h.get_by_label(ROW).click_secondary();
    h.run_steps(3);
    press(&mut h, egui::accesskit::Role::Button, "Seat menu Put back");
    wait_post(&mut h, "held again", (6.0, 46.0));
    assert!(!seat(&h).unwrap().suppressed);
    // deleted, it is gone; undo brings it back
    h.get_by_label(ROW).click_secondary();
    h.run_steps(3);
    press(&mut h, egui::accesskit::Role::Button, "Seat menu Delete");
    settle(&mut h, "deleted", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.is_empty())
    });
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::Z);
    settle(&mut h, "back", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
}

#[test]
fn an_assembly_of_assemblies_is_placed_through_the_file_dialog_three_levels_deep() {
    let mut h = window();
    // the third level: the plate with the post on it
    let stand = call(&h, "assembly.new", json!({}))["doc"].clone();
    plate_and_post(&mut h, Some(&stand));
    call(
        &h,
        "document.save",
        json!({"doc": stand, "path": "stand.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": stand, "discard": true}));
    // the second: two stands, the second 100 along y
    let pair = call(&h, "assembly.new", json!({}))["doc"].clone();
    call(
        &h,
        "assembly.place",
        json!({"doc": pair, "path": "stand.sforge", "grounded": true}),
    );
    call(
        &h,
        "assembly.place",
        json!({"doc": pair, "path": "stand.sforge", "position": [0, 100, 0], "grounded": true}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": pair, "path": "pair.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": pair, "discard": true}));
    // the first: empty, in front; Place, the file, Open
    call(&h, "assembly.new", json!({}));
    in_front(&mut h, 0);
    // (the ribbon's Place: the first button of that name)
    let at = h
        .get_all_by_role_and_label(egui::accesskit::Role::Button, "Place")
        .next()
        .unwrap()
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
    assert!(
        h.state().shell.picking.is_some(),
        "{}",
        h.state().shell.status
    );
    h.get_by_label("File pair.sforge").click();
    h.run_steps(3);
    let open = h
        .get_all_by_role_and_label(egui::accesskit::Role::Button, "Open")
        .last()
        .unwrap()
        .rect()
        .center();
    h.hover_at(open);
    h.step();
    h.drag_at(open);
    h.step();
    h.drop_at(open);
    h.run_steps(3);
    settle(&mut h, "the pair placed", |a| {
        a.shell.docs[a.shell.active]
            .bodies
            .iter()
            .any(|b| b.name == "pair:1")
    });
    h.run_steps(3);
    assert!(h.state().shell.picking.is_none());
    let i = h.state().shell.docs[h.state().shell.active]
        .assembly
        .clone()
        .unwrap();
    assert_eq!(i.components.len(), 1);
    assert!(
        i.components[0].file.ends_with("pair.sforge"),
        "{:?}",
        i.components[0].file
    );
    // two plates 80 x 60, 100 apart along y, each with a 40 high post on it 6 up
    let (lo, hi) = bounds(&h, "pair:1");
    let want_lo = [0.0, 0.0, 0.0];
    let want_hi = [80.0, 100.0 + 60.0, 6.0 + 40.0];
    for k in 0..3 {
        assert!(
            near(lo[k], want_lo[k]) && near(hi[k], want_hi[k]),
            "{lo:?} {hi:?}"
        );
    }
    // the parts list goes down the three levels
    let bom = call(&h, "assembly.bom", json!({"structured": true}));
    let items: Vec<&str> = bom["structured_rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["item"].as_str().unwrap())
        .collect();
    assert!(items.contains(&"1.1.2"), "{items:?}");
}

#[test]
fn a_beam_made_adaptive_in_its_dialog_fills_the_gap_between_two_walls() {
    let mut h = window();
    call(&h, "assembly.new", json!({}));
    for x in [0, 90] {
        call(
            &h,
            "assembly.place",
            json!({"path": "wall.sforge", "position": [x, 0, 0], "grounded": true}),
        );
    }
    call(
        &h,
        "assembly.place",
        json!({"path": "beam.sforge", "position": [20, 10, 10]}),
    );
    for (name, wall, at, end) in [("Left", "wall:1", 10, 0), ("Right", "wall:2", 0, 50)] {
        call(
            &h,
            "assembly.constrain",
            json!({"kind": "mate", "name": name,
                   "a": {"occurrence": wall, "face": {"near": [at, 20, 20]}},
                   "b": {"occurrence": "beam:1", "face": {"near": [end, 10, 10]}}}),
        );
    }
    in_front(&mut h, 3);
    press(&mut h, egui::accesskit::Role::Button, "Adaptive");
    let d = h.state().shell.dialog.as_ref().expect("the dialog");
    assert_eq!(d.spec.button, "Adaptive");
    choose(&mut h, "Part", "beam:1");
    type_into(&mut h, "Parameter the assembly may set", "len");
    settled_preview(&mut h);
    press(&mut h, egui::accesskit::Role::Button, "OK");
    // the gap between the walls: 90 less the first wall's 10
    settle(&mut h, "the beam fills the gap", |a| {
        a.shell.dialog.is_none()
            && a.shell.docs[a.shell.active].bodies.iter().any(|b| {
                b.name == "beam:1"
                    && sf_viewport::bounds_of(std::slice::from_ref(b))
                        .is_some_and(|(lo, hi)| near(lo[0], 10.0) && near(hi[0], 90.0))
            })
    });
    let i = h.state().shell.docs[h.state().shell.active]
        .assembly
        .clone()
        .unwrap();
    assert!(i.report.ok, "{:?}", i.report);
}
