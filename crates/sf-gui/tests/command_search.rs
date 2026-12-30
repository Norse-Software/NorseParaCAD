#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The command search of the floating layout's top bar, used as a person uses it: Ctrl+K, real
//! typed text, Up/Down, Enter, Escape and a click. The oracles are what the window does (a setting
//! that changes, the status line) and the agent's own `commands.search`, which must give the same
//! list in the same order.

use std::time::{Duration, Instant};

use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use sf_gui::app::App;
use sf_gui::cmdsearch::{FIELD, field_id, row_label};
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::theme::Layout;
use sf_mcp::gate::WriteLevel;

fn window(shell: Shell) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 10.0);
    h.run_steps(6);
    h
}

fn part(layout: Layout) -> Shell {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut s = Shell::new(vec![d]);
    s.layout = layout;
    s
}

fn ctrl_k(h: &mut Harness<'static, App>) {
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
    h.run_steps(3);
}

fn type_text(h: &mut Harness<'static, App>, text: &str) {
    for c in text.chars() {
        h.event(egui::Event::Text(c.to_string()));
        h.step();
    }
    h.run_steps(3);
}

fn key(h: &mut Harness<'static, App>, k: egui::Key) {
    h.key_press(k);
    h.run_steps(3);
}

/// The result rows on the screen now, in order from the top.
fn rows(h: &Harness<'static, App>) -> Vec<String> {
    let Some(list) = h.state().shell.search.list_rect else {
        return Vec::new();
    };
    let mut v: Vec<(f32, String)> = h
        .query_all_by_role(Role::Button)
        .filter(|n| list.contains(n.rect().center()))
        .filter_map(|n| {
            let l = n.accesskit_node().label()?;
            l.strip_prefix("Run ")
                .map(|x| (n.rect().top(), x.to_owned()))
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0));
    v.into_iter().map(|(_, l)| l).collect()
}

#[test]
fn ctrl_k_typing_and_enter_find_and_run_a_command_as_its_button_would() {
    let mut h = window(part(Layout::Floating));
    assert!(h.state().shell.show_edges);
    ctrl_k(&mut h);
    assert!(
        h.ctx.memory(|m| m.has_focus(field_id())),
        "Ctrl+K takes the field"
    );
    type_text(&mut h, "show edges");
    let got = rows(&h);
    assert_eq!(
        got.first().map(String::as_str),
        Some("Show edges"),
        "{got:?}"
    );
    // the row shows where the button is and its tip
    assert!(h.state().shell.search.open);
    key(&mut h, egui::Key::Enter);
    assert!(!h.state().shell.show_edges, "Enter ran Show edges");
    assert!(rows(&h).is_empty(), "the list closes");
    assert!(h.state().shell.search.query.is_empty());
    // Down chooses the next one: "bigger" finds Bigger first, then others
    ctrl_k(&mut h);
    type_text(&mut h, "size");
    let got = rows(&h);
    assert!(got.len() >= 2, "{got:?}");
    let second = got[1].clone();
    key(&mut h, egui::Key::ArrowDown);
    let chosen = h
        .get_by_role_and_label(Role::Button, &row_label(&second))
        .accesskit_node()
        .toggled();
    assert_eq!(
        chosen,
        Some(egui::accesskit::Toggled::True),
        "the second row is the chosen one"
    );
    // Escape closes without running anything
    let scale = h.state().shell.ui_scale;
    key(&mut h, egui::Key::Escape);
    assert!(rows(&h).is_empty());
    assert!(!h.ctx.memory(|m| m.has_focus(field_id())));
    assert_eq!(h.state().shell.ui_scale, scale);
    // a click on a row runs it
    ctrl_k(&mut h);
    type_text(&mut h, "bigger");
    let at = h
        .get_by_role_and_label(Role::Button, &row_label("Bigger"))
        .rect()
        .center();
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(4);
    assert!(
        h.state().shell.ui_scale > scale + 0.05,
        "the click ran Bigger"
    );
}

#[test]
fn a_result_that_cannot_run_now_is_grey_and_says_why() {
    let mut s = part(Layout::Floating);
    s.home = true;
    let mut h = window(s);
    ctrl_k(&mut h);
    type_text(&mut h, "extrude");
    let name = row_label("Extrude");
    let grey = h
        .get_by_role_and_label(Role::Button, &name)
        .accesskit_node()
        .is_disabled();
    assert!(grey, "grey on Home");
    key(&mut h, egui::Key::Enter);
    let status = h.state().shell.status.clone();
    assert!(status.starts_with("Extrude:"), "{status}");
    assert!(status.contains("Open or make a document first"), "{status}");
}

#[test]
fn the_classic_layout_opens_the_same_search_card_on_ctrl_k() {
    let mut h = window(part(Layout::Classic));
    // no field in the bar, none before Ctrl+K
    assert!(
        h.query_all_by_role_and_label(Role::TextInput, FIELD)
            .next()
            .is_none()
    );
    ctrl_k(&mut h);
    assert!(
        h.ctx.memory(|m| m.has_focus(field_id())),
        "Ctrl+K takes the field"
    );
    type_text(&mut h, "show edges");
    let got = rows(&h);
    assert_eq!(
        got.first().map(String::as_str),
        Some("Show edges"),
        "{got:?}"
    );
    assert!(h.state().shell.show_edges);
    key(&mut h, egui::Key::Enter);
    assert!(!h.state().shell.show_edges, "Enter ran Show edges");
    assert!(rows(&h).is_empty());
    assert!(
        h.query_all_by_role_and_label(Role::TextInput, FIELD)
            .next()
            .is_none(),
        "the card closes"
    );
    // Escape closes it without running anything
    ctrl_k(&mut h);
    type_text(&mut h, "fit");
    key(&mut h, egui::Key::Escape);
    assert!(rows(&h).is_empty());
    assert!(h.state().shell.search.query.is_empty());
}

fn wait(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

/// The window as it starts for a person: a blank session (no command has run yet), on Home. The
/// registry's commands must be found all the same (found in a real window: they were missing).
#[test]
fn a_window_that_starts_on_home_finds_the_registry_commands_too() {
    // as `main` makes it: one empty part behind the start screen
    let mut d = Doc::new("", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut s = Shell::new(vec![d]);
    s.home = true;
    s.layout = Layout::Floating;
    s.live = Some(Live::start_blank(None, None, WriteLevel::AskAlways));
    let mut h = window(s);
    wait(&mut h, "the registry", |a| {
        a.shell.search.catalog.lock().unwrap().is_some()
    });
    ctrl_k(&mut h);
    type_text(&mut h, "set_look");
    let got = rows(&h);
    assert_eq!(
        got.first().map(String::as_str),
        Some("settings.set_look"),
        "{got:?}"
    );
}

#[test]
fn the_agent_gets_the_same_list_as_the_window_and_a_registry_command_runs_from_it() {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut s = Shell::new(vec![d]);
    s.layout = Layout::Floating;
    s.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    let mut h = window(s);
    wait(&mut h, "the registry", |a| {
        a.shell.search.catalog.lock().unwrap().is_some()
    });
    let call = |h: &Harness<'static, App>, q: &str| {
        h.state().shell.live.as_ref().unwrap().host.call_as(
            "test",
            "commands.search",
            json!({"query": q, "limit": 10}),
        )
    };
    for q in [
        "measure",
        "look",
        "extrude",
        "document",
        "edge",
        "sketch plane",
    ] {
        let agent = call(&h, q);
        assert_eq!(agent["ok"], json!(true), "{agent}");
        assert!(
            agent
                .get("warnings")
                .is_none_or(|w| !w.to_string().contains("No window"))
        );
        let agent: Vec<String> = agent["result"]["results"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| e["label"].as_str().unwrap().to_owned())
            .collect();
        // what the window shows for the same words, typed
        ctrl_k(&mut h);
        type_text(&mut h, q);
        let shown = rows(&h);
        assert_eq!(shown, agent, "{q}");
        assert!(!shown.is_empty(), "{q}");
        key(&mut h, egui::Key::Escape);
    }
    // a registry command no button stands for, which needs nothing more, runs from the list
    ctrl_k(&mut h);
    type_text(&mut h, "settings.get");
    assert_eq!(rows(&h).first().map(String::as_str), Some("settings.get"));
    key(&mut h, egui::Key::Enter);
    // sent to the session: the status says so, then the answer in plain words
    let phrase = sf_gui::actions::command_phrase("settings.get");
    wait(&mut h, "the answer", |a| a.shell.status == phrase);
    // one that needs to be told more is grey
    ctrl_k(&mut h);
    type_text(&mut h, "document.activate");
    let name = row_label("document.activate");
    let grey = h
        .get_by_role_and_label(Role::Button, &name)
        .accesskit_node()
        .is_disabled();
    assert!(grey);
}
