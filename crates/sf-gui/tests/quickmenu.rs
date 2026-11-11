#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The radial quick menu: a right drag that starts on a figure opens a ring of commands round
//! the pointer, the direction of the stroke picks the sector, and letting go runs the command
//! (the same code as the ribbon's button). Real pointer events, formulas for the directions.
//! A right drag that starts on nothing still moves the view, a right click still opens the list
//! menu, and the switch in Settings turns the ring off.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Modifiers, Pos2, Vec2, pos2, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::quickmenu::{self, Act, Context, DEAD_ZONE, SECTORS};
use sf_gui::shell::Shell;
use sf_gui::sketchedit::{Tool, V2};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window() -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-quick-{}-{n}", std::process::id()));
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
        assert!(t.elapsed() < Duration::from_secs(20), "waited for {what}");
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

fn on_screen(h: &Harness<'static, App>, p: [f64; 3]) -> Pos2 {
    let rect = h.state().shell.viewport_rects[&0];
    let cam = h.state().shell.docs[0].camera;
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

// ------------------------------------------------------------------ the pointer, by hand

fn secondary(h: &mut Harness<'static, App>, at: Pos2, pressed: bool, modifiers: Modifiers) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers,
    });
}

/// Rest the pointer at `from`, press the right button, and move to `to` in `moves` steps.
fn press_and_move(
    h: &mut Harness<'static, App>,
    from: Pos2,
    to: Pos2,
    moves: usize,
    modifiers: Modifiers,
) {
    h.hover_at(from);
    h.step();
    h.event(egui::Event::ModifiersChanged(modifiers));
    secondary(h, from, true, modifiers);
    h.step();
    for k in 1..=moves {
        h.hover_at(from + (to - from) * (k as f32 / moves as f32));
        h.step();
    }
}

fn release(h: &mut Harness<'static, App>, at: Pos2, modifiers: Modifiers) {
    secondary(h, at, false, modifiers);
    h.step();
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.run_steps(4);
}

/// A slow drag from `from` by `by`, held, with the menu showing; the button is still down.
fn hold(h: &mut Harness<'static, App>, from: Pos2, by: Vec2, modifiers: Modifiers) -> Pos2 {
    let to = from + by;
    press_and_move(h, from, to, 5, modifiers);
    h.run_steps(2);
    to
}

/// The compass, written out: the direction of each sector (up, up right, right, down right, down,
/// down left, left, up left), clockwise from up. Not computed from the code under test.
const COMPASS: [Vec2; 8] = [
    vec2(0.0, -1.0),
    vec2(1.0, -1.0),
    vec2(1.0, 0.0),
    vec2(1.0, 1.0),
    vec2(0.0, 1.0),
    vec2(-1.0, 1.0),
    vec2(-1.0, 0.0),
    vec2(-1.0, -1.0),
];

/// A stroke of 70 points in the direction of sector `k`.
fn stroke(k: usize) -> Vec2 {
    COMPASS[k].normalized() * 70.0
}

fn sector_of(ctx: Context, label: &str) -> usize {
    quickmenu::row(ctx)
        .iter()
        .position(|s| s.is_some_and(|s| s.label == label))
        .unwrap_or_else(|| panic!("{label} is not in the {} set", ctx.name()))
}

fn quick<'a>(h: &'a Harness<'static, App>) -> Option<&'a quickmenu::Quick> {
    h.state().shell.quick.as_ref()
}

fn has_sector(h: &Harness<'static, App>, label: &str) -> bool {
    h.query_by_label(&format!("Quick menu sector {label}"))
        .is_some()
}

fn status(h: &Harness<'static, App>) -> String {
    h.state().shell.status.clone()
}

// ------------------------------------------------------------------ the pure part

#[test]
fn the_direction_of_a_stroke_picks_the_sector_and_the_dead_zone_picks_none() {
    // all eight directions, at a few distances, and a little to either side of the middle of
    // the sector (22 degrees is inside, 23 is the next one)
    for (k, d) in COMPASS.iter().enumerate() {
        for r in [DEAD_ZONE + 1.0, 60.0, 300.0] {
            let v = d.normalized() * r;
            assert_eq!(quickmenu::sector_at(v), Some(k), "direction {k} at {r}");
            for side in [-22.0_f32, 22.0] {
                let a = side.to_radians();
                let turned = vec2(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
                assert_eq!(quickmenu::sector_at(turned), Some(k), "{k} turned {side}");
            }
            for (side, next) in [(-23.0_f32, (k + 7) % 8), (23.0, (k + 1) % 8)] {
                let a = side.to_radians();
                let turned = vec2(v.x * a.cos() - v.y * a.sin(), v.x * a.sin() + v.y * a.cos());
                assert_eq!(
                    quickmenu::sector_at(turned),
                    Some(next),
                    "{k} turned {side}"
                );
            }
        }
        // inside the dead zone nothing is picked, whatever the direction
        assert_eq!(
            quickmenu::sector_at(d.normalized() * (DEAD_ZONE - 0.5)),
            None
        );
        assert_eq!(quickmenu::sector_at(d.normalized() * 4.0), None);
    }
    assert_eq!(quickmenu::sector_at(Vec2::ZERO), None);
    // the direction of a sector's middle is the compass
    for (k, d) in COMPASS.iter().enumerate() {
        let want = d.normalized();
        let got = quickmenu::sector_dir(k);
        assert!((want - got).length() < 1e-5, "{k}: {got:?} vs {want:?}");
    }
}

#[test]
fn the_ring_is_kept_inside_the_window() {
    let screen = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
    for p in [
        pos2(2.0, 2.0),
        pos2(998.0, 5.0),
        pos2(3.0, 699.0),
        pos2(999.0, 699.0),
        pos2(500.0, 350.0),
    ] {
        let c = quickmenu::clamp_centre(p, screen);
        let ring = egui::Rect::from_center_size(c, Vec2::splat(quickmenu::RADIUS * 2.0));
        assert!(screen.contains_rect(ring), "{p:?} -> {c:?}");
    }
    // a point well inside stays where it is
    assert_eq!(
        quickmenu::clamp_centre(pos2(500.0, 350.0), screen),
        pos2(500.0, 350.0)
    );
}

#[test]
fn the_table_has_the_agreed_sets_and_every_sector_is_a_button_that_exists() {
    let want: [(Context, [&str; 8]); 6] = [
        (
            Context::Sketch,
            [
                "Finish Sketch",
                "Line",
                "Rectangle",
                "Circle",
                "Trim",
                "Dimension",
                "Undo",
                "Repeat last",
            ],
        ),
        (
            Context::SketchEntity,
            [
                "Delete",
                "Construction",
                "Fix",
                "Dimension",
                "Trim",
                "Offset",
                "Mirror",
                "Properties",
            ],
        ),
        (
            Context::Face,
            [
                "Sketch on face",
                "Extrude",
                "Fillet",
                "Hole",
                "Shell",
                "Draft",
                "Offset face",
                "Appearance",
            ],
        ),
        (
            Context::Body,
            [
                "Move",
                "Hide",
                "Delete",
                "Appearance",
                "Properties",
                "Mass properties",
                "Split",
                "Mirror",
            ],
        ),
        (
            Context::Empty,
            [
                "Repeat last",
                "Undo",
                "Redo",
                "Fit",
                "Home view",
                "Create sketch",
                "Show/Hide",
                "Settings",
            ],
        ),
        (
            Context::Edge,
            [
                "Fillet",
                "Chamfer",
                "Select chain",
                "Hide",
                "Measure",
                "",
                "",
                "",
            ],
        ),
    ];
    for (ctx, labels) in want {
        let row = quickmenu::row(ctx);
        assert_eq!(row.len(), SECTORS);
        let got: Vec<&str> = row.iter().map(|s| s.map_or("", |s| s.label)).collect();
        assert_eq!(got, labels, "{}", ctx.name());
        for s in row.iter().flatten() {
            match s.act {
                Act::Ribbon(b) => assert!(
                    sf_gui::actions::action(b).is_some(),
                    "{b} is not a ribbon button"
                ),
                Act::Sketch(b) => assert!(
                    sf_gui::sketchribbon::button(b).is_some(),
                    "{b} is not a Sketch tab button"
                ),
                _ => {}
            }
        }
    }
    // the sectors that do not exist yet are marked so
    assert!(matches!(
        quickmenu::row(Context::Face)[6].unwrap().act,
        Act::Later(_)
    ));
}

// ------------------------------------------------------------------ the 3D view

#[test]
fn a_right_drag_from_a_face_shows_the_face_set_and_letting_go_in_a_sector_runs_its_command() {
    let mut h = boxed();
    let from = top(&h);
    let to = hold(
        &mut h,
        from,
        stroke(sector_of(Context::Face, "Extrude")),
        Modifiers::NONE,
    );
    let q = quick(&h).expect("the menu is open");
    assert_eq!(q.ctx, Context::Face);
    assert!(q.shown, "held for a while: the ring is drawn");
    assert_eq!(q.hot, Some(sector_of(Context::Face, "Extrude")));
    // every sector of the face set is on the screen with its name
    for s in quickmenu::row(Context::Face).iter().flatten() {
        assert!(has_sector(&h, s.label), "{}", s.label);
    }
    assert!(!has_sector(&h, "Chamfer"), "the edge set is not there");
    // the face under the pointer is selected, as a click would
    assert!(h.state().shell.docs[0].face_selected());
    assert!(h.state().shell.dialog.is_none());
    release(&mut h, to, Modifiers::NONE);
    assert!(quick(&h).is_none());
    assert!(
        h.state().shell.dialog.is_some(),
        "Extrude opened its window: {}",
        status(&h)
    );
    assert!(!has_sector(&h, "Extrude"), "the ring is gone");
}

#[test]
fn a_right_drag_from_an_edge_shows_the_edge_set() {
    let mut h = boxed();
    let from = edge(&h);
    hold(&mut h, from, stroke(0), Modifiers::NONE);
    let q = quick(&h).expect("the menu is open");
    assert_eq!(
        q.ctx,
        Context::Edge,
        "{:?}",
        h.state().shell.docs[0].hovered
    );
    for l in ["Fillet", "Chamfer", "Select chain", "Hide", "Measure"] {
        assert!(has_sector(&h, l), "{l}");
    }
    assert!(!has_sector(&h, "Extrude"));
}

#[test]
fn shift_brings_up_the_body_set_and_hide_hides_the_body() {
    let mut h = boxed();
    let from = top(&h);
    let by = stroke(sector_of(Context::Body, "Hide"));
    let to = hold(&mut h, from, by, Modifiers::SHIFT);
    assert_eq!(quick(&h).unwrap().ctx, Context::Body);
    for s in quickmenu::row(Context::Body).iter().flatten() {
        assert!(has_sector(&h, s.label), "{}", s.label);
    }
    assert!(h.state().shell.docs[0].hidden.is_empty());
    release(&mut h, to, Modifiers::SHIFT);
    assert_eq!(
        h.state().shell.docs[0].hidden.len(),
        1,
        "the body is hidden"
    );
}

#[test]
fn shift_on_an_edge_brings_up_the_body_set_too_and_without_shift_the_edge_set() {
    // the gestures as the quick start and the tip give them: right press on an edge (the edge
    // ring), the same with Shift (the ring of its body)
    let mut h = boxed();
    let from = edge(&h);
    let to = hold(&mut h, from, stroke(0), Modifiers::SHIFT);
    assert_eq!(quick(&h).unwrap().ctx, Context::Body);
    h.get_by_label("Quick menu: Body");
    assert!(has_sector(&h, "Mass properties") && !has_sector(&h, "Chamfer"));
    h.key_press(egui::Key::Escape);
    release(&mut h, to, Modifiers::SHIFT);
    assert!(quick(&h).is_none());
    let to = hold(&mut h, from, stroke(0), Modifiers::NONE);
    assert_eq!(quick(&h).unwrap().ctx, Context::Edge);
    h.get_by_label("Quick menu: Edge");
    assert!(has_sector(&h, "Chamfer") && !has_sector(&h, "Mass properties"));
    h.key_press(egui::Key::Escape);
    release(&mut h, to, Modifiers::NONE);
}

#[test]
fn a_quick_flick_runs_the_command_without_the_ring_being_shown() {
    let mut h = boxed();
    let from = top(&h);
    // press, one jump of 70 points, let go: well under the time the ring waits
    h.hover_at(from);
    h.step();
    secondary(&mut h, from, true, Modifiers::SHIFT);
    h.event(egui::Event::ModifiersChanged(Modifiers::SHIFT));
    h.step();
    let to = from + stroke(sector_of(Context::Body, "Hide"));
    h.hover_at(to);
    h.step();
    let q = quick(&h).expect("the gesture has begun");
    assert!(!q.shown, "not shown for a quick stroke");
    assert!(!has_sector(&h, "Hide"));
    release(&mut h, to, Modifiers::SHIFT);
    assert_eq!(h.state().shell.docs[0].hidden.len(), 1, "the flick hid it");
}

#[test]
fn the_ring_comes_when_the_pointer_stays_even_inside_the_dead_zone() {
    let mut h = boxed();
    let from = top(&h);
    press_and_move(&mut h, from, from + vec2(10.0, 0.0), 2, Modifiers::NONE);
    assert!(!quick(&h).unwrap().shown);
    h.run_steps(4);
    assert!(quick(&h).unwrap().shown, "after a moment it is drawn");
    assert!(has_sector(&h, "Extrude"));
    release(&mut h, from + vec2(10.0, 0.0), Modifiers::NONE);
}

#[test]
fn letting_go_in_the_dead_zone_or_pressing_esc_does_nothing() {
    let mut h = boxed();
    let from = top(&h);
    let given = h.state().shell.last_command.clone();
    // inside the dead zone
    let near = from + vec2(DEAD_ZONE - 8.0, 0.0);
    press_and_move(&mut h, from, near, 3, Modifiers::SHIFT);
    h.run_steps(3);
    assert_eq!(quick(&h).unwrap().hot, None);
    release(&mut h, near, Modifiers::SHIFT);
    assert!(h.state().shell.docs[0].hidden.is_empty());
    assert!(h.state().shell.dialog.is_none());
    assert_eq!(h.state().shell.last_command, given, "nothing was given");
    // Esc with the ring up, then let go over the sector
    let by = stroke(sector_of(Context::Body, "Hide"));
    let to = hold(&mut h, from, by, Modifiers::SHIFT);
    assert!(quick(&h).unwrap().shown);
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    assert!(!has_sector(&h, "Hide"), "the ring went away");
    release(&mut h, to, Modifiers::SHIFT);
    assert!(quick(&h).is_none());
    assert!(
        h.state().shell.docs[0].hidden.is_empty(),
        "Esc: nothing was done"
    );
}

#[test]
fn a_sector_that_is_grey_cannot_be_chosen() {
    let mut h = boxed();
    let from = top(&h);
    let given = h.state().shell.last_command.clone();
    // Offset face does not exist yet
    let k = sector_of(Context::Face, "Offset face");
    let to = hold(&mut h, from, stroke(k), Modifiers::NONE);
    let node = h.get_by_label("Quick menu sector Offset face");
    assert!(node.accesskit_node().is_disabled(), "marked grey");
    assert!(
        !h.get_by_label("Quick menu sector Extrude")
            .accesskit_node()
            .is_disabled()
    );
    let items = h.state().shell.quick_items(Context::Face, None);
    let why = items[k].as_ref().unwrap().why.clone().unwrap();
    assert!(why.contains("Not made yet"), "{why}");
    release(&mut h, to, Modifiers::NONE);
    assert!(h.state().shell.dialog.is_none());
    assert_eq!(h.state().shell.last_command, given);
    assert!(status(&h).contains("Offset face"), "{}", status(&h));
    // Redo, with nothing undone
    let to = hold(
        &mut h,
        from,
        stroke(sector_of(Context::Empty, "Redo")),
        Modifiers::CTRL,
    );
    assert_eq!(quick(&h).unwrap().ctx, Context::Empty);
    assert!(
        h.get_by_label("Quick menu sector Redo")
            .accesskit_node()
            .is_disabled()
    );
    release(&mut h, to, Modifiers::CTRL);
    assert_eq!(h.state().shell.last_command, given);
}

#[test]
fn ctrl_brings_up_the_set_for_empty_space_and_undo_takes_the_box_away() {
    let mut h = boxed();
    // (the pointer is on the box; Ctrl asks for the empty-space set anyway)
    let from = top(&h);
    let to = hold(
        &mut h,
        from,
        stroke(sector_of(Context::Empty, "Undo")),
        Modifiers::CTRL,
    );
    assert_eq!(quick(&h).unwrap().ctx, Context::Empty);
    for s in quickmenu::row(Context::Empty).iter().flatten() {
        assert!(has_sector(&h, s.label), "{}", s.label);
    }
    release(&mut h, to, Modifiers::CTRL);
    settle(&mut h, "the box undone", |a| {
        a.shell.docs[0].bodies.is_empty()
    });
}

#[test]
fn repeat_last_runs_the_command_that_was_given_last_once_more() {
    let mut h = window();
    let rect = h.state().shell.viewport_rects[&0];
    let from = rect.center();
    // nothing given yet: the sector is grey
    let k = sector_of(Context::Empty, "Repeat last");
    hold(&mut h, from, stroke(k), Modifiers::CTRL);
    assert!(
        h.get_by_label("Quick menu sector Repeat last")
            .accesskit_node()
            .is_disabled()
    );
    release(&mut h, from + stroke(k), Modifiers::CTRL);
    // a box, Fit; then the view is moved by hand and Repeat last fits it again
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    fit(&mut h);
    let fitted = h.state().shell.docs[0].camera;
    h.state_mut().shell.docs[0].camera.distance = fitted.distance * 3.0;
    h.state_mut().shell.docs[0].dirty = true;
    h.run_steps(3);
    let to = hold(&mut h, from, stroke(k), Modifiers::CTRL);
    assert!(
        !h.get_by_label("Quick menu sector Repeat last")
            .accesskit_node()
            .is_disabled(),
        "there is something to repeat"
    );
    release(&mut h, to, Modifiers::CTRL);
    h.run_steps(5);
    let after = h.state().shell.docs[0].camera;
    assert!(
        (after.distance - fitted.distance).abs() < 1e-6,
        "{} vs {}",
        after.distance,
        fitted.distance
    );
    // and giving it again does not make "Repeat last" the thing remembered
    assert_eq!(
        h.state().shell.last_command,
        Some(quickmenu::Last::Ribbon("Fit".into()))
    );
}

#[test]
fn a_right_drag_on_nothing_still_moves_the_view_and_the_ring_does_not_open() {
    let mut h = boxed();
    let rect = h.state().shell.viewport_rects[&0];
    let from = rect.min + vec2(40.0, 40.0);
    let before = h.state().shell.docs[0].camera;
    press_and_move(&mut h, from, from + vec2(80.0, 10.0), 5, Modifiers::NONE);
    assert!(quick(&h).is_none(), "nothing under the pointer: no ring");
    let during = h.state().shell.docs[0].camera;
    assert!(
        (0..3).any(|i| (during.towards[i] - before.towards[i]).abs() > 1e-6),
        "the view turned"
    );
    release(&mut h, from + vec2(80.0, 10.0), Modifiers::NONE);
    assert!(quick(&h).is_none());
    assert!(h.state().shell.docs[0].hidden.is_empty());
}

#[test]
fn a_plain_right_click_still_opens_the_list_menu() {
    let mut h = boxed();
    let at = top(&h);
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        secondary(&mut h, at, pressed, Modifiers::NONE);
        h.step();
    }
    h.run_steps(3);
    assert!(quick(&h).is_none());
    h.get_by_label("Hide selected");
    h.get_by_label("Show all");
}

#[test]
fn the_switch_in_settings_turns_the_ring_off_and_a_right_drag_moves_the_view_again() {
    let mut h = boxed();
    assert!(h.state().shell.radial_menu, "on by default");
    assert!(h.state().shell.settings().radial_menu);
    h.state_mut().shell.settings_open = true;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::CheckBox, "Radial quick menu")
        .click();
    h.run_steps(3);
    assert!(!h.state().shell.radial_menu);
    assert!(
        !h.state().shell.settings().radial_menu,
        "kept for the next time"
    );
    h.state_mut().shell.settings_open = false;
    h.run_steps(3);
    // on the box, a right drag now turns the view and no ring opens
    let from = top(&h);
    let before = h.state().shell.docs[0].camera;
    press_and_move(&mut h, from, from + vec2(70.0, 0.0), 5, Modifiers::NONE);
    assert!(quick(&h).is_none());
    let during = h.state().shell.docs[0].camera;
    assert!(
        (0..3).any(|i| (during.towards[i] - before.towards[i]).abs() > 1e-6),
        "the view turned"
    );
    release(&mut h, from + vec2(70.0, 0.0), Modifiers::NONE);
    // and with the switch on it does not turn on the same spot
    h.state_mut().shell.radial_menu = true;
    let from = top(&h);
    let before = h.state().shell.docs[0].camera;
    press_and_move(&mut h, from, from + vec2(70.0, 0.0), 5, Modifiers::NONE);
    assert!(quick(&h).is_some());
    let during = h.state().shell.docs[0].camera;
    assert!(
        (0..3).all(|i| (during.towards[i] - before.towards[i]).abs() < 1e-9),
        "the ring has the button: the view stays"
    );
    release(&mut h, from + vec2(70.0, 0.0), Modifiers::NONE);
}

#[test]
fn the_switch_is_remembered_in_the_settings_file() {
    let mut s = sf_gui::settings::Settings::default();
    assert!(s.radial_menu);
    s.load_from(&json!({"radial_menu": false}));
    assert!(!s.radial_menu);
    assert_eq!(s.to_json()["radial_menu"], json!(false));
    // a file from before the switch keeps it on
    let mut old = sf_gui::settings::Settings::default();
    old.load_from(&json!({"dark": false}));
    assert!(old.radial_menu);
    let mut shell = Shell::new(vec![]);
    shell.apply_settings(&s);
    assert!(!shell.radial_menu);
    assert!(!shell.settings().radial_menu);
}

#[test]
fn near_the_edge_of_the_window_the_ring_is_moved_in_and_stays_inside() {
    let mut h = boxed();
    let rect = h.state().shell.viewport_rects[&0];
    let from = rect.min + vec2(6.0, 6.0);
    hold(&mut h, from, vec2(4.0, 4.0) * 10.0, Modifiers::CTRL);
    let ring = h.get_by_label("Quick menu: Empty space").rect();
    let win = h.ctx.content_rect();
    assert!(
        win.expand(1.0).contains_rect(ring),
        "{ring:?} inside {win:?}"
    );
    for s in quickmenu::row(Context::Empty).iter().flatten() {
        let r = h
            .get_by_label(&format!("Quick menu sector {}", s.label))
            .rect();
        assert!(win.expand(1.0).contains_rect(r), "{}: {r:?}", s.label);
    }
    release(&mut h, from, Modifiers::CTRL);
}

// ------------------------------------------------------------------ the sketch

fn sketch_edit<'a>(h: &'a Harness<'static, App>) -> &'a sf_gui::sketchui::SketchEdit {
    h.state().shell.sketch.as_ref().unwrap()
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

fn screen_of(h: &Harness<'static, App>, p: V2) -> Pos2 {
    let rect = h.get_by_label("Sketch canvas").rect();
    let cam = sketch_edit(h).cam;
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_at(h: &mut Harness<'static, App>, p: V2) {
    let at = screen_of(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(2);
}

fn circles(h: &Harness<'static, App>) -> usize {
    let f = sketch_edit(h).feature;
    call(h, "sketch.info", json!({"sketch": f}))["result"]["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "circle")
        .count()
}

/// A sketch on the XY plane with one circle (centre 20, 20, radius 10), nothing selected.
fn circled() -> Harness<'static, App> {
    let mut h = window();
    h.state_mut().shell.ribbon_tab = 1;
    h.run_steps(2);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Start 2D Sketch")
        .click();
    h.run_steps(3);
    h.get_by_label("XY plane (top)").click();
    settle(&mut h, "the sketch", |a| {
        a.shell.sketch.as_ref().is_some_and(|s| s.view.is_some())
    });
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Circle")
        .click();
    h.run_steps(3);
    click_at(&mut h, [20.0, 20.0]);
    click_at(&mut h, [30.0, 20.0]);
    idle(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Select")
        .click();
    h.run_steps(3);
    assert_eq!(circles(&h), 1);
    h
}

#[test]
fn a_right_drag_from_a_sketch_object_shows_its_set_and_delete_removes_the_object() {
    let mut h = circled();
    let from = screen_of(&h, [30.0, 20.0]);
    let to = hold(
        &mut h,
        from,
        stroke(sector_of(Context::SketchEntity, "Delete")),
        Modifiers::NONE,
    );
    assert_eq!(quick(&h).unwrap().ctx, Context::SketchEntity);
    for s in quickmenu::row(Context::SketchEntity).iter().flatten() {
        assert!(has_sector(&h, s.label), "{}", s.label);
    }
    assert_eq!(
        sketch_edit(&h).selection.len(),
        1,
        "picked, as a click would"
    );
    release(&mut h, to, Modifiers::NONE);
    idle(&mut h);
    assert_eq!(circles(&h), 0, "Delete took the circle away");
    assert!(quick(&h).is_none());
}

#[test]
fn in_the_sketch_construction_and_a_tool_run_like_the_buttons_and_esc_changes_nothing() {
    let mut h = circled();
    let from = screen_of(&h, [30.0, 20.0]);
    // Esc: nothing happens
    let to = hold(
        &mut h,
        from,
        stroke(sector_of(Context::SketchEntity, "Trim")),
        Modifiers::NONE,
    );
    h.key_press(egui::Key::Escape);
    h.run_steps(2);
    release(&mut h, to, Modifiers::NONE);
    assert_eq!(sketch_edit(&h).tool, Tool::Select);
    // Trim picks the Trim tool, as the button does
    let to = hold(
        &mut h,
        from,
        stroke(sector_of(Context::SketchEntity, "Trim")),
        Modifiers::NONE,
    );
    release(&mut h, to, Modifiers::NONE);
    assert_eq!(sketch_edit(&h).tool, Tool::Trim);
    assert_eq!(circles(&h), 1);
    // Ctrl and a drag: the set of the open sketch, anywhere; Line picks the Line tool
    let empty = screen_of(&h, [-30.0, -20.0]);
    let to = hold(
        &mut h,
        empty,
        stroke(sector_of(Context::Sketch, "Line")),
        Modifiers::CTRL,
    );
    assert_eq!(quick(&h).unwrap().ctx, Context::Sketch);
    for s in quickmenu::row(Context::Sketch).iter().flatten() {
        assert!(has_sector(&h, s.label), "{}", s.label);
    }
    release(&mut h, to, Modifiers::CTRL);
    assert_eq!(sketch_edit(&h).tool, Tool::Line);
    // and Finish Sketch ends the sketch
    let to = hold(
        &mut h,
        empty,
        stroke(sector_of(Context::Sketch, "Finish Sketch")),
        Modifiers::CTRL,
    );
    release(&mut h, to, Modifiers::CTRL);
    h.run_steps(5);
    assert!(h.state().shell.sketch.is_none(), "the sketch is finished");
}

#[test]
fn in_the_sketch_a_right_drag_on_nothing_still_pans() {
    let mut h = circled();
    let before = sketch_edit(&h).cam;
    let from = screen_of(&h, [-30.0, -20.0]);
    press_and_move(&mut h, from, from + vec2(60.0, 0.0), 5, Modifiers::NONE);
    assert!(quick(&h).is_none());
    let after = sketch_edit(&h).cam;
    assert!(
        (after.centre[0] - before.centre[0]).abs() > 1e-6,
        "the sketch was moved: {before:?} -> {after:?}"
    );
    release(&mut h, from + vec2(60.0, 0.0), Modifiers::NONE);
    assert_eq!(circles(&h), 1);
}
