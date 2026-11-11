#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Machining a part in the window, with the pointer: the Machining button and its drop-down in the
//! Cutting group (every one gives its long tip to a press of the mouse wheel), the operation
//! dialogs with their fields, live preview and OK, the Machining window's list, the setup, the
//! tool library, the simulation and the post processor writing a file. The numbers are checked
//! against what can be worked out by hand (a 40 x 30 pocket with a 6 mm tool and a 0.5 mm stepover:
//! 24 passes, the first 3 mm from the walls, 1680 mm round them).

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

/// A window on a part: a block 60 x 50 x 10 with its top at z 0, a sketch on XY with a 40 x 30
/// rectangle from (10, 10), the work zero on the XY plane, a 6 mm flat end mill as T1, and the
/// Manage tab in front (full edition).
fn window() -> (Harness<'static, App>, std::path::PathBuf) {
    window_wide(1600.0)
}

fn window_wide(width: f32) -> (Harness<'static, App>, std::path::PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-mill-ui-{}-{n}", std::process::id()));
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
    shell.edition = sf_gui::ribbon::Edition::Full;
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, -10]}),
    );
    let sk = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [10, 10], "corner2": [50, 40]}),
    );
    call(
        &h,
        "cam.setup",
        json!({"origin": "plane:XY", "stock_top": 0}),
    );
    call(
        &h,
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    settle(&mut h, "the sketch in the tree", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "sketch")
    });
    let manage = sf_gui::ribbon::tabs_now(false, false)
        .iter()
        .position(|t| *t == "Manage")
        .unwrap();
    h.state_mut().shell.ribbon_tab = manage;
    h.run_steps(4);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}: {}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(2);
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

/// A press and release of the left button at a place, as a person clicks.
fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn button(h: &Harness<'static, App>, label: &str) -> egui::Pos2 {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .rect()
        .center()
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    let at = button(h, label);
    click_at(h, at);
}

/// The wheel pressed and let go over a place.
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
    h.run_steps(3);
}

fn long_tip(key: &str) -> &'static str {
    sf_gui::tips::tip(key)
        .unwrap_or_else(|| panic!("a tip for {key}"))
        .1
}

fn open_menu(h: &mut Harness<'static, App>) {
    press(h, "Machining menu");
    h.run_steps(3);
}

fn entry(h: &mut Harness<'static, App>, label: &str) {
    open_menu(h);
    press(h, label);
    h.run_steps(3);
}

fn type_into(h: &mut Harness<'static, App>, label: &str, text: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .rect()
        .center();
    click_at(h, at);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, item: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .rect()
        .center();
    click_at(h, at);
    let at = h
        .get_all_by_label(item)
        .last()
        .unwrap_or_else(|| panic!("{item} in {list}"))
        .rect()
        .center();
    click_at(h, at);
}

fn state(h: &Harness<'static, App>) -> Value {
    call(h, "cam.machining", json!({}))
}

#[test]
fn the_wheel_gives_the_long_tip_of_machining_and_every_entry_under_its_arrow() {
    let (mut h, _) = window();
    // the large button in the Cutting group
    let at = button(&h, "Machining");
    h.hover_at(at);
    h.run_steps(4);
    assert!(
        h.query_by_label(long_tip("Machining")).is_none(),
        "the long text waits for the wheel"
    );
    middle(&mut h, at);
    h.get_by_label(long_tip("Machining"));
    // the arrow
    let arrow = button(&h, "Machining menu");
    h.hover_at(arrow);
    h.run_steps(4);
    middle(&mut h, arrow);
    h.get_by_label(long_tip("Machining menu"));
    // every entry of the drop-down
    open_menu(&mut h);
    for (label, _) in sf_gui::machineui::ENTRIES {
        let at = button(&h, label);
        h.hover_at(at);
        h.run_steps(4);
        middle(&mut h, at);
        h.get_by_label(long_tip(label));
        // the press of the wheel does not choose it
        assert!(h.state().shell.machine.dialog.is_none(), "{label}");
    }
    // the cutting-sheet buttons stay in the strip
    for l in ["Sheet", "Tool", "Nest", "Toolpath", "G-code"] {
        assert!(
            h.query_by_role_and_label(egui::accesskit::Role::Button, l)
                .is_some(),
            "{l}"
        );
    }
}

#[test]
fn a_pocket_is_made_with_the_dialog_and_its_preview_and_counts_as_by_hand() {
    let (mut h, _) = window();
    entry(&mut h, "Pocket");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    h.get_by_label("Pocket");
    // the sketch and the tool are chosen already: the one sketch and T1
    type_into(&mut h, "Depth (mm)", "5");
    type_into(&mut h, "Stepover (mm)", "0.5");
    type_into(&mut h, "Stepdown (mm)", "0");
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::CheckBox, "Finishing pass")
        .rect()
        .center();
    click_at(&mut h, at);
    // the preview: green lines over the view, made by the same planner
    settle(&mut h, "the preview", |a| {
        let p = sf_gui::machineui::count_points(&a.shell.machine.preview);
        p.get(&false).copied().unwrap_or(0) > 24 * 4
    });
    // the field tips answer the wheel too
    let row = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Stepover (mm)")
        .rect()
        .center();
    h.hover_at(row);
    h.run_steps(3);
    middle(&mut h, row);
    h.get_by_label(long_tip("field:mill.stepover"));
    press(&mut h, "OK");
    settle(&mut h, "the dialog closes", |a| {
        a.shell.machine.dialog.is_none()
    });
    let s = state(&h);
    let op = &s["operations"][0];
    assert_eq!(op["name"], "Pocket 1");
    assert_eq!(op["facts"]["passes"], json!([24]));
    assert!((op["facts"]["first_offset"].as_f64().unwrap() - 3.0).abs() < 1e-12);
    let by_hand: f64 = (0..24)
        .map(|k| 140.0 - 8.0 * (3.0 + 0.5 * f64::from(k)))
        .sum();
    assert!((op["facts"]["loop_length"].as_f64().unwrap() - by_hand).abs() < 1e-6);
    // the toolpath of the part is drawn: cutting moves and rapid moves
    settle(&mut h, "the toolpath", |a| {
        let p = sf_gui::machineui::count_points(&a.shell.machine.paths);
        p.get(&true).copied().unwrap_or(0) > 0 && p.get(&false).copied().unwrap_or(0) > 24 * 4
    });
    // undo takes it back
    call(&h, "session.undo", json!({}));
    assert_eq!(state(&h)["operations"].as_array().unwrap().len(), 0);
    call(&h, "session.redo", json!({}));
    assert_eq!(state(&h)["operations"].as_array().unwrap().len(), 1);
}

#[test]
fn the_machining_window_lists_edits_leaves_out_and_removes_operations() {
    let (mut h, _) = window();
    call(
        &h,
        "cam.add_operation",
        json!({"kind": "contour", "sketch": "Sketch", "depth": 3}),
    );
    press(&mut h, "Machining");
    settle(&mut h, "the window", |a| {
        a.shell
            .machine
            .state
            .as_ref()
            .is_some_and(|s| s["operations"].as_array().is_some_and(|o| o.len() == 1))
    });
    h.get_by_label_contains("Contour 1 (T1)");
    h.get_by_label_contains("T1 6 mm flat end mill");
    // edit: the dialog comes with the operation's fields
    press(&mut h, "Edit Contour 1");
    settle(&mut h, "the dialog", |a| {
        a.shell
            .machine
            .dialog
            .as_ref()
            .is_some_and(|d| d.editing.is_some())
    });
    h.get_by_label("Contour (change)");
    choose(&mut h, "Side", "Inside");
    press(&mut h, "OK");
    settle(&mut h, "changed", |_| true);
    let t = Instant::now();
    while state(&h)["operations"][0]["side"] != "inside" {
        assert!(t.elapsed() < Duration::from_secs(20));
        h.step();
    }
    // inside the 40 x 30 by 3: 34 x 24
    let s = state(&h);
    assert!(
        (s["operations"][0]["facts"]["loop_length"].as_f64().unwrap() - 2.0 * (34.0 + 24.0)).abs()
            < 1e-6
    );
    // leave it out
    settle(&mut h, "the window again", |a| {
        a.shell.machine.dialog.is_none()
    });
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::CheckBox, "Leave out Contour 1")
        .rect()
        .center();
    click_at(&mut h, at);
    let t = Instant::now();
    while state(&h)["operations"][0]["suppressed"] != true {
        assert!(t.elapsed() < Duration::from_secs(20));
        h.step();
    }
    // and remove it
    settle(&mut h, "the list", |a| {
        a.shell
            .machine
            .state
            .as_ref()
            .is_some_and(|s| s["operations"][0]["suppressed"] == true)
    });
    press(&mut h, "Remove Contour 1");
    let t = Instant::now();
    while !state(&h)["operations"].as_array().unwrap().is_empty() {
        assert!(t.elapsed() < Duration::from_secs(20));
        h.step();
    }
    // the window's own buttons have long tips. The window must have taken the empty list and
    // stopped moving first: a button that still moves is not under the pointer when it is pressed
    settle(&mut h, "the empty list in the window", |a| {
        a.shell
            .machine
            .state
            .as_ref()
            .is_some_and(|s| s["operations"].as_array().is_some_and(|o| o.is_empty()))
    });
    let mut at = button(&h, "Simulate...");
    for _ in 0..200 {
        h.step();
        let now = button(&h, "Simulate...");
        if now == at {
            break;
        }
        at = now;
    }
    h.hover_at(at);
    h.run_steps(3);
    middle(&mut h, at);
    h.get_by_label(long_tip("mill:Simulate"));
}

#[test]
fn setup_tool_library_drilling_simulation_and_post_process_work_with_the_pointer() {
    let (mut h, project) = window();
    // the setup: G55
    entry(&mut h, "Machine Setup");
    settle(&mut h, "the setup dialog", |a| {
        a.shell.machine.dialog.is_some()
    });
    choose(&mut h, "Work offset", "G55");
    press(&mut h, "OK");
    let t = Instant::now();
    while state(&h)["setup"]["wcs"] != 55 {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{}",
            h.state().shell.status
        );
        h.step();
    }
    // a new tool: an 8 mm drill as T2
    settle(&mut h, "closed", |a| a.shell.machine.dialog.is_none());
    entry(&mut h, "Tool Library");
    settle(&mut h, "the tool dialog", |a| {
        a.shell.machine.dialog.is_some() && !a.shell.machine.library.is_empty()
    });
    choose(&mut h, "Tool from", "A new tool");
    type_into(&mut h, "Number (T)", "2");
    type_into(&mut h, "Name", "8 mm drill");
    choose(&mut h, "Kind", "Drill");
    type_into(&mut h, "Diameter (mm)", "8");
    press(&mut h, "OK");
    let t = Instant::now();
    while state(&h)["tools"].as_array().unwrap().len() < 2 {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{}",
            h.state().shell.status
        );
        h.step();
    }
    let s = state(&h);
    assert_eq!(s["tools"][1]["kind"], "drill");
    assert_eq!(s["tools"][1]["diameter"], 8.0);
    // a circle in the sketch: a hole at its centre
    settle(&mut h, "closed", |a| a.shell.machine.dialog.is_none());
    call(
        &h,
        "sketch.add_circle",
        json!({"sketch": "Sketch", "center": [30, 25], "radius": 4}),
    );
    entry(&mut h, "Drilling");
    settle(&mut h, "the drill dialog", |a| {
        a.shell.machine.dialog.is_some()
    });
    choose(&mut h, "Tool", "T2 8 mm drill");
    type_into(&mut h, "Depth (mm)", "6");
    choose(&mut h, "Cycle", "Peck (G83)");
    type_into(&mut h, "Peck (mm)", "2");
    press(&mut h, "OK");
    let t = Instant::now();
    while state(&h)["operations"].as_array().unwrap().is_empty() {
        assert!(
            t.elapsed() < Duration::from_secs(20),
            "{}",
            h.state().shell.status
        );
        h.step();
    }
    let s = state(&h);
    // R 2 above the top to 6 below: 8 mm in pecks of 2
    assert_eq!(s["operations"][0]["facts"]["pecks"], 4);
    // simulate
    entry(&mut h, "Simulate");
    settle(&mut h, "the simulation window", |a| {
        a.shell.machine.sim_open
    });
    type_into(&mut h, "Cell size (mm)", "0.5");
    press(&mut h, "Run");
    settle(&mut h, "the result", |a| a.shell.machine.sim.is_some());
    h.get_by_label_contains("Removed ");
    h.get_by_label("Simulated stock");
    // the part has no hole there, so the drill cuts into it: a gouge
    h.get_by_label(sf_gui::machineui::MODEL_LACKS_CUTS);
    // post process for GRBL: the preview, then the file
    entry(&mut h, "Post Process");
    settle(&mut h, "the post dialog", |a| {
        a.shell.machine.dialog.is_some()
    });
    choose(&mut h, "Dialect", "GRBL");
    settle(&mut h, "the program", |a| {
        a.shell
            .machine
            .dialog
            .as_ref()
            .and_then(|d| d.text.as_ref())
            .is_some_and(|t| !t.contains("G83") && t.contains("G55"))
    });
    type_into(&mut h, "File", "plate.nc");
    press(&mut h, "OK");
    settle(&mut h, "the file", |_| project.join("plate.nc").exists());
    let text = std::fs::read_to_string(project.join("plate.nc")).unwrap();
    assert!(text.contains("G21") && text.contains("G55") && !text.contains("G83"));
    assert!(text.contains("Not tried on a machine"));
    // the setting is kept in the part
    let t = Instant::now();
    while state(&h)["post"]["dialect"] != "grbl" {
        assert!(t.elapsed() < Duration::from_secs(20));
        h.step();
    }
}

#[test]
fn on_a_cutting_sheet_machining_is_grey_and_says_why() {
    let (mut h, _) = window();
    assert!(h.state().shell.can_run("Machining"));
    call(&h, "cam.new", json!({}));
    settle(&mut h, "the sheet", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(sf_core::model::DocKind::Cam))
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(sf_core::model::DocKind::Cam))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(4);
    assert_eq!(
        h.state().shell.why_grey("Machining").as_deref(),
        Some("Needs a part: open or make one")
    );
}

/// The Manage tab has no room to spare at 1400 points: Machining stands in the strip with the
/// cutting buttons, and what goes to the menu is a drawing extra.
#[test]
fn at_1400_points_machining_and_the_cutting_buttons_are_in_the_strip() {
    let (h, _) = window_wide(1400.0);
    let ribbon = h.state().shell.ribbon_rect;
    for l in [
        "Machining",
        "Machining menu",
        "Sheet",
        "Tool",
        "Nest",
        "Toolpath",
        "G-code",
    ] {
        let r = h
            .get_by_role_and_label(egui::accesskit::Role::Button, l)
            .rect();
        assert!(
            r.min.y >= ribbon.min.y - 1.0 && r.max.y <= ribbon.max.y + 40.0 && r.max.x <= 1400.0,
            "{l} at {r:?}, the ribbon {ribbon:?}"
        );
    }
}

/// A field emptied the way a person does: click in it, select all, delete.
fn clear_field(h: &mut Harness<'static, App>, label: &str) {
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .rect()
        .center();
    click_at(h, at);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    h.run_steps(3);
}

fn dialog_warnings(h: &Harness<'static, App>) -> Vec<String> {
    h.state()
        .shell
        .machine
        .dialog
        .as_ref()
        .map(|d| d.warnings.clone())
        .unwrap_or_default()
}

#[test]
fn a_pocket_sketched_below_the_top_of_the_part_warns_and_the_start_height_defaults_to_the_top() {
    let (mut h, _) = window();
    // a second block on top of the first: the part now runs from z -10 to z 10, the sketch lies on
    // XY (z 0), 10 mm below the top
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 60, "b": 50, "c": 10, "origin": [0, 0, 0]}),
    );
    settle(&mut h, "the new top", |_| true);
    h.state_mut().shell.machine_refresh();
    entry(&mut h, "Pocket");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    settle(&mut h, "the state", |a| {
        a.shell
            .machine
            .state
            .as_ref()
            .is_some_and(|s| s["part_top"] == json!(10.0))
    });
    // the field starts at the top of the part, so the pocket cuts from there: no warning
    let field = h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Start height (mm)");
    assert_eq!(field.value().as_deref(), Some("10"));
    type_into(&mut h, "Depth (mm)", "5");
    settle(&mut h, "the preview", |a| {
        sf_gui::machineui::count_points(&a.shell.machine.preview)
            .get(&false)
            .copied()
            .unwrap_or(0)
            > 10
    });
    assert!(dialog_warnings(&h).is_empty(), "{:?}", dialog_warnings(&h));
    // empty: the plane of the sketch is the start, 10 below the top of the part
    clear_field(&mut h, "Start height (mm)");
    let want = "The sketch plane is 10 mm below the top of the part; the pocket will cut from z=0 to z=-5. Sketch on the top face, or set the start height.";
    settle(&mut h, "the warning", |a| {
        a.shell
            .machine
            .dialog
            .as_ref()
            .is_some_and(|d| d.warnings.iter().any(|w| w == want))
    });
    // and it is written in the dialog, in front of the person
    h.get_by_label(want);
    // OK keeps the operation; the command result and the window carry the same words
    press(&mut h, "OK");
    settle(&mut h, "the dialog closes", |a| {
        a.shell.machine.dialog.is_none()
    });
    let s = state(&h);
    assert_eq!(s["operations"][0]["warnings"], json!([want]));
    assert!(s["operations"][0]["top"].is_null());
    press(&mut h, "Machining");
    settle(&mut h, "the window", |a| a.shell.machine.open);
    h.get_by_label(want);
    // the start height typed in is the person's choice: the cut starts there and nothing is said
    call(
        &h,
        "cam.set_operation",
        json!({"operation": "Pocket 1", "top": 10}),
    );
    let s = state(&h);
    assert_eq!(s["operations"][0]["warnings"], json!([]));
    let p = call(&h, "cam.toolpath", json!({"detail": "moves"}));
    let lowest = p["moves"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["to"][2].as_f64())
        .fold(f64::MAX, f64::min);
    assert!((lowest - 5.0).abs() < 1e-9, "10 - 5 = 5, got {lowest}");
}

#[test]
fn a_pocket_on_the_top_face_has_no_warning_even_without_a_start_height() {
    let (mut h, _) = window();
    // stock 1 mm over the part: only the top of the part itself can make the plane right
    call(&h, "cam.setup", json!({"stock_top": 1}));
    entry(&mut h, "Pocket");
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    settle(&mut h, "the state", |a| a.shell.machine.state.is_some());
    // the plane equals the top of the part (z 0): the old behaviour, whatever the field says
    clear_field(&mut h, "Start height (mm)");
    type_into(&mut h, "Depth (mm)", "5");
    settle(&mut h, "the preview", |a| {
        sf_gui::machineui::count_points(&a.shell.machine.preview)
            .get(&false)
            .copied()
            .unwrap_or(0)
            > 10
    });
    assert!(dialog_warnings(&h).is_empty());
    press(&mut h, "OK");
    settle(&mut h, "the dialog closes", |a| {
        a.shell.machine.dialog.is_none()
    });
    assert_eq!(state(&h)["operations"][0]["warnings"], json!([]));
}

#[test]
fn the_simulation_explains_gouges_and_a_pocket_the_model_lacks_is_not_called_damage() {
    let (mut h, _) = window();
    // a 40 x 30 pocket, 6 deep, in a part model that has no pocket
    call(
        &h,
        "cam.add_operation",
        json!({"kind": "pocket", "sketch": "Sketch", "depth": 6, "stepover": 2.4, "top": 0}),
    );
    entry(&mut h, "Simulate");
    settle(&mut h, "the simulation window", |a| {
        a.shell.machine.sim_open
    });
    type_into(&mut h, "Cell size (mm)", "0.1");
    press(&mut h, "Run");
    settle(&mut h, "the result", |a| a.shell.machine.sim.is_some());
    let sim = h.state().shell.machine.sim.clone().unwrap();
    // the tool leaves (4 - pi) r^2 in each corner of the 40 x 30 outline; 6 mm deep
    let want = (1200.0 - (4.0 - std::f64::consts::PI) * 9.0) * 6.0;
    let got = sim["gouge_volume"].as_f64().unwrap();
    assert!((got - want).abs() / want < 0.01, "gouged {got} vs {want}");
    let removed = sim["cut_below_top"].as_f64().unwrap();
    assert!(
        (removed - want).abs() / want < 0.01,
        "cut {removed} vs {want}"
    );
    assert_eq!(sim["model_lacks_cuts"], json!(true));
    // the words: no alarm, and the one line that says what a gouge is
    h.get_by_label(sf_gui::machineui::MODEL_LACKS_CUTS);
    h.get_by_label(sf_gui::machineui::GOUGE_EXPLAINED);
    assert!(h.query_by_label_contains("Gouges in").is_none());
    // the same program against a part that has a pocket 4 deep is truly too deep by 2 mm: a red
    // gouge, and the model does contain a cut
    let sid = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "sketch")
        .unwrap()
        .id;
    call(
        &h,
        "feature.add_extrude",
        json!({"sketch_id": sid, "distance": 4, "operation": "cut", "reversed": true}),
    );
    press(&mut h, "Run");
    settle(&mut h, "the second result", |a| {
        a.shell
            .machine
            .sim
            .as_ref()
            .is_some_and(|s| s["model_lacks_cuts"] == json!(false))
    });
    h.get_by_label_contains("Gouges in");
    assert!(
        h.query_by_label(sf_gui::machineui::MODEL_LACKS_CUTS)
            .is_none()
    );
}
