#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The agent panel on the right: the cross on its tab closes it, the picture then takes the whole
//! width, View > Agent panel and the settings open it again, and the choice is kept in the
//! settings file for the next start. All with pointer events where the control is drawn.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::settings::Settings;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn scratch(name: &str) -> PathBuf {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let d = std::env::temp_dir().join(format!("sf-agentpanel-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The window as the program makes it from the saved settings (`saved`), in a session with a part.
fn window(saved: Option<&Settings>) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    if let Some(s) = saved {
        shell.apply_settings(s);
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    let t = Instant::now();
    while h.state().shell.docs[0].id.is_none() {
        assert!(t.elapsed() < Duration::from_secs(20), "waited for the part");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(5);
    h
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

fn click_on(h: &mut Harness<'static, App>, label: &str) {
    let at = h.get_by_role_and_label(Role::Button, label).rect().center();
    click_at(h, at);
}

fn agent_shown(h: &Harness<'static, App>) -> bool {
    h.query_by_label("Agent tab").is_some()
}

fn view_rect(h: &Harness<'static, App>) -> egui::Rect {
    h.state().shell.viewport_rects[&0]
}

/// Where the cross of the Agent tab is: inside the tab, at its right end.
fn cross_of_agent_tab(h: &Harness<'static, App>) -> egui::Pos2 {
    let tab = h.get_by_label("Agent tab").rect();
    egui::pos2(tab.right() - 6.0, tab.center().y)
}

/// The View tab of the ribbon (the fifth of a part's tabs) in front.
fn show_view_tab(h: &mut Harness<'static, App>) {
    assert_eq!(sf_gui::ribbon::tabs_for(false)[4], "View");
    h.state_mut().shell.ribbon_tab = 4;
    h.run_steps(3);
}

fn close_with_the_cross(h: &mut Harness<'static, App>) {
    let at = cross_of_agent_tab(h);
    click_at(h, at);
}

#[test]
fn the_cross_closes_the_agent_panel_and_the_picture_takes_the_whole_width() {
    let mut h = window(None);
    assert!(agent_shown(&h));
    assert!(h.state().shell.agent_open);
    let before = view_rect(&h);
    let screen = h.ctx.content_rect();
    // the panel stands to the right of the picture
    assert!(before.right() < screen.right() - 150.0, "{before:?}");
    close_with_the_cross(&mut h);
    assert!(!agent_shown(&h), "the panel is gone");
    assert!(!h.state().shell.agent_open, "and the choice follows");
    let after = view_rect(&h);
    assert!(
        after.width() > before.width() + 150.0,
        "{before:?} -> {after:?}"
    );
    assert!(
        screen.right() - after.right() < 30.0,
        "the picture reaches the right edge: {after:?} in {screen:?}"
    );
    assert!(!h.state().shell.settings().agent_panel);
}

#[test]
fn view_agent_panel_opens_it_again_and_closes_it_like_the_cross() {
    let mut h = window(None);
    show_view_tab(&mut h);
    let before = view_rect(&h);
    close_with_the_cross(&mut h);
    assert!(!agent_shown(&h));
    click_on(&mut h, "Agent panel");
    assert!(agent_shown(&h), "the button opens it again");
    assert!(h.state().shell.agent_open);
    let again = view_rect(&h);
    assert!(
        (again.width() - before.width()).abs() < 80.0,
        "{before:?} {again:?}"
    );
    // the button closes it too, and the cross after it still finds the panel
    click_on(&mut h, "Agent panel");
    assert!(!agent_shown(&h));
    assert!(!h.state().shell.agent_open);
    click_on(&mut h, "Agent panel");
    close_with_the_cross(&mut h);
    assert!(!agent_shown(&h));
    assert!(!h.state().shell.agent_open);
}

#[test]
fn the_settings_can_bring_the_panel_back_and_take_it_away() {
    let mut h = window(None);
    close_with_the_cross(&mut h);
    assert!(!agent_shown(&h));
    h.state_mut().shell.settings_open = true;
    h.run_steps(4);
    let box_ = h.get_by_label("Show the agent panel");
    assert!(!box_.accesskit_node().is_disabled());
    let at = box_.rect().center();
    click_at(&mut h, at);
    assert!(agent_shown(&h), "ticking the box shows the panel");
    assert!(h.state().shell.agent_open);
    let at = h.get_by_label("Show the agent panel").rect().center();
    click_at(&mut h, at);
    assert!(!agent_shown(&h), "clearing it hides the panel");
    assert!(!h.state().shell.agent_open);
}

#[test]
fn the_choice_is_written_to_the_settings_file_and_kept_at_the_next_start() {
    let dir = scratch("keep");
    let path = dir.join("gui.json");
    let mut h = window(None);
    h.state_mut().shell.settings_path = Some(path.clone());
    close_with_the_cross(&mut h);
    h.run_steps(3);
    let saved = Settings::load(&path);
    assert!(!saved.agent_panel, "the file says the panel is closed");
    drop(h);
    // a new start with what was saved: the panel is not there and the picture is wide
    let mut h2 = window(Some(&saved));
    assert!(!agent_shown(&h2));
    assert!(!h2.state().shell.agent_open);
    let screen = h2.ctx.content_rect();
    assert!(screen.right() - view_rect(&h2).right() < 30.0);
    // opened again and saved, the next start has it
    show_view_tab(&mut h2);
    h2.state_mut().shell.settings_path = Some(path.clone());
    click_on(&mut h2, "Agent panel");
    h2.run_steps(3);
    let saved = Settings::load(&path);
    assert!(saved.agent_panel);
    let h3 = window(Some(&saved));
    assert!(agent_shown(&h3));
    // a settings file from before this setting leaves the panel open
    std::fs::write(&path, r#"{"dark": true}"#).unwrap();
    assert!(Settings::load(&path).agent_panel);
}
