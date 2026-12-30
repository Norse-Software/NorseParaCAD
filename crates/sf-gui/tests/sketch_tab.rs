#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Sketch tab of the ribbon: it comes with a sketch and goes with it, the tab that was in
//! front comes back, each of its buttons does what the matching control of the old in-canvas
//! toolbar did (same code), and the plane window opens in the middle of the view. Real pointer
//! events on the ribbon and the canvas.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::ribbon;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{Tool, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sketchtab-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2100.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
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

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.pending_move.is_none())
    });
    h.run_steps(3);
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

fn tab_names(h: &Harness<'static, App>) -> Vec<&'static str> {
    let sketching = h.state().shell.ribbon_before_sketch.is_some();
    ribbon::tabs_now(false, sketching)
}

/// The tab strip has a tab of this name (a selectable label in the strip, above the ribbon).
fn has_tab(h: &Harness<'static, App>, name: &str) -> bool {
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, name)
        .any(|n| n.rect().max.y < 66.0)
}

/// The tab of this name in the tab strip.
fn tab<'a>(h: &'a Harness<'static, App>, name: &'a str) -> egui_kittest::Node<'a> {
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, name)
        .find(|n| n.rect().max.y < 66.0)
        .expect("the tab")
}

fn tab_in_front(h: &Harness<'static, App>) -> &'static str {
    tab_names(h)[h.state().shell.ribbon_tab]
}

fn button<'a>(h: &'a Harness<'static, App>, label: &'a str) -> egui_kittest::Node<'a> {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    button(h, label).click();
    h.run_steps(3);
}

fn begin(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    press(h, "Start 2D Sketch");
}

fn start(h: &mut Harness<'static, App>) {
    begin(h);
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
}

fn sketch<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::sketchui::SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
}

fn click_at(h: &mut Harness<'static, App>, p: V2) {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = sketch(h).cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    let at = egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

fn count(h: &Harness<'static, App>, kind: &str) -> usize {
    let f = sketch(h).feature;
    call(h, "sketch.info", json!({"sketch": f}))["result"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == kind)
        .count()
}

#[test]
fn the_sketch_tab_comes_with_a_sketch_after_3d_model_and_goes_with_it_and_the_old_tab_returns() {
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    assert!(!has_tab(&h, "Sketch"), "no sketch, no Sketch tab");
    assert_eq!(tab_in_front(&h), "3D Model");
    press(&mut h, "Start 2D Sketch");
    h.get_by_label("XY plane (top)").click();
    settle(&mut h, "the sketch", |a| a.shell.sketch.is_some());
    h.run_steps(3);
    // the tab is there, right after 3D Model, and in front
    assert!(has_tab(&h, "Sketch"));
    assert_eq!(tab_in_front(&h), "Sketch");
    let tabs = tab_names(&h);
    let order: Vec<&str> = ribbon::tab_order(&tabs).iter().map(|i| tabs[*i]).collect();
    let at = order.iter().position(|t| *t == "3D Model").unwrap();
    assert_eq!(order[at + 1], "Sketch");
    // the 3D Model buttons are not on the ribbon now, the sketch's are
    assert!(h.query_by_label("Extrude").is_none());
    button(&h, "Finish Sketch");
    button(&h, "Line");
    // Finish Sketch ends it and brings the tab back that was in front
    press(&mut h, "Finish Sketch");
    assert!(h.state().shell.sketch.is_none());
    assert!(!has_tab(&h, "Sketch"), "the tab went with the sketch");
    assert_eq!(tab_in_front(&h), "3D Model");
    button(&h, "Extrude");
}

#[test]
fn a_tab_chosen_during_the_sketch_stays_when_the_sketch_is_finished() {
    let mut h = window();
    start(&mut h);
    // the person looks at the View tab while the sketch is open
    let tabs = tab_names(&h);
    let view = tabs.iter().position(|t| *t == "View").unwrap();
    tab(&h, "View").click();
    h.run_steps(3);
    assert_eq!(h.state().shell.ribbon_tab, view);
    // the Sketch tab can be had again by a click on it
    tab(&h, "Sketch").click();
    h.run_steps(3);
    assert_eq!(tab_in_front(&h), "Sketch");
    tab(&h, "View").click();
    h.run_steps(2);
    // Finish Sketch is not on the View tab: the session's sketch is ended from the Sketch tab,
    // by the button (a tab that is not Sketch is left as it is)
    tab(&h, "Sketch").click();
    h.run_steps(2);
    press(&mut h, "Finish Sketch");
    assert_eq!(tab_in_front(&h), "3D Model");
    // started again, and left through the tree or another route, with another tab in front
    start(&mut h);
    tab(&h, "View").click();
    h.run_steps(2);
    h.state_mut().shell.sketch_finish();
    h.run_steps(3);
    assert_eq!(tab_in_front(&h), "View", "the tab the person chose is left");
}

#[test]
fn the_plane_window_opens_in_the_middle_of_the_view() {
    let mut h = window();
    begin(&mut h);
    let rect = h.get_by_label("Sketch plane").rect();
    let view = h.state().shell.viewport_rects[&0];
    assert!(
        (rect.center().x - view.center().x).abs() < 30.0
            && (rect.center().y - view.center().y).abs() < 30.0,
        "window {rect:?} in view {view:?}"
    );
    assert!(rect.min.x > view.min.x + 100.0 && rect.min.y > view.min.y + 100.0);
    h.get_by_label("XY plane (top)");
}

#[test]
fn the_tools_are_pressed_in_while_in_use_and_select_and_escape_leave_them() {
    let mut h = window();
    start(&mut h);
    assert!(h.state().shell.sketch_look("Select").selected);
    press(&mut h, "Circle");
    assert_eq!(sketch(&h).tool, Tool::Circle);
    assert!(h.state().shell.sketch_look("Circle").selected);
    assert!(!h.state().shell.sketch_look("Line").selected);
    // the prompt of the tool is on the screen
    h.get_by_label("Circle: click the centre");
    press(&mut h, "Select");
    assert_eq!(sketch(&h).tool, Tool::Select);
    assert!(!h.state().shell.sketch_look("Circle").selected);
}

#[test]
fn the_format_buttons_switch_construction_grid_snap_and_auto_constrain_and_delete_removes_curves() {
    let mut h = window();
    start(&mut h);
    let f = sketch(&h).feature;
    // Snap to Grid and Show Grid: the grid shown and the snap off to begin with, as in common
    // parametric CAD (changed on purpose 3 Nov 2026, tester feedback: both were on); a press
    // switches each, another switches it back
    assert!(!sketch(&h).snap_grid && sketch(&h).show_grid);
    assert!(!h.state().shell.sketch_look("Snap to Grid").selected);
    assert!(h.state().shell.sketch_look("Show Grid").selected);
    press(&mut h, "Snap to Grid");
    assert!(sketch(&h).snap_grid && sketch(&h).show_grid);
    assert!(h.state().shell.sketch_look("Snap to Grid").selected);
    press(&mut h, "Show Grid");
    assert!(!sketch(&h).show_grid);
    press(&mut h, "Show Grid");
    press(&mut h, "Snap to Grid");
    assert!(!sketch(&h).snap_grid && sketch(&h).show_grid);
    // Construction: what is drawn after it is guide geometry
    press(&mut h, "Construction");
    assert!(sketch(&h).construction);
    assert!(h.state().shell.sketch_look("Construction").selected);
    press(&mut h, "Circle");
    click_at(&mut h, [20.0, 20.0]);
    click_at(&mut h, [30.0, 20.0]);
    idle(&mut h);
    let info = call(&h, "sketch.info", json!({"sketch": f}))["result"].clone();
    assert!(
        info["entities"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "circle" && e["construction"] == json!(true)),
        "{info}"
    );
    press(&mut h, "Construction");
    assert!(!sketch(&h).construction);
    // Auto-constrain
    press(&mut h, "Auto-constrain");
    assert!(sketch(&h).auto_constrain);
    press(&mut h, "Auto-constrain");
    assert!(!sketch(&h).auto_constrain);
    // Delete takes away what is picked, and Undo (the session's) brings it back
    press(&mut h, "Select");
    click_at(&mut h, [30.0, 20.0]);
    assert_eq!(sketch(&h).selection.len(), 1);
    press(&mut h, "Delete");
    idle(&mut h);
    assert_eq!(count(&h, "circle"), 0);
    h.state_mut().shell.run_command("Undo");
    settle(&mut h, "the circle back", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| s.view.as_ref().is_some_and(|v| !v.entities.is_empty()))
    });
    assert_eq!(count(&h, "circle"), 1);
}

#[test]
fn the_constrain_buttons_can_be_pressed_with_nothing_picked_and_grounded_fixes_a_point() {
    // (until BUG-35 they were grey until the selection fitted; now a button pressed first waits
    // for its objects to be clicked, see sketch_fixes.rs)
    let mut h = window();
    start(&mut h);
    let f = sketch(&h).feature;
    press(&mut h, "Line");
    click_at(&mut h, [10.0, 10.0]);
    click_at(&mut h, [40.0, 20.0]);
    idle(&mut h);
    press(&mut h, "Select");
    for l in [
        "Coincident",
        "Horizontal",
        "Parallel",
        "Tangent",
        "Grounded",
    ] {
        assert!(
            !button(&h, l).accesskit_node().is_disabled(),
            "{l} can be pressed with nothing picked"
        );
    }
    // what it waits for is said in the status line when it is pressed
    press(&mut h, "Horizontal");
    assert!(
        h.state().shell.status.contains("Horizontal: click a line"),
        "{}",
        h.state().shell.status
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    // a point of the line is picked: Grounded fits, and it is a constraint of the sketch
    click_at(&mut h, [40.0, 20.0]);
    assert!(
        !button(&h, "Grounded").accesskit_node().is_disabled(),
        "{:?}",
        sketch(&h).selection
    );
    press(&mut h, "Grounded");
    idle(&mut h);
    let info = call(&h, "sketch.info", json!({"sketch": f}))["result"].clone();
    assert!(
        info["constraints"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["kind"] == "fix" || c["kind"] == "ground"),
        "{info}"
    );
}

#[test]
fn export_dxf_says_why_it_cannot_be_used_and_nothing_is_sent() {
    let mut h = window();
    start(&mut h);
    assert!(button(&h, "Export DXF").accesskit_node().is_disabled());
    let look = h.state().shell.sketch_look("Export DXF");
    assert!(!look.enabled && look.why_not.is_some());
    h.state_mut().shell.sketch_press("Export DXF");
    assert!(h.state().shell.status.contains("DXF"));
}

#[test]
fn the_buttons_of_the_tab_call_what_the_old_toolbar_called() {
    use sf_gui::sketchribbon::{Button, button};
    // every tool and every constraint of the old toolbar has a button in the tab
    for t in Tool::ALL {
        let label = sf_gui::sketchribbon::label_of(Button::Tool(t)).expect("a button");
        assert_eq!(button(label), Some(Button::Tool(t)));
    }
    for kind in sf_gui::sketchedit::CONSTRAINTS {
        assert!(
            sf_gui::sketchribbon::label_of(Button::Constraint(kind)).is_some(),
            "{kind}"
        );
    }
    for b in [
        Button::Construction,
        Button::SnapToGrid,
        Button::ShowGrid,
        Button::AutoConstrain,
        Button::Delete,
        Button::Finish,
        Button::ExportDxf,
    ] {
        assert!(sf_gui::sketchribbon::label_of(b).is_some(), "{b:?}");
    }
    // and no two buttons of the tab have one name
    let mut names: Vec<&str> = ribbon::groups("Sketch")
        .iter()
        .flat_map(|g| g.items.iter().map(|i| i.label))
        .collect();
    let n = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), n);
}

#[test]
fn the_canvas_has_no_toolbar_of_its_own_any_more() {
    let mut h = window();
    start(&mut h);
    // nothing of the old row sits between the tabs of the ribbon and the canvas but the ribbon
    let canvas = h.get_by_label("Sketch canvas").rect();
    for old in ["Draw:", "Edit:", "Pattern:", "Polyline", "Fillet corner"] {
        assert!(
            h.query_all_by_label(old)
                .all(|n| n.rect().bottom() <= canvas.top()),
            "{old}"
        );
    }
    assert!(h.query_by_label("Snap to grid").is_none());
    // the list of constraints, the prompt and the status are still there
    h.get_by_label("Constraints");
    h.get_by_label("Select");
    assert!(
        h.query_by_label_contains("degrees of freedom").is_some()
            || h.query_by_label("Fully constrained").is_some()
            || h.query_by_label("Nothing drawn yet").is_some()
    );
}

/// Run 4, finding 3: a new, empty sketch has no unknowns, so the solver calls it fully
/// constrained; the status line says "Nothing drawn yet" (muted, not green) instead, and the
/// usual words come back as soon as something is drawn.
#[test]
fn an_empty_sketch_says_nothing_drawn_yet_not_fully_constrained() {
    let mut h = window();
    start(&mut h);
    idle(&mut h);
    assert!(sketch(&h).view.as_ref().unwrap().entities.is_empty());
    h.get_by_label("Nothing drawn yet");
    assert!(h.query_by_label("Fully constrained").is_none());
    press(&mut h, "Circle");
    click_at(&mut h, [20.0, 20.0]);
    click_at(&mut h, [30.0, 20.0]);
    idle(&mut h);
    assert_eq!(count(&h, "circle"), 1);
    assert!(h.query_by_label("Nothing drawn yet").is_none());
    assert!(
        h.query_all_by_label_contains("degrees of freedom")
            .next()
            .is_some()
            || h.query_by_label("Fully constrained").is_some()
    );
}

/// The names of the ribbon buttons of the Sketch tab that are drawn lit right now: pressed in
/// (a tool or option on), or showing the hover or keyboard-focus colour.
fn lit_buttons(h: &Harness<'static, App>) -> Vec<String> {
    let mut lit = Vec::new();
    for g in ribbon::groups("Sketch") {
        for it in g.items {
            let label = it.label.replace('\n', " ");
            // (options such as Snap to Grid are on by default and stay pressed in: only tools
            // and the like compete for being the one)
            if !matches!(
                sf_gui::sketchribbon::button(it.label),
                Some(sf_gui::sketchribbon::Button::Tool(_))
            ) {
                continue;
            }
            for n in h.query_all_by_role_and_label(egui::accesskit::Role::Button, &label) {
                if n.rect().min.y > 200.0 {
                    continue;
                }
                let node = n.accesskit_node();
                if node.is_focused()
                    || node
                        .toggled()
                        .is_some_and(|t| t != egui::accesskit::Toggled::False)
                {
                    lit.push(label.clone());
                }
            }
        }
    }
    lit
}

#[test]
fn right_after_start_2d_sketch_only_the_active_tool_is_lit() {
    let mut h = window();
    start(&mut h);
    // the pointer left the ribbon and nothing has the keyboard focus
    h.hover_at(egui::pos2(900.0, 600.0));
    h.run_steps(3);
    assert_eq!(sketch(&h).tool, Tool::Select);
    assert_eq!(
        lit_buttons(&h),
        ["Select"],
        "Select alone is lit; Line is not"
    );
    assert!(!h.state().shell.sketch_look("Line").selected);
}

#[test]
fn a_new_tab_under_a_still_pointer_lights_nothing_by_hover_until_the_pointer_moves() {
    // the click on Start 2D Sketch leaves the pointer over the first button of the Sketch tab
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    let at = button(&h, "Start 2D Sketch").rect().center();
    h.hover_at(at);
    h.run_steps(3);
    assert!(
        !ribbon::hover_quiet(&h.ctx),
        "an ordinary hover lights the button"
    );
    h.state_mut().shell.sketch = Some(sf_gui::sketchui::SketchEdit::new(0, 1));
    h.run_steps(3);
    assert_eq!(tab_in_front(&h), "Sketch");
    assert!(
        ribbon::hover_quiet(&h.ctx),
        "the tab changed under a pointer that did not move"
    );
    h.hover_at(egui::pos2(at.x + 3.0, at.y));
    h.run_steps(2);
    assert!(
        !ribbon::hover_quiet(&h.ctx),
        "moving the pointer ends the quiet"
    );
}

#[test]
fn each_group_of_the_sketch_tab_has_its_name_under_it_and_dimension_is_in_constrain() {
    let mut h = window();
    start(&mut h);
    for name in [
        "Create",
        "Modify",
        "Pattern",
        "Constrain",
        "Insert",
        "Format",
        "Exit",
    ] {
        let at = h.get_by_label(name).rect();
        // the name is under the buttons of its group
        let first = ribbon::groups("Sketch")
            .into_iter()
            .find(|g| g.name == name)
            .and_then(|g| g.items.first().map(|i| i.label))
            .unwrap();
        let b = button(&h, first).rect();
        assert!(
            at.min.y >= b.max.y - 1.0,
            "{name} is under {first}: {at:?} {b:?}"
        );
    }
    let dim = button(&h, "Dimension").rect();
    let constrain = h.get_by_label("Constrain").rect();
    let modify = h.get_by_label("Modify").rect();
    assert!(
        (dim.center().x - constrain.center().x).abs() < (dim.center().x - modify.center().x).abs(),
        "Dimension is above Constrain, not Modify"
    );
    assert!(dim.height() > 40.0, "a big button: {dim:?}");
}
