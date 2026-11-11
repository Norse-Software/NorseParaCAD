#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A full graphics memory: the error is told apart from the others, an out-of-memory error made
//! by hand goes through the handler and does not panic, the window says what to do, the autosave
//! copy is asked for first, the attempts to draw again end when the memory is there, and the
//! buttons have their tips (real middle press).

use std::time::{Duration, Instant};

use eframe::egui;
use eframe::wgpu;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind as DocKind};
use sf_gui::gpumem::{self, GRACE_MS, Kind, MESSAGE, Verdict, Watch};
use sf_gui::shell::Shell;

fn oom() -> wgpu::Error {
    wgpu::Error::OutOfMemory {
        source: Box::new(std::io::Error::other("device memory exhausted")),
    }
}

fn validation() -> wgpu::Error {
    wgpu::Error::Validation {
        source: Box::new(std::io::Error::other("buffer is invalid")),
        description: "buffer is invalid".into(),
    }
}

#[test]
fn the_message_says_what_to_do() {
    assert_eq!(
        MESSAGE,
        "The graphics memory is full. Close other programs that use the graphics card and try again."
    );
}

#[test]
fn errors_are_told_apart() {
    assert_eq!(gpumem::classify(&oom()), Kind::OutOfMemory);
    assert_eq!(gpumem::classify(&validation()), Kind::Other);
    let internal = wgpu::Error::Internal {
        source: Box::new(std::io::Error::other("x")),
        description: "x".into(),
    };
    assert_eq!(gpumem::classify(&internal), Kind::Other);
}

#[test]
fn a_memory_error_is_noted_follow_ups_are_let_through_and_other_errors_stay_fatal() {
    let w = Watch::new();
    // no memory error before: any other error is fatal, as without a handler
    assert_eq!(w.report(Kind::Other, 5_000), Verdict::Fatal);
    assert_eq!(w.report(Kind::OutOfMemory, 10_000), Verdict::Memory);
    assert_eq!(w.count(), 1);
    assert_eq!(w.last_ms(), Some(10_000));
    assert!(w.take_pending());
    assert!(!w.take_pending(), "taken once");
    // the failed object is used: errors in the next moments are its consequences, and the chain
    // goes on while they keep coming
    assert_eq!(
        w.report(Kind::Other, 10_000 + GRACE_MS - 1),
        Verdict::FollowUp
    );
    assert_eq!(
        w.report(Kind::Other, 10_000 + 2 * GRACE_MS - 2),
        Verdict::FollowUp
    );
    // a long quiet time: an error is a real one again
    assert_eq!(w.report(Kind::Other, 10_000 + 4 * GRACE_MS), Verdict::Fatal);
    // a second memory error counts
    assert_eq!(w.report(Kind::OutOfMemory, 90_000), Verdict::Memory);
    assert_eq!(w.count(), 2);
}

#[test]
fn an_injected_out_of_memory_error_goes_through_the_handler_without_a_panic() {
    let w = Watch::new();
    let v = gpumem::handle(&w, &oom(), 1_000);
    assert_eq!(v, Verdict::Memory);
    assert!(w.take_pending());
    // the follow-up validation error is only logged
    assert_eq!(gpumem::handle(&w, &validation(), 1_500), Verdict::FollowUp);
}

#[test]
fn any_other_error_still_panics_like_wgpu_does_without_a_handler() {
    let w = Watch::new();
    let r = std::panic::catch_unwind(|| gpumem::handle(&w, &validation(), 1_000));
    assert!(r.is_err());
}

fn window() -> Harness<'static, App> {
    let shell = Shell::new(vec![Doc::new(
        "Part1.sforge",
        DocKind::Part,
        vec![],
        vec![],
    )]);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(4);
    h
}

fn middle_tip(h: &mut Harness<'static, App>, name: &str, key: &str) {
    let at = h.get_by_role_and_label(Role::Button, name).rect().center();
    h.hover_at(at);
    h.run_steps(3);
    let (short, long) = sf_gui::tips::tip(key).unwrap();
    assert!(long.len() <= 330, "{key}");
    h.get_by_label(short);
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
    h.get_by_label(long);
    h.hover_at(egui::pos2(5.0, 890.0));
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, name: &str) {
    let at = h.get_by_role_and_label(Role::Button, name).rect().center();
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
}

#[test]
fn a_memory_error_shows_the_window_asks_for_the_copy_and_ends_when_the_memory_is_there() {
    let mut h = window();
    assert!(h.query_by_label("Graphics memory is full").is_none());
    // the device's handler (here: called by hand with an error made by hand) reports
    let watch = h.state().shell.gpu_watch.clone();
    gpumem::handle(&watch, &oom(), 1_000);
    h.run_steps(3);
    // the window's line and the status line both say it
    assert!(h.query_all_by_label(MESSAGE).count() >= 2);
    h.get_by_label("Graphics memory is full");
    assert_eq!(h.state().shell.status, MESSAGE);
    middle_tip(&mut h, "Try drawing again", "gpumem:Try again");
    middle_tip(&mut h, "Close the memory note", "gpumem:OK");

    // an attempt now (the person's button): the views are built again; the memory is still full
    click(&mut h, "Try drawing again");
    assert_eq!(h.state().shell.gpu_full.as_ref().unwrap().tries, 1);
    gpumem::handle(&watch, &oom(), 2_000);
    h.run_steps(2);
    assert!(
        h.state().shell.gpu_full.is_some(),
        "still full: the note stays"
    );
    // the next attempt passes without a new error: the note goes
    h.state_mut().shell.gpu_full.as_mut().unwrap().retry_at = Instant::now();
    h.run_steps(2);
    assert_eq!(h.state().shell.gpu_full.as_ref().unwrap().tries, 2);
    h.state_mut().shell.gpu_full.as_mut().unwrap().retry_at =
        Instant::now() - Duration::from_millis(1);
    h.run_steps(2);
    assert!(h.state().shell.gpu_full.is_none());
    assert!(h.query_by_label("Graphics memory is full").is_none());
    assert_eq!(
        h.state().shell.status,
        "The graphics memory is available again."
    );
}

#[test]
fn ok_closes_the_note_and_a_new_memory_error_brings_it_back() {
    let mut h = window();
    let watch = h.state().shell.gpu_watch.clone();
    gpumem::handle(&watch, &oom(), 1_000);
    h.run_steps(3);
    click(&mut h, "Close the memory note");
    assert!(h.query_by_label("Graphics memory is full").is_none());
    gpumem::handle(&watch, &oom(), 50_000);
    h.run_steps(3);
    h.get_by_label("Graphics memory is full");
}

#[test]
fn a_memory_error_writes_the_recovery_copy_at_once_not_after_the_interval() {
    let root = std::env::temp_dir().join(format!("sf-gpumem-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let mut d = Doc::new("Part1.sforge", DocKind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(sf_gui::live::Live::start(
        None,
        None,
        sf_mcp::gate::WriteLevel::AskAlways,
        false,
    ));
    shell.autosave_start(root.clone(), None);
    // an hour: nothing is written by the timer during the test
    shell.autosave.every = Duration::from_secs(3600);
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    let wait_for = |h: &mut Harness<'static, App>, what: &str, ok: &dyn Fn(&App) -> bool| {
        let t = Instant::now();
        while !ok(h.state()) {
            assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
            std::thread::sleep(Duration::from_millis(15));
            h.step();
        }
    };
    h.run_steps(4);
    wait_for(&mut h, "the part", &|a| a.shell.docs[0].id.is_some());
    h.state_mut().shell.run_command("Box");
    wait_for(&mut h, "the change", &|a| a.shell.docs[0].modified);
    h.run_steps(3);
    assert_eq!(h.state().shell.autosave.writes, 0, "the timer has not run");
    let watch = h.state().shell.gpu_watch.clone();
    gpumem::handle(&watch, &oom(), 1_000);
    wait_for(&mut h, "the copy", &|a| a.shell.autosave.writes == 1);
    h.get_by_label("Graphics memory is full");
    let _ = std::fs::remove_dir_all(&root);
}
