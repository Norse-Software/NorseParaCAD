#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The probe's panels through egui's test harness and its accessibility tree: the structure of
//! the old program's part screen, a name for every button and tree row, 1000 tree nodes, the
//! keyboard reaching the ribbon, the tree and the view, text with æ, ø and å, shortcuts,
//! context menus and docking. No GPU: the 3D view is only a widget here.

use std::path::PathBuf;
use std::sync::OnceLock;

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs;
use sf_gui::shell::Shell;

fn docs_once() -> &'static Vec<docs::Doc> {
    // meshing the excavator takes a moment: once for all tests, and each test gets its own copy
    static CELL: OnceLock<Vec<docs::Doc>> = OnceLock::new();
    CELL.get_or_init(|| docs::open_all(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")))
}

fn fresh_docs() -> Vec<docs::Doc> {
    docs_once()
        .iter()
        .map(|d| docs::Doc::new(&d.title, d.kind, d.bodies.clone(), d.nodes.clone()))
        .collect()
}

fn harness(active: usize) -> Harness<'static, App> {
    let mut app = App::new(Shell::new(fresh_docs()));
    app.shell.active = active;
    Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), app)
}

/// Open the properties panel the way a person does: the View tab, then its button.
fn open_properties(h: &mut Harness<'static, App>) {
    let was = h.state().shell.ribbon_tab;
    h.state_mut().shell.ribbon_tab = 4;
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Properties panel")
        .click();
    h.run();
    h.state_mut().shell.ribbon_tab = was;
    h.run();
    h.step();
    h.step();
}

#[test]
fn the_ribbon_has_the_structure_of_the_old_programs_part_screen() {
    let mut h = harness(1);
    h.run();
    for tab in ["File", "3D Model", "Inspect", "Manage", "View"] {
        h.get_by_label(tab);
    }
    // the groups and buttons of the 3D Model tab as the old screenshot shows them
    for group in ["Sketch", "Create", "Modify", "Work Features", "Pattern"] {
        h.get_by_label(group);
    }
    for button in [
        "Start 2D Sketch",
        "Extrude",
        "Revolve",
        "Sweep",
        "Loft",
        "Import",
        "Box",
        "Cylinder",
        "Sphere",
        "Hole",
        "Fillet",
        "Chamfer",
        "Shell",
        "Move Body",
        "Plane",
        "Rectangular Pattern",
        "Circular Pattern",
        "Mirror",
    ] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, button);
    }
    // the quick-access row
    for name in [
        "New",
        "Open",
        "Save",
        "Undo",
        "Redo",
        "Fit",
        "Material",
        "Appearance",
    ] {
        h.get_by_role_and_label(egui::accesskit::Role::Button, name);
    }
    // the tree of the same part
    for row in [
        "Bucket",
        "Origin",
        "XY Plane (hidden)",
        "XZ Plane (hidden)",
        "YZ Plane (hidden)",
        "Bucket Section1",
        "Bucket Section",
        "Bucket Pocket1",
        "Bucket Pocket",
        "Ear Plate1",
        "Ear Plate",
        "Pin Bores1",
        "Pin Bores",
        "End of Part",
    ] {
        h.get_by_label(row);
    }
    // document tabs, the property panel and the status bar
    for t in [
        "Home",
        "Excavator.adat",
        "Bucket.pdat",
        "Stress.pdat",
        "Part1.pdat",
    ] {
        assert!(h.query_all_by_label(t).count() >= 1, "document tab {t}");
    }
    h.get_by_label("Ready");
}

#[test]
fn every_button_and_every_tree_row_has_a_name() {
    for active in [0, 1] {
        let mut h = harness(active);
        h.run();
        for tab in 0..5 {
            h.state_mut().shell.ribbon_tab = tab;
            h.run();
            let buttons: Vec<_> = h.query_all_by_role(egui::accesskit::Role::Button).collect();
            assert!(
                buttons.len() > 8,
                "tab {tab}: only {} buttons",
                buttons.len()
            );
            for b in buttons {
                let name = b.accesskit_node().label().unwrap_or_default();
                assert!(
                    !name.trim().is_empty(),
                    "tab {tab}: a button with no name: {:?}",
                    b.accesskit_node()
                );
                // an icon glyph alone is not a name
                assert!(
                    name.chars().any(char::is_alphanumeric),
                    "tab {tab}: the name {name:?} has no letters"
                );
            }
        }
    }
}

#[test]
fn a_tree_of_a_thousand_nodes_is_shown_by_its_visible_rows_and_folds() {
    let mut h = harness(2);
    h.run();
    assert_eq!(h.state().shell.docs[2].nodes.len(), 1000);
    assert_eq!(h.state().shell.docs[2].visible_rows().len(), 1000);
    // only the rows in view are made into widgets
    let shown = h
        .query_all_by_role(egui::accesskit::Role::Button)
        .filter(|b| {
            b.accesskit_node()
                .label()
                .is_some_and(|l| l.starts_with("Collapse") || l.starts_with("Expand"))
        })
        .count();
    assert!(shown < 40, "{shown} fold buttons are alive at once");
    // folding a group takes its ninety-nine features out of the list
    h.get_by_label("Collapse Group 0").click();
    h.run();
    assert_eq!(h.state().shell.docs[2].visible_rows().len(), 1000 - 99);
    h.get_by_label("Expand Group 0").click();
    h.run();
    assert_eq!(h.state().shell.docs[2].visible_rows().len(), 1000);
    // a frame with the tree costs little
    let t = std::time::Instant::now();
    for _ in 0..100 {
        h.step();
    }
    println!(
        "1000-node tree: {:.3} ms per frame (harness included)",
        t.elapsed().as_secs_f64() * 10.0
    );
}

#[test]
fn clicking_a_tree_row_selects_its_body_and_fills_the_property_grid() {
    let mut h = harness(0);
    h.run();
    open_properties(&mut h);
    h.get_by_label("House:1").click();
    h.run();
    let sel = h.state().shell.docs[0].selected;
    let name = sel.and_then(|(b, _)| h.state().shell.docs[0].body(b).map(|b| b.name.clone()));
    assert_eq!(name.as_deref(), Some("House:1"));
    h.get_by_label("whole body");
    h.get_by_label("Faces");
    h.get_by_label("Size Z");
}

#[test]
fn the_context_menu_hides_and_shows_a_body() {
    let mut h = harness(0);
    h.run();
    h.get_by_label("Seat:1").click_secondary();
    h.run();
    h.get_by_label("Hide").click();
    h.run();
    assert!(h.state().shell.docs[0].hidden.len() == 1);
    h.get_by_label("Seat:1 (hidden)").click_secondary();
    h.run();
    h.get_by_label("Show").click();
    h.run();
    assert!(h.state().shell.docs[0].hidden.is_empty());
}

#[test]
fn the_keyboard_alone_reaches_the_ribbon_the_tree_and_the_view() {
    let mut h = harness(0);
    h.run();
    open_properties(&mut h);
    let mut seen: Vec<String> = Vec::new();
    for _ in 0..140 {
        h.key_press(egui::Key::Tab);
        h.run();
        if let Some(n) = h.query_by(|n| n.is_focused()) {
            let node = n.accesskit_node();
            seen.push(node.label().unwrap_or_default().to_string());
        }
    }
    let has = |s: &str| seen.iter().any(|x| x == s);
    assert!(has("New") && has("Place"), "the ribbon: {seen:?}");
    assert!(has("Track Frame:1") || has("House:1"), "the tree: {seen:?}");
    assert!(has("3D view"), "the view: {seen:?}");
    assert!(has("Comment"), "the property panel: {seen:?}");
}

#[test]
fn text_with_norwegian_letters_goes_into_a_field_as_typed() {
    let mut h = harness(0);
    h.run();
    open_properties(&mut h);
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Comment")
        .focus();
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Comment")
        .type_text("Bøtte, Åse og Ærlig: æøå ÆØÅ 1 234,5 mm");
    h.run();
    assert_eq!(
        h.state().shell.docs[0].comment,
        "Bøtte, Åse og Ærlig: æøå ÆØÅ 1 234,5 mm"
    );
}

#[test]
fn shortcuts_change_the_theme_and_the_view() {
    let mut h = harness(0);
    h.run();
    assert!(h.state().shell.dark);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::T);
    h.run();
    assert!(!h.state().shell.dark, "Ctrl+T toggles the theme");
    h.key_press(egui::Key::Num1);
    h.run();
    let d = h.state().shell.docs[0].camera.towards_eye();
    assert!(
        (d[1] + 1.0).abs() < 1e-9 && d[0].abs() < 1e-9,
        "1 looks from the front: {d:?}"
    );
    h.key_press(egui::Key::Num2);
    h.run();
    let d = h.state().shell.docs[0].camera.towards_eye();
    assert!((d[2] - 1.0).abs() < 1e-9, "2 looks from above: {d:?}");
    // a ribbon button for the same
    h.state_mut().shell.ribbon_tab = 4;
    h.run();
    h.get_by_label("Right").click();
    h.run();
    let d = h.state().shell.docs[0].camera.towards_eye();
    assert!((d[0] - 1.0).abs() < 1e-9, "{d:?}");
    h.get_by_label("Dark theme").click();
    h.run();
    assert!(h.state().shell.dark);
}

#[test]
fn a_click_on_a_document_tab_shows_that_document() {
    let mut h = harness(0);
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Bucket.pdat")
        .click();
    h.run();
    assert_eq!(h.state().shell.active, 1);
    h.get_by_label("Bucket Section1");
}

#[test]
fn the_dock_holds_the_model_and_the_view_and_the_properties_come_when_asked_for() {
    let mut h = harness(0);
    h.run();
    let leaves = |h: &Harness<'static, App>| -> Vec<usize> {
        h.state()
            .dock
            .iter_all_nodes()
            .filter_map(|(_, n)| n.tabs().map(<[_]>::len))
            .collect()
    };
    assert_eq!(
        leaves(&h),
        vec![1, 1],
        "the model and the view, as in the old program's screen"
    );
    open_properties(&mut h);
    assert_eq!(leaves(&h).iter().sum::<usize>(), 3);
    // asking again takes it away
    h.state_mut().shell.ribbon_tab = 4;
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Properties panel")
        .click();
    h.run();
    assert_eq!(leaves(&h).iter().sum::<usize>(), 2);
}

#[test]
fn every_icon_a_button_asks_for_is_in_the_set() {
    let mut names: Vec<&str> = Vec::new();
    for assembly in [false, true] {
        for tab in sf_gui::ribbon::tabs_for(assembly) {
            for g in sf_gui::ribbon::groups(tab) {
                names.extend(g.items.iter().map(|i| i.icon));
            }
        }
    }
    names.extend([
        "new",
        "open",
        "save",
        "undo",
        "redo",
        "fit",
        "iso",
        "ortho",
        "grid",
        "measure",
        "material",
        "appearance",
        "home",
        "zoom",
        "search",
        "assembly",
        "feature",
        "point",
        "plane",
        "extrude",
        "extrude_cut",
        "sketch",
        "hole",
        "rollback",
        "file",
        "box",
    ]);
    // in the set: a house icon (`sf_icons::house`, painted first) or, for a name the house set
    // has none for yet, the old drawing (`sf_icons::set`)
    let missing: Vec<&&str> = names
        .iter()
        .filter(|n| sf_icons::house::source(n).is_none())
        .collect();
    assert!(missing.is_empty(), "no such icon: {missing:?}");
}

#[test]
fn the_sizes_keep_the_old_programs_proportions_to_its_text() {
    use sf_gui::icons::size;
    // the old stylesheet had text 12, ribbon captions 11, group names 10; found too small
    // (26 Oct 2026, docs/UI-CRISP.md), so the text is 13.5, 12 and 11. The icons and the boxes are
    // still the old program's: large icons 26 in a button 68 high, small icons 17 in a row 20
    // high, quick-access icons 16.
    assert_eq!((size::TEXT, size::CAPTION, size::GROUP), (13.5, 12.0, 11.0));
    assert_eq!((size::BIG, size::LARGE_BUTTON_HEIGHT), (26.0, 68.0));
    assert_eq!(
        (size::SMALL, size::SMALL_BUTTON_HEIGHT, size::QUICK),
        (17.0, 20.0, 16.0)
    );
    // two lines of caption still fit under a large icon in its button
    const {
        assert!(
            6.0 + size::BIG + 3.0 + size::CAPTION * 2.5 <= size::LARGE_BUTTON_HEIGHT,
            "two caption lines under the icon"
        );
    }
}

/// The size of a button in points, and in screen pixels.
fn bounds_of(h: &Harness<'static, App>, label: &str) -> (f32, f32) {
    let r = h
        .get_by_role_and_label(egui::accesskit::Role::Button, label)
        .rect();
    (r.width(), r.height())
}

fn pixels(h: &Harness<'static, App>, label: &str) -> (f32, f32) {
    let ppp = h.ctx.pixels_per_point();
    let (w, hh) = bounds_of(h, label);
    (w * ppp, hh * ppp)
}

#[test]
fn a_large_button_is_one_box_that_holds_the_icon_and_the_text_under_it() {
    use sf_gui::icons::size;
    let mut h = harness(1);
    h.run();
    let (w, hgt) = bounds_of(&h, "Extrude");
    // one widget, as high as the old program's: the highlight is this box, so it takes in the text
    assert!((hgt - size::LARGE_BUTTON_HEIGHT).abs() < 1.5, "{hgt}");
    assert!(w >= size::BIG + 20.0);
    // a small button is a row of the old height
    let (_, small) = bounds_of(&h, "Sweep");
    assert!((small - size::SMALL_BUTTON_HEIGHT).abs() < 1.5, "{small}");
    // two lines of text under the icon fit in the box
    let (_, two_lines) = bounds_of(&h, "Start 2D Sketch");
    assert!((two_lines - size::LARGE_BUTTON_HEIGHT).abs() < 1.5);
}

#[test]
fn at_two_hundred_per_cent_every_size_is_twice_as_big_and_the_proportions_are_kept() {
    let mut h = harness(1);
    h.run();
    let one = (pixels(&h, "Extrude"), pixels(&h, "Sweep"));
    h.state_mut().shell.set_scale(2.0);
    h.run();
    h.run();
    assert!(
        (h.ctx.pixels_per_point() - 2.0).abs() < 1e-3,
        "{}",
        h.ctx.pixels_per_point()
    );
    let two = (pixels(&h, "Extrude"), pixels(&h, "Sweep"));
    assert!(
        (two.0.1 / one.0.1 - 2.0).abs() < 0.03,
        "a large button: {} then {}",
        one.0.1,
        two.0.1
    );
    assert!(
        (two.0.0 / one.0.0 - 2.0).abs() < 0.05,
        "its width: {} then {}",
        one.0.0,
        two.0.0
    );
    assert!(
        (two.1.1 / one.1.1 - 2.0).abs() < 0.05,
        "a small button: {} then {}",
        one.1.1,
        two.1.1
    );
    // the proportion of large to small is the same
    assert!(((one.0.1 / one.1.1) - (two.0.1 / two.1.1)).abs() < 0.2);
    // the steps: 100 to 200 per cent, and no further
    use sf_gui::shell::next_scale;
    assert_eq!(next_scale(1.0, 1), 1.1);
    assert_eq!(next_scale(2.0, 1), 2.0);
    assert_eq!(next_scale(1.0, -1), 1.0);
    let mut z = 1.0;
    let mut seen = vec![z];
    for _ in 0..8 {
        z = next_scale(z, 1);
        seen.push(z);
    }
    assert_eq!(seen[..6], [1.0, 1.1, 1.25, 1.5, 1.75, 2.0]);
    // the interface can be made bigger with the buttons too, and Ctrl and plus
    h.state_mut().shell.set_scale(1.0);
    h.run();
    h.state_mut().shell.ribbon_tab = 4;
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Bigger")
        .click();
    h.run();
    assert!((h.state().shell.ui_scale - 1.1).abs() < 1e-6);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Reset size")
        .click();
    h.run();
    assert!((h.state().shell.ui_scale - 1.0).abs() < 1e-6);
}

#[test]
fn the_ribbon_is_still_all_there_when_the_window_is_too_narrow_for_it() {
    let mut h = harness(1);
    h.state_mut().shell.set_scale(2.0);
    h.set_size(egui::vec2(700.0, 500.0));
    h.run();
    h.run();
    // the groups that do not fit are not half drawn: they are in the menu, which opens inside
    // the window, and every button can be reached there
    h.get_by_role_and_label(egui::accesskit::Role::Button, "More buttons")
        .click();
    h.run();
    let right = h.ctx.content_rect().right();
    for label in ["Extrude", "Weld", "Mirror"] {
        let r = h
            .get_by_role_and_label(egui::accesskit::Role::Button, label)
            .rect();
        assert!(
            r.min.x >= 0.0 && r.max.x <= right,
            "{label}: {r:?} of {right}"
        );
    }
}

#[test]
fn the_basic_edition_hides_what_only_industry_uses_and_the_full_one_has_all_of_it() {
    use sf_gui::ribbon::Edition;
    let mut h = harness(1);
    h.run();
    let has = |h: &Harness<'static, App>, label: &str| {
        h.query_by_role_and_label(egui::accesskit::Role::Button, label)
            .is_some()
    };
    for l in ["Flange", "Bend", "Unfold", "Weld"] {
        assert!(has(&h, l), "{l} in the full edition");
    }
    h.state_mut().shell.edition = Edition::Basic;
    h.run();
    for l in ["Flange", "Bend", "Unfold", "Weld"] {
        assert!(!has(&h, l), "{l} is for industry");
    }
    // everything an ordinary person uses is still there
    for l in ["Extrude", "Revolve", "Hole", "Fillet", "Plane", "Mirror"] {
        assert!(has(&h, l), "{l} stays");
    }
    h.state_mut().shell.ribbon_tab = 3;
    h.run();
    assert!(!has(&h, "G-code") && !has(&h, "Toolpath") && !has(&h, "Nest"));
    assert!(has(&h, "Parameters") && has(&h, "Dimension"));
    // the View tab has the switch
    h.state_mut().shell.ribbon_tab = 4;
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Edition")
        .click();
    h.run();
    assert_eq!(h.state().shell.edition, Edition::Full);
    h.state_mut().shell.ribbon_tab = 3;
    h.run();
    assert!(has(&h, "G-code"));
}

#[test]
fn every_group_in_the_ribbon_has_a_name_a_screen_reader_can_read() {
    let mut h = harness(1);
    h.run();
    for g in ["Sketch", "Create", "Modify", "Work Features", "Pattern"] {
        assert!(h.query_all_by_label(g).count() >= 1, "{g}");
    }
}

// ---------------------------------------------------------------------------- the view cube

use sf_nav::nav::Nav;
use sf_nav::overlay::{BUTTONS, Button};
use sf_viewport::{OrbitCamera, Step};

fn view_rect(h: &Harness<'static, App>, doc: usize) -> egui::Rect {
    h.state().shell.viewport_rects[&doc]
}

fn camera(h: &Harness<'static, App>, doc: usize) -> OrbitCamera {
    h.state().shell.docs[doc].camera
}

fn same_view(a: &OrbitCamera, b: &OrbitCamera) -> bool {
    (0..3).all(|i| (a.towards[i] - b.towards[i]).abs() < 1e-6 && (a.up[i] - b.up[i]).abs() < 1e-6)
}

#[test]
fn all_nine_buttons_round_the_cube_are_there_with_the_old_programs_words() {
    let mut h = harness(1);
    h.run();
    for b in BUTTONS {
        h.get_by_role_and_label(egui::accesskit::Role::Button, b.tip());
    }
}

#[test]
fn each_arrow_turns_the_view_forty_five_degrees_the_way_the_old_arrows_do() {
    for (b, step) in [
        (Button::YawLeft, Step::YawLeft),
        (Button::YawRight, Step::YawRight),
        (Button::PitchUp, Step::PitchUp),
        (Button::PitchDown, Step::PitchDown),
        (Button::RollCw, Step::RollCw),
        (Button::RollCcw, Step::RollCcw),
    ] {
        let mut h = harness(1);
        h.run();
        let before = camera(&h, 1);
        let about = h.state().shell.docs[1]
            .bounds
            .map_or(before.target, |(lo, hi)| {
                [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)
            });
        h.get_by_role_and_label(egui::accesskit::Role::Button, b.tip())
            .click();
        h.run_steps(60);
        let want = before.stepped(step, 45.0, about);
        assert!(same_view(&camera(&h, 1), &want), "{b:?}");
        assert!(h.state().shell.moves.is_empty(), "{b:?}: the move is over");
    }
}

#[test]
fn the_far_side_button_turns_the_view_half_way_round_and_the_house_goes_to_the_isometric_view() {
    let mut h = harness(1);
    h.run();
    let before = camera(&h, 1);
    h.get_by_role_and_label(egui::accesskit::Role::Button, Button::Reverse.tip())
        .click();
    h.run_steps(60);
    let after = camera(&h, 1);
    let dot: f64 = (0..3).map(|i| after.towards[i] * before.towards[i]).sum();
    // from the far side: the eye is on the other side of the part, which is round the middle of
    // its box and not the middle of the view
    assert!(dot < 0.99, "the view moved: {dot}");
    h.get_by_role_and_label(egui::accesskit::Role::Button, Button::Home.tip())
        .click();
    h.run_steps(60);
    let after = camera(&h, 1);
    let iso = 1.0 / 3f64.sqrt();
    for (c, w) in after.towards.iter().zip([iso, -iso, iso]) {
        assert!((c - w).abs() < 1e-9, "{:?}", after.towards);
    }
}

#[test]
fn a_click_on_the_cube_looks_from_the_facet_under_the_pointer_and_a_drag_turns_the_view() {
    let mut h = harness(1);
    h.run();
    let rect = view_rect(&h, 1);
    let centre = egui::pos2(rect.right() - 85.0, rect.top() + 85.0);
    // what the cube says is under its middle
    let cam = camera(&h, 1);
    let nav = Nav::default();
    let facet = nav
        .hover(
            &cam,
            f64::from(rect.width()),
            85.0_f64.mul_add(0.0, f64::from(rect.width()) - 85.0),
            85.0,
        )
        .facet
        .map(|f| nav.facets[f].dir)
        .expect("a facet in the middle of the cube");
    h.hover_at(centre);
    h.step();
    h.drag_at(centre);
    h.step();
    h.drop_at(centre);
    h.run_steps(60);
    let after = camera(&h, 1);
    let n = facet.map(f64::from);
    let len = n.iter().map(|c| c * c).sum::<f64>().sqrt();
    for (t, c) in after.towards.iter().zip(n) {
        assert!((t - c / len).abs() < 1e-9, "{facet:?}: {:?}", after.towards);
    }
    // a drag turns the view and does not choose a facet
    let before = camera(&h, 1);
    h.hover_at(centre);
    h.step();
    h.drag_at(centre);
    h.step();
    h.hover_at(centre + egui::vec2(20.0, 0.0));
    h.step();
    h.hover_at(centre + egui::vec2(30.0, 0.0));
    h.step();
    let during = camera(&h, 1);
    assert!(
        !same_view(&before, &during),
        "the view turned while dragging"
    );
    // four times as far as the pointer went, round the middle of the part, from where the press
    // began: nothing else (no turntable) has touched the camera
    let size = [f64::from(rect.width()), f64::from(rect.height())];
    let from = [f64::from(rect.width()) - 85.0, 85.0];
    let about = h.state().shell.docs[1]
        .bounds
        .map_or(before.target, |(lo, hi)| {
            [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0)
        });
    let want = before.trackball(from, [from[0] + 4.0 * 30.0, from[1]], size, about);
    assert!(
        same_view(&during, &want),
        "{:?} vs {:?}",
        during.towards,
        want.towards
    );
    h.drop_at(centre + egui::vec2(30.0, 0.0));
    h.run_steps(60);
    assert!(
        !same_view(&before, &camera(&h, 1)),
        "and it stays where it was let go"
    );
    assert!(
        h.state().shell.moves.is_empty(),
        "no move to a facet follows a drag"
    );
}

#[test]
fn the_right_button_turns_the_model_like_a_trackball() {
    let mut h = harness(1);
    h.run();
    let rect = view_rect(&h, 1);
    let start = rect.center();
    let before = camera(&h, 1);
    h.event(egui::Event::PointerMoved(start));
    h.step();
    h.event(egui::Event::PointerButton {
        pos: start,
        button: egui::PointerButton::Secondary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    let to = start + egui::vec2(60.0, 0.0);
    h.event(egui::Event::PointerMoved(to));
    h.step();
    h.event(egui::Event::PointerMoved(to + egui::vec2(1.0, 0.0)));
    h.step();
    let after = camera(&h, 1);
    assert!(!same_view(&before, &after));
    h.event(egui::Event::PointerButton {
        pos: to,
        button: egui::PointerButton::Secondary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
}

#[test]
fn a_button_round_the_cube_works_from_the_keyboard_or_a_screen_reader_too() {
    let mut h = harness(1);
    h.run();
    let before = camera(&h, 1);
    h.get_by_role_and_label(egui::accesskit::Role::Button, Button::YawRight.tip())
        .click_accesskit();
    h.run_steps(60);
    assert!(
        !same_view(&before, &camera(&h, 1)),
        "turned without a pointer"
    );
}

#[test]
fn the_third_round_button_opens_a_menu_that_sets_the_projection() {
    let mut h = harness(1);
    h.run();
    assert!(h.state().shell.docs[1].camera.perspective);
    h.get_by_role_and_label(egui::accesskit::Role::Button, Button::Menu.tip())
        .click();
    h.run_steps(5);
    h.get_by_label("Fit Selection");
    // the ribbon has an Orthographic of its own: the menu's is the one drawn last
    let item = h.get_all_by_label("Orthographic").last().unwrap();
    assert!(
        item.rect().top() > view_rect(&h, 1).top(),
        "it is the one in the menu, over the view"
    );
    item.click();
    h.run_steps(5);
    assert!(
        !h.state().shell.docs[1].camera.perspective,
        "orthographic now"
    );
    assert!(
        h.query_by_label("Fit Selection").is_none(),
        "the menu closes when something is chosen"
    );
    // and back, from the menu again
    h.get_by_role_and_label(egui::accesskit::Role::Button, Button::Menu.tip())
        .click();
    h.run_steps(5);
    h.get_all_by_label("Perspective").last().unwrap().click();
    h.run_steps(5);
    assert!(h.state().shell.docs[1].camera.perspective);
}

#[test]
fn a_press_on_the_cube_does_not_select_what_is_behind_it() {
    let mut h = harness(1);
    h.run();
    let rect = view_rect(&h, 1);
    let centre = egui::pos2(rect.right() - 85.0, rect.top() + 85.0);
    h.state_mut().shell.docs[1].select(None);
    // something is under the pointer as far as the picture goes (there is no GPU here to say
    // otherwise), so a press that fell through to the picture would select it
    let body = h.state().shell.docs[1].bodies[0].id;
    h.state_mut().shell.docs[1].hovered = Some((body, None));
    h.hover_at(centre);
    h.step();
    h.drag_at(centre);
    h.step();
    h.drop_at(centre);
    h.run_steps(60);
    assert!(h.state().shell.docs[1].selected.is_none());
}

// ---------------------------------------------------------------------------- the SpaceMouse

use sf_spacemouse::service::Message;

fn open_spacemouse_window(h: &mut Harness<'static, App>) {
    let was = h.state().shell.ribbon_tab;
    h.state_mut().shell.ribbon_tab = 4;
    h.run();
    h.get_by_role_and_label(egui::accesskit::Role::Button, "SpaceMouse")
        .click();
    h.run();
    h.state_mut().shell.ribbon_tab = was;
    h.run();
}

#[test]
fn a_move_of_the_puck_moves_the_camera_of_the_document_in_front_the_way_the_old_program_does() {
    let mut h = harness(1);
    h.run();
    let before = camera(&h, 1);
    let rect = view_rect(&h, 1);
    let aspect = f64::from(rect.width()) / f64::from(rect.height());
    let frame = [0.3, -0.2, 0.5, 0.1, -0.4, 0.25];
    h.state_mut().shell.handle_spacemouse(Message::Moved(frame));
    let s = h.state().shell.sm.settings();
    let mut want = before;
    let about = h.state().shell.docs[1]
        .bounds
        .map(|(lo, hi)| [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0));
    want.apply_puck(
        frame,
        [s.pan_speed, s.zoom_speed, s.rotate_speed],
        aspect,
        about,
    );
    let got = camera(&h, 1);
    assert!(same_view(&got, &want));
    assert!((got.distance - want.distance).abs() < 1e-9);
    for k in 0..3 {
        assert!((got.target[k] - want.target[k]).abs() < 1e-9);
    }
    assert!(!same_view(&got, &before), "it moved");
    // the other documents stayed where they were
    assert!(same_view(&camera(&h, 0), &OrbitCamera::default()));
}

#[test]
fn the_buttons_of_the_puck_that_mean_fit_all_fit_all_and_the_others_do_nothing() {
    let mut h = harness(1);
    h.run();
    h.state_mut().shell.docs[1].camera.distance = 5.0;
    h.state_mut().shell.handle_spacemouse(Message::Button(7));
    assert_eq!(camera(&h, 1).distance, 5.0);
    for b in [0, 1, 2, 31] {
        h.state_mut().shell.docs[1].camera.distance = 5.0;
        h.state_mut().shell.handle_spacemouse(Message::Button(b));
        assert!(camera(&h, 1).distance > 5.0, "button {b} fits all");
    }
}

#[test]
fn the_spacemouse_window_tunes_what_the_puck_does_and_says_what_is_connected() {
    let mut h = harness(1);
    h.run();
    open_spacemouse_window(&mut h);
    h.get_by_label_contains("No 3Dconnexion device found");
    h.state_mut().shell.handle_spacemouse(Message::Connected(
        "SpaceMouse Wireless, 2 HID interface(s)".into(),
    ));
    h.state_mut()
        .shell
        .handle_spacemouse(Message::Status("12 raw from dev0".into()));
    h.run();
    assert!(
        h.get_all_by_label_contains("12 raw from dev0").count() >= 1,
        "the window says what has arrived"
    );
    // the check boxes write the settings the service reads
    h.get_by_label("Dominant axis only (one motion at a time)")
        .click();
    h.get_by_label("Twist (Yaw)").click();
    h.run();
    let s = h.state().shell.sm.settings();
    assert!(s.dominant_axis && s.invert[5] && !s.invert[0]);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Reset")
        .click();
    h.run();
    assert_eq!(
        h.state().shell.sm.settings(),
        sf_spacemouse::settings::Settings::default()
    );
    // all six reverse boxes are there with the old words
    for (_, l) in sf_gui::mouse3d::AXIS_LABELS {
        h.get_by_label(l);
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Done")
        .click();
    h.run();
    assert!(
        h.query_by_label("Use the SpaceMouse to navigate").is_none(),
        "the window is closed"
    );
}

// ---------------------------------------------------------------------------- F10.1: panels

#[test]
fn the_tabs_of_the_panels_are_in_the_accessibility_tree_with_names() {
    let mut h = harness(1);
    h.run();
    for name in ["Model tab", "View tab"] {
        h.get_by_label(name);
    }
    open_properties(&mut h);
    h.get_by_label("Properties tab");
}

#[test]
fn a_change_of_the_interface_is_remembered_and_a_command_line_choice_is_not() {
    let path = std::env::temp_dir().join(format!("sf-gui-remember-{}.json", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let mut app = App::new(Shell::new(fresh_docs()));
    app.shell.settings_path = Some(path.clone());
    // a choice made on the command line: the window shows it, nothing is written
    app.shell.set_scale(2.0);
    app.forget_changes();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .build_ui_state(|ui, app: &mut App| app.draw(ui), app);
    h.run();
    assert!(
        !path.exists(),
        "the command line's choice is not remembered"
    );
    // a choice the person makes: written
    h.state_mut().shell.run_command("Light theme");
    h.run();
    let saved = sf_gui::settings::Settings::load(&path);
    assert!(!saved.dark, "the theme is remembered");
    assert_eq!(saved.ui_scale, 2.0, "and with it what the window shows");
    let _ = std::fs::remove_file(&path);
}
