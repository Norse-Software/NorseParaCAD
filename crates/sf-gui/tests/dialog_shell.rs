#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The dialog shell (phase 3 of the new look), driven with real pointer events and checked
//! against what is really painted: a feature dialog has its title in the heading size and the
//! strong text colour with its purpose line under it (the short tip of its button, also the
//! window's accessibility description), the footer "Esc cancels  [Cancel] [OK]" with OK as the
//! one primary button (the accent with the text on it, an ordinary grey button while it cannot be
//! used), the units inside the fields, a title row that moves the window (and a body that does
//! not), and the close cross of the windows that have one (Section, Material, Settings, the
//! catalogue) with its tip. The catalogue is two panes: the kinds at the left, the chosen one
//! raised with the accent mark, its form at the right; its primary is "Make a part" in a part and
//! "Add to the assembly" in an assembly. The colours are the tokens of the look in front; the
//! contrast is worked out here from the WCAG formula, not with the program's own helper.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Rect, epaint::Shape};
use egui::accesskit::Role;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::dialogshell;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_gui::theme::{self, Look, Mode, Tokens};
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn window_sized(size: egui::Vec2, kind: Kind) -> Harness<'static, App> {
    window_laid_out(size, kind, theme::Layout::Classic)
}

fn window_laid_out(size: egui::Vec2, kind: Kind, layout: theme::Layout) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-dlg-shell-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", kind, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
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
    h.ctx
        .global_style_mut(|s| s.interaction.tooltip_delay = 0.0);
    h.run_steps(3);
    settle(&mut h, "the document", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    h
}

fn window() -> Harness<'static, App> {
    window_sized(egui::vec2(1600.0, 1000.0), Kind::Part)
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn call(h: &Harness<'static, App>, name: &str, args: Value) -> Value {
    let r = h
        .state()
        .shell
        .live
        .as_ref()
        .unwrap()
        .host
        .call_as("test", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r
}

/// A box with a sketch of a circle on it.
fn part(h: &mut Harness<'static, App>) {
    call(
        h,
        "feature.add_primitive",
        json!({"a": 80, "b": 60, "c": 20}),
    );
    let s = call(h, "sketch.new", json!({"plane": "XY"}))["result"]["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_circle",
        json!({"sketch": s, "center": [40, 30], "radius": 10}),
    );
    settle(h, "the sketch", |a| {
        a.shell.docs[0].features.iter().any(|f| f.id == s) && !a.shell.docs[0].bodies.is_empty()
    });
    h.run_steps(3);
}

fn quiet(h: &mut Harness<'static, App>) {
    for _ in 0..2 {
        settle(h, "the preview", |a| {
            a.shell.dialog.as_ref().is_none_or(|d| !d.inflight)
        });
        h.run_steps(4);
    }
}

fn dialog_rect(h: &Harness<'static, App>) -> Rect {
    h.ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::featureui::DIALOG_WINDOW)))
        .expect("the dialog")
}

/// Every text painted: its words, where, its colour and its size.
fn texts(h: &Harness<'static, App>) -> Vec<(String, Rect, Color32, f32)> {
    fn walk(s: &Shape, out: &mut Vec<(String, Rect, Color32, f32)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            Shape::Text(t) => {
                let first = t.galley.job.sections.first();
                let colour = t.override_text_color.unwrap_or_else(|| match first {
                    Some(s) if s.format.color != Color32::PLACEHOLDER => s.format.color,
                    _ => t.fallback_color,
                });
                let size = first.map_or(0.0, |s| s.format.font_id.size);
                out.push((
                    t.galley.text().to_owned(),
                    t.visual_bounding_rect(),
                    colour,
                    size,
                ));
            }
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// Every filled rectangle painted, in order.
fn fills(h: &Harness<'static, App>) -> Vec<(Rect, Color32)> {
    fn walk(s: &Shape, out: &mut Vec<(Rect, Color32)>) {
        match s {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            Shape::Rect(r) if r.fill.a() > 0 => out.push((r.rect, r.fill)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    for c in &h.output().shapes {
        walk(&c.shape, &mut out);
    }
    out
}

/// The last fill painted that holds the middle of `r` (the ground the control is drawn on).
fn ground_of(h: &Harness<'static, App>, r: Rect) -> Option<Color32> {
    fills(h)
        .into_iter()
        .rev()
        .find(|(q, _)| q.contains(r.center()) && q.width() <= r.width() + 4.0)
        .map(|(_, c)| c)
}

/// WCAG 2 contrast, written here from the formula.
fn wcag(a: Color32, b: Color32) -> f64 {
    let lum = |c: Color32| {
        let ch = |v: u8| {
            let v = f64::from(v) / 255.0;
            if v <= 0.040_45 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r()) + 0.7152 * ch(c.g()) + 0.0722 * ch(c.b())
    };
    let (x, y) = (lum(a), lum(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

fn tokens(h: &Harness<'static, App>) -> Tokens {
    theme::tokens(&h.ctx)
}

fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, by: egui::Vec2) {
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    let steps = 6;
    for k in 1..=steps {
        h.event(egui::Event::PointerMoved(
            from + by * (k as f32 / steps as f32),
        ));
        h.step();
    }
    h.event(egui::Event::PointerButton {
        pos: from + by,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    h.run_steps(3);
}

fn middle(h: &mut Harness<'static, App>, at: egui::Pos2) {
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Middle,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
}

// ------------------------------------------------------------------ the units

#[test]
fn a_unit_in_a_label_moves_into_the_field_and_the_rest_of_the_label_stays() {
    use sf_gui::featureui::split_unit;
    // (label, what is shown beside the field, the unit in it), written here by hand
    for (label, shown, unit) in [
        ("Depth (mm)", "Depth", "mm"),
        ("Draft angle (degrees)", "Draft angle", "deg"),
        (
            "Sprue diameter (mm, 0 = none)",
            "Sprue diameter (0 = none)",
            "mm",
        ),
        (
            "Gap (mm, empty: the sheet's)",
            "Gap (empty: the sheet's)",
            "mm",
        ),
        ("Count", "Count", ""),
        ("Direction (+Z)", "Direction (+Z)", ""),
        ("Edge (blank: found)", "Edge (blank: found)", ""),
        ("Place its origin at (mm)", "Place its origin at", "mm"),
    ] {
        let (s, u) = split_unit(label);
        assert_eq!((s.as_ref(), u), (shown, unit), "{label}");
    }
}

#[test]
fn the_extrude_distance_shows_its_unit_inside_the_field_and_keeps_its_whole_name() {
    let mut h = window();
    part(&mut h);
    assert!(h.state_mut().shell.feature_dialog_open("Extrude"));
    h.run_steps(3);
    quiet(&mut h);
    let spec = sf_gui::featuredlg::spec_for("Extrude").unwrap();
    let field = spec
        .fields
        .iter()
        .find(|f| {
            f.label.ends_with(" (mm)") && matches!(f.kind, sf_gui::featuredlg::FieldKind::Expr(_))
        })
        .expect("a field in mm");
    let shown = field.label.strip_suffix(" (mm)").unwrap();
    // the box is found by its whole label, as before
    let edit = h.get_by_role_and_label(Role::TextInput, field.label).rect();
    // the label beside it says the name without the unit
    let painted = texts(&h);
    assert!(
        painted.iter().any(|(t, r, _, _)| t == shown
            && r.right() <= edit.left() + 1.0
            && (r.center().y - edit.center().y).abs() < edit.height()),
        "{shown} beside the field"
    );
    assert!(
        !painted.iter().any(|(t, _, _, _)| t == field.label),
        "the whole label with the unit is not painted"
    );
    // the unit is inside the field, at its right, in the muted colour
    let t = tokens(&h);
    let (_, ur, uc, _) = painted
        .iter()
        .find(|(s, r, _, _)| s == "mm" && edit.expand(1.0).contains_rect(*r))
        .expect("mm inside the field");
    assert!(
        ur.right() > edit.center().x,
        "the unit is at the right: {ur:?} in {edit:?}"
    );
    assert_eq!(*uc, t.text_muted);
}

// ------------------------------------------------------------------ the title, the footer

#[test]
fn a_feature_dialog_has_the_shell_title_purpose_and_footer_with_ok_as_the_one_primary() {
    let mut h = window();
    part(&mut h);
    assert!(h.state_mut().shell.feature_dialog_open("Extrude"));
    h.run_steps(3);
    quiet(&mut h);
    let t = tokens(&h);
    let win = dialog_rect(&h);
    let painted = texts(&h);
    // the title: at the top of the window, 18 points, the strong text
    let (_, title, colour, size) = painted
        .iter()
        .find(|(s, r, _, _)| s == "Extrude" && win.contains_rect(*r))
        .expect("the title in the window");
    assert!(
        (size - theme::text::HEADING).abs() < 0.01,
        "title size {size}"
    );
    assert_eq!(*colour, t.text_strong);
    assert!(
        title.top() - win.top() < 2.0 * theme::size::WINDOW_MARGIN,
        "{title:?} in {win:?}"
    );
    // the purpose: the short tip of the button, under the title, muted
    let (purpose, _) = sf_gui::tips::tip("Extrude").unwrap();
    let (_, pr, pc, _) = painted
        .iter()
        .find(|(s, r, _, _)| s == purpose && win.contains_rect(*r))
        .expect("the purpose line");
    assert!(pr.top() >= title.bottom() - 0.5, "{pr:?} under {title:?}");
    assert_eq!(*pc, t.text_muted);
    // ... which is the window's description too, and the window keeps the title as its name
    let node = h.get_by_role_and_label(Role::Window, "Extrude");
    assert_eq!(
        node.accesskit_node().description().as_deref(),
        Some(purpose)
    );
    // the title is not a second node a test (or a screen reader) would find in the window
    let inside: Vec<Role> = h
        .query_all_by_label("Extrude")
        .filter(|n| win.contains_rect(n.rect()))
        .map(|n| n.accesskit_node().role())
        .collect();
    assert_eq!(
        inside,
        [Role::Window],
        "only the window is named Extrude in it"
    );

    // the footer: the hint at the left, Cancel, then OK at the right
    let ok = h.get_by_role_and_label(Role::Button, "OK").rect();
    let cancel = h.get_by_role_and_label(Role::Button, "Cancel").rect();
    let (_, hint, hc, _) = painted
        .iter()
        .find(|(s, r, _, _)| s == dialogshell::ESC_HINT && win.contains_rect(*r))
        .expect("the hint");
    assert_eq!(*hc, t.text_muted);
    assert!(hint.right() < cancel.left(), "{hint:?} {cancel:?}");
    assert!(cancel.right() < ok.left(), "{cancel:?} {ok:?}");
    assert!(
        win.right() - ok.right() <= theme::size::WINDOW_MARGIN + 3.0,
        "OK at the right edge: {ok:?} in {win:?}"
    );
    assert!((ok.top() - cancel.top()).abs() < 0.5);
    // a hairline over the footer, across the window, in the border colour
    assert!(
        fills(&h).iter().any(|(r, c)| *c == t.border
            && r.height() <= 1.5
            && r.bottom() <= ok.top()
            && r.bottom() > ok.top() - 30.0
            && r.width() > win.width() * 0.8),
        "the footer's hairline"
    );
    // OK can be used (the sketch is chosen): the accent with the text on it; Cancel is not
    let can = !h
        .get_by_role_and_label(Role::Button, "OK")
        .accesskit_node()
        .is_disabled();
    assert!(can, "OK can be used");
    assert_eq!(
        ground_of(&h, ok),
        Some(t.accent),
        "OK is filled with the accent"
    );
    assert_ne!(ground_of(&h, cancel), Some(t.accent), "Cancel is not");
    let (_, _, ink, _) = painted
        .iter()
        .find(|(s, r, _, _)| s == "OK" && ok.contains_rect(*r))
        .expect("the text of OK");
    assert_eq!(*ink, t.text_on_accent);
}

#[test]
fn ok_that_cannot_be_used_is_a_grey_button_not_a_faded_accent() {
    let mut h = window();
    // a fillet with no edge chosen: OK waits
    part(&mut h);
    assert!(h.state_mut().shell.feature_dialog_open("Fillet"));
    h.run_steps(3);
    quiet(&mut h);
    let node = h.get_by_role_and_label(Role::Button, "OK");
    assert!(node.accesskit_node().is_disabled(), "OK waits for an edge");
    let ok = node.rect();
    let t = tokens(&h);
    let ground = ground_of(&h, ok);
    assert_ne!(ground, Some(t.accent));
    // egui's grey-out of a raised button, not an accent of any strength
    assert!(
        ground.is_some_and(|g| wcag(g, t.accent) > 1.4),
        "{ground:?} against the accent {:?}",
        t.accent
    );
}

#[test]
fn the_text_on_the_primary_button_has_4_5_to_1_at_rest_under_the_pointer_and_pressed_in_every_look()
{
    for look in Look::ALL {
        for mode in [Mode::Dark, Mode::Light] {
            let t = Tokens::of(look, mode);
            let fills = dialogshell::primary_fills(&t);
            assert_eq!(
                fills[0], t.accent,
                "{look:?} {mode:?}: at rest it is the accent"
            );
            for (k, f) in fills.iter().enumerate() {
                let c = wcag(t.text_on_accent, *f);
                assert!(c >= 4.5, "{look:?} {mode:?} state {k}: {c:.2}");
            }
            // under the pointer and pressed it can be told from the rest
            assert_ne!(fills[1], fills[0]);
            assert_ne!(fills[2], fills[1]);
        }
    }
}

#[test]
fn esc_closes_a_feature_dialog_and_cancel_left_of_ok_closes_it_too() {
    let mut h = window();
    part(&mut h);
    assert!(h.state_mut().shell.feature_dialog_open("Extrude"));
    h.run_steps(3);
    quiet(&mut h);
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.dialog.is_none(), "Esc cancels");
    assert!(h.state_mut().shell.feature_dialog_open("Extrude"));
    h.run_steps(3);
    quiet(&mut h);
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(3);
    assert!(h.state().shell.dialog.is_none(), "Cancel closes it");
}

// ------------------------------------------------------------------ moving the window

#[test]
fn the_title_row_moves_the_dialog_and_a_drag_on_its_body_does_not() {
    let mut h = window();
    part(&mut h);
    assert!(h.state_mut().shell.feature_dialog_open("Extrude"));
    h.run_steps(3);
    quiet(&mut h);
    let before = dialog_rect(&h);
    // the middle of the title row, left of where a close cross would be
    let title_at = before.left_top() + egui::vec2(60.0, theme::size::WINDOW_MARGIN + 8.0);
    // (to the right: the window opens at the left edge of the view, where this model leaves it
    // room, since 2026-12-08)
    let by = egui::vec2(120.0, 40.0);
    drag(&mut h, title_at, by);
    let after = dialog_rect(&h);
    let moved = after.min - before.min;
    assert!(
        (moved - by).length() <= 2.0,
        "the dialog went {moved:?}, the pointer {by:?}"
    );
    // a press on the hairline over the footer (the body, no control) drags nothing
    let ok = h.get_by_role_and_label(Role::Button, "OK").rect();
    let body_at = egui::pos2(after.left() + 30.0, ok.top() - 2.0 * theme::space::SM);
    drag(&mut h, body_at, egui::vec2(-80.0, 30.0));
    let again = dialog_rect(&h);
    assert!(
        (again.min - after.min).length() <= 0.5,
        "the body moved the window: {after:?} -> {again:?}"
    );
}

// ------------------------------------------------------------------ the close cross

fn cross_in(h: &Harness<'static, App>, win: Rect) -> Rect {
    h.get_all_by_role_and_label(Role::Button, dialogshell::CLOSE)
        .find(|n| win.contains_rect(n.rect()))
        .expect("a close cross in the window")
        .rect()
}

#[test]
fn the_close_cross_closes_section_material_and_settings_and_the_wheel_opens_its_long_tip() {
    let mut h = window();
    part(&mut h);
    for which in ["Section", "Material", "Settings"] {
        {
            let s = &mut h.state_mut().shell;
            match which {
                "Section" => s.section_open = true,
                "Material" => s.material_open = true,
                _ => s.settings_open = true,
            }
        }
        h.run_steps(4);
        let win = h
            .ctx
            .memory(|m| m.area_rect(egui::Id::new(which)))
            .unwrap_or_else(|| panic!("the {which} window"));
        let cross = cross_in(&h, win);
        // top right of the window, in the title row
        assert!(
            win.right() - cross.right() <= theme::size::WINDOW_MARGIN + 2.0,
            "{which}"
        );
        assert!(
            cross.top() - win.top() <= theme::size::WINDOW_MARGIN + 2.0,
            "{which}"
        );
        // the title of the window is painted in the heading size at its top left
        let t = tokens(&h);
        assert!(
            texts(&h).iter().any(|(s, r, c, z)| s == which
                && win.contains_rect(*r)
                && *c == t.text_strong
                && (z - theme::text::HEADING).abs() < 0.01),
            "{which}: the title"
        );
        if which == "Section" {
            let (short, long) = sf_gui::tips::tip(dialogshell::TIP_KEYS[0]).unwrap();
            h.hover_at(cross.center());
            h.run_steps(4);
            assert!(
                h.query_all_by_label(short).next().is_some(),
                "the short tip"
            );
            assert!(h.query_by_label(long).is_none());
            middle(&mut h, cross.center());
            h.run_steps(3);
            h.get_by_label(long);
        }
        h.get_all_by_role_and_label(Role::Button, dialogshell::CLOSE)
            .find(|n| win.contains_rect(n.rect()))
            .unwrap()
            .click();
        h.run_steps(4);
        let s = &h.state().shell;
        let open = match which {
            "Section" => s.section_open,
            "Material" => s.material_open,
            _ => s.settings_open,
        };
        assert!(!open, "{which} is closed by its cross");
    }
}

// ------------------------------------------------------------------ the catalogue

fn listed(h: &mut Harness<'static, App>) {
    settle(h, "the list", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.loaded && !c.want && c.in_flight == 0)
    });
    h.run_steps(3);
}

fn catalogue_rect(h: &Harness<'static, App>) -> Rect {
    h.ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)))
        .expect("the catalogue")
}

#[test]
fn the_catalogue_is_two_panes_with_the_chosen_kind_marked_and_make_a_part_the_primary() {
    let mut h = window();
    h.state_mut().shell.catalogue_open();
    h.run_steps(3);
    listed(&mut h);
    let t = tokens(&h);
    let win = catalogue_rect(&h);
    assert!(win.width() <= sf_gui::catalogueui::WIDTH + 1.0, "{win:?}");
    // nothing chosen: the right pane says what to do, and Make a part waits
    let make = h.get_by_role_and_label(Role::Button, "Make a part");
    assert!(make.accesskit_node().is_disabled());
    const NUT: &str = "ISO 4032 Hex nut";
    let row = h.get_by_label(NUT).rect();
    h.get_by_label(NUT).click();
    h.run_steps(3);
    settle(&mut h, "the read-out", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.dims_asking.is_none() && !c.dims.is_empty())
    });
    h.run_steps(3);
    // the row chosen: raised, with the accent mark on its leading edge (selected to a reader)
    let node = h.get_by_label(NUT);
    assert_eq!(
        node.accesskit_node().toggled(),
        Some(egui::accesskit::Toggled::True)
    );
    let fills = fills(&h);
    assert!(
        fills
            .iter()
            .any(|(r, c)| *c == t.raised && r.contains(row.center())),
        "the chosen row is raised"
    );
    assert!(
        fills.iter().any(|(r, c)| *c == t.accent
            && (r.width() - theme::size::MARK_W).abs() < 0.5
            && (r.left() - row.left()).abs() < 1.0
            && row.y_range().contains(r.center().y)),
        "the accent mark beside the chosen row"
    );
    // the form is in the right pane: the Size drop-down is right of the list
    let size = h.get_by_role_and_label(Role::ComboBox, "Size").rect();
    assert!(size.left() > row.right(), "{size:?} right of {row:?}");
    assert!(win.contains_rect(size));
    // in a part, Make a part is the primary at the right of the footer
    let make = h.get_by_role_and_label(Role::Button, "Make a part");
    assert!(!make.accesskit_node().is_disabled());
    let make = make.rect();
    assert_eq!(ground_of(&h, make), Some(t.accent));
    assert!(win.right() - make.right() <= theme::size::WINDOW_MARGIN + 3.0);
    assert!(
        h.query_by_role_and_label(Role::Button, "Add to the assembly")
            .is_none()
    );
    // Esc closes it
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(
        !h.state().shell.catalogue.as_ref().unwrap().open,
        "Esc closes the catalogue"
    );
}

#[test]
fn in_an_assembly_add_to_the_assembly_is_the_primary_and_make_a_part_the_quiet_one() {
    let mut h = window();
    call(&h, "assembly.new", json!({}));
    settle(&mut h, "the assembly", |a| {
        a.shell
            .docs
            .get(a.shell.active)
            .is_some_and(|d| d.kind == Kind::Assembly && d.id.is_some())
    });
    h.run_steps(3);
    h.state_mut().shell.catalogue_open();
    h.run_steps(3);
    listed(&mut h);
    h.get_by_label("ISO 4032 Hex nut").click();
    h.run_steps(3);
    settle(&mut h, "the read-out", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.dims_asking.is_none() && !c.dims.is_empty())
    });
    h.run_steps(3);
    let t = tokens(&h);
    let add = h
        .get_by_role_and_label(Role::Button, "Add to the assembly")
        .rect();
    let make = h.get_by_role_and_label(Role::Button, "Make a part").rect();
    assert_eq!(ground_of(&h, add), Some(t.accent));
    assert_ne!(ground_of(&h, make), Some(t.accent));
    assert!(make.right() < add.left(), "{make:?} left of {add:?}");
}

#[test]
fn over_a_wide_view_the_catalogue_leaves_the_sides_of_the_view_free() {
    // 1100 wide: the two panes fit in the view less its free sides
    let mut h = window_sized(egui::vec2(1100.0, 900.0), Kind::Part);
    h.state_mut().shell.catalogue_open();
    h.run_steps(3);
    listed(&mut h);
    h.run_steps(3);
    let win = catalogue_rect(&h);
    let a = h.state().shell.active;
    let view = h.state().shell.viewport_rects[&a];
    let free = sf_gui::catalogueui::VIEW_FREE;
    assert!(
        view.width() - 2.0 * free >= sf_gui::catalogueui::TWO_PANES,
        "{view:?}"
    );
    assert!(
        win.left() >= view.left() + free - 1.0 && win.right() <= view.right() - free + 1.0,
        "{win:?} in {view:?}"
    );
}

// ------------------------------------------------------------------ a dialog that scrolls

/// The names of the controls of the fields a dialog shows now, in order.
fn field_controls(h: &Harness<'static, App>, win: Rect) -> Vec<(String, Rect)> {
    let d = h.state().shell.dialog.as_ref().unwrap();
    let mut out = Vec::new();
    for f in sf_gui::featuredlg::visible(d.spec, &d.values) {
        if let Some(n) = h.query_all_by_label(f.label).find(|n| {
            matches!(
                n.accesskit_node().role(),
                Role::TextInput | Role::ComboBox | Role::CheckBox
            ) && win.expand(400.0).contains_rect(n.rect())
        }) {
            out.push((f.label.to_owned(), n.rect()));
        }
    }
    out
}

#[test]
fn a_dialog_whose_fields_scroll_opens_at_its_first_field_again_after_one_was_scrolled_down() {
    // a short window: some dialogs of the part have more fields than the room
    let mut h = window_sized(egui::vec2(1100.0, 520.0), Kind::Part);
    part(&mut h);
    let id = egui::Id::new(sf_gui::featureui::DIALOG_WINDOW);
    let mut tried = None;
    for spec in sf_gui::featuredlg::SPECS
        .iter()
        .filter(|s| s.target == sf_gui::featuredlg::Target::Part)
    {
        if !h.state_mut().shell.feature_dialog_open(spec.button) {
            continue;
        }
        h.run_steps(3);
        quiet(&mut h);
        let win = h.ctx.memory(|m| m.area_rect(id)).unwrap();
        let scrolls = h
            .query_all_by_role(Role::ScrollBar)
            .any(|n| win.contains_rect(n.rect()));
        if scrolls && field_controls(&h, win).len() >= 3 {
            tried = Some(spec.button);
            break;
        }
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
    }
    let button = tried.expect("a dialog whose fields scroll in a short window");
    let win = h.ctx.memory(|m| m.area_rect(id)).unwrap();
    // taller than its room: the purpose line gave way to the fields (the title stays)
    if let Some(purpose) = dialogshell::purpose_of(button) {
        let painted = texts(&h);
        assert!(
            !painted
                .iter()
                .any(|(t, r, _, _)| t == purpose && win.contains_rect(*r)),
            "{button}: no purpose line in a short room"
        );
        assert!(
            painted
                .iter()
                .any(|(t, r, _, _)| t == button && win.contains_rect(*r)),
            "{button}: the title stays"
        );
    }
    let first = field_controls(&h, win)[0].clone();
    assert!(
        win.contains_rect(first.1),
        "{button}: {} is in sight when it opens",
        first.0
    );
    // the wheel over the fields scrolls them down: the first goes out of sight
    for _ in 0..10 {
        h.hover_at(first.1.center());
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -60.0),
            modifiers: egui::Modifiers::NONE,
            phase: egui::TouchPhase::Move,
        });
        h.run_steps(2);
    }
    h.run_steps(5);
    let moved = field_controls(&h, win)
        .into_iter()
        .find(|(l, _)| *l == first.0)
        .unwrap()
        .1;
    assert!(
        moved.top() < first.1.top() - 10.0,
        "{button}: the fields scrolled: {moved:?}"
    );
    // closed and opened again: at its first field
    h.get_by_role_and_label(Role::Button, "Cancel").click();
    h.run_steps(3);
    assert!(h.state_mut().shell.feature_dialog_open(button));
    h.run_steps(3);
    quiet(&mut h);
    let win = h.ctx.memory(|m| m.area_rect(id)).unwrap();
    let again = field_controls(&h, win)
        .into_iter()
        .find(|(l, _)| *l == first.0)
        .unwrap()
        .1;
    assert!(
        (again.top() - first.1.top()).abs() <= 1.0 && win.contains_rect(again),
        "{button}: opened again at {again:?}, first at {:?}",
        first.1
    );
}

#[test]
fn the_form_of_a_gear_has_two_fields_to_a_row_in_a_wide_catalogue() {
    let mut h = window();
    h.state_mut().shell.catalogue_open();
    h.run_steps(3);
    listed(&mut h);
    h.get_by_role_and_label(Role::Button, "Gears").click();
    h.run_steps(3);
    settle(&mut h, "the gears", |a| {
        a.shell.catalogue.as_ref().is_some_and(|c| {
            !c.want && c.in_flight == 0 && c.kinds.iter().all(|k| k.group == "Gears")
        })
    });
    h.run_steps(3);
    h.get_by_label("ISO 53 Spur gear").click();
    h.run_steps(5);
    let win = catalogue_rect(&h);
    let fields: Vec<Rect> = h
        .query_all_by_role(Role::TextInput)
        .map(|n| n.rect())
        .filter(|r| win.contains_rect(*r) && r.top() > win.top() + 80.0)
        .collect();
    assert!(fields.len() >= 4, "{fields:?}");
    let side_by_side = fields.iter().enumerate().any(|(i, a)| {
        fields[i + 1..]
            .iter()
            .any(|b| (a.top() - b.top()).abs() < 1.0 && (a.left() - b.left()).abs() > 50.0)
    });
    assert!(side_by_side, "two fields share a row: {fields:?}");
}

// ------------------------------------------------------------------ Stress check and Machining

/// The rectangle of a window by its id.
fn area(h: &Harness<'static, App>, id: &str) -> Rect {
    h.ctx
        .memory(|m| m.area_rect(egui::Id::new(id)))
        .unwrap_or_else(|| panic!("the window {id}"))
}

/// The title of a shell dialog is painted at its top left in the heading size and the strong
/// text, and its purpose (when it has one) under it in the muted text.
fn has_shell_title(h: &Harness<'static, App>, win: Rect, title: &str, purpose: Option<&str>) {
    let t = tokens(h);
    let painted = texts(h);
    let heading = h.ctx.global_style().text_styles[&egui::TextStyle::Heading].size;
    let (_, tr, tc, ts) = painted
        .iter()
        .find(|(s, r, _, _)| s == title && win.contains_rect(*r))
        .unwrap_or_else(|| panic!("the title {title} painted in {win:?}"));
    assert_eq!(*tc, t.text_strong, "{title}");
    assert!((ts - heading).abs() < 0.5, "{title}: size {ts}");
    assert!(
        tr.top() - win.top() < 40.0,
        "{title} at the top: {tr:?} in {win:?}"
    );
    if let Some(p) = purpose {
        let (_, pr, pc, _) = painted
            .iter()
            .find(|(s, r, _, _)| s == p && win.contains_rect(*r))
            .unwrap_or_else(|| panic!("the purpose of {title} painted"));
        assert_eq!(*pc, t.text_muted);
        assert!(pr.top() >= tr.bottom() - 1.0, "{p} under the title");
    }
}

/// A part with a box at 1280x720, the Stress check open with a result long enough that the
/// window's body does not fit the view.
fn stress_at_1280() -> Harness<'static, App> {
    stress_at_1280_in(theme::Layout::Classic)
}

fn stress_at_1280_in(layout: theme::Layout) -> Harness<'static, App> {
    let mut h = window_laid_out(egui::vec2(1280.0, 720.0), Kind::Part, layout);
    call(
        &h,
        "feature.add_primitive",
        json!({"a": 10, "b": 100, "c": 5}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());
    h.state_mut().shell.stress_open();
    h.run_steps(3);
    settle(&mut h, "the materials", |a| {
        !a.shell.stress.materials.is_empty()
    });
    settle(&mut h, "the setup", |a| a.shell.stress.setup.is_some());
    h.run_steps(3);
    let bodies: Vec<(u32, u64)> = h.state().shell.docs[0]
        .bodies
        .iter()
        .map(|b| (b.id, b.revision))
        .collect();
    let warnings: Vec<String> = (1..=8)
        .map(|k| format!("Note {k}: a line the check says about this part."))
        .collect();
    let st = &mut h.state_mut().shell.stress;
    st.result = Some(json!({
        "ok": true, "method": "beam", "reliable": true, "status": "ok", "min_safety": 5.0,
        "weakest": {"kind": "bending", "location": [5.0, 0.0, 2.5]},
        "beam": {"max_sigma_mpa": 1.5, "max_deflection_mm": 0.762,
                 "max_deflection_at": [5.0, 50.0, 2.5], "span_mm": 100.0, "case": "cantilever"},
        "regions": [], "warnings": warnings,
    }));
    st.made_for = bodies;
    h.run_steps(6);
    h
}

#[test]
fn the_stress_check_is_in_the_shell_with_run_the_primary_and_its_footer_in_sight_at_1280x720() {
    let mut h = stress_at_1280();
    let win = area(&h, sf_gui::analysisui::WINDOW);
    let screen = h.ctx.content_rect();
    let a = h.state().shell.active;
    let view = h.state().shell.viewport_rects[&a];
    has_shell_title(
        &h,
        win,
        "Stress check",
        dialogshell::purpose_of("Stress check"),
    );
    // the window is kept in the view, and its footer is there without scrolling: the buttons are
    // inside the window and the screen, and painted where they are
    assert!(view.expand(1.0).contains_rect(win), "{win:?} in {view:?}");
    let painted = texts(&h);
    let mut lefts = Vec::new();
    for b in ["Run", "Save report", "Close"] {
        let r = h.get_by_role_and_label(Role::Button, b).rect();
        assert!(win.contains_rect(r), "{b} {r:?} in the window {win:?}");
        assert!(screen.contains_rect(r), "{b} {r:?} on the screen");
        assert!(
            painted
                .iter()
                .any(|(s, q, _, _)| s == b && r.expand(1.0).contains_rect(*q)),
            "{b} is painted where it is"
        );
        assert!(win.bottom() - r.bottom() < 40.0, "{b} in the footer: {r:?}");
        lefts.push(r.left());
    }
    // Run is the one primary, at the right of the footer
    let t = tokens(&h);
    let run = h.get_by_role_and_label(Role::Button, "Run").rect();
    assert_eq!(ground_of(&h, run), Some(t.accent));
    for b in ["Save report", "Close"] {
        let r = h.get_by_role_and_label(Role::Button, b).rect();
        assert_ne!(ground_of(&h, r), Some(t.accent), "{b} is not a primary");
        assert!(r.right() < run.left(), "{b} left of Run");
    }
    assert!(win.right() - run.right() <= theme::size::WINDOW_MARGIN + 3.0);
    // the units are inside the fields, the labels without them
    let size = h
        .get_by_role_and_label(Role::TextInput, "Element size")
        .rect();
    assert!(
        painted
            .iter()
            .any(|(s, q, _, _)| s == "mm" && size.expand(1.0).contains_rect(*q)),
        "mm inside the Element size field"
    );
    assert!(!painted.iter().any(|(s, _, _, _)| s == "Element size (mm)"));
    let load = h.get_by_role_and_label(Role::TextInput, "Load size").rect();
    assert!(
        painted
            .iter()
            .any(|(s, q, _, _)| s == "N" && load.expand(1.0).contains_rect(*q)),
        "N inside the Load size field"
    );
    // Run pressed with the pointer still sends the check
    let at = run.center();
    h.hover_at(at);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(2);
    let (name, _) = h.state().shell.stress.last.clone().expect("a command");
    assert_eq!(name, "analysis.check");
}

#[test]
fn the_machining_window_and_its_dialogs_are_in_the_shell_with_one_primary_and_units_inside() {
    let mut h = window_sized(egui::vec2(1280.0, 720.0), Kind::Part);
    part(&mut h);
    call(
        &h,
        "cam.add_tool",
        json!({"from_library": "6 mm flat end mill", "number": 1}),
    );
    h.state_mut().shell.edition = sf_gui::ribbon::Edition::Full;
    assert!(h.state_mut().shell.machine_button("Machining"));
    h.run_steps(3);
    settle(&mut h, "the machining", |a| a.shell.machine.state.is_some());
    h.run_steps(4);
    let t = tokens(&h);
    let screen = h.ctx.content_rect();
    // the window: title, purpose, the close cross, Post Process the one primary
    let win = area(&h, "machining-window");
    has_shell_title(&h, win, "Machining", dialogshell::purpose_of("Machining"));
    assert!(cross_in(&h, win).is_positive());
    let post = h
        .get_by_role_and_label(Role::Button, "Post Process...")
        .rect();
    assert_eq!(ground_of(&h, post), Some(t.accent));
    for b in ["Setup...", "Simulate..."] {
        let r = h.get_by_role_and_label(Role::Button, b).rect();
        assert!(win.contains_rect(r) && screen.contains_rect(r), "{b} {r:?}");
        assert_ne!(ground_of(&h, r), Some(t.accent), "{b}");
        assert!(r.right() < post.left(), "{b} left of Post Process");
    }
    // a dialog of an operation: as Extrude, "Esc cancels  [Cancel] [OK]", the units inside
    assert!(h.state_mut().shell.machine_button("Pocket"));
    h.run_steps(4);
    settle(&mut h, "the dialog", |a| a.shell.machine.dialog.is_some());
    h.run_steps(4);
    let dlg = area(&h, "machining-dialog");
    has_shell_title(&h, dlg, "Pocket", dialogshell::purpose_of("Pocket"));
    let ok = h.get_by_role_and_label(Role::Button, "OK").rect();
    let cancel = h.get_by_role_and_label(Role::Button, "Cancel").rect();
    assert!(
        dlg.contains_rect(ok) && screen.contains_rect(ok),
        "{ok:?} in {dlg:?}"
    );
    assert!(cancel.right() < ok.left());
    let painted = texts(&h);
    assert!(
        painted
            .iter()
            .any(|(s, r, _, _)| s == dialogshell::ESC_HINT && dlg.contains_rect(*r))
    );
    let depth = h
        .get_by_role_and_label(Role::TextInput, "Depth (mm)")
        .rect();
    let (_, ur, uc, _) = painted
        .iter()
        .find(|(s, r, _, _)| s == "mm" && depth.expand(1.0).contains_rect(*r))
        .expect("mm inside the Depth field");
    assert!(ur.right() > depth.center().x);
    assert_eq!(*uc, t.text_muted);
    assert!(
        painted
            .iter()
            .any(|(s, r, _, _)| s == "Depth" && r.right() <= depth.left() + 1.0)
    );
    assert!(!painted.iter().any(|(s, _, _, _)| s == "Depth (mm)"));
    // Esc closes the dialog, then the window
    h.key_press(egui::Key::Escape);
    h.run_steps(3);
    assert!(h.state().shell.machine.dialog.is_none());
}

/// Run 3 (classic) and run 5 (floating: the catalogue was kept in the whole window, over the
/// document tabs' card and the status bar, at 1600x900 and 1280x720).
#[test]
fn at_1280x720_the_catalogue_leaves_the_ribbon_and_the_status_bar_free() {
    for (size, layout) in [
        (egui::vec2(1280.0, 720.0), theme::Layout::Classic),
        (egui::vec2(1600.0, 900.0), theme::Layout::Classic),
        (egui::vec2(1280.0, 720.0), theme::Layout::Floating),
        (egui::vec2(1600.0, 900.0), theme::Layout::Floating),
    ] {
        let size_was = size;
        let size = format!("{size_was:?} {layout:?}");
        let mut h = window_laid_out(size_was, Kind::Part, layout);
        h.state_mut().shell.catalogue_open();
        h.run_steps(3);
        listed(&mut h);
        h.run_steps(3);
        let win = catalogue_rect(&h);
        let ribbon = h.state().shell.ribbon_rect;
        let middle = h.state().shell.central;
        assert!(ribbon.is_positive(), "{ribbon:?}");
        // (the frame's shadow may reach over; its rectangle may not)
        assert!(
            win.top() >= ribbon.bottom() - 0.5,
            "{size:?}: {win:?} over the ribbon {ribbon:?}"
        );
        assert!(
            win.bottom() <= middle.bottom() + 0.5,
            "{size:?}: {win:?} over the status bar (the middle ends at {})",
            middle.bottom()
        );
        // a ribbon button in the Modify group still takes the pointer: nothing lies over it
        let modify = h
            .query_all_by_role_and_label(Role::Button, "Fillet")
            .next()
            .map(|n| n.rect());
        if let Some(f) = modify {
            assert!(!win.intersects(f), "{size:?}: Fillet {f:?} under {win:?}");
        }
        // Make a part is still reached in the window
        let make = h.get_by_role_and_label(Role::Button, "Make a part").rect();
        assert!(win.contains_rect(make), "{make:?} in {win:?}");
        // the floating layout's document tabs are not under it
        if layout == theme::Layout::Floating {
            let tabs = h
                .ctx
                .memory(|m| m.area_rect(egui::Id::new("floating-document-tabs")))
                .expect("the document tabs' card");
            assert!(
                !win.intersects(tabs),
                "{size}: {win:?} over the document tabs {tabs:?}"
            );
        }
    }
}

/// The corner of the view the navigation cube and its buttons take.
fn cube_corner(h: &Harness<'static, App>) -> Rect {
    let a = h.state().shell.active;
    let view = h.state().shell.viewport_rects[&a];
    Rect::from_min_max(
        egui::pos2(view.right() - sf_gui::dialogplace::CUBE_CORNER, view.top()),
        egui::pos2(view.right(), view.top() + sf_gui::dialogplace::UNDER_CUBE),
    )
}

/// Real-window run 5: in the floating layout at 1280x720 the Stress check opened flush with the
/// right edge of the view, over the navigation cube and the folded Agent card's pill. It opens
/// clear of the cube, the cards and the pills.
#[test]
fn in_the_floating_layout_at_1280x720_the_stress_check_opens_clear_of_the_cube_and_the_cards() {
    let h = stress_at_1280_in(theme::Layout::Floating);
    let win = area(&h, sf_gui::analysisui::WINDOW);
    let cube = cube_corner(&h);
    assert!(
        !win.intersects(cube),
        "{win:?} over the cube's corner {cube:?}"
    );
    let over = sf_gui::floating::over_view_rects(&h.state().shell.cards);
    assert!(!over.is_empty(), "the cards or their pills are there");
    for c in over {
        assert!(!win.intersects(c), "{win:?} over a card or a pill {c:?}");
    }
    // its footer is still whole in the window
    for b in ["Run", "Save report", "Close"] {
        let r = h.get_by_role_and_label(Role::Button, b).rect();
        assert!(win.contains_rect(r), "{b} {r:?} in the window {win:?}");
    }
}

/// Where the model of the document in front is seen in the view (points).
fn model_seen(h: &Harness<'static, App>) -> Rect {
    let s = &h.state().shell;
    let view = s.viewport_rects[&s.active];
    let doc = &s.docs[s.active];
    let b = doc
        .camera
        .screen_box(
            doc.shown_bounds().expect("a model"),
            f64::from(view.width()),
            f64::from(view.height()),
        )
        .expect("in front");
    Rect::from_min_max(
        egui::pos2(view.left() + b[0] as f32, view.top() + b[1] as f32),
        egui::pos2(view.left() + b[2] as f32, view.top() + b[3] as f32),
    )
}

/// Open the Hole dialog (after `before`, whose dialog stood at the right first) and give its
/// rectangle.
fn hole_after(h: &mut Harness<'static, App>, before: Option<&str>) -> Rect {
    if let Some(b) = before {
        assert!(h.state_mut().shell.feature_dialog_open(b), "{b}");
        h.run_steps(4);
        quiet(h);
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
    }
    assert!(h.state_mut().shell.feature_dialog_open("Hole"));
    h.run_steps(4);
    quiet(h);
    let win = dialog_rect(h);
    let ok = h.get_by_role_and_label(Role::Button, "OK").rect();
    let view = h.state().shell.viewport_rects[&h.state().shell.active];
    assert!(
        view.expand(1.0).contains_rect(win),
        "{win:?} in the view {view:?}"
    );
    assert!(view.contains_rect(ok), "OK {ok:?}");
    win
}

/// Real-window run 5: in the classic layout at 1280x720 the Hole dialog, too tall for the room
/// under the cube, opened at the top right of the view over the cube. Where the room left of
/// the cube's corner is clear of the model it opens there, also after another dialog stood at
/// the right; where every place clear of the cube would lie over the model it stays at the right
/// (faces and edges are picked in the model while it is open: the parity tests do).
#[test]
fn in_the_classic_layout_at_1280x720_the_hole_dialog_opens_clear_of_the_cube_where_the_model_is_not()
 {
    let mut h = window_sized(egui::vec2(1280.0, 720.0), Kind::Part);
    part(&mut h);
    // the model small and at the left of the view
    let view = h.state().shell.viewport_rects[&h.state().shell.active];
    {
        let (w, hh) = (f64::from(view.width()), f64::from(view.height()));
        let doc = &mut h.state_mut().shell.docs[0];
        let b = doc.shown_bounds().expect("a model");
        doc.camera
            .fit_into(b, (w, hh), [0.02 * w, 0.55 * hh, 0.2 * w, 0.95 * hh], 1.2);
        doc.dirty = true;
    }
    h.run_steps(3);
    let model = model_seen(&h);
    assert!(
        model.right() < view.left() + 0.25 * view.width() && view.contains_rect(model),
        "the setup: {model:?} at the left of {view:?}"
    );
    for before in [None, Some("Fillet")] {
        let win = hole_after(&mut h, before);
        let cube = cube_corner(&h);
        assert!(
            !win.intersects(cube),
            "after {before:?}: {win:?} over the cube's corner {cube:?}"
        );
        assert!(
            !win.intersects(model),
            "after {before:?}: {win:?} over the model {model:?}"
        );
        h.state_mut().shell.feature_dialog_close(false);
        h.run_steps(3);
    }
    // framed in the middle again: no place clear of the cube is clear of the model, so it
    // stays at the right
    h.state_mut().shell.run_command("Fit");
    h.run_steps(3);
    let model = model_seen(&h);
    let win = hole_after(&mut h, None);
    assert!(
        view.right() - win.right() < 8.0,
        "{win:?} stays at the right of {view:?} (the model at {model:?})"
    );
}

/// Real-window run 6: in the floating layout at 1280x720 the Hole dialog opened left of the
/// cube's corner (the folded Agent card's pill under the cube cut the room), over the model's
/// right part, with about 180 px empty under its fields. As in the classic layout (Tux,
/// 2026-11-21) it opens flush right under the cube, its fields scrolling there, with no empty
/// tail, above the document tabs' card.
#[test]
fn in_the_floating_layout_at_1280x720_the_hole_dialog_opens_flush_right_under_the_cube() {
    let mut h = window_laid_out(
        egui::vec2(1280.0, 720.0),
        Kind::Part,
        theme::Layout::Floating,
    );
    part(&mut h);
    h.state_mut().shell.run_command("Fit");
    h.run_steps(3);
    let view = h.state().shell.viewport_rects[&h.state().shell.active];
    let win = hole_after(&mut h, None);
    // (the cube's corner, less the line the window's top touches)
    let cube = cube_corner(&h).shrink2(egui::vec2(0.0, 0.5));
    assert!(
        !win.intersects(cube),
        "{win:?} over the cube's corner {cube:?}"
    );
    assert!(
        view.right() - win.right() < 8.0,
        "{win:?} flush right in {view:?}"
    );
    let tabs = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new("floating-document-tabs")))
        .expect("the document tabs' card");
    assert!(!win.intersects(tabs), "{win:?} over the tabs {tabs:?}");
    // no empty tail: the footer follows the last field shown
    let cancel = h.get_by_role_and_label(Role::Button, "Cancel").rect();
    let last = h
        .query_all(egui_kittest::kittest::by().role(Role::CheckBox))
        .map(|n| n.rect())
        .filter(|r| win.contains_rect(*r))
        .max_by(|a, b| a.bottom().total_cmp(&b.bottom()))
        .expect("a check box in the dialog");
    assert!(
        cancel.top() - last.bottom() < 48.0,
        "{:.0} px between the last field {last:?} and the footer {cancel:?}",
        cancel.top() - last.bottom()
    );
}

/// Real-window run 6: the Loft dialog's fields, scrolled under the cube at 1280x720, took the
/// wheel only left of a scroll area as wide as its fields (its right 55 px did nothing), and its
/// scroll bar showed only under the pointer. The scrolled part is as wide as the dialog, the
/// wheel scrolls it near its right edge, and the dialog shell's scroll bars are seen at rest.
#[test]
fn the_loft_dialog_scrolls_with_the_wheel_across_its_whole_width() {
    let mut h = window_sized(egui::vec2(1280.0, 720.0), Kind::Part);
    part(&mut h);
    h.state_mut().shell.run_command("Fit");
    h.run_steps(3);
    assert!(h.state_mut().shell.feature_dialog_open("Loft"));
    h.run_steps(4);
    quiet(&mut h);
    let win = dialog_rect(&h);
    // (as wide as its fields: the scrolled part takes the dialog's width, not more)
    assert!(win.width() < 440.0, "{win:?}");
    let first = |h: &Harness<'static, App>| {
        texts(h)
            .into_iter()
            .find(|(s, r, _, _)| s == "Sketches to blend between" && win.intersects(*r))
            .map(|(_, r, _, _)| r.top())
    };
    let before = first(&h).expect("the first field's label");
    // the wheel near the right edge of the dialog, level with its fields
    let at = egui::pos2(win.right() - 12.0, win.top() + 0.5 * win.height());
    h.hover_at(at);
    h.step();
    for _ in 0..3 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            phase: egui::TouchPhase::Move,
            delta: egui::vec2(0.0, -1.0),
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(20);
    let after = first(&h);
    assert!(
        after.is_none_or(|y| y < before - 4.0),
        "the fields scrolled: the first label at {before} then {after:?}"
    );
    // the dialog shell's scroll bars show at rest
    let style = sf_gui::dialogshell::scroll_style();
    assert!(style.dormant_handle_opacity > 0.3, "{style:?}");
}
