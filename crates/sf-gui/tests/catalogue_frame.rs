#![allow(clippy::unwrap_used, clippy::expect_used)]
//! A part made from the catalogue opens with the whole part in the picture, not a close-up that
//! fills the view until Fit is pressed, also when the window's size settles after the tab's first
//! picture (a camera the program framed follows the view's size until the person moves it). The camera is framed by the program (the test never sets
//! it), drawn on the software Vulkan device. One test in this file: two software devices in one
//! process can crash.

use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(t.elapsed() < Duration::from_secs(60), "waited for {what}");
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
}

fn button(h: &mut Harness<'static, App>, tab: usize, label: &str) {
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, label)
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the button")
        .click();
    h.run_steps(3);
}

fn press(h: &mut Harness<'static, App>, label: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label)
        .click();
    h.run_steps(3);
}

/// The list in the window is what the search and the group ask for.
fn listed(h: &mut Harness<'static, App>) {
    settle(h, "the list", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.loaded && !c.want && c.in_flight == 0)
    });
    h.run_steps(3);
}

/// The catalogue opened from the ribbon (tab 1: 3D Model in a part, Assembly in an assembly).
fn open_catalogue(h: &mut Harness<'static, App>) {
    button(h, 1, "Catalogue");
    listed(h);
}

/// Open the header of a kind and wait for its sizes to be read out.
fn expand(h: &mut Harness<'static, App>, header: &str) {
    h.get_by_label(header).click();
    h.run_steps(3);
    settle(h, "the read-out", |a| {
        a.shell
            .catalogue
            .as_ref()
            .is_some_and(|c| c.dims_asking.is_none() && !c.dims.is_empty())
    });
    h.run_steps(3);
}

/// The document of a title, once the session has it and the window shows it in front.
fn in_front(h: &mut Harness<'static, App>, title: &str) -> String {
    let t = Instant::now();
    while !h
        .state()
        .shell
        .docs
        .get(h.state().shell.active)
        .is_some_and(|d| d.title == title && d.id.is_some() && !h.state().shell.home)
    {
        let s = &h.state().shell;
        let tabs: Vec<&str> = s.docs.iter().map(|d| d.title.as_str()).collect();
        assert!(
            t.elapsed() < Duration::from_secs(60),
            "waited for {title}: tabs {tabs:?}, the window says {:?}",
            s.catalogue.as_ref().map(|c| c.note.clone())
        );
        std::thread::sleep(Duration::from_millis(15));
        h.step();
    }
    h.run_steps(3);
    let a = h.state().shell.active;
    h.state().shell.docs[a].id.clone().unwrap()
}

/// The box round what is drawn, as pixel numbers (min x, min y, max x, max y), with the size.
fn seen(h: &mut Harness<'static, App>, i: usize) -> (Option<[u32; 4]>, (u32, u32)) {
    let bg = h.state().shell.view_background();
    let (w, hh, px) = h
        .state_mut()
        .shell
        .view_rgba(i)
        .expect("the view is on the card");
    let mut bbox: Option<[u32; 4]> = None;
    for y in 0..hh {
        for x in 0..w {
            let k = ((y * w + x) * 4) as usize;
            let d = (0..3)
                .map(|c| (i32::from(px[k + c]) - i32::from(bg[c])).abs())
                .max()
                .unwrap();
            if d > 6 {
                bbox = Some(match bbox {
                    None => [x, y, x, y],
                    Some([a, b, c, e]) => [a.min(x), b.min(y), c.max(x), e.max(y)],
                });
            }
        }
    }
    (bbox, (w, hh))
}

#[test]
fn a_gear_made_from_the_catalogue_opens_framed() {
    let Some(render) = sf_gui::shell::software_render_state() else {
        panic!("no software Vulkan device (lavapipe): install vulkan-swrast; this test needs it");
    };
    let project = std::env::temp_dir().join(format!("sf-catalogue-frame-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&project);
    std::fs::create_dir_all(&project).unwrap();
    let mut d = Doc::new("Part1.sforge", Kind::Part, vec![], vec![]);
    d.session = true;
    let mut shell = Shell::new(vec![d]);
    shell.render = Some(render);
    shell.live = Some(Live::start(
        Some(project),
        None,
        WriteLevel::AskAlways,
        false,
    ));
    let mut h = Harness::builder()
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h.run_steps(3);
    open_catalogue(&mut h);
    press(&mut h, "Gears");
    listed(&mut h);
    expand(&mut h, "ISO 53 Spur gear");
    // the real window: the new tab's first pictures are drawn before the window has its final
    // size (seen there as a close-up until Fit, not seen here while the size stayed the same).
    // So the tab is first drawn in a wide, low window and then in its final, narrower one.
    press(&mut h, "Make a part");
    h.set_size(egui::vec2(1400.0, 420.0));
    in_front(&mut h, "Spur gear m2 z20");
    settle(&mut h, "the gear's bodies", |a| {
        !a.shell.docs[a.shell.active].bodies.is_empty()
    });
    h.run_steps(10);
    h.set_size(egui::vec2(900.0, 900.0));
    h.run_steps(10);
    let i = h.state().shell.active;
    let (bbox, (w, hh)) = seen(&mut h, i);
    let [x0, y0, x1, y1] = bbox.expect("something is drawn");
    // all of the gear is in the picture with room round it, and it is not a speck
    assert!(
        x0 > 2 && y0 > 2 && x1 < w - 3 && y1 < hh - 3,
        "the gear runs off the view: {bbox:?} in {w} x {hh}"
    );
    assert!(
        (x1 - x0) * 2 > w || (y1 - y0) * 2 > hh,
        "the gear is a speck: {bbox:?} in {w} x {hh}"
    );
    // a close-up would fill the view edge to edge: the margin is a tenth at the least
    assert!(
        (x1 - x0) * 10 < w * 9 && (y1 - y0) * 10 < hh * 9,
        "the gear fills the whole view: {bbox:?} in {w} x {hh}"
    );
    // a camera the person moved (the wheel over the view) is theirs: a new size does not frame
    // it again
    // (at a corner of the view the catalogue window, still open, leaves free: it stands under
    // the ribbon, so it may reach down to the bottom of the view; in a narrow window it covers
    // the whole view and is closed first)
    let view = h.state().shell.viewport_rects[&i];
    let cat = h
        .ctx
        .memory(|m| m.area_rect(egui::Id::new(sf_gui::catalogueui::WINDOW)))
        .unwrap_or(egui::Rect::NOTHING);
    let free = [
        view.left_bottom() + egui::vec2(40.0, -40.0),
        view.left_top() + egui::vec2(40.0, 40.0),
        view.right_bottom() + egui::vec2(-40.0, -40.0),
        view.right_top() + egui::vec2(-240.0, 40.0),
    ]
    .into_iter()
    .find(|p| !cat.expand(4.0).contains(*p))
    .unwrap_or_else(|| {
        // a narrow window: the catalogue covers the whole view; the person closes it first
        if let Some(c) = h.state_mut().shell.catalogue.as_mut() {
            c.open = false;
        }
        h.run_steps(3);
        view.left_bottom() + egui::vec2(40.0, -40.0)
    });
    h.hover_at(free);
    h.step();
    let framed = h.state().shell.docs[i].camera;
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Line,
        phase: egui::TouchPhase::Move,
        delta: egui::vec2(0.0, 1.0),
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    h.run_steps(30);
    let zoomed = h.state().shell.docs[i].camera;
    assert_ne!(zoomed, framed, "the wheel zoomed the view");
    h.set_size(egui::vec2(1200.0, 800.0));
    h.run_steps(10);
    assert_eq!(
        h.state().shell.docs[i].camera,
        zoomed,
        "the person's camera was framed again"
    );
}
