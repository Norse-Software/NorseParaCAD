#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Rules in the window: written, checked, saved, run, and the form a rule asks answered with the
//! part following. Effects are measured on the part in the session and compared with what the
//! commands an agent gives do.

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

/// A part: a box as wide as the parameter `width` (40), 30 deep and 20 high.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-rules-ui-{}-{n}", std::process::id()));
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
    call(&h, "param.set", json!({"name": "width", "expression": 40}));
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    h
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

fn open_rules(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Rules")
        .click();
    h.run_steps(3);
    settle(h, "the rules", |a| a.shell.rules.is_some());
    h.run_steps(3);
}

fn rules_in_session(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "rule.list", json!({}))["rules"]
        .as_array()
        .unwrap()
        .clone()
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

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn width(h: &Harness<'static, App>) -> f64 {
    let list = call(h, "param.list", json!({}));
    list["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == "width")
        .unwrap()["value"]
        .as_f64()
        .unwrap()
}

#[test]
fn a_rule_is_written_checked_saved_run_and_switched_off() {
    let mut h = window();
    open_rules(&mut h);
    h.get_by_label("None yet.");
    press(&mut h, "New rule");
    settle(&mut h, "the rule", |a| {
        a.shell
            .rules
            .as_ref()
            .is_some_and(|w| w.rules.len() == 1 && w.sel.is_some())
    });
    h.run_steps(3);
    assert_eq!(rules_in_session(&h).len(), 1, "made in the session");
    // a script with a mistake: the check says where
    type_into(&mut h, "Rule script", "let x = ;");
    press(&mut h, "Check the script");
    settle(&mut h, "the check", |a| {
        a.shell
            .rules
            .as_ref()
            .is_some_and(|w| w.note.starts_with("Line 1"))
    });
    assert!(h.state().shell.rules.as_ref().unwrap().note_is_error);
    // a good one, that sets a parameter and says something
    type_into(
        &mut h,
        "Rule script",
        "params.width = 77.0;\nlog(\"width is\", params.width);",
    );
    press(&mut h, "Check the script");
    settle(&mut h, "the check", |a| {
        a.shell
            .rules
            .as_ref()
            .is_some_and(|w| w.note == "The script is fine")
    });
    type_into(&mut h, "Rule name", "Wider");
    press(&mut h, "Save the rule");
    settle(&mut h, "saved", |a| {
        a.shell
            .rules
            .as_ref()
            .is_some_and(|w| w.rules[0].name == "Wider")
    });
    let kept = rules_in_session(&h)[0].clone();
    assert_eq!(
        (
            kept["name"].clone(),
            kept["source"].as_str().unwrap().contains("77.0")
        ),
        (json!("Wider"), true)
    );
    // run it: the parameter changes, and what it said is shown
    press(&mut h, "Run the rule");
    settle(&mut h, "the run", |a| {
        a.shell
            .rules
            .as_ref()
            .is_some_and(|w| w.note.contains("width is"))
    });
    let note = h.state().shell.rules.as_ref().unwrap().note.clone();
    assert!(
        note.contains("Wider set width") && note.contains("width is 77"),
        "{note}"
    );
    assert_eq!(width(&h), 77.0);
    // the triggers are written with it
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "After every change")
        .click();
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Switched on")
        .click();
    h.run_steps(3);
    press(&mut h, "Save the rule");
    settle(&mut h, "saved again", |a| {
        a.shell
            .rules
            .as_ref()
            .is_some_and(|w| w.rules[0].on_rebuild && !w.rules[0].enabled)
    });
    let kept = rules_in_session(&h)[0].clone();
    assert_eq!(
        (kept["on_rebuild"].clone(), kept["enabled"].clone()),
        (json!(true), json!(false))
    );
    // and it is taken away
    press(&mut h, "Remove the rule");
    settle(&mut h, "removed", |a| {
        a.shell.rules.as_ref().is_some_and(|w| w.rules.is_empty())
    });
    assert!(rules_in_session(&h).is_empty());
}

#[test]
fn a_rule_that_asks_a_form_gets_it_answered_with_the_part_following_the_slider() {
    let mut h = window();
    let src = r#"let ok = form("Size", [note("Drag to size it."), slider("width", 20, 200, 5)]);
log(if ok { "answered" } else { "nobody answered" });"#;
    call(
        &h,
        "rule.add",
        json!({"name": "Size", "source": src, "button": true}),
    );
    open_rules(&mut h);
    h.get_by_label("Size").click();
    h.run_steps(3);
    press(&mut h, "Run the rule");
    settle(&mut h, "the form", |a| a.shell.rule_form.is_some());
    h.run_steps(3);
    // the form: its note and its slider at the width the part has
    h.get_by_label("Drag to size it.");
    h.get_by_role_and_label(egui::accesskit::Role::Slider, "width");
    assert_eq!(
        h.state().shell.rule_form.as_ref().unwrap().values["width"],
        json!(40.0)
    );
    // nothing was changed by asking
    assert_eq!(width(&h), 40.0);
    // an answer: the part is shown with it before OK, and not changed
    h.state_mut()
        .shell
        .rule_form
        .as_mut()
        .unwrap()
        .values
        .insert("width".into(), json!(120.0));
    settle(&mut h, "a preview", |a| {
        a.shell.rule_form.as_ref().is_some_and(|f| {
            !f.inflight
                && f.previews >= 1
                && f.asked.as_ref().is_some_and(|x| x["width"] == json!(120.0))
        })
    });
    h.run_steps(2);
    let preview = h.state().shell.docs[0]
        .preview
        .as_ref()
        .expect("the part with the answer")
        .clone();
    let (lo, hi) = sf_viewport::bounds_of(&preview).unwrap();
    assert!(
        (hi[0] - lo[0] - 120.0).abs() < 1e-6,
        "the box is 120 wide in the preview: {lo:?} {hi:?}"
    );
    assert_eq!(width(&h), 40.0);
    // OK gives the answer for real
    press(&mut h, "OK");
    settle(&mut h, "the answer", |a| {
        a.shell.rule_form.is_none()
            && a.shell
                .rules
                .as_ref()
                .is_some_and(|w| w.note.contains("answered"))
    });
    assert_eq!(width(&h), 120.0);
    assert!(h.state().shell.docs[0].preview.is_none());
    // the same by the command an agent gives, in another session
    let other = sf_mcp::start_session(None);
    other.call("part.new", json!({}));
    other.call("param.set", json!({"name": "width", "expression": 40}));
    other.call(
        "feature.add_primitive",
        json!({"kind": "box", "a": "width", "b": 30, "c": 20}),
    );
    other.call("rule.add", json!({"name": "Size", "source": src}));
    other.call(
        "rule.run",
        json!({"rule": "Size", "answers": {"width": 120}}),
    );
    let theirs = other.call("part.measure", json!({}))["result"]["bodies"][0]["volume"]
        .as_f64()
        .unwrap();
    let ours = call(&h, "part.measure", json!({}))["bodies"][0]["volume"]
        .as_f64()
        .unwrap();
    assert!(
        (ours - theirs).abs() < 1e-6 && (ours - 120.0 * 30.0 * 20.0).abs() < 1e-6,
        "{ours} {theirs}"
    );
}

#[test]
fn a_form_can_be_cancelled_and_a_choice_and_a_number_are_answered_too() {
    let mut h = window();
    let src = r#"form("Pick", [slider("width", 20, 200, 5), choice("material", ["Steel, Mild", "Aluminium 6061"])]);"#;
    call(&h, "rule.add", json!({"name": "Pick", "source": src}));
    open_rules(&mut h);
    h.get_by_label("Pick").click();
    h.run_steps(3);
    press(&mut h, "Run the rule");
    settle(&mut h, "the form", |a| a.shell.rule_form.is_some());
    h.run_steps(3);
    // the choice is a drop-down with its name (a label beside it has the same words)
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, "material");
    // cancel: nothing changes, nothing is left showing
    h.state_mut()
        .shell
        .rule_form
        .as_mut()
        .unwrap()
        .values
        .insert("width".into(), json!(100.0));
    settle(&mut h, "a preview", |a| {
        a.shell
            .rule_form
            .as_ref()
            .is_some_and(|f| !f.inflight && f.previews >= 1)
    });
    press(&mut h, "Cancel");
    assert!(h.state().shell.rule_form.is_none() && h.state().shell.docs[0].preview.is_none());
    assert_eq!(width(&h), 40.0);
    // the choice, answered
    press(&mut h, "Run the rule");
    settle(&mut h, "the form again", |a| a.shell.rule_form.is_some());
    h.state_mut()
        .shell
        .rule_form
        .as_mut()
        .unwrap()
        .values
        .insert("material".into(), json!("Aluminium 6061"));
    h.state_mut()
        .shell
        .rule_form
        .as_mut()
        .unwrap()
        .values
        .insert("width".into(), json!(60.0));
    settle(&mut h, "a preview", |a| {
        a.shell.rule_form.as_ref().is_some_and(|f| {
            !f.inflight
                && f.asked
                    .as_ref()
                    .is_some_and(|x| x["material"] == json!("Aluminium 6061"))
        })
    });
    press(&mut h, "OK");
    settle(&mut h, "answered", |a| a.shell.rule_form.is_none());
    settle(&mut h, "the material", |a| {
        a.shell.docs[0].material == "Aluminium 6061"
    });
    assert_eq!(width(&h), 60.0);
}

#[test]
fn a_wrong_answer_is_said_in_the_form_and_ok_waits() {
    let mut h = window();
    // a rule that sets an impossible width in its form: the slider's range is 20 to 200
    let src = r#"form("Size", [slider("width", 20, 200, 5)]);"#;
    call(&h, "rule.add", json!({"name": "Size", "source": src}));
    open_rules(&mut h);
    h.get_by_label("Size").click();
    h.run_steps(3);
    press(&mut h, "Run the rule");
    settle(&mut h, "the form", |a| a.shell.rule_form.is_some());
    h.state_mut()
        .shell
        .rule_form
        .as_mut()
        .unwrap()
        .values
        .insert("width".into(), json!(500.0));
    settle(&mut h, "a preview", |a| {
        a.shell
            .rule_form
            .as_ref()
            .is_some_and(|f| !f.inflight && f.previews >= 1)
    });
    h.run_steps(3);
    let e = h.state().shell.rule_form.as_ref().unwrap().error.clone();
    assert!(e.is_some(), "the answer is outside the slider");
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
            .accesskit_node()
            .is_disabled()
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.rule_form.is_none());
}

#[test]
fn a_script_feature_is_written_in_a_window_with_the_part_shown_as_it_would_be_and_changed_by_double_click()
 {
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Code")
        .click();
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    h.get_by_label("The script (Rhai) is needed.");
    type_into(
        &mut h,
        "The script (Rhai)",
        "result(box(10.0, 20.0, 30.0));",
    );
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
    let preview = h.state().shell.docs[0]
        .preview
        .clone()
        .expect("the part with the solid");
    assert_eq!(preview.len(), 2, "the box and the new body");
    press(&mut h, "OK");
    settle(&mut h, "the feature", |a| {
        a.shell.docs[0].features.iter().any(|f| f.kind == "code")
    });
    settle(&mut h, "its body", |a| a.shell.docs[0].bodies.len() == 2);
    let vol = call(&h, "part.measure", json!({}))["bodies"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|b| b["volume"].as_f64())
        .fold(0.0, f64::max);
    assert!(vol >= 6000.0 - 1e-6, "{vol}");
    // a script with a mistake is added, and says where it went wrong
    h.state_mut().shell.run_command("Code");
    h.run_steps(3);
    type_into(&mut h, "The script (Rhai)", "result(box(10.0, ");
    settle(&mut h, "a preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| d.asked.is_some() && !d.inflight && d.previews > 0)
    });
    h.run_steps(2);
    assert!(
        h.state().shell.dialog.as_ref().unwrap().error.is_some(),
        "{:?}",
        h.state().shell.dialog.as_ref().unwrap().error
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    // the script of the feature there is comes up in the same window
    let id = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "code")
        .unwrap()
        .id;
    h.state_mut().shell.feature_edit_request(id);
    settle(&mut h, "its window", |a| a.shell.dialog.is_some());
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.as_ref().unwrap().values["source"]
            .as_str()
            .unwrap()
            .contains("box(10.0, 20.0, 30.0)")
    );
}

#[test]
fn the_scripts_window_says_what_may_run_and_shows_the_language() {
    let mut h = window();
    call(
        &h,
        "rule.add",
        json!({"name": "A", "source": "log(\"x\");"}),
    );
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Scripts")
        .click();
    settle(&mut h, "the facts", |a| {
        a.shell
            .scripts
            .as_ref()
            .is_some_and(|w| w.status.is_some() && w.legacy.is_some() && w.help.is_some())
    });
    h.run_steps(3);
    h.get_by_label_contains(
        "This document has 1 rule(s) and 0 script feature(s). Its scripts may run.",
    );
    h.get_by_label("Nothing waits to be written again.");
    h.get_by_label_contains("Rules in Norse ParaCAD");
    // the other topic
    h.get_by_label("From Python to Rhai").click();
    h.run_steps(3);
    assert!(h.state().shell.scripts.as_ref().unwrap().topic_porting);
}
