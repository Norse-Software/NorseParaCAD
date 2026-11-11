#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Small windows and the first look of the screen: the cube is left out of a view too small for
//! it (and covers a fraction of the picture where it is drawn), the document tabs are all
//! reachable with their close buttons, the Model panel keeps a width the tree can be read in, and
//! the picture gets most of the window (the agent panel is closed when no agent can connect).

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn doc(title: &str, modified: bool) -> Doc {
    let mut d = Doc::new(title, Kind::Part, vec![], vec![]);
    d.session = true;
    d.id = Some(title.to_owned());
    d.modified = modified;
    d
}

fn window(docs: Vec<Doc>, width: f32, height: f32, scale: f32) -> Harness<'static, App> {
    let mut shell = Shell::new(docs);
    shell.ui_scale = scale;
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, height))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(6);
    h
}

fn one(width: f32, height: f32, scale: f32) -> Harness<'static, App> {
    window(vec![doc("Part1.sforge", false)], width, height, scale)
}

fn view(h: &Harness<'static, App>) -> egui::Rect {
    h.state().shell.viewport_rects[&0]
}

/// The area of the square the cube and its buttons take in a view (the corner offset and the
/// square's size are the navigation's own).
fn cube_area() -> f32 {
    (2.0 * sf_nav::cube::CORNER_OFFSET as f32).powi(2)
}

fn cube_drawn(h: &Harness<'static, App>) -> bool {
    h.query_all_by_role_and_label(
        egui::accesskit::Role::Button,
        sf_nav::overlay::Button::Home.tip(),
    )
    .next()
    .is_some()
}

#[test]
fn the_cube_covers_a_fraction_of_the_view_or_is_left_out() {
    let mut drawn_somewhere = false;
    for (w, hgt) in [
        (640.0, 480.0),
        (800.0, 600.0),
        (1000.0, 700.0),
        (1400.0, 900.0),
    ] {
        for scale in [1.0, 1.1, 1.5, 2.0] {
            let h = one(w, hgt, scale);
            let v = view(&h);
            let drawn = cube_drawn(&h);
            drawn_somewhere |= drawn;
            if drawn {
                let share = cube_area() / (v.width() * v.height());
                assert!(
                    share <= 0.3,
                    "the cube takes {share:.2} of a view {v:?} ({w}x{hgt} at {scale})"
                );
            }
            assert_eq!(
                drawn,
                sf_gui::viewcube::has_room(v),
                "the cube is there exactly when the view has room: {v:?} ({w}x{hgt} at {scale})"
            );
        }
    }
    assert!(drawn_somewhere, "in a roomy view the cube is there");
    let small = one(640.0, 480.0, 1.0);
    assert!(!cube_drawn(&small), "{:?}", view(&small));
}

#[test]
fn the_limit_for_the_cube_is_400_by_300() {
    use eframe::egui::{Rect, pos2};
    let r = |w, h| Rect::from_min_max(pos2(0.0, 0.0), pos2(w, h));
    assert!(sf_gui::viewcube::has_room(r(400.0, 300.0)));
    assert!(!sf_gui::viewcube::has_room(r(399.0, 300.0)));
    assert!(!sf_gui::viewcube::has_room(r(400.0, 299.0)));
}

#[test]
fn every_document_tab_and_its_cross_can_be_reached_in_a_narrow_window() {
    let names = [
        "Bracket-left-hand.sforge",
        "Gearbox housing.sforge",
        "Part2.sforge",
        "Shaft.sforge",
        "Cover.sforge",
    ];
    for (n, scale) in [(3, 1.0), (5, 1.0), (5, 1.5)] {
        let docs: Vec<Doc> = names[..n].iter().map(|t| doc(t, true)).collect();
        let mut h = window(docs, 640.0, 480.0, scale);
        let right = h.ctx.content_rect().right();
        for t in &names[..n] {
            let title = format!("{t} (unsaved)");
            let tab = h.get_by_label(&title);
            tab.scroll_to_me();
            h.run_steps(3);
            let r = h.get_by_label(&title).rect();
            assert!(
                r.min.x >= -0.5 && r.max.x <= right + 0.5,
                "{title} is cut by the window: {r:?} of {right} ({n} tabs at {scale})"
            );
            let cross = h
                .get_by_role_and_label(egui::accesskit::Role::Button, &format!("Close {title}"))
                .rect();
            assert!(
                cross.min.x >= r.min.x && cross.max.x <= r.max.x + 0.5 && cross.max.x <= right,
                "the cross of {title} is on its tab and in the window: {cross:?} {r:?}"
            );
        }
    }
    // three tabs need no scrolling at all
    let docs: Vec<Doc> = names[..3].iter().map(|t| doc(t, true)).collect();
    let h = window(docs, 640.0, 480.0, 1.0);
    let right = h.ctx.content_rect().right();
    for t in &names[..3] {
        let r = h.get_by_label(&format!("{t} (unsaved)")).rect();
        assert!(r.max.x <= right, "{t}: {r:?}");
    }
}

#[test]
fn a_long_title_is_cut_with_an_ellipsis_and_short_ones_are_left_alone() {
    let font = egui::FontId::proportional(12.0);
    let mut cut = None;
    let h = Harness::new_ui(|ui| {
        cut = Some((
            sf_gui::shell::fit_text(ui, "Part1.sforge", &font, 500.0),
            sf_gui::shell::fit_text(ui, "A very long name of a part (unsaved)", &font, 60.0),
        ));
    });
    drop(h);
    let (same, short) = cut.unwrap();
    assert_eq!(same, "Part1.sforge");
    assert!(short.ends_with('\u{2026}') && short.len() < 20, "{short}");
}

#[test]
fn the_model_panel_keeps_a_width_the_tree_can_be_read_in_and_the_picture_gets_the_rest() {
    // a narrow window: the panel is not squeezed under 200 points
    let h = one(640.0, 480.0, 1.0);
    assert!(
        view(&h).min.x >= 199.0,
        "the Model panel is at least 200 wide: the picture starts at {:?}",
        view(&h)
    );
    // a wide window: the panel takes about 18 %, the picture the rest
    let h = one(1400.0, 900.0, 1.0);
    let v = view(&h);
    assert!(
        (230.0..=280.0).contains(&v.min.x),
        "the Model panel is about 18 % of 1400: the picture starts at {v:?}"
    );
    assert!(v.width() > 0.75 * 1400.0, "{v:?}");
}

#[test]
fn without_the_agent_socket_the_agent_panel_starts_closed_and_with_it_open() {
    let part = || {
        let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
        d.session = true;
        d
    };
    let build = |shell: Shell| {
        Harness::builder()
            .with_size(egui::vec2(1400.0, 900.0))
            .with_step_dt(0.05)
            .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell))
    };
    // a session with no socket (as the program starts without --live and --agent)
    let mut shell = Shell::new(vec![part()]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    assert!(shell.agent_open, "open by default for a new settings file");
    shell.close_agent_panel_without_socket();
    assert!(!shell.agent_open);
    let mut h = build(shell);
    h.run_steps(4);
    assert!(h.query_by_label("Agent tab").is_none());
    assert!(!h.state().shell.agent_open);
    // View > Agent panel still opens it
    h.state_mut().shell.want_panel = Some(sf_gui::shell::Tab::Agent);
    h.run_steps(4);
    assert!(h.query_by_label("Agent tab").is_some());
    // no session at all: nothing changes
    let mut shell = Shell::new(vec![part()]);
    shell.close_agent_panel_without_socket();
    assert!(shell.agent_open);
}
