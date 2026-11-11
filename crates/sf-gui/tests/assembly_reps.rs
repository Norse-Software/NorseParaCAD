#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Representations window and the Simplify dialog, used as a person uses them: the ribbon
//! button pressed with the pointer, a name typed and New, a value typed and Enter, a tick taken
//! off, a level chosen from a list; the dialog's preview and OK. The assembly: a plate (80 x 60 x
//! 6, a hole 6 across), a block (10 cube) on it, flush with the plate's side at 10, and a pin
//! (radius 4, 40 long) at x = 150. Every expected place is worked out here.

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
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-3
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

/// Open a drop-down list and press the entry in it (not a label of the same text elsewhere, such
/// as the component's line in the model tree).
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

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

fn type_enter(h: &mut Harness<'static, App>, label: &str, text: &str) {
    press(h, egui::accesskit::Role::TextInput, label);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

fn type_only(h: &mut Harness<'static, App>, label: &str, text: &str) {
    press(h, egui::accesskit::Role::TextInput, label);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-asmreps-gui-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    for (file, feats) in [
        (
            "plate",
            vec![
                json!({"kind": "box", "a": 80, "b": 60, "c": 6}),
                json!({"kind": "cylinder", "a": 3, "b": 8, "operation": "cut", "origin": [20, 30, -1]}),
            ],
        ),
        (
            "block",
            vec![json!({"kind": "box", "a": 10, "b": 10, "c": 10})],
        ),
        ("pin", vec![json!({"kind": "cylinder", "a": 4, "b": 40})]),
    ] {
        let d = call(&h, "part.new", json!({}))["doc"].clone();
        for f in feats {
            let mut a = f.clone();
            a["doc"] = d.clone();
            call(&h, "feature.add_primitive", a);
        }
        call(
            &h,
            "document.save",
            json!({"doc": d, "path": format!("{file}.sforge"), "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": d, "discard": true}));
    }
    call(&h, "assembly.new", json!({}));
    call(&h, "assembly.place", json!({"path": "plate.sforge"}));
    call(
        &h,
        "assembly.place",
        json!({"path": "block.sforge", "position": [5, 5, 20]}),
    );
    call(
        &h,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [150, 0, 0], "grounded": true}),
    );
    for (kind, a, b, off) in [
        (
            "mate",
            json!({"occurrence": "plate:1", "face": {"near": [5, 5, 6]}}),
            json!({"occurrence": "block:1", "face": {"near": [5, 5, 0]}}),
            "0",
        ),
        (
            "flush",
            json!({"occurrence": "plate:1", "face": {"near": [40, 0, 3]}}),
            json!({"occurrence": "block:1", "face": {"near": [5, 0, 5]}}),
            "0",
        ),
        (
            "flush",
            json!({"occurrence": "plate:1", "face": {"near": [0, 30, 3]}}),
            json!({"occurrence": "block:1", "face": {"near": [0, 5, 5]}}),
            "10",
        ),
    ] {
        call(
            &h,
            "assembly.constrain",
            json!({"kind": kind, "a": a, "b": b, "offset": off}),
        );
    }
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.bodies.len() == 3)
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h
}

fn body<'a>(h: &'a Harness<'static, App>, name: &str) -> Option<&'a sf_viewport::Body> {
    let a = h.state().shell.active;
    h.state().shell.docs[a]
        .bodies
        .iter()
        .find(|b| b.name == name)
}

fn low_x(h: &Harness<'static, App>, name: &str) -> Option<f64> {
    body(h, name).map(|b| sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap().0[0])
}

fn open_reps(h: &mut Harness<'static, App>, tab: &str) {
    press(h, egui::accesskit::Role::Button, "Representations");
    settle(h, "the list", |a| {
        a.shell
            .reps
            .as_ref()
            .is_some_and(|w| !w.list.is_null() && !w.info.is_null())
    });
    h.run_steps(2);
    let at = h.get_by_label(tab).rect().center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn new_rep(h: &mut Harness<'static, App>, name: &str, kind: &str) {
    type_only(h, "New representation name", name);
    press(h, egui::accesskit::Role::Button, "New representation");
    let (name, kind) = (name.to_owned(), kind.to_owned());
    settle(h, "the new one", move |a| {
        a.shell.reps.as_ref().is_some_and(|w| {
            !w.busy
                && w.list[kind.as_str()]
                    .as_array()
                    .is_some_and(|l| l.iter().any(|v| v["name"] == name.as_str()))
        })
    });
    h.run_steps(3);
}

#[test]
fn a_position_is_made_and_driven_from_the_window_and_master_puts_it_back() {
    let mut h = window();
    let x10 = low_x(&h, "block:1").unwrap();
    assert!(near(x10.abs(), 10.0), "{x10}");
    let way = x10 / 10.0;
    open_reps(&mut h, "Positions");
    new_rep(&mut h, "Open", "positions");
    type_enter(&mut h, "Value Flush:2", "30");
    settle(&mut h, "the block at 30", |a| {
        a.shell.docs[a.shell.active].bodies.iter().any(|b| {
            b.name == "block:1"
                && (sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap().0[0] - way * 30.0)
                    .abs()
                    < 1e-3
        })
    });
    press(&mut h, egui::accesskit::Role::Button, "Activate Master");
    settle(&mut h, "the block back", |a| {
        a.shell.docs[a.shell.active].bodies.iter().any(|b| {
            b.name == "block:1"
                && (sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap().0[0] - x10).abs()
                    < 1e-3
        })
    });
    let list = call(&h, "assembly.representation_list", json!({}));
    assert_eq!(list["positions"][0]["constraints"]["Flush:2"], "30");
    assert_eq!(list["active"]["position"], "Master");
}

#[test]
fn a_design_view_hides_the_plate_and_colours_the_block() {
    let mut h = window();
    open_reps(&mut h, "Design Views");
    new_rep(&mut h, "Inside", "design_views");
    press(&mut h, egui::accesskit::Role::CheckBox, "Shown plate:1");
    settle(&mut h, "the plate hidden", |a| {
        let d = &a.shell.docs[a.shell.active];
        d.bodies.len() == 2 && !d.bodies.iter().any(|b| b.name == "plate:1")
    });
    type_enter(&mut h, "Colour block:1", "#ff0000");
    settle(&mut h, "the block red", |a| {
        a.shell.docs[a.shell.active]
            .bodies
            .iter()
            .any(|b| b.name == "block:1" && b.colour == [255, 0, 0])
    });
    // the parts list still has the plate
    let bom = call(&h, "assembly.bom", json!({}));
    assert_eq!(bom["rows"].as_array().unwrap().len(), 3);
    press(&mut h, egui::accesskit::Role::Button, "Activate Master");
    settle(&mut h, "all shown", |a| {
        a.shell.docs[a.shell.active].bodies.len() == 3
    });
}

#[test]
fn a_level_of_detail_draws_the_pin_as_its_box() {
    let mut h = window();
    assert_eq!(body(&h, "pin:1").unwrap().faces.len(), 3);
    open_reps(&mut h, "Levels of Detail");
    new_rep(&mut h, "Light", "lods");
    choose(&mut h, "Level pin:1", "Box");
    settle(&mut h, "the pin a box", |a| {
        a.shell.docs[a.shell.active]
            .bodies
            .iter()
            .any(|b| b.name == "pin:1" && b.faces.len() == 6)
    });
    // the box of the pin: radius 4 round x = 150, 40 high
    let (lo, hi) =
        sf_viewport::bounds_of(std::slice::from_ref(body(&h, "pin:1").unwrap())).unwrap();
    for (got, want) in lo
        .iter()
        .chain(&hi)
        .zip([146.0, -4.0, 0.0, 154.0, 4.0, 40.0])
    {
        assert!(near(*got, want), "{lo:?} {hi:?}");
    }
    press(&mut h, egui::accesskit::Role::Button, "Close");
    assert!(h.state().shell.reps.is_none());
}

#[test]
fn simplify_previews_the_shell_and_keeps_it_as_the_level_of_detail() {
    let mut h = window();
    // the block stands 10 out from the plate's side, one way or the other
    let block = low_x(&h, "block:1").unwrap();
    press(&mut h, egui::accesskit::Role::Button, "Simplify");
    assert_eq!(
        h.state().shell.dialog.as_ref().unwrap().spec.button,
        "Simplify"
    );
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
    {
        let a = h.state().shell.active;
        let p = h.state().shell.docs[a].preview.as_ref().expect("a preview");
        assert_eq!(p.len(), 1, "one body stands for it all");
    }
    press(&mut h, egui::accesskit::Role::Button, "OK");
    settle(&mut h, "the simplified model", |a| {
        let d = &a.shell.docs[a.shell.active];
        d.bodies.len() == 1 && d.bodies[0].name == "Simplified model"
    });
    // the box of it all: from the plate's (or the block's) side, the pin to x = 154 and y = -4,
    // 40 high
    let (lo, hi) =
        sf_viewport::bounds_of(std::slice::from_ref(body(&h, "Simplified model").unwrap()))
            .unwrap();
    for (got, want) in lo
        .iter()
        .chain(&hi)
        .zip([block.min(0.0), -4.0, 0.0, 154.0, 60.0, 40.0])
    {
        assert!((got - want).abs() < 0.05, "{lo:?} {hi:?}");
    }
    let list = call(&h, "assembly.representation_list", json!({}));
    assert_eq!(list["active"]["lod"], "Simplified model");
}

#[test]
fn the_wheel_on_the_new_buttons_and_the_window_shows_their_long_tips() {
    let mut h = window();
    for label in ["Representations", "Simplify"] {
        let at = h
            .get_by_role_and_label(egui::accesskit::Role::Button, label)
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(4);
        let (short, long) = tip(label).unwrap();
        h.get_by_label(short);
        middle(&mut h, at);
        h.run_steps(4);
        h.get_by_label(long);
        h.hover_at(egui::pos2(5.0, 990.0));
        h.run_steps(4);
    }
    open_reps(&mut h, "Positions");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::Button, "New representation")
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(4);
    middle(&mut h, at);
    h.run_steps(4);
    h.get_by_label(tip("reps:New").unwrap().1);
}
