#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Change Size and Similar Part, used as a person uses them: the ribbon button pressed with the
//! pointer, the size picked from the list the session gives, the preview, OK; a similar part that
//! would not fit refused in the dialog with the reason. The bolt stands in the hole of a plate (40
//! x 40 x 10, hole at 20, 20); every expected box is worked out here from the standard's sizes.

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

fn dim(h: &Harness<'static, App>, kind: &str, size: &str, name: &str) -> f64 {
    call(h, "catalog.dimensions", json!({"kind": kind, "size": size}))["dimensions"][name]
        .as_f64()
        .unwrap()
}

/// The hexagon `s` across the flats (along Y; a flat is parallel to the plate's side), `2 s /
/// sqrt 3` across the corners (along X), the tip `length` under the plate's top, the head `k`
/// above it, centred on the hole.
fn hex_bolt_box(s: f64, k: f64, length: f64) -> ([f64; 3], [f64; 3]) {
    let e = 2.0 * s / 3f64.sqrt();
    (
        [20.0 - e / 2.0, 20.0 - s / 2.0, 10.0 - length],
        [20.0 + e / 2.0, 20.0 + s / 2.0, 10.0 + k],
    )
}

fn same_box(got: ([f64; 3], [f64; 3]), want: ([f64; 3], [f64; 3])) {
    for k in 0..3 {
        assert!(
            near(got.0[k], want.0[k]) && near(got.1[k], want.1[k]),
            "box {got:?}, want {want:?}"
        );
    }
}

/// A window on an assembly with the plate and an ISO 4017 M6x30 bolt in its hole.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-asmstd-gui-{}-{n}", std::process::id()));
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
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 40, "c": 10}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "cylinder", "a": 3.3, "b": 12, "operation": "cut", "origin": [20, 20, -1]}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": d, "path": "plate.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    let made = call(
        &h,
        "catalog.make",
        json!({"kind": "iso4017", "size": "M6", "length": 30, "path": "ISO 4017 M6x30.sforge"}),
    );
    call(
        &h,
        "document.close",
        json!({"doc": made["doc"], "discard": true}),
    );
    call(&h, "assembly.new", json!({}));
    call(&h, "assembly.place", json!({"path": "plate.sforge"}));
    call(
        &h,
        "assembly.place",
        json!({"path": "ISO 4017 M6x30.sforge", "position": [60, 0, 0]}),
    );
    let bolt = "ISO 4017 M6x30:1";
    let s6 = dim(&h, "iso4017", "M6", "s");
    for (kind, a, b) in [
        (
            "mate",
            json!({"occurrence": "plate:1", "face": {"near": [5, 5, 10]}}),
            json!({"occurrence": bolt, "face": {"near": [4.5, 0, 0]}}),
        ),
        (
            "mate",
            json!({"occurrence": "plate:1", "face": {"near": [23.3, 20, 5]}}),
            json!({"occurrence": bolt, "face": {"near": [3, 0, -15]}}),
        ),
        (
            "parallel",
            json!({"occurrence": "plate:1", "face": {"near": [20, 0, 5]}}),
            json!({"occurrence": bolt, "face": {"near": [0, s6 / 2.0, 2]}}),
        ),
    ] {
        call(
            &h,
            "assembly.constrain",
            json!({"kind": kind, "a": a, "b": b}),
        );
    }
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.bodies.len() == 2)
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

fn body_box(b: &sf_viewport::Body) -> ([f64; 3], [f64; 3]) {
    let (lo, hi) = sf_viewport::bounds_of(std::slice::from_ref(b)).unwrap();
    (lo, hi)
}

fn wait_sizes(h: &mut Harness<'static, App>) {
    settle(h, "the sizes", |a| {
        a.shell.dialog.as_ref().is_some_and(|d| {
            d.values
                .get("_sizes")
                .and_then(Value::as_array)
                .is_some_and(|l| !l.is_empty())
        })
    });
    h.run_steps(2);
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

#[test]
fn the_bolt_is_made_m8_from_the_change_size_dialog_and_stands_in_the_hole() {
    let mut h = window();
    let (s8, k8) = (dim(&h, "iso4017", "M8", "s"), dim(&h, "iso4017", "M8", "k"));
    press(&mut h, egui::accesskit::Role::Button, "Change Size");
    assert!(h.state().shell.dialog.is_some(), "the dialog is open");
    choose(&mut h, "Standard part", "ISO 4017 M6x30:1");
    wait_sizes(&mut h);
    choose(&mut h, "New size", "M8");
    settled_preview(&mut h);
    // the preview has the M8 where the constraints hold it
    {
        let a = h.state().shell.active;
        let moved = h.state().shell.docs[a].preview.as_ref().expect("a preview");
        let b = moved
            .iter()
            .find(|b| b.name.starts_with("ISO 4017 M8x30"))
            .unwrap_or_else(|| {
                panic!(
                    "no M8 in the preview: {:?}",
                    moved.iter().map(|b| &b.name).collect::<Vec<_>>()
                )
            });
        same_box(body_box(b), hex_bolt_box(s8, k8, 30.0));
    }
    press(&mut h, egui::accesskit::Role::Button, "OK");
    settle(&mut h, "the new size", |a| {
        a.shell.docs[a.shell.active]
            .bodies
            .iter()
            .any(|b| b.name == "ISO 4017 M8x30:1")
    });
    h.run_steps(3);
    let a = h.state().shell.active;
    let b = h.state().shell.docs[a]
        .bodies
        .iter()
        .find(|b| b.name == "ISO 4017 M8x30:1")
        .unwrap();
    same_box(body_box(b), hex_bolt_box(s8, k8, 30.0));
    // the same through the agent's eyes
    let info = call(&h, "assembly.info", json!({}));
    assert_eq!(info["report"]["ok"], json!(true), "{info}");
}

#[test]
fn a_similar_part_that_would_not_fit_is_refused_in_the_dialog_with_the_reason() {
    let mut h = window();
    press(&mut h, egui::accesskit::Role::Button, "Similar Part");
    choose(&mut h, "Standard part", "ISO 4017 M6x30:1");
    wait_sizes(&mut h);
    choose(
        &mut h,
        "Part to put in its place",
        "ISO 4762 Socket head cap screw",
    );
    settle(&mut h, "the refusal", |a| {
        a.shell
            .dialog
            .as_ref()
            .and_then(|d| d.error.as_deref())
            .is_some_and(|e| e.contains("Parallel:1"))
    });
    h.run_steps(2);
    let e = h
        .state()
        .shell
        .dialog
        .as_ref()
        .unwrap()
        .error
        .clone()
        .unwrap();
    assert!(e.contains("Nothing was changed"), "{e}");
    press(&mut h, egui::accesskit::Role::Button, "Cancel");
    assert!(h.state().shell.dialog.is_none());
    // the bolt is as it was
    let a = h.state().shell.active;
    assert!(
        h.state().shell.docs[a]
            .bodies
            .iter()
            .any(|b| b.name == "ISO 4017 M6x30:1")
    );
}

#[test]
fn the_wheel_on_the_new_buttons_shows_their_long_tips() {
    let mut h = window();
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    for label in ["Change Size", "Similar Part"] {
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
}
