#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Text that does not fit (UI back catalogue): opens every ribbon tab, every drop-down under a
//! ribbon button and the menu "More buttons" at 100 %, 125 % and 150 % of the interface size, in
//! the dark and the light theme, in a wide and a narrow window, and looks at what was really
//! painted: a piece of text that is cut by the edge of its clip rectangle, or one that lies
//! over another text, is an offender. Every offender is collected and told in one message, with
//! the tab, the menu, the size, the theme and the text.

use eframe::egui::{self, Rect};
use egui::epaint::Shape;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::ribbon;
use sf_gui::shell::Shell;

std::thread_local! {
    /// The layout the windows of this thread are made in (the floating layout's tests set it).
    static LAYOUT: std::cell::Cell<sf_gui::theme::Layout> =
        const { std::cell::Cell::new(sf_gui::theme::Layout::Classic) };
}

fn window(kind: Kind, scale: f32, dark: bool, width: f32) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", kind, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.layout = LAYOUT.get();
    shell.ui_scale = scale;
    shell.dark = dark;
    shell.show_print = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 10.0);
    h.run_steps(5);
    h
}

/// One piece of text as painted.
struct Ink {
    text: String,
    bounds: Rect,
    clip: Rect,
}

fn collect(shape: &Shape, clip: Rect, out: &mut Vec<Ink>) {
    match shape {
        Shape::Vec(v) => v.iter().for_each(|s| collect(s, clip, out)),
        Shape::Rect(r) if r.fill.a() == 255 => {
            // an opaque rectangle drawn later hides the text under it (a menu over the 3D view)
            out.retain(|i| {
                let hidden = i.bounds.intersect(r.rect);
                hidden.area() < 0.5 * i.bounds.area()
            });
        }
        Shape::Text(t) => {
            let text = t.galley.text().to_owned();
            // (text that is wholly outside its clip rectangle is not seen at all)
            if !text.trim().is_empty() && t.visual_bounding_rect().intersects(clip) {
                out.push(Ink {
                    text,
                    bounds: t.visual_bounding_rect(),
                    clip,
                });
            }
        }
        _ => {}
    }
}

fn inks(h: &Harness<'static, App>) -> Vec<Ink> {
    let mut out = Vec::new();
    for c in &h.output().shapes {
        collect(&c.shape, c.clip_rect, &mut out);
    }
    out
}

/// The offenders among the text that lies inside `region`.
fn check(h: &Harness<'static, App>, region: Rect, scope: &str, bad: &mut Vec<String>) {
    check_where(h, |b| b.intersects(region), scope, bad, true);
}

/// The offenders among the text whose middle is inside `region`: for a menu that opens over a
/// panel, whose own text the menu partly covers (that text is the panel's, not the menu's).
fn check_inside(h: &Harness<'static, App>, region: Rect, scope: &str, bad: &mut Vec<String>) {
    check_where(h, |b| region.contains(b.center()), scope, bad, true);
}

/// The offenders among the text whose middle is inside `region`, also over the 3D view (a card of
/// the floating layout lies over it, with its own ground).
fn check_on_card(h: &Harness<'static, App>, region: Rect, scope: &str, bad: &mut Vec<String>) {
    check_where(h, |b| region.contains(b.center()), scope, bad, false);
}

fn check_where(
    h: &Harness<'static, App>,
    keep: impl Fn(Rect) -> bool,
    scope: &str,
    bad: &mut Vec<String>,
    skip_view: bool,
) {
    // (what is over the 3D picture is its own: the names of the planes and axes)
    let views: Vec<Rect> = if skip_view {
        h.state().shell.viewport_rects.values().copied().collect()
    } else {
        Vec::new()
    };
    let all: Vec<Ink> = inks(h)
        .into_iter()
        .filter(|i| keep(i.bounds) && i.bounds.width() > 0.5 && i.bounds.height() > 4.0)
        .filter(|i| !views.iter().any(|v| v.contains(i.bounds.center())))
        .collect();
    for i in &all {
        // (a text is cut when the clip rectangle does not hold it across; half a point is
        // rounding; a list that scrolls up and down cuts its rows at the top and the bottom as
        // it should, so only the sides count)
        let c = i.clip.expand(0.6);
        if i.bounds.left() < c.left() || i.bounds.right() > c.right() {
            bad.push(format!(
                "{scope}: {:?} is cut by its clip: text {:?} clip {:?}",
                i.text, i.bounds, i.clip
            ));
        }
    }
    for (a, x) in all.iter().enumerate() {
        for y in all.iter().skip(a + 1) {
            if x.text == y.text {
                continue;
            }
            let o = x
                .bounds
                .intersect(x.clip)
                .shrink(1.0)
                .intersect(y.bounds.intersect(y.clip).shrink(1.0));
            if o.width() > 1.0 && o.height() > 1.0 {
                bad.push(format!(
                    "{scope}: {:?} lies over {:?} ({:?}) texts {:?} {:?} views {:?}",
                    x.text, y.text, o, x.bounds, y.bounds, views
                ));
            }
        }
    }
}

fn close_menus(h: &mut Harness<'static, App>) {
    h.hover_at(egui::pos2(5.0, 5.0));
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    // the floating layout: "More buttons" closes on a click outside it (the status line)
    if LAYOUT.get() == sf_gui::theme::Layout::Floating {
        let at = egui::pos2(12.0, h.ctx.content_rect().bottom() - 8.0);
        click(h, at);
    }
}

fn click(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.step();
    h.drop_at(at);
    h.run_steps(4);
}

#[test]
fn no_text_of_the_ribbon_its_drop_downs_or_the_more_buttons_menu_is_cut_or_lies_over_another() {
    ribbon_text_fits(&[1.0, 1.25, 1.5], &[1400.0, 900.0]);
}

/// The same in the floating layout (its top bar with the tabs, the tools and the search, the
/// cards and the document tabs over the view), at 100 % and 150 % (the loops kept lean), in the
/// wide and the narrow window; the cards and the document tabs in the smallest window the program
/// is made for (1280 wide) at 100, 150 and 200 %.
#[test]
fn no_text_of_the_floating_layout_is_cut_or_lies_over_another() {
    LAYOUT.set(sf_gui::theme::Layout::Floating);
    // (the widths of the classic test: at 1280 and 150 % the Assembly tab's groups lie the same
    // in both layouts, and a caption there touches its neighbour in both: see PHASES.md, phase 7)
    ribbon_text_fits(&[1.0, 1.5], &[1400.0, 900.0]);
    // the cards and the document tabs over the view, in the smallest window
    let mut bad = Vec::new();
    for scale in [1.0_f32, 1.5, 2.0] {
        for dark in [true, false] {
            let mut h = window(Kind::Part, scale, dark, 1280.0);
            h.run_steps(4);
            let scope = format!("floating cards x{scale} dark {dark}");
            let dock = h.state().float_dock.as_ref().unwrap();
            let mut cards: Vec<Rect> = sf_gui::floating::windows(dock)
                .into_iter()
                .filter_map(|(s, _)| {
                    h.ctx
                        .memory(|m| m.area_rect(sf_gui::floating::window_id(s)))
                })
                .collect();
            cards.extend(
                h.ctx
                    .memory(|m| m.area_rect(egui::Id::new("floating-document-tabs"))),
            );
            // (a view too small for open cards has the Model card's pill)
            cards.extend(
                h.ctx
                    .memory(|m| m.area_rect(egui::Id::new(("card-pill", "Model")))),
            );
            assert!(
                cards.len() >= 2,
                "{scope}: the Model card or pill and the document tabs"
            );
            for r in cards {
                check_on_card(&h, r, &scope, &mut bad);
            }
            let bar = h.state().shell.ribbon_rect;
            check(
                &h,
                bar,
                &format!("floating top bar x{scale} dark {dark}"),
                &mut bad,
            );
        }
    }
    assert!(
        bad.is_empty(),
        "{} offenders:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

fn ribbon_text_fits(scales: &[f32], widths: &[f32]) {
    let mut bad: Vec<String> = Vec::new();
    for (kind, name) in [(Kind::Part, "part"), (Kind::Assembly, "assembly")] {
        for &width in widths {
            for &scale in scales {
                for dark in [true, false] {
                    let mut h = window(kind, scale, dark, width);
                    let theme = if dark { "dark" } else { "light" };
                    let tabs = ribbon::tabs_now(kind == Kind::Assembly, false);
                    for (i, tab) in tabs.iter().enumerate() {
                        h.state_mut().shell.ribbon_tab = i;
                        h.run_steps(4);
                        let scope = format!("{name} {width} x{scale} {theme} / {tab}");
                        let bar = h.state().shell.ribbon_rect;
                        check(&h, bar, &scope, &mut bad);
                        // every drop-down arrow that is there
                        for g in ribbon::edition_groups(tab, h.state().shell.edition) {
                            for it in &g.items {
                                if ribbon::drop_down(it.label).is_empty() {
                                    continue;
                                }
                                let arrow = format!("{} menu", it.label);
                                let Some(n) = h
                                    .query_all_by_label(&arrow)
                                    .map(|n| n.rect())
                                    .find(|r| bar.contains(r.center()))
                                else {
                                    continue;
                                };
                                click(&mut h, n.center());
                                let mut region = Rect::NOTHING;
                                for (e, _) in ribbon::drop_down(it.label) {
                                    for r in h.query_all_by_label(e).map(|n| n.rect()) {
                                        if !bar.contains(r.center()) {
                                            region = region.union(r);
                                        }
                                    }
                                }
                                if region.is_positive() {
                                    check(
                                        &h,
                                        region.expand(6.0),
                                        &format!("{scope} / {arrow}"),
                                        &mut bad,
                                    );
                                }
                                close_menus(&mut h);
                            }
                        }
                        // the menu of what does not fit
                        let more = h
                            .query_all_by_label("More buttons")
                            .map(|n| n.rect())
                            .find(|r| bar.contains(r.center()));
                        if let Some(n) = more {
                            click(&mut h, n.center());
                            h.run_steps(8);
                            let screen = h.ctx.content_rect();
                            let below = Rect::from_min_max(
                                egui::pos2(screen.left(), bar.bottom()),
                                screen.max,
                            );
                            check(&h, below, &format!("{scope} / More buttons"), &mut bad);
                            close_menus(&mut h);
                        }
                    }
                }
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(
        bad.is_empty(),
        "{} offenders:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// A part with a sketch open (nothing is read from it: the Sketch tab's buttons are there), in a
/// window `width` x `height`.
fn sketch_window(scale: f32, dark: bool, width: f32, height: f32) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.sketch = Some(sf_gui::sketchui::SketchEdit::new(0, 1));
    shell.ui_scale = scale;
    shell.dark = dark;
    let mut h = Harness::builder()
        .with_size(egui::vec2(width, height))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 10.0);
    let at = ribbon::tabs_now(false, true)
        .iter()
        .position(|t| *t == "Sketch")
        .unwrap();
    h.state_mut().shell.ribbon_tab = at;
    h.run_steps(5);
    h
}

/// The Sketch tab as regrouped (Create, Modify, Pattern, Constrain, Insert, Format, Exit; the
/// tools that set one kind of size under the arrow of Dimension) on a small screen, 1280 x 720, at
/// 100 % and 200 %: no text of the strip, of the Dimension list or of the menu "More buttons" is
/// cut or lies over another, Finish Sketch is whole inside the window, and the Dimension tools
/// can be had either under the arrow or in the menu.
#[test]
fn the_sketch_tab_and_its_dimension_list_fit_a_1280_by_720_window_at_100_and_200_percent() {
    let mut bad: Vec<String> = Vec::new();
    for scale in [1.0_f32, 2.0] {
        for dark in [true, false] {
            let mut h = sketch_window(scale, dark, 1280.0, 720.0);
            let theme = if dark { "dark" } else { "light" };
            let scope = format!("sketch 1280x720 x{scale} {theme}");
            let bar = h.state().shell.ribbon_rect;
            let right = h.ctx.content_rect().right();
            let finish = h
                .query_all_by_label("Finish Sketch")
                .map(|n| n.rect())
                .find(|r| bar.contains(r.center()))
                .unwrap_or_else(|| panic!("{scope}: Finish Sketch is in the strip"));
            // the rows of the groups, from the top of the buttons down (the quick-access row and
            // the tab headings above them are not the Sketch tab's)
            let groups = Rect::from_min_max(egui::pos2(bar.left(), finish.top() - 2.0), bar.max);
            check(&h, groups, &scope, &mut bad);
            assert!(
                finish.max.x <= right + 0.5 && finish.min.x >= 0.0,
                "{scope}: Finish Sketch is whole inside the window: {finish:?} of {right}"
            );
            let entries: Vec<&str> = ribbon::DIMENSION_ENTRIES.iter().map(|e| e.0).collect();
            let mut reached = false;
            // the list under the arrow of Dimension, when Constrain is in the strip
            let arrow = h
                .query_all_by_label("Dimension menu")
                .map(|n| n.rect())
                .find(|r| bar.contains(r.center()));
            if let Some(a) = arrow {
                click(&mut h, a.center());
                let mut region = Rect::NOTHING;
                for e in &entries {
                    for r in h.query_all_by_label(e).map(|n| n.rect()) {
                        if !bar.contains(r.center()) {
                            region = region.union(r);
                        }
                    }
                }
                assert!(region.is_positive(), "{scope}: the Dimension list opened");
                reached = true;
                check(
                    &h,
                    region.expand(6.0),
                    &format!("{scope} / Dimension menu"),
                    &mut bad,
                );
                close_menus(&mut h);
            }
            // the menu of the groups that do not fit (only its own entries: the canvas and the
            // panels of the sketch under it are not in question here)
            let more = h
                .query_all_by_label("More buttons")
                .map(|n| n.rect())
                .find(|r| bar.contains(r.center()));
            if let Some(m) = more {
                // the menu's entries are what has a name of the tab after it opens and not before
                // (the menu lies over the strip; the Select of the sketch panel is not the menu's)
                let names: Vec<&str> = ribbon::groups("Sketch")
                    .iter()
                    .flat_map(|g| {
                        std::iter::once(g.name).chain(g.items.iter().flat_map(|it| {
                            std::iter::once(it.label).chain(ribbon::drops(it).iter().map(|e| e.0))
                        }))
                    })
                    .collect();
                let named = |h: &Harness<'static, App>| -> Vec<(&str, Rect)> {
                    names
                        .iter()
                        .flat_map(|n| h.query_all_by_label(n).map(|x| (*n, x.rect())))
                        .collect()
                };
                let before = named(&h);
                click(&mut h, m.center());
                h.run_steps(8);
                let fresh: Vec<(&str, Rect)> = named(&h)
                    .into_iter()
                    .filter(|x| !before.contains(x))
                    .collect();
                let mut region = Rect::NOTHING;
                for (_, r) in &fresh {
                    region = region.union(*r);
                }
                if entries.iter().all(|e| fresh.iter().any(|(n, _)| n == e)) {
                    reached = true;
                }
                if region.is_positive() {
                    check_inside(
                        &h,
                        region.expand(6.0),
                        &format!("{scope} / More buttons"),
                        &mut bad,
                    );
                }
                close_menus(&mut h);
            }
            assert!(
                reached,
                "{scope}: the Dimension tools are under the arrow or in the menu"
            );
        }
    }
    bad.sort();
    bad.dedup();
    assert!(
        bad.is_empty(),
        "{} offenders:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

#[test]
fn a_long_status_message_gives_way_to_the_units_and_the_interface_size() {
    let mut bad: Vec<String> = Vec::new();
    for scale in [1.0_f32, 1.25, 1.5] {
        let mut h = window(Kind::Part, scale, true, 900.0);
        h.state_mut().shell.status = "A very long message that goes on and on about what was done and what is to be done next, with numbers 1234567890 and words".repeat(3);
        h.run_steps(4);
        let screen = h.ctx.content_rect();
        let strip = Rect::from_min_max(
            egui::pos2(screen.left(), screen.bottom() - 30.0),
            screen.max,
        );
        check(&h, strip, &format!("status x{scale}"), &mut bad);
        // the right side is all there
        for word in ["mm", &format!("{:.0}%", scale * 100.0)] {
            assert!(
                inks(&h)
                    .iter()
                    .any(|i| i.text == word && strip.contains_rect(i.bounds)),
                "{word:?} is shown whole in the status bar at x{scale}"
            );
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// The quick-access row (files, undo, views, selection filter, material and appearance) at
/// 1280 x 720 and 100 %, 150 % and 200 %: a part with a session shows "From the material" as its
/// appearance, and no word of the row may run past the window edge or be cut by its clip.
#[test]
fn the_quick_access_row_with_the_material_and_appearance_fits_a_1280_by_720_window() {
    let mut bad: Vec<String> = Vec::new();
    for scale in [1.0_f32, 1.5, 2.0] {
        for dark in [true, false] {
            let mut d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
            d.session = true;
            let mut shell = Shell::new(vec![d]);
            shell.ui_scale = scale;
            shell.dark = dark;
            let mut h = Harness::builder()
                .with_size(egui::vec2(1280.0, 720.0))
                .with_step_dt(0.05)
                .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
            h.ctx
                .global_style_mut(|s| s.interaction.tooltip_delay = 10.0);
            h.run_steps(5);
            let scope = format!("quick row 1280x720 x{scale} dark={dark}");
            let right = h.ctx.content_rect().right();
            let bar = h.state().shell.ribbon_rect;
            // the row: from the top of the window to the first row of tabs
            let row = Rect::from_min_max(
                egui::pos2(0.0, 0.0),
                egui::pos2(right + 400.0, bar.top() + 30.0 * scale.max(1.0)),
            );
            check(&h, row, &scope, &mut bad);
            for i in inks(&h) {
                if i.bounds.intersects(row) && i.bounds.right() > right + 0.5 {
                    bad.push(format!(
                        "{scope}: {:?} runs past the window edge {right}: {:?}",
                        i.text, i.bounds
                    ));
                }
            }
            // the appearance field is in the row and whole inside the window
            let field = h
                .query_all_by_role(egui::accesskit::Role::Button)
                .map(|n| n.rect())
                .filter(|r| r.intersects(row))
                .fold(0.0_f32, |m, r| m.max(r.right()));
            if field > right + 0.5 {
                bad.push(format!(
                    "{scope}: a button of the row ends at {field}, past the window edge {right}"
                ));
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(
        bad.is_empty(),
        "{} offenders:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// The parts catalogue with the form of the spur gear open, on a small screen, 1280 x 720, at
/// 100 % and 200 %, in both themes: no text of the window (the group buttons, the names and
/// units of the parameters, the numbers read out, the source line) is cut or lies over another.
#[test]
fn the_form_of_a_gear_in_the_catalogue_fits_a_1280_by_720_window_at_100_and_200_percent() {
    use std::time::{Duration, Instant};
    let mut bad: Vec<String> = Vec::new();
    for scale in [1.0_f32, 2.0] {
        for dark in [true, false] {
            let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
            d.session = true;
            let mut shell = Shell::new(vec![d]);
            shell.ui_scale = scale;
            shell.dark = dark;
            shell.live = Some(sf_gui::live::Live::start(
                None,
                None,
                sf_mcp::gate::WriteLevel::AskAlways,
                false,
            ));
            let mut h = Harness::builder()
                .with_size(egui::vec2(1280.0, 720.0))
                .with_step_dt(0.05)
                .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
            h.ctx
                .global_style_mut(|s| s.interaction.tooltip_delay = 10.0);
            let settle = |h: &mut Harness<'static, App>, what: &str, ok: &dyn Fn(&App) -> bool| {
                let t = Instant::now();
                while !ok(h.state()) {
                    assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
                    std::thread::sleep(Duration::from_millis(15));
                    h.step();
                }
                h.run_steps(3);
            };
            settle(&mut h, "the part", &|a| a.shell.docs[0].id.is_some());
            h.state_mut().shell.catalogue_open();
            let c = |a: &App| a.shell.catalogue.clone().unwrap();
            settle(&mut h, "the list", &|a| {
                a.shell
                    .catalogue
                    .as_ref()
                    .is_some_and(|c| c.loaded && c.in_flight == 0)
            });
            h.get_by_label("Gears").click();
            h.run_steps(3);
            settle(&mut h, "the gears", &|a| {
                let c = c(a);
                !c.want && c.in_flight == 0 && c.kinds.iter().all(|k| k.group == "Gears")
            });
            h.get_by_label("ISO 53 Spur gear").click();
            h.run_steps(3);
            settle(&mut h, "the read-out", &|a| {
                let c = c(a);
                c.dims_asking.is_none() && c.last_dims.contains_key("spur_gear")
            });
            h.run_steps(5);
            let theme = if dark { "dark" } else { "light" };
            let scope = format!("catalogue 1280x720 x{scale} {theme}");
            let win = h
                .ctx
                .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)))
                .expect("the window");
            let screen = h.ctx.content_rect();
            assert!(
                screen.expand(1.0).contains_rect(win),
                "{scope}: the window {win:?} is inside the screen {screen:?}"
            );
            check(&h, win, &scope, &mut bad);
        }
    }
    bad.sort();
    bad.dedup();
    assert!(
        bad.is_empty(),
        "{} offenders:\n{}",
        bad.len(),
        bad.join("\n")
    );
}

/// The Check for updates card in every state, on the Home page and in the About window, in a
/// 1280 x 720 window at 100 % and 200 %, in both themes: no text of the card is cut or lies over
/// another, and the About window (which does not scroll) holds the whole card on the screen.
#[test]
fn the_update_card_fits_a_1280_by_720_window_at_100_and_200_percent() {
    let mut bad: Vec<String> = Vec::new();
    for scale in [1.0_f32, 2.0] {
        for dark in [true, false] {
            for place in ["home", "about"] {
                let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
                let mut shell = Shell::new(vec![d]);
                shell.ui_scale = scale;
                shell.dark = dark;
                shell.home = place == "home";
                shell.about_open = place == "about";
                let mut h = Harness::builder()
                    .with_size(egui::vec2(1280.0, 720.0))
                    .with_step_dt(0.05)
                    .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
                h.ctx
                    .global_style_mut(|s| s.interaction.tooltip_delay = 10.0);
                // a copy that can install, so the newer release shows Update now
                sf_gui::updateui::set_for_test(
                    &h.ctx,
                    sf_update::config(),
                    norse_update::Target::AppImage("/tmp/NorseParaCAD.AppImage".into()),
                );
                h.run_steps(4);
                let theme = if dark { "dark" } else { "light" };
                for (name, phase) in sf_gui::updateui::example_phases() {
                    sf_gui::updateui::job(&h.ctx).set_phase(phase);
                    h.run_steps(4);
                    let scope = format!("update card {place} x{scale} {theme} / {name}");
                    let Some(r) = sf_gui::updateui::card_rect(&h.ctx, place) else {
                        bad.push(format!("{scope}: no card"));
                        continue;
                    };
                    check(&h, r, &scope, &mut bad);
                    // the About window stays on the screen (it scrolls when it is taller)
                    // (the only window open: the areas of the middle order are the windows)
                    let win = h.ctx.memory(|m| {
                        m.layer_ids()
                            .filter(|l| l.order == egui::Order::Middle)
                            .filter_map(|l| m.area_rect(l.id))
                            .reduce(|a, b| a.union(b))
                    });
                    if place == "about"
                        && !win.is_some_and(|w| h.ctx.content_rect().expand(1.0).contains_rect(w))
                    {
                        bad.push(format!(
                            "{scope}: the About window {win:?} is not all on the screen"
                        ));
                    }
                    // and the card can be scrolled into the window: the wheel over the window
                    // brings its last line onto the screen, inside the window
                    if place == "about"
                        && let Some(w) = win
                    {
                        h.hover_at(w.center());
                        for _ in 0..20 {
                            h.event(egui::Event::MouseWheel {
                                unit: egui::MouseWheelUnit::Point,
                                delta: egui::vec2(0.0, -200.0),
                                modifiers: egui::Modifiers::NONE,
                                phase: egui::TouchPhase::Move,
                            });
                            h.step();
                        }
                        h.run_steps(4);
                        let card = sf_gui::updateui::card_rect(&h.ctx, place).unwrap_or(r);
                        let seen = w.intersect(h.ctx.content_rect()).expand(1.0);
                        if !seen.contains(card.left_bottom()) {
                            bad.push(format!(
                                "{scope}: the end of the card {card:?} cannot be scrolled into the window {w:?}"
                            ));
                        }
                        h.hover_at(egui::pos2(1.0, 1.0));
                    }
                }
            }
        }
    }
    bad.sort();
    bad.dedup();
    assert!(
        bad.is_empty(),
        "{} offenders:\n{}",
        bad.len(),
        bad.join("\n")
    );
}
