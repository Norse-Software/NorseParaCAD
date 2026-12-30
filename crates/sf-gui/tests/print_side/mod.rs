//! Shared by the Print tab's mouse tests: the Print tab has a docked sidebar (printsidebar.rs)
//! that scrolls, so a control may be below the visible part, and the Settings section shows one
//! tab at a time. A click on a control in kittest hits where the control is on the screen, so
//! these helpers bring it into view first (as a person would scroll) and bring a Settings tab to
//! the front (as a person would click it).
#![allow(dead_code, clippy::unwrap_used)]

use std::time::{Duration, Instant};

use eframe::egui::accesskit::Role;
use egui_kittest::kittest::Queryable;
use egui_kittest::{Harness, Node};
use sf_gui::app::App;

/// Step the window until the control is there: what the sidebar shows follows the session's
/// answers (`print.get`, `print.support_list`), which come when the engine thread has made them,
/// not after a number of frames. Fails, with the name of the control, after 60 s.
pub fn appear(h: &mut Harness<'static, App>, role: Role, label: &str) {
    let t = Instant::now();
    while h.query_all_by_role_and_label(role, label).next().is_none() {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited 60 s for the control {label:?} ({role:?}) to appear"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

/// Wait until the engine thread has nothing left to do for the window and the window has taken
/// what it said: every command the window put is answered, the session has answered a call made
/// after them, and the frames that show the answers have been drawn. (Used after a test has
/// changed the part through the session, whose answers change what the sidebar shows.)
pub fn quiet(h: &mut Harness<'static, App>) {
    let t = Instant::now();
    for _ in 0..3 {
        loop {
            let live = h.state().shell.live.as_ref().expect("a session");
            // the round trip returns when everything queued before it has been done
            let asked = live.host.run(|_, _| ()).is_some();
            if asked && live.in_flight() == 0 {
                break;
            }
            assert!(
                t.elapsed() < Duration::from_secs(60),
                "waited 60 s for the engine to be idle"
            );
            std::thread::sleep(Duration::from_millis(15));
            h.step();
        }
        h.run_steps(4);
    }
}

/// The control, scrolled into view first.
pub fn reach<'a>(h: &'a mut Harness<'static, App>, role: Role, label: &'a str) -> Node<'a> {
    appear(h, role, label);
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(role, label)
}

/// A control known by its label alone (a row of a list, such as a support's line), scrolled
/// into view first and given back once the scroll has come to rest (egui glides there over a
/// few frames; a click sent before then lands where the row was), with the pointer over it.
pub fn reach_label<'a>(h: &'a mut Harness<'static, App>, label: &'a str) -> Node<'a> {
    h.get_by_label(label).scroll_to_me();
    let mut last = h.get_by_label(label).rect();
    let mut still = 0;
    for _ in 0..80 {
        h.step();
        let now = h.get_by_label(label).rect();
        still = if now == last { still + 1 } else { 0 };
        if still >= 8 {
            break;
        }
        last = now;
    }
    // (the pointer comes to the row before it is pressed, as a person's does)
    h.hover_at(last.center());
    h.step();
    h.get_by_label(label)
}

/// Bring the tab of the sidebar's Settings section to the front: "Placement", "Support",
/// "Colour" or "Check".
pub fn tab(h: &mut Harness<'static, App>, name: &str) {
    let label = format!("{name} settings tab");
    reach(h, Role::Button, &label).click();
    h.run_steps(3);
}
