#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The parts catalogue window driven with the mouse: opened from the ribbon, searched by words,
//! narrowed to a group, a size and a length chosen and a part made in a tab of its own, a nut
//! added to an assembly as a file, a length that the new size is not made in replaced, the
//! session's refusals shown in words, and every control kept inside the window at both interface
//! sizes. What is made is read back from the session, the way an agent would see it. (F13.4b.)

use std::f64::consts::PI;
use std::path::PathBuf;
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

/// The headers of the bolts, screws, nuts and washers: the first kinds of the catalogue, in order.
const ALL: [&str; 7] = [
    "ISO 4017 Hex head bolt, full thread",
    "ISO 4014 Hex head bolt, partial thread",
    "ISO 4762 Socket head cap screw",
    "ISO 10642 Countersunk socket head screw",
    "ISO 4032 Hex nut",
    "ISO 4035 Hex nut, thin",
    "ISO 7089 Flat washer",
];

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

fn type_in(h: &mut Harness<'static, App>, label: &str, text: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .click();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, label)
        .type_text(text);
    if text.is_empty() {
        h.key_press(egui::Key::Backspace);
    }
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

fn ids(h: &Harness<'static, App>) -> Vec<String> {
    let c = h.state().shell.catalogue.as_ref().unwrap();
    c.kinds.iter().map(|k| k.id.clone()).collect()
}

/// The headers of kinds that are on the screen.
fn headers(h: &Harness<'static, App>) -> Vec<String> {
    every_title(h)
        .into_iter()
        .filter(|t| h.query_by_label(t).is_some())
        .collect()
}

/// The headers of every kind in the catalogue, from what the session lists (not the window).
fn every_title(h: &Harness<'static, App>) -> Vec<String> {
    let r = call(h, "catalog.list", json!({}));
    r["result"]["kinds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|k| {
            format!(
                "{} {}",
                k["standard"].as_str().unwrap(),
                k["name"].as_str().unwrap()
            )
        })
        .collect()
}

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

fn pick(h: &Harness<'static, App>, id: &str) -> sf_gui::catalogueui::Pick {
    h.state().shell.catalogue.as_ref().unwrap().picks[id].clone()
}

/// Whether these words are on the screen inside the catalogue window.
fn said_in_window(h: &Harness<'static, App>, words: &str) -> bool {
    let win = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)))
        .expect("the window");
    h.query_all_by_label(words)
        .any(|n| win.expand(1.0).contains_rect(n.rect()))
}

fn note(h: &Harness<'static, App>) -> String {
    h.state().shell.catalogue.as_ref().unwrap().note.clone()
}

/// The lengths a size of a kind is made in, asked of the session (not of the window).
fn lengths(h: &Harness<'static, App>, kind: &str, size: &str) -> Vec<f64> {
    let r = call(h, "catalog.list", json!({"standard": kind, "size": size}));
    r["result"]["kinds"][0]["sizes"][0]["lengths"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_f64().unwrap())
        .collect()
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

fn volume_of(h: &Harness<'static, App>, doc: &str) -> f64 {
    let r = call(h, "part.measure", json!({"doc": doc}));
    let bodies = r["result"]["bodies"].as_array().unwrap();
    assert_eq!(bodies.len(), 1, "{r}");
    bodies[0]["volume"].as_f64().unwrap()
}

// ------------------------------------------------------------------ tests

#[test]
fn the_catalogue_opens_from_the_ribbon_and_words_narrow_it_to_the_hex_parts_in_m8() {
    let (mut h, _) = window_in(true);
    open_catalogue(&mut h);
    let every = every_title(&h);
    assert_eq!(headers(&h), every, "every kind is listed");
    // the fasteners come first, these seven among them in this order (P2 put more between)
    assert_eq!(every[0], ALL[0], "the fasteners come first");
    let at: Vec<usize> = ALL
        .iter()
        .map(|t| every.iter().position(|e| e == t).unwrap())
        .collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{at:?}");
    let washers = call(&h, "catalog.list", json!({"group": "Washers"}))["result"]["kinds"]
        .as_array()
        .unwrap()
        .len();
    assert_eq!(washers, 7);
    h.get_by_label(&format!("{} kinds", every.len()));
    let c = h.state().shell.catalogue.as_ref().unwrap();
    let groups = call(&h, "catalog.list", json!({}))["result"]["groups"].clone();
    assert_eq!(json!(c.groups), groups);
    assert_eq!(c.groups[..4], ["Bolts", "Screws", "Nuts", "Washers"]);
    for g in &c.groups {
        h.get_by_role_and_label(egui::accesskit::Role::Button, g);
    }
    // the bolts, screws and nuts come in M3 or so up to M30 or more: many sizes each
    assert!(
        c.kinds[..6].iter().all(|k| k.sizes.len() > 5),
        "{:?}",
        c.kinds
    );

    // typed a key at a time, a frame each, as fast as a person never could
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Search the catalogue")
        .click();
    h.run_steps(2);
    for ch in "M8 hex".chars() {
        h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Search the catalogue")
            .type_text(&ch.to_string());
        h.step();
    }
    assert_eq!(h.state().shell.catalogue.as_ref().unwrap().query, "M8 hex");
    listed(&mut h);
    assert_eq!(
        ids(&h),
        [
            "iso4017", "iso4014", "iso4032", "iso4033", "iso4035", "en1661"
        ]
    );
    let shown = headers(&h);
    assert_eq!(shown.len(), 6, "{shown:?}");
    for t in [ALL[0], ALL[1], ALL[4], ALL[5]] {
        assert!(shown.iter().any(|s| s == t), "{t}: {shown:?}");
    }
    h.get_by_label("6 kinds");
    let c = h.state().shell.catalogue.as_ref().unwrap();
    for k in &c.kinds {
        let sizes: Vec<&str> = k.sizes.iter().map(|(s, _)| s.as_str()).collect();
        assert_eq!(sizes, ["M8"], "{}", k.id);
    }
    // the words were typed one at a time, and never more than one list was asked at once
    assert_eq!(c.most_in_flight, 1);
    // words that fit nothing say so
    type_in(&mut h, "Search the catalogue", "hex rivet");
    listed(&mut h);
    assert!(ids(&h).is_empty());
    h.get_by_label("Nothing in the catalogue fits these words.");
}

#[test]
fn a_hex_bolt_m10x40_is_made_in_a_tab_of_its_own_with_the_volume_of_its_formula() {
    let (mut h, _) = window_in(true);
    open_catalogue(&mut h);
    expand(&mut h, ALL[0]);
    // it starts at M8, as long as the length nearest four diameters (32) that M8 is made in
    let m8 = lengths(&h, "iso4017", "M8");
    let p = pick(&h, "iso4017");
    assert_eq!(p.size, "M8");
    let d = |l: f64| (l - 32.0).abs();
    assert!(m8.contains(&p.length.unwrap()), "{m8:?}");
    assert!(m8.iter().all(|l| d(*l) >= d(p.length.unwrap())), "{p:?}");
    assert_eq!(p.thread, 1, "marked only, at first");
    choose(&mut h, "Size", "M10");
    choose(&mut h, "Length", "40 mm");
    let p = pick(&h, "iso4017");
    assert_eq!((p.size.as_str(), p.length), ("M10", Some(40.0)));
    // the main sizes are read out as the tables give them
    let d = call(
        &h,
        "catalog.dimensions",
        json!({"kind": "ISO 4017", "size": "M10"}),
    );
    let dims = &d["result"]["dimensions"];
    let (s, k, pitch) = (
        dims["s"].as_f64().unwrap(),
        dims["k"].as_f64().unwrap(),
        dims["pitch"].as_f64().unwrap(),
    );
    settle(&mut h, "the read-out of M10x40", |a| {
        let c = a.shell.catalogue.as_ref().unwrap();
        c.dims_asking.is_none() && c.dims.values().any(|t| t.contains("thread length"))
    });
    h.run_steps(3);
    let words = format!("across flats {}", sf_gui::catalogueui::num(s));
    assert!(
        h.query_all_by_label_contains(&words).next().is_some(),
        "{words} is read out"
    );
    press(&mut h, "Make a part");
    let doc = in_front(&mut h, "ISO 4017 M10x40");
    assert!(note(&h).contains("ISO 4017 M10x40"), "{}", note(&h));
    // a hexagon s across the flats and k high, a shank of 10 by 40, less the 45 degree chamfer of
    // one pitch at its tip (a right triangle of legs p turned round the axis, by Pappus)
    let head = 3f64.sqrt() / 2.0 * s * s * k;
    let shank = PI * 5.0 * 5.0 * 40.0;
    let tip = 2.0 * PI * (5.0 - pitch / 3.0) * (pitch * pitch / 2.0);
    let want = head + shank - tip;
    let got = volume_of(&h, &doc);
    assert!(
        (got - want).abs() <= 5e-3 * want,
        "{got} against the formula {want}"
    );
    // without the chamfer it would be more: the bound is not loose enough to miss it
    assert!(got < head + shank - 0.5 * tip, "{got}");
    // the part has its thread marked (the default): a thread feature, and no grooves cut (the
    // volume above has none taken out)
    let info = call(&h, "document.info", json!({"doc": doc}));
    let threads: Vec<&Value> = info["result"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| f["name"] == "Thread")
        .collect();
    assert_eq!(threads.len(), 1, "{info}");
}

#[test]
fn the_group_buttons_show_only_the_nuts_and_all_of_them_again() {
    let (mut h, _) = window_in(true);
    open_catalogue(&mut h);
    press(&mut h, "Nuts");
    listed(&mut h);
    assert_eq!(
        ids(&h),
        ["iso4032", "iso4033", "iso4035", "iso7040", "en1661"]
    );
    let shown = headers(&h);
    assert_eq!(shown.len(), 5, "{shown:?}");
    assert_eq!(shown[0], ALL[4]);
    assert_eq!(shown[2], ALL[5]);
    // the words and the group together
    type_in(&mut h, "Search the catalogue", "thin");
    listed(&mut h);
    assert_eq!(ids(&h), ["iso4035"]);
    type_in(&mut h, "Search the catalogue", "");
    press(&mut h, "Washers");
    listed(&mut h);
    let shown = headers(&h);
    assert_eq!(shown.len(), 7, "{shown:?}");
    assert_eq!(shown[0], ALL[6]);
    press(&mut h, "All");
    listed(&mut h);
    assert_eq!(headers(&h), every_title(&h));
}

#[test]
fn a_length_the_new_size_is_not_made_in_is_replaced_and_a_refusal_is_said_in_words() {
    let (mut h, _) = window_in(true);
    open_catalogue(&mut h);
    expand(&mut h, ALL[0]);
    // a short M5 bolt (near the top of the list), shorter than any M10 is made
    choose(&mut h, "Size", "M5");
    let m10 = lengths(&h, "iso4017", "M10");
    let short = *lengths(&h, "iso4017", "M5")
        .iter()
        .find(|l| !m10.contains(l))
        .unwrap();
    choose(
        &mut h,
        "Length",
        &format!("{} mm", sf_gui::catalogueui::num(short)),
    );
    assert_eq!(pick(&h, "iso4017").length, Some(short));
    // M10 is not made that short: the window takes the nearest length M10 is made in
    choose(&mut h, "Size", "M10");
    let nearest = m10
        .iter()
        .copied()
        .min_by(|a, b| (a - short).abs().total_cmp(&(b - short).abs()))
        .unwrap();
    let p = pick(&h, "iso4017");
    assert_eq!(p.size, "M10");
    assert_eq!(p.length, Some(nearest), "{m10:?}");
    let shown = format!("{} mm", sf_gui::catalogueui::num(nearest));
    let value = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Length")
        .accesskit_node()
        .value()
        .map(|v| v.to_string());
    assert_eq!(value.as_deref(), Some(shown.as_str()), "{shown} is shown");
    // and what it chose is made, here with no thread at all
    choose(&mut h, "Thread", "None");
    press(&mut h, "Make a part");
    let doc = in_front(
        &mut h,
        &format!("ISO 4017 M10x{}", sf_gui::catalogueui::num(nearest)),
    );
    let info = call(&h, "document.info", json!({"doc": doc}));
    let features = info["result"]["features"].as_array().unwrap();
    assert!(!features.is_empty(), "{info}");
    assert!(!features.iter().any(|f| f["name"] == "Thread"), "{info}");
    // a length that is not in the standard reaches the session: it refuses, and says why
    h.state_mut()
        .shell
        .catalogue
        .as_mut()
        .unwrap()
        .picks
        .get_mut("iso4017")
        .unwrap()
        .length = Some(41.0);
    h.run_steps(3);
    press(&mut h, "Make a part");
    settle(&mut h, "the refusal", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| !c.making && c.note_is_error)
    });
    h.run_steps(3);
    let n = note(&h);
    assert!(
        n.contains("not made 41 long") && n.contains("The lengths are"),
        "{n}"
    );
    assert!(said_in_window(&h, &n), "the refusal is in the window");
}

/// An assembly in front with two boxes in it, made from files in the project folder.
fn assembly_window() -> (Harness<'static, App>, PathBuf) {
    let (mut h, project) = window_in(true);
    for (name, size) in [("plate", [80, 60, 6]), ("post", [6, 6, 40])] {
        let d = call(&h, "part.new", json!({}))["result"]["doc"].clone();
        call(
            &h,
            "feature.add_primitive",
            json!({"doc": d, "kind": "box", "a": size[0], "b": size[1], "c": size[2]}),
        );
        call(
            &h,
            "document.save",
            json!({"doc": d, "path": format!("{name}.sforge"), "overwrite": true}),
        );
        call(&h, "document.close", json!({"doc": d, "discard": true}));
    }
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Assembly)
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    for f in ["plate.sforge", "post.sforge"] {
        call(&h, "assembly.place", json!({"path": f}));
    }
    settle(&mut h, "two components", |a| {
        a.shell.docs[a.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components.len() == 2)
    });
    h.run_steps(3);
    (h, project)
}

fn components(a: &App) -> Vec<String> {
    a.shell.docs[a.shell.active]
        .assembly
        .as_ref()
        .map(|i| i.components.iter().map(|c| c.name.clone()).collect())
        .unwrap_or_default()
}

#[test]
fn a_nut_is_added_to_the_assembly_as_a_file_beside_it_and_a_component_in_its_list() {
    let (mut h, project) = assembly_window();
    let asm = h.state().shell.docs[h.state().shell.active].id.clone();
    open_catalogue(&mut h);
    type_in(&mut h, "Search the catalogue", "4032");
    listed(&mut h);
    expand(&mut h, ALL[4]);
    // a nut has no length
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::ComboBox, "Length")
            .is_none()
    );
    choose(&mut h, "Size", "M6");
    press(&mut h, "Add to the assembly");
    settle(&mut h, "the nut in the assembly", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.adding.is_none())
            && a.shell.docs.get(a.shell.active).and_then(|d| d.id.clone()) == asm
            && components(a).len() == 3
    });
    h.run_steps(5);
    let names = components(h.state());
    assert!(names.contains(&"ISO 4032 M6:1".to_owned()), "{names:?}");
    let file = project.join("ISO 4032 M6.sforge");
    assert!(file.exists(), "{} is written", file.display());
    // the part's own tab was closed again: the file is what the assembly refers to
    assert!(
        !h.state()
            .shell
            .docs
            .iter()
            .any(|d| d.title.starts_with("ISO 4032")),
        "the part's tab is gone"
    );
    // the nut in the assembly is the size of an M6 nut: across the flats s, m high
    let d = call(
        &h,
        "catalog.dimensions",
        json!({"kind": "iso4032", "size": "M6"}),
    );
    let (s, m) = (
        d["result"]["dimensions"]["s"].as_f64().unwrap(),
        d["result"]["dimensions"]["m"].as_f64().unwrap(),
    );
    let opened = call(&h, "document.open", json!({"path": file.to_string_lossy()}));
    let doc = opened["result"]["doc"].as_str().unwrap().to_owned();
    let b = &call(&h, "part.measure", json!({"doc": doc}))["result"]["bodies"][0]["bbox"];
    let size = |i: usize| b["max"][i].as_f64().unwrap() - b["min"][i].as_f64().unwrap();
    assert!(
        (size(1) - s).abs() < 1e-3 && (size(2) - m).abs() < 1e-3,
        "{b}"
    );
    call(&h, "document.close", json!({"doc": doc, "discard": true}));
    // the same nut again: the file is there, so it is placed as it is
    settle(&mut h, "the assembly in front", |a| {
        a.shell.docs.get(a.shell.active).and_then(|d| d.id.clone()) == asm
    });
    h.run_steps(3);
    press(&mut h, "Add to the assembly");
    settle(&mut h, "a second nut", |a| components(a).len() == 4);
    assert!(components(h.state()).contains(&"ISO 4032 M6:2".to_owned()));
    assert!(note(&h).contains("ISO 4032 M6:2"), "{}", note(&h));
}

#[test]
fn an_assembly_without_a_folder_must_be_saved_before_a_part_is_added() {
    let (mut h, project) = window_in(false);
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .get(a.shell.active)
            .is_some_and(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    h.run_steps(3);
    assert!(h.state().shell.last_folder.is_none());
    open_catalogue(&mut h);
    expand(&mut h, ALL[6]);
    // the opened entry is taller than the list's room now (larger text): the list scrolls
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add to the assembly")
        .scroll_to_me();
    h.run_steps(3);
    press(&mut h, "Add to the assembly");
    let n = note(&h);
    assert!(n.starts_with("Save the assembly first"), "{n}");
    assert!(said_in_window(&h, &n), "it is said in the window");
    assert!(components(h.state()).is_empty());
    assert!(std::fs::read_dir(&project).unwrap().next().is_none());
    // in a part there is nothing to add to
    let part = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.kind == Kind::Part)
        .unwrap();
    h.state_mut().shell.show_document(part);
    h.run_steps(5);
    assert!(
        h.query_by_role_and_label(egui::accesskit::Role::Button, "Add to the assembly")
            .is_none()
    );
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Make a part");
}

/// Every control of the window is inside it, from its left edge to its right.
fn controls_are_reachable(h: &Harness<'static, App>, scale: f32) {
    let win = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)))
        .expect("the window");
    // (two panes since the dialog shell of the new look: at most `WIDTH`, which was 460 for
    // the one list of before)
    assert!(
        win.width() <= sf_gui::catalogueui::WIDTH + 2.0,
        "{scale}: the window is {} wide",
        win.width()
    );
    let screen = h.ctx.content_rect();
    assert!(win.right() <= screen.right() + 1.0, "{scale}: {win:?}");
    let mut seen = 0;
    let mut labels: Vec<&str> = vec![
        "Search the catalogue",
        "All",
        "Bolts",
        "Screws",
        "Nuts",
        "Washers",
        "Size",
        "Length",
        "Thread",
        "Make a part",
        "Add to the assembly",
    ];
    labels.extend(ALL);
    for l in labels {
        for n in h.query_all_by_label(l) {
            let r = n.rect();
            if r.top() > win.bottom() {
                continue;
            }
            seen += 1;
            assert!(
                r.left() >= win.left() - 1.0 && r.right() <= win.right() + 1.0,
                "{scale}: {l} reaches out of the window: {r:?} in {win:?}"
            );
        }
    }
    assert!(seen >= 15, "{scale}: only {seen} controls seen");
}

#[test]
fn every_control_of_the_window_is_inside_it_at_both_interface_sizes() {
    let (mut h, _) = assembly_window();
    open_catalogue(&mut h);
    expand(&mut h, ALL[0]);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Add to the assembly");
    controls_are_reachable(&h, 1.0);
    h.state_mut().shell.set_scale(2.0);
    h.run_steps(10);
    controls_are_reachable(&h, 2.0);
    // and every drop-down has a name
    for c in h.query_all_by_role(egui::accesskit::Role::ComboBox) {
        assert!(c.accesskit_node().label().is_some_and(|l| !l.is_empty()));
    }
}

/// The middle button (the mouse wheel) pressed and let go at a place.
fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

#[test]
fn the_source_of_the_size_chosen_is_shown_and_the_wheel_opens_its_long_tip() {
    use sf_gui::tips::{HINT, tip};
    let (mut h, _) = window_in(true);
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    open_catalogue(&mut h);
    type_in(&mut h, "Search the catalogue", "4032");
    listed(&mut h);
    expand(&mut h, ALL[4]);
    // written here from the data policy: a nut typed from its standard and compared with a
    // second, open source (P2)
    let want = "Source: ISO 4032 (values re-keyed), cross-checked with Independent open fastener \
                tables. Status: cross-checked.";
    let d = call(
        &h,
        "catalog.dimensions",
        json!({"kind": "iso4032", "size": pick(&h, "iso4032").size}),
    );
    assert_eq!(
        d["result"]["source"]["summary"],
        "ISO 4032 (values re-keyed), cross-checked with Independent open fastener tables"
    );
    assert!(said_in_window(&h, want), "the source line is in the window");
    // hovering it gives the short tip and the reminder of the wheel, not the long one
    let at = h.get_by_label(want).rect().center();
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label("Where the sizes of this part come from.");
    h.get_by_label(HINT);
    let long = tip("catalogue:Source").unwrap().1;
    assert!(h.query_by_label(long).is_none(), "not yet the long one");
    // the wheel pressed over it opens the long tip, which stays while the pointer does
    middle(&mut h, at);
    h.run_steps(3);
    h.get_by_label(long);
    assert!(h.query_by_label(HINT).is_none(), "the reminder gives way");
    // leaving the line closes it
    h.hover_at(egui::pos2(5.0, 890.0));
    h.run_steps(4);
    assert!(h.query_by_label(long).is_none(), "closed on leaving");
    // another kind says its own standard, and one no second source had numbers for says it is
    // unverified
    type_in(&mut h, "Search the catalogue", "10642");
    listed(&mut h);
    expand(&mut h, ALL[3]);
    settle(&mut h, "the source of the countersunk screw", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.sources.values().any(|s| s.contains("ISO 10642")))
    });
    h.run_steps(3);
    assert!(said_in_window(
        &h,
        "Source: ISO 10642 (values re-keyed). Status: unverified."
    ));
}

#[test]
fn the_search_field_and_the_size_length_and_thread_lists_have_a_short_and_a_long_tip() {
    use sf_gui::tips::{HINT, tip};
    let (mut h, _) = window_in(true);
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    open_catalogue(&mut h);
    expand(&mut h, ALL[0]);
    let mut seen = Vec::new();
    for (key, role, label) in [
        (
            "catalogue:Search",
            egui::accesskit::Role::TextInput,
            "Search the catalogue",
        ),
        ("catalogue:Size", egui::accesskit::Role::ComboBox, "Size"),
        (
            "catalogue:Length",
            egui::accesskit::Role::ComboBox,
            "Length",
        ),
        (
            "catalogue:Thread",
            egui::accesskit::Role::ComboBox,
            "Thread",
        ),
    ] {
        let (short, long) = tip(key).unwrap_or_else(|| panic!("{key} has a tip"));
        let at = h.get_by_role_and_label(role, label).rect().center();
        h.hover_at(at);
        h.run_steps(4);
        h.get_by_label(short);
        h.get_by_label(HINT);
        assert!(
            h.query_by_label(long).is_none(),
            "{key}: not yet the long one"
        );
        middle(&mut h, at);
        h.run_steps(3);
        h.get_by_label(long);
        h.hover_at(egui::pos2(5.0, 890.0));
        h.run_steps(4);
        assert!(h.query_by_label(long).is_none(), "{key}: closed on leaving");
        seen.push(key);
    }
    assert_eq!(seen.len(), 4);
}

// ------------------------------------------------------------------ kinds made from parameters

/// The header of the spur gear: its standard and its name.
const SPUR: &str = "ISO 53 Spur gear";

/// The read-out of the kind open is the answer to what its form says now.
fn read_out(h: &mut Harness<'static, App>, words: &str) {
    settle(h, words, |a| {
        let c = a.shell.catalogue.as_ref().unwrap();
        c.dims_asking.is_none() && c.dims.values().any(|t| t.lines().any(|l| l == words))
    });
    h.run_steps(3);
}

/// The value of a parameter of a part, asked of the session.
fn param_of(h: &Harness<'static, App>, doc: &str, name: &str) -> f64 {
    let r = call(h, "param.list", json!({"doc": doc}));
    r["result"]["parameters"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["name"] == name)
        .unwrap_or_else(|| panic!("no parameter {name}: {r}"))["value"]
        .as_f64()
        .unwrap()
}

#[test]
fn a_spur_gear_is_made_from_the_module_and_teeth_typed_with_its_pitch_diameter_read_out() {
    let (mut h, _) = window_in(true);
    open_catalogue(&mut h);
    press(&mut h, "Gears");
    listed(&mut h);
    assert!(ids(&h).contains(&"spur_gear".to_owned()), "{:?}", ids(&h));
    assert!(!ids(&h).contains(&"iso4017".to_owned()), "only the gears");
    expand(&mut h, SPUR);
    // the form starts at the defaults the catalogue gives, and reads out what follows from them
    let p = pick(&h, "spur_gear");
    assert_eq!(p.value("module"), Some("2"));
    assert_eq!(p.value("teeth"), Some("20"));
    // the pitch diameter is m z and the tip m (z + 2), written here from the formula
    read_out(&mut h, "Pitch diameter: 40 mm");
    type_in(&mut h, "Module", "3");
    type_in(&mut h, "Teeth", "24");
    read_out(&mut h, "Pitch diameter: 72 mm");
    assert!(said_in_window(&h, "Pitch diameter: 72 mm"));
    assert!(said_in_window(&h, "Tip diameter: 78 mm"));
    // the source of the formulas, and how far they were checked
    settle(&mut h, "the source line", |a| {
        let c = a.shell.catalogue.as_ref().unwrap();
        c.last_source
            .get("spur_gear")
            .is_some_and(|s| s.contains("ISO 53"))
    });
    h.run_steps(3);
    let source = h.state().shell.catalogue.as_ref().unwrap().last_source["spur_gear"].clone();
    assert!(source.ends_with("Status: unverified."), "{source}");
    assert!(said_in_window(&h, &source));
    // a module that is not a number is named, and nothing can be made of it
    type_in(&mut h, "Module", "three");
    assert!(said_in_window(&h, "Module: write a number."));
    let make = h.get_by_role_and_label(egui::accesskit::Role::Button, "Make a part");
    assert!(make.accesskit_node().is_disabled(), "Make a part is grey");
    // one outside the ISO 54 series is refused by the session, with the parameter named
    type_in(&mut h, "Module", "2.7");
    settle(&mut h, "the refusal", |a| {
        let c = a.shell.catalogue.as_ref().unwrap();
        c.dims_asking.is_none()
            && c.dims
                .values()
                .any(|t| t.contains("A module of 2.7 mm is not in the ISO 54 series."))
    });
    h.run_steps(3);
    // while the Module box still has the keyboard the refusal is held back (the number could be
    // half typed); it shows once the box lets go
    assert!(
        h.query_all_by_label_contains("A module of 2.7 mm is not in the ISO 54 series.")
            .next()
            .is_none(),
        "the refusal waits while the box is being typed in"
    );
    h.get_by_label("Pitch diameter: 72 mm").click();
    h.run_steps(3);
    assert!(
        h.query_all_by_label_contains("A module of 2.7 mm is not in the ISO 54 series.")
            .next()
            .is_some(),
        "the refusal is in the window"
    );
    type_in(&mut h, "Module", "3");
    read_out(&mut h, "Pitch diameter: 72 mm");
    press(&mut h, "Make a part");
    let doc = in_front(&mut h, "Spur gear m3 z24");
    // the part carries the numbers as its parameters
    assert!((param_of(&h, &doc, "module") - 3.0).abs() < 1e-9);
    assert!((param_of(&h, &doc, "teeth") - 24.0).abs() < 1e-9);
    assert!((param_of(&h, &doc, "pitch_diameter") - 72.0).abs() < 1e-9);
    // and the form keeps what was typed for the next one
    assert_eq!(pick(&h, "spur_gear").value("module"), Some("3"));
}

/// Every control of the form of the spur gear is inside the window.
fn form_is_reachable(h: &Harness<'static, App>, what: &str) {
    let win = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)))
        .expect("the window");
    let screen = h.ctx.content_rect();
    assert!(
        win.right() <= screen.right() + 1.0 && win.left() >= screen.left() - 1.0,
        "{what}: {win:?} in {screen:?}"
    );
    let mut seen = 0;
    for l in [
        "Module",
        "Module series",
        "Teeth",
        "Pressure angle",
        "Shift",
        "Face width",
        "Bore",
        "Keyway",
        "Make a part",
        "Gears",
        "Springs",
        "Drives",
    ] {
        for n in h.query_all_by_label(l) {
            let r = n.rect();
            if r.top() > win.bottom() || r.bottom() < win.top() {
                continue;
            }
            seen += 1;
            assert!(
                r.left() >= win.left() - 1.0 && r.right() <= win.right() + 1.0,
                "{what}: {l} reaches out of the window: {r:?} in {win:?}"
            );
        }
    }
    assert!(seen >= 8, "{what}: only {seen} controls seen");
}

#[test]
fn the_form_of_a_gear_fits_the_window_at_1280_by_720_and_at_twice_the_size() {
    let (mut h, _) = window_at(true, egui::vec2(1280.0, 720.0));
    open_catalogue(&mut h);
    press(&mut h, "Gears");
    listed(&mut h);
    expand(&mut h, SPUR);
    form_is_reachable(&h, "1280x720");
    h.state_mut().shell.set_scale(2.0);
    h.run_steps(10);
    form_is_reachable(&h, "1280x720 at 200%");
    for c in h.query_all_by_role(egui::accesskit::Role::ComboBox) {
        assert!(c.accesskit_node().label().is_some_and(|l| !l.is_empty()));
    }
}

#[test]
fn the_wheel_over_a_parameter_and_a_result_opens_their_long_tips() {
    use sf_gui::tips::{HINT, tip};
    let (mut h, _) = window_in(true);
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    open_catalogue(&mut h);
    press(&mut h, "Springs");
    listed(&mut h);
    expand(&mut h, "EN 13906-1 Compression spring");
    // a parameter: a box to type in
    let (short, long) = tip("catalogue:param:wire_diameter").unwrap();
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::TextInput, "Wire diameter")
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(short);
    h.get_by_label(HINT);
    assert!(h.query_by_label(long).is_none(), "not yet the long one");
    middle(&mut h, at);
    h.run_steps(3);
    h.get_by_label(long);
    h.hover_at(egui::pos2(5.0, 890.0));
    h.run_steps(4);
    assert!(h.query_by_label(long).is_none(), "closed on leaving");
    // a choice: a drop-down
    let (short, long) = tip("catalogue:param:ends").unwrap();
    let at = h
        .get_by_role_and_label(egui::accesskit::Role::ComboBox, "Ends")
        .rect()
        .center();
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(short);
    middle(&mut h, at);
    h.run_steps(3);
    h.get_by_label(long);
    h.hover_at(egui::pos2(5.0, 890.0));
    h.run_steps(4);
    // a number read out: the rate of the spring, G d^4 / (8 D^3 n) with the defaults
    // (G 81500, d 2, D 20, n 8), written here from the formula
    let rate = 81500.0 * 16.0 / (8.0 * 8000.0 * 8.0);
    let line = format!(
        "Rate: {} N/mm",
        sf_gui::catalogueui::num((rate * 1000.0f64).round() / 1000.0)
    );
    read_out(&mut h, &line);
    let (short, long) = tip("catalogue:Results").unwrap();
    let at = h.get_by_label(&line).rect().center();
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(short);
    middle(&mut h, at);
    h.run_steps(3);
    h.get_by_label(long);
}
