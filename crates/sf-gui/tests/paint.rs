#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The painted pieces of the look (`theme::paint`, phase 2 of `docs/design-study/PHASES.md`),
//! each found by its role and label and driven with real pointer and key events, its colours
//! read from what was really painted and compared with the tokens:
//!
//! * the switch is a check box a click turns on and off, the accent when on;
//! * the segmented control is a radio button per choice, a click and the arrow keys choose, the
//!   chosen one is the raised knob;
//! * the field has the 3:1 edge and its unit inside at the right, in muted text;
//! * the focus ring shows round the control Tab moved to, 2 points away, and goes on a click;
//! * the ribbon's chosen tab and the docks' tabs in front are underlined, not filled;
//! * the selected tree row and the open document tab are raised with the accent mark;
//! * the tooltip is the inverted capsule, in every look and mode, and every text in it has 4.5:1
//!   (the WCAG formula written out again here).

use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Rect, accesskit::Role, epaint::Shape};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::json;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::theme::{self, Look, Mode, Tokens, paint};
use sf_mcp::gate::WriteLevel;

const LOOKS: [Look; 3] = Look::ALL;
const MODES: [Mode; 2] = [Mode::Dark, Mode::Light];

// ------------------------------------------------------------------ contrast, by hand

fn linear(c: u8) -> f64 {
    let s = f64::from(c) / 255.0;
    if s <= 0.039_28 {
        s / 12.92
    } else {
        ((s + 0.055) / 1.055).powf(2.4)
    }
}

fn ratio(a: Color32, b: Color32) -> f64 {
    let l = |c: Color32| 0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b());
    let (x, y) = (l(a), l(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

// ------------------------------------------------------------------ what was painted

/// Every filled rectangle, stroked rectangle and text of the last frame, in paint order.
#[derive(Default)]
struct Painted {
    fills: Vec<(Rect, Color32)>,
    strokes: Vec<(Rect, Color32, f32)>,
    texts: Vec<(String, Rect, Color32)>,
    /// The paint order of each fill and text (what is painted later lies on top).
    fill_at: Vec<usize>,
    text_at: Vec<usize>,
    n: usize,
}

fn walk(s: &Shape, out: &mut Painted) {
    match s {
        Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
        Shape::Rect(r) => {
            out.n += 1;
            if r.fill.a() > 0 && r.blur_width == 0.0 {
                out.fills.push((r.rect, r.fill));
                out.fill_at.push(out.n);
            }
            if r.stroke.width > 0.0 && r.stroke.color.a() > 0 {
                out.strokes.push((r.rect, r.stroke.color, r.stroke.width));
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
            out.n += 1;
            out.texts.push((text, t.visual_bounding_rect(), colour));
            out.text_at.push(out.n);
        }
        _ => {}
    }
}

fn painted<S>(h: &Harness<'_, S>) -> Painted {
    let mut p = Painted::default();
    for c in &h.output().shapes {
        walk(&c.shape, &mut p);
    }
    p
}

fn near(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 0.6 && (a.max - b.max).length() < 0.6
}

// ------------------------------------------------------------------ real events

fn press_at<S>(h: &mut Harness<'_, S>, at: egui::Pos2, button: egui::PointerButton) {
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
}

fn click_at<S>(h: &mut Harness<'_, S>, at: egui::Pos2) {
    press_at(h, at, egui::PointerButton::Primary);
}

fn key<S>(h: &mut Harness<'_, S>, k: egui::Key) {
    h.key_press(k);
    h.run_steps(3);
}

fn centre<S>(h: &Harness<'_, S>, role: Role, name: &str) -> egui::Pos2 {
    h.get_by_role_and_label(role, name).rect().center()
}

fn rect_of<S>(h: &Harness<'_, S>, role: Role, name: &str) -> Rect {
    h.get_by_role_and_label(role, name).rect()
}

fn ticked<S>(h: &Harness<'_, S>, role: Role, name: &str) -> bool {
    h.get_by_role_and_label(role, name)
        .accesskit_node()
        .toggled()
        == Some(egui::accesskit::Toggled::True)
}

/// A bare window dressed in a look, with what `add` puts in it.
fn bare<S: 'static>(
    t: Tokens,
    state: S,
    add: impl FnMut(&mut egui::Ui, &mut S) + 'static,
) -> Harness<'static, S> {
    let mut add = add;
    let mut h = Harness::builder()
        .with_size(egui::vec2(480.0, 240.0))
        .build_ui_state(
            move |ui, s: &mut S| {
                theme::install(ui.ctx(), &t, false);
                add(ui, s);
            },
            state,
        );
    h.run_steps(3);
    h
}

// ------------------------------------------------------------------ switch

#[test]
fn a_switch_is_a_check_box_a_real_click_turns_on_and_off_and_it_takes_the_accent_when_on() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            let mut h = bare(t, false, |ui, on: &mut bool| {
                paint::switch(ui, on, "Show bed");
            });
            assert!(!ticked(&h, Role::CheckBox, "Show bed"));
            let r = rect_of(&h, Role::CheckBox, "Show bed");
            assert!(
                r.width() > paint::SWITCH_W + 20.0,
                "the label is part of it: {r:?}"
            );
            let pill = |h: &Harness<'_, bool>| {
                let p = painted(h);
                p.fills
                    .iter()
                    .find(|(q, _)| {
                        (q.width() - paint::SWITCH_W).abs() < 0.5
                            && (q.height() - paint::SWITCH_H).abs() < 0.5
                    })
                    .map(|(_, c)| *c)
                    .expect("the pill is painted")
            };
            assert_eq!(pill(&h), t.well, "{look:?} {mode:?}: off is the well");
            // the off pill's edge is the field edge, 3:1 on the surface
            let p = painted(&h);
            assert!(
                p.strokes.iter().any(|(_, c, _)| *c == t.field_edge),
                "{look:?} {mode:?}: the off pill has the field edge"
            );
            assert!(ratio(t.field_edge, t.surface) >= 3.0);
            // a click on the label turns it on, a second one off again
            click_at(&mut h, r.right_center() - egui::vec2(6.0, 0.0));
            assert!(*h.state(), "{look:?} {mode:?}: on after a click");
            assert!(ticked(&h, Role::CheckBox, "Show bed"));
            h.run_steps(10);
            assert_eq!(pill(&h), t.accent, "{look:?} {mode:?}: on is the accent");
            assert!(ratio(t.accent, t.surface) >= 3.0);
            click_at(&mut h, r.left_center() + egui::vec2(6.0, 0.0));
            assert!(!*h.state(), "{look:?} {mode:?}: off after the second click");
        }
    }
}

// ------------------------------------------------------------------ segmented

#[derive(Clone, Copy, PartialEq, Debug)]
enum Shape3 {
    Flat,
    Round,
    Pointed,
}

#[test]
fn a_segmented_control_is_radio_buttons_a_click_and_the_arrow_keys_choose_and_the_choice_is_raised()
{
    let t = Tokens::of(Look::Frost, Mode::Light);
    let mut h = bare(t, Shape3::Flat, |ui, v: &mut Shape3| {
        paint::segmented(
            ui,
            v,
            &[
                (Shape3::Flat, "Flat", "Flat shape"),
                (Shape3::Round, "Round", "Round shape"),
                (Shape3::Pointed, "Pointed", "Pointed shape"),
            ],
        );
    });
    let names = ["Flat shape", "Round shape", "Pointed shape"];
    let only = |h: &Harness<'_, Shape3>, want: &str| {
        for n in names {
            assert_eq!(ticked(h, Role::RadioButton, n), n == want, "{n} ({want})");
        }
    };
    only(&h, "Flat shape");
    // the chosen one is the raised knob with the pearl edge, on the well track
    let knob = |h: &Harness<'_, Shape3>, name: &str| {
        let r = rect_of(h, Role::RadioButton, name);
        let p = painted(h);
        p.fills
            .iter()
            .rev()
            .find(|(q, _)| near(*q, r))
            .map(|(_, c)| *c)
    };
    assert_eq!(knob(&h, "Flat shape"), Some(t.raised));
    assert_eq!(knob(&h, "Round shape"), None, "the others lie on the track");
    // and the chosen one is marked by more than its fill: the accent line along its bottom,
    // 3:1 on the knob and on the track (the WCAG formula here); none on the others
    let marked = |h: &Harness<'_, Shape3>, name: &str| {
        let r = rect_of(h, Role::RadioButton, name);
        painted(h).fills.iter().any(|(q, c)| {
            *c == t.accent
                && r.contains_rect(*q)
                && q.width() > 0.4 * r.width()
                && q.height() >= theme::stroke::UNDERLINE - 0.01
                && q.bottom() > r.center().y + 0.3 * r.height()
        })
    };
    assert!(
        marked(&h, "Flat shape"),
        "the chosen one has the accent line"
    );
    assert!(!marked(&h, "Round shape") && !marked(&h, "Pointed shape"));
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            assert!(ratio(t.accent, t.raised) >= 3.0 && ratio(t.accent, t.well) >= 3.0);
        }
    }
    let track = painted(&h)
        .fills
        .iter()
        .rev()
        .find(|(q, _)| q.contains_rect(rect_of(&h, Role::RadioButton, "Pointed shape")))
        .map(|(_, c)| *c);
    assert_eq!(track, Some(t.well));
    // a real click
    let at = centre(&h, Role::RadioButton, "Pointed shape");
    click_at(&mut h, at);
    assert_eq!(*h.state(), Shape3::Pointed);
    only(&h, "Pointed shape");
    assert_eq!(knob(&h, "Pointed shape"), Some(t.raised));
    assert!(marked(&h, "Pointed shape") && !marked(&h, "Flat shape"));
    // the arrow keys move the choice from the one with the focus
    key(&mut h, egui::Key::ArrowLeft);
    assert_eq!(*h.state(), Shape3::Round);
    key(&mut h, egui::Key::ArrowLeft);
    assert_eq!(*h.state(), Shape3::Flat);
    key(&mut h, egui::Key::ArrowLeft);
    assert_eq!(*h.state(), Shape3::Flat, "it stops at the first");
    key(&mut h, egui::Key::ArrowRight);
    assert_eq!(*h.state(), Shape3::Round);
    only(&h, "Round shape");
}

// ------------------------------------------------------------------ field

#[test]
fn a_field_has_the_3_to_1_edge_and_its_unit_inside_at_the_right_in_muted_text() {
    for mode in MODES {
        let t = Tokens::of(Look::Frost, mode);
        let mut h = bare(t, "12.5".to_owned(), |ui, s: &mut String| {
            let r = paint::field(ui, egui::TextEdit::singleline(s).desired_width(160.0), "mm");
            r.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Sprue diameter")
            });
        });
        let field = rect_of(&h, Role::TextInput, "Sprue diameter");
        let p = painted(&h);
        let unit = p
            .texts
            .iter()
            .find(|(s, ..)| s == "mm")
            .expect("the unit is painted");
        assert!(
            field.contains_rect(unit.1),
            "{mode:?}: the unit {:?} is inside the field {field:?}",
            unit.1
        );
        assert!(
            unit.1.center().x > field.center().x,
            "{mode:?}: and right-aligned"
        );
        assert_eq!(unit.2, t.text_muted, "{mode:?}: in muted text");
        assert!(ratio(t.text_muted, t.well) >= 4.5);
        let edge = p
            .strokes
            .iter()
            .find(|(q, ..)| q.contains_rect(unit.1))
            .map(|(_, c, _)| *c);
        assert_eq!(edge, Some(t.field_edge), "{mode:?}: the edge at rest");
        assert!(ratio(t.field_edge, t.surface) >= 3.0);
        // typing goes into the field, not into the unit
        click_at(&mut h, field.left_center() + egui::vec2(10.0, 0.0));
        h.event(egui::Event::Key {
            key: egui::Key::End,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        h.event(egui::Event::Text("0".into()));
        h.run_steps(3);
        assert_eq!(h.state(), "12.50", "{mode:?}");
        // and while typed in, the edge is the focus colour
        let p = painted(&h);
        assert!(
            p.strokes
                .iter()
                .any(|(q, c, w)| *c == t.focus_ring && *w >= 2.0 && q.contains_rect(unit.1)),
            "{mode:?}: the focus edge"
        );
    }
}

// ------------------------------------------------------------------ focus ring

#[test]
fn the_focus_ring_rings_the_control_tab_moved_to_and_a_pointer_press_takes_it_away() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            let mut h = bare(t, (), move |ui, _: &mut ()| {
                let _ = ui.button("First");
                let _ = ui.button("Second");
                paint::focus_ring(ui.ctx(), &theme::tokens(ui.ctx()));
            });
            let ring_round = |h: &Harness<'_, ()>, name: &str| {
                let want = rect_of(h, Role::Button, name).expand(2.0);
                painted(h)
                    .strokes
                    .iter()
                    .any(|(r, c, w)| near(*r, want) && *c == t.focus_ring && *w == 2.0)
            };
            assert!(!ring_round(&h, "First"), "no ring before the keyboard");
            key(&mut h, egui::Key::Tab);
            assert!(
                ring_round(&h, "First"),
                "{look:?} {mode:?}: Tab rings First"
            );
            assert!(!ring_round(&h, "Second"));
            key(&mut h, egui::Key::Tab);
            assert!(ring_round(&h, "Second"), "{look:?} {mode:?}: the next Tab");
            assert!(!ring_round(&h, "First"));
            assert!(ratio(t.focus_ring, t.surface) >= 3.0);
            // a press somewhere else: no ring, even if a control keeps the focus
            click_at(&mut h, egui::pos2(400.0, 200.0));
            assert!(!ring_round(&h, "First") && !ring_round(&h, "Second"));
            assert!(!paint::focus_visible(&h.ctx));
        }
    }
}

#[test]
fn a_text_field_being_typed_in_gets_no_ring_but_its_own_edge() {
    let t = Tokens::of(Look::Frost, Mode::Dark);
    let mut h = bare(t, String::new(), |ui, s: &mut String| {
        let _ = ui.button("First");
        paint::field(ui, egui::TextEdit::singleline(s), "mm");
        paint::focus_ring(ui.ctx(), &theme::tokens(ui.ctx()));
    });
    key(&mut h, egui::Key::Tab);
    key(&mut h, egui::Key::Tab);
    assert!(paint::focus_visible(&h.ctx));
    assert!(
        paint::ring_now(&h.ctx).is_none(),
        "the field shows its own edge"
    );
}

// ------------------------------------------------------------------ the window

fn window(look: Look, dark: bool, live: bool) -> Harness<'static, App> {
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = live;
    let mut shell = Shell::new(vec![d]);
    shell.look = look;
    shell.dark = dark;
    if live {
        let project = std::env::temp_dir().join(format!(
            "sf-paint-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&project).unwrap();
        shell.live = Some(Live::start(
            Some(project),
            None,
            WriteLevel::AskAlways,
            false,
        ));
    }
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(6);
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn underlined(h: &Harness<'static, App>, tab: Rect, t: &Tokens) -> bool {
    let want = paint::underline_rect(tab);
    painted(h)
        .fills
        .iter()
        .any(|(r, c)| near(*r, want) && *c == t.accent)
}

/// Whether some fill covers the middle of the rectangle in one of the colours.
fn filled_in(h: &Harness<'static, App>, r: Rect, colours: &[Color32]) -> bool {
    painted(h)
        .fills
        .iter()
        .any(|(q, c)| q.contains(r.center()) && near(*q, r) && colours.contains(c))
}

#[test]
fn the_chosen_ribbon_tab_is_underlined_in_the_accent_not_filled_and_a_click_moves_the_line() {
    for look in LOOKS {
        for dark in [true, false] {
            let t = Tokens::of_dark(look, dark);
            let mut h = window(look, dark, false);
            let model = rect_of(&h, Role::Button, "3D Model");
            let view = rect_of(&h, Role::Button, "View");
            assert!(underlined(&h, model, &t), "{look:?} {dark}: 3D Model");
            assert!(!underlined(&h, view, &t));
            assert!(
                !filled_in(&h, model, &[t.selected, t.accent_soft, t.raised]),
                "{look:?} {dark}: the chosen tab is a line tab, not a filled one"
            );
            click_at(&mut h, view.center());
            h.hover_at(egui::pos2(700.0, 600.0));
            h.run_steps(3);
            assert!(
                underlined(&h, view, &t),
                "{look:?} {dark}: View after a click"
            );
            assert!(!underlined(&h, model, &t));
        }
    }
}

#[test]
fn the_dock_tabs_in_front_are_underlined_on_a_flat_strip() {
    let t = Tokens::of(Look::Frost, Mode::Dark);
    let h = window(Look::Frost, true, false);
    let model = rect_of(&h, Role::Button, "Model tab");
    assert!(underlined(&h, model, &t), "the Model tab");
    // the strip is the surface, without an outline round the tab
    let p = painted(&h);
    assert!(
        !p.strokes
            .iter()
            .any(|(r, c, _)| near(*r, model) && c.a() > 0),
        "no frame round the dock tab"
    );
    assert!(
        p.fills
            .iter()
            .filter(|(r, _)| r.contains(model.center()))
            .all(|(_, c)| *c == t.surface || *c == t.base || *c == t.hover),
        "the strip is flat"
    );
}

#[test]
fn the_open_document_tab_and_the_selected_tree_row_are_raised_with_the_accent_mark() {
    let t = Tokens::of(Look::Frost, Mode::Dark);
    let mut h = window(Look::Frost, true, true);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    // the document tab
    let tab = h
        .query_all_by_role(Role::Button)
        .filter(|n| {
            let l = n.accesskit_node().label().unwrap_or_default();
            l.starts_with("Part1")
        })
        .max_by(|a, b| a.rect().top().total_cmp(&b.rect().top()))
        .expect("the document tab (the lowest of the Part1 controls)")
        .rect();
    let mark = paint::mark_rect(tab);
    let p = painted(&h);
    assert!(
        p.fills
            .iter()
            .any(|(r, c)| near(*r, mark) && *c == t.accent),
        "the open document's mark at {mark:?}"
    );
    assert!(
        p.fills.iter().any(|(r, c)| near(*r, tab) && *c == t.raised),
        "the open document is raised"
    );
    // a feature row, clicked
    let r = h.state().shell.live.as_ref().unwrap().host.call_as(
        "test",
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 20, "c": 30}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the box", |a| !a.shell.docs[0].features.is_empty());
    h.run_steps(4);
    let name = h.state().shell.docs[0].features[0].name.clone();
    // the row in the tree (the ribbon has a button of the same name)
    fn in_tree(h: &Harness<'static, App>, name: &str) -> (Rect, bool) {
        let n = h
            .query_all_by_role_and_label(Role::Button, name)
            .find(|n| n.rect().left() < 300.0 && n.rect().top() > 150.0)
            .expect("the feature's row in the tree");
        (
            n.rect(),
            n.accesskit_node().toggled() == Some(egui::accesskit::Toggled::True),
        )
    }
    let row = in_tree(&h, &name).0;
    assert!(
        !painted(&h)
            .fills
            .iter()
            .any(|(r, c)| near(*r, paint::mark_rect(row)) && *c == t.accent),
        "no mark before it is chosen"
    );
    click_at(&mut h, row.center());
    h.hover_at(egui::pos2(700.0, 880.0));
    h.run_steps(4);
    let (row, on) = in_tree(&h, &name);
    assert!(on, "the row is selected");
    let p = painted(&h);
    assert!(
        p.fills
            .iter()
            .any(|(r, c)| near(*r, paint::mark_rect(row)) && *c == t.accent),
        "the selected row's mark"
    );
    assert!(
        p.fills.iter().any(|(r, c)| near(*r, row) && *c == t.raised),
        "the selected row is raised, not the soft accent"
    );
}

// ------------------------------------------------------------------ tooltip

#[test]
fn a_tooltip_is_the_inverted_capsule_in_every_look_and_mode_and_its_text_has_4_5_to_1() {
    let (short, long) = sf_gui::tips::tip("Extrude").expect("Extrude has a tip");
    for look in LOOKS {
        for dark in [true, false] {
            let t = Tokens::of_dark(look, dark);
            let mut h = window(look, dark, false);
            let at = centre(&h, Role::Button, "Extrude");
            h.hover_at(at);
            h.run_steps(6);
            let check = |h: &Harness<'static, App>, want: &str| {
                let p = painted(h);
                let (capsule, painted_at) = p
                    .fills
                    .iter()
                    .zip(&p.fill_at)
                    .rev()
                    .find(|((_, c), _)| *c == t.tooltip_bg)
                    .map(|((r, _), n)| (*r, *n))
                    .unwrap_or_else(|| panic!("{look:?} {dark}: no capsule painted"));
                // the texts painted on it (those under it were painted before it)
                let inside: Vec<_> = p
                    .texts
                    .iter()
                    .zip(&p.text_at)
                    .filter(|((_, r, _), n)| **n > painted_at && capsule.contains(r.center()))
                    .map(|(x, _)| x)
                    .collect();
                assert!(
                    inside.iter().any(|(s, ..)| s.contains(want)),
                    "{look:?} {dark}: {want:?} is in the capsule"
                );
                assert!(
                    inside.iter().any(|(s, ..)| s == sf_gui::tips::HINT) || want == long,
                    "{look:?} {dark}: the reminder about the wheel"
                );
                for (s, _, c) in inside {
                    let r = ratio(*c, t.tooltip_bg);
                    assert!(r >= 4.5, "{look:?} {dark}: {s:?} {c:?} is {r:.2}:1");
                }
                // the window's own frame is gone: no popup fill under the capsule
                assert!(
                    !p.fills
                        .iter()
                        .any(|(r, c)| *c == t.overlay && r.contains_rect(capsule)),
                    "{look:?} {dark}: the capsule is not inside a popup frame"
                );
            };
            check(&h, short);
            press_at(&mut h, at, egui::PointerButton::Middle);
            h.run_steps(3);
            check(&h, long);
            let first = long.split('.').next().unwrap();
            assert!(
                painted(&h).texts.iter().any(|(s, ..)| s.contains(first)),
                "{look:?} {dark}: the long text shows"
            );
        }
    }
}

#[test]
fn the_capsule_colours_hold_their_contrast_in_every_look_and_mode() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            for (what, c) in [
                ("text", t.tooltip_text),
                ("muted", paint::tooltip_muted(&t)),
                ("warning", paint::tooltip_warning(&t)),
            ] {
                let r = ratio(c, t.tooltip_bg);
                assert!(r >= 4.5, "{look:?} {mode:?} {what}: {r:.2}:1");
            }
            let f = paint::tooltip_frame(&t);
            assert_eq!(f.fill, t.tooltip_bg);
            assert_eq!(
                f.corner_radius,
                egui::CornerRadius::same(theme::radius::TOOLTIP as u8)
            );
        }
    }
}

#[test]
fn the_ribbon_buttons_are_ghosts_that_rise_under_the_pointer() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            use sf_gui::ribbon::button_ground;
            assert_eq!(button_ground(&t, false, false, false), None, "at rest");
            assert_eq!(button_ground(&t, false, true, false).unwrap().0, t.raised);
            assert_eq!(
                button_ground(&t, false, false, true).unwrap().0,
                t.accent_soft,
                "a dialog open"
            );
            assert_eq!(button_ground(&t, true, true, true).unwrap().0, t.pressed);
        }
    }
    // and in the window: nothing under Extrude until the pointer is on it
    let t = Tokens::of(Look::Frost, Mode::Dark);
    let mut h = window(Look::Frost, true, false);
    let r = rect_of(&h, Role::Button, "Extrude");
    assert!(!filled_in(&h, r, &[t.raised, t.hover]));
    h.hover_at(r.center());
    h.run_steps(4);
    assert!(filled_in(&h, r, &[t.raised]), "it rises under the pointer");
}

// ------------------------------------------------------------------ slider rail and check box

/// The filled rectangles `slider_rail_height` high inside `r`, in paint order.
fn rails(h: &Harness<'_, f32>, r: Rect, rail_h: f32) -> Vec<(Rect, Color32)> {
    painted(h)
        .fills
        .into_iter()
        .filter(|(q, _)| (q.height() - rail_h).abs() < 0.01 && r.expand(1.0).contains_rect(*q))
        .collect()
}

#[test]
fn a_slider_rail_is_seen_on_every_ground_and_left_of_the_knob_it_is_the_accent() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            let rail_h = egui::Style::default().spacing.slider_rail_height;
            let mut h = bare(t, 0.25_f32, |ui, v: &mut f32| {
                let r = paint::slider(ui, egui::Slider::new(v, 0.0..=1.0).show_value(false));
                r.widget_info(|| egui::WidgetInfo::slider(true, f64::from(*v), "Opacity"));
            });
            let s = rect_of(&h, Role::Slider, "Opacity");
            let found = rails(&h, s, rail_h);
            assert_eq!(
                found.len(),
                2,
                "{look:?} {mode:?}: the rail and its filled part"
            );
            let (rail, fill) = (found[0], found[1]);
            assert_eq!(rail.1, t.rail, "{look:?} {mode:?}: the rail");
            assert_eq!(fill.1, t.accent, "{look:?} {mode:?}: left of the knob");
            // the oracle: the WCAG formula here, against the ground the bare window paints
            // (the surface) and the other grounds a slider sits on
            for g in [t.surface, t.overlay, t.raised, t.well, t.hover] {
                assert!(
                    ratio(rail.1, g) >= 3.0,
                    "{look:?} {mode:?}: rail {:?} on {g:?}",
                    rail.1
                );
            }
            assert!(
                ratio(t.raised, t.surface) < 3.0,
                "egui's own rail was not seen"
            );
            // the filled part runs from the left end to the knob, a quarter of the way
            let quarter = rail.0.left() + 0.25 * rail.0.width();
            assert!(fill.0.left() <= rail.0.left() + 0.5, "{fill:?}");
            assert!(
                (fill.0.right() - quarter).abs() < 12.0,
                "{fill:?} {quarter}"
            );
            // a real drag still moves it, and the filled part follows
            let from = egui::pos2(quarter, s.center().y);
            let to = egui::pos2(rail.0.left() + 0.75 * rail.0.width(), s.center().y);
            h.hover_at(from);
            h.step();
            h.event(egui::Event::PointerButton {
                pos: from,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            });
            h.step();
            h.hover_at(to);
            h.step();
            h.event(egui::Event::PointerButton {
                pos: to,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            });
            h.run_steps(3);
            let v = *h.state();
            assert!((v - 0.75).abs() < 0.08, "{look:?} {mode:?}: dragged to {v}");
            let after = rails(&h, s, rail_h);
            assert_eq!(after[0].1, t.rail);
            assert!(after[1].0.right() > fill.0.right() + 0.3 * rail.0.width());
        }
    }
}

#[test]
fn a_disabled_slider_has_a_faded_rail_and_the_knob_and_other_widgets_keep_raised() {
    let t = Tokens::of(Look::Frost, Mode::Dark);
    let rail_h = egui::Style::default().spacing.slider_rail_height;
    let h = bare(t, 0.5_f32, |ui, v: &mut f32| {
        ui.add_enabled_ui(false, |ui| {
            let r = paint::slider(ui, egui::Slider::new(v, 0.0..=1.0).show_value(false));
            r.widget_info(|| egui::WidgetInfo::slider(false, f64::from(*v), "Off"));
        });
        let mut b = true;
        paint::checkbox(ui, &mut b, "Shown");
    });
    let s = rect_of(&h, Role::Slider, "Off");
    let found = rails(&h, s, rail_h);
    assert_eq!(found.len(), 2);
    assert_ne!(found[0].1, t.rail, "faded");
    assert!(found[0].1.a() > 0);
    // egui's widgets keep their fill: the check box is still raised (not the rail)
    let cb = rect_of(&h, Role::CheckBox, "Shown");
    let p = painted(&h);
    assert!(
        p.fills
            .iter()
            .any(|(q, c)| cb.contains_rect(*q) && q.width() < 20.0 && *c == t.raised),
        "the check box keeps raised"
    );
}

/// The painted check-box squares and radio circles near `r`: (rectangle, corner radius).
fn boxes_in(shapes: &[egui::epaint::ClippedShape], r: Rect) -> (Vec<(Rect, f32)>, Vec<f32>) {
    fn go(s: &Shape, r: Rect, b: &mut Vec<(Rect, f32)>, c: &mut Vec<f32>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| go(s, r, b, c)),
            Shape::Rect(q)
                if r.contains_rect(q.rect)
                    && (q.rect.width() - q.rect.height()).abs() < 0.5
                    && (10.0..=20.0).contains(&q.rect.width()) =>
            {
                b.push((q.rect, f32::from(q.corner_radius.nw)));
            }
            Shape::Circle(q) if r.contains(q.center) && q.radius > 5.0 => c.push(q.radius),
            _ => {}
        }
    }
    let (mut b, mut c) = (Vec::new(), Vec::new());
    for s in shapes {
        go(&s.shape, r, &mut b, &mut c);
    }
    (b, c)
}

#[test]
fn a_check_box_is_square_with_small_corners_and_a_radio_button_stays_round() {
    for look in LOOKS {
        for mode in MODES {
            let t = Tokens::of(look, mode);
            let mut h = bare(t, (false, 0_u8), |ui, s: &mut (bool, u8)| {
                paint::checkbox(ui, &mut s.0, "Show bed");
                ui.radio_value(&mut s.1, 0, "First");
                ui.radio_value(&mut s.1, 1, "Second");
            });
            let cb = rect_of(&h, Role::CheckBox, "Show bed");
            let check = |h: &Harness<'_, (bool, u8)>| {
                let (b, _) = boxes_in(&h.output().shapes, cb);
                assert_eq!(b.len(), 1, "{look:?} {mode:?}: one box: {b:?}");
                b[0]
            };
            let (sq, r) = check(&h);
            // square: the corners are a small part of the side (a circle is half of it)
            assert!(
                r <= theme::radius::CHECK && r < 0.25 * sq.width(),
                "{look:?} {mode:?}: corner {r} on a {} box",
                sq.width()
            );
            // the radio buttons are circles
            let rb = rect_of(&h, Role::RadioButton, "First");
            let (b, c) = boxes_in(&h.output().shapes, rb);
            assert!(
                b.is_empty() && !c.is_empty(),
                "{look:?} {mode:?}: {b:?} {c:?}"
            );
            // under the pointer and pressed it stays square, and a real click ticks it
            click_at(&mut h, cb.left_center() + egui::vec2(6.0, 0.0));
            assert!(h.state().0, "{look:?} {mode:?}: ticked by a click");
            assert!(ticked(&h, Role::CheckBox, "Show bed"));
            let (_, r) = check(&h);
            assert!(
                r <= theme::radius::CHECK,
                "{look:?} {mode:?}: hovered corner {r}"
            );
        }
    }
}

#[test]
fn a_tree_row_too_long_for_its_room_ends_in_an_ellipsis_inside_the_room() {
    let t = Tokens::of(Look::Frost, Mode::Dark);
    let name = "XY Plane (hidden) of a part with a long name";
    let h = bare(t, (), move |ui, _: &mut ()| {
        ui.allocate_ui(egui::vec2(120.0, 30.0), |ui| {
            ui.set_clip_rect(ui.max_rect());
            let r = paint::selectable_row(ui, false, name);
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
        });
    });
    let row = rect_of(&h, Role::Button, name);
    // what is painted: the name, shortened (egui keeps the whole text and marks the galley
    // elided, the "..." on its row), inside the room
    let mut shown = Vec::new();
    for c in &h.output().shapes {
        if let Shape::Text(x) = &c.shape
            && x.galley.text().starts_with("XY Plane")
        {
            shown.push((x.galley.elided, x.visual_bounding_rect()));
        }
    }
    assert_eq!(shown.len(), 1, "{shown:?}");
    let (elided, r) = shown[0];
    assert!(elided, "shortened with an ellipsis");
    assert!(r.right() <= row.left() + 121.0, "{r:?} {row:?}");
}
