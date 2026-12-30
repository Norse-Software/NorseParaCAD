#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Slot variants, free colour and the freedom text, done with the mouse (real pointer events)
//! (tester feedback, wave 6, 9 Nov 2026):
//!
//! * Slot is a large button with an arrow; under it are Overall Slot, Centre-Point Slot,
//!   3-Point Arc Slot and Centre-Point Arc Slot, each with a short tip and a long one on a middle
//!   press, and each draws a slot that is held (degrees of freedom counted here by hand);
//! * a slot or an ellipse clicked on the origin has its centre on it (welded);
//! * geometry the constraints still leave loose is painted in the free colour, fully held
//!   geometry in the ink, and the Format button Free Colour switches it off;
//! * the status line says how many degrees of freedom are left and where the loose points are.
//!
//! The expected numbers are worked out here from the shapes, not read from the program.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::App;
use sf_gui::crisp::contrast;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{SketchView, Tool, V2};
use sf_gui::sketchui::{canvas_colours, free_colour};
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sketch-slots-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(2000.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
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

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("the button {label}"))
        .click();
    h.run_steps(3);
}

fn start(h: &mut Harness<'static, App>) {
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    press(h, "Start 2D Sketch");
    h.get_by_label("XY plane (top)").click();
    settle(h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
}

fn view(h: &Harness<'static, App>) -> SketchView {
    h.state()
        .shell
        .sketch
        .as_ref()
        .unwrap()
        .view
        .clone()
        .unwrap()
}

fn idle(h: &mut Harness<'static, App>) {
    settle(h, "the session to be free", |a| {
        a.shell
            .sketch
            .as_ref()
            .is_some_and(|s| !s.busy && !s.dirty && s.queue.is_empty() && s.pending_move.is_none())
    });
    h.run_steps(3);
}

fn screen(h: &Harness<'static, App>, p: V2) -> egui::Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = h.state().shell.sketch.as_ref().unwrap().cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_at(h: &mut Harness<'static, App>, p: V2) {
    let at = screen(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-4
}

/// Open the Slot menu with a real click on its arrow and choose an entry.
fn from_menu(h: &mut Harness<'static, App>, entry: &str) {
    press(h, "Slot menu");
    press(h, entry);
}

/// The centres and radii of the arcs that are not construction, sorted by centre x then y.
fn caps(v: &SketchView) -> Vec<(V2, f64)> {
    let mut out: Vec<(V2, f64)> = v
        .entities
        .iter()
        .filter(|e| e.kind == "arc" && !e.construction)
        .map(|e| (v.centre(e).unwrap(), e.radius))
        .collect();
    out.sort_by(|a, b| a.0[0].total_cmp(&b.0[0]).then(a.0[1].total_cmp(&b.0[1])));
    out
}

// ------------------------------------------------------------------------------- the menu

#[test]
fn slot_is_a_large_button_with_an_arrow_and_the_other_slots_are_under_it() {
    let mut h = window();
    start(&mut h);
    let groups = sf_gui::ribbon::groups("Sketch");
    let create = groups.iter().find(|g| g.name == "Create").unwrap();
    let slot = create.items.iter().find(|i| i.label == "Slot").unwrap();
    assert!(slot.large, "Slot is a large button");
    assert!(
        create
            .items
            .iter()
            .any(|i| i.label == "Polygon" && !i.large),
        "Polygon stays its own small button"
    );
    for entry in [
        "Overall Slot",
        "Centre-Point Slot",
        "3-Point Arc Slot",
        "Centre-Point Arc Slot",
    ] {
        assert!(
            h.query_by_label(entry).is_none(),
            "{entry} is not on the strip"
        );
    }
    assert_eq!(
        sf_gui::ribbon::drop_down("Slot")
            .iter()
            .map(|e| e.0)
            .collect::<Vec<_>>(),
        [
            "Overall Slot",
            "Centre-Point Slot",
            "3-Point Arc Slot",
            "Centre-Point Arc Slot"
        ]
    );
    // the arrow opens the list; an entry arms its tool and the Slot button is pressed in
    for (entry, tool) in [
        ("Overall Slot", Tool::SlotOverall),
        ("Centre-Point Slot", Tool::SlotCentre),
        ("3-Point Arc Slot", Tool::SlotArcThreePoints),
        ("Centre-Point Arc Slot", Tool::SlotArcCentre),
    ] {
        from_menu(&mut h, entry);
        assert_eq!(
            h.state().shell.sketch.as_ref().unwrap().tool,
            tool,
            "{entry}"
        );
        assert!(h.state().shell.sketch_look("Slot").selected, "{entry}");
        assert!(
            h.query_by_label(entry).is_none(),
            "the list closed after {entry}"
        );
    }
    // and the button itself draws the slot between the centres of its ends
    press(&mut h, "Slot");
    assert_eq!(h.state().shell.sketch.as_ref().unwrap().tool, Tool::Slot);
}

fn centre_of(h: &Harness<'static, App>, label: &str) -> egui::Pos2 {
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .unwrap_or_else(|| panic!("the button {label}"))
        .rect()
        .center()
}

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

/// Hover a button: its short tip shows; a middle press shows the long one.
fn short_then_long(h: &mut Harness<'static, App>, label: &str, key: &str) {
    let (short, long) = tip(key).unwrap_or_else(|| panic!("a tip for {key}"));
    let at = centre_of(h, label);
    h.hover_at(at);
    h.run_steps(4);
    h.get_by_label(short);
    assert!(h.query_by_label(long).is_none(), "{label}: long waits");
    middle(h, at);
    h.run_steps(4);
    h.get_by_label(long);
}

fn close_list(h: &mut Harness<'static, App>) {
    h.key_press(egui::Key::Escape);
    let c = h.get_by_label("Sketch canvas").rect();
    let away = egui::pos2(c.right() - 30.0, c.bottom() - 30.0);
    h.hover_at(away);
    h.step();
    h.drag_at(away);
    h.step();
    h.drop_at(away);
    h.run_steps(3);
}

#[test]
fn the_slot_arrow_its_entries_and_the_free_colour_button_have_short_tips_and_long_ones_on_a_middle_press()
 {
    let mut h = window();
    start(&mut h);
    short_then_long(&mut h, "Slot menu", sf_gui::ribbon::SLOT_DROP_KEY);
    close_list(&mut h);
    for (entry, key) in [
        ("Overall Slot", "sketch:Overall slot"),
        ("Centre-Point Slot", "sketch:Centre-point slot"),
        ("3-Point Arc Slot", "sketch:Three-point arc slot"),
        ("Centre-Point Arc Slot", "sketch:Centre-point arc slot"),
    ] {
        press(&mut h, "Slot menu");
        short_then_long(&mut h, entry, key);
        // the middle press did not choose the tool
        assert_eq!(h.state().shell.sketch.as_ref().unwrap().tool, Tool::Select);
        close_list(&mut h);
        assert!(
            h.query_by_label(entry).is_none(),
            "{entry}: the list closed"
        );
    }
    // the button the arrow belongs to, with its longer text that now mentions the arrow
    short_then_long(&mut h, "Slot", "sketch:Slot");
    assert!(tip("sketch:Slot").unwrap().1.contains("arrow"));
    // Free Colour in the Format group
    short_then_long(&mut h, "Free Colour", "sketch:Free colour");
}

// ------------------------------------------------------------------------ drawing the slots

#[test]
fn the_slot_button_draws_a_held_slot_between_two_centres() {
    let mut h = window();
    start(&mut h);
    press(&mut h, "Slot");
    // centres (0, 0) (the origin: welded) and (30, 0); the click at (0, 5) says 10 across
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [30.0, 0.0]);
    click_at(&mut h, [0.0, 5.0]);
    idle(&mut h);
    let v = view(&h);
    let arcs = caps(&v);
    assert_eq!(arcs.len(), 2, "{arcs:?}");
    assert!(near(arcs[0].0[0], 0.0) && near(arcs[0].1, 5.0), "{arcs:?}");
    assert!(near(arcs[1].0[0], 30.0) && near(arcs[1].1, 5.0), "{arcs:?}");
    // 5 (two centres and a width) - 2 (a centre on the origin) = 3
    assert_eq!(v.dof, 3, "{:?}", v.constraints);
    // four tangents and one equal, held by the program
    let kinds = |k: &str| v.constraints.iter().filter(|c| c.kind == k).count();
    assert_eq!((kinds("tangent"), kinds("equal")), (4, 1));
}

#[test]
fn an_overall_slot_is_given_by_its_two_tips_and_has_five_freedoms() {
    let mut h = window();
    start(&mut h);
    from_menu(&mut h, "Overall Slot");
    // tips at (10, 10) and (50, 10); the click at (30, 16) says 12 across: the centres are 6 in
    click_at(&mut h, [10.0, 10.0]);
    click_at(&mut h, [50.0, 10.0]);
    click_at(&mut h, [30.0, 16.0]);
    idle(&mut h);
    let v = view(&h);
    let arcs = caps(&v);
    assert_eq!(arcs.len(), 2, "{arcs:?}");
    assert!(
        near(arcs[0].0[0], 16.0) && near(arcs[0].0[1], 10.0),
        "{arcs:?}"
    );
    assert!(
        near(arcs[1].0[0], 44.0) && near(arcs[1].0[1], 10.0),
        "{arcs:?}"
    );
    assert!(near(arcs[0].1, 6.0) && near(arcs[1].1, 6.0));
    // (14 unknowns + 4 for the tips) - 9 - 4 = 5
    assert_eq!(v.dof, 5);
    // the construction line runs tip to tip: 40 long
    let axis = v
        .entities
        .iter()
        .find(|e| e.kind == "line" && e.construction)
        .unwrap();
    let (a, b) = v.line_ends(axis).unwrap();
    assert!(near((b[0] - a[0]).hypot(b[1] - a[1]), 40.0));
}

#[test]
fn a_centre_point_slot_is_centred_on_its_first_click() {
    let mut h = window();
    start(&mut h);
    from_menu(&mut h, "Centre-Point Slot");
    // the middle on the origin, one end centre at (15, 0), 8 across (click at (0, 4))
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [15.0, 0.0]);
    click_at(&mut h, [0.0, 4.0]);
    idle(&mut h);
    let v = view(&h);
    let arcs = caps(&v);
    assert!(
        near(arcs[0].0[0], -15.0) && near(arcs[1].0[0], 15.0),
        "{arcs:?}"
    );
    assert!(near(arcs[0].1, 4.0));
    // 5 - 2 (the middle is the origin) = 3
    assert_eq!(v.dof, 3);
}

#[test]
fn the_bent_slots_follow_their_places_and_have_their_freedoms_less_a_welded_centre() {
    for tool in ["3-Point Arc Slot", "Centre-Point Arc Slot"] {
        let mut h = window();
        start(&mut h);
        from_menu(&mut h, tool);
        let d = 20.0 * 0.5f64.sqrt();
        if tool == "3-Point Arc Slot" {
            // start (20, 0), end (0, 20), a place on the way (d, d) of the circle about the
            // origin; the click at (24, 0) is 4 outside the middle line: 8 across
            click_at(&mut h, [20.0, 0.0]);
            click_at(&mut h, [0.0, 20.0]);
            click_at(&mut h, [d, d]);
            click_at(&mut h, [24.0, 0.0]);
        } else {
            // the centre (the origin), the start (20, 0), the end direction (0, 20)
            click_at(&mut h, [0.0, 0.0]);
            click_at(&mut h, [20.0, 0.0]);
            click_at(&mut h, [0.0, 20.0]);
            click_at(&mut h, [24.0, 0.0]);
        }
        idle(&mut h);
        let v = view(&h);
        let arcs = caps(&v);
        // two rails (radius 24 and 16 about the origin) and two round ends of radius 4
        let mut radii: Vec<f64> = arcs.iter().map(|a| a.1).collect();
        radii.sort_by(f64::total_cmp);
        assert_eq!(radii.len(), 4, "{tool}: {arcs:?}");
        for (got, want) in radii.iter().zip([4.0, 4.0, 16.0, 24.0]) {
            assert!(near(*got, want), "{tool}: {radii:?}");
        }
        // 6, less 2 because the centre of the circle is the origin in both (the three places
        // make a circle about it, and a centre drawn on a point is welded to it)
        assert_eq!(v.dof, 4, "{tool}");
    }
}

#[test]
fn an_ellipse_clicked_on_the_origin_has_its_centre_there() {
    let mut h = window();
    start(&mut h);
    from_menu_circle(&mut h, "Ellipse");
    // centre on the origin, the end of the major axis at (20, 0), the minor radius 10
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [20.0, 0.0]);
    click_at(&mut h, [20.0, 10.0]);
    idle(&mut h);
    // centre (2) + end of the axis (2) + minor radius (1) - 2 for a centre that is the origin
    assert_eq!(view(&h).dof, 3);
}

fn from_menu_circle(h: &mut Harness<'static, App>, entry: &str) {
    press(h, "Circle menu");
    press(h, entry);
}

// ------------------------------------------------------------------------ the free colour

/// How many line paths are drawn in this colour on the sketch canvas. (Only on the canvas: since
/// wave 1 (agent 1.3) the Infer constraints check box sits over it, and its tick is a path in the
/// text colour, which is the ink.)
fn paths_in(h: &Harness<'static, App>, colour: egui::Color32) -> usize {
    fn count(s: &egui::epaint::Shape, colour: egui::Color32, n: &mut usize) {
        match s {
            egui::epaint::Shape::Vec(v) => v.iter().for_each(|s| count(s, colour, n)),
            egui::epaint::Shape::Path(p) => {
                if let egui::epaint::ColorMode::Solid(c) = p.stroke.color
                    && c == colour
                {
                    *n += 1;
                }
            }
            _ => {}
        }
    }
    let canvas = h.get_by_label("Sketch canvas").rect().expand(1.0);
    let mut n = 0;
    for c in &h.output().shapes {
        if canvas.contains_rect(c.clip_rect) {
            count(&c.shape, colour, &mut n);
        }
    }
    n
}

#[test]
fn loose_geometry_is_painted_in_the_free_colour_and_held_geometry_in_the_ink() {
    let mut h = window();
    start(&mut h);
    let dark = h.state().shell.dark;
    let (_, ink) = canvas_colours(dark);
    let free = free_colour(dark);
    press(&mut h, "Slot");
    click_at(&mut h, [10.0, 10.0]);
    click_at(&mut h, [40.0, 10.0]);
    click_at(&mut h, [25.0, 15.0]);
    idle(&mut h);
    h.run_steps(2);
    // a free slot: its four curves are loose, and so is its construction line (drawn dashed, in
    // its own colour); nothing is drawn in the ink but the grid and the axes (their own colours)
    let v = view(&h);
    assert_eq!(v.dof, 5);
    let drawn = v.entities.iter().filter(|e| !e.construction).count();
    assert_eq!(drawn, 4);
    assert!(
        v.entities
            .iter()
            .filter(|e| !e.construction)
            .all(|e| v.entity_free(e))
    );
    // the arcs are cut into several paths each; at least one path per curve
    assert!(paths_in(&h, free) >= 4, "{}", paths_in(&h, free));
    assert_eq!(paths_in(&h, ink), 0);
    // Free Colour off: one colour for all
    press(&mut h, "Free Colour");
    h.run_steps(2);
    assert_eq!(paths_in(&h, free), 0);
    assert!(paths_in(&h, ink) >= 4);
    assert_eq!(
        h.state().shell.status,
        "All geometry has one colour",
        "the button says what it did"
    );
    press(&mut h, "Free Colour");
    h.run_steps(2);
    assert!(paths_in(&h, free) >= 4);
}

#[test]
fn geometry_that_is_fully_held_turns_to_the_ink() {
    let mut h = window();
    start(&mut h);
    let dark = h.state().shell.dark;
    let (_, ink) = canvas_colours(dark);
    let free = free_colour(dark);
    // a centre-point slot on the origin: 3 freedoms (the end centre's place and the width)
    from_menu(&mut h, "Centre-Point Slot");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [15.0, 0.0]);
    click_at(&mut h, [0.0, 4.0]);
    idle(&mut h);
    let v = view(&h);
    assert_eq!(v.dof, 3);
    let axis = v
        .entities
        .iter()
        .find(|e| e.kind == "line" && e.construction)
        .unwrap();
    let cap = v
        .entities
        .iter()
        .find(|e| e.kind == "arc" && !e.construction)
        .unwrap()
        .id;
    let (a, b) = (axis.points[0], axis.points[1]);
    let e = h.state_mut().shell.sketch.as_mut().unwrap();
    // level (-1), 30 between the end centres (-1), 8 across (-1)
    e.send(
        "sketch.constrain",
        json!({"kind": "horizontal", "entities": [axis.id]}),
    );
    e.send(
        "sketch.constrain",
        json!({"kind": "distance", "points": [a, b], "value": 30.0}),
    );
    e.send(
        "sketch.constrain",
        json!({"kind": "diameter", "entities": [cap], "value": 8.0}),
    );
    h.run_steps(3);
    idle(&mut h);
    h.run_steps(2);
    let v = view(&h);
    assert_eq!(v.dof, 0, "{:?}", v.constraints);
    assert!(v.fully);
    assert!(v.entities.iter().all(|e| !v.entity_free(e)));
    assert_eq!(paths_in(&h, free), 0, "nothing is loose any more");
    assert!(paths_in(&h, ink) >= 4);
    assert_eq!(h.state().shell.status, "Sketch: fully constrained");
}

#[test]
fn the_free_colour_is_clearly_visible_on_both_canvases_and_not_the_colour_of_anything_else() {
    for dark in [false, true] {
        let (bg, ink) = canvas_colours(dark);
        let free = free_colour(dark);
        // a line of 1.8 px is a graphic: 3:1 would do; text-like 4.5:1 is asked for
        assert!(
            contrast(free, bg) >= 4.5,
            "dark {dark}: {}",
            contrast(free, bg)
        );
        // other from the ink, the hover and shape-in-progress blue, the selection amber and the
        // construction grey: by at least 80 in the sum of the channel differences
        for (name, other) in [
            ("ink", ink),
            ("accent", egui::Color32::from_rgb(60, 140, 240)),
            ("selection", egui::Color32::from_rgb(255, 170, 40)),
            ("construction", egui::Color32::from_rgb(120, 130, 150)),
        ] {
            let d = i32::from(free.r().abs_diff(other.r()))
                + i32::from(free.g().abs_diff(other.g()))
                + i32::from(free.b().abs_diff(other.b()));
            assert!(d >= 80, "dark {dark}: too near the {name}: {d}");
        }
    }
}

// ------------------------------------------------------------------------ the status line

#[test]
fn the_status_line_says_the_freedoms_left_and_where_the_loose_points_are() {
    let mut h = window();
    start(&mut h);
    press(&mut h, "Slot");
    click_at(&mut h, [10.0, 10.0]);
    click_at(&mut h, [40.0, 10.0]);
    click_at(&mut h, [25.0, 15.0]);
    idle(&mut h);
    let v = view(&h);
    assert_eq!(v.dof, 5);
    // the places of the loose points as the sketch has them, in the order of their ids
    let places: Vec<String> = v
        .free_points
        .iter()
        .map(|id| {
            let p = v.point(*id).unwrap().at;
            let fmt = |x: f64| {
                let s = format!("{:.3}", (x * 1000.0).round() / 1000.0);
                let s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
                if s == "-0" { "0".to_owned() } else { s }
            };
            format!("({}, {})", fmt(p[0]), fmt(p[1]))
        })
        .collect();
    assert!(
        places.len() > 4,
        "all of the slot's points are loose: {places:?}"
    );
    let want = format!(
        "Sketch: 5 degrees of freedom left; free points: {} and {} more",
        places[..4].join(", "),
        places.len() - 4
    );
    assert_eq!(h.state().shell.status, want);
    // the origin is held and is not in the list
    assert!(
        !v.free_points
            .contains(&v.points.iter().find(|p| p.origin).unwrap().id)
    );
}

#[test]
fn a_message_that_is_not_the_sketchs_own_is_not_overwritten_by_the_freedom_text() {
    use sf_gui::sketchui::status_yields;
    assert!(status_yields("", ""));
    assert!(status_yields(
        "Sketch 3: draw with the tools of the Sketch tab",
        ""
    ));
    assert!(status_yields("Coincident...", ""));
    assert!(status_yields("Slot added", ""));
    assert!(status_yields(
        "Sketch: 4 degrees of freedom left",
        "Sketch: 4 degrees of freedom left"
    ));
    assert!(!status_yields(sf_gui::sketchui::OVER_TO_REFERENCE, ""));
    assert!(!status_yields("Snap to Grid is on", ""));
    assert!(!status_yields(
        "The grid is hidden",
        "Sketch: 3 degrees of freedom left"
    ));
}

#[test]
fn a_bent_slot_about_a_centre_that_is_not_on_a_point_has_all_six_freedoms() {
    let mut h = window();
    start(&mut h);
    from_menu(&mut h, "Centre-Point Arc Slot");
    // about (5, 5): the start (25, 5), the end direction (5, 25), 8 across (the click at (29, 5))
    for p in [[5.0, 5.0], [25.0, 5.0], [5.0, 25.0], [29.0, 5.0]] {
        click_at(&mut h, p);
    }
    idle(&mut h);
    let v = view(&h);
    // centre (2) + two radii (2) + where it starts and ends (2)
    assert_eq!(v.dof, 6);
    let mut radii: Vec<f64> = caps(&v).iter().map(|a| a.1).collect();
    radii.sort_by(f64::total_cmp);
    for (got, want) in radii.iter().zip([4.0, 4.0, 16.0, 24.0]) {
        assert!(near(*got, want), "{radii:?}");
    }
}

#[test]
fn the_clicks_of_each_slot_make_the_command_an_agent_would_send() {
    use sf_gui::sketchedit::build;
    let near_v = |v: &serde_json::Value, want: f64| (v.as_f64().unwrap() - want).abs() < 1e-9;
    // overall: tips (0, 0) and (40, 0), a click 6 from the line: 12 across
    let (name, a) = build(
        Tool::SlotOverall,
        &[[0.0, 0.0], [40.0, 0.0], [20.0, 6.0]],
        6,
    )
    .unwrap();
    assert_eq!(name, "sketch.add_slot");
    assert_eq!(a["kind"], "overall");
    assert_eq!(a["weld"], true);
    assert!(near_v(&a["width"], 12.0));
    // an overall slot 10 long cannot be 16 wide
    assert!(build(Tool::SlotOverall, &[[0.0, 0.0], [10.0, 0.0], [5.0, 8.0]], 6).is_err());
    // centre point: the same clicks mean the middle and an end centre
    let (_, a) = build(Tool::SlotCentre, &[[0.0, 0.0], [10.0, 0.0], [5.0, 8.0]], 6).unwrap();
    assert_eq!(a["kind"], "center_point");
    assert!(near_v(&a["width"], 16.0));
    // the plain slot sends no kind (centre to centre) and welds
    let (_, a) = build(Tool::Slot, &[[0.0, 0.0], [10.0, 0.0], [5.0, 2.0]], 6).unwrap();
    assert!(a.get("kind").is_none() && a["weld"] == true);
    // the bent slots: a quarter of radius 20 about the origin, 8 across
    let d = 20.0 * 0.5f64.sqrt();
    let clicks = [[20.0, 0.0], [0.0, 20.0], [d, d], [24.0, 0.0]];
    let (name, a) = build(Tool::SlotArcThreePoints, &clicks, 6).unwrap();
    assert_eq!(name, "sketch.add_arc_slot_three_points");
    assert_eq!(a["start"], json!([20.0, 0.0]));
    assert_eq!(a["end"], json!([0.0, 20.0]));
    assert_eq!(a["through"], json!([d, d]));
    assert!(near_v(&a["width"], 8.0));
    let centre = [[0.0, 0.0], [20.0, 0.0], [0.0, 20.0], [24.0, 0.0]];
    let (name, a) = build(Tool::SlotArcCentre, &centre, 6).unwrap();
    assert_eq!(name, "sketch.add_arc_slot");
    assert!(
        near_v(&a["radius"], 20.0) && near_v(&a["start_deg"], 0.0) && near_v(&a["end_deg"], 90.0)
    );
    assert!(near_v(&a["width"], 8.0) && a["weld"] == true);
    // a width of 40 on a bend of radius 20 would leave no inner rail
    let wide = [[0.0, 0.0], [20.0, 0.0], [0.0, 20.0], [60.0, 0.0]];
    assert!(build(Tool::SlotArcCentre, &wide, 6).is_err());
    // the clicks of the bent slot on one line are refused
    let line = [[0.0, 0.0], [5.0, 0.0], [10.0, 0.0], [5.0, 3.0]];
    assert!(build(Tool::SlotArcThreePoints, &line, 6).is_err());
}

#[test]
fn a_circle_on_the_origin_is_loose_until_its_radius_is_given() {
    let mut h = window();
    start(&mut h);
    press(&mut h, "Circle");
    click_at(&mut h, [0.0, 0.0]);
    click_at(&mut h, [10.0, 0.0]);
    idle(&mut h);
    let v = view(&h);
    // the centre is the origin (held); only the radius is left, and that alone makes it loose
    assert_eq!(v.dof, 1);
    let c = v.entities.iter().find(|e| e.kind == "circle").unwrap();
    assert!(v.free_points.is_empty() || !v.free_points.contains(&c.points[0]));
    assert!(v.entity_free(c));
    let id = c.id;
    let e = h.state_mut().shell.sketch.as_mut().unwrap();
    e.send(
        "sketch.constrain",
        json!({"kind": "radius", "entities": [id], "value": 10.0}),
    );
    h.run_steps(3);
    idle(&mut h);
    let v = view(&h);
    assert_eq!(v.dof, 0);
    assert!(!v.entity_free(v.entities.iter().find(|e| e.kind == "circle").unwrap()));
}
