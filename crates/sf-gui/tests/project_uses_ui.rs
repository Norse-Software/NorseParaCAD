#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a project names is used by the window: a part made with File > New starts in the
//! project's default material, and the Own Catalogue window shows and writes the project's
//! catalogue folders. The folders and the material are read back from the disk and the session.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);
/// The place of the recent list is one for the process, so the scenarios take turns.
static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn window(name: &str) -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("sf-projuses-{}-{n}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    sf_io::project::set_default_recent_store(Some(root.join("recent-projects.json")));
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(root.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    (h, root)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {what}; the status line says {:?}",
            h.state().shell.status
        );
        std::thread::sleep(Duration::from_millis(15));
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
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn click(h: &mut Harness<'static, App>, role: Role, label: &str) {
    h.hover_at(egui::pos2(2.0, 2.0));
    h.run_steps(3);
    h.get_by_role_and_label(role, label).click();
    h.run_steps(3);
}

#[test]
fn file_new_makes_a_part_in_the_projects_material() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut h, root) = window("material");
    std::fs::create_dir_all(root.join("shop")).unwrap();
    call(
        &h,
        "project.new",
        json!({"folder": "shop", "name": "Shop", "default_material": "Oak"}),
    );
    let parts = |a: &App| {
        a.shell
            .docs
            .iter()
            .filter(|d| d.session_kind == Some(DocKind::Part) && d.id.is_some())
            .count()
    };
    let before = parts(h.state());
    h.state_mut().shell.run_command("New");
    h.run_steps(3);
    click(&mut h, Role::Button, "New part");
    settle(&mut h, "the new part", |a| parts(a) > before);
    h.run_steps(3);
    let doc = h.state().shell.docs[h.state().shell.active].id.clone();
    let doc = doc.unwrap();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": doc, "kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    // 6 cm3 of oak at 0.74 g/cm3 is 4.44 g (a part in no material would weigh 6 g)
    let m = call(&h, "part.measure", json!({"doc": doc}));
    let grams = m["bodies"][0]["mass_g"].as_f64().unwrap();
    assert!((grams - 4.44).abs() < 1e-6, "{grams}");
}

#[test]
fn the_own_catalogue_window_shows_and_fills_the_projects_folders() {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let (mut h, root) = window("catalogue");
    // the project names two folders of catalogues, one of them outside its own folder
    std::fs::create_dir_all(root.join("shop/cats")).unwrap();
    call(
        &h,
        "project.new",
        json!({"folder": "shop", "name": "Shop", "catalogues": ["cats", "../shared"]}),
    );
    let doc = h.state().shell.docs[0].id.clone().unwrap();
    call(
        &h,
        "param.set",
        json!({"doc": doc, "name": "w", "expression": 20}),
    );
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": doc, "kind": "box", "a": "w", "b": 10, "c": 5}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.state_mut().shell.show_document(0);
    h.state_mut().shell.run_command("Own Catalogue");
    h.run_steps(5);
    // the first folder of the project is the one shown
    let w = h.state().shell.owncat.clone().unwrap();
    assert!(!w.user);
    assert_eq!(
        w.folder.as_deref().map(PathBuf::from),
        Some(root.join("shop/cats"))
    );
    // the open part goes into the second one, from the window
    click(&mut h, Role::Button, "Shared catalogue ../shared");
    h.get_by_role_and_label(Role::TextInput, "New entry name")
        .click();
    h.run_steps(2);
    h.get_by_role_and_label(Role::TextInput, "New entry name")
        .type_text("Plate");
    h.run_steps(3);
    click(&mut h, Role::Button, "Add open part");
    settle(&mut h, "the entry", |a| {
        a.shell
            .owncat
            .as_ref()
            .is_some_and(|w| w.chosen.as_deref() == Some("Plate") && !w.busy)
    });
    let entries = |folder: PathBuf| {
        std::fs::read_dir(folder)
            .map(|d| d.count())
            .unwrap_or_default()
    };
    assert_eq!(entries(root.join("shared")), 1);
    assert_eq!(entries(root.join("shop/cats")), 0);
    assert_eq!(entries(root.join("catalogue")), 0);
}
