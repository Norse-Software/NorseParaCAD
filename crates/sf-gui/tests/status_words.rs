#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The status line speaks to the person at the window, not to an agent: no command name such as
//! `drawing.add_view: done` is ever shown, whatever command answered. Three parts: every command
//! the session has gives plain words (table and fallback), a stale "fill in the fields" hint goes
//! when its dialog is cancelled, and a sweep of real clicks over the ribbon of a part (with the
//! dialogs OK'd) never leaves a dotted command name in the status line.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::actions::{Do, action, command_phrase, said};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::ribbon;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// The first dotted command name in a line, if there is one: a word of the module names, a dot
/// and a lower-case word (so file names and "e.g." do not count).
fn dotted(line: &str) -> Option<String> {
    static MODS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let mods = MODS.get_or_init(|| {
        let mut m: Vec<String> = sf_mcp::build_registry()
            .specs()
            .iter()
            .map(|s| s.module.clone())
            .collect();
        m.extend(
            [
                "drawing", "feature", "sketch", "assembly", "cam", "document", "part", "view",
                "param", "print", "sculpt", "catalog", "session", "script", "inspect", "macro",
            ]
            .map(str::to_owned),
        );
        m
    });
    line.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '_'))
        .find(|w| {
            w.split_once('.').is_some_and(|(m, rest)| {
                mods.iter().any(|x| x == m)
                    && rest.chars().next().is_some_and(|c| c.is_ascii_lowercase())
            })
        })
        .map(str::to_owned)
}

#[test]
fn no_command_of_the_session_leaves_its_dotted_name_in_the_status_line() {
    let r = sf_mcp::build_registry();
    let mut bad = Vec::new();
    for s in r.specs() {
        let name = s.name.as_str();
        let ok = said(name, &json!({"ok": true, "result": {}}));
        let warn = said(
            name,
            &json!({"ok": true, "result": {}, "warnings": ["careful"]}),
        );
        let err = said(
            name,
            &json!({"ok": false, "error": {"code": "x", "message": "it did not work"}}),
        );
        for (what, line) in [("done", &ok), ("warning", &warn), ("error", &err)] {
            if dotted(line).is_some() || line.is_empty() {
                bad.push(format!("{name} ({what}): {line}"));
            }
        }
        // a failure reads as a sentence: "Could not <action>: <reason>", whatever the table says
        if !err.starts_with("Could not ")
            || !err.ends_with(": it did not work")
            || err.len() <= "Could not : it did not work".len()
            || err.contains("did not work:")
        {
            bad.push(format!("{name} (error wording): {err}"));
        }
        // a warning keeps what was done and the warning itself, and is not a failure
        if !warn.contains("careful") || warn.starts_with("Could not ") {
            bad.push(format!("{name} (warning wording): {warn}"));
        }
        assert!(
            !ok.ends_with(": done"),
            "{name} says {ok}, which is a developer word"
        );
    }
    assert!(bad.is_empty(), "{bad:#?}");
}

#[test]
fn the_commands_the_report_named_say_what_happened_in_plain_words() {
    for (name, words) in [
        ("drawing.add_view", "View added"),
        ("drawing.set_view", "View changed"),
        ("drawing.set_properties", "Drawing properties saved"),
        ("feature.add_mould_split", "Mould split made"),
    ] {
        assert_eq!(said(name, &json!({"ok": true, "result": {}})), words);
    }
    // a command nobody wrote words for gets a verb phrase from its name
    assert_eq!(
        command_phrase("feature.add_something_new"),
        "Something new added"
    );
    assert_eq!(command_phrase("thing.remove_part"), "Part removed");
    assert_eq!(command_phrase("weld.report"), "Report done");
}

#[test]
fn a_failure_reads_as_could_not_do_something_with_the_reason_after_it() {
    for (name, words) in [
        ("document.open", "Could not open the document"),
        ("param.remove", "Could not remove the parameter"),
        ("drawing.add_view", "Could not add the view"),
        ("feature.add_foo_bar", "Could not add foo bar"),
        ("thing.remove_part", "Could not remove part"),
        ("weld.report", "Could not run weld report"),
    ] {
        let said = said(
            name,
            &json!({"ok": false, "error": {"code": "x", "message": "the reason"}}),
        );
        assert_eq!(said, format!("{words}: the reason"));
    }
}

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-words-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1600.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(30), "waited for {what}");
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

/// Press a ribbon button of a tab with a real click. False when it is not on the screen.
fn press(h: &mut Harness<'static, App>, tab: usize, label: &str) -> bool {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    let Some(b) = h
        .query_all_by_role_and_label(Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
    else {
        return false;
    };
    if b.accesskit_node().is_disabled() {
        return false;
    }
    b.click();
    h.run_steps(3);
    true
}

fn press_named(h: &mut Harness<'static, App>, label: &str) -> bool {
    let Some(b) = h
        .query_all_by_role_and_label(Role::Button, label)
        .max_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
    else {
        return false;
    };
    if b.accesskit_node().is_disabled() {
        return false;
    }
    b.click();
    h.run_steps(3);
    true
}

#[test]
fn cancelling_a_dialog_takes_its_fill_in_the_fields_hint_away() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    // the Design tab is 7
    assert!(press(&mut h, 7, "Mould Split"), "the Mould Split button");
    assert!(
        h.state().shell.status.contains("fill in the fields"),
        "{}",
        h.state().shell.status
    );
    assert!(h.state().shell.dialog.is_some());
    assert!(press_named(&mut h, "Cancel"));
    h.run_steps(3);
    assert!(h.state().shell.dialog.is_none());
    assert!(
        !h.state().shell.status.contains("fill in the fields"),
        "the hint stayed: {:?}",
        h.state().shell.status
    );
}

#[test]
fn no_status_line_after_a_real_click_on_a_ribbon_button_has_a_command_name_in_it() {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    // buttons that leave the program, ask the file system or the person, or that only start a
    // long job: nothing to say about the status line
    let skip = [
        "Open",
        "Quit",
        "Exit",
        "Save",
        "Save As",
        "Save a Copy",
        "Import",
        "Pack and Go",
        "Update",
        "Render",
        "Print",
        "New",
        "Close",
    ];
    let mut seen = Vec::new();
    let mut checked = 0;
    for (tab, name) in [
        (1usize, "3D Model"),
        (2, "Inspect"),
        (3, "Manage"),
        (4, "View"),
        (5, "Sculpt"),
        (6, "Surface"),
        (7, "Design"),
    ] {
        let mut labels = Vec::new();
        for g in ribbon::groups(name) {
            for it in g.items {
                labels.push(it.label);
            }
        }
        for label in labels {
            if skip.contains(&label) {
                continue;
            }
            if !matches!(action(label), Some(Do::Command { .. } | Do::Local)) {
                continue;
            }
            h.state_mut().shell.status.clear();
            if !press(&mut h, tab, label) {
                continue;
            }
            // a dialog is answered with OK, as a person would
            for _ in 0..3 {
                if h.state().shell.dialog.is_some() || h.state().shell.ops.win.is_some() {
                    press_named(&mut h, "OK");
                    h.run_steps(5);
                    std::thread::sleep(Duration::from_millis(60));
                    h.run_steps(5);
                }
            }
            std::thread::sleep(Duration::from_millis(40));
            h.run_steps(5);
            let st = h.state().shell.status.clone();
            checked += 1;
            if let Some(w) = dotted(&st) {
                seen.push(format!("{label}: {st} ({w})"));
            }
            // whatever stayed open is closed before the next button
            for _ in 0..3 {
                if h.state().shell.dialog.is_some() {
                    press_named(&mut h, "Cancel");
                }
            }
        }
    }
    assert!(checked > 20, "only {checked} buttons were pressed");
    assert!(seen.is_empty(), "{seen:#?}");
}
