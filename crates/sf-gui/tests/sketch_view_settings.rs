#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The sketch view choices (Show Grid, Snap to Grid, Free Colour) are kept between sketches and
//! between runs (the settings file), done with real pointer events (wave 7).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::settings::Settings;
use sf_gui::shell::Shell;
use sf_gui::tips::tip;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window(settings: Option<&Settings>) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-sketch-view-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    if let Some(s) = settings {
        shell.apply_settings(s);
    }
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

fn finish(h: &mut Harness<'static, App>) {
    press(h, "Finish Sketch");
    settle(h, "the sketch to end", |a| a.shell.sketch.is_none());
    h.run_steps(3);
}

fn flags(h: &Harness<'static, App>) -> (bool, bool, bool) {
    let e = h.state().shell.sketch.as_ref().unwrap();
    (e.snap_grid, e.show_grid, e.free_colour)
}

#[test]
fn free_colour_is_kept_for_the_next_sketch_and_the_view_choices_are_in_the_settings() {
    let mut h = window(None);
    start(&mut h);
    assert_eq!(flags(&h), (false, true, true), "the defaults");
    press(&mut h, "Free Colour");
    press(&mut h, "Snap to Grid");
    press(&mut h, "Show Grid");
    assert_eq!(flags(&h), (true, false, false));
    // what the shell would write
    let s = h.state().shell.settings();
    assert!(s.sketch_snap && !s.sketch_show_grid && !s.sketch_free_colour);
    finish(&mut h);
    start(&mut h);
    assert_eq!(flags(&h), (true, false, false), "the next sketch");
    // Free Colour on again is kept too
    press(&mut h, "Free Colour");
    assert!(h.state().shell.settings().sketch_free_colour);
    finish(&mut h);
    start(&mut h);
    assert!(flags(&h).2);
}

#[test]
fn the_choices_survive_a_restart_through_the_settings_file() {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("sf-sketch-view-set-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("gui.json");
    let mut h = window(None);
    start(&mut h);
    press(&mut h, "Free Colour");
    press(&mut h, "Snap to Grid");
    assert!(h.state().shell.settings().save(&path));
    // a new run reads the file and a new sketch opens as the person left it
    let loaded = Settings::load(&path);
    assert!(loaded.sketch_snap && loaded.sketch_show_grid && !loaded.sketch_free_colour);
    let mut h2 = window(Some(&loaded));
    start(&mut h2);
    assert_eq!(flags(&h2), (true, true, false));
}

#[test]
fn free_colour_still_has_its_short_tip_and_a_long_one_on_a_middle_press_that_says_it_is_kept() {
    let mut h = window(None);
    start(&mut h);
    for (label, key) in [
        ("Free Colour", "sketch:Free colour"),
        ("Snap to Grid", "sketch:Snap to grid"),
        ("Show Grid", "sketch:Show grid"),
    ] {
        let (short, long) = tip(key).unwrap();
        assert!(short.chars().count() <= 60 && long.chars().count() <= 330);
        assert!(long.contains("restart"), "{key}: {long}");
        assert!(long.matches(". ").count() < 4 && long.ends_with('.'));
        let at = h
            .get_all_by_role_and_label(egui::accesskit::Role::Button, label)
            .next()
            .unwrap()
            .rect()
            .center();
        h.hover_at(at);
        h.run_steps(4);
        h.get_by_label(short);
        for pressed in [true, false] {
            h.event(egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Middle,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
        }
        h.run_steps(4);
        h.get_by_label(long);
    }
    // the middle presses did not toggle anything
    assert_eq!(flags(&h), (false, true, true));
}
