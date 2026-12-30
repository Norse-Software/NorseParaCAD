#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Patterns, copies, mirror images, replaced files and joints of an assembly, made with the mouse
//! and the keyboard in the windows and the left panel. What is seen is compared with what the
//! session says, and the positions with what the geometry gives, worked out here from the formulas.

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

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-ops-{}-{n}", std::process::id()));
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
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

#[track_caller]
fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for {what}; the status says: {}; {}",
            h.state().shell.status,
            h.state().shell.ops.pattern_note
        );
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

/// A part saved in the project: a primitive and, if wanted, more of them.
fn save_part(h: &Harness<'static, App>, file: &str, first: Value, more: &[Value]) {
    let d = call(h, "part.new", json!({}))["result"]["doc"].clone();
    for (n, mut p) in std::iter::once(first)
        .chain(more.iter().cloned())
        .enumerate()
    {
        p["doc"] = d.clone();
        let r = call(h, "feature.add_primitive", p);
        assert_eq!(r["ok"], json!(true), "{n}: {r}");
    }
    let r = call(
        h,
        "document.save",
        json!({"doc": d, "path": file, "overwrite": true}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    call(h, "document.close", json!({"doc": d, "discard": true}));
}

fn new_assembly(h: &mut Harness<'static, App>) {
    call(h, "assembly.new", json!({}));
    settle(h, "the assembly", |a| {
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
}

#[track_caller]
fn wait_components(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the components", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components.len() == n)
    });
    h.run_steps(3);
}

/// A window on a session with a plate 80 x 60 x 6 (held) and a post 6 x 6 x 40 placed, both at the
/// origin, in an assembly.
fn assembly_window() -> Harness<'static, App> {
    let mut h = window();
    save_part(
        &h,
        "plate.sforge",
        json!({"kind": "box", "a": 80, "b": 60, "c": 6}),
        &[],
    );
    save_part(
        &h,
        "post.sforge",
        json!({"kind": "box", "a": 6, "b": 6, "c": 40}),
        &[],
    );
    new_assembly(&mut h);
    // both at the origin on purpose: a Place with no position puts the new one beside the others
    for f in ["plate.sforge", "post.sforge"] {
        call(
            &h,
            "assembly.place",
            json!({"path": f, "position": [0, 0, 0]}),
        );
    }
    wait_components(&mut h, 2);
    h
}

fn info(h: &Harness<'static, App>) -> sf_bridge::AssemblyInfo {
    let a = h.state().shell.active;
    h.state().shell.docs[a]
        .assembly
        .clone()
        .expect("an assembly")
}

/// What the session says about the assembly (positions, boxes, joints).
fn session_info(h: &Harness<'static, App>) -> Value {
    let r = call(h, "assembly.info", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    r["result"].clone()
}

/// The box of a component as the session reports it.
fn box_of(h: &Harness<'static, App>, name: &str) -> ([f64; 3], [f64; 3]) {
    let s = session_info(h);
    let o = s["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == name)
        .unwrap()
        .clone();
    let g = |k: &str, i: usize| o["bbox"][k][i].as_f64().unwrap();
    (
        [g("min", 0), g("min", 1), g("min", 2)],
        [g("max", 0), g("max", 1), g("max", 2)],
    )
}

fn position_of(h: &Harness<'static, App>, name: &str) -> [f64; 3] {
    info(h)
        .components
        .into_iter()
        .find(|c| c.name == name)
        .unwrap_or_else(|| panic!("no {name}"))
        .position
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

/// Bring a control that is below the fold of the panel into view.
fn reveal(h: &mut Harness<'static, App>, role: egui::accesskit::Role, label: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run_steps(3);
}

/// Let the session answer anything that was asked of it.
fn wait_a_while(h: &mut Harness<'static, App>) {
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    reveal(h, egui::accesskit::Role::Button, label);
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    reveal(h, egui::accesskit::Role::CheckBox, label);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn click_model(h: &mut Harness<'static, App>, p: [f64; 3]) {
    let a = h.state().shell.active;
    let rect = h.state().shell.viewport_rects[&a];
    let cam = h.state().shell.docs[a].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .unwrap();
    click(h, egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32));
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    reveal(h, egui::accesskit::Role::TextInput, label);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    if text.is_empty() {
        h.key_press(egui::Key::Backspace);
        h.run_steps(3);
        return;
    }
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn type_and_enter(h: &mut Harness<'static, App>, label: &str, text: &str) {
    type_in(h, label, text);
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
}

/// Pick an entry of a drop-down list.
fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reveal(h, egui::accesskit::Role::ComboBox, list);
    let combo = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .rect();
    click(h, combo.center());
    // the entry in the list's own pop-up: the one nearest under the box (the panel on the left
    // and the tabs below have names of their own)
    let target = h
        .get_all_by_label(entry)
        .filter(|n| n.rect().top() >= combo.top())
        .min_by(|a, b| {
            let d = |n: &egui_kittest::Node<'_>| n.rect().center().distance(combo.left_bottom());
            d(a).total_cmp(&d(b))
        })
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .rect()
        .center();
    click(h, target);
}

fn ok(h: &mut Harness<'static, App>) {
    press(h, "OK");
}

fn drag_slider(h: &mut Harness<'static, App>, label: &str, to_end: bool) {
    reveal(h, egui::accesskit::Role::Slider, label);
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Slider, label)
        .rect();
    let from = r.left_center() + egui::vec2(4.0, 0.0);
    let to = if to_end {
        r.right_center() + egui::vec2(60.0, 0.0)
    } else {
        r.left_center() - egui::vec2(60.0, 0.0)
    };
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    // through some places on the way, each with time for the session to answer
    for k in 1..=4 {
        h.hover_at(from + (to - from) * (k as f32 / 5.0));
        for _ in 0..6 {
            std::thread::sleep(Duration::from_millis(15));
            h.step();
        }
    }
    h.hover_at(to);
    h.step();
    h.drop_at(to);
    h.run_steps(3);
}

/// The labels of the undo steps the session has, oldest first.
fn undo_steps(h: &Harness<'static, App>) -> Vec<String> {
    call(h, "session.history", json!({}))["result"]["undo"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| l.as_str().unwrap().to_owned())
        .collect()
}

fn wait_joint(h: &mut Harness<'static, App>, value: f64) {
    settle(h, &format!("the joint at {value}"), |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| {
                i.joints
                    .first()
                    .is_some_and(|j| (j.value - value).abs() < 1e-6)
            })
    });
    h.run_steps(5);
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn disabled(h: &Harness<'static, App>, role: egui::accesskit::Role, label: &str) -> bool {
    h.get_by_role_and_label(role, label)
        .accesskit_node()
        .is_disabled()
}

fn has_text(h: &Harness<'static, App>, part: &str) -> bool {
    h.query_all_by_label_contains(part).next().is_some()
}

fn open_pattern(h: &mut Harness<'static, App>, component: &str) {
    button(h, 1, "Pattern");
    choose(h, "Component to repeat", component);
}

// ------------------------------------------------------------------ patterns

#[test]
fn a_circular_pattern_is_made_edited_suppressed_and_removed_from_the_window_and_the_list() {
    let mut h = assembly_window();
    open_pattern(&mut h, "post:1");
    choose(&mut h, "Kind of pattern", "Circular (round an axis)");
    type_in(&mut h, "Count", "6");
    type_in(&mut h, "Axis point X", "40");
    type_in(&mut h, "Axis point Y", "30");
    ok(&mut h);
    wait_components(&mut h, 7);
    let names: Vec<String> = info(&h).components.iter().map(|c| c.name.clone()).collect();
    for n in 1..=6 {
        assert!(names.contains(&format!("post:{n}")), "{names:?}");
    }
    // the post stood at the origin: 50 from the axis through (40, 30) (a 3-4-5 triangle) at the
    // angle atan2(-30, -40); the others are a sixth of a turn on from it, each from the one before
    let a0 = (-30.0_f64).atan2(-40.0);
    for k in 0..6 {
        let a = a0 + f64::from(k) * std::f64::consts::TAU / 6.0;
        let want = [40.0 + 50.0 * a.cos(), 30.0 + 50.0 * a.sin(), 0.0];
        let got = position_of(&h, &format!("post:{}", k + 1));
        assert!(
            (0..3).all(|i| near(got[i], want[i])),
            "post:{}: {got:?} against {want:?}",
            k + 1
        );
    }
    // the list says what the pattern is, and the copies are tagged
    h.get_by_label("Pattern:1: post:1 x 6");
    h.get_by_label("post:3  (pattern copy)");
    assert_eq!(info(&h).patterns[0].instances, 6);
    // a copy is held by its pattern: Grounded and Remove are off, with the reason on hover
    assert!(disabled(
        &h,
        egui::accesskit::Role::CheckBox,
        "post:3 grounded"
    ));
    assert!(disabled(&h, egui::accesskit::Role::Button, "Remove post:3"));
    assert!(!disabled(
        &h,
        egui::accesskit::Role::CheckBox,
        "post:1 grounded"
    ));
    assert!(!disabled(
        &h,
        egui::accesskit::Role::Button,
        "Remove post:1"
    ));
    // (the session would refuse them anyway: if a command went, its answer is in the status line)
    let before = h.state().shell.status.clone();
    for (role, label) in [
        (egui::accesskit::Role::CheckBox, "post:3 grounded"),
        (egui::accesskit::Role::Button, "Remove post:3"),
    ] {
        reveal(&mut h, role, label);
        let at = h.get_by_role_and_label(role, label).rect().center();
        click(&mut h, at);
    }
    wait_a_while(&mut h);
    assert_eq!(
        info(&h).components.len(),
        7,
        "a click on a disabled button does nothing"
    );
    assert_eq!(
        h.state().shell.status,
        before,
        "no command was given for a copy"
    );
    assert!(
        info(&h)
            .components
            .iter()
            .all(|c| !c.grounded || c.name == "plate:1"),
        "a click on a disabled box does nothing"
    );
    // a copy cannot be replaced on its own: the Replace window lists the others only
    button(&mut h, 1, "Replace");
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Component to replace")
        .click();
    h.run_steps(3);
    assert!(
        h.query_all_by_label("post:2").next().is_none(),
        "the copies are not listed"
    );
    assert!(h.query_all_by_label("post:1").count() >= 2, "the source is");
    press(&mut h, "Cancel");
    // edit the count to 4: the last two copies go, the others are on a quarter turn from each other
    press(&mut h, "Edit Pattern:1");
    assert_eq!(
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Pattern:1 Count")
            .value()
            .as_deref(),
        Some("6")
    );
    type_in(&mut h, "Pattern:1 Count", "4");
    press(&mut h, "Apply Pattern:1");
    wait_components(&mut h, 5);
    h.get_by_label("Pattern:1: post:1 x 4");
    for k in 0..4 {
        let a = a0 + f64::from(k) * std::f64::consts::TAU / 4.0;
        let want = [40.0 + 50.0 * a.cos(), 30.0 + 50.0 * a.sin()];
        let got = position_of(&h, &format!("post:{}", k + 1));
        assert!(
            near(got[0], want[0]) && near(got[1], want[1]),
            "{got:?} {want:?}"
        );
    }
    assert!(info(&h).components.iter().all(|c| c.name != "post:5"));
    // suppressed: the copies are left out of the picture, the pattern is kept
    let bodies = |h: &Harness<'static, App>| {
        let a = h.state().shell.active;
        h.state().shell.docs[a]
            .bodies
            .iter()
            .filter(|b| b.name.starts_with("post:"))
            .count()
    };
    assert_eq!(bodies(&h), 4);
    tick(&mut h, "Pattern:1 suppressed");
    settle(&mut h, "the copies suppressed", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.patterns[0].suppressed)
    });
    h.run_steps(5);
    let i = info(&h);
    assert!(
        i.components
            .iter()
            .filter(|c| c.name != "post:1" && c.name != "plate:1")
            .all(|c| c.suppressed),
        "{:?}",
        i.components
    );
    assert!(
        !i.components
            .iter()
            .find(|c| c.name == "post:1")
            .unwrap()
            .suppressed
    );
    assert_eq!(bodies(&h), 1, "the copies are not drawn");
    // and back
    tick(&mut h, "Pattern:1 suppressed");
    settle(&mut h, "the copies back", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| !i.patterns[0].suppressed)
    });
    h.run_steps(5);
    assert_eq!(bodies(&h), 4);
    // remove: the copies go with it, the source stays
    press(&mut h, "Remove Pattern:1");
    wait_components(&mut h, 2);
    assert!(info(&h).patterns.is_empty());
    h.get_by_label("None yet. Use Pattern to repeat a component.");
    assert_eq!(
        info(&h)
            .components
            .iter()
            .map(|c| c.name.as_str())
            .collect::<Vec<_>>(),
        ["plate:1", "post:1"]
    );
}

#[test]
fn a_rectangular_pattern_of_three_by_two_is_laid_out_on_the_grid_and_a_second_one_is_refused() {
    let mut h = assembly_window();
    open_pattern(&mut h, "post:1");
    // (the window starts rectangular, in +X and +Y)
    type_in(&mut h, "Count 1", "3");
    type_in(&mut h, "Spacing 1 (mm)", "30");
    type_in(&mut h, "Count 2", "2");
    type_in(&mut h, "Spacing 2 (mm)", "25");
    ok(&mut h);
    wait_components(&mut h, 7);
    let mut got: Vec<[i64; 3]> = (1..=6)
        .map(|n| position_of(&h, &format!("post:{n}")).map(|v| v.round() as i64))
        .collect();
    got.sort_unstable();
    // three along x at 0, 30, 60 and two along y at 0, 25
    assert_eq!(
        got,
        [
            [0, 0, 0],
            [0, 25, 0],
            [30, 0, 0],
            [30, 25, 0],
            [60, 0, 0],
            [60, 25, 0]
        ]
    );
    h.get_by_label("Pattern:1: post:1 x 6");
    // the same component again: the session says no, and the window says why
    open_pattern(&mut h, "post:1");
    ok(&mut h);
    settle(&mut h, "the refusal", |a| {
        a.shell.ops.win.as_ref().is_some_and(|w| w.error.is_some())
    });
    h.run_steps(3);
    assert!(
        has_text(&h, "already has the pattern"),
        "the window says why"
    );
    assert_eq!(info(&h).components.len(), 7);
    // the direction can be chosen: the grid along -Y and +Z
    press(&mut h, "Cancel");
    press(&mut h, "Remove Pattern:1");
    wait_components(&mut h, 2);
    open_pattern(&mut h, "post:1");
    type_in(&mut h, "Count 1", "2");
    type_in(&mut h, "Spacing 1 (mm)", "10");
    choose(&mut h, "Direction 1", "-Y");
    ok(&mut h);
    wait_components(&mut h, 3);
    assert_eq!(
        position_of(&h, "post:2").map(|v| v.round() as i64),
        [0, -10, 0]
    );
}

#[test]
fn the_pattern_window_asks_for_what_is_missing_before_it_gives_the_command() {
    let mut h = assembly_window();
    open_pattern(&mut h, "post:1");
    type_in(&mut h, "Spacing 1 (mm)", "");
    h.run_steps(2);
    assert!(
        disabled(&h, egui::accesskit::Role::Button, "OK"),
        "a spacing is needed for three in a row"
    );
    h.get_by_label("Give the spacing along the first direction.");
    type_in(&mut h, "Spacing 1 (mm)", "12");
    type_in(&mut h, "Count 1", "x");
    h.run_steps(2);
    assert!(disabled(&h, egui::accesskit::Role::Button, "OK"));
    h.get_by_label("The first count needs a whole number.");
    type_in(&mut h, "Count 1", "2");
    assert!(!disabled(&h, egui::accesskit::Role::Button, "OK"));
    // cancel gives nothing
    press(&mut h, "Cancel");
    assert!(h.state().shell.ops.win.is_none());
    assert_eq!(info(&h).components.len(), 2);
    assert!(info(&h).patterns.is_empty());
}

// ------------------------------------------------------------------ copy and mirror

#[test]
fn a_component_is_copied_with_an_offset_and_the_copies_are_plain_components() {
    let mut h = assembly_window();
    button(&mut h, 1, "Copy");
    choose(&mut h, "Component to copy", "post:1");
    type_in(&mut h, "Offset X", "10");
    type_in(&mut h, "Offset Y", "20");
    type_in(&mut h, "Offset Z", "5");
    type_in(&mut h, "Number of copies", "2");
    ok(&mut h);
    wait_components(&mut h, 4);
    // each copy is one more step on: (10, 20, 5) and (20, 40, 10) from the origin
    assert_eq!(
        position_of(&h, "post:2").map(|v| v.round() as i64),
        [10, 20, 5]
    );
    assert_eq!(
        position_of(&h, "post:3").map(|v| v.round() as i64),
        [20, 40, 10]
    );
    assert_eq!(
        position_of(&h, "post:1").map(|v| v.round() as i64),
        [0, 0, 0]
    );
    // they are not a pattern's copies: no tag, and the boxes can be ticked
    assert!(info(&h).patterns.is_empty());
    assert!(!has_text(&h, "(pattern copy)"));
    assert!(!disabled(
        &h,
        egui::accesskit::Role::CheckBox,
        "post:2 grounded"
    ));
    assert!(
        h.state().shell.ops.win.is_none(),
        "the window closes when it is done"
    );
}

#[test]
fn a_copy_by_nothing_is_refused_and_the_window_says_so() {
    let mut h = assembly_window();
    button(&mut h, 1, "Copy");
    choose(&mut h, "Component to copy", "post:1");
    ok(&mut h);
    settle(&mut h, "the refusal", |a| {
        a.shell.ops.win.as_ref().is_some_and(|w| w.error.is_some())
    });
    h.run_steps(3);
    assert!(has_text(&h, "on top of the original"));
    assert_eq!(info(&h).components.len(), 2);
}

#[test]
fn a_component_is_mirrored_across_a_plane_and_the_mirror_image_says_so() {
    let mut h = assembly_window();
    button(&mut h, 1, "Mirror Parts");
    tick(&mut h, "Mirror post:1");
    choose(&mut h, "Mirror plane", "YZ plane");
    ok(&mut h);
    wait_components(&mut h, 3);
    h.get_by_label("post:2  (mirrored)");
    assert!(
        info(&h)
            .components
            .iter()
            .any(|c| c.name == "post:2" && c.mirrored)
    );
    // the post stood in x 0..6: its image across x = 0 is in x -6..0, the same in y and z
    let (lo, hi) = box_of(&h, "post:2");
    assert!(near(lo[0], -6.0) && near(hi[0], 0.0), "{lo:?} {hi:?}");
    assert!(near(lo[1], 0.0) && near(hi[1], 6.0));
    assert!(near(lo[2], 0.0) && near(hi[2], 40.0));
    // across the plane x = 10: 2 * 10 - (0..6) = 14..20
    button(&mut h, 1, "Mirror Parts");
    tick(&mut h, "Mirror post:1");
    // (the window starts with the YZ plane)
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "Mirror plane");
    type_in(&mut h, "Distance of the plane from the origin (mm)", "10");
    ok(&mut h);
    wait_components(&mut h, 4);
    let (lo, hi) = box_of(&h, "post:3");
    assert!(near(lo[0], 14.0) && near(hi[0], 20.0), "{lo:?} {hi:?}");
    // nothing ticked (nothing is selected): it asks to tick, and gives no command
    button(&mut h, 1, "Mirror Parts");
    assert!(disabled(&h, egui::accesskit::Role::Button, "OK"));
    h.get_by_label("Tick the components to mirror.");
    press(&mut h, "Cancel");
}

// ------------------------------------------------------------------ replace

#[test]
fn a_component_is_replaced_by_another_file_and_the_constraint_that_cannot_stay_is_listed() {
    let mut h = assembly_window();
    // a sphere has one face, which is not a flat one
    save_part(&h, "block.sforge", json!({"kind": "sphere", "a": 10}), &[]);
    let r = call(
        &h,
        "assembly.constrain",
        json!({"kind": "mate",
        "a": {"occurrence": "plate:1", "face": {"where": {"facing": "top"}}},
        "b": {"occurrence": "post:1", "face": {"where": {"facing": "bottom"}}}}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the mate", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    button(&mut h, 1, "Replace");
    choose(&mut h, "Component to replace", "post:1");
    // nothing chosen yet: it says what it needs
    assert!(disabled(&h, egui::accesskit::Role::Button, "OK"));
    h.get_by_label("Choose the file to put in its place.");
    type_in(&mut h, "New file", "block.sforge");
    ok(&mut h);
    settle(&mut h, "the swap", |a| {
        a.shell
            .ops
            .win
            .as_ref()
            .is_some_and(|w| w.done.is_some() || w.error.is_some())
    });
    h.run_steps(5);
    h.get_by_label("Replaced: post:1.");
    settle(&mut h, "the new file", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| {
                i.components
                    .iter()
                    .any(|c| c.name == "post:1" && c.file == "block.sforge")
                    && i.constraints.iter().all(|c| c.suppressed)
            })
    });
    h.run_steps(3);
    // the window stays and lists the constraint that lost its face
    assert!(
        has_text(&h, "Constraint `Mate:1` was suppressed"),
        "the broken list"
    );
    let i = info(&h);
    assert_eq!(
        i.components
            .iter()
            .find(|c| c.name == "post:1")
            .unwrap()
            .file,
        "block.sforge"
    );
    assert!(i.constraints[0].suppressed);
    // the same file in all places, from one open file to another; the constraints are dropped
    press(&mut h, "Cancel");
    button(&mut h, 1, "Replace All");
    type_in(&mut h, "File that is replaced", "block.sforge");
    type_in(&mut h, "File that takes its place", "post.sforge");
    // unticked: they are not kept
    tick(&mut h, "Keep the constraints");
    ok(&mut h);
    settle(&mut h, "all replaced", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| {
                i.components
                    .iter()
                    .any(|c| c.name == "post:1" && c.file == "post.sforge")
            })
    });
    h.run_steps(3);
    h.get_by_label("Replaced: post:1.");
    assert!(info(&h).constraints.is_empty(), "dropped, not kept");
    // a file that is not there: the session's words
    type_in(&mut h, "File that is replaced", "nothing-here.sforge");
    ok(&mut h);
    settle(&mut h, "the refusal", |a| {
        a.shell.ops.win.as_ref().is_some_and(|w| w.error.is_some())
    });
    h.run_steps(3);
    assert!(has_text(&h, "nothing-here.sforge"));
}

#[test]
fn the_file_of_a_replacement_is_chosen_from_the_documents_that_are_open() {
    let mut h = assembly_window();
    save_part(&h, "block.sforge", json!({"kind": "sphere", "a": 10}), &[]);
    // open the block: it is listed by its name
    call(&h, "document.open", json!({"path": "block.sforge"}));
    settle(&mut h, "the block", |a| {
        a.shell.docs.iter().any(|d| {
            d.path
                .as_deref()
                .is_some_and(|p| p.ends_with("block.sforge"))
        })
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(5);
    button(&mut h, 1, "Replace");
    choose(&mut h, "Component to replace", "post:1");
    choose(&mut h, "New file: an open document", "block.sforge");
    let typed = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "New file")
        .value()
        .unwrap_or_default();
    assert!(typed.ends_with("block.sforge"), "{typed}");
    ok(&mut h);
    settle(&mut h, "the swap", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| {
                i.components
                    .iter()
                    .any(|c| c.name == "post:1" && c.file.ends_with("block.sforge"))
            })
    });
}

// ------------------------------------------------------------------ joints

/// A pin (held) and a lever, in an assembly: the lever has a round boss of radius 8 on a bar 60 x
/// 10 x 5 (the bar from x = 0 to 60, the boss round the origin), and stands off the pin a little.
fn joint_window() -> Harness<'static, App> {
    let mut h = window();
    save_part(
        &h,
        "pin.sforge",
        json!({"kind": "cylinder", "a": 4, "b": 40}),
        &[],
    );
    save_part(
        &h,
        "lever.sforge",
        json!({"kind": "cylinder", "a": 8, "b": 5}),
        &[json!({"a": 60, "b": 10, "c": 5, "origin": [0, -5, 0]})],
    );
    new_assembly(&mut h);
    call(
        &h,
        "assembly.place",
        json!({"path": "pin.sforge", "position": [0, 0, 0]}),
    );
    call(
        &h,
        "assembly.place",
        json!({"path": "lever.sforge", "position": [-3, 2, 10]}),
    );
    wait_components(&mut h, 2);
    // seen from the front (looking along +y), everything fitted
    h.state_mut().shell.ribbon_tab = 4;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Front")
        .next()
        .unwrap()
        .click();
    h.run_steps(5);
    fit(&mut h);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h
}

/// A point of a component, in the world, from its reported placement (Rodrigues' formula).
fn world_point(o: &Value, p: [f64; 3]) -> [f64; 3] {
    let axis = [0, 1, 2].map(|k| o["placement"]["rotation"]["axis"][k].as_f64().unwrap());
    let th = o["placement"]["rotation"]["angle_deg"]
        .as_f64()
        .unwrap()
        .to_radians();
    let (s, c) = th.sin_cos();
    let d = axis[0] * p[0] + axis[1] * p[1] + axis[2] * p[2];
    let cross = [
        axis[1] * p[2] - axis[2] * p[1],
        axis[2] * p[0] - axis[0] * p[2],
        axis[0] * p[1] - axis[1] * p[0],
    ];
    let pos = [0, 1, 2].map(|k| o["placement"]["position"][k].as_f64().unwrap());
    [0, 1, 2].map(|k| p[k] * c + cross[k] * s + axis[k] * d * (1.0 - c) + pos[k])
}

fn lever_tip(h: &Harness<'static, App>) -> [f64; 3] {
    let s = session_info(h);
    let o = s["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "lever:1")
        .unwrap();
    // the middle of the bar's far end: 50 from the boss axis, in the middle of the bar's height
    world_point(o, [50.0, 0.0, 2.5])
}

fn joint_value(h: &Harness<'static, App>) -> Option<f64> {
    info(h).joints.first().map(|j| j.value)
}

#[test]
fn a_hinge_is_made_by_clicking_two_round_faces_and_the_slider_swings_the_lever() {
    let mut h = joint_window();
    // the joint window: a click in the view now names the face, as in the Mate window
    press(&mut h, "Joint");
    choose(&mut h, "Kind of joint", "Revolute");
    click_model(&mut h, [0.0, -4.0, 30.0]);
    press(
        &mut h,
        "Use the selected face or edge for First face or edge (stays)",
    );
    click_model(&mut h, [-3.0, -6.0, 12.5]);
    press(
        &mut h,
        "Use the selected face or edge for Second face or edge (moves)",
    );
    assert!(h.state().shell.ops.win.is_some());
    type_in(&mut h, "Lowest value (degrees)", "0");
    type_in(&mut h, "Highest value (degrees)", "90");
    ok(&mut h);
    settle(&mut h, "the joint", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.joints.len() == 1)
    });
    settle(&mut h, "the list of joints", |a| {
        !a.shell.ops.joint_rows.is_empty()
    });
    h.run_steps(5);
    assert!(h.state().shell.ops.win.is_none());
    // the line says what the joint is: a pin in a hole turns, and only turns
    h.get_by_label("Revolute: pin:1 <-> lever:1, 0 deg, 1 dof");
    let j = &info(&h).joints[0];
    assert_eq!(
        (j.kind.as_str(), j.name.as_str()),
        ("revolute", "Revolute:1")
    );
    // made: the lever's boss is on the pin, so its bar lies along +x from the axis
    let tip = lever_tip(&h);
    assert!(
        near(tip[0], 50.0) && near(tip[1], 0.0) && near(tip[2], 12.5),
        "{tip:?}"
    );
    // the slider all the way to the right end of its range: 90 degrees, a quarter turn
    // counter-clockwise about +z: the tip 50 along x is 50 along y
    let steps_before = undo_steps(&h);
    let sent_before = h.state().shell.ops.drive.sent;
    drag_slider(&mut h, "Revolute:1 angle", true);
    settle(&mut h, "ninety degrees", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| {
                i.joints
                    .first()
                    .is_some_and(|j| (j.value - 90.0).abs() < 1e-6)
            })
    });
    h.run_steps(5);
    let tip = lever_tip(&h);
    assert!(
        near(tip[0], 0.0) && near(tip[1], 50.0) && near(tip[2], 12.5),
        "{tip:?}"
    );
    h.get_by_label("Revolute: pin:1 <-> lever:1, 90 deg, 1 dof");
    // the drag was several commands and is one undo step: one Undo is back where it began
    // (real-window run, 22 Dec 2026: it left one step for every value on the way)
    settle(&mut h, "the end of the drag", |a| {
        !a.shell.ops.drive.grouped && !a.shell.ops.drive.inflight
    });
    assert!(h.state().shell.ops.drive.sent > sent_before + 1);
    let steps = undo_steps(&h);
    assert_eq!(steps.len(), steps_before.len() + 1, "{steps:?}");
    assert_eq!(steps.last().unwrap(), "Drive Revolute:1");
    assert_eq!(call(&h, "session.undo", json!({}))["ok"], json!(true));
    wait_joint(&mut h, 0.0);
    assert_eq!(call(&h, "session.redo", json!({}))["ok"], json!(true));
    wait_joint(&mut h, 90.0);
    // the bar lay in x -8..60 and y -8..8 (the boss is the wider); a quarter turn: x -8..8, y -8..60
    let s = session_info(&h);
    let o = s["occurrences"]
        .as_array()
        .unwrap()
        .iter()
        .find(|o| o["name"] == "lever:1")
        .unwrap();
    let g = |k: &str, i: usize| o["bbox"][k][i].as_f64().unwrap();
    assert!(near(g("min", 0), -8.0) && near(g("max", 0), 8.0), "{o}");
    assert!(near(g("min", 1), -8.0) && near(g("max", 1), 60.0), "{o}");
    // the session is asked one thing at a time: a second value asked for while it is busy waits,
    // and goes when the first is answered (the last value asked for wins)
    let sent = h.state().shell.ops.drive.sent;
    {
        let shell = &mut h.state_mut().shell;
        shell.ops.drive.want = Some(("Revolute:1".into(), 10.0, None));
        shell.ops_drive_tick();
        shell.ops.drive.want = Some(("Revolute:1".into(), 20.0, None));
        shell.ops_drive_tick();
        assert_eq!(shell.ops.drive.sent, sent + 1, "the second waits");
    }
    settle(&mut h, "twenty degrees", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| {
                i.joints
                    .first()
                    .is_some_and(|j| (j.value - 20.0).abs() < 1e-6)
            })
    });
    assert_eq!(h.state().shell.ops.drive.sent, sent + 2);
    h.run_steps(5);
    // a value typed: 45 degrees, and a value the limits refuse
    type_and_enter(&mut h, "Revolute:1 angle value", "45");
    settle(&mut h, "forty-five", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| {
                i.joints
                    .first()
                    .is_some_and(|j| (j.value - 45.0).abs() < 1e-6)
            })
    });
    h.run_steps(5);
    let (c, s) = (45.0_f64.to_radians().cos(), 45.0_f64.to_radians().sin());
    let tip = lever_tip(&h);
    assert!(
        near(tip[0], 50.0 * c) && near(tip[1], 50.0 * s) && near(tip[2], 12.5),
        "{tip:?}"
    );
    type_and_enter(&mut h, "Revolute:1 angle value", "120");
    settle(&mut h, "the refusal", |a| {
        !a.shell.ops.joint_note.is_empty()
    });
    h.run_steps(5);
    assert!(
        has_text(&h, "cannot go to 120 degrees"),
        "{}",
        h.state().shell.ops.joint_note
    );
    assert!(has_text(&h, "limits for the turn are 0 to 90 degrees"));
    assert_eq!(joint_value(&h), Some(45.0), "the joint stays where it was");
    let tip = lever_tip(&h);
    assert!(near(tip[0], 50.0 * c) && near(tip[1], 50.0 * s), "{tip:?}");
    // a joint whose constraint is gone is broken, and says so; its slider is gone
    let cons = session_info(&h)["constraints"][0]["id"].clone();
    let r = call(
        &h,
        "assembly.remove_constraint",
        json!({"constraint": cons}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the broken joint", |a| {
        a.shell.ops.joint_rows.first().is_some_and(|r| !r.intact)
    });
    h.run_steps(5);
    assert!(has_text(&h, "This joint is broken"));
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Slider, "Revolute:1 angle")
            .is_none()
    );
    // remove it
    press(&mut h, "Remove Revolute:1");
    settle(&mut h, "no joints", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.joints.is_empty())
    });
    h.get_by_label("None yet. A joint lets one component turn or slide on another.");
}

#[test]
fn the_joint_window_wants_both_sides_and_a_hinge_refuses_a_flat_face() {
    let mut h = joint_window();
    // from the Joints list of the panel too
    press(&mut h, "New joint");
    assert!(h.state().shell.ops_wants_sides());
    assert!(disabled(&h, egui::accesskit::Role::Button, "OK"));
    h.get_by_label("Choose the first and the second face or edge.");
    // nothing is selected: using the selection is off
    assert!(disabled(
        &h,
        egui::accesskit::Role::Button,
        "Use the selected face or edge for First face or edge (stays)"
    ));
    // the pin's round face, and then the lever's flat front: a hinge holds two axes
    click_model(&mut h, [0.0, -4.0, 30.0]);
    press(
        &mut h,
        "Use the selected face or edge for First face or edge (stays)",
    );
    click_model(&mut h, [30.0, -3.0, 12.5]);
    press(
        &mut h,
        "Use the selected face or edge for Second face or edge (moves)",
    );
    ok(&mut h);
    settle(&mut h, "the refusal", |a| {
        a.shell.ops.win.as_ref().is_some_and(|w| w.error.is_some())
    });
    h.run_steps(3);
    assert!(has_text(&h, "holds two axes"));
    assert!(info(&h).joints.is_empty());
    // the window says it in place, so no toast card repeats it (one that never times out would
    // stay after the fix); the History has it
    assert!(
        h.state()
            .shell
            .msgs
            .toasts()
            .iter()
            .all(|t| !t.text.contains("holds two axes")),
        "no card for words the window shows"
    );
    assert!(
        h.state()
            .shell
            .msgs
            .history()
            .any(|m| m.text.contains("holds two axes"))
    );
    // the second side taken again, from the lever's round boss: the message goes with the change
    click_model(&mut h, [-3.0, -6.0, 12.5]);
    press(
        &mut h,
        "Use the selected face or edge for Second face or edge (moves)",
    );
    assert!(!has_text(&h, "holds two axes"), "the old message is gone");
    ok(&mut h);
    settle(&mut h, "the joint", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.joints.len() == 1)
    });
    h.run_steps(5);
    assert!(
        !h.state().shell.ops_wants_sides(),
        "the window is closed: a click names a component"
    );
}

// ------------------------------------------------------------------ reach

/// Every control of the open window is inside it, from its left edge to its right, and the window
/// is on the screen.
fn window_is_reachable(h: &Harness<'static, App>, title: &str, scale: f32, least: usize) {
    let win = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::assemblyops::WINDOW)))
        .unwrap_or_else(|| panic!("{scale}: the window {title}"));
    let screen = h.ctx.content_rect();
    assert!(
        win.right() <= screen.right() + 1.0,
        "{scale}: {title}: {win:?} on {screen:?}"
    );
    assert!(
        win.bottom() <= screen.bottom() + 1.0,
        "{scale}: {title}: {win:?} on {screen:?}"
    );
    assert!(
        win.left() >= screen.left() - 1.0,
        "{scale}: {title}: {win:?}"
    );
    let mut seen = 0;
    for role in [
        egui::accesskit::Role::Button,
        egui::accesskit::Role::CheckBox,
        egui::accesskit::Role::TextInput,
        egui::accesskit::Role::ComboBox,
    ] {
        for n in h.get_all_by_role(role) {
            let r = n.rect();
            // the controls of the window are the ones that start inside it
            // (the tabs of the documents lie under a tall window at the larger size: not its controls)
            let label = n.accesskit_node().label().unwrap_or_default();
            // nor are the ribbon's buttons a tall window lies over at the larger size
            let ribbon = sf_gui::ribbon::groups("Assembly")
                .iter()
                .any(|g| g.items.iter().any(|it| it.key == label));
            let tab = ribbon
                || label.starts_with("Assembly1")
                || label.starts_with("Close Assembly1")
                || label.starts_with("Part1")
                || label.starts_with("Close Part1");
            if tab || !win.contains(r.center()) {
                continue;
            }
            seen += 1;
            assert!(
                r.left() >= win.left() - 1.0 && r.right() <= win.right() + 1.0,
                "{scale}: {title}: {:?} reaches out of the window: {r:?} in {win:?}",
                n.accesskit_node().label()
            );
        }
    }
    // (at the larger size a window scrolls: what is seen is what is on the screen, and the buttons
    // that end it are always on it)
    let least = if scale > 1.0 { 2 } else { least };
    assert!(seen >= least, "{scale}: {title}: only {seen} controls seen");
    for b in ["OK", "Cancel"] {
        let r = h
            .get_by_role_and_label(egui::accesskit::Role::Button, b)
            .rect();
        assert!(
            r.bottom() <= screen.bottom() + 1.0 && r.right() <= screen.right() + 1.0,
            "{scale}: {title}: {b} is off the screen: {r:?}"
        );
    }
}

/// Every control of the panel on the left is inside it: none reaches under the view.
fn panel_is_reachable(h: &Harness<'static, App>, scale: f32) {
    let a = h.state().shell.active;
    let view = h.state().shell.viewport_rects[&a];
    let mut seen = 0;
    for role in [
        egui::accesskit::Role::CheckBox,
        egui::accesskit::Role::Button,
        egui::accesskit::Role::TextInput,
        egui::accesskit::Role::Slider,
    ] {
        for n in h.query_all_by_role(role) {
            let r = n.rect();
            if r.left() < view.left() - 1.0 && r.top() > view.top() {
                seen += 1;
                assert!(
                    r.right() <= view.left() + 1.0,
                    "{scale}: {:?} reaches under the view: {r:?} (the view starts at {})",
                    n.accesskit_node().label(),
                    view.left()
                );
            }
        }
    }
    assert!(
        seen >= 10,
        "{scale}: only {seen} controls of the panel seen"
    );
}

#[test]
fn every_control_of_every_window_and_of_the_panel_is_reachable_at_both_interface_sizes() {
    let mut h = assembly_window();
    // some of everything in the panel: a pattern, a copy
    call(
        &h,
        "assembly.pattern",
        json!({"component": "post:1", "mode": "circular", "count": 3,
        "axis": {"point": [40, 30, 0], "direction": "z"}}),
    );
    wait_components(&mut h, 4);
    press(&mut h, "Edit Pattern:1");
    let windows: [(&str, &str, usize); 6] = [
        ("Pattern", "Pattern of a component", 8),
        ("Copy", "Copy a component", 6),
        ("Mirror Parts", "Mirror components", 5),
        ("Replace", "Replace a component", 6),
        ("Replace All", "Replace in all", 5),
        ("Joint", "New joint", 6),
    ];
    // at the usual size the buttons that open them are all on the ribbon, on the screen
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    for (b, _, _) in windows {
        let r = h
            .get_by_role_and_label(egui::accesskit::Role::Button, b)
            .rect();
        assert!(r.right() <= h.ctx.content_rect().right(), "{b}: {r:?}");
    }
    for scale in [1.0_f32, 2.0] {
        h.state_mut().shell.set_scale(scale);
        h.run_steps(10);
        panel_is_reachable(&h, scale);
        for (b, title, least) in windows {
            // (at the larger size the ribbon is wider than the screen, as the 3D Model tab is)
            assert!(h.state_mut().shell.ops_button(b));
            h.run_steps(5);
            window_is_reachable(&h, title, scale, least);
            // a joint of a slider kind asks for more: another pair and ranges
            if b == "Joint" {
                choose(&mut h, "Kind of joint", "Slider");
                press(&mut h, "Add another pair");
                window_is_reachable(&h, title, scale, 9);
                choose(&mut h, "Kind of joint", "Cylindrical");
                window_is_reachable(&h, title, scale, 6);
            }
            press(&mut h, "Cancel");
        }
    }
    h.state_mut().shell.set_scale(1.0);
    h.run_steps(5);
    // every drop-down list has a name
    button(&mut h, 1, "Pattern");
    for c in h.query_all_by_role(egui::accesskit::Role::ComboBox) {
        assert!(c.accesskit_node().label().is_some_and(|l| !l.is_empty()));
    }
}

// ------------------------------------------------------------------ what the forms give

#[test]
fn the_forms_give_the_commands_an_agent_would_give() {
    use sf_gui::assemblyops::{
        CopyForm, JointForm, MirrorForm, PatternEdit, PatternForm, ReplaceAllForm, ReplaceForm,
    };
    let mut p = PatternForm::new("post:1");
    p.count1 = "4".into();
    p.spacing1 = "12.5".into();
    p.dir1 = 1;
    p.count2 = "2".into();
    p.spacing2 = "7".into();
    p.dir2 = 5;
    assert_eq!(
        p.args().unwrap(),
        json!({"component": "post:1", "mode": "rectangular", "count1": 4, "spacing1": 12.5,
               "direction1": "-x", "count2": 2, "spacing2": 7.0, "direction2": "-z"})
    );
    p.circular = true;
    p.count = "5".into();
    p.angle = "180".into();
    p.point = ["1".into(), "2".into(), "3".into()];
    p.axis = 2;
    assert_eq!(
        p.args().unwrap(),
        json!({"component": "post:1", "mode": "circular", "count": 5, "total_angle_deg": 180.0,
               "axis": {"point": [1.0, 2.0, 3.0], "direction": "y"}})
    );
    p.angle.clear();
    assert!(p.args().unwrap().get("total_angle_deg").is_none());
    p.component.clear();
    assert!(p.args().is_err());
    let c = CopyForm {
        component: "a".into(),
        offset: ["1".into(), "2".into(), "3".into()],
        count: "2".into(),
    };
    assert_eq!(
        c.args().unwrap(),
        json!({"component": "a", "offset": [1.0, 2.0, 3.0], "count": 2})
    );
    let m = MirrorForm {
        ticked: ["b".to_owned(), "a".to_owned()].into_iter().collect(),
        plane: 1,
        offset: "-4".into(),
    };
    assert_eq!(
        m.args().unwrap(),
        json!({"components": ["a", "b"], "plane": "XZ", "offset": -4.0})
    );
    let r = ReplaceForm {
        component: "a".into(),
        file: " x.sforge ".into(),
        keep: false,
    };
    assert_eq!(
        r.args().unwrap(),
        json!({"component": "a", "path": "x.sforge", "keep_constraints": false})
    );
    let r = ReplaceAllForm {
        from: "x".into(),
        to: "y".into(),
        keep: true,
    };
    assert_eq!(
        r.args().unwrap(),
        json!({"from_path": "x", "to_path": "y", "keep_constraints": true})
    );
    // a joint: the sides as the selection gives them, limits for the kinds that have them
    let side = |n: &str, k: i64| json!({"occurrence": n, "face": {"index": k}});
    let mut j = JointForm::new();
    assert!(j.args().is_err());
    j.a = Some(side("pin:1", 2));
    j.b = Some(side("lever:1", 5));
    j.min = "0".into();
    j.max = "90".into();
    j.offset = "3".into();
    assert_eq!(
        j.args().unwrap(),
        json!({"kind": "revolute", "a": side("pin:1", 2), "b": side("lever:1", 5),
               "limits": {"min": 0.0, "max": 90.0}, "offset": 3.0})
    );
    j.max.clear();
    assert!(j.args().is_err(), "both ends of a range, or neither");
    j.kind = 5; // planar: no limits, but an offset
    j.max = "90".into();
    let a = j.args().unwrap();
    assert!(
        a.get("limits").is_none() && a["offset"] == json!(3.0),
        "{a}"
    );
    j.kind = 0; // fixed: more pairs too, and no range
    j.also
        .push((Some(side("pin:1", 3)), Some(side("lever:1", 4))));
    let a = j.args().unwrap();
    assert!(a["also"].is_array() && a.get("limits").is_none(), "{a}");
    j.also.clear();
    j.kind = 2; // slider: the extra pair is sent, a half pair is not allowed
    j.also.push((Some(side("pin:1", 3)), None));
    assert!(j.args().is_err());
    j.also[0].1 = Some(side("lever:1", 4));
    let a = j.args().unwrap();
    assert_eq!(
        a["also"],
        json!([{"a": side("pin:1", 3), "b": side("lever:1", 4)}])
    );
    assert!(a.get("offset").is_none());
    // a pattern being edited gives only what is typed
    let e = PatternEdit {
        name: "Pattern:1".into(),
        fields: vec![
            ("count1", "Count 1", "5".into()),
            ("spacing1", "Spacing 1 (mm)", "".into()),
            ("spacing2", "Spacing 2 (mm)", "2.5".into()),
        ],
    };
    assert_eq!(
        e.args().unwrap(),
        json!({"pattern": "Pattern:1", "count1": 5, "spacing2": 2.5})
    );
}

#[test]
fn a_joint_is_said_in_a_line() {
    use sf_bridge::AssemblyJoint;
    use sf_gui::assemblyops::{JointRow, joint_text};
    let j = |kind: &str| AssemblyJoint {
        name: "J".into(),
        kind: kind.into(),
        a: "base".into(),
        b: "lever".into(),
        ..AssemblyJoint::default()
    };
    let row = JointRow {
        name: "J".into(),
        intact: true,
        dof: Some(1),
        ..JointRow::default()
    };
    assert_eq!(
        joint_text(&j("revolute"), &row, 30.0, 7.0),
        "Revolute: base <-> lever, 30 deg, 1 dof"
    );
    assert_eq!(
        joint_text(&j("slider"), &row, 30.0, 7.5),
        "Slider: base <-> lever, 7.5 mm, 1 dof"
    );
    assert_eq!(
        joint_text(&j("cylindrical"), &row, 30.0, 7.0),
        "Cylindrical: base <-> lever, 30 deg, 7 mm, 1 dof"
    );
    assert_eq!(
        joint_text(&j("ball"), &JointRow::default(), 1.0, 1.0),
        "Ball: base <-> lever"
    );
    let broken = JointRow {
        intact: false,
        dof: Some(3),
        ..row
    };
    assert_eq!(
        joint_text(&j("fixed"), &broken, 0.0, 0.0),
        "Fixed: base <-> lever"
    );
}

// ------------------------------------------------------------------ one dialog at a time

/// Every window the assembly tab can open stands alone: opening one closes the others, and the
/// file dialog of Place closes them all (and is closed by them).
#[test]
fn the_assembly_dialogs_and_the_place_file_dialog_close_each_other_and_do_not_stack() {
    use sf_gui::files::Purpose;
    let mut h = assembly_window();
    let open = |h: &mut Harness<'static, App>, name: &str| {
        h.state_mut().shell.run_command(name);
        h.run_steps(4);
    };
    let ops_title =
        |h: &Harness<'static, App>| h.state().shell.ops.win.as_ref().map(|w| w.form.title());
    let dialog = |h: &Harness<'static, App>| h.state().shell.dialog.as_ref().map(|d| d.spec.button);
    // a window of the operations, then a constraint dialog: the first goes
    open(&mut h, "Joint");
    assert_eq!(ops_title(&h), Some("New joint"));
    open(&mut h, "Mate");
    assert_eq!((ops_title(&h), dialog(&h)), (None, Some("Mate")));
    // and the other way round
    open(&mut h, "Pattern");
    assert_eq!(ops_title(&h), Some("Pattern of a component"));
    assert_eq!(dialog(&h), None, "Pattern closed the Mate dialog");
    // every constraint dialog replaces the one before it
    for name in [
        "Flush",
        "Angle",
        "Tangent",
        "Insert",
        "Move Component",
        "Mate",
    ] {
        open(&mut h, name);
        assert_eq!(dialog(&h), Some(name), "{name}");
        assert_eq!(ops_title(&h), None, "{name} closed the operation window");
    }
    // every window of the operations replaces the one before it
    for (name, title) in [
        ("Joint", "New joint"),
        ("Replace", "Replace a component"),
        ("Pattern", "Pattern of a component"),
        ("Copy", "Copy a component"),
        ("Mirror Parts", "Mirror components"),
        ("Replace All", "Replace in all"),
    ] {
        open(&mut h, name);
        assert_eq!(ops_title(&h), Some(title), "{name}");
        assert_eq!(dialog(&h), None, "{name} closed the constraint dialog");
    }
    // the file dialog of Place closes the window and the dialog ...
    open(&mut h, "Joint");
    h.state_mut().shell.ask_file(Purpose::Place);
    h.run_steps(4);
    assert!(h.state().shell.picking.is_some());
    assert_eq!(ops_title(&h), None, "Place closed the joint window");
    open(&mut h, "Mate");
    assert!(
        h.state().shell.picking.is_none(),
        "Mate closed the file dialog"
    );
    assert_eq!(dialog(&h), Some("Mate"));
    h.state_mut().shell.ask_file(Purpose::Place);
    h.run_steps(4);
    assert_eq!(dialog(&h), None, "Place closed the Mate dialog");
    // ... but a file dialog opened by a field of a window (Browse) leaves that window open
    h.state_mut().shell.picking = None;
    open(&mut h, "Replace");
    h.state_mut().shell.ask_file(Purpose::Model);
    h.run_steps(4);
    assert!(h.state().shell.picking.is_some());
    assert_eq!(ops_title(&h), Some("Replace a component"));
}

// ------------------------------------------------------------------ tangent

/// A roller (a cylinder of radius 5 and height 40) floats above a plate 80 x 60 x 6. The Tangent
/// dialog is filled with two clicks: the flat top of the plate (stays) and the round face of the
/// roller (moves). The roller must lie on its side, touching the plate's top, one radius
/// above it; with a clearance of 2 mm it floats 2 mm higher.
#[test]
fn tangent_puts_a_roller_on_its_side_on_a_flat_face_by_the_radius_and_the_clearance() {
    let mut h = window();
    save_part(
        &h,
        "slab.sforge",
        json!({"kind": "box", "a": 80, "b": 60, "c": 6}),
        &[],
    );
    save_part(
        &h,
        "roller.sforge",
        json!({"kind": "cylinder", "a": 5, "b": 40}),
        &[],
    );
    new_assembly(&mut h);
    call(
        &h,
        "assembly.place",
        json!({"path": "slab.sforge", "position": [0, 0, 0]}),
    );
    call(
        &h,
        "assembly.place",
        json!({"path": "roller.sforge", "position": [40, 30, 40]}),
    );
    wait_components(&mut h, 2);
    // the roller stands up: the box is 10 across and 40 tall
    let (lo, hi) = box_of(&h, "roller:1");
    assert!(near(hi[2] - lo[2], 40.0), "{lo:?} {hi:?}");
    h.state_mut().shell.ribbon_tab = 4;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Iso")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
    fit(&mut h);
    button(&mut h, 1, "Tangent");
    click_model(&mut h, [20.0, 30.0, 6.0]);
    press(
        &mut h,
        "Use the selected face or edge for First face (stays)",
    );
    click_model(&mut h, [40.0, 30.0, 60.0]);
    press(
        &mut h,
        "Use the selected face or edge for Second face (moves)",
    );
    ok(&mut h);
    settle(&mut h, "the tangent constraint", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.constraints.len() == 1)
    });
    h.run_steps(5);
    assert_eq!(info(&h).constraints[0].kind, "tangent");
    // lying on its side: 10 tall (the diameter), its underside on the plate's top at z = 6
    let (lo, hi) = box_of(&h, "roller:1");
    assert!(near(lo[2], 6.0) && near(hi[2], 6.0 + 10.0), "{lo:?} {hi:?}");
    // the plate did not move
    let (plo, phi) = box_of(&h, "slab:1");
    assert!(near(plo[2], 0.0) && near(phi[2], 6.0), "{plo:?} {phi:?}");
    // a clearance of 2 mm, changed on the constraint: the roller floats 2 mm higher
    let id = session_info(&h)["constraints"][0]["id"].clone();
    let r = call(
        &h,
        "assembly.set_constraint",
        json!({"constraint": id, "offset": 2.0}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    h.run_steps(5);
    let (lo, hi) = box_of(&h, "roller:1");
    assert!(near(lo[2], 8.0) && near(hi[2], 18.0), "{lo:?} {hi:?}");
}
