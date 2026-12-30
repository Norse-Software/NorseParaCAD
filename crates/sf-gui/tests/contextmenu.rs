#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The right-click menus (3D view: face, edge, body, component, nothing; Model tree: body and
//! component rows) and the ways to open the radial menu (right drag, holding the right button,
//! holding Space). Real pointer and key events; what should happen is worked out here by hand
//! (which bodies are hidden, which feature made a face, where a part file is).

use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Modifiers, Pos2, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::contextmenu::{self, MENUS};
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::quickmenu::{self, Act, Context, Opening};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::Element;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-ctxmenu-{}-{n}", std::process::id()));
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
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}; the status line: {}",
            h.state().shell.status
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

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

/// A part with a box 40 x 30 x 20 on the origin, fitted in the view.
fn boxed() -> Harness<'static, App> {
    let mut h = window();
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    h
}

fn active(h: &Harness<'static, App>) -> usize {
    h.state().shell.active
}

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> Pos2 {
    let a = active(h);
    let rect = h.state().shell.viewport_rects[&a];
    let cam = h.state().shell.docs[a].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

/// The middle of the top face of the box.
fn top(h: &Harness<'static, App>) -> Pos2 {
    on_screen(h, [20.0, 15.0, 20.0])
}

/// The middle of the front top edge of the box.
fn edge(h: &Harness<'static, App>) -> Pos2 {
    on_screen(h, [20.0, 0.0, 20.0])
}

/// A spot of the 3D view with nothing on it.
fn nothing(h: &Harness<'static, App>) -> Pos2 {
    h.state().shell.viewport_rects[&active(h)].min + vec2(40.0, 40.0)
}

fn button(h: &mut Harness<'static, App>, b: egui::PointerButton, at: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: b,
        pressed,
        modifiers: Modifiers::NONE,
    });
}

/// A right click, as a person gives it: rest the pointer, press, let go.
fn right_click(h: &mut Harness<'static, App>, at: Pos2) {
    h.hover_at(at);
    h.step();
    h.step();
    button(h, egui::PointerButton::Secondary, at, true);
    h.step();
    button(h, egui::PointerButton::Secondary, at, false);
    h.run_steps(3);
}

/// A left click on a control found by its name.
fn click_named(h: &mut Harness<'static, App>, name: &str) {
    let at = h.get_by_label(name).rect().center();
    h.hover_at(at);
    h.step();
    button(h, egui::PointerButton::Primary, at, true);
    h.step();
    button(h, egui::PointerButton::Primary, at, false);
    h.run_steps(3);
}

fn has(h: &Harness<'static, App>, name: &str) -> bool {
    h.query_by_label(name).is_some()
}

fn disabled(h: &Harness<'static, App>, name: &str) -> bool {
    h.get_by_label(name).accesskit_node().is_disabled()
}

fn status(h: &Harness<'static, App>) -> String {
    h.state().shell.status.clone()
}

/// The id of the only feature of the part that is not a sketch (the box).
fn the_box(h: &Harness<'static, App>) -> (i64, String) {
    let f = h.state().shell.docs[0]
        .features
        .iter()
        .find(|f| f.kind == "primitive")
        .expect("the box feature");
    (f.id, f.name.clone())
}

// ------------------------------------------------------------------ by hand

#[test]
fn the_menus_are_one_table_of_buttons_that_exist_each_with_a_tip() {
    for (ctx, groups) in MENUS {
        assert!(!groups.is_empty(), "{}", ctx.name());
        let mut seen = HashSet::new();
        for g in groups {
            assert!(!g.is_empty(), "an empty group in {}", ctx.name());
            for e in *g {
                assert!(seen.insert(e.label), "{} twice in {}", e.label, ctx.name());
                if let Act::Ribbon(b) = e.act {
                    assert!(
                        sf_gui::actions::action(b).is_some(),
                        "{b} is not a ribbon button"
                    );
                }
                let (short, long) = sf_gui::tips::tip(&contextmenu::tip_key(e.label))
                    .unwrap_or_else(|| panic!("no tip for {}", e.label));
                assert!(long.len() > short.len());
            }
        }
    }
    // what the person asked for: edit, suppress, rename, measure, sketch on a face; isolate a
    // body; ground, suppress, open and remove a component
    let words = |ctx: Context| -> Vec<&str> {
        contextmenu::groups(ctx)
            .iter()
            .flat_map(|g| g.iter().map(|e| e.label))
            .collect()
    };
    for w in [
        "Sketch on face",
        "Edit feature",
        "Suppress feature",
        "Rename feature",
        "Measure",
        "Isolate",
    ] {
        assert!(words(Context::Face).contains(&w), "face: {w}");
    }
    for w in ["Fillet", "Chamfer", "Select chain", "Measure"] {
        assert!(words(Context::Edge).contains(&w), "edge: {w}");
    }
    for w in ["Isolate", "Move", "Properties", "Measure"] {
        assert!(words(Context::Body).contains(&w), "body: {w}");
    }
    for w in [
        "Isolate",
        "Ground",
        "Suppress",
        "Open part",
        "Remove component",
    ] {
        assert!(words(Context::Component).contains(&w), "component: {w}");
    }
    // the sketch has its own menus
    assert!(contextmenu::groups(Context::Sketch).is_empty());
    // the radial menu has a component set too, every sector with a tip
    let ring: Vec<&str> = quickmenu::row(Context::Component)
        .iter()
        .flatten()
        .map(|s| s.label)
        .collect();
    assert_eq!(
        ring,
        [
            "Isolate",
            "Ground",
            "Hide",
            "Mate",
            "Suppress",
            "Open part",
            "Measure",
            "Properties"
        ]
    );
    for k in quickmenu::tip_keys() {
        assert!(sf_gui::tips::tip(&k).is_some(), "{k}");
    }
    assert!(sf_gui::tips::tip(contextmenu::OPENING_TIP).is_some());
}

#[test]
fn what_a_pick_is_and_what_isolating_hides_worked_out_by_hand() {
    use contextmenu::context_of;
    assert_eq!(context_of(Kind::Part, false, None), Context::Empty);
    assert_eq!(
        context_of(Kind::Part, false, Some((3, Some(Element::Face(2))))),
        Context::Face
    );
    assert_eq!(
        context_of(Kind::Part, false, Some((3, Some(Element::Edge(0))))),
        Context::Edge
    );
    assert_eq!(
        context_of(Kind::Part, false, Some((3, None))),
        Context::Body
    );
    // in an assembly the session knows, anything picked is a component
    assert_eq!(
        context_of(Kind::Assembly, true, Some((3, Some(Element::Face(1))))),
        Context::Component
    );
    assert_eq!(context_of(Kind::Assembly, true, None), Context::Empty);
    // an assembly not read yet: by the pick
    assert_eq!(
        context_of(Kind::Assembly, false, Some((1, None))),
        Context::Body
    );
    // isolate: all but the kept ones
    let hide = contextmenu::isolated(&[1, 2, 3, 4], &[2, 4]);
    assert_eq!(hide, HashSet::from([1, 3]));
    assert!(contextmenu::isolated(&[7], &[7]).is_empty());
    assert_eq!(contextmenu::isolated(&[1, 2], &[]), HashSet::from([1, 2]));
    // a component's part file: next to the assembly unless the path is absolute
    assert_eq!(
        contextmenu::part_path("plate.sforge", Some("/work/a/top.sforge")),
        "/work/a/plate.sforge"
    );
    assert_eq!(
        contextmenu::part_path("sub/post.sforge", Some("/work/a/top.sforge")),
        "/work/a/sub/post.sforge"
    );
    assert_eq!(
        contextmenu::part_path("/lib/bolt.sforge", Some("/work/a/top.sforge")),
        "/lib/bolt.sforge"
    );
    assert_eq!(contextmenu::part_path("plate.sforge", None), "plate.sforge");
    assert_eq!(
        contextmenu::part_path("plate.sforge", Some("top.sforge")),
        "plate.sforge"
    );
}

#[test]
fn the_way_the_ring_opens_is_kept_in_the_settings_file() {
    let mut s = sf_gui::settings::Settings::default();
    assert_eq!(s.radial_opening, Opening::Drag, "as before by default");
    for o in Opening::ALL {
        s.load_from(&json!({"radial_opening": o.key()}));
        assert_eq!(s.radial_opening, o);
        assert_eq!(s.to_json()["radial_opening"], json!(o.key()));
    }
    // a word it does not know leaves it as it was
    s.load_from(&json!({"radial_opening": "wink"}));
    assert_eq!(s.radial_opening, Opening::Key);
    let mut shell = Shell::new(vec![]);
    shell.apply_settings(&s);
    assert_eq!(shell.menus.opening, Opening::Key);
    assert_eq!(shell.settings().radial_opening, Opening::Key);
    assert_eq!(Opening::from_key("hold"), Some(Opening::Hold));
    assert_eq!(Opening::from_key(""), None);
}

// ------------------------------------------------------------------ the 3D view, a part

#[test]
fn a_right_click_on_a_face_selects_it_and_lists_the_face_entries() {
    let mut h = boxed();
    let at = top(&h);
    right_click(&mut h, at);
    let sel = h.state().shell.docs[0].selected;
    assert!(
        matches!(sel, Some((_, Some(Element::Face(_))))),
        "the face is selected: {sel:?}"
    );
    assert!(has(&h, "Face menu Sketch on face"));
    assert!(has(&h, "Face menu Edit feature"));
    assert!(!disabled(&h, "Face menu Edit feature"));
    assert!(has(&h, "Face menu Measure"));
    assert!(!has(&h, "Edge menu Fillet"));
    // the menu's own entries for every case are still there
    assert!(has(&h, "Hide selected") && has(&h, "Show all"));
    // only one body: there is nothing to hide around it, and the entry says so
    assert!(disabled(&h, "Face menu Isolate"));
    // which feature made the face: the box
    click_named(&mut h, "Face menu Show feature in tree");
    let (id, name) = the_box(&h);
    settle(&mut h, "the answer", |a| {
        a.shell.docs[0].selected_feature == Some(id)
    });
    assert_eq!(status(&h), format!("The face was made by {name}"));
    assert!(h.state().shell.menus.waiting.is_none());
}

#[test]
fn edit_rename_and_suppress_the_feature_that_made_a_face() {
    let mut h = boxed();
    let (id, name) = the_box(&h);
    // Edit: the box's window opens
    let at = top(&h);
    right_click(&mut h, at);
    click_named(&mut h, "Face menu Edit feature");
    settle(&mut h, "the window", |a| a.shell.dialog.is_some());
    h.key_press(egui::Key::Escape);
    h.run_steps(5);
    if h.state().shell.dialog.is_some() {
        h.state_mut().shell.dialog = None;
        h.run_steps(3);
    }
    // Rename: the tree's name field opens on it
    let at = top(&h);
    right_click(&mut h, at);
    click_named(&mut h, "Face menu Rename feature");
    settle(&mut h, "the name field", |a| a.shell.rename.is_some());
    assert_eq!(h.state().shell.rename, Some((id, name.clone())));
    h.state_mut().shell.rename = None;
    h.run_steps(3);
    // Suppress: the session suppresses the box, and the part has no body left
    let at = top(&h);
    right_click(&mut h, at);
    click_named(&mut h, "Face menu Suppress feature");
    settle(&mut h, "the box suppressed", |a| {
        a.shell.docs[0]
            .features
            .iter()
            .any(|f| f.id == id && f.suppressed)
    });
    let info = call(&h, "part.info", json!({}));
    let feats = info["result"]["features"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let f = feats.iter().find(|f| f["id"] == json!(id));
    if let Some(f) = f {
        assert_eq!(f["suppressed"], json!(true), "{f}");
    }
}

#[test]
fn a_right_click_on_an_edge_lists_the_edge_entries_and_select_chain_works() {
    let mut h = boxed();
    let at = edge(&h);
    right_click(&mut h, at);
    let sel = h.state().shell.docs[0].selected;
    assert!(matches!(sel, Some((_, Some(Element::Edge(_))))), "{sel:?}");
    for w in ["Fillet", "Chamfer", "Select chain", "Measure", "Isolate"] {
        assert!(has(&h, &format!("Edge menu {w}")), "{w}");
    }
    assert!(!has(&h, "Edge menu Edit feature"));
    click_named(&mut h, "Edge menu Select chain");
    // a box's edges meet at sharp corners: the chain is the edge itself
    assert_eq!(h.state().shell.docs[0].selected_set().len(), 1);
    assert!(status(&h).starts_with("Selected"), "{}", status(&h));
    // Fillet opens its window with the edge
    let at = edge(&h);
    right_click(&mut h, at);
    click_named(&mut h, "Edge menu Fillet");
    settle(&mut h, "the fillet window", |a| a.shell.dialog.is_some());
}

#[test]
fn a_right_click_on_nothing_lists_the_entries_for_empty_space() {
    let mut h = boxed();
    // something selected first: a click on nothing keeps it for the menu
    let at = nothing(&h);
    right_click(&mut h, at);
    assert!(has(&h, "Nothing selected"));
    assert!(has(&h, "Empty space menu Create sketch"));
    assert!(has(&h, "Empty space menu Repeat last"));
    assert!(!has(&h, "Face menu Extrude"));
}

// ------------------------------------------------------------------ the radial menu: opening

fn quick<'a>(h: &'a Harness<'static, App>) -> Option<&'a quickmenu::Quick> {
    h.state().shell.quick.as_ref()
}

/// The direction of sector `k`, 70 points long (up, then clockwise, 45 degrees each).
fn stroke(k: usize) -> Vec2 {
    let a = (k as f32 * 45.0).to_radians();
    vec2(a.sin(), -a.cos()) * 70.0
}

fn sector_of(ctx: Context, label: &str) -> usize {
    quickmenu::row(ctx)
        .iter()
        .position(|s| s.is_some_and(|s| s.label == label))
        .unwrap()
}

#[test]
fn holding_the_right_button_still_on_nothing_opens_the_ring_when_the_setting_says_so() {
    let mut h = boxed();
    let at = nothing(&h);
    // as before: holding still on nothing opens no ring
    h.hover_at(at);
    h.step();
    button(&mut h, egui::PointerButton::Secondary, at, true);
    h.run_steps(25);
    assert!(quick(&h).is_none(), "no ring with the setting as it was");
    button(&mut h, egui::PointerButton::Secondary, at, false);
    h.run_steps(5);
    if has(&h, "Hide selected") {
        h.key_press(egui::Key::Escape);
        h.run_steps(3);
    }
    // the setting, chosen with the mouse in Settings
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    click_named(&mut h, "Open the radial menu with");
    click_named(&mut h, Opening::Hold.label());
    assert_eq!(h.state().shell.menus.opening, Opening::Hold);
    assert_eq!(h.state().shell.settings().radial_opening, Opening::Hold);
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    // hold still: after egui's click time (0.8 s) the ring for empty space is up at once
    let at = nothing(&h);
    h.hover_at(at);
    h.step();
    button(&mut h, egui::PointerButton::Secondary, at, true);
    h.run_steps(8);
    assert!(quick(&h).is_none(), "not before the click time is over");
    h.run_steps(15);
    let q = quick(&h).expect("the ring is up");
    assert_eq!(q.ctx, Context::Empty);
    assert!(q.shown);
    assert!(has(&h, "Quick menu: Empty space"));
    // move towards Settings and let go: Settings opens
    let to = at + stroke(sector_of(Context::Empty, "Settings"));
    for k in 1..=5 {
        h.hover_at(at + (to - at) * (k as f32 / 5.0));
        h.step();
    }
    button(&mut h, egui::PointerButton::Secondary, to, false);
    h.run_steps(4);
    assert!(quick(&h).is_none());
    assert!(h.state().shell.settings_open, "Settings ran");
    // a quick right drag on nothing still turns the view
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    let before = h.state().shell.docs[0].camera;
    let at = nothing(&h);
    h.hover_at(at);
    h.step();
    button(&mut h, egui::PointerButton::Secondary, at, true);
    for k in 1..=5 {
        h.hover_at(at + vec2(16.0 * k as f32, 2.0 * k as f32));
        h.step();
    }
    assert!(quick(&h).is_none());
    let during = h.state().shell.docs[0].camera;
    assert!(
        (0..3).any(|i| (during.towards[i] - before.towards[i]).abs() > 1e-6),
        "the view turned"
    );
    button(
        &mut h,
        egui::PointerButton::Secondary,
        at + vec2(80.0, 10.0),
        false,
    );
    h.run_steps(3);
}

#[test]
fn holding_space_over_a_face_opens_the_ring_and_letting_go_runs_the_sector() {
    let mut h = boxed();
    let at = top(&h);
    h.hover_at(at);
    h.run_steps(2);
    // with the setting as it was, Space does nothing
    h.event(egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    assert!(quick(&h).is_none());
    h.event(egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    h.state_mut().shell.menus.opening = Opening::Key;
    h.event(egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(2);
    let q = quick(&h).expect("the ring is up");
    assert_eq!(q.ctx, Context::Face);
    assert!(q.shown, "at once");
    assert!(has(&h, "Quick menu: Face"));
    // move to Extrude, keep the key down (it repeats), let go
    let to = at + stroke(sector_of(Context::Face, "Extrude"));
    for k in 1..=5 {
        h.hover_at(at + (to - at) * (k as f32 / 5.0));
        h.event(egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: Modifiers::NONE,
        });
        h.step();
    }
    assert!(quick(&h).is_some(), "still up while the key is held");
    h.event(egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(3);
    assert!(quick(&h).is_none());
    settle(&mut h, "the Extrude window", |a| a.shell.dialog.is_some());
    // Esc while the key is held: nothing runs
    h.state_mut().shell.dialog = None;
    h.run_steps(3);
    let at = top(&h);
    h.hover_at(at);
    h.step();
    h.event(egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.step();
    assert!(quick(&h).is_some());
    h.hover_at(at + stroke(sector_of(Context::Face, "Extrude")));
    h.step();
    h.key_press(egui::Key::Escape);
    h.step();
    h.event(egui::Event::Key {
        key: egui::Key::Space,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(4);
    assert!(quick(&h).is_none());
    assert!(h.state().shell.dialog.is_none(), "cancelled");
}

// ------------------------------------------------------------------ an assembly

fn assembly() -> Harness<'static, App> {
    let mut h = window();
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
    // the post stands on the plate, away from its middle
    for (f, p) in [("plate.sforge", [0, 0, 0]), ("post.sforge", [60, 40, 6])] {
        call(&h, "assembly.place", json!({"path": f, "position": p}));
    }
    settle(&mut h, "two components", |a| {
        let d = &a.shell.docs[a.shell.active];
        d.assembly.as_ref().is_some_and(|i| i.components.len() == 2) && d.bodies.len() == 2
    });
    fit(&mut h);
    h
}

fn component(h: &Harness<'static, App>, name: &str) -> sf_bridge::Component {
    let d = &h.state().shell.docs[active(h)];
    d.assembly
        .as_ref()
        .unwrap()
        .components
        .iter()
        .find(|c| c.name.starts_with(name))
        .unwrap()
        .clone()
}

fn body_named(h: &Harness<'static, App>, name: &str) -> u32 {
    let d = &h.state().shell.docs[active(h)];
    d.bodies
        .iter()
        .find(|b| b.name.starts_with(name))
        .unwrap()
        .id
}

#[test]
fn in_an_assembly_the_menu_is_the_components_and_isolate_suppress_remove_work() {
    let mut h = assembly();
    let a = active(&h);
    let plate = body_named(&h, "plate");
    let post = body_named(&h, "post");
    // the plate in the middle of its top, away from the post
    let at = on_screen(&h, [20.0, 20.0, 6.0]);
    right_click(&mut h, at);
    assert_eq!(h.state().shell.docs[a].selected.map(|s| s.0), Some(plate));
    for w in [
        "Isolate",
        "Ground",
        "Suppress",
        "Open part",
        "Remove component",
    ] {
        assert!(has(&h, &format!("Component menu {w}")), "{w}");
    }
    assert!(!has(&h, "Face menu Edit feature"));
    // Isolate: every body but the plate is hidden (worked out by hand: the post)
    click_named(&mut h, "Component menu Isolate");
    assert_eq!(h.state().shell.docs[a].hidden, HashSet::from([post]));
    // given again: everything is seen
    let at = on_screen(&h, [20.0, 20.0, 6.0]);
    right_click(&mut h, at);
    click_named(&mut h, "Component menu Isolate");
    assert!(h.state().shell.docs[a].hidden.is_empty());
    // Suppress the post through its menu: the session says it is suppressed
    let at = on_screen(&h, [63.0, 43.0, 40.0]);
    right_click(&mut h, at);
    assert_eq!(h.state().shell.docs[a].selected.map(|s| s.0), Some(post));
    click_named(&mut h, "Component menu Suppress");
    settle(&mut h, "the post suppressed", |s| {
        s.shell.docs[s.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| {
                i.components
                    .iter()
                    .any(|c| c.name.starts_with("post") && c.suppressed)
            })
    });
    // Remove the plate: one component is left
    let at = on_screen(&h, [20.0, 20.0, 6.0]);
    right_click(&mut h, at);
    click_named(&mut h, "Component menu Remove component");
    settle(&mut h, "the plate removed", |s| {
        s.shell.docs[s.shell.active]
            .assembly
            .as_ref()
            .is_some_and(|i| i.components.len() == 1)
    });
    assert!(component(&h, "post").suppressed);
}

#[test]
fn the_model_tree_row_of_a_component_has_the_component_entries() {
    let mut h = assembly();
    let a = active(&h);
    let post = body_named(&h, "post");
    // the row of the post in the assembly's panel (its name, with no marks yet)
    let label = component(&h, "post").name;
    // nothing selected yet
    h.state_mut().shell.docs[a].select(None);
    h.run_steps(2);
    let row = |h: &Harness<'static, App>| {
        h.get_all_by_label(&label)
            .find(|n| {
                n.accesskit_node().role() == egui::accesskit::Role::Button
                    || n.accesskit_node().role() == egui::accesskit::Role::ListItem
                    || n.accesskit_node().is_selected().is_some()
            })
            .expect("the post's row")
            .rect()
            .center()
    };
    let at = row(&h);
    right_click(&mut h, at);
    assert!(has(&h, "Component menu Isolate"));
    assert!(has(&h, "Component menu Open part"));
    assert!(has(&h, "Component menu Remove component"));
    click_named(&mut h, "Component menu Isolate");
    // the row was picked, then isolated: the plate is hidden (by hand: every body but the post)
    assert_eq!(h.state().shell.docs[a].selected.map(|s| s.0), Some(post));
    let plate = body_named(&h, "plate");
    assert_eq!(h.state().shell.docs[a].hidden, HashSet::from([plate]));
    // Open part opens the post's file in a tab of its own
    let tabs = h.state().shell.docs.len();
    let at = row(&h);
    right_click(&mut h, at);
    click_named(&mut h, "Component menu Open part");
    settle(&mut h, "the post opened", |s| {
        s.shell.docs.len() > tabs
            && s.shell
                .docs
                .iter()
                .any(|d| d.kind == Kind::Part && d.title.starts_with("post"))
    });
}

#[test]
fn a_right_drag_on_a_component_brings_up_the_component_ring_and_isolate_runs() {
    let mut h = assembly();
    let a = active(&h);
    let post = body_named(&h, "post");
    let plate = body_named(&h, "plate");
    let from = on_screen(&h, [63.0, 43.0, 40.0]);
    let to = from + stroke(sector_of(Context::Component, "Isolate"));
    h.hover_at(from);
    h.step();
    h.step();
    button(&mut h, egui::PointerButton::Secondary, from, true);
    h.step();
    for k in 1..=5 {
        h.hover_at(from + (to - from) * (k as f32 / 5.0));
        h.step();
    }
    h.run_steps(4);
    let q = quick(&h).expect("the ring is up");
    assert_eq!(q.ctx, Context::Component);
    assert!(has(&h, "Quick menu: Component"));
    button(&mut h, egui::PointerButton::Secondary, to, false);
    h.run_steps(4);
    assert!(quick(&h).is_none());
    assert_eq!(h.state().shell.docs[a].selected.map(|s| s.0), Some(post));
    assert_eq!(h.state().shell.docs[a].hidden, HashSet::from([plate]));
}

#[test]
fn on_the_print_tab_the_menu_of_a_face_has_no_entry_that_makes_geometry() {
    // which entries make geometry: the table by hand
    let makes: Vec<&str> = contextmenu::groups(Context::Face)
        .iter()
        .flat_map(|g| g.iter())
        .filter(|e| contextmenu::makes_geometry(e.act))
        .map(|e| e.label)
        .collect();
    for w in [
        "Sketch on face",
        "Extrude",
        "Fillet",
        "Hole",
        "Shell",
        "Draft",
    ] {
        assert!(makes.contains(&w), "{w}");
    }
    assert!(!makes.contains(&"Measure") && !makes.contains(&"Isolate"));
    let mut h = boxed();
    h.state_mut().shell.show_print = true;
    h.run_steps(3);
    h.get_by_label("Print").click();
    h.run_steps(3);
    assert!(h.state().shell.on_print_tab());
    // the right-hand panel the Print tab opens (printright.rs) narrows the view: it is put away
    // for this click test, as in print_no_cad.rs
    h.state_mut().shell.want_panel = Some(sf_gui::shell::Tab::Properties);
    h.run_steps(5);
    settle(&mut h, "the plate", |a| a.shell.docs[0].on_plate());
    h.state_mut().shell.print_show_on_plate(false);
    h.run_steps(5);
    // a point of the box's top clear of the Print tab's floating bars
    let floating: Vec<egui::Rect> = [
        h.state().shell.print.tools.bar,
        h.ctx
            .memory(|m| m.area_rect(egui::Id::new(sf_gui::printplates::STRIP))),
    ]
    .into_iter()
    .flatten()
    .map(|r| r.expand(6.0))
    .collect();
    let at = (1..8)
        .flat_map(|i| (1..6).map(move |j| [f64::from(i) * 5.0, f64::from(j) * 5.0, 20.0]))
        .map(|q| on_screen(&h, q))
        .find(|p| floating.iter().all(|b| !b.contains(*p)))
        .expect("a point of the top clear of the bars");
    right_click(&mut h, at);
    assert!(has(&h, "Face menu Measure"), "the menu is open");
    for w in makes {
        assert!(!has(&h, &format!("Face menu {w}")), "{w} is in the menu");
    }
}
