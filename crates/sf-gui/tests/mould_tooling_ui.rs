#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Mould tooling from the Mould Split window with real pointer events: a runner with two
//! branches, an edge gate at the end of each branch and cooling channels, then the tooltips of
//! every new control (hover for the short one, a real middle press for the long one). The
//! volumes are worked out here from the sizes: cylinders, slots and the block less the part.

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

const PI: f64 = std::f64::consts::PI;

/// The block of the mould less the part, each half: x -20..60, y -20..50, z -20..40 and the
/// parting plane at z = 10.
const HALF: f64 = 80.0 * 70.0 * 30.0 - 40.0 * 30.0 * 10.0;

fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-tooling-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 1700.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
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
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn ok(h: &mut Harness<'static, App>) {
    settle(h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
    });
    h.run_steps(2);
    let d = h.state().shell.dialog.as_ref().unwrap();
    assert!(
        d.error.is_none() && d.missing.is_none(),
        "before OK: error {:?}, missing {:?}, values {:?}",
        d.error,
        d.missing,
        d.values
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    // (the feature tree on the left can have a row with the same name: take the one in the list)
    h.get_all_by_label(entry)
        .rfind(|n| n.rect().left() > 300.0)
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn tick(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, label)
        .click();
    h.run_steps(3);
}

fn tab(name: &str) -> usize {
    sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == name)
        .unwrap()
}

fn button(h: &mut Harness<'static, App>, tab_name: &str, label: &str) {
    h.state_mut().shell.ribbon_tab = tab(tab_name);
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn volumes(h: &Harness<'static, App>, doc: Option<&str>) -> Vec<(String, f64)> {
    let args = doc.map_or_else(|| json!({}), |d| json!({"doc": d}));
    call(h, "part.measure", args)["result"]["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| {
            (
                b["name"].as_str().unwrap().to_owned(),
                b["volume"].as_f64().unwrap(),
            )
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4 * b.abs().max(1.0)
}

fn total(h: &Harness<'static, App>) -> f64 {
    volumes(h, None).iter().map(|(_, v)| v).sum()
}

fn wait_total(h: &mut Harness<'static, App>, what: &str, want: f64) {
    let t = Instant::now();
    loop {
        let now = total(h);
        if near(now, want) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}: volume {now}, wanted {want}; status {}",
            h.state().shell.status
        );
        h.run_steps(2);
    }
}

/// A double click on a feature in the tree, and the window that opens with it.
fn reopen(h: &mut Harness<'static, App>, kind: &str) {
    h.run_steps(20);
    settle(h, "the feature in the tree", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == kind)
    });
    let name = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == kind)
        .unwrap()
        .name
        .clone();
    let row = h
        .get_all_by_label_contains(&name)
        .find(|n| {
            n.rect().left() < 300.0
                && n.rect().top() > 200.0
                && n.accesskit_node().role() == egui::accesskit::Role::Button
        })
        .unwrap_or_else(|| panic!("the row of {name}"));
    let at = row.rect().center();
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
        }
        h.step();
    }
    h.run_steps(2);
    let t = Instant::now();
    while h.state().shell.dialog.is_none() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "waited for its window"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
}

/// Undo and redo from the menu, then save, open the file again and measure it there.
fn undo_redo_save(
    h: &mut Harness<'static, App>,
    project: &std::path::Path,
    before: f64,
    after: f64,
) {
    h.state_mut().shell.run_command("Undo");
    h.run_steps(3);
    wait_total(h, "undo", before);
    h.state_mut().shell.run_command("Redo");
    h.run_steps(3);
    wait_total(h, "redo", after);
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        h,
        "document.save",
        json!({"doc": doc, "path": "tooling.sforge", "overwrite": true}),
    );
    let path = project.join("tooling.sforge");
    let opened = call(h, "document.open", json!({"path": path.to_string_lossy()}));
    let other = opened["result"]["doc"].as_str().unwrap().to_owned();
    let v: f64 = volumes(h, Some(&other)).iter().map(|(_, v)| v).sum();
    call(h, "document.close", json!({"doc": other, "discard": true}));
    assert!(near(v, after), "{v} vs {after}");
}

fn sketch(h: &Harness<'static, App>, plane: &str) -> i64 {
    call(h, "sketch.new", json!({"plane": plane}))["result"]["sketch"]
        .as_i64()
        .unwrap()
}

fn lines(h: &Harness<'static, App>, sk: i64, pts: &[[f64; 2]]) {
    for w in pts.windows(2) {
        call(
            h,
            "sketch.add_line",
            json!({"sketch": sk, "from": w[0], "to": w[1]}),
        );
    }
}

fn name_of(h: &Harness<'static, App>, id: i64) -> String {
    h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.id == id)
        .unwrap()
        .name
        .clone()
}

fn wait_feature(h: &mut Harness<'static, App>, id: i64) {
    settle(h, "the feature", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == id)
    });
    h.run_steps(3);
}

/// Two cut volumes agree to 0.05 mm3 (they are got by taking one block volume from another).
fn cut_near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 0.05
}

fn half(h: &Harness<'static, App>, name: &str) -> f64 {
    volumes(h, None)
        .iter()
        .find(|(k, _)| k == name)
        .map_or(0.0, |(_, v)| *v)
}

fn wait_halves(h: &mut Harness<'static, App>, what: &str, cavity: f64, core: f64) {
    let t = Instant::now();
    loop {
        let (c, k) = (half(h, "Mould Cavity"), half(h, "Mould Core"));
        if cut_near(c, cavity) && cut_near(k, core) {
            return;
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}: cavity {c}, core {k}, wanted {cavity}, {core}; status {}",
            h.state().shell.status
        );
        h.run_steps(2);
    }
}

/// The part, a work plane at z = 10, and three paths on it: the runner and two branches.
fn drawn(h: &mut Harness<'static, App>) -> (i64, i64, i64) {
    call(
        h,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    );
    call(
        h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 10}),
    );
    // the branches start 2 from the runner's axis, on its wall, and run clear of the part. The
    // runner is drawn last: the first sketch is called just "Sketch", a name the ribbon uses too
    let up = sketch(h, "Work Plane");
    lines(h, up, &[[-12.0, 17.0], [-12.0, 40.0]]);
    let down = sketch(h, "Work Plane");
    lines(h, down, &[[-12.0, 13.0], [-12.0, -10.0]]);
    let main = sketch(h, "Work Plane");
    lines(h, main, &[[-18.0, 15.0], [-8.0, 15.0]]);
    wait_feature(h, main);
    wait_total(h, "the part", 24000.0);
    fit(h);
    (main, up, down)
}

#[test]
fn a_branched_runner_with_gates_and_cooling_channels_from_the_mould_window() {
    let (mut h, project) = window();
    let (main, up, down) = drawn(&mut h);
    button(&mut h, "Design", "Mould Split");
    type_in(&mut h, "Plane offset (mm)", "10");
    type_in(&mut h, "Margin round the part (mm)", "20");
    tick(&mut h, "Cut a runner");
    let pick = name_of(&h, main);
    choose(&mut h, "Runner path", &pick);
    type_in(&mut h, "Runner size (mm)", "4");
    for id in [up, down] {
        let name = name_of(&h, id);
        tick(&mut h, &format!("Branch paths: {name}"));
    }
    type_in(&mut h, "Branch size (mm, blank: as the runner)", "3");
    choose(&mut h, "Gate style", "Edge (a flat slot)");
    type_in(&mut h, "Gate width (mm)", "3");
    type_in(&mut h, "Gate depth (mm)", "1");
    type_in(&mut h, "Gate length (mm, 0 = to the part)", "3");
    type_in(&mut h, "Cooling channel diameter (mm, 0 = none)", "4");
    type_in(&mut h, "Cooling channels in each half", "2");
    type_in(&mut h, "Cooling distance from the cavity (mm)", "8");
    ok(&mut h);
    // the runner 4 across and 10 long, two branches 3 across and 23 long, half in each half; two
    // slots 3 x 1 x 3 in the cavity half; four channels 4 across through the 80 long block
    let runner = PI * 4.0 * 10.0 + PI * 2.25 * 46.0;
    let cooling = 4.0 * PI * 4.0 * 80.0;
    let cavity = HALF - runner / 2.0 - 18.0 - cooling / 2.0;
    let core = HALF - runner / 2.0 - cooling / 2.0;
    wait_halves(&mut h, "the tooling", cavity, core);
    let all = 24000.0 + cavity + core;
    // the same from the report an agent reads
    let rep = call(&h, "mould.report", json!({}))["result"]["moulds"][0].clone();
    assert_eq!(rep["runner"]["branches"], json!(2));
    assert_eq!(rep["gates"]["count"], json!(2));
    assert!(cut_near(rep["gates"]["volume_cut"].as_f64().unwrap(), 18.0));
    assert!(cut_near(
        rep["cooling"]["volume_cut"].as_f64().unwrap(),
        cooling
    ));
    // a link between the two channels of each half, 15 apart: the channels stop 6 short of the
    // faces (74 long), the cross drill is 15 long and meets each channel in a quarter crossing
    reopen(&mut h, "mould_split");
    tick(&mut h, "Link the cooling channels");
    ok(&mut h);
    let (r, area) = (2.0, PI * 4.0);
    let linked = 2.0 * (area * (74.0 + 74.0) + area * 15.0 - 2.0 * 4.0 / 3.0 * r * r * r);
    wait_halves(
        &mut h,
        "the serpentine",
        HALF - runner / 2.0 - 18.0 - linked / 2.0,
        HALF - runner / 2.0 - linked / 2.0,
    );
    let linked_total = 24000.0 + 2.0 * HALF - runner - 18.0 - linked;
    undo_redo_save(&mut h, &project, all, linked_total);
}

// ------------------------------------------------------------------ tooltips

/// Hover the control and the short tip with the reminder shows; a real middle press shows the
/// longer one.
fn tip_of(h: &mut Harness<'static, App>, at: egui::Pos2, key: &str) {
    use sf_gui::tips::{HINT, tip};
    h.hover_at(at);
    h.run_steps(16);
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    assert!(long.len() <= 330 && short.len() <= 60, "{key}");
    h.get_by_label(short);
    h.get_by_label(HINT);
    assert!(h.query_by_label(long).is_none(), "{key}: long tip too soon");
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(16);
    h.get_by_label(long);
    h.hover_at(egui::pos2(5.0, 5.0));
    h.run_steps(4);
}

fn centre_of(h: &Harness<'static, App>, role: egui::accesskit::Role, label: &str) -> egui::Pos2 {
    h.get_by_role_and_label(role, label).rect().center()
}

#[test]
fn every_new_mould_control_has_a_short_tip_on_hover_and_a_longer_one_on_the_wheel() {
    use egui::accesskit::Role;
    let (mut h, _project) = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 40, "b": 30, "c": 20}),
    );
    wait_total(&mut h, "the part", 24000.0);
    button(&mut h, "Design", "Mould Split");
    // the runner's branches, then the gate and the cooling fields once they are asked for
    tick(&mut h, "Cut a runner");
    let mut seen = Vec::new();
    let mut check = |h: &mut Harness<'static, App>, role: Role, label: &str, key: &str| {
        // the control may be below the visible part of the window: bring it in
        if let Some(n) = h.query_by_role_and_label(role, label) {
            n.scroll_to_me();
            h.run_steps(3);
        }
        let at = centre_of(h, role, label);
        tip_of(h, at, key);
        seen.push(key.to_owned());
    };
    check(
        &mut h,
        Role::TextInput,
        "Branch size (mm, blank: as the runner)",
        "field:mould_split.branch_size",
    );
    check(
        &mut h,
        Role::ComboBox,
        "Gate style",
        "field:mould_split.gate_style",
    );
    choose(&mut h, "Gate style", "Edge (a flat slot)");
    check(
        &mut h,
        Role::TextInput,
        "Gate width (mm)",
        "field:mould_split.gate_width",
    );
    check(
        &mut h,
        Role::TextInput,
        "Gate depth (mm)",
        "field:mould_split.gate_depth",
    );
    check(
        &mut h,
        Role::TextInput,
        "Gate length (mm, 0 = to the part)",
        "field:mould_split.gate_length",
    );
    check(
        &mut h,
        Role::ComboBox,
        "Gate in",
        "field:mould_split.gate_side",
    );
    choose(&mut h, "Gate style", "Submarine (a leaning tunnel)");
    check(
        &mut h,
        Role::TextInput,
        "Gate lean (degrees)",
        "field:mould_split.gate_angle",
    );
    check(
        &mut h,
        Role::TextInput,
        "Cooling channel diameter (mm, 0 = none)",
        "field:mould_split.cooling_diameter",
    );
    type_in(&mut h, "Cooling channel diameter (mm, 0 = none)", "4");
    check(
        &mut h,
        Role::TextInput,
        "Cooling channels in each half",
        "field:mould_split.cooling_count",
    );
    check(
        &mut h,
        Role::TextInput,
        "Cooling distance from the cavity (mm)",
        "field:mould_split.cooling_offset",
    );
    check(
        &mut h,
        Role::ComboBox,
        "Cooling drilled along",
        "field:mould_split.cooling_axis",
    );
    check(
        &mut h,
        Role::ComboBox,
        "Cooling in",
        "field:mould_split.cooling_sides",
    );
    check(
        &mut h,
        Role::CheckBox,
        "Link the cooling channels",
        "field:mould_split.cooling_link",
    );
    // the list of branch paths has no sketch to tick in this part: its label carries the tip
    let at = h
        .get_all_by_label("Branch paths")
        .next()
        .expect("the branch label")
        .rect()
        .center();
    tip_of(&mut h, at, "field:mould_split.runner_branches");
    seen.push("field:mould_split.runner_branches".to_owned());
    assert_eq!(seen.len(), 14);
}
