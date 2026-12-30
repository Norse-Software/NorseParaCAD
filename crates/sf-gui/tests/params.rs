#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The parameter table: a parameter made, changed, renamed and removed from the table, with what
//! it comes to and what is wrong with it shown, and the part following the change. Effects are
//! measured on the part in the session.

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
    let project = std::env::temp_dir().join(format!("sf-params-{}-{n}", std::process::id()));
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
    shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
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

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

fn volume(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap_or(0.0)
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

#[test]
fn a_parameter_is_made_in_the_table_and_a_feature_that_uses_it_follows_its_changes() {
    let mut h = window();
    // a new parameter: the add button waits for a good name and an expression
    let add = h.get_by_role_and_label(egui::accesskit::Role::Button, "Add parameter");
    assert!(add.accesskit_node().is_disabled());
    type_in(&mut h, "New parameter name", "1bad name");
    type_in(&mut h, "New parameter expression", "40");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Add parameter")
            .accesskit_node()
            .is_disabled(),
        "a name must not start with a digit"
    );
    type_in(&mut h, "New parameter name", "width");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add parameter")
        .click();
    settle(&mut h, "the parameter", |a| {
        a.shell.docs[0]
            .params
            .iter()
            .any(|p| p.name == "width" && p.value == 40.0)
    });
    h.run_steps(3);
    h.get_by_label("= 40 mm");
    // a box that is as wide as the parameter
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    assert!((volume(&h) - 24000.0).abs() < 1e-6);
    // the expression is changed in the table: Enter makes it so, and the part follows
    type_in(&mut h, "width expression", "50 + 10");
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the new value", |a| {
        a.shell.docs[0]
            .params
            .iter()
            .any(|p| p.name == "width" && p.value == 60.0)
    });
    assert!((volume(&h) - 60.0 * 30.0 * 20.0).abs() < 1e-6);
    h.run_steps(3);
    h.get_by_label("= 60 mm");
}

#[test]
fn a_name_with_a_space_and_enter_says_what_is_wrong_and_the_window_goes_on() {
    // the tester typed `outer raduis`, then `diameter/2` and Enter: nothing happened and nothing
    // said why, so the window seemed frozen. Now the reason is shown, and the window answers.
    let mut h = window();
    call(
        &h,
        "param.set",
        json!({"name": "diameter", "expression": "20"}),
    );
    settle(&mut h, "the first parameter", |a| {
        a.shell.docs[0].params.iter().any(|p| p.name == "diameter")
    });
    type_in(&mut h, "New parameter name", "outer raduis");
    let said = "Parameter names cannot contain spaces: use _ (outer_raduis).";
    assert!(
        h.query_by_label(said).is_some(),
        "the reason is shown under the table"
    );
    type_in(&mut h, "New parameter expression", "diameter/2");
    h.key_press(egui::Key::Enter);
    h.run_steps(3);
    assert_eq!(
        h.state().shell.status,
        said,
        "and in the status line after Enter"
    );
    let shown = h.query_all_by_label(said).count();
    // the Add button gives the same reason
    let add = h.get_by_role_and_label(egui::accesskit::Role::Button, "Add parameter");
    assert!(add.accesskit_node().is_disabled());
    // the window still answers: the name is mended and Enter adds the parameter
    type_in(&mut h, "New parameter name", "outer_radius");
    assert!(
        h.query_all_by_label(said).count() < shown,
        "the reason under the table goes when the name is good"
    );
    h.get_by_label("New parameter expression").click();
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the parameter added with Enter", |a| {
        a.shell.docs[0]
            .params
            .iter()
            .any(|p| p.name == "outer_radius" && p.value == 10.0)
    });
}

#[test]
fn the_reasons_a_parameter_name_is_refused_are_said_in_words() {
    use sf_gui::params::name_problem;
    let have = ["width".to_owned()];
    assert_eq!(name_problem("width2", &have), None);
    assert_eq!(name_problem("_x", &have), None);
    assert!(name_problem("a b", &have).unwrap().contains("use _ (a_b)"));
    assert!(
        name_problem("1x", &have)
            .unwrap()
            .contains("start with a digit")
    );
    assert!(name_problem("a/b", &have).unwrap().contains("`/`"));
    assert!(name_problem("width", &have).unwrap().contains("already"));
}

#[test]
fn an_expression_that_is_wrong_is_kept_with_a_warning_and_leaving_the_box_without_enter_changes_nothing()
 {
    let mut h = window();
    call(&h, "param.set", json!({"name": "w", "expression": "10"}));
    settle(&mut h, "the parameter", |a| {
        !a.shell.docs[0].params.is_empty()
    });
    h.run_steps(3);
    // leaving the box without Enter changes nothing at all
    type_in(&mut h, "w expression", "99");
    h.get_by_label("New parameter name").click();
    h.run_steps(4);
    assert_eq!(
        call(&h, "param.list", json!({}))["result"]["parameters"][0]["expression"],
        "10"
    );
    // a wrong expression is kept as it was typed (as in the old program), with the reason
    type_in(&mut h, "w expression", "10 +");
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the warning", |a| {
        a.shell.status.contains("cannot parse")
    });
    settle(&mut h, "the error", |a| {
        !a.shell.docs[0].params[0].error.is_empty()
    });
    h.run_steps(3);
    h.get_by_label("w: cannot parse '10 +'");
}

#[test]
fn a_parameter_that_does_not_evaluate_shows_a_warning_with_the_reason() {
    let mut h = window();
    call(&h, "param.set", json!({"name": "a", "expression": "b + 1"}));
    settle(&mut h, "the parameter", |a| {
        a.shell.docs[0].params.iter().any(|p| !p.error.is_empty())
    });
    h.run_steps(3);
    assert!(
        h.state().shell.docs[0].params[0].error.contains('b'),
        "{}",
        h.state().shell.docs[0].params[0].error
    );
}

#[test]
fn rename_changes_the_name_and_the_expressions_that_use_it_and_remove_refuses_what_is_used() {
    let mut h = window();
    call(&h, "param.set", json!({"name": "w", "expression": "10"}));
    call(&h, "param.set", json!({"name": "d", "expression": "w * 2"}));
    settle(&mut h, "both", |a| a.shell.docs[0].params.len() == 2);
    h.run_steps(3);
    // renaming w: d follows
    h.get_by_label("Parameter w").click_secondary();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Rename parameter")
        .click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_all_by_label("New parameter name")
        .next()
        .unwrap()
        .type_text("width");
    h.run_steps(2);
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the new name", |a| {
        a.shell.docs[0].params.iter().any(|p| p.name == "width")
    });
    let list = call(&h, "param.list", json!({}));
    let d = list["result"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "d")
        .unwrap();
    assert_eq!(d["expression"], "width * 2");
    // removing width is refused while d uses it, and says why
    h.run_steps(3);
    h.state_mut().shell.status.clear();
    h.get_by_label("Parameter width").click_secondary();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove parameter")
        .click();
    // (said in plain words, as a failure with its reason, not by the command's name)
    settle(&mut h, "the refusal", |a| {
        a.shell.status.starts_with("Could not ")
    });
    assert!(
        h.state()
            .shell
            .status
            .split_once(": ")
            .is_some_and(|(_, why)| !why.trim().is_empty()),
        "no reason: {}",
        h.state().shell.status
    );
    assert!(
        !h.state().shell.status.contains("param.remove"),
        "{}",
        h.state().shell.status
    );
    assert_eq!(h.state().shell.docs[0].params.len(), 2);
    // d is not used by anything: it goes
    h.run_steps(3);
    h.get_by_label("Parameter d").click_secondary();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Remove parameter")
        .click();
    settle(&mut h, "the removal", |a| a.shell.docs[0].params.len() == 1);
}

#[test]
fn what_an_agent_or_a_rule_changes_shows_in_the_table_and_an_undo_takes_a_table_change_back() {
    let mut h = window();
    call(&h, "param.set", json!({"name": "w", "expression": "10"}));
    settle(&mut h, "the parameter", |a| {
        !a.shell.docs[0].params.is_empty()
    });
    h.run_steps(3);
    // changed from outside while the box is not being typed in
    call(&h, "param.set", json!({"name": "w", "expression": "25"}));
    settle(&mut h, "the new value", |a| {
        a.shell.docs[0].params[0].value == 25.0
    });
    h.run_steps(4);
    assert_eq!(
        h.get_by_label("w expression")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("25")
    );
    // a change made in the table is one undo step
    type_in(&mut h, "w expression", "77");
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the change", |a| {
        a.shell.docs[0].params[0].value == 77.0
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the undo", |a| {
        a.shell.docs[0].params[0].value == 25.0
    });
}

/// The bracket of the examples folder, opened in a window with the properties panel up.
fn bracket_window() -> (Harness<'static, App>, usize) {
    let mut h = window();
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/bracket/Bracket.sforge");
    let r = call(&h, "document.open", json!({"path": path.to_str().unwrap()}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let id = r["result"]["doc"].as_str().unwrap().to_owned();
    settle(&mut h, "the bracket", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.id.as_deref() == Some(id.as_str()) && !d.bodies.is_empty())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.id.as_deref() == Some(id.as_str()))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(5);
    (h, at)
}

#[test]
fn the_bracket_follows_its_length_when_it_is_changed_in_the_table() {
    let (mut h, at) = bracket_window();
    let size_x = |h: &Harness<'static, App>| {
        let (lo, hi) = h.state().shell.docs[at].bounds.expect("a bracket");
        hi[0] - lo[0]
    };
    // as the example is saved: a plate 120 long, 40 wide, 6 thick, with a gusset 72 high
    assert!((size_x(&h) - 120.0).abs() < 1e-6, "{}", size_x(&h));
    type_in(&mut h, "length expression", "60");
    h.key_press(egui::Key::Enter);
    settle(&mut h, "the new length", |a| {
        a.shell.docs[at]
            .params
            .iter()
            .any(|p| p.name == "length" && p.value == 60.0)
    });
    h.run_steps(5);
    // the plate is 60 long and the bodies in the window are the ones the session now builds
    settle(&mut h, "the bodies", |a| {
        a.shell.docs[at]
            .bounds
            .is_some_and(|(lo, hi)| (hi[0] - lo[0] - 60.0).abs() < 1e-6)
    });
    assert!((size_x(&h) - 60.0).abs() < 1e-6, "{}", size_x(&h));
    let height = h.state().shell.docs[at]
        .bounds
        .map(|(lo, hi)| hi[2] - lo[2])
        .unwrap();
    // the gusset is as high as `height` (length * 0.6 = 36), so the part is 36 high, and the
    // volume is the plate (60 x 40 x 6) and the gusset (6 x 40 x 36) less where they overlap
    // (6 x 40 x 6)
    assert!((height - 36.0).abs() < 1e-6, "{height}");
    assert!((volume(&h) - 21600.0).abs() < 1e-6, "{}", volume(&h));
}

/// 6.4: a name clicked in the table goes into the number field that was typed in, and the "fx"
/// list beside a field does the same.
#[test]
fn a_parameter_name_is_put_into_the_number_field_with_the_mouse() {
    use egui::accesskit::Role;
    let mut h = window();
    call(&h, "param.set", json!({"name": "outer", "expression": 40}));
    let sketch = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sketch, "corner1": [0, 0], "corner2": [40, 30]}),
    );
    settle(&mut h, "the sketch and the parameter", |a| {
        a.shell.docs[0].params.len() == 1 && !a.shell.docs[0].features.is_empty()
    });
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Extrude").click();
    h.run_steps(8);
    let value = |h: &Harness<'static, App>| {
        h.state().shell.dialog.as_ref().unwrap().values["distance"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    h.get_by_role_and_label(Role::TextInput, "Distance (mm)")
        .click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label("Parameter outer").click();
    h.run_steps(6);
    assert_eq!(
        value(&h),
        "outer",
        "the selected number is replaced by the name"
    );
    // the "fx" list beside the field does the same, after what is typed
    h.get_by_role_and_label(Role::TextInput, "Distance (mm)")
        .type_text(" + ");
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Parameters for Distance (mm)")
        .click();
    h.run_steps(4);
    h.get_by_role_and_label(Role::Button, "Insert outer")
        .click();
    h.run_steps(6);
    assert_eq!(value(&h), "outer + outer");
}

/// 6.4: while a parameter name is typed in a number field, the names that begin with what is
/// typed are offered under it, and a click puts the whole name in place of the beginning.
#[test]
fn typing_the_start_of_a_parameter_name_offers_it_and_a_click_completes_it() {
    use egui::accesskit::Role;
    let mut h = window();
    call(
        &h,
        "param.set",
        json!({"name": "outer_radius", "expression": 40}),
    );
    call(&h, "param.set", json!({"name": "layout", "expression": 5}));
    let sketch = call(&h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"].clone();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": sketch, "corner1": [0, 0], "corner2": [40, 30]}),
    );
    settle(&mut h, "the sketch and the parameters", |a| {
        a.shell.docs[0].params.len() == 2 && !a.shell.docs[0].features.is_empty()
    });
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Extrude").click();
    h.run_steps(8);
    let value = |h: &Harness<'static, App>| {
        h.state().shell.dialog.as_ref().unwrap().values["distance"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    h.get_by_role_and_label(Role::TextInput, "Distance (mm)")
        .click();
    h.run_steps(3);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(Role::TextInput, "Distance (mm)")
        .type_text("2*out");
    h.run_steps(4);
    assert!(
        h.query_by_label("Complete layout").is_none(),
        "only names that begin with the typed word are offered"
    );
    h.get_by_label("Complete outer_radius").click();
    h.run_steps(6);
    assert_eq!(value(&h), "2*outer_radius");
}
