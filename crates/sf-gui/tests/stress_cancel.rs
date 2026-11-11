#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Stress check window while a long finite element check runs (wave 2B): a progress bar
//! with the stage and how far the check got, a Cancel button that stops it within about a second
//! and says "Cancelled.", and the part left as it was. The bar and the button have a short tip and
//! a long one that a real press of the middle mouse button opens. Skips (with `SKIPPED`) when the
//! mesher library is not there; `SF_NETGEN_REQUIRE=1` makes that a failure.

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

/// A part with a block 100 x 50 x 50 set up for a finite element check at 4 mm (many seconds of
/// meshing and solving), and the Stress check window open on it.
fn window_with_a_large_check() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-stress-cancel-{}-{n}", std::process::id()));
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
    // a tip shows at once in a test: nobody is waiting for it
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 100, "b": 50, "c": 50}),
    );
    call(
        &h,
        "analysis.set_options",
        json!({"material": "Steel S235", "method": "fem", "mesh_size": 4}),
    );
    call(
        &h,
        "analysis.add_support",
        json!({"face": {"near": [0, 25, 25]}}),
    );
    call(
        &h,
        "analysis.add_load",
        json!({"kind": "force", "face": {"near": [100, 25, 25]}, "magnitude": 1000, "direction": [0, 0, -1]}),
    );
    settle(&mut h, "the block", |a| !a.shell.docs[0].bodies.is_empty());
    h.state_mut().shell.ribbon_tab = INSPECT;
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Stress check")
        .click();
    h.run_steps(3);
    settle(&mut h, "the setup", |a| {
        a.shell
            .stress
            .setup
            .as_ref()
            .is_some_and(|s| s["loads"].as_array().is_some_and(|l| l.len() == 1))
    });
    h.run_steps(3);
    h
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

/// Hover the control, see its short tip, press the middle button on it and see the long one.
fn middle_tip(h: &mut Harness<'static, App>, role: Role, name: &str, key: &str) {
    // the window settles its size over a few frames once the progress row is there: hover until
    // the control stays where it is
    let mut at = h.get_by_role_and_label(role, name).rect().center();
    for _ in 0..20 {
        h.hover_at(at);
        h.run_steps(2);
        let now = h.get_by_role_and_label(role, name).rect().center();
        if now == at {
            break;
        }
        at = now;
    }
    // a tip shows once the pointer has been still for a moment
    h.run_steps(6);
    let (short, long) = sf_gui::tips::tip(key).unwrap();
    assert!(long.len() <= 330, "{key}");
    h.get_by_label(short);
    assert!(
        h.query_by_label(long).is_none(),
        "{key}: the long tip waits"
    );
    press(h, at, egui::PointerButton::Middle);
    h.run_steps(2);
    h.get_by_label(long);
    h.hover_at(egui::pos2(5.0, 890.0));
    h.run_steps(2);
}

#[test]
fn a_running_check_shows_its_progress_and_cancel_stops_it_with_the_mouse() {
    if !mesher() {
        return;
    }
    let mut h = window_with_a_large_check();
    let before = call(&h, "document.info", json!({}));
    let setup_before = call(&h, "analysis.setup", json!({}));
    h.get_by_role_and_label(Role::Button, "Run").click();
    h.run_steps(2);
    assert!(h.state().shell.stress.busy);
    h.hover_at(egui::pos2(5.0, 890.0));
    // the bar shows the stage on the job board once the session has started the check
    settle(&mut h, "the meshing", |a| {
        a.shell
            .stress
            .progress
            .as_ref()
            .is_some_and(|(stage, _)| stage.starts_with("Meshing"))
    });
    h.get_by_role_and_label(Role::ProgressIndicator, "Check progress");
    let (stage, fraction) = h.state().shell.stress.progress.clone().unwrap();
    assert!(
        stage.starts_with("Meshing") && fraction < 1.0,
        "{stage} {fraction}"
    );
    // both new controls have a short tip, and the middle button opens the long one (without
    // pressing Cancel)
    middle_tip(
        &mut h,
        Role::ProgressIndicator,
        "Check progress",
        "stress:Progress",
    );
    middle_tip(&mut h, Role::Button, "Cancel", "stress:Cancel");
    assert!(
        h.state().shell.stress.busy,
        "the middle button did not cancel"
    );
    assert!(!h.state().shell.stress.cancel_asked);
    // Cancel with a real click: the session answers "Cancelled." within about a second
    let at = h
        .get_by_role_and_label(Role::Button, "Cancel")
        .rect()
        .center();
    let pressed = Instant::now();
    press(&mut h, at, egui::PointerButton::Primary);
    settle(&mut h, "the cancel", |a| !a.shell.stress.busy);
    let took = pressed.elapsed();
    eprintln!("cancelled {took:?} after the click");
    assert!(took < Duration::from_millis(1500), "{took:?}");
    h.run_steps(3);
    assert!(h.state().shell.stress.cancelled);
    assert!(h.state().shell.stress.error.is_none());
    assert!(h.state().shell.stress.result.is_none());
    h.get_by_label("Cancelled.");
    assert_eq!(h.state().shell.status, "Stress check: Cancelled.");
    assert!(
        h.query_by_role_and_label(Role::ProgressIndicator, "Check progress")
            .is_none()
    );
    // the part and its setup are as they were, and nothing is left running
    assert_eq!(call(&h, "document.info", json!({})), before);
    assert_eq!(call(&h, "analysis.setup", json!({})), setup_before);
    let jobs = h.state().shell.live.as_ref().unwrap().host.jobs();
    assert!(jobs.list().is_empty());
    // Run can be pressed again
    let run = h.get_by_role_and_label(Role::Button, "Run");
    assert!(!run.accesskit_node().is_disabled());
}

#[test]
fn cancel_pressed_before_the_session_starts_the_check_still_stops_it() {
    if !mesher() {
        return;
    }
    let mut h = window_with_a_large_check();
    // hold the session for a moment, so the check waits in line behind it
    let host = std::sync::Arc::clone(&h.state().shell.live.as_ref().unwrap().host);
    let holder =
        std::thread::spawn(move || host.run(|_, _| std::thread::sleep(Duration::from_millis(700))));
    std::thread::sleep(Duration::from_millis(50));
    h.get_by_role_and_label(Role::Button, "Run").click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::ProgressIndicator, "Check progress");
    let (stage, _) = h.state().shell.stress.progress.clone().unwrap();
    assert_eq!(stage, "Waiting for the session");
    // (the pointer leaves Run first: its tip would lie over the row below)
    h.hover_at(egui::pos2(5.0, 890.0));
    h.run_steps(2);
    let at = h
        .get_by_role_and_label(Role::Button, "Cancel")
        .rect()
        .center();
    press(&mut h, at, egui::PointerButton::Primary);
    h.run_steps(2);
    let st = &h.state().shell.stress;
    assert!(
        st.cancel_asked,
        "busy {} cancelled {} progress {:?} error {:?} status {}",
        st.busy,
        st.cancelled,
        st.progress,
        st.error,
        h.state().shell.status
    );
    holder.join().unwrap();
    settle(&mut h, "the cancel", |a| !a.shell.stress.busy);
    assert!(h.state().shell.stress.cancelled);
    assert_eq!(h.state().shell.status, "Stress check: Cancelled.");
}

#[test]
fn the_progress_words_say_the_stage_the_share_and_the_time() {
    use sf_gui::analysisui::progress_words;
    assert_eq!(
        progress_words("Meshing the volume", 0.237, 4.4, false),
        "Meshing the volume: 24 % (4 s)"
    );
    assert_eq!(
        progress_words("Factorising", 1.7, 0.0, false),
        "Factorising: 100 % (0 s)"
    );
    assert_eq!(
        progress_words("Factorising", 0.6, 12.6, true),
        "Stopping... (13 s)"
    );
}
