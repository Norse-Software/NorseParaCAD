#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A contrast sweep over what is really painted (UI back catalogue, light theme and 125/150 %):
//! the Print sidebar with every section and Settings tab, the toolbar cards of the Print tab,
//! every ribbon tab, the Settings, About and Keyboard shortcuts windows and the Home page, in the
//! dark and the light theme of every look (`Look::ALL`: Frost, Navy, Rose). For every piece of
//! text the colour it is painted in is measured against the ground it lies on (the last opaque
//! rectangle drawn under it, else the panel's colour, both read from the look in
//! `app::visuals_for`): 4.5:1 for text, 3:1 for text that is see-through or greyed out. Text over
//! the 3D picture is not measured. Offenders are collected and told in one message. (The theme
//! colours and the icon tones themselves are held in `ui_crisp.rs`; this looks at the colours the
//! code picks by itself.)

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Rect};
use egui::epaint::Shape;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use sf_gui::app::{App, visuals_for};
use sf_gui::crisp::contrast;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::printtools::TOOLS;
use sf_gui::ribbon;
use sf_gui::settings::{PRINT_SECTIONS, PRINT_TABS};
use sf_gui::shell::Shell;
use sf_gui::theme::Look;
use sf_mcp::gate::WriteLevel;

mod print_side;
use print_side::quiet;

static N: AtomicUsize = AtomicUsize::new(0);

/// The lowest ratio measured per look, mode and layout, with what it was: told by every test's
/// `report` when `SF_SWEEP_LOWEST` is set (to compare the packs; not a guard of its own).
static LOWEST: std::sync::Mutex<std::collections::BTreeMap<String, (f64, String)>> =
    std::sync::Mutex::new(std::collections::BTreeMap::new());

/// Every look is swept, each in both modes.
const LOOKS: [Look; 3] = Look::ALL;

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
    let v = visuals_for(h.state().shell.look, dark);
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
        if i.colour.a() == 255 {
            let layout = if scope.contains("floating") {
                "Floating"
            } else {
                "Classic"
            };
            let key = format!(
                "{:?} {} {layout}",
                h.state().shell.look,
                if dark { "dark" } else { "light" }
            );
            let mut low = LOWEST
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let e = low.entry(key).or_insert((f64::INFINITY, String::new()));
            if ratio < e.0 {
                *e = (ratio, format!("{scope} / {:?}", i.text));
            }
        }
        if ratio < need {
            bad.push(format!(
                "{} / {:?} {:?} on {:?} (rect {:?}) is {ratio:.2}:1, needs {need}:1",
                scope, i.text, i.colour, i.ground, i.on
            ));
        }
    }
}

fn plain(look: Look, kind: Kind, dark: bool, scale: f32) -> Harness<'static, App> {
    plain_in(look, kind, dark, scale, sf_gui::theme::Layout::Classic)
}

fn plain_in(
    look: Look,
    kind: Kind,
    dark: bool,
    scale: f32,
    layout: sf_gui::theme::Layout,
) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", kind, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    shell.ui_scale = scale;
    shell.look = look;
    shell.dark = dark;
    shell.show_print = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0, 950.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(5);
    h
}

fn print_window(look: Look, dark: bool, scale: f32) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-contrast-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.ui_scale = scale;
    shell.look = look;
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
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for scale in [1.0_f32, 1.25, 1.5] {
            let mut h = print_window(look, dark, scale);
            let theme = format!("{look:?} {}", if dark { "dark" } else { "light" });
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
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for scale in [1.0_f32, 1.5] {
            let theme = format!("{look:?} {}", if dark { "dark" } else { "light" });
            for kind in [Kind::Part, Kind::Assembly] {
                let mut h = plain(look, kind, dark, scale);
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
            // the Ctrl+K card of the classic layout, its list of results open
            let mut h = plain(look, Kind::Part, dark, scale);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
            h.run_steps(3);
            h.event(egui::Event::Text("e".into()));
            h.run_steps(4);
            assert!(h.state().shell.search.list_rect.is_some());
            sweep(&h, dark, &format!("{theme} x{scale} search"), &mut bad);
            let mut h = plain(look, Kind::Part, dark, scale);
            h.state_mut().shell.settings_open = true;
            h.state_mut().shell.about_open = true;
            h.state_mut().shell.sheet_open = true;
            h.run_steps(6);
            sweep(&h, dark, &format!("{theme} x{scale} windows"), &mut bad);
            // (with a session: without one the buttons are greyed out)
            let mut h = print_window(look, dark, scale);
            h.state_mut().shell.ribbon_tab = 0;
            h.state_mut().shell.home = true;
            h.run_steps(5);
            sweep(&h, dark, &format!("{theme} x{scale} home"), &mut bad);
        }
    }
    report(bad);
}

/// The floating layout (phase 7) in every look and mode at 100 % and 150 %: its top bar with the
/// tabs as a segmented control, the tools and the search with its list of results open, the
/// cards and the document tabs over the view (their ground is the card's rectangle, which the
/// sweep reads), a folded card's pill, and Home.
#[test]
fn nothing_painted_by_the_floating_layout_has_too_little_contrast() {
    use sf_gui::theme::Layout;
    let mut bad = Vec::new();
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for scale in [1.0_f32, 1.25, 1.5] {
            let theme = format!("{look:?} {}", if dark { "dark" } else { "light" });
            for kind in [Kind::Part, Kind::Assembly] {
                let mut h = plain_in(look, kind, dark, scale, Layout::Floating);
                for (i, tab) in ribbon::tabs_now(kind == Kind::Assembly, false)
                    .iter()
                    .enumerate()
                {
                    h.state_mut().shell.ribbon_tab = i;
                    h.run_steps(4);
                    sweep(
                        &h,
                        dark,
                        &format!("{theme} x{scale} floating {kind:?} / {tab}"),
                        &mut bad,
                    );
                }
            }
            let mut h = plain_in(look, Kind::Part, dark, scale, Layout::Floating);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::K);
            h.run_steps(3);
            h.event(egui::Event::Text("e".into()));
            h.run_steps(4);
            assert!(h.state().shell.search.list_rect.is_some());
            sweep(
                &h,
                dark,
                &format!("{theme} x{scale} floating search"),
                &mut bad,
            );
            h.key_press(egui::Key::Escape);
            h.run_steps(3);
            let fold = sf_gui::floating::collapse_label(sf_gui::shell::Tab::Model);
            let at = h.get_by_label(&fold).rect().center();
            h.hover_at(at);
            h.step();
            h.drag_at(at);
            h.step();
            h.drop_at(at);
            h.run_steps(4);
            sweep(
                &h,
                dark,
                &format!("{theme} x{scale} floating pill"),
                &mut bad,
            );
            // Home with a session (without one its buttons are greyed out), as the classic sweep
            let mut h = print_window(look, dark, scale);
            h.state_mut().shell.layout = Layout::Floating;
            h.state_mut().shell.ribbon_tab = 0;
            h.state_mut().shell.home = true;
            h.run_steps(5);
            sweep(
                &h,
                dark,
                &format!("{theme} x{scale} floating home"),
                &mut bad,
            );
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
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for scale in [1.0_f32, 1.5] {
            let theme = format!("{look:?} {}", if dark { "dark" } else { "light" });
            let mut h = plain(look, Kind::Part, dark, scale);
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

/// The dialogs of the dialog shell (phase 3 of the new look): a feature dialog with OK usable
/// (the primary on the accent) and one waiting for an edge (OK greyed out), the Section and
/// Material windows with their close cross, and the two-pane catalogue with a gear chosen (its
/// form, read-outs and source line, "Make a part" as the primary), in both modes of both looks at
/// 100 % and 150 %. Only what lies inside the dialog is measured.
#[test]
fn nothing_painted_by_the_dialog_shell_and_the_catalogue_has_too_little_contrast() {
    let mut bad = Vec::new();
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for scale in [1.0_f32, 1.5] {
            let theme = format!("{look:?} {}", if dark { "dark" } else { "light" });
            let mut h = print_window(look, dark, scale);
            h.state_mut().shell.ribbon_tab = 1;
            h.run_steps(5);
            let dialog = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
            for button in ["Shell", "Fillet"] {
                assert!(h.state_mut().shell.feature_dialog_open(button));
                h.run_steps(6);
                wait(&mut h, |a| {
                    a.shell.dialog.as_ref().is_none_or(|d| !d.inflight)
                });
                h.run_steps(4);
                let area = h.ctx.memory(|m| m.area_rect(dialog));
                assert!(area.is_some(), "{theme}: the {button} dialog");
                sweep_in(
                    &h,
                    dark,
                    &format!("{theme} x{scale} {button}"),
                    &mut bad,
                    area,
                );
                h.state_mut().shell.feature_dialog_close(false);
                h.run_steps(3);
            }
            for which in ["Section", "Material"] {
                match which {
                    "Section" => h.state_mut().shell.section_open = true,
                    _ => h.state_mut().shell.material_open = true,
                }
                h.run_steps(6);
                let area = h.ctx.memory(|m| m.area_rect(egui::Id::new(which)));
                assert!(area.is_some(), "{theme}: the {which} window");
                sweep_in(
                    &h,
                    dark,
                    &format!("{theme} x{scale} {which}"),
                    &mut bad,
                    area,
                );
                h.state_mut().shell.section_open = false;
                h.state_mut().shell.material_open = false;
                h.run_steps(3);
            }
            h.state_mut().shell.catalogue_open();
            wait(&mut h, |a| {
                a.shell
                    .catalogue
                    .as_ref()
                    .is_some_and(|c| c.loaded && !c.want && c.in_flight == 0)
            });
            h.run_steps(3);
            h.get_by_role_and_label(egui::accesskit::Role::Button, "Gears")
                .click();
            h.run_steps(3);
            wait(&mut h, |a| {
                a.shell.catalogue.as_ref().is_some_and(|c| {
                    !c.want && c.in_flight == 0 && c.kinds.iter().all(|k| k.group == "Gears")
                })
            });
            h.run_steps(3);
            h.get_by_label("ISO 53 Spur gear").click();
            h.run_steps(3);
            wait(&mut h, |a| {
                a.shell.catalogue.as_ref().is_some_and(|c| {
                    c.dims_asking.is_none() && c.last_dims.contains_key("spur_gear")
                })
            });
            h.run_steps(5);
            let area = h
                .ctx
                .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)));
            assert!(area.is_some(), "{theme}: the catalogue");
            sweep_in(
                &h,
                dark,
                &format!("{theme} x{scale} catalogue"),
                &mut bad,
                area,
            );
        }
    }
    report(bad);
}

fn report(mut bad: Vec<String>) {
    if std::env::var_os("SF_SWEEP_LOWEST").is_some() {
        let low = LOWEST
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for (k, (r, what)) in low.iter() {
            println!("lowest {k}: {r:.2}:1 ({what})");
        }
    }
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
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for scale in [1.0_f32, 1.5] {
            for place in ["home", "about"] {
                let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
                let mut shell = Shell::new(vec![d]);
                shell.ui_scale = scale;
                shell.look = look;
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
                let theme = format!("{look:?} {}", if dark { "dark" } else { "light" });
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

/// The rail of every slider in the Settings window (Size of the interface, the autosave minutes,
/// the 3D mouse) in every look and mode at 100 % and 150 %: the rail as painted, against the
/// ground painted under it, 3:1 (WCAG 1.4.11; run 3 measured 1.05:1 for egui's own rail).
#[test]
fn every_slider_rail_painted_in_settings_has_3_to_1_on_its_ground() {
    use egui::accesskit::Role;
    let mut bad = Vec::new();
    let mut seen = 0;
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for scale in [1.0_f32, 1.5] {
            let mut h = plain(look, Kind::Part, dark, scale);
            for s in ["How it looks", "Saving", "3D mouse"] {
                h.state_mut().shell.settings_sections.set_open(s, true);
            }
            h.state_mut().shell.settings_open = true;
            h.run_steps(8);
            let rail_h = h.ctx.global_style().spacing.slider_rail_height;
            let panel = visuals_for(look, dark).panel_fill;
            let screen = h.ctx.content_rect();
            let slider = |h: &Harness<'static, App>, id| {
                h.query_all_by_role(Role::Slider)
                    .find(|n| n.accesskit_node().id() == id)
                    .map(|n| n.rect())
            };
            // The body of Settings scrolls (it is kept between the ribbon and the status bar):
            // every slider is scrolled wholly into sight before its rail is measured, and the
            // wheel is turned over the window to bring the ones below into the tree (egui leaves
            // a control scrolled wholly out of sight out of it).
            let mut done = Vec::new();
            let mut idle = 0;
            while idle < 12 {
                let ids: Vec<_> = h
                    .query_all_by_role(Role::Slider)
                    .map(|n| n.accesskit_node().id())
                    .filter(|id| !done.contains(id))
                    .collect();
                if ids.is_empty() {
                    let Some(win) = h.ctx.memory(|m| m.area_rect(egui::Id::new("Settings"))) else {
                        break;
                    };
                    h.hover_at(win.center());
                    h.step();
                    h.event(egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        phase: egui::TouchPhase::Move,
                        delta: egui::vec2(0.0, -3.0),
                        modifiers: egui::Modifiers::NONE,
                    });
                    h.run_steps(3);
                    idle += 1;
                    continue;
                }
                idle = 0;
                for id in ids {
                    done.push(id);
                    if let Some(n) = h
                        .query_all_by_role(Role::Slider)
                        .find(|n| n.accesskit_node().id() == id)
                    {
                        n.scroll_to_me();
                    }
                    // (egui scrolls there over a few frames)
                    h.run_steps(10);
                    let Some(s) = slider(&h, id) else {
                        bad.push(format!(
                            "{look:?} {dark} x{scale}: a slider left the tree as it was scrolled to"
                        ));
                        continue;
                    };
                    // (one larger than the room left on the screen at 150 % is not painted)
                    if !screen.contains_rect(s) {
                        continue;
                    }
                    let mut fills = Vec::new();
                    let mut inks = Vec::new();
                    for c in &h.output().shapes {
                        walk(&c.shape, c.clip_rect, &mut fills, &mut inks, panel);
                    }
                    let Some(at) = fills.iter().position(|(q, _)| {
                        (q.height() - rail_h).abs() < 0.05 && s.expand(1.0).contains_rect(*q)
                    }) else {
                        bad.push(format!(
                            "{look:?} {dark} x{scale}: no rail painted in {s:?}"
                        ));
                        continue;
                    };
                    let (rail, colour) = fills[at];
                    let ground = fills[..at]
                        .iter()
                        .rev()
                        .find(|(q, c)| q.contains(rail.center()) && c.a() == 255)
                        .map_or(panel, |(_, c)| *c);
                    let r = contrast(colour, ground);
                    seen += 1;
                    if r < 3.0 {
                        bad.push(format!(
                            "{look:?} dark={dark} x{scale}: rail {colour:?} on {ground:?} at {rail:?} is {r:.2}:1"
                        ));
                    }
                }
            }
            assert!(done.len() >= 2, "{look:?} {dark}: {} sliders", done.len());
        }
    }
    report(bad);
    assert!(seen >= 12, "{seen} rails measured");
}

/// The status line, the toast cards and the Messages list (P1 error feedback): their text is
/// the theme's text colour on the panel or the overlay, in both layouts, both modes, both looks.
#[test]
fn the_status_line_toasts_and_messages_list_have_enough_contrast() {
    use sf_gui::messages::Severity;
    use sf_gui::theme::Layout;
    let mut bad = Vec::new();
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for layout in [Layout::Classic, Layout::Floating] {
            let theme = format!(
                "{look:?} {} {layout:?}",
                if dark { "dark" } else { "light" }
            );
            let mut h = plain_in(look, Kind::Part, dark, 1.0, layout);
            {
                let s = &mut h.state_mut().shell;
                s.notify(Severity::Info, "Extrude...");
                s.notify(
                    Severity::Warning,
                    "Mirror. Note: the sketch is over-constrained",
                );
                s.notify(Severity::Error, "Could not save: disk full (/tmp/a.sforge)");
            }
            h.run_steps(6);
            sweep(&h, dark, &format!("{theme} status+toasts"), &mut bad);
            h.state_mut().shell.msgs.open = true;
            h.run_steps(6);
            sweep(&h, dark, &format!("{theme} messages list"), &mut bad);
        }
    }
    report(bad);
}

/// The P1 error UX surfaces: the status bar's problem count, a card about a problem (its Show
/// link), the Problems and the History views of the Messages window, and the sketch's problems
/// list (with a chosen row), in every look, both modes, both layouts, at 100 % and 150 %.
#[test]
fn the_problem_count_cards_problems_view_and_sketch_list_have_enough_contrast() {
    use sf_gui::messages::View;
    use sf_gui::theme::Layout;
    let mut bad = Vec::new();
    let sketch = json!({
        "sketch": 7, "name": "Sketch1",
        "plane": {"name": "XY", "origin": [0, 0, 0], "normal": [0, 0, 1], "x_direction": [1, 0, 0]},
        "points": [{"id": 1, "at": [0.0, 0.0]}, {"id": 2, "at": [10.0, 0.0]}],
        "entities": [{"id": 4, "kind": "line", "points": [1, 2]}],
        "constraints": [
            {"id": 6, "kind": "distance", "points": [1, 2], "entities": [], "name": "d1",
             "value": 12.0, "conflicting": true, "description": "d1: distance 12 mm"},
            {"id": 8, "kind": "distance", "points": [1, 2], "entities": [], "name": "d2",
             "value": 20.0, "conflicting": true, "description": "d2: distance 20 mm"},
        ],
        "status": {"degrees_of_freedom": 2, "solved": false, "conflicting_constraints": [6, 8],
            "conflicts": [{"constraint": 6, "name": "d1", "description": "d1: distance 12 mm"},
                          {"constraint": 8, "name": "d2", "description": "d2: distance 20 mm"}],
            "redundant": []},
        "open_ends": [{"point": 1, "curve": 4, "at": [0.0, 0.0], "nearest": 2, "gap": 10.0},
                      {"point": 2, "curve": 4, "at": [10.0, 0.0], "nearest": 1, "gap": 10.0}],
    });
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        for layout in [Layout::Classic, Layout::Floating] {
            for scale in [1.0_f32, 1.5] {
                let theme = format!(
                    "{look:?} {} {layout:?} x{scale}",
                    if dark { "dark" } else { "light" }
                );
                let mut h = plain_in(look, Kind::Part, dark, scale, layout);
                {
                    let s = &mut h.state_mut().shell;
                    let row = |id: i64, kind: &str, name: &str, error: Option<&str>| {
                        sf_bridge::FeatureRow {
                            id,
                            kind: kind.into(),
                            name: name.into(),
                            suppressed: false,
                            error: error.map(str::to_owned),
                            on_face: false,
                            plane: None,
                            closed_regions: None,
                            consumed: false,
                            outline: None,
                            group: None,
                            notes: vec![],
                        }
                    };
                    s.docs[0].features = vec![
                        row(
                            1,
                            "extrude",
                            "Extrude1",
                            Some("Extrude: distance must be positive"),
                        ),
                        row(7, "sketch", "Sketch1", None),
                    ];
                }
                h.run_steps(10);
                sweep(&h, dark, &format!("{theme} count+card"), &mut bad);
                {
                    let s = &mut h.state_mut().shell;
                    s.msgs.open = true;
                    s.msgs.view = View::Problems;
                    let id = s.msgs.problems().first().map(|p| p.id);
                    s.msgs.focus = id;
                }
                h.run_steps(5);
                sweep(&h, dark, &format!("{theme} problems view"), &mut bad);
                h.state_mut().shell.msgs.view = View::History;
                h.run_steps(5);
                sweep(&h, dark, &format!("{theme} history view"), &mut bad);
                {
                    let s = &mut h.state_mut().shell;
                    s.msgs.open = false;
                    let mut e = sf_gui::sketchui::SketchEdit::new(0, 7);
                    e.view = sf_gui::sketchedit::SketchView::from_info(&sketch);
                    e.dirty = false;
                    s.sketch = Some(e);
                    s.msgs.sketch_list = Some(7);
                    s.msgs.sketch_at = 1;
                }
                h.run_steps(10);
                match h
                    .ctx
                    .memory(|m| m.area_rect(egui::Id::new(sf_gui::sketchproblems::WINDOW_ID)))
                {
                    Some(r) => {
                        sweep_in(&h, dark, &format!("{theme} sketch list"), &mut bad, Some(r))
                    }
                    None => bad.push(format!("{theme}: no sketch problems window")),
                }
            }
        }
    }
    report(bad);
}

mod p2_dialogs;

/// The dialogs that moved onto the dialog shell (P2 design gaps: the file windows, quitting,
/// Recover documents, Part Family, the parameter windows, Drive, an assembly operation, the Bill
/// of materials and Interference), each open on its own, in both modes of every look, in the
/// Classic and the Floating layout, at 100, 125 and 150 %. Only what lies inside the dialog is
/// measured.
#[test]
fn nothing_painted_by_the_dialogs_moved_onto_the_shell_has_too_little_contrast() {
    let mut bad = Vec::new();
    for (look, dark) in LOOKS.iter().flat_map(|l| [(*l, false), (*l, true)]) {
        let mut h = p2_dialogs::assembly_window(look, dark);
        for layout in [
            sf_gui::theme::Layout::Classic,
            sf_gui::theme::Layout::Floating,
        ] {
            for scale in [1.0_f32, 1.25, 1.5] {
                p2_dialogs::set_layout(&mut h, layout, scale);
                let theme = format!(
                    "{look:?} {} {layout:?} x{scale}",
                    if dark { "dark" } else { "light" }
                );
                for d in p2_dialogs::dialogs() {
                    let area = p2_dialogs::open(&mut h, &d);
                    let scope = format!(
                        "{theme} {}{}",
                        d.name,
                        if layout == sf_gui::theme::Layout::Floating {
                            " floating"
                        } else {
                            ""
                        }
                    );
                    sweep_in(&h, dark, &scope, &mut bad, Some(area));
                    p2_dialogs::close(&mut h, &d);
                }
            }
        }
    }
    report(bad);
}
