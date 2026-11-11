#![allow(clippy::unwrap_used, clippy::expect_used)]
//! All the bodies together in the Stress check window, second part (F17.6), with the mouse: a
//! material list per body (`analysis.set_body_material`), and for a frictionless contact the
//! gap that may close (typed) and the Hold sideways box (`contact_stabilise`). Each has a short
//! tip and a long one that a real press of the middle mouse button opens. The run of a body held
//! only through a frictionless contact skips (with `SKIPPED`) when the mesher library is not
//! there; `SF_NETGEN_REQUIRE=1` makes that a failure.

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

/// The index of the Inspect tab among the tabs of a part.
const INSPECT: usize = 2;

fn mesher() -> bool {
    match sf_netgen::Mesher::load() {
        Ok(_) => true,
        Err(e) => {
            assert!(
                std::env::var("SF_NETGEN_REQUIRE").as_deref() != Ok("1"),
                "the mesher is required: {e}"
            );
            eprintln!("SKIPPED: {e}");
            false
        }
    }
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(90), "waited for {what}");
        std::thread::sleep(Duration::from_millis(10));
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
    assert_eq!(r["ok"], true, "{name}: {r}");
    r["result"].clone()
}

/// Two bars 10 x 10 x 50 stacked (two bodies), the bottom held, 10 MPa on the top, S235,
/// element size 5, frictionless, and the Stress check window open on it.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-stress-bodies-more-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 1100.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 50}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 10, "c": 50, "origin": [0, 0, 50], "operation": "new"}),
    );
    call(
        &h,
        "analysis.set_options",
        json!({"material": "Steel S235", "method": "fem", "mesh_size": 5, "contact": "frictionless"}),
    );
    call(
        &h,
        "analysis.add_support",
        json!({"face": {"near": [5, 5, 0]}}),
    );
    call(
        &h,
        "analysis.add_load",
        json!({"kind": "pressure", "face": {"near": [5, 5, 100]}, "pressure": 10}),
    );
    settle(&mut h, "the bars", |a| a.shell.docs[0].bodies.len() == 2);
    h.state_mut().shell.ribbon_tab = INSPECT;
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Stress check")
        .click();
    h.run_steps(3);
    settle(&mut h, "the setup and the materials", |a| {
        a.shell.stress.setup.as_ref().is_some_and(|s| {
            s["loads"].as_array().is_some_and(|l| l.len() == 1)
                && s["body_materials_used"]
                    .as_array()
                    .is_some_and(|b| b.len() == 2)
        }) && !a.shell.stress.materials.is_empty()
    });
    h.run_steps(3);
    h
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(Role::ComboBox, list).click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

/// A real press and release of a mouse button at `at`.
fn press(h: &mut Harness<'static, App>, at: egui::Pos2, button: egui::PointerButton) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

/// Open the folded list of the bodies' materials (a click on its header).
fn open_materials(h: &mut Harness<'static, App>) {
    h.get_all_by_label_contains("Materials of the bodies")
        .next()
        .expect("the header")
        .click();
    h.run_steps(3);
}

fn setup(a: &App) -> Value {
    a.shell.stress.setup.clone().unwrap_or(Value::Null)
}

fn label_with(h: &Harness<'static, App>, text: &str) -> Option<String> {
    h.query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .find(|v| v.contains(text))
}

#[test]
fn each_body_gets_its_material_from_its_own_list() {
    let mut h = window();
    // folded away at first; one list per body, the part's material shown until one is given
    assert!(
        h.query_by_role_and_label(Role::ComboBox, "Material of Solid1")
            .is_none()
    );
    open_materials(&mut h);
    for b in ["Solid1", "Solid2"] {
        h.get_by_role_and_label(Role::ComboBox, &format!("Material of {b}"));
    }
    assert_eq!(
        sf_gui::analysisui::body_material_text(&setup(h.state()), "Solid2"),
        "Steel S235 (as the part)"
    );
    choose(&mut h, "Material of Solid2", "Aluminium 6061-T6");
    settle(&mut h, "the body's material", |a| {
        setup(a)["body_materials"]["Solid2"] == json!("Aluminium 6061-T6")
    });
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.set_body_material");
    assert_eq!(args["body"], "Solid2");
    assert_eq!(args["material"], "Aluminium 6061-T6");
    h.run_steps(3);
    assert_eq!(
        sf_gui::analysisui::body_material_text(&setup(h.state()), "Solid2"),
        "Aluminium 6061-T6"
    );
    // the other body is untouched; Same as the part goes back
    assert!(setup(h.state())["body_materials"]["Solid1"].is_null());
    choose(
        &mut h,
        "Material of Solid2",
        sf_gui::analysisui::SAME_AS_PART,
    );
    settle(&mut h, "back to the part's", |a| {
        setup(a).is_object() && setup(a)["body_materials"]["Solid2"].is_null()
    });
    assert_eq!(
        h.state().shell.stress.last.clone().unwrap().1["material"],
        ""
    );
}

#[test]
fn the_gap_is_typed_and_hold_sideways_is_ticked_for_a_frictionless_contact() {
    let mut h = window();
    let field = |h: &Harness<'static, App>| {
        h.get_by_role_and_label(Role::TextInput, "Contact gap")
            .accesskit_node()
            .value()
            .unwrap_or_default()
    };
    assert_eq!(field(&h), "");
    let type_in = |h: &mut Harness<'static, App>, text: &str| {
        h.get_by_role_and_label(Role::TextInput, "Contact gap")
            .click();
        h.run_steps(2);
        h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
        if text.is_empty() {
            h.key_press(egui::Key::Backspace);
        } else {
            h.get_by_role_and_label(Role::TextInput, "Contact gap")
                .type_text(text);
        }
        h.run_steps(2);
        h.key_press(egui::Key::Enter);
        h.run_steps(4);
    };
    type_in(&mut h, "0.5");
    settle(&mut h, "the gap", |a| {
        setup(a)["options"]["contact_gap"] == json!(0.5)
    });
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.set_options");
    assert_eq!(args["contact_gap"], json!(0.5));
    h.run_steps(3);
    assert_eq!(field(&h), "0.5");
    // not a number from 0 to 50: not sent, and the window says what to type
    type_in(&mut h, "80");
    let e = h.state().shell.stress.error.clone().expect("an error");
    assert!(e.contains("from 0 to 50"), "{e}");
    // the window itself refused it: nothing was sent
    let (_, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(args["contact_gap"], json!(0.5), "{args}");
    assert_eq!(setup(h.state())["options"]["contact_gap"], json!(0.5));
    // empty: touching faces only again
    type_in(&mut h, "");
    settle(&mut h, "no gap", |a| {
        setup(a).is_object() && setup(a)["options"]["contact_gap"].is_null()
    });
    // Hold sideways, ticked and unticked with the mouse
    h.get_by_role_and_label(Role::CheckBox, "Hold sideways")
        .click();
    h.run_steps(2);
    settle(&mut h, "held sideways", |a| {
        setup(a)["options"]["contact_stabilise"] == json!(true)
    });
    h.run_steps(3);
    h.get_by_role_and_label(Role::CheckBox, "Hold sideways")
        .click();
    h.run_steps(2);
    settle(&mut h, "not held sideways", |a| {
        setup(a).is_object() && setup(a)["options"]["contact_stabilise"].is_null()
    });
    // with a bonded contact the two are not shown
    choose(&mut h, "Contact", "Bonded");
    settle(&mut h, "bonded", |a| {
        setup(a).is_object() && setup(a)["options"]["contact"].is_null()
    });
    h.run_steps(3);
    assert!(
        h.query_by_role_and_label(Role::TextInput, "Contact gap")
            .is_none()
    );
    assert!(
        h.query_by_role_and_label(Role::CheckBox, "Hold sideways")
            .is_none()
    );
}

#[test]
fn the_new_controls_have_a_short_and_a_long_tip_opened_by_the_middle_button() {
    let mut h = window();
    open_materials(&mut h);
    for (role, label, key) in [
        (Role::ComboBox, "Material of Solid1", "stress:Body material"),
        (Role::TextInput, "Contact gap", "stress:Contact gap"),
        (Role::CheckBox, "Hold sideways", "stress:Hold sideways"),
    ] {
        // the pointer away first, so each tip starts afresh
        h.hover_at(egui::pos2(5.0, 1095.0));
        h.run_steps(4);
        let mut at = h.get_by_role_and_label(role, label).rect().center();
        for _ in 0..20 {
            h.hover_at(at);
            h.run_steps(2);
            let now = h.get_by_role_and_label(role, label).rect().center();
            if now == at {
                break;
            }
            at = now;
        }
        h.run_steps(6);
        let (short, long) = sf_gui::tips::tip(key).unwrap();
        assert!(short.len() <= 60, "{key}: {short}");
        assert!(long.len() <= 330, "{key}: {long}");
        assert!(long.ends_with('.'), "{key}");
        assert!(
            long.matches(". ").count() < 4,
            "{key}: at most four sentences"
        );
        h.get_by_label(short);
        assert!(
            h.query_by_label(long).is_none(),
            "{key}: the long tip waits"
        );
        press(&mut h, at, egui::PointerButton::Middle);
        h.run_steps(2);
        h.get_by_label(long);
    }
    // the middle presses changed nothing
    let s = setup(h.state());
    assert!(s["body_materials"].as_object().is_none_or(|o| o.is_empty()));
    assert!(s["options"]["contact_stabilise"].is_null());
}

#[test]
fn a_body_held_only_through_a_frictionless_contact_is_checked_when_held_sideways() {
    let mut h = window();
    h.get_by_role_and_label(Role::CheckBox, "Hold sideways")
        .click();
    h.run_steps(2);
    settle(&mut h, "held sideways", |a| {
        setup(a)["options"]["contact_stabilise"] == json!(true)
    });
    choose(&mut h, "Body", sf_gui::analysisui::ALL_BODIES);
    h.get_by_role_and_label(Role::Button, "Run").click();
    h.run_steps(2);
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.check");
    assert_eq!(args["all_bodies"], json!(true));
    if !mesher() {
        return;
    }
    settle(&mut h, "the result", |a| {
        !a.shell.stress.busy && (a.shell.stress.result.is_some() || a.shell.stress.error.is_some())
    });
    h.run_steps(3);
    assert!(
        h.state().shell.stress.error.is_none(),
        "{:?}",
        h.state().shell.stress.error
    );
    let r = h.state().shell.stress.result.clone().unwrap();
    assert_eq!(r["contact"]["kind"], "frictionless");
    assert!(r["contact"]["stabilise_n_per_mm3"].as_f64().unwrap() > 0.0);
    let line = label_with(&h, "Contact frictionless").expect("the contact line");
    assert!(line.contains("1000 N"), "{line}");
}
