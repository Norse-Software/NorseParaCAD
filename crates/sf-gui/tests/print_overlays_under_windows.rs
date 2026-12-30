#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the Print tab lays over its 3D view (the plate strip, the tool bar, the tool card and the
//! info card) lies under every window (real-window run 3: a Catalogue left open when the Print
//! tab was entered had the strip and the tool bar drawn over it). The Catalogue is opened with a
//! real click on its ribbon button, the Print tab with a real click on its heading, and the
//! window is dragged by its title over the strip with the real pointer. Then: the strip and the
//! tool bar come before the window in egui's layer order and in the painted shapes (what is
//! painted later lies on top), the window is the top layer over the strip's "Add plate" button,
//! and a real click there reaches the window, not the button (no plate is added). Without a
//! window over it the button still takes the click (the strip is not dead).

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui::{self, Id, LayerId, Pos2, Rect, accesskit::Role, epaint::Shape};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use serde_json::{Value, json};
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::printplates::STRIP;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

const CATALOGUE: &str = sf_gui::catalogueui::WINDOW;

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

fn press(h: &mut Harness<'static, App>, at: Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
}

fn click_at(h: &mut Harness<'static, App>, at: Pos2) {
    h.hover_at(at);
    h.step();
    press(h, at, true);
    press(h, at, false);
    h.run_steps(4);
}

/// A real drag with the left button, in steps.
fn drag(h: &mut Harness<'static, App>, from: Pos2, to: Pos2) {
    h.hover_at(from);
    h.step();
    press(h, from, true);
    for k in 1..=10 {
        h.hover_at(from + (to - from) * (k as f32 / 10.0));
        h.step();
    }
    press(h, to, false);
    h.run_steps(4);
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

fn area(h: &Harness<'static, App>, id: &str) -> Option<Rect> {
    h.ctx.memory(|m| m.area_rect(Id::new(id)))
}

/// Where a layer is in egui's order (back to front).
fn place(h: &Harness<'static, App>, id: &str) -> usize {
    h.ctx
        .memory(|m| m.layer_ids().position(|l| l.id == Id::new(id)))
        .unwrap_or_else(|| panic!("{id} is a layer"))
}

/// Where in the painted shapes a frame of about this rectangle is filled (the last one): a
/// filled rectangle that covers most of it and is not much larger.
fn painted_at(h: &Harness<'static, App>, r: Rect) -> Option<usize> {
    fn frame(s: &Shape, r: Rect) -> bool {
        match s {
            Shape::Vec(v) => v.iter().any(|s| frame(s, r)),
            Shape::Rect(q) => {
                q.fill.a() > 0
                    && q.rect.intersect(r).area() > 0.8 * r.area()
                    && q.rect.area() < 1.3 * r.area()
            }
            _ => false,
        }
    }
    h.output()
        .shapes
        .iter()
        .enumerate()
        .rev()
        .find(|(_, c)| frame(&c.shape, r))
        .map(|(i, _)| i)
}

fn plates(h: &Harness<'static, App>) -> usize {
    h.query_all_by_role(Role::Button)
        .filter(|n| {
            n.accesskit_node()
                .label()
                .is_some_and(|l| l.starts_with("Show plate"))
        })
        .count()
}

#[test]
fn the_print_tab_cards_lie_under_an_open_catalogue_and_a_click_there_reaches_the_window() {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project =
        std::env::temp_dir().join(format!("sf-overlays-under-{}-{n}", std::process::id()));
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
    shell.show_print = true;
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 720.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    call(
        &h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    settle(&mut h, "the box", |a| !a.shell.docs[0].bodies.is_empty());

    // the Catalogue, opened with a real click on its ribbon button
    tab(&mut h, "3D Model");
    let at = h
        .get_all_by_role_and_label(Role::Button, "Catalogue")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the Catalogue button")
        .rect()
        .center();
    click_at(&mut h, at);
    settle(&mut h, "the catalogue", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.open && c.loaded)
    });
    h.run_steps(4);

    // then the Print tab, the Catalogue still open
    tab(&mut h, "Print");
    settle(&mut h, "the print state", |a| a.shell.print.state.is_some());
    h.run_steps(8);
    assert!(h.state().shell.on_print_tab());
    assert!(h.state().shell.catalogue.as_ref().is_some_and(|c| c.open));
    let strip = area(&h, STRIP).expect("the plate strip is shown");
    let bar = area(&h, "print_toolbar").expect("the tool bar is shown");
    let add = h.get_by_role_and_label(Role::Button, "Add plate").rect();
    let before = plates(&h);
    assert!(before >= 1, "{before} plates");
    // at once, before the window is touched: the strip and the bar came after the window, and
    // they are still under it (egui puts a new area on top of its order)
    let (s0, b0, w0) = (
        place(&h, STRIP),
        place(&h, "print_toolbar"),
        place(&h, CATALOGUE),
    );
    assert!(
        s0 < w0 && b0 < w0,
        "on entering: strip {s0}, tool bar {b0}, window {w0}"
    );

    // the window dragged by its title so that it covers the "Add plate" button
    let win = area(&h, CATALOGUE).expect("the catalogue window");
    let title = egui::pos2(win.center().x, win.top() + 14.0);
    let want = add.center() - egui::vec2(60.0, 30.0);
    drag(&mut h, title, title + (want - win.left_top()));
    let win = area(&h, CATALOGUE).unwrap();
    assert!(
        win.shrink(4.0).contains(add.center()),
        "the window {win:?} lies over Add plate {add:?}"
    );
    assert!(win.intersects(strip), "{win:?} {strip:?}");

    // under it in the layer order and in the paint order
    let (s, b, w) = (
        place(&h, STRIP),
        place(&h, "print_toolbar"),
        place(&h, CATALOGUE),
    );
    assert!(s < w && b < w, "strip {s}, tool bar {b}, window {w}");
    let ws = painted_at(&h, win).expect("the window's frame is painted");
    if let Some(ss) = painted_at(&h, strip) {
        assert!(
            ss < ws,
            "the strip's frame ({ss}) is painted after the window ({ws})"
        );
    }
    if let Some(bs) = painted_at(&h, bar) {
        assert!(
            bs < ws,
            "the tool bar ({bs}) is painted after the window ({ws})"
        );
    }
    // the window is what the pointer is over there
    let top = h.ctx.layer_id_at(add.center());
    assert_eq!(
        top.map(|l| l.id),
        Some(Id::new(CATALOGUE)),
        "over Add plate: {top:?}"
    );

    // a real click there reaches the window: no plate is added, and the strip stays under
    click_at(&mut h, add.center());
    h.run_steps(6);
    assert_eq!(
        plates(&h),
        before,
        "the click went through the window to the strip"
    );
    assert!(
        place(&h, STRIP) < place(&h, CATALOGUE),
        "pressing did not raise the strip"
    );
    assert_eq!(
        h.ctx.layer_id_at(add.center()).map(|l| l.id),
        Some(Id::new(CATALOGUE))
    );

    // the window closed, the strip's button takes the click again (it is over the view)
    h.state_mut().shell.catalogue.as_mut().unwrap().open = false;
    h.run_steps(4);
    assert!(area(&h, CATALOGUE).is_none_or(|_| {
        h.ctx
            .layer_id_at(add.center())
            .is_some_and(|l| l.id != Id::new(CATALOGUE))
    }));
    let add = h.get_by_role_and_label(Role::Button, "Add plate").rect();
    let over = h.ctx.layer_id_at(add.center());
    assert!(
        over.is_some_and(|l| l.id == Id::new(STRIP) && l != LayerId::background()),
        "the strip is over the view: {over:?}"
    );
    click_at(&mut h, add.center());
    let t = Instant::now();
    while plates(&h) == before {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "Add plate took no click"
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}
