#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Material and appearance from the windows: what a part is made of changes its mass, how it looks
//! changes the colour it is drawn in and no gram, the words on the quick-access bar follow, and
//! nothing can be chosen where there is no part.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-looks-{}-{n}", std::process::id()));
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
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.state_mut().shell.live.as_ref().unwrap().host.call_as(
        "t",
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(15), "waited for {what}");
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

fn mass(h: &Harness<'static, App>) -> f64 {
    call(h, "part.measure", json!({}))["result"]["bodies"][0]["mass_g"]
        .as_f64()
        .unwrap()
}

fn colour(h: &Harness<'static, App>) -> [u8; 3] {
    h.state().shell.docs[0].bodies[0].colour
}

#[test]
fn a_material_chosen_in_the_window_gives_the_part_its_density_and_mass() {
    let mut h = window();
    assert!((mass(&h) - 24.0).abs() < 1e-9);
    h.get_by_label("Generic  1.00 g/cm³").click();
    h.run_steps(3);
    h.get_by_label("Steel, Mild 7.85 g/cm³").click();
    settle(&mut h, "the material", |a| {
        a.shell.docs[0].material == "Steel, Mild"
    });
    h.run_steps(3);
    assert!((mass(&h) - 24.0 * 7.85).abs() < 1e-9);
    assert_eq!(h.state().shell.docs[0].density, 7.85);
    assert!(
        h.query_by_label("Aluminium 6061 2.70 g/cm³").is_none(),
        "the window closes when one is chosen"
    );
    // the quick-access bar says it
    h.get_by_label("Steel, Mild  7.85 g/cm³");
}

#[test]
fn a_material_of_ones_own_with_a_density_and_the_search() {
    let mut h = window();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Material")
        .click();
    h.run_steps(3);
    // the search narrows the list
    h.get_by_label("Search materials").click();
    h.get_by_label("Search materials").type_text("alu");
    h.run_steps(3);
    h.get_by_label("Aluminium 6061 2.70 g/cm³");
    assert!(h.query_by_label("Steel, Mild 7.85 g/cm³").is_none());
    // a material of one's own: the button waits for a name and a number
    assert!(
        h.get_by_role_and_label(egui::accesskit::Role::Button, "Use own material")
            .accesskit_node()
            .is_disabled()
    );
    h.get_by_label("Own material name").click();
    h.get_by_label("Own material name").type_text("Lead");
    h.get_by_label("Own material density").click();
    h.get_by_label("Own material density").type_text("11,34");
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Use own material")
        .click();
    settle(&mut h, "the material", |a| {
        a.shell.docs[0].material == "Lead"
    });
    assert!((mass(&h) - 24.0 * 11.34).abs() < 1e-9);
}

/// The colour the first body is drawn in: its surface's when it has one, else its own.
fn drawn(h: &Harness<'static, App>) -> [u8; 3] {
    let b = &h.state().shell.docs[0].bodies[0];
    b.surface
        .as_ref()
        .and_then(|s| s.colour)
        .unwrap_or(b.colour)
}

/// The Appearance window (F13.2d) puts a surface on the whole part: the part is drawn in it and
/// weighs the same, and Remove the look gives the part its old colour back.
#[test]
fn an_appearance_changes_the_colour_the_part_is_drawn_in_and_no_gram() {
    let mut h = window();
    let palette = drawn(&h);
    let m = mass(&h);
    // the words on the quick-access bar open the window
    h.get_by_label("From the material").click();
    settle(&mut h, "the library", |a| {
        a.shell.surf.as_ref().is_some_and(|s| !s.library.is_empty())
    });
    h.run_steps(3);
    h.get_by_label("Brass appearance").click();
    settle(&mut h, "the appearance", |a| {
        a.shell.docs[0].bodies[0]
            .surface
            .as_ref()
            .is_some_and(|s| s.colour == Some([201, 169, 75]))
    });
    h.run_steps(5);
    assert_eq!(drawn(&h), [201, 169, 75]);
    assert_eq!(mass(&h), m);
    settle(&mut h, "the words", |a| {
        a.shell.appearance_words() == "Brass"
    });
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Brass"); // on the quick-access bar
    // a colour of one's own
    h.get_by_label("Own colour").click();
    h.get_by_label("Own colour").type_text("#336699");
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Use own colour")
        .click();
    settle(&mut h, "the colour", |a| {
        a.shell.docs[0].bodies[0]
            .surface
            .as_ref()
            .is_some_and(|s| s.colour == Some([0x33, 0x66, 0x99]))
    });
    // the look taken away: the colour of each body again
    settle(&mut h, "the window to be free", |a| {
        a.shell.surf.as_ref().is_some_and(|s| s.writes == 0)
    });
    h.run_steps(5);
    h.get_by_label("Remove the look").click();
    settle(&mut h, "the old look", |a| {
        a.shell.docs[0].bodies[0].surface.is_none()
    });
    h.run_steps(3);
    assert_eq!(drawn(&h), palette);
    settle(&mut h, "the words", |a| {
        a.shell.appearance_words() == "From the material"
    });
}

#[test]
fn with_no_look_said_the_part_is_drawn_in_the_colour_its_material_comes_in() {
    let mut h = window();
    call(&h, "part.set_material", json!({"material": "Steel, Mild"}));
    settle(&mut h, "the material", |a| {
        a.shell.docs[0].material == "Steel, Mild"
    });
    h.run_steps(3);
    assert_eq!(colour(&h), [0x86, 0x8d, 0x95], "Steel, Mill Finish");
    // an appearance of its own wins over the material's
    call(&h, "part.set_appearance", json!({"appearance": "Copper"}));
    settle(&mut h, "the look", |a| {
        a.shell.docs[0].appearance == "Copper"
    });
    assert_eq!(colour(&h), [0xb5, 0x74, 0x4a]);
}

#[test]
fn where_there_is_no_part_the_windows_say_so_and_choose_nothing() {
    let mut app = App::new(Shell::new(vec![Doc::new(
        "Look.pdat",
        Kind::Part,
        vec![],
        vec![],
    )]));
    app.shell.material_open = true;
    app.shell.appearance_open = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), app);
    h.run_steps(3);
    h.get_by_label("Open a part to choose what it is made of.");
    h.get_by_label("Open a part to choose how it looks.");
}
