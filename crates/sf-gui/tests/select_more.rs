#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Box selection and Select other in the 3D view, with the mouse: the Box select switch, a drag
//! from left to right (a window: only what lies wholly inside) and from right to left (a
//! crossing: also what the sides cut), Ctrl and a drag adding to the selection, a plain drag still
//! turning the view; the view's menu entry Select other listing what lies under the pointer front
//! to back, a row lit when pointed at and selected when clicked. The selection filter decides
//! between faces, edges and bodies. What is expected is worked out from the box's own corners.

mod dialog_reach;
use dialog_reach::reach;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind, Sel};
use sf_gui::live::Live;
use sf_gui::selection::{self, Filter};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;
use sf_viewport::Element;
use sf_viewport::select::Grain;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-selmore-{}-{n}", std::process::id()));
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
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

fn fit(h: &mut Harness<'static, App>) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Fit")
        .next()
        .unwrap()
        .click();
    h.run_steps(30);
}

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    reach(h, Some(egui::accesskit::Role::ComboBox), list);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

/// A part with a box 40 x 30 x 20 standing on the origin, fitted in the view.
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

fn set(h: &Harness<'static, App>) -> Vec<Sel> {
    h.state().shell.docs[0].selected_set()
}

/// Where a point of the model is on the screen, in the 3D view as it is now.
fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> egui::Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
    let (x, y, _) = cam
        .project(p, f64::from(rect.width()), f64::from(rect.height()))
        .expect("in front of the camera");
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

/// The rectangle round the box's eight corners on the screen.
fn box_on_screen(h: &Harness<'static, App>) -> egui::Rect {
    let mut r = egui::Rect::NOTHING;
    for x in [0.0, 40.0] {
        for y in [0.0, 30.0] {
            for z in [0.0, 20.0] {
                r.extend_with(on_screen(h, [x, y, z]));
            }
        }
    }
    r
}

/// A left drag with the mouse from `from` to `to`, with these keys held.
fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2, keys: egui::Modifiers) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::ModifiersChanged(keys));
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: keys,
    });
    h.step();
    let steps = 8;
    for k in 1..=steps {
        h.event(egui::Event::PointerMoved(
            from + (to - from) * (k as f32 / steps as f32),
        ));
        h.step();
    }
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: keys,
    });
    h.step();
    h.event(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
    h.run_steps(3);
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.step();
    h.run_steps(3);
}

fn right_click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
}

/// The Box select switch, in the selection filter's list.
fn box_switch(h: &mut Harness<'static, App>) {
    choose(h, "Selection filter", "Box select");
}

fn is_face(s: &Sel) -> bool {
    matches!(s.1, Some(Element::Face(_)))
}

fn is_edge(s: &Sel) -> bool {
    matches!(s.1, Some(Element::Edge(_)))
}

/// The corners of a face's mesh.
fn face_points(h: &Harness<'static, App>, s: Sel) -> Vec<[f64; 3]> {
    match s {
        (b, Some(Element::Face(k))) => h.state().shell.docs[0].body(b).unwrap().faces[k as usize]
            .as_ref()
            .unwrap()
            .positions
            .chunks(3)
            .map(|p| [p[0], p[1], p[2]])
            .collect(),
        _ => panic!("not a face: {s:?}"),
    }
}

#[test]
fn a_window_drawn_round_the_box_takes_all_of_it_and_a_plain_drag_still_turns_the_view() {
    let mut h = boxed();
    let r = box_on_screen(&h).expand(12.0);
    // with the switch off a drag turns the view and selects nothing
    let cam0 = h.state().shell.docs[0].camera;
    drag(
        &mut h,
        r.left_top(),
        r.right_bottom(),
        egui::Modifiers::NONE,
    );
    assert_ne!(h.state().shell.docs[0].camera, cam0, "the view turned");
    assert!(set(&h).is_empty(), "{:?}", set(&h));
    fit(&mut h);
    let r = box_on_screen(&h).expand(12.0);

    box_switch(&mut h);
    assert!(h.state().shell.select_more.box_mode);
    let cam = h.state().shell.docs[0].camera;
    // left to right: a window; Anything in a part takes faces: all six
    drag(
        &mut h,
        r.left_top(),
        r.right_bottom(),
        egui::Modifiers::NONE,
    );
    assert_eq!(h.state().shell.docs[0].camera, cam, "the view did not turn");
    let s = set(&h);
    assert_eq!(s.len(), 6, "{s:?}");
    assert!(s.iter().all(is_face));
    assert_eq!(h.state().shell.status, "Window selected 6 faces");
    // edges: all twelve
    choose(&mut h, "Selection filter", "Edges");
    drag(
        &mut h,
        r.left_top(),
        r.right_bottom(),
        egui::Modifiers::NONE,
    );
    let s = set(&h);
    assert_eq!(s.len(), 12, "{s:?}");
    assert!(s.iter().all(is_edge));
    // bodies and components: the one body
    let body = h.state().shell.docs[0].bodies[0].id;
    for f in ["Bodies", "Components"] {
        choose(&mut h, "Selection filter", f);
        drag(
            &mut h,
            r.right_bottom(),
            r.left_top(),
            egui::Modifiers::NONE,
        );
        assert_eq!(set(&h), vec![(body, None)], "{f}");
    }
    // a window that holds only the left half of the box takes nothing whole
    choose(&mut h, "Selection filter", "Bodies");
    let half = egui::Rect::from_min_max(r.min, egui::pos2(r.center().x, r.max.y));
    drag(
        &mut h,
        half.left_top(),
        half.right_bottom(),
        egui::Modifiers::NONE,
    );
    assert!(set(&h).is_empty(), "{:?}", set(&h));
    assert_eq!(h.state().shell.status, "Window: nothing inside");
    // the switch off again: a drag turns the view
    box_switch(&mut h);
    let cam = h.state().shell.docs[0].camera;
    drag(
        &mut h,
        half.left_top(),
        half.right_bottom(),
        egui::Modifiers::NONE,
    );
    assert_ne!(h.state().shell.docs[0].camera, cam);
}

#[test]
fn a_crossing_takes_the_edge_its_sides_cut_and_a_window_round_part_of_it_does_not() {
    let mut h = boxed();
    choose(&mut h, "Selection filter", "Edges");
    box_switch(&mut h);
    // a small square on the middle of the front top edge (y = 0, z = 20, x from 0 to 40)
    let mid = on_screen(&h, [20.0, 0.0, 20.0]);
    let small = egui::Rect::from_center_size(mid, egui::vec2(14.0, 14.0));
    // left to right: a window; the edge runs out of it at both sides
    drag(
        &mut h,
        small.left_top(),
        small.right_bottom(),
        egui::Modifiers::NONE,
    );
    assert!(set(&h).is_empty(), "{:?}", set(&h));
    // right to left: a crossing; it cuts that edge and no other
    drag(
        &mut h,
        small.right_bottom(),
        small.left_top(),
        egui::Modifiers::NONE,
    );
    let s = set(&h);
    assert_eq!(s.len(), 1, "{s:?}");
    let (b, Some(Element::Edge(k))) = s[0] else {
        panic!("{s:?}")
    };
    let pts = h.state().shell.docs[0].body(b).unwrap().edges[k as usize].clone();
    assert!(
        pts.iter()
            .all(|p| p[1].abs() < 1e-9 && (p[2] - 20.0).abs() < 1e-9),
        "the front top edge: {pts:?}"
    );
    assert_eq!(h.state().shell.status, "Crossing selected 1 edge");
}

#[test]
fn ctrl_and_a_drag_adds_a_box_to_the_selection_without_the_switch() {
    let mut h = boxed();
    // a face first, with a click in the middle of the top
    let top = on_screen(&h, [20.0, 15.0, 20.0]);
    click(&mut h, top);
    let first = set(&h);
    assert_eq!(first.len(), 1);
    assert!(is_face(&first[0]));
    choose(&mut h, "Selection filter", "Edges");
    assert!(!h.state().shell.select_more.box_mode);
    let r = box_on_screen(&h).expand(12.0);
    let cam = h.state().shell.docs[0].camera;
    drag(
        &mut h,
        r.left_top(),
        r.right_bottom(),
        egui::Modifiers::CTRL,
    );
    assert_eq!(
        h.state().shell.docs[0].camera,
        cam,
        "Ctrl and a drag does not turn the view"
    );
    let s = set(&h);
    assert_eq!(s.len(), 13, "the face and the twelve edges: {s:?}");
    assert_eq!(s[0], first[0]);
    assert_eq!(s.iter().filter(|s| is_edge(s)).count(), 12);
}

#[test]
fn select_other_lists_what_is_under_the_pointer_and_picks_the_one_behind() {
    let mut h = boxed();
    // the middle of the top face: the line of sight goes in through the top and out through one
    // of the faces turned away from the view (it looks from +x, -y and above): the back (y = 30),
    // the left (x = 0) or the bottom (z = 0)
    let at = on_screen(&h, [20.0, 15.0, 20.0]);
    right_click(&mut h, at);
    reach(&mut h, Some(egui::accesskit::Role::Button), "Select other");
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Select other")
        .click();
    h.run_steps(3);
    let other = h
        .state()
        .shell
        .select_more
        .other
        .clone()
        .expect("the list is open");
    assert_eq!(other.items.len(), 2, "{:?}", other.items);
    let (front, back) = (other.items[0], other.items[1]);
    assert!(
        face_points(&h, front)
            .iter()
            .all(|p| (p[2] - 20.0).abs() < 1e-9)
    );
    let far = face_points(&h, back);
    assert!(
        [(0, 0.0), (1, 30.0), (2, 0.0)]
            .iter()
            .any(|&(k, v)| far.iter().all(|p| (p[k] - v).abs() < 1e-9)),
        "a face turned away: {far:?}"
    );
    let row =
        |h: &Harness<'static, App>, s: Sel| sf_gui::selectmore::name_of(&h.state().shell, 0, s);
    // pointing at the second row lights the hidden face in the view
    let name = row(&h, back);
    let centre = h.get_by_label(&name).rect().center();
    h.hover_at(centre);
    h.run_steps(3);
    assert_eq!(h.state().shell.docs[0].hovered, Some(back));
    // a click on it selects the hidden face, which a click in the view cannot reach
    h.get_by_label(&name).click();
    h.run_steps(3);
    assert_eq!(set(&h), vec![back]);
    assert!(
        h.state().shell.select_more.other.is_none(),
        "the list closed"
    );
    // under Edges, the middle of a face has no edge near it: nothing to list
    choose(&mut h, "Selection filter", "Edges");
    right_click(&mut h, at);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Select other")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.select_more.other.is_none());
    assert_eq!(
        h.state().shell.status,
        "Nothing under the pointer to select"
    );
}

#[test]
fn select_other_near_an_edge_puts_the_edge_first_and_close_leaves_the_selection() {
    let mut h = boxed();
    let at = on_screen(&h, [20.0, 0.0, 20.0]);
    right_click(&mut h, at);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Select other")
        .click();
    h.run_steps(3);
    let items = h.state().shell.select_more.other.clone().unwrap().items;
    assert!(is_edge(&items[0]), "{items:?}");
    assert!(items.iter().any(is_face));
    let before = set(&h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Close")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.select_more.other.is_none());
    assert_eq!(set(&h), before);
}

#[test]
fn the_filter_in_an_assembly_names_components_or_picks_inside_them() {
    // the pure rules the view and the list follow
    let face: Sel = (3, Some(Element::Face(1)));
    let edge: Sel = (3, Some(Element::Edge(4)));
    let whole: Sel = (3, None);
    let under = || Some((3, Some(Element::Face(7))));
    // an assembly with no window asking for a side: Anything is the component
    assert_eq!(
        selection::for_document(Filter::Anything, true, Some(face), under),
        Some(whole)
    );
    // Faces and Edges pick inside it
    assert_eq!(
        selection::for_document(Filter::Faces, true, Some(face), under),
        Some(face)
    );
    assert_eq!(
        selection::for_document(Filter::Edges, true, Some(edge), under),
        Some(edge)
    );
    assert_eq!(
        selection::for_document(Filter::Components, true, Some(edge), under),
        Some(whole)
    );
    // a part: Anything is what was picked
    assert_eq!(
        selection::for_document(Filter::Anything, false, Some(edge), under),
        Some(edge)
    );
    assert_eq!(
        selection::for_document(Filter::Components, false, Some(face), under),
        Some(whole)
    );
    // the list: each once, edges left out under Faces, bodies once
    let list = [
        edge,
        face,
        (3, Some(Element::Face(2))),
        (5, Some(Element::Face(0))),
    ];
    assert_eq!(
        selection::others(Filter::Faces, false, &list),
        vec![
            face,
            (3, Some(Element::Face(2))),
            (5, Some(Element::Face(0)))
        ]
    );
    assert_eq!(
        selection::others(Filter::Anything, true, &list),
        vec![whole, (5, None)]
    );
    assert_eq!(selection::others(Filter::Edges, false, &list), vec![edge]);
    // what a box takes
    assert_eq!(Filter::Anything.grain(false), Grain::Faces);
    assert_eq!(Filter::Anything.grain(true), Grain::Bodies);
    assert_eq!(Filter::Components.grain(false), Grain::Bodies);
    assert_eq!(Filter::Edges.grain(true), Grain::Edges);
}
