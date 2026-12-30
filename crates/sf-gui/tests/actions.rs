#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the buttons do: every button of the ribbon does something real, or says in which step of
//! the plan it comes; the ones that are commands run on the session (the same commands an agent
//! calls) and their effects are measured on the part, not on the status line.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::actions::{Do, Needs, action};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::ribbon;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// A window with a session and an empty part, as the program starts.
fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-actions-{}-{n}", std::process::id()));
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
            t.elapsed() < Duration::from_secs(15),
            "waited for {what}: {:?}",
            (
                h.state().shell.active,
                h.state().shell.home,
                h.state()
                    .shell
                    .docs
                    .iter()
                    .map(|d| (d.id.clone(), d.title.clone(), d.kind == Kind::Assembly))
                    .collect::<Vec<_>>()
            )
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

fn volume(h: &Harness<'static, App>) -> f64 {
    let r = call(h, "part.measure", json!({}));
    r["result"]["bodies"][0]["volume"].as_f64().unwrap_or(0.0)
}

fn press(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

#[test]
fn every_button_of_every_tab_does_something_or_says_when_it_comes() {
    let mut labels = Vec::new();
    for tab in [
        "File", "3D Model", "Assembly", "Inspect", "Manage", "View", "Sculpt",
    ] {
        for g in ribbon::groups(tab) {
            for it in g.items {
                labels.push(it.label);
            }
        }
    }
    for l in [
        "New",
        "Open",
        "Save",
        "Undo",
        "Redo",
        "Fit",
        "Iso",
        "Orthographic",
        "Grid",
        "Measure",
    ] {
        labels.push(l);
    }
    assert!(labels.len() > 90, "{}", labels.len());
    for l in &labels {
        let a = action(l);
        assert!(
            a.is_some(),
            "{l} is a button that does nothing and says nothing"
        );
        if let Some(Do::Later(step)) = a {
            assert!(
                [
                    "F10.2", "F10.3", "F10.4", "F10.5", "F10.5c", "F10.6", "F10.7", "F10.8", "F12"
                ]
                .contains(&step),
                "{l}: {step}"
            );
        }
    }
    let commands: Vec<&&str> = labels
        .iter()
        .filter(|l| matches!(action(l), Some(Do::Command { .. })))
        .collect();
    assert!(commands.len() >= 9, "{commands:?}");
}

#[test]
fn a_button_away_from_what_it_works_on_says_so() {
    let mut h = window();
    // (this was the last button that said "not made yet (F12)": Flange was the example until the
    // sheet-metal windows were made, F13.9, Weld until its window was made, and G-code until the
    // cutting sheet's program was made, wave 2A, 1 Nov 2026. No button is left unmade.)
    h.state_mut().shell.run_command("G-code");
    assert_eq!(
        h.state().shell.status,
        "G-code: it works on a cutting sheet"
    );
    for t in [
        "File", "3D Model", "Assembly", "Inspect", "Manage", "View", "Sketch", "Print",
    ] {
        for g in ribbon::groups(t) {
            for it in g.items {
                assert!(
                    !matches!(action(it.key), Some(Do::Later(_))),
                    "{} says it is not made",
                    it.key
                );
            }
        }
    }
}

#[test]
fn the_solids_are_made_on_the_part_in_the_session_and_undo_and_redo_work_it() {
    let mut h = window();
    assert_eq!(volume(&h), 0.0, "an empty part");
    press(&mut h, 1, "Box");
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    let box_v = 40.0 * 30.0 * 20.0;
    assert!((volume(&h) - box_v).abs() < 1e-6, "{}", volume(&h));
    // a second solid joins the first
    press(&mut h, 1, "Cylinder");
    settle(&mut h, "the cylinder", |a| {
        a.shell.status.starts_with("Added")
    });
    let v = volume(&h);
    let cyl_v = std::f64::consts::PI * 10.0 * 10.0 * 30.0;
    assert!(v > box_v && v < box_v + cyl_v + 1e-6, "{v}");
    // undo from the button of the quick bar takes the cylinder back; redo gives it again
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Undo")
        .click();
    settle(&mut h, "the undo", |a| a.shell.status == "Undone");
    assert!((volume(&h) - box_v).abs() < 1e-6);
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Redo")
        .click();
    settle(&mut h, "the redo", |a| a.shell.status == "Done again");
    assert!((volume(&h) - v).abs() < 1e-6);
    // every one of the five solids can be made
    for (label, kind) in [("Sphere", "sphere"), ("Cone", "cone"), ("Torus", "torus")] {
        let before = call(&h, "part.measure", json!({}))["result"]["bodies"][0]["faces"]
            .as_u64()
            .unwrap_or(0);
        press(&mut h, 1, label);
        settle(&mut h, kind, |a| a.shell.status.starts_with("Added"));
        let after = call(&h, "part.measure", json!({}))["result"]["bodies"][0]["faces"]
            .as_u64()
            .unwrap_or(0);
        assert_ne!(before, after, "{label} changed the part");
        h.state_mut().shell.status.clear();
    }
}

#[test]
fn mass_properties_says_what_the_part_weighs_and_holds() {
    let mut h = window();
    press(&mut h, 2, "Mass Properties");
    settle(&mut h, "the answer", |a| {
        a.shell.status.contains("nothing to measure") || a.shell.status.starts_with("Mass")
    });
    h.state_mut().shell.status.clear();
    press(&mut h, 1, "Box");
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    press(&mut h, 2, "Mass Properties");
    settle(&mut h, "the answer", |a| {
        a.shell.status.contains("volume 24000 mm³")
    });
}

#[test]
fn a_button_that_cannot_work_here_is_greyed_and_does_nothing() {
    let mut h = window();
    // the part is a part: the assembly buttons are off, the part's are on
    h.state_mut().shell.ribbon_tab = 2;
    h.run_steps(3);
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Interference")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        !h.get_by_role_and_label(egui::accesskit::Role::Button, "Mass Properties")
            .accesskit_node()
            .is_disabled()
    );
    // and in a window with only examples (no session) none of the commands can be given
    let mut app = App::new(Shell::new(vec![Doc::new(
        "Look.pdat",
        Kind::Part,
        vec![],
        vec![],
    )]));
    app.shell.ribbon_tab = 1;
    let mut e = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), app);
    e.run();
    assert!(
        e.get_by_role_and_label(egui::accesskit::Role::Button, "Box")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        !e.get_by_role_and_label(egui::accesskit::Role::Button, "Extrude")
            .accesskit_node()
            .is_disabled()
    );
    assert!(!e.state().shell.can_run("Box"));
    e.state_mut().shell.run_command("Box");
    assert!(
        e.state().shell.status.contains("no session"),
        "{}",
        e.state().shell.status
    );
}

#[test]
fn an_assembly_in_the_session_turns_on_the_assembly_buttons() {
    let mut h = window();
    let r = call(&h, "assembly.new", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the assembly", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].kind == Kind::Assembly && a.shell.active == 1
    });
    h.run_steps(3);
    let tab = h.state().shell.ribbon_tab;
    assert!(tab <= 4);
    h.state_mut().shell.ribbon_tab = 1; // an assembly's own tab (Assembly)
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Interference")
        .click();
    settle(&mut h, "the answer", |a| {
        a.shell.status == "No components overlap"
    });
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Bill of Materials")
        .click();
    settle(&mut h, "the bill", |a| {
        a.shell.status.starts_with("Bill of materials")
    });
    assert_eq!(action("Interference"), action("Interference"));
    assert!(matches!(
        action("Interference"),
        Some(Do::Command {
            needs: Needs::Assembly,
            ..
        })
    ));
}

#[test]
fn exit_and_the_window_buttons_work_in_the_window_itself() {
    let mut h = window();
    press(&mut h, 3, "Parameters");
    h.get_by_label("Properties tab");
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 0;
    h.run_steps(3);
    assert!(!h.state().shell.quit);
    // the orthographic button turns the projection
    let before = h.state().shell.docs[0].camera.perspective;
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Orthographic")
        .click();
    h.run_steps(3);
    assert_ne!(h.state().shell.docs[0].camera.perspective, before);
    // Exit asks the window to close (which goes on asking until it has: a few steps, not a run)
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Exit")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.quit);
}
