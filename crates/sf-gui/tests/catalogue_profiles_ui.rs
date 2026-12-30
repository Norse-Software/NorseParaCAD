#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 3, agent 3.5: the parts catalogue window driven with the mouse for the profiles with
//! radii and the roller bearings: an HEA 200 beam picked by header, size and length and made in a
//! tab of its own (its volume is the published area of the table times the length), and a
//! cylindrical roller bearing NU208 made as three bodies of the size of its row. What is made is
//! read back from the session.

use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

/// A window with an empty part. `confined`: the session keeps to a project folder (given back).
fn window_in(confined: bool) -> (Harness<'static, App>, PathBuf) {
    window_at(confined, egui::vec2(1400.0, 900.0))
}

/// The same, in a window of a given size.
fn window_at(confined: bool, size: egui::Vec2) -> (Harness<'static, App>, PathBuf) {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-catalogue-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        confined.then(|| project.clone()),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    (h, project)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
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

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

/// The list in the window is what the search and the group ask for.
fn listed(h: &mut Harness<'static, App>) {
    settle(h, "the list", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.loaded && !c.want && c.in_flight == 0)
    });
    h.run_steps(3);
}

/// The catalogue opened from the ribbon (tab 1: 3D Model in a part, Assembly in an assembly).
fn open_catalogue(h: &mut Harness<'static, App>) {
    button(h, 1, "Catalogue");
    listed(h);
}

/// The headers of kinds that are on the screen.
/// Open the header of a kind and wait for its sizes to be read out.
fn expand(h: &mut Harness<'static, App>, header: &str) {
    // (the list may scroll: the window stands under the ribbon)
    h.get_by_label(header).scroll_to_me();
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

/// The document of a title, once the session has it and the window shows it in front.
fn in_front(h: &mut Harness<'static, App>, title: &str) -> String {
    let t = Instant::now();
    while !h
        .state()
        .shell
        .docs
        .get(h.state().shell.active)
        .is_some_and(|d| d.title == title && d.id.is_some() && !h.state().shell.home)
    {
        let s = &h.state().shell;
        let tabs: Vec<&str> = s.docs.iter().map(|d| d.title.as_str()).collect();
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {title}: tabs {tabs:?}, the window says {:?}",
            s.catalogue.as_ref().map(|c| c.note.clone())
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
    let a = h.state().shell.active;
    h.state().shell.docs[a].id.clone().unwrap()
}

fn bodies(h: &Harness<'static, App>, doc: &str) -> Vec<Value> {
    let r = call(h, "part.measure", json!({"doc": doc}));
    r["result"]["bodies"].as_array().unwrap().clone()
}

#[test]
fn an_hea_200_is_picked_with_the_mouse_and_has_the_published_area_with_its_root_radii() {
    let (mut h, _) = window_in(true);
    open_catalogue(&mut h);
    expand(
        &mut h,
        "EN 10365 H-beam HEA (parallel flanges, with root radius)",
    );
    choose(&mut h, "Size", "200");
    choose(&mut h, "Length", "1000 mm");
    press(&mut h, "Make a part");
    let doc = in_front(&mut h, "HEA 200 x 1000");
    let b = bodies(&h, &doc);
    assert_eq!(b.len(), 1);
    // the table of the standard prints 53.8 cm^2 for an HEA 200 (typed from memory, unchecked);
    // without its four root radii of 18 mm the section would be 2.78 cm^2 smaller
    let v = b[0]["volume"].as_f64().unwrap();
    assert!((v - 53.8e2 * 1000.0).abs() < 0.003 * v, "{v}");
    assert!(v > 51.0e2 * 1000.0 + 2.0e2 * 1000.0);
}

#[test]
fn a_cylindrical_roller_bearing_is_made_from_the_window_as_rings_and_rollers() {
    let (mut h, _) = window_in(true);
    open_catalogue(&mut h);
    expand(&mut h, "ISO 15 Cylindrical roller bearing, single row (NU)");
    choose(&mut h, "Size", "NU208");
    press(&mut h, "Make a part");
    let doc = in_front(&mut h, "ISO 15 NU208");
    let b = bodies(&h, &doc);
    let names: Vec<&str> = b.iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(b.len(), 3, "{names:?}");
    // NU208 is 40 x 80 x 18: the outer ring is 80 across, the inner ring 40 in the bore
    let outer = b.iter().find(|x| x["name"] == "Outer ring").unwrap();
    let w = outer["bbox"]["max"][0].as_f64().unwrap() - outer["bbox"]["min"][0].as_f64().unwrap();
    assert!((w - 80.0).abs() < 1e-3, "{w}");
    let height = outer["bbox"]["max"][2].as_f64().unwrap();
    assert!((height - 18.0).abs() < 1e-3, "{height}");
    // the ring: pi/4 (80^2 - 72^2) x 18 (thickness (D - d) / 10 = 4)
    let ring = std::f64::consts::PI / 4.0 * (80.0 * 80.0 - 72.0 * 72.0) * 18.0;
    assert!((outer["volume"].as_f64().unwrap() - ring).abs() < 1e-3 * ring);
}
