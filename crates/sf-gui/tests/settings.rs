#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the window remembers.

use sf_gui::ribbon;
use sf_gui::settings::Settings;

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("sf-gui-set-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("gui.json")
}

#[test]
fn settings_are_written_and_read_back_and_damage_means_the_defaults() {
    let path = scratch("rw");
    let s = Settings {
        ui_scale: 1.5,
        dark: false,
        edition: ribbon::Edition::Basic,
        show_edges: false,
        wire: sf_viewport::WireMode::WireOnly,
        cube_style: sf_gui::viewcube::CubeStyle::ObsidianIce,
        agent_panel: false,
        recent: vec!["/a/b.sforge".into(), "/c/d.pdat".into()],
        keys: {
            let mut k = sf_gui::shortcuts::Keys::default();
            k.set(
                "Fit",
                sf_gui::shortcuts::Combo::new(false, false, eframe::egui::Key::G),
            )
            .unwrap();
            k
        },
        show_print: true,
        radial_menu: false,
        sketch_snap: true,
        sketch_show_grid: false,
        sketch_free_colour: false,
        sections: {
            let mut o = sf_gui::settings::Sections::default();
            o.set_open("Keys", true);
            o.set_open("3D mouse", false);
            o
        },
    };
    assert!(s.save(&path));
    assert_eq!(Settings::load(&path), s);
    // the wire mode is a word in the file, and a word that is no mode leaves it as it was
    assert!(
        std::fs::read_to_string(&path)
            .unwrap()
            .contains("\"wire_mode\": \"wire_only\"")
    );
    // the sketch view choices are plain yes/no values in the file
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"sketch_snap\": true"));
    assert!(text.contains("\"sketch_show_grid\": false"));
    assert!(text.contains("\"sketch_free_colour\": false"));
    // an old file without them gives the defaults: snap off, grid shown, free colour on
    std::fs::write(&path, r#"{"dark": false}"#).unwrap();
    let old = Settings::load(&path);
    assert!(!old.sketch_snap && old.sketch_show_grid && old.sketch_free_colour);
    assert!(s.save(&path));
    // the open sections of the Settings window are names in the file; unknown names are left out
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.contains("\"Keys\": true") && text.contains("\"3D mouse\": false"));
    std::fs::write(
        &path,
        r#"{"settings_sections": {"Keys": true, "Nothing": false, "3D mouse": 7}}"#,
    )
    .unwrap();
    let l = Settings::load(&path).sections;
    assert!(l.is_open("Keys") && l.is_open("3D mouse") && !l.is_open("Nothing"));
    assert!(!Settings::default().sections.is_open("Keys"));
    std::fs::write(&path, r#"{"wire_mode": "plaid"}"#).unwrap();
    assert_eq!(Settings::load(&path).wire, sf_viewport::WireMode::Shaded);
    assert!(s.save(&path));
    // not there, not json, wrong kinds, out of range
    assert_eq!(
        Settings::load(&path.with_extension("none")),
        Settings::default()
    );
    std::fs::write(&path, "not json").unwrap();
    assert_eq!(Settings::load(&path), Settings::default());
    std::fs::write(
        &path,
        r#"{"ui_scale": 9, "dark": "yes", "edition": "pro", "language": "xx"}"#,
    )
    .unwrap();
    let l = Settings::load(&path);
    assert_eq!(
        l.ui_scale, 2.0,
        "the size is kept between 100 and 200 per cent"
    );
    assert!(l.dark && l.edition == ribbon::Edition::Full);
    std::fs::write(&path, r#"{"ui_scale": 0.2}"#).unwrap();
    assert_eq!(Settings::load(&path).ui_scale, 1.0);
}

// ------------------------------------------------------------ the edition in the real ribbon

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;

fn part_window() -> Harness<'static, App> {
    let mut d = Doc::new("Part1", Kind::Part, vec![], vec![]);
    d.session = true;
    d.session_kind = Some(DocKind::Part);
    let mut h = Harness::builder()
        .with_size(egui::vec2(2400.0, 900.0))
        .build_ui_state(
            |ui, app: &mut App| app.draw(ui),
            App::new(Shell::new(vec![d])),
        );
    h.run_steps(3);
    h
}

#[test]
fn the_everyday_edition_hides_the_advanced_3d_model_buttons_and_the_sculpt_tab() {
    let mut h = part_window();
    h.state_mut().shell.show_document(0);
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    let has = |h: &Harness<'static, App>, l: &str| h.query_all_by_label(l).next().is_some();
    let advanced = [
        "Code",
        "Catalogue",
        "Thread",
        "Coil",
        "Torus",
        "Draft",
        "Split",
        "Weld",
        "Unfold",
        "Sheet Base",
        "Flange",
        "Hem",
        "Bend",
    ];
    let count = |h: &Harness<'static, App>| {
        ribbon::groups("3D Model")
            .iter()
            .flat_map(|g| g.items.iter().map(|i| i.label))
            .filter(|l| has(h, l))
            .count()
    };
    for l in advanced {
        assert!(has(&h, l), "{l} is there in the full edition");
    }
    assert!(has(&h, "Sculpt"), "the Sculpt tab in the full edition");
    let full = count(&h);
    h.state_mut().shell.edition = ribbon::Edition::Basic;
    h.run_steps(3);
    for l in advanced {
        assert!(!has(&h, l), "{l} is hidden in the everyday edition");
    }
    assert!(!has(&h, "Sculpt"), "no Sculpt tab in the everyday edition");
    for l in [
        "Extrude", "Revolve", "Hole", "Fillet", "Chamfer", "Shell", "Box",
    ] {
        assert!(has(&h, l), "{l} stays");
    }
    let basic = count(&h);
    assert_eq!(full - basic, advanced.len(), "exactly the advanced ones go");
    h.state_mut().shell.edition = ribbon::Edition::Full;
    h.run_steps(3);
    assert_eq!(count(&h), full);
    assert!(has(&h, "Sculpt"));
}

#[test]
fn the_sculpt_tab_open_when_the_edition_turns_everyday_moves_to_3d_model() {
    let mut h = part_window();
    h.state_mut().shell.show_document(0);
    h.get_by_label("Sculpt").click();
    h.run_steps(3);
    assert_eq!(h.state().shell.ribbon_tab, 5);
    h.state_mut().shell.edition = ribbon::Edition::Basic;
    h.run_steps(3);
    assert_eq!(h.state().shell.ribbon_tab, 1);
}
