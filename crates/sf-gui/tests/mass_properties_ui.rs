#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Mass Properties window with real pointer events: the ribbon button opens it, the figures
//! are those worked out here (a box 40 x 30 x 20 as `Box` makes it), it follows a change of
//! material and of units, Copy as text puts them in the clipboard, and in an assembly the
//! selected component can be weighed alone.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-massui-{}-{n}", std::process::id()));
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
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}: {:?} {:?}",
            h.state().shell.status,
            h.state().shell.mass
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let v = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("gui", name, args);
    assert_eq!(v["ok"], json!(true), "{name}: {v}");
    v
}

/// Press and release on a widget; what was put in the clipboard meanwhile.
fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) -> Vec<String> {
    let mut copied = Vec::new();
    let mut frame = |h: &mut Harness<'static, App>| {
        h.step();
        for c in &h.output().platform_output.commands {
            if let egui::OutputCommand::CopyText(t) = c {
                copied.push(t.clone());
            }
        }
    };
    h.hover_at(at);
    frame(h);
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        frame(h);
    }
    for _ in 0..3 {
        frame(h);
    }
    copied
}

fn click(h: &mut Harness<'static, App>, role: Role, name: &str) -> Vec<String> {
    let at = h.get_by_role_and_label(role, name).rect().center();
    click_at(h, at)
}

/// The text of a row of the window that starts with this.
fn row(h: &Harness<'static, App>, name: &str) -> String {
    let r = h.state().shell.mass.result.as_ref().expect("an answer");
    r["display"]["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|x| x[0].as_str().unwrap().starts_with(name))
        .map(|x| x[1].as_str().unwrap().to_owned())
        .unwrap_or_else(|| panic!("no row {name}"))
}

fn shows(h: &Harness<'static, App>, text: &str) -> bool {
    h.query_by_role_and_label(Role::Label, text).is_some()
}

fn open(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 2;
    h.run_steps(3);
    let at = h
        .get_all_by_role_and_label(Role::Button, "Mass Properties")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .rect()
        .center();
    click_at(h, at);
}

fn answered(h: &mut Harness<'static, App>, after: u64) {
    settle(h, "an answer", |a| a.shell.mass.answers > after);
}

#[test]
fn the_window_weighs_the_part_follows_it_and_copies_it() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    open(&mut h);
    answered(&mut h, 0);
    // no material yet: 24 cm3 at the stand-in density, and it says so
    assert!(shows(&h, "Mass: 24 g"), "{:?}", h.state().shell.mass);
    assert!(shows(&h, "Centre of mass (mm): X 20   Y 15   Z 10"));
    let warning = h.state().shell.mass.warnings.join(" ");
    assert!(warning.contains("No material of its own") && warning.contains("not steel"));
    assert!(shows(&h, &h.state().shell.mass.warnings[0].clone()));

    // the material changes: the window follows without being asked
    call(&h, "part.set_material", json!({"material": "Steel, Mild"}));
    settle(&mut h, "steel", |a| {
        a.shell
            .mass
            .result
            .as_ref()
            .is_some_and(|r| r["material"] == json!("Steel, Mild"))
    });
    assert!(shows(&h, "Mass: 188.4 g"), "{}", row(&h, "Mass"));
    assert!(h.state().shell.mass.warnings.is_empty());
    // m (b² + c²) / 12
    let ixx = 24.0 * 7.85 * (900.0 + 400.0) / 12.0;
    assert!(
        row(&h, "About the centre of mass, moments").starts_with(&format!("Ixx {ixx:.0}   ")),
        "{}",
        row(&h, "About the centre of mass, moments")
    );

    // other units
    let before = h.state().shell.mass.answers;
    call(&h, "document.set_units", json!({"units": "cm"}));
    answered(&mut h, before);
    settle(&mut h, "centimetres", |a| {
        a.shell.mass.result.as_ref().unwrap()["units"] == json!("cm")
    });
    assert!(
        shows(&h, "Centre of mass (cm): X 2   Y 1.5   Z 1"),
        "{}",
        row(&h, "Centre")
    );

    let copied = click(&mut h, Role::Button, "Copy as text");
    assert_eq!(copied.len(), 1, "{copied:?}");
    assert!(copied[0].contains("Mass: 188.4 g"), "{}", copied[0]);
    assert!(
        copied[0].contains("Centre of mass (cm): X 2"),
        "{}",
        copied[0]
    );

    click(&mut h, Role::Button, "Close");
    assert!(!h.state().shell.mass.open);
    assert!(
        h.query_by_role_and_label(Role::Button, "Copy as text")
            .is_none()
    );

    // opened again, and Esc closes it
    open(&mut h);
    assert!(h.state().shell.mass.open);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(!h.state().shell.mass.open);
}

#[test]
fn an_empty_part_says_why_there_is_nothing_and_copy_is_greyed() {
    let mut h = window();
    open(&mut h);
    answered(&mut h, 0);
    assert!(shows(&h, "There is no solid to weigh."));
    assert!(
        h.get_by_role_and_label(Role::Button, "Copy as text")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn in_an_assembly_the_selected_component_can_be_weighed_alone() {
    let mut h = window();
    for (name, size) in [("plate", [80, 60, 6]), ("post", [10, 10, 40])] {
        let d = call(&h, "part.new", json!({}))["result"]["doc"].clone();
        call(
            &h,
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
        );
        call(
            &h,
            "part.set_material",
            json!({"doc": d, "material": "Steel, Mild"}),
        );
        call(
            &h,
            "document.save",
            json!({"doc": d, "path": format!("{name}.sforge"), "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": d, "discard": true}));
    }
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    for f in ["plate.sforge", "post.sforge"] {
        call(&h, "assembly.place", json!({"path": f}));
    }
    settle(&mut h, "both placed", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|x| x.components.len() == 2)
    });
    open(&mut h);
    answered(&mut h, 0);
    let plate = 28.8 * 7.85;
    let post = 4.0 * 7.85;
    settle(&mut h, "the whole", |a| {
        a.shell
            .mass
            .result
            .as_ref()
            .is_some_and(|r| (r["mass_g"].as_f64().unwrap() - plate - post).abs() < 1e-6)
    });
    // nothing selected: the box is greyed
    assert!(
        h.get_by_role_and_label(Role::CheckBox, "Selected components only")
            .accesskit_node()
            .is_disabled()
    );
    h.state_mut().shell.picked_component = Some("post:1".into());
    h.run_steps(3);
    click(&mut h, Role::CheckBox, "Selected components only");
    settle(&mut h, "the post", |a| {
        a.shell
            .mass
            .result
            .as_ref()
            .is_some_and(|r| (r["mass_g"].as_f64().unwrap() - post).abs() < 1e-6)
    });
    assert!(shows(&h, "Mass: 31.4 g"), "{}", row(&h, "Mass"));
}
