#![allow(clippy::unwrap_used, clippy::expect_used)]
#![cfg(debug_assertions)] // the test feed exists only in debug builds
//! The rule Tux set for updates: nothing touches the network unless the person presses the
//! button. The window is started as the program starts it (Home in front, then the About window
//! open, in both themes, with time passing) while the program's own update feed points at a local
//! server that counts every request; the updater's own request counter must stay at zero too.
//! Only the press of Check for updates makes the one request. (Its own test program: the counter
//! is for the whole process.)

use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;
use sf_gui::updateui;

/// A feed that answers 404 and keeps the first line of every request.
fn counting_feed() -> (String, Arc<Mutex<Vec<String>>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s2 = seen.clone();
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let mut r = BufReader::new(c.try_clone().unwrap());
            let mut first = String::new();
            let _ = r.read_line(&mut first);
            loop {
                let mut h = String::new();
                if r.read_line(&mut h).unwrap_or(0) == 0 || h == "\r\n" {
                    break;
                }
            }
            s2.lock().unwrap().push(first.trim().to_owned());
            let mut w = c;
            let _ = w.write_all(
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    (format!("http://127.0.0.1:{port}/repos/o/r"), seen)
}

#[test]
fn starting_the_program_and_showing_home_and_about_asks_nothing_of_the_network() {
    let (feed, seen) = counting_feed();
    // the program's own settings (not a test config in the window): what a real start uses
    sf_update::set_feed_override(Some(feed));
    assert_eq!(norse_update::net::requests_started(), 0);
    let mut last = None;
    for dark in [true, false] {
        let mut shell = Shell::new(vec![Doc::new("Part1.sforge", Kind::Part, vec![], vec![])]);
        shell.home = true;
        shell.dark = dark;
        let mut h = Harness::builder()
            .with_size(egui::vec2(1400.0, 1000.0))
            .with_step_dt(0.25)
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
        // a minute of the window's time on Home, then the About window as well
        h.run_steps(240);
        h.get_by_role_and_label(Role::Button, "Check for updates");
        h.state_mut().shell.about_open = true;
        h.state_mut().shell.home = false;
        h.run_steps(40);
        std::thread::sleep(Duration::from_millis(300));
        assert!(!updateui::job(&h.ctx).phase().busy(), "nothing was started");
        last = Some(h);
    }
    let asked = seen.lock().unwrap().clone();
    assert!(asked.is_empty(), "asked without a press: {asked:?}");
    assert_eq!(
        norse_update::net::requests_started(),
        0,
        "no request was even tried"
    );
    // the press is what asks, once
    let mut h = last.unwrap();
    let at = h
        .get_by_role_and_label(Role::Button, "Check for updates")
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    let t = Instant::now();
    while updateui::job(&h.ctx).phase().busy() || seen.lock().unwrap().is_empty() {
        assert!(t.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(10));
        h.step();
    }
    h.run_steps(3);
    sf_update::set_feed_override(None);
    assert_eq!(
        *seen.lock().unwrap(),
        vec!["GET /repos/o/r/releases?per_page=30 HTTP/1.1".to_owned()]
    );
    assert_eq!(norse_update::net::requests_started(), 1);
    h.get_by_label("There is no published release yet.");
}
