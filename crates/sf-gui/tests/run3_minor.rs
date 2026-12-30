#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The smaller findings of real-window run 3 (`docs/REAL-WINDOW-TESTS.md`), each driven with real
//! pointer and key events and read from what is painted or from the accessibility tree:
//!
//! * Esc closes the Catalogue (its search field has the keyboard on opening), the Stress check
//!   and Create Sculpt;
//! * the Stress check is its part's window: not shown while another document is in front, back
//!   as it was when its part is; its words leave the status line when it is closed;
//! * the Stress check's Element size field shows its whole hint "automatic";
//! * the status line's words go when another document or another ribbon tab is chosen
//!   ("Selected Solid1", the Sculpt tab's long hint);
//! * no tree name runs past the Model panel's edge (a longer one ends in "...", `tests/paint.rs`);
//! * Create Sculpt says "Resolution" once, and is in the dialog shell with Create the primary;
//! * (run 5) Esc closes the SpaceMouse window, as it closes Settings and About.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, accesskit::Role, epaint::Shape};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const DISCLAIMER: &str = "Indicative result, not a certification";

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    h.state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args)
}

/// A session part with a box, in a window of `size`.
fn window(size: egui::Vec2) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-run3-minor-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(size)
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 10, "b": 100, "c": 5}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.run_steps(4);
    h
}

fn press(h: &mut Harness<'static, App>, at: egui::Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
}

fn click_at(h: &mut Harness<'static, App>, at: egui::Pos2) {
    h.hover_at(at);
    h.step();
    press(h, at, true);
    press(h, at, false);
    h.run_steps(4);
}

/// A real click on the top-most control of this role and name.
fn click(h: &mut Harness<'static, App>, role: Role, name: &str) {
    let at = h
        .get_all_by_role_and_label(role, name)
        .map(|n| n.rect())
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap_or_else(|| panic!("{name}"))
        .center();
    click_at(h, at);
}

/// A real click on a tab's heading in the ribbon's tab strip.
fn tab(h: &mut Harness<'static, App>, name: &str) {
    let at = h
        .query_all_by_label(name)
        .map(|n| n.rect())
        .filter(|r| r.top() < 90.0)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap_or_else(|| panic!("the {name} tab"))
        .center();
    click_at(h, at);
}

fn esc(h: &mut Harness<'static, App>) {
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
}

/// Every painted text: (text, rectangle, clip rectangle).
fn texts(h: &Harness<'static, App>) -> Vec<(String, Rect, Rect)> {
    fn walk(s: &Shape, clip: Rect, out: &mut Vec<(String, Rect, Rect)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, clip, out)),
            // (a shortened text keeps its whole text; the "..." is on its last row)
            Shape::Text(t) => {
                let text = if t.galley.elided {
                    format!("{}\u{2026}", t.galley.text())
                } else {
                    t.galley.text().to_owned()
                };
                out.push((text, t.visual_bounding_rect(), clip));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, c.clip_rect, &mut out);
    }
    out
}

/// A second part (New, then New part) in front.
fn second_part(h: &mut Harness<'static, App>) {
    click(h, Role::Button, "New");
    click(h, Role::Button, "New part");
    settle(h, "Part2", |a| {
        a.shell.docs.len() == 2 && a.shell.docs[1].id.is_some()
    });
    h.run_steps(4);
    assert_eq!(h.state().shell.active, 1);
}

/// A real click on the tab of document `i`.
fn doc_tab(h: &mut Harness<'static, App>, i: usize) {
    let title = h.state().shell.docs[i].title.clone();
    // (the tab is named after the document, with "(unsaved)" while it has changes)
    let at = h
        .query_all_by(|n| {
            n.label()
                .is_some_and(|l| l == title || l.starts_with(&format!("{title} (")))
        })
        .map(|n| n.rect())
        .filter(|r| r.top() > 90.0)
        .min_by(|a, b| a.top().total_cmp(&b.top()))
        .unwrap_or_else(|| panic!("the tab of {title}"))
        .center();
    click_at(h, at);
}

fn stress_shown(h: &Harness<'static, App>) -> bool {
    h.query_by_label(DISCLAIMER).is_some()
}

#[test]
fn esc_closes_the_catalogue_with_its_search_field_typed_in() {
    let mut h = window(egui::vec2(1400.0, 900.0));
    tab(&mut h, "3D Model");
    click(&mut h, Role::Button, "Catalogue");
    settle(&mut h, "the catalogue", |a| {
        a.shell.catalogue.as_ref().is_some_and(|c| c.open)
    });
    h.run_steps(4);
    // a real click into its search field and a letter typed there: it has the keyboard
    click(&mut h, Role::TextInput, "Search the catalogue");
    h.event(egui::Event::Text("g".into()));
    h.run_steps(3);
    assert!(
        h.ctx.egui_wants_keyboard_input(),
        "the search field has the keyboard"
    );
    esc(&mut h);
    assert!(
        !h.state().shell.catalogue.as_ref().is_some_and(|c| c.open),
        "Esc closed the catalogue"
    );
}

#[test]
fn the_stress_check_stays_with_its_part_esc_closes_it_and_its_words_go_from_the_status_line() {
    let mut h = window(egui::vec2(1400.0, 900.0));
    tab(&mut h, "Inspect");
    click(&mut h, Role::Button, "Stress check");
    settle(&mut h, "the setup", |a| a.shell.stress.setup.is_some());
    h.run_steps(4);
    assert!(stress_shown(&h), "open over its part");
    // the whole hint of the Element size field is painted, inside the field
    let field = h
        .get_by_role_and_label(Role::TextInput, "Element size")
        .rect();
    let hint: Vec<_> = texts(&h)
        .into_iter()
        .filter(|(s, r, _)| s.starts_with("automa") && field.intersects(*r))
        .collect();
    assert_eq!(hint.len(), 1, "{hint:?}");
    assert_eq!(hint[0].0, sf_gui::analysisui::MESH_HINT, "not cut short");
    assert!(
        field.expand(1.0).contains_rect(hint[0].1),
        "{hint:?} in {field:?}"
    );

    // another document in front: the window is not there; back on its part it is
    second_part(&mut h);
    assert!(!stress_shown(&h), "not over Part2");
    assert!(h.state().shell.stress.open, "still open for its part");
    doc_tab(&mut h, 0);
    h.run_steps(6);
    assert_eq!(h.state().shell.active, 0);
    assert!(stress_shown(&h), "back over Part1");

    // its words were in the status line; Esc closes it and they go
    h.state_mut().shell.status = format!("Stress check: {DISCLAIMER}");
    h.run_steps(2);
    esc(&mut h);
    assert!(!h.state().shell.stress.open, "Esc closed it");
    assert!(!stress_shown(&h));
    assert!(
        !h.state().shell.status.contains(DISCLAIMER),
        "status: {}",
        h.state().shell.status
    );
}

#[test]
fn the_status_line_forgets_the_words_of_another_document_and_a_tab_hint_when_the_tab_is_left() {
    let mut h = window(egui::vec2(1400.0, 900.0));
    second_part(&mut h);
    doc_tab(&mut h, 0);
    h.run_steps(6);
    assert_eq!(h.state().shell.active, 0);
    // what a selection in Part1 says (the words of run 3)
    h.state_mut().shell.status = "Selected Solid1".into();
    h.run_steps(3);
    let said = h.state().shell.status.clone();
    assert_eq!(said, "Selected Solid1", "kept while Part1 is in front");
    // Part2 in front (a real click on its tab): the words said about Part1 go
    doc_tab(&mut h, 1);
    h.run_steps(6);
    assert_eq!(h.state().shell.active, 1);
    assert_ne!(h.state().shell.status, said, "the words of Part1 stayed");
    // the Sculpt tab's long hint goes when another tab is chosen
    tab(&mut h, "Sculpt");
    h.run_steps(4);
    assert_eq!(h.state().shell.status, sf_gui::sculptui::FIRST_HINT);
    tab(&mut h, "3D Model");
    h.run_steps(3);
    assert_ne!(h.state().shell.status, sf_gui::sculptui::FIRST_HINT);
    // words said in the frame a tab is chosen stay (they belong to the new tab)
    tab(&mut h, "Sculpt");
    h.run_steps(4);
    assert_eq!(h.state().shell.status, sf_gui::sculptui::FIRST_HINT);
}

#[test]
fn no_tree_name_runs_past_the_panel_edge_at_1280_by_720_and_150_percent() {
    let mut h = window(egui::vec2(1280.0, 720.0));
    h.state_mut().shell.ui_scale = 1.5;
    h.run_steps(8);
    let long: Vec<_> = texts(&h)
        .into_iter()
        .filter(|(s, ..)| s.starts_with("XY Plane"))
        .collect();
    assert!(!long.is_empty(), "the XY Plane row is painted");
    for (s, r, clip) in &long {
        // what is painted is all seen: nothing runs past the clip rectangle of the panel
        assert!(
            r.right() <= clip.right() + 0.5,
            "{s:?} runs out of its clip: {r:?} {clip:?}"
        );
        assert!(
            s == "XY Plane (hidden)" || s.ends_with('\u{2026}'),
            "{s:?} is shortened with an ellipsis"
        );
    }
}

#[test]
fn create_sculpt_says_resolution_once_is_in_the_dialog_shell_and_esc_closes_it() {
    let mut h = window(egui::vec2(1400.0, 900.0));
    tab(&mut h, "Sculpt");
    click(&mut h, Role::Button, "Create Sculpt");
    settle(&mut h, "the window", |a| a.shell.sculpt.create_open);
    h.run_steps(4);
    let win = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::sculptui::W_CREATE)))
        .expect("the Create Sculpt window");
    let said: Vec<_> = texts(&h)
        .into_iter()
        .filter(|(s, r, _)| s.contains("Resolution") && win.contains_rect(*r))
        .collect();
    assert_eq!(said.len(), 1, "{said:?}");
    // the shell: the hint and the one primary (the accent under "Create")
    assert!(
        texts(&h)
            .iter()
            .any(|(s, r, _)| s == sf_gui::dialogshell::ESC_HINT && win.contains_rect(*r))
    );
    let t = sf_gui::theme::tokens(&h.ctx);
    let create = h.get_by_role_and_label(Role::Button, "Create").rect();
    let mut primary = false;
    for c in &h.output().shapes {
        if let Shape::Rect(r) = &c.shape
            && r.fill == t.accent
            && r.rect.contains(create.center())
        {
            primary = true;
        }
    }
    assert!(primary, "Create is the primary");
    esc(&mut h);
    assert!(!h.state().shell.sculpt.create_open, "Esc closed it");
}

#[test]
fn esc_closes_the_spacemouse_window() {
    let mut h = window(egui::vec2(1400.0, 900.0));
    tab(&mut h, "View");
    click(&mut h, Role::Button, "SpaceMouse");
    settle(&mut h, "the SpaceMouse window", |a| a.shell.sm.open);
    h.run_steps(4);
    esc(&mut h);
    assert!(!h.state().shell.sm.open, "Esc closed the SpaceMouse window");
}

/// Real-window run 5: at 1280x720 the SpaceMouse window reached over the status bar, Reset and
/// Done were at the end of its scrolled body, and it was not in the dialog shell. It is in the
/// shell (the title with its purpose and the close cross, "Esc closes" in a footer that stays in
/// sight with Done the one primary), kept between the ribbon and the status bar, at every
/// interface size.
#[test]
fn the_spacemouse_window_is_in_the_dialog_shell_with_its_footer_in_sight_above_the_status_bar() {
    for scale in [1.0_f32, 1.25, 1.5] {
        let mut h = window(egui::vec2(1280.0, 720.0));
        h.state_mut().shell.ui_scale = scale;
        h.run_steps(4);
        h.state_mut().shell.sm.open = true;
        h.run_steps(10);
        let win = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new(sf_gui::mouse3d::WINDOW)))
            .expect("the SpaceMouse window");
        let s = &h.state().shell;
        let (ribbon, middle) = (s.ribbon_rect, s.central);
        assert!(
            win.bottom() <= middle.bottom() + 0.5,
            "at {scale}: {win:?} over the status bar (the middle ends at {})",
            middle.bottom()
        );
        assert!(
            win.top() >= ribbon.bottom() - 0.5,
            "at {scale}: {win:?} over the ribbon {ribbon:?}"
        );
        let painted = texts(&h);
        let has = |words: &str| {
            painted
                .iter()
                .any(|(t, r, clip)| t == words && win.contains_rect(*r) && clip.contains_rect(*r))
        };
        assert!(has("SpaceMouse"), "at {scale}: the title is painted");
        assert!(
            has(sf_gui::sketchimage::ESC_CLOSES),
            "at {scale}: the footer's hint"
        );
        h.get_by_role_and_label(Role::Button, sf_gui::dialogshell::CLOSE);
        // the footer: in sight without scrolling, at the bottom of the window, Done the primary
        for b in ["Done", "Reset"] {
            let r = h.get_by_role_and_label(Role::Button, b).rect();
            assert!(win.contains_rect(r), "at {scale}: {b} {r:?} in {win:?}");
            assert!(
                win.bottom() - r.bottom() < 40.0,
                "at {scale}: {b} {r:?} in the footer of {win:?}"
            );
            assert!(
                has(b),
                "at {scale}: {b} is painted where it is (not scrolled away)"
            );
        }
        let done = h.get_by_role_and_label(Role::Button, "Done").rect();
        let reset = h.get_by_role_and_label(Role::Button, "Reset").rect();
        assert!(
            reset.right() < done.left(),
            "at {scale}: Reset left of Done"
        );
        let t = sf_gui::theme::tokens(&h.ctx);
        let accent_under_done = h.output().shapes.iter().any(|c| {
            matches!(&c.shape, Shape::Rect(r) if r.fill == t.accent && r.rect.contains(done.center()))
        });
        assert!(accent_under_done, "at {scale}: Done is the primary");
        // the cross closes it
        let cross = h
            .get_by_role_and_label(Role::Button, sf_gui::dialogshell::CLOSE)
            .rect()
            .center();
        click_at(&mut h, cross);
        assert!(!h.state().shell.sm.open, "at {scale}: the cross closed it");
    }
}

/// Real-window run, 22 Dec 2026: Esc left the animation, film, Look, Render and Flat pattern windows
/// open. It closes one at a time, the one opened from another first.
#[test]
fn esc_closes_the_film_animation_look_render_and_flat_pattern_windows_one_at_a_time() {
    let mut h = window(egui::vec2(1600.0, 900.0));
    {
        let s = &mut h.state_mut().shell;
        s.sheet_unfold_open();
        s.animate_open();
        s.anim_timeline_open();
        s.look_open(sf_gui::lookui::Page::Lights);
        s.render_open();
        s.film_edit_open();
    }
    h.run_steps(6);
    let open = |h: &Harness<'static, App>| {
        let s = &h.state().shell;
        [
            s.video.edit.open,
            s.anim.tl.open,
            s.picture_ui.open,
            s.look_win.open,
            s.anim.open,
            s.sheet.open,
        ]
    };
    assert_eq!(open(&h), [true; 6]);
    // Publish and the Film editor stand in the same place: one at a time
    h.state_mut().shell.film_publish_open();
    h.run_steps(3);
    assert!(h.state().shell.video.publish.open && !h.state().shell.video.edit.open);
    h.state_mut().shell.film_edit_open();
    h.run_steps(3);
    assert!(!h.state().shell.video.publish.open);
    h.state_mut().shell.film_publish_open();
    h.run_steps(3);
    esc(&mut h);
    assert!(!h.state().shell.video.publish.open);
    for closed in 1..6 {
        esc(&mut h);
        let now = open(&h);
        assert!(
            now[..=closed].iter().all(|o| !o) && now[closed + 1..].iter().all(|o| *o),
            "after {closed}: {now:?}"
        );
    }
}

/// Real-window run, 22 Dec 2026: over an assembly the Flat pattern window said "is a assembly, not a
/// part" and asked for a pattern that cannot be.
#[test]
fn the_flat_pattern_window_waits_while_an_assembly_is_in_front() {
    let mut h = window(egui::vec2(1400.0, 900.0));
    h.state_mut().shell.sheet_unfold_open();
    settle(&mut h, "the answer", |a| a.shell.sheet.answers > 0);
    h.run_steps(5);
    assert!(h.query_by_label("Flat pattern").is_some());
    let answers = h.state().shell.sheet.answers;
    let r = call(&h, "assembly.new", json!({}));
    assert_eq!(r["ok"], json!(true), "{r}");
    settle(&mut h, "the assembly", |a| a.shell.docs.len() == 2);
    h.state_mut().shell.active = 1;
    h.run_steps(20);
    assert!(h.query_by_label("Flat pattern").is_none());
    assert_eq!(h.state().shell.sheet.answers, answers);
    h.state_mut().shell.active = 0;
    h.run_steps(5);
    assert!(h.query_by_label("Flat pattern").is_some());
}
