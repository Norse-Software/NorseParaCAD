#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The Home page's welcome additions: the name, the Quick start link that opens a short built-in
//! guide, the line about the tooltips and the middle button, in both themes and at 100 % and
//! 150 %; the link has a tip that a real middle press opens. Real pointer events.

use eframe::egui;
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::home::{QUICK_START, TIP_LINE};
use sf_gui::shell::Shell;
use sf_gui::tips::tip;

fn window(dark: bool, scale: f32) -> Harness<'static, App> {
    let d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.dark = dark;
    shell.ui_scale = scale;
    shell.home = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(5);
    h
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(3);
}

#[test]
fn the_home_page_names_the_product_and_has_the_quick_start_link_and_the_tooltip_line() {
    for dark in [false, true] {
        for scale in [1.0, 1.5] {
            let mut h = window(dark, scale);
            h.get_by_label("Norse ParaCAD");
            h.get_by_label(TIP_LINE);
            for b in ["Open...", "New Part"] {
                h.get_by_role_and_label(Role::Button, b);
            }
            assert!(h.query_by_label("Quick start").is_some());
            let link = h.get_by_role_and_label(Role::Button, "Quick start").rect();
            click(&mut h, link.center());
            for (head, text) in QUICK_START {
                h.get_by_label(head);
                h.get_by_label(text);
            }
            // the link again puts it away
            click(&mut h, link.center());
            assert!(
                h.query_by_label(QUICK_START[0].0).is_none(),
                "dark {dark} x{scale}"
            );
        }
    }
}

#[test]
fn the_quick_start_link_has_a_tip_that_a_middle_press_opens() {
    let mut h = window(false, 1.0);
    let (short, long) = tip("home:Quick start").unwrap();
    let at = h
        .get_by_role_and_label(Role::Button, "Quick start")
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
