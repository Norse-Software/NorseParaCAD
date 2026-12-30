#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The ribbon in narrow windows and at large sizes of the interface: a group of buttons is drawn
//! whole or not at all (never a half-drawn button), the groups that do not fit are in the menu
//! "More buttons" in the tab strip, in a column inside the window, and the pinned group (Finish
//! Sketch) is given its room first, so nothing is under it. When everything fits there is no
//! such menu.

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::ribbon;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

std::thread_local! {
    /// The layout the windows of this thread are made in (the floating layout's tests set it).
    static LAYOUT: std::cell::Cell<sf_gui::theme::Layout> =
        const { std::cell::Cell::new(sf_gui::theme::Layout::Classic) };
}

fn window(kind: Kind, scale: f32, width: f32) -> Harness<'static, App> {
    window_with(kind, scale, width, false)
}

/// A window; with `sketching` a sketch is open (nothing is read from it: the buttons are there).
fn window_with(kind: Kind, scale: f32, width: f32, sketching: bool) -> Harness<'static, App> {
    window_sized(kind, scale, width, 900.0, sketching)
}

fn window_sized(
    kind: Kind,
    scale: f32,
    width: f32,
    height: f32,
    sketching: bool,
) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", kind, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    if sketching {
        shell.sketch = Some(sf_gui::sketchui::SketchEdit::new(0, 1));
    }
    shell.layout = LAYOUT.get();
    shell.ui_scale = scale;
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, height))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(5);
    h
}

/// A part with a running session, at this scale.
fn live_window(scale: f32) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(None, None, WriteLevel::AskAlways, false));
    shell.ui_scale = scale;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    let t = std::time::Instant::now();
    while h.state().shell.docs[0].id.is_none() {
        assert!(t.elapsed().as_secs() < 30, "waited for the part");
        std::thread::sleep(std::time::Duration::from_millis(15));
        h.step();
    }
    h.run_steps(4);
    h
}

fn tab_index(kind: Kind, name: &str) -> usize {
    ribbon::tabs_now(kind == Kind::Assembly, name == "Sketch")
        .iter()
        .position(|t| *t == name)
        .unwrap()
}

/// The buttons of the ribbon with this name: those in the strip under the tabs.
fn in_ribbon<'a>(h: &'a Harness<'static, App>, name: &'a str) -> Vec<egui_kittest::Node<'a>> {
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, name)
        .filter(|n| n.rect().min.y < 3000.0)
        .collect()
}

/// The width of the window in points as the interface sees it.
fn width_in_points(h: &Harness<'static, App>) -> f32 {
    h.ctx.content_rect().width()
}

fn more_button<'a>(h: &'a Harness<'static, App>) -> Vec<egui_kittest::Node<'a>> {
    h.query_all_by_role_and_label(egui::accesskit::Role::Button, "More buttons")
        .collect()
}

/// The ribbon is the strip at the top of the window; the menu and the dialogs are lower.
const RIBBON_BOTTOM: f32 = 190.0;

/// The buttons of the ribbon strip (the menu closed) with this name.
fn in_strip<'a>(h: &'a Harness<'static, App>, name: &'a str) -> Vec<egui_kittest::Node<'a>> {
    // (the floating layout's top bar is one or two rows: its groups start where the window says)
    let (top, bottom) = if LAYOUT.get() == sf_gui::theme::Layout::Floating {
        (
            h.state().shell.ribbon_groups_top - 1.0,
            h.state().shell.ribbon_rect.bottom() + 1.0,
        )
    } else {
        // (in a window too narrow for the tabs on one row they wrap, and the ribbon panel is a
        // row taller: its own bottom edge then)
        (
            66.0,
            RIBBON_BOTTOM.max(h.state().shell.ribbon_rect.bottom() + 1.0),
        )
    };
    in_ribbon(h, name)
        .into_iter()
        .filter(|n| n.rect().min.y >= top && n.rect().max.y < bottom)
        .collect()
}

fn overlaps(a: egui::Rect, b: egui::Rect) -> bool {
    a.min.x < b.max.x - 0.5 && b.min.x < a.max.x - 0.5 && a.min.y < b.max.y && b.min.y < a.max.y
}

/// The layout of one tab in a window `width` wide (in pixels, at this scale) and `height` high:
/// no button of the ribbon is cut by the edge of the window, a group is there whole or not at
/// all, groups and the pinned group do not overlap, and every button that is not in the ribbon
/// can be had inside the window through the menu. Returns how many buttons are in the menu.
fn check_layout(kind: Kind, tab: &str, scale: f32, width: f32, height: f32) -> usize {
    let mut h = window_sized(kind, scale, width, height, tab == "Sketch");
    h.state_mut().shell.ribbon_tab = tab_index(kind, tab);
    h.run_steps(5);
    let right = width_in_points(&h);
    let inside = |r: egui::Rect| r.max.x <= right + 0.5 && r.min.x >= -0.5;
    let at = format!("{tab} at {scale} in {width}x{height}");
    let mut boxes: Vec<(&str, egui::Rect)> = Vec::new();
    let mut hidden: Vec<&str> = Vec::new();
    for g in ribbon::groups(tab) {
        let mut shown = Vec::new();
        for it in &g.items {
            let name = it.label.replace('\n', " ");
            let found = in_strip(&h, &name);
            assert!(
                found.len() <= 1,
                "{name} twice in the ribbon: {:?} ({at})",
                found.iter().map(|n| n.rect()).collect::<Vec<_>>()
            );
            match found.first() {
                Some(n) => shown.push((it.label, n.rect())),
                None => hidden.push(it.label),
            }
        }
        if shown.is_empty() {
            continue;
        }
        assert_eq!(
            shown.len(),
            g.items.len(),
            "group {} is cut in two: {:?} ({at})",
            g.name,
            shown.iter().map(|s| s.0).collect::<Vec<_>>()
        );
        let mut bbox = shown[0].1;
        for (l, r) in &shown {
            assert!(
                inside(*r),
                "{l} is cut by the edge: {r:?} of {right} ({at})"
            );
            bbox = bbox.union(*r);
        }
        boxes.push((g.name, bbox));
    }
    for (i, (n1, b1)) in boxes.iter().enumerate() {
        for (n2, b2) in &boxes[i + 1..] {
            assert!(
                !overlaps(*b1, *b2),
                "groups {n1} {b1:?} and {n2} {b2:?} overlap ({at})"
            );
        }
    }
    if let Some(pinned) = ribbon::pinned(tab) {
        assert!(
            boxes.iter().any(|(n, _)| *n == pinned),
            "the pinned group {pinned} is always in the ribbon ({at})"
        );
    }
    if hidden.is_empty() {
        assert!(
            more_button(&h).is_empty(),
            "nothing to reach: no menu ({at})"
        );
        return 0;
    }
    let menu = more_button(&h);
    assert_eq!(menu.len(), 1, "the menu is there ({at})");
    assert!(
        inside(menu[0].rect()),
        "the menu is inside the window: {:?} of {right} ({at})",
        menu[0].rect()
    );
    menu[0].click();
    h.run_steps(4);
    for l in &hidden {
        let name = l.replace('\n', " ");
        let found = in_ribbon(&h, &name);
        assert!(
            found.iter().any(|b| inside(b.rect())),
            "{l} is inside the window with the menu open: {:?} ({at})",
            found.iter().map(|b| b.rect()).collect::<Vec<_>>()
        );
    }
    hidden.len()
}

/// Every button of the tab can be had inside the window: in the ribbon, or in the menu. Returns
/// how many of them are in the menu.
fn check_tab(kind: Kind, tab: &str, scale: f32, width: f32) -> usize {
    check_layout(kind, tab, scale, width, 900.0)
}

#[test]
fn at_200_percent_every_button_of_the_3d_model_tab_is_inside_the_window_through_the_menu() {
    let beyond = check_tab(Kind::Part, "3D Model", 2.0, 1400.0);
    assert!(beyond >= 5, "the tab is wider than 700 points: {beyond}");
}

#[test]
fn at_200_percent_every_button_of_the_assembly_tab_is_inside_the_window_through_the_menu() {
    let beyond = check_tab(Kind::Assembly, "Assembly", 2.0, 1400.0);
    assert!(beyond >= 1, "the tab is wider than 700 points: {beyond}");
}

#[test]
fn the_other_tabs_are_reachable_at_200_percent_too() {
    for (kind, tab) in [
        (Kind::Part, "Manage"),
        (Kind::Part, "View"),
        (Kind::Part, "Inspect"),
        (Kind::Part, "Sculpt"),
        (Kind::Part, "File"),
    ] {
        check_tab(kind, tab, 2.0, 1400.0);
    }
}

#[test]
fn at_100_percent_the_tabs_fit_and_there_is_no_menu() {
    assert_eq!(check_tab(Kind::Part, "3D Model", 1.0, 1400.0), 0);
    assert_eq!(check_tab(Kind::Assembly, "Assembly", 1.0, 1400.0), 0);
}

/// The Surface tab took Rotate Face and Bend Part (wave 4): it still fits at 100 % in 1400 points,
/// and at 200 % what does not fit is in the menu.
#[test]
fn the_surface_tab_fits_at_100_percent_with_rotate_face_and_bend_part() {
    assert_eq!(check_tab(Kind::Part, "Surface", 1.0, 1400.0), 0);
    check_tab(Kind::Part, "Surface", 2.0, 1400.0);
}

/// The Design tab (welds, frames, plastic parts, moulds) fits at 100 % in 1400 points with no menu,
/// and at 200 % what does not fit is in the menu.
#[test]
fn the_design_tab_fits_at_100_percent_in_1400_points() {
    assert_eq!(check_tab(Kind::Part, "Design", 1.0, 1400.0), 0);
    check_tab(Kind::Part, "Design", 2.0, 1400.0);
}

#[test]
fn a_button_chosen_in_the_menu_runs_its_command_and_closes_the_menu() {
    let mut h = live_window(2.0);
    h.state_mut().shell.ribbon_tab = tab_index(Kind::Part, "3D Model");
    h.run_steps(5);
    assert!(
        in_ribbon(&h, "Hem").is_empty(),
        "Hem does not fit: it is in the menu only"
    );
    more_button(&h)[0].click();
    h.run_steps(4);
    // Hem is far down the list: the list scrolls
    let hem: Vec<_> = in_ribbon(&h, "Hem");
    hem.last().unwrap().scroll_to_me();
    h.run_steps(3);
    let hem: Vec<_> = in_ribbon(&h, "Hem");
    hem.last().unwrap().click();
    h.run_steps(4);
    assert!(
        h.state().shell.dialog.is_some(),
        "the Hem window is open after the click in the menu"
    );
    assert!(
        more_button(&h).len() == 1 && in_ribbon(&h, "Hem").is_empty(),
        "the menu closed: Hem is not there any more"
    );
}

#[test]
fn the_menu_is_wanted_only_when_the_groups_are_wider_than_the_room() {
    use sf_gui::ribbonmore::{menu_height, overflows};
    // widths worked out here: 100 + 300 + 50 = 450
    let w = [100.0, 300.0, 50.0];
    assert!(!overflows(&w, 450.0), "exactly enough room");
    assert!(!overflows(&w, 451.0));
    assert!(overflows(&w, 449.0));
    assert!(!overflows(&[], 0.0));
    // the list takes what is left of the window under the ribbon, but never less than 120
    assert_eq!(menu_height(450.0), 290.0);
    assert_eq!(menu_height(700.0), 540.0);
    assert_eq!(menu_height(200.0), 120.0);
}

#[test]
fn the_menu_comes_when_the_buttons_do_not_fit_and_not_before() {
    // the ribbon of the 3D Model tab at 100 %: find where its last button ends
    let mut h = window(Kind::Part, 1.0, 1400.0);
    h.state_mut().shell.ribbon_tab = tab_index(Kind::Part, "3D Model");
    h.run_steps(5);
    let last = ribbon::groups("3D Model")
        .last()
        .unwrap()
        .items
        .last()
        .unwrap()
        .label;
    let end = in_ribbon(&h, last)[0].rect().max.x;
    assert!((1200.0..1400.0).contains(&end), "{end}");
    // a window a few points wider than that has no menu, one a few points narrower has
    for (width, menu) in [(end + 14.0, false), (end - 24.0, true)] {
        let mut h = window(Kind::Part, 1.0, width);
        h.state_mut().shell.ribbon_tab = tab_index(Kind::Part, "3D Model");
        h.run_steps(5);
        assert_eq!(
            more_button(&h).len(),
            usize::from(menu),
            "a window {width} wide (the ribbon ends at {end})"
        );
    }
}

#[test]
fn the_sketch_tab_fits_at_100_percent_in_a_wide_window_and_through_the_menu_in_a_narrow_one() {
    // 2100 points: every button is in the ribbon (2000 before the point tool, the arc variants and
    // the own dimension buttons were added: a deliberate change, see ROADMAP)
    assert_eq!(check_tab(Kind::Part, "Sketch", 1.0, 2100.0), 0);
    // 1400 points: the groups are wider than the room, so there is the menu, and every button
    // can be had inside the window
    assert!(check_tab(Kind::Part, "Sketch", 1.0, 1400.0) >= 5);
}

#[test]
fn at_200_percent_every_button_of_the_sketch_tab_is_inside_the_window_through_the_menu() {
    let beyond = check_tab(Kind::Part, "Sketch", 2.0, 1400.0);
    assert!(
        beyond >= 20,
        "the tab is far wider than 700 points: {beyond}"
    );
}

#[test]
fn finish_sketch_stays_at_the_right_edge_whatever_the_size_of_the_window() {
    for (scale, width) in [(1.0, 1400.0), (2.0, 1400.0), (1.0, 2000.0)] {
        let mut h = window_with(Kind::Part, scale, width, true);
        h.state_mut().shell.ribbon_tab = tab_index(Kind::Part, "Sketch");
        h.run_steps(5);
        let finish = in_ribbon(&h, "Finish Sketch");
        assert_eq!(
            finish.len(),
            1,
            "{scale} {width}: one button, not also in a menu"
        );
        let r = finish[0].rect();
        let right = width_in_points(&h);
        assert!(
            r.max.x <= right + 0.5 && r.min.x >= 0.0,
            "{scale} {width}: Finish Sketch is inside the window: {r:?} of {right}"
        );
        // the groups are in the order of the old program's tab
        let names: Vec<&str> = ribbon::groups("Sketch").iter().map(|g| g.name).collect();
        assert_eq!(
            names,
            [
                "Create",
                "Modify",
                "Pattern",
                "Constrain",
                "Insert",
                "Format",
                "Exit"
            ]
        );
    }
}

/// Every tab of every kind of document, in the windows a person has: no button is cut by the
/// edge, no group is half there, nothing is under Finish Sketch. (The window is narrower than
/// the row of tabs only at the smallest sizes of the interface in the narrowest windows: those
/// are left out, the tab strip itself is not in question here.)
#[test]
fn no_tab_has_a_cut_button_or_overlapping_groups_in_any_window_size() {
    let tabs: [(Kind, &[&str]); 2] = [
        (
            Kind::Part,
            &[
                "File", "3D Model", "Inspect", "Manage", "View", "Sculpt", "Sketch",
            ],
        ),
        (
            Kind::Assembly,
            &["File", "Assembly", "Inspect", "Manage", "View"],
        ),
    ];
    let mut hidden_somewhere = 0;
    for width in [640.0, 800.0, 1000.0, 1400.0] {
        for scale in [1.0, 1.1, 1.5, 2.0] {
            for (kind, names) in tabs {
                for tab in names {
                    hidden_somewhere += check_layout(kind, tab, scale, width, 700.0);
                }
            }
        }
    }
    assert!(hidden_somewhere > 100, "the narrow windows do use the menu");
}

/// The regrouped Sketch tab on a small screen, 1280 x 720, at 100 %
/// and 200 %: no group is cut, nothing lies under Finish Sketch, and every button is in the
/// strip or in the menu inside the window. The regrouping made the tab narrower: at 100 % fewer
/// buttons are in the menu than at 200 %.
#[test]
fn the_regrouped_sketch_tab_fits_a_1280_by_720_window_at_100_and_200_percent() {
    let at_100 = check_layout(Kind::Part, "Sketch", 1.0, 1280.0, 720.0);
    let at_200 = check_layout(Kind::Part, "Sketch", 2.0, 1280.0, 720.0);
    assert!(at_100 < at_200, "{at_100} {at_200}");
}

#[test]
fn finish_sketch_has_its_room_first_and_the_other_groups_make_way() {
    // 1000 pixels and 110 % on 1400 pixels were where Finish Sketch lay over Pattern/Constrain
    for (scale, width) in [(1.0, 1000.0), (1.1, 1400.0), (1.0, 800.0)] {
        let mut h = window_sized(Kind::Part, scale, width, 700.0, true);
        h.state_mut().shell.ribbon_tab = tab_index(Kind::Part, "Sketch");
        h.run_steps(5);
        let finish = in_strip(&h, "Finish Sketch");
        assert_eq!(finish.len(), 1);
        let f = finish[0].rect();
        for g in ribbon::groups("Sketch") {
            if g.name == "Exit" {
                continue;
            }
            for it in g.items {
                for n in in_strip(&h, &it.label.replace('\n', " ")) {
                    assert!(
                        !overlaps(n.rect(), f),
                        "{} lies on Finish Sketch at {scale} in {width}: {:?} {f:?}",
                        it.label,
                        n.rect()
                    );
                }
            }
        }
    }
}

/// The Manage tab has more groups than 1400 points hold (drawing symbols, tolerances, stacks, tables):
/// what goes into the menu is a drawing extra, never the cutting buttons (Sheet ... G-code), which
/// stay in the strip in the full edition.
#[test]
fn the_cutting_buttons_of_the_manage_tab_stay_in_the_strip_at_100_percent() {
    let mut h = window(Kind::Part, 1.0, 1400.0);
    let t = tab_index(Kind::Part, "Manage");
    h.state_mut().shell.ribbon_tab = t;
    h.state_mut().shell.edition = ribbon::Edition::Full;
    h.run_steps(3);
    for l in ["Sheet", "Tool", "Nest", "Toolpath", "G-code"] {
        assert!(!in_strip(&h, l).is_empty(), "{l} is in the strip");
    }
}

/// The floating layout keeps the classic ribbon's density (its tabs move into the top bar, the
/// groups are the same): at 100 % in 1400 points the 3D Model and Assembly tabs fit with no menu,
/// in the smallest window (1280 x 720) and at 150 % and 200 % every button is in the ribbon or in
/// "More buttons", groups whole, nothing cut, the pinned group there.
#[test]
fn the_floating_layout_keeps_the_ribbon_rules() {
    LAYOUT.set(sf_gui::theme::Layout::Floating);
    assert_eq!(check_tab(Kind::Part, "3D Model", 1.0, 1400.0), 0);
    assert_eq!(check_tab(Kind::Assembly, "Assembly", 1.0, 1400.0), 0);
    for scale in [1.0_f32, 1.5, 2.0] {
        for (kind, tab) in [
            (Kind::Part, "3D Model"),
            (Kind::Part, "Manage"),
            (Kind::Part, "View"),
            (Kind::Part, "Sketch"),
            (Kind::Assembly, "Assembly"),
        ] {
            check_layout(kind, tab, scale, 1280.0, 720.0);
        }
    }
    // the menu folds the same groups as the classic layout's, in the same order
    for scale in [1.5_f32, 2.0] {
        LAYOUT.set(sf_gui::theme::Layout::Floating);
        let f = check_layout(Kind::Part, "3D Model", scale, 1280.0, 720.0);
        LAYOUT.set(sf_gui::theme::Layout::Classic);
        let c = check_layout(Kind::Part, "3D Model", scale, 1280.0, 720.0);
        assert_eq!(
            f, c,
            "x{scale}: as many buttons in the menu in both layouts"
        );
    }
}
