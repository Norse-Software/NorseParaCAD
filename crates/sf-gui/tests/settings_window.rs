#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Settings window on small and large screens.
//!
//! Why a button stopped working (1000 px high, 150 %): the screen is then 1000 / 1.5 = 667
//! points high, and the window was taller than that. `egui` keeps a window that is kept to a
//! rectangle (`constrain_to`) inside it by moving it, never by making it smaller: a window taller
//! than the screen starts at (or even above) its top and runs out at the bottom. Its layer is clipped to the
//! screen and a widget can only be hit where it is on the screen, so the controls past the bottom
//! (the SpaceMouse button, under the list of keys) were neither shown nor clickable. The first
//! test shows this with a bare `egui` window; the others check that the Settings window (its
//! sections scroll, the window is at most 85 % of the screen) has every control within reach.

use eframe::egui::{self, accesskit::Role};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::settings::{SECTIONS, Settings};
use sf_gui::settingsui::{EXTRA_KEY_ROWS_ID, MAX_SHARE, scroll_rect, scroll_room_of, window_rect};
use sf_gui::shell::Shell;
use sf_gui::shortcuts::{ACTIONS, Combo};

// ------------------------------------------------------------------ the cause, in bare egui

/// A window with a button under 700 points of other content, kept to the screen, at 150 %
/// in a window 1000 px high; `scroll` puts the content in a scrolled part 400 points high.
fn bare(scroll: bool) -> Harness<'static, bool> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(
            move |ui, clicked: &mut bool| {
                let ctx = ui.ctx().clone();
                ctx.set_zoom_factor(1.5);
                let content = |ui: &mut egui::Ui, clicked: &mut bool| {
                    ui.add_space(700.0);
                    if ui.button("Under the rest").clicked() {
                        *clicked = true;
                    }
                };
                egui::Window::new("Tall")
                    .constrain_to(ctx.content_rect())
                    .show(&ctx, |ui| {
                        if scroll {
                            egui::ScrollArea::vertical()
                                .max_height(400.0)
                                .show(ui, |ui| content(ui, clicked));
                        } else {
                            content(ui, clicked);
                        }
                    });
            },
            false,
        );
    h.run_steps(5);
    h
}

#[test]
fn a_window_taller_than_the_screen_is_moved_not_shrunk_and_what_runs_out_cannot_be_clicked() {
    let mut h = bare(false);
    let screen = h.ctx.content_rect();
    assert!((screen.height() - 1000.0 / 1.5).abs() < 0.5, "{screen:?}");
    let b = h
        .get_by_role_and_label(Role::Button, "Under the rest")
        .rect();
    assert!(
        b.top() > screen.bottom(),
        "the button is under the bottom of the screen: {b:?} {screen:?}"
    );
    h.get_by_role_and_label(Role::Button, "Under the rest")
        .click();
    h.run_steps(3);
    assert!(!*h.state(), "a click past the screen reaches nothing");
    // the same content in a scrolled part: scrolled to, it is on the screen and is clicked
    let mut h = bare(true);
    h.get_by_role_and_label(Role::Button, "Under the rest")
        .scroll_to_me();
    h.run_steps(8);
    let b = h
        .get_by_role_and_label(Role::Button, "Under the rest")
        .rect();
    assert!(h.ctx.content_rect().contains_rect(b), "{b:?}");
    h.get_by_role_and_label(Role::Button, "Under the rest")
        .click();
    h.run_steps(3);
    assert!(*h.state());
}

// ------------------------------------------------------------------ the Settings window

fn window(height: f32, scale: f32, sections: Option<&[(&str, bool)]>) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.settings_open = true;
    for (name, open) in sections.unwrap_or(&[]) {
        shell.settings_sections.set_open(name, *open);
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, height))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(8);
    h
}

fn all_open() -> Vec<(&'static str, bool)> {
    SECTIONS.iter().map(|s| (*s, true)).collect()
}

fn settings_rect(h: &Harness<'static, App>) -> egui::Rect {
    window_rect(&h.ctx).expect("the Settings window is drawn")
}

/// The window lies inside the screen and is at most `MAX_SHARE` of its height.
fn assert_fits(h: &Harness<'static, App>, what: &str) {
    let screen = h.ctx.content_rect();
    let w = settings_rect(h);
    assert!(
        screen.expand(0.5).contains_rect(w),
        "{what}: the window {w:?} is inside the screen {screen:?}"
    );
    assert!(
        w.height() <= screen.height() * MAX_SHARE + 1.0,
        "{what}: the window is {} high, the screen {}",
        w.height(),
        screen.height()
    );
}

/// Scroll the control to the front, check that it lies inside the window and the screen, and
/// click it.
fn reach_and_click(h: &mut Harness<'static, App>, role: Role, label: &str, what: &str) {
    h.get_by_role_and_label(role, label).scroll_to_me();
    h.run_steps(8);
    let r = h.get_by_role_and_label(role, label).rect();
    let w = settings_rect(h);
    let screen = h.ctx.content_rect();
    assert!(
        w.expand(0.5).contains_rect(r) && screen.contains_rect(r),
        "{what}: {label} {r:?} is in the window {w:?} on the screen {screen:?}"
    );
    h.get_by_role_and_label(role, label).click();
    h.run_steps(3);
}

#[test]
fn the_settings_window_fits_every_screen_and_scale_and_every_control_can_be_clicked() {
    for height in [720.0, 900.0, 1000.0, 1440.0] {
        for scale in [1.0, 1.25, 1.5, 2.0] {
            let what = format!("{height} px at {:.0} %", scale * 100.0);
            // as it opens the first time (Keys closed) and with every section open
            let h = window(height, scale, None);
            assert_fits(&h, &format!("{what}, Keys closed"));
            let mut h = window(height, scale, Some(&all_open()));
            assert_fits(&h, &format!("{what}, all open"));
            let dark = h.state().shell.dark;
            reach_and_click(&mut h, Role::RadioButton, "Light theme setting", &what);
            assert!(!h.state().shell.dark, "{what}");
            reach_and_click(&mut h, Role::RadioButton, "Dark theme setting", &what);
            assert_eq!(h.state().shell.dark, dark, "{what}");
            let edges = h.state().shell.show_edges;
            reach_and_click(&mut h, Role::CheckBox, "Draw the edges of the model", &what);
            assert_ne!(h.state().shell.show_edges, edges, "{what}");
            let radial = h.state().shell.radial_menu;
            reach_and_click(&mut h, Role::CheckBox, "Radial quick menu", &what);
            assert_ne!(h.state().shell.radial_menu, radial, "{what}");
            reach_and_click(&mut h, Role::RadioButton, "Everyday tools only", &what);
            assert_eq!(
                h.state().shell.edition,
                sf_gui::ribbon::Edition::Basic,
                "{what}"
            );
            reach_and_click(&mut h, Role::RadioButton, "All the tools", &what);
            assert_eq!(
                h.state().shell.edition,
                sf_gui::ribbon::Edition::Full,
                "{what}"
            );
            let print = h.state().shell.show_print;
            reach_and_click(&mut h, Role::CheckBox, "Show Print (preview)", &what);
            assert_ne!(h.state().shell.show_print, print, "{what}");
            reach_and_click(&mut h, Role::CheckBox, "Show Print (preview)", &what);
            let agent = h.state().shell.agent_open;
            reach_and_click(&mut h, Role::CheckBox, "Show the agent panel", &what);
            assert_ne!(h.state().shell.agent_open, agent, "{what}");
            reach_and_click(&mut h, Role::CheckBox, "Show the agent panel", &what);
            assert_eq!(h.state().shell.agent_open, agent, "{what}");
            reach_and_click(&mut h, Role::Button, "SpaceMouse settings", &what);
            assert!(h.state().shell.sm.open, "{what}");
            h.state_mut().shell.sm.open = false;
            h.run_steps(2);
            for (action, label) in ACTIONS {
                let key = format!("Key for {label}");
                reach_and_click(&mut h, Role::Button, &key, &what);
                assert_eq!(h.state().shell.capturing, Some(action), "{what}: {key}");
                reach_and_click(&mut h, Role::Button, &key, &what);
                assert_eq!(h.state().shell.capturing, None, "{what}: {key}");
            }
            h.state_mut()
                .shell
                .keys
                .set("Fit", Combo::new(false, false, egui::Key::G))
                .unwrap();
            h.run_steps(2);
            reach_and_click(
                &mut h,
                Role::Button,
                "Reset the key for Fit the model in the view",
                &what,
            );
            assert!(h.state().shell.keys.is_default("Fit"), "{what}");
            h.state_mut()
                .shell
                .keys
                .set("Fit", Combo::new(false, false, egui::Key::G))
                .unwrap();
            h.run_steps(2);
            reach_and_click(&mut h, Role::Button, "Reset all keys", &what);
            assert!(h.state().shell.keys.is_default("Fit"), "{what}");
            // the slider and the list of cube styles are reached (not changed here)
            for (role, label) in [
                (Role::Slider, "Size of the interface"),
                (Role::ComboBox, "Navigation cube style"),
            ] {
                h.get_by_role_and_label(role, label).scroll_to_me();
                h.run_steps(8);
                let r = h.get_by_role_and_label(role, label).rect();
                assert!(
                    settings_rect(&h).expand(0.5).contains_rect(r),
                    "{what}: {label}"
                );
            }
            assert_fits(&h, &format!("{what}, after the clicks"));
        }
    }
}

#[test]
fn the_spacemouse_button_works_at_1000_px_and_150_percent_as_the_window_first_opens() {
    let mut h = window(1000.0, 1.5, None);
    // (as a person scrolls: the sections above it may push it under the fold)
    h.get_by_role_and_label(Role::Button, "SpaceMouse settings")
        .scroll_to_me();
    h.run_steps(8);
    h.get_by_role_and_label(Role::Button, "SpaceMouse settings")
        .click();
    h.run_steps(3);
    assert!(h.state().shell.sm.open);
}

#[test]
fn the_keys_are_closed_at_first_opened_by_their_header_and_that_is_remembered() {
    let mut h = window(1000.0, 1.0, None);
    let has = |h: &Harness<'static, App>, l: &str| h.query_all_by_label(l).next().is_some();
    assert!(!has(&h, "Key for New document"), "Keys is closed at first");
    assert!(has(&h, "Show Print (preview)") && has(&h, "SpaceMouse settings"));
    h.get_by_label("Keys").scroll_to_me();
    h.run_steps(8);
    h.get_by_label("Keys").click();
    h.run_steps(8);
    assert!(has(&h, "Key for New document"), "the header opens it");
    let saved = h.state().shell.settings();
    assert!(saved.sections.is_open("Keys"));
    // written to the file and read back
    let path = std::env::temp_dir()
        .join(format!("sf-gui-setwin-{}", std::process::id()))
        .join("gui.json");
    assert!(saved.save(&path));
    let back = Settings::load(&path);
    assert_eq!(back.sections, saved.sections);
    let mut other = Shell::new(vec![]);
    other.apply_settings(&back);
    assert!(other.settings_sections.is_open("Keys"));
    // and closed again by the header; the other sections close the same way
    h.get_by_label("Keys").scroll_to_me();
    h.run_steps(8);
    h.get_by_label("Keys").click();
    h.run_steps(8);
    assert!(!has(&h, "Key for New document"));
    assert!(!h.state().shell.settings().sections.is_open("Keys"));
    h.get_by_label("Preview features").scroll_to_me();
    h.run_steps(8);
    h.get_by_label("Preview features").click();
    h.run_steps(8);
    assert!(!has(&h, "Show Print (preview)"));
    assert!(
        !h.state()
            .shell
            .settings_sections
            .is_open("Preview features")
    );
}

#[test]
fn thirty_rows_of_keys_scroll_and_do_not_make_the_window_taller_than_the_cap() {
    for (height, scale) in [(1440.0, 1.0), (1000.0, 1.5), (720.0, 2.0)] {
        let mut h = window(height, scale, Some(&all_open()));
        let screen = h.ctx.content_rect();
        let before = settings_rect(&h);
        let room = scroll_room_of(&h.ctx).unwrap();
        let extra = 30 - ACTIONS.len();
        h.ctx
            .data_mut(|d| d.insert_temp(egui::Id::new(EXTRA_KEY_ROWS_ID), extra));
        h.run_steps(8);
        let after = settings_rect(&h);
        assert_fits(&h, &format!("{height} at {scale}, 30 rows"));
        assert!(
            after.height() <= screen.height() * MAX_SHARE + 1.0,
            "{after:?} {screen:?}"
        );
        assert!(
            after.height() <= before.height().max(room + 200.0),
            "{before:?} {after:?}"
        );
        // the last made-up row is reached by scrolling
        let last = format!("Made-up action {extra}");
        h.get_by_label(&last).scroll_to_me();
        h.run_steps(8);
        let r = h.get_by_label(&last).rect();
        assert!(settings_rect(&h).contains_rect(r), "{last} {r:?}");
    }
}

// ------------------------------------------------------------------ text that fits

/// The Settings window at `width` x 1000 px with every section open.
fn wide(width: f32, scale: f32) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.settings_open = true;
    for (name, open) in all_open() {
        shell.settings_sections.set_open(name, open);
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(8);
    h
}

/// The one node with the text `label` (not the slider or list named after the label beside
/// it) that lies across the Settings window, scrolled to: its rect.
fn shown_in_settings(h: &mut Harness<'static, App>, label: &str, what: &str) -> egui::Rect {
    let w = settings_rect(h);
    // across the window, and not a button above it: the quick-access bar at the top of the
    // screen has an "Undo" button of its own, which since the wider wordmark of the rename
    // (1 Nov 2026) can stand over the window's width (a deliberate change of this filter; a text
    // of the window scrolled up out of sight is still found)
    let ours = move |n: &egui_kittest::Node<'_>| {
        let role = n.accesskit_node().role();
        (w.left()..=w.right()).contains(&n.rect().center().x)
            && !(role == Role::Button && n.rect().center().y < w.top())
            && !matches!(role, Role::Slider | Role::ComboBox)
    };
    let pick = |h: &Harness<'static, App>| {
        let found: Vec<_> = h.query_all_by_label(label).filter(ours).collect();
        assert_eq!(found.len(), 1, "{what}: one {label:?} in the window");
        found[0].rect()
    };
    pick(h);
    h.query_all_by_label(label)
        .find(ours)
        .unwrap()
        .scroll_to_me();
    h.run_steps(8);
    pick(h)
}

#[test]
fn every_text_of_the_settings_window_fits_its_room_at_100_to_150_percent() {
    let mut texts: Vec<(String, String)> = [
        ("How it looks", "How it looks"),
        ("Agent and menus", "Agent and menus"),
        ("Preview features", "Preview features"),
        ("3D mouse", "3D mouse"),
        ("Keys", "Keys"),
        ("Frost look setting", "Frost"),
        ("Navy look setting", "Navy"),
        ("Rose look setting", "Rose"),
        ("Dark theme setting", "Dark"),
        ("Light theme setting", "Light"),
        ("Size of the interface", "Size of the interface"),
        ("Draw the edges of the model", "Draw the edges of the model"),
        ("Navigation cube", "Navigation cube"),
        ("Show the agent panel", "Show the agent panel"),
        ("Radial quick menu", "Radial quick menu"),
        ("Tools", "Tools"),
        ("Everyday tools only", "Everyday tools"),
        ("All the tools", "Everything"),
        ("Show Print (preview)", "Show Print (preview)"),
        ("SpaceMouse settings", "SpaceMouse settings..."),
        ("Reset all keys", "Reset all keys"),
        (
            "Changes are kept for the next time.",
            "Changes are kept for the next time.",
        ),
    ]
    .iter()
    .map(|(a, b)| ((*a).to_owned(), (*b).to_owned()))
    .collect();
    for (action, label) in ACTIONS {
        texts.push((label.to_owned(), label.to_owned()));
        let key = sf_gui::shortcuts::default_for(action).unwrap().text();
        texts.push((format!("Key for {label}"), key));
        texts.push((format!("Reset the key for {label}"), "Reset".to_owned()));
    }
    for width in [1000.0, 1400.0] {
        for scale in [1.0, 1.1, 1.25, 1.5] {
            let what = format!("{width} px wide at {:.0} %", scale * 100.0);
            let mut h = wide(width, scale);
            let body = h.ctx.global_style().text_styles[&egui::TextStyle::Body].clone();
            let row = body.size * 1.6;
            for (name, text) in &texts {
                let r = shown_in_settings(&mut h, name, &what);
                // what is in the sections is seen in the scrolled part, the footer in the window
                let room = if name.starts_with("Changes are kept") {
                    settings_rect(&h)
                } else {
                    scroll_rect(&h.ctx).expect("the scrolled part is drawn")
                };
                assert!(
                    room.expand(0.5).contains_rect(r),
                    "{what}: {name:?} {r:?} is inside {room:?} (not clipped)"
                );
                let need = h.ctx.fonts_mut(|f| {
                    f.layout_no_wrap(text.clone(), body.clone(), egui::Color32::WHITE)
                        .size()
                        .x
                });
                assert!(
                    r.width() + 0.5 >= need || r.height() > row,
                    "{what}: {name:?} is {} wide, its text needs {need} (cut short)",
                    r.width()
                );
            }
            // and nothing in the window is shortened with an ellipsis
            let win = settings_rect(&h);
            let cut: Vec<String> = h
                .query_all_by_label_contains("\u{2026}")
                .filter(|n| win.intersects(n.rect()))
                .map(|n| format!("{:?}", n.rect()))
                .collect();
            assert!(cut.is_empty(), "{what}: shortened texts at {cut:?}");
        }
    }
}

/// The labelled rows of "How it looks" share one grid: the segmented controls start at one edge.
#[test]
fn the_look_mode_and_layout_rows_start_at_one_edge() {
    let h = window(900.0, 1.0, Some(&all_open()));
    let left = |name: &str| {
        h.get_by_role_and_label(Role::RadioButton, name)
            .rect()
            .left()
    };
    let x = left("Frost look setting");
    assert!((left("Dark theme setting") - x).abs() < 0.5);
    assert!((left("Classic layout setting") - x).abs() < 0.5);
}
