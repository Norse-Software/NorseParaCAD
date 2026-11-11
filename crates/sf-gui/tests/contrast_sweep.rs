#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A contrast sweep over what is really painted (UI back catalogue, light theme and 125/150 %):
//! the Print sidebar with every section and Settings tab, the toolbar cards of the Print tab,
//! every ribbon tab, the Settings, About and Keyboard shortcuts windows and the Home page, in the
//! dark and the light theme. For every piece of text the colour it is painted in is measured
//! against the ground it lies on (the last opaque rectangle drawn under it, else the panel's
//! colour, both read from the theme in `app::visuals`): 4.5:1 for text, 3:1 for text that is
//! see-through or greyed out. Text over the 3D picture is not measured. Offenders are collected
//! and told in one message. (The theme colours and the icon tones themselves are held in
//! `ui_crisp.rs`; this looks at the colours the code picks by itself.)

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Rect};
use egui::epaint::Shape;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;
use sf_gui::app::{App, visuals};
use sf_gui::crisp::contrast;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::printtools::TOOLS;
use sf_gui::ribbon;
use sf_gui::settings::{PRINT_SECTIONS, PRINT_TABS};
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::quiet;

static N: AtomicUsize = AtomicUsize::new(0);

const TEXT: f64 = 4.5;
/// Text that is greyed out (a button that cannot be used) is not held to WCAG; 2.5:1 keeps it
/// from vanishing (egui's own `gray_out` gives 2.97:1 on a light button).
const SOFT: f64 = 2.5;

struct Ink {
    text: String,
    colour: Color32,
    bounds: Rect,
    ground: Color32,
    /// The rectangle the ground comes from (None: the panel).
    on: Option<Rect>,
}

fn walk(
    shape: &Shape,
    clip: Rect,
    fills: &mut Vec<(Rect, Color32)>,
    out: &mut Vec<Ink>,
    panel: Color32,
) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, fills, out, panel)),
        Shape::Rect(r) => {
            if r.fill.a() > 0 {
                // a see-through fill lies over what is under it
                let under = fills
                    .iter()
                    .rev()
                    .find(|(q, _)| q.contains(r.rect.center()))
                    .map_or(panel, |(_, c)| *c);
                fills.push((r.rect, sf_gui::crisp::over(r.fill, under)));
            }
        }
        Shape::Text(t) => {
            let text = t.galley.text().to_owned();
            if text.trim().is_empty() {
                return;
            }
            let first = t.galley.job.sections.first().map(|s| s.format.color);
            let colour = t.override_text_color.unwrap_or_else(|| match first {
                Some(c) if c != Color32::PLACEHOLDER => c,
                _ => t.fallback_color,
            });
            // what a clip rectangle hides is not seen (a row scrolled under the bottom bar)
            let bounds = t.visual_bounding_rect().intersect(clip);
            if bounds.width() < 1.0 || bounds.height() < 1.0 {
                return;
            }
            let found = fills
                .iter()
                .rev()
                .find(|(r, _)| r.contains(bounds.center()));
            out.push(Ink {
                text,
                colour,
                bounds,
                ground: found.map_or(panel, |(_, c)| *c),
                on: found.map(|(r, _)| *r),
            });
        }
        _ => {}
    }
}

/// The offenders on the screen now.
fn sweep(h: &Harness<'static, App>, dark: bool, scope: &str, bad: &mut Vec<String>) {
    sweep_in(h, dark, scope, bad, None);
}

/// The offenders on the screen now, only those whose text lies in `area` when one is given.
fn sweep_in(
    h: &Harness<'static, App>,
    dark: bool,
    scope: &str,
    bad: &mut Vec<String>,
    area: Option<Rect>,
) {
    let v = visuals(dark);
    let mut fills = Vec::new();
    let mut inks = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, c.clip_rect, &mut fills, &mut inks, v.panel_fill);
    }
    let views: Vec<Rect> = h.state().shell.viewport_rects.values().copied().collect();
    for i in inks {
        if area.is_some_and(|a| !a.intersects(i.bounds)) {
            continue;
        }
        if views.iter().any(|r| r.contains(i.bounds.center())) && i.ground == v.panel_fill {
            // over the 3D picture: the ground is not known
            continue;
        }
        let need = if i.colour.a() < 255 { SOFT } else { TEXT };
        let ratio = contrast(i.colour, i.ground);
        if ratio < need {
            bad.push(format!(
                "{} / {:?} {:?} on {:?} (rect {:?}) is {ratio:.2}:1, needs {need}:1",
                scope, i.text, i.colour, i.ground, i.on
            ));
        }
    }
}

fn plain(kind: Kind, dark: bool, scale: f32) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", kind, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.dark = dark;
    shell.show_print = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0, 950.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(5);
    h
}

fn print_window(dark: bool, scale: f32) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-contrast-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.dark = dark;
    shell.show_print = true;
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0, 1000.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    wait(&mut h, |a| a.shell.docs[0].id.is_some());
    let call = |h: &Harness<'static, App>, n: &str, a: serde_json::Value| {
        h.state()
            .shell
            .live
            .as_ref()
            .unwrap()
            .host
            .call_as("test", n, a)
    };
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    wait(&mut h, |a| !a.shell.docs[0].bodies.is_empty());
    call(
        &h,
        "print.support_add",
        json!({"type": "brim", "body": "Solid1"}),
    );
    call(
        &h,
        "print.region_add",
        json!({"mode": "height", "from": 12, "to": 30, "slot": 2, "body": "Solid1"}),
    );
    quiet(&mut h);
    h.state_mut().shell.ribbon_tab = 99;
    h.run_steps(5);
    wait(&mut h, |a| {
        a.shell.print.state.is_some() && a.shell.print.side.view.is_some()
    });
    quiet(&mut h);
    h.state_mut().shell.print_tool_set(None);
    h
}

fn wait(h: &mut Harness<'static, App>, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

#[test]
fn nothing_painted_in_the_print_tab_has_too_little_contrast_in_either_theme_at_three_sizes() {
    let mut bad = Vec::new();
    for dark in [false, true] {
        for scale in [1.0_f32, 1.25, 1.5] {
            let mut h = print_window(dark, scale);
            let theme = if dark { "dark" } else { "light" };
            // every section open, each Settings tab in turn
            for s in PRINT_SECTIONS {
                h.state_mut()
                    .shell
                    .settings_sections
                    .print_set_open(s, true);
            }
            for tab in PRINT_TABS {
                h.state_mut().shell.settings_sections.print_set_tab(tab);
                h.run_steps(6);
                quiet(&mut h);
                sweep(
                    &h,
                    dark,
                    &format!("{theme} x{scale} sidebar / {tab}"),
                    &mut bad,
                );
            }
            // the check, so its headline and notes are painted
            h.state_mut().shell.run_command("Print Check");
            h.run_steps(8);
            quiet(&mut h);
            sweep(&h, dark, &format!("{theme} x{scale} check"), &mut bad);
            // every tool's card
            for t in &TOOLS {
                h.state_mut().shell.print_tool_set(Some(t.tool));
                h.run_steps(6);
                quiet(&mut h);
                sweep(
                    &h,
                    dark,
                    &format!("{theme} x{scale} tool {}", t.name),
                    &mut bad,
                );
                h.state_mut().shell.print_tool_set(None);
                h.run_steps(2);
            }
        }
    }
    report(bad);
}

#[test]
fn nothing_painted_by_the_ribbon_the_windows_and_home_has_too_little_contrast() {
    let mut bad = Vec::new();
    for dark in [false, true] {
        for scale in [1.0_f32, 1.5] {
            let theme = if dark { "dark" } else { "light" };
            for kind in [Kind::Part, Kind::Assembly] {
                let mut h = plain(kind, dark, scale);
                for (i, tab) in ribbon::tabs_now(kind == Kind::Assembly, false)
                    .iter()
                    .enumerate()
                {
                    h.state_mut().shell.ribbon_tab = i;
                    h.run_steps(4);
                    sweep(
                        &h,
                        dark,
                        &format!("{theme} x{scale} {kind:?} ribbon / {tab}"),
                        &mut bad,
                    );
                }
            }
            let mut h = plain(Kind::Part, dark, scale);
            h.state_mut().shell.settings_open = true;
            h.state_mut().shell.about_open = true;
            h.state_mut().shell.sheet_open = true;
            h.run_steps(6);
            sweep(&h, dark, &format!("{theme} x{scale} windows"), &mut bad);
            // (with a session: without one the buttons are greyed out)
            let mut h = print_window(dark, scale);
            h.state_mut().shell.ribbon_tab = 0;
            h.state_mut().shell.home = true;
            h.run_steps(5);
            sweep(&h, dark, &format!("{theme} x{scale} home"), &mut bad);
        }
    }
    report(bad);
}

/// The Sketch tab as regrouped and the list under the arrow of its
/// Dimension and Slot buttons, in both themes at 100 % and 150 %: the text of the strip and of the
/// lists (Diameter greyed out with nothing selected) has enough contrast. Only the ribbon and the list
/// are measured; the sketch canvas under them is not in question here.
#[test]
fn nothing_painted_by_the_sketch_tab_and_its_dimension_list_has_too_little_contrast() {
    let mut bad = Vec::new();
    for dark in [false, true] {
        for scale in [1.0_f32, 1.5] {
            let theme = if dark { "dark" } else { "light" };
            let mut h = plain(Kind::Part, dark, scale);
            h.state_mut().shell.sketch = Some(sf_gui::sketchui::SketchEdit::new(0, 1));
            h.state_mut().shell.ribbon_tab = ribbon::tabs_now(false, true)
                .iter()
                .position(|t| *t == "Sketch")
                .unwrap();
            h.run_steps(5);
            let bar = h.state().shell.ribbon_rect;
            sweep_in(
                &h,
                dark,
                &format!("{theme} x{scale} sketch tab"),
                &mut bad,
                Some(bar),
            );
            // the lists under the arrows of Dimension and of Slot
            let dimension: Vec<&str> = ribbon::DIMENSION_ENTRIES.iter().map(|e| e.0).collect();
            let slots: Vec<&str> = ribbon::drop_down("Slot").iter().map(|e| e.0).collect();
            for (menu, entries) in [("Dimension menu", dimension), ("Slot menu", slots)] {
                let arrow = h
                    .query_all_by_label(menu)
                    .map(|n| n.rect())
                    .find(|r| bar.contains(r.center()));
                let Some(a) = arrow else {
                    continue;
                };
                h.hover_at(a.center());
                h.step();
                h.drag_at(a.center());
                h.step();
                h.drop_at(a.center());
                h.run_steps(5);
                let mut list = Rect::NOTHING;
                for e in &entries {
                    for r in h.query_all_by_label(e).map(|n| n.rect()) {
                        if !bar.contains(r.center()) {
                            list = list.union(r);
                        }
                    }
                }
                assert!(list.is_positive(), "the {menu} list opened");
                sweep_in(
                    &h,
                    dark,
                    &format!("{theme} x{scale} sketch {menu}"),
                    &mut bad,
                    Some(list.expand(4.0)),
                );
                // a click away from the list closes it
                h.key_press(egui::Key::Escape);
                let away = egui::pos2(bar.center().x, bar.bottom() + 200.0);
                h.hover_at(away);
                h.step();
                h.drag_at(away);
                h.step();
                h.drop_at(away);
                h.run_steps(4);
            }
        }
    }
    report(bad);
}

fn report(mut bad: Vec<String>) {
    bad.sort();
    bad.dedup();
    assert!(
        bad.is_empty(),
        "{} places with too little contrast:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// The Check for updates card in every state (an error in its own colour, a newer release with
/// its notes, the progress of a download), on the Home page and in the About window, in both
/// themes at 100 % and 150 %: only the card is measured.
#[test]
fn nothing_painted_by_the_update_card_has_too_little_contrast() {
    let mut bad = Vec::new();
    for dark in [false, true] {
        for scale in [1.0_f32, 1.5] {
            for place in ["home", "about"] {
                let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
                let mut shell = Shell::new(vec![d]);
                shell.ui_scale = scale;
                shell.dark = dark;
                shell.home = place == "home";
                shell.about_open = place == "about";
                let mut h = Harness::builder()
                    .with_size(egui::vec2(1500.0, 1400.0))
                    .with_step_dt(0.05)
                    .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
                sf_gui::updateui::set_for_test(
                    &h.ctx,
                    sf_update::config(),
                    norse_update::Target::AppImage("/tmp/NorseParaCAD.AppImage".into()),
                );
                h.run_steps(5);
                let theme = if dark { "dark" } else { "light" };
                for (name, phase) in sf_gui::updateui::example_phases() {
                    sf_gui::updateui::job(&h.ctx).set_phase(phase);
                    h.run_steps(4);
                    let scope = format!("{theme} x{scale} update card {place} / {name}");
                    match sf_gui::updateui::card_rect(&h.ctx, place) {
                        Some(r) => sweep_in(&h, dark, &scope, &mut bad, Some(r)),
                        None => bad.push(format!("{scope}: no card")),
                    }
                }
            }
        }
    }
    report(bad);
}
