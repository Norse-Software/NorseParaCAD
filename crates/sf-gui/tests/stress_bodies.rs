#![allow(clippy::unwrap_used, clippy::expect_used)]
//! All the bodies of a part checked together in the Stress check window (F17.6), with the
//! mouse: "All bodies together" is chosen in the Body list, the Contact list sets bonded or
//! frictionless in the setup, Run sends `all_bodies` and the result names the contact of each
//! pair of touching bodies. The Contact list has a short tip and a long one that a real press of
//! the middle mouse button opens. The run itself skips (with `SKIPPED`) when the mesher library
//! is not there; `SF_NETGEN_REQUIRE=1` makes that a failure.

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

/// A part of two bars 10 x 10 x 50 stacked end to end (two bodies), the bottom held, 10 MPa on
/// the top, S235, element size 5, and the Stress check window open on it.
fn window_with_two_bodies() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-stress-bodies-{}-{n}", std::process::id()));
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
    // a tip shows at once in a test: nobody is waiting for it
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
        json!({"material": "Steel S235", "method": "fem", "mesh_size": 5}),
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
    settle(&mut h, "the setup", |a| {
        a.shell.stress.setup.as_ref().is_some_and(|s| {
            s["loads"].as_array().is_some_and(|l| l.len() == 1)
                && s["bodies"].as_array().is_some_and(|b| b.len() == 2)
        })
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

/// The text of a label on screen that holds `text`.
fn label_with(h: &Harness<'static, App>, text: &str) -> Option<String> {
    h.query_all_by_role(Role::Label)
        .filter_map(|n| n.accesskit_node().value())
        .find(|v| v.contains(text))
}

fn contact_in_setup(a: &App) -> Option<String> {
    a.shell
        .stress
        .setup
        .as_ref()
        .and_then(|s| s["options"]["contact"].as_str().map(str::to_owned))
}

#[test]
fn all_bodies_and_the_contact_are_chosen_with_the_mouse() {
    let mut h = window_with_two_bodies();
    // the Contact list is there because the part has two bodies; bonded is the default
    h.get_by_role_and_label(Role::ComboBox, "Contact");
    assert_eq!(
        sf_gui::analysisui::contact_name(&h.state().shell.stress.setup.clone().unwrap()["options"]),
        "Bonded"
    );
    choose(&mut h, "Contact", "Frictionless");
    settle(&mut h, "frictionless in the setup", |a| {
        contact_in_setup(a).as_deref() == Some("frictionless")
    });
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.set_options");
    assert_eq!(args["contact"], "frictionless");
    choose(&mut h, "Contact", "Bonded");
    settle(&mut h, "bonded again", |a| {
        a.shell.stress.setup.is_some() && contact_in_setup(a).is_none()
    });
    // All bodies together in the Body list, then one body again, then all of them
    choose(&mut h, "Body", sf_gui::analysisui::ALL_BODIES);
    assert!(h.state().shell.stress.all_bodies);
    assert!(h.state().shell.stress.body.is_none());
    choose(&mut h, "Body", "Solid2");
    assert!(!h.state().shell.stress.all_bodies);
    assert_eq!(h.state().shell.stress.body.as_deref(), Some("Solid2"));
    choose(&mut h, "Body", sf_gui::analysisui::ALL_BODIES);
    assert!(h.state().shell.stress.all_bodies);
    // Run sends all_bodies (and no body)
    h.get_by_role_and_label(Role::Button, "Run").click();
    h.run_steps(2);
    let (name, args) = h.state().shell.stress.last.clone().unwrap();
    assert_eq!(name, "analysis.check");
    assert_eq!(args["all_bodies"], json!(true));
    assert!(args.get("body").is_none());
    if !mesher() {
        return;
    }
    settle(&mut h, "the result", |a| {
        !a.shell.stress.busy && a.shell.stress.result.is_some()
    });
    h.run_steps(3);
    let r = h.state().shell.stress.result.clone().unwrap();
    assert_eq!(r["all_bodies"], json!(true));
    assert_eq!(r["status"], "ok");
    // the window names the contact and the force through it (1000 N), and both bodies
    let line = label_with(&h, "Contact bonded").expect("the contact line");
    assert!(line.contains("Solid1") && line.contains("Solid2"), "{line}");
    assert!(line.contains("1000 N"), "{line}");
    assert!(label_with(&h, "Body: Solid1 + Solid2").is_some());
    // the colour map covers both bars
    let o = h.state().shell.stress.overlay.clone().unwrap();
    assert!(o.positions.iter().any(|p| p[2] < 1.0));
    assert!(o.positions.iter().any(|p| p[2] > 99.0));
}

#[test]
fn the_contact_list_has_a_short_and_a_long_tip() {
    let mut h = window_with_two_bodies();
    let mut at = h
        .get_by_role_and_label(Role::ComboBox, "Contact")
        .rect()
        .center();
    for _ in 0..20 {
        h.hover_at(at);
        h.run_steps(2);
        let now = h
            .get_by_role_and_label(Role::ComboBox, "Contact")
            .rect()
            .center();
        if now == at {
            break;
        }
        at = now;
    }
    h.run_steps(6);
    let (short, long) = sf_gui::tips::tip("stress:Contact").unwrap();
    assert!(long.len() <= 330);
    h.get_by_label(short);
    assert!(h.query_by_label(long).is_none(), "the long tip waits");
    press(&mut h, at, egui::PointerButton::Middle);
    h.run_steps(2);
    h.get_by_label(long);
    // the middle press did not open the list or change the contact
    assert!(contact_in_setup(h.state()).is_none());
    // the Body list's tip says what All bodies together does
    let (_, body_long) = sf_gui::tips::tip("stress:Body").unwrap();
    assert!(body_long.contains("All bodies together"));
}
