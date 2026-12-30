#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Two things of the catalogue form that were noise: (1) the planes a generator makes for its own
//! construction (the four loft sections of a helical gear) are not drawn in the view of the part
//! that is made, though they stay in the Model tree and the gear's parameters stay editable; and
//! (2) a number typed into the form is refused by the session at every key ("teeth must be ... not
//! 2.0" while "24" is typed): nothing is written to the log for it and the window waits with its
//! message until the box lets go of the keyboard. Real clicks and keys.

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
    let project = std::env::temp_dir().join(format!("sf-cat-quiet-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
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
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(150),
            "waited for {what}: {:?} {:?}",
            h.state().shell.catalogue.as_ref().map(|c| (
                c.expanded.clone(),
                c.dims.keys().cloned().collect::<Vec<_>>(),
                c.dims_asking.clone(),
                c.note.clone(),
                c.kinds.len()
            )),
            h.state()
                .shell
                .docs
                .iter()
                .map(|d| (d.title.clone(), d.bodies.len(), d.features.len()))
                .collect::<Vec<_>>()
        );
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

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

fn open_gears(h: &mut Harness<'static, App>, header: &str) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Catalogue")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the Catalogue button")
        .click();
    h.run_steps(3);
    settle(h, "the list", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.loaded && !c.want && c.in_flight == 0)
    });
    h.run_steps(3);
    press(h, "Gears");
    settle(h, "the list of gears", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.loaded && !c.want && c.in_flight == 0)
    });
    h.run_steps(3);
    h.get_by_label(header).click();
    h.run_steps(3);
    settle(h, "the read-out", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.dims_asking.is_none() && !c.dims.is_empty())
    });
    h.run_steps(3);
}

#[test]
fn the_loft_planes_of_a_helical_gear_are_not_drawn_but_stay_in_the_tree() {
    let mut h = window();
    open_gears(&mut h, "ISO 53 Helical gear");
    // the form of a helical gear is long: scroll the button into the window
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Make a part")
        .scroll_to_me();
    h.run_steps(5);
    assert!(
        !h.get_by_role_and_label(egui::accesskit::Role::Button, "Make a part")
            .accesskit_node()
            .is_disabled()
    );
    press(&mut h, "Make a part");
    h.run_steps(3);
    eprintln!(
        "making: {:?}",
        h.state()
            .shell
            .catalogue
            .as_ref()
            .map(|c| (c.making, c.note.clone()))
    );
    settle(&mut h, "the gear", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.title.starts_with("Helical gear") && !d.bodies.is_empty())
    });
    h.run_steps(8);
    let i = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.title.starts_with("Helical gear"))
        .unwrap();
    let doc = &h.state().shell.docs[i];
    let planes: Vec<_> = doc
        .features
        .iter()
        .filter(|f| f.kind == "workplane")
        .collect();
    assert!(
        planes.len() >= 3,
        "the loft has its section planes: {}",
        planes.len()
    );
    // none of them is shown: not by the rule of the view, and not in what was painted
    for f in &planes {
        assert!(!doc.sketch3d.work_visible(f), "{} is drawn", f.name);
    }
    assert!(
        doc.sketch3d.work_painted.is_empty(),
        "painted: {:?}",
        doc.sketch3d.work_painted
    );
    // the gear's own parameters are still there to edit
    let id = doc.id.clone().unwrap();
    let r = call(&h, "param.list", json!({"doc": id}));
    let names: Vec<&str> = r["result"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| p["name"].as_str())
        .collect();
    for n in ["module", "teeth", "helix_angle", "face_width"] {
        assert!(names.contains(&n), "{n} in {names:?}");
    }
    // and a plane the person makes is drawn (the rule hides only what the program made)
    call(
        &h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 50, "name": "My plane"}),
    );
    settle(&mut h, "my plane", |a| {
        a.shell.docs[i]
            .features
            .iter()
            .any(|f| f.name == "My plane")
    });
    h.run_steps(5);
    let doc = &h.state().shell.docs[i];
    let mine = doc.features.iter().find(|f| f.name == "My plane").unwrap();
    assert!(doc.sketch3d.work_visible(mine));
    assert_eq!(
        doc.sketch3d.work_painted.len(),
        1,
        "{:?}",
        doc.sketch3d.work_painted
    );
}

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.key_press(egui::Key::Backspace);
    h.run_steps(2);
    // one key at a time, the way it is typed; the session answers between the keys
    for c in text.chars() {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
            .type_text(&c.to_string());
        h.run_steps(3);
        settle(h, "the answer", |a| {
            a.shell
                .catalogue
                .as_ref()
                .is_some_and(|c| c.dims_asking.is_none() && c.in_flight == 0)
        });
        std::thread::sleep(Duration::from_millis(30));
        h.run_steps(3);
    }
}

#[test]
fn typing_24_into_teeth_key_by_key_writes_nothing_to_the_log_and_shows_no_refusal_until_done() {
    let mut h = window();
    open_gears(&mut h, "ISO 53 Spur gear");
    let before = sf_gui::live::logged_failures().len();
    // teeth is 20; one tooth is not a gear: "1" is refused on the way to "14" ...
    type_in(&mut h, "Teeth", "1");
    let refused = h
        .state()
        .shell
        .catalogue
        .as_ref()
        .unwrap()
        .dims_refused
        .len();
    assert!(refused > 0, "the session did refuse the half-typed number");
    let c = h.state().shell.catalogue.as_ref().unwrap();
    let words: Vec<String> = c
        .dims
        .iter()
        .filter(|(k, _)| c.dims_refused.contains(*k))
        .map(|(_, t)| t.clone())
        .collect();
    let refusal = words.first().cloned().unwrap();
    // ... and the box still has the keyboard: the refusal is held back
    assert!(
        h.query_all_by_label_contains(&refusal).next().is_none(),
        "the refusal shows while typing: {refusal}"
    );
    type_in(&mut h, "Teeth", "24");
    let c = h.state().shell.catalogue.as_ref().unwrap();
    assert!(
        c.dims
            .values()
            .any(|t| t.lines().any(|l| l == "Pitch diameter: 48 mm")),
        "24 teeth are read out: {:?}",
        c.dims
    );
    assert!(!c.note_is_error, "no error flag: {}", c.note);
    let log: Vec<String> = sf_gui::live::logged_failures()
        .into_iter()
        .skip(before)
        .filter(|l| l.contains("catalog.dimensions"))
        .collect();
    assert!(log.is_empty(), "the log says: {log:?}");
    // a refusal that is final shows once the box lets go
    type_in(&mut h, "Teeth", "1");
    h.get_by_label("Pitch diameter: 48 mm").click();
    h.run_steps(3);
    assert!(
        h.query_all_by_label_contains(&refusal).next().is_some(),
        "the refusal shows when the box is let go: {refusal}"
    );
}
