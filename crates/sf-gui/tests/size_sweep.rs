#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The interface-size sweep: Settings, About, the agent panel and the status bar at 100, 125 and
//! 150 % in the Classic and the Floating layout, at 1280 x 720 and 1600 x 900. No text of them
//! may be cut by its clip rectangle or lie over another text.

use eframe::egui::{self, Rect};
use egui::epaint::Shape;
use egui_kittest::Harness;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::shell::Shell;
use sf_gui::theme::Layout;

fn window(layout: Layout, scale: f32, size: egui::Vec2) -> Harness<'static, App> {
    let d = Doc::new("Doc1.sforge", Kind::Part, vec![], vec![]);
    let mut shell = Shell::new(vec![d]);
    shell.layout = layout;
    shell.ui_scale = scale;
    shell.dark = true;
    shell.agent_open = true;
    let mut h = Harness::builder()
        .with_size(size)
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

/// The offenders among the text whose middle is inside `region` (a window over other text).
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

#[test]
fn settings_about_agent_panel_and_status_bar_fit_at_100_125_and_150_percent() {
    let mut bad: Vec<String> = Vec::new();
    for layout in [Layout::Classic, Layout::Floating] {
        for size in [egui::vec2(1280.0, 720.0), egui::vec2(1600.0, 900.0)] {
            for scale in [1.0_f32, 1.25, 1.5] {
                let tag = format!("{layout:?} {}x{} x{scale}", size.x, size.y);
                let mut h = window(layout, scale, size);
                let screen = h.ctx.content_rect();
                // the status bar
                let strip = Rect::from_min_max(
                    egui::pos2(screen.left(), screen.bottom() - 30.0),
                    screen.max,
                );
                check(&h, strip, &format!("status {tag}"), &mut bad);
                assert!(
                    inks(&h).iter().any(|i| strip.contains_rect(i.bounds)),
                    "the status bar shows text at {tag}"
                );
                // the agent panel: the strip on the right under the ribbon
                let top = h
                    .state()
                    .shell
                    .ribbon_rect
                    .bottom()
                    .max(screen.top() + 60.0);
                let side = Rect::from_min_max(
                    egui::pos2(screen.right() - 340.0, top),
                    egui::pos2(screen.right(), screen.bottom() - 30.0),
                );
                check(&h, side, &format!("agent panel {tag}"), &mut bad);
                // Settings
                h.state_mut().shell.settings_open = true;
                h.run_steps(5);
                match sf_gui::settingsui::window_rect(&h.ctx) {
                    Some(w) => {
                        check_on_card(&h, w, &format!("settings {tag}"), &mut bad);
                        if !screen.expand(1.0).contains_rect(w) {
                            bad.push(format!("settings {tag}: window {w:?} off the screen"));
                        }
                        // (run 5) between the ribbon and the status bar, where that room is
                        // not too low for it (at 1280x720 and 100 % it lay over both)
                        let s = &h.state().shell;
                        let (top, bottom) = (s.ribbon_rect.bottom(), s.central.bottom());
                        if bottom - top >= sf_gui::settingsui::SETTINGS_LEAST_ROOM
                            && (w.top() < top - 0.5 || w.bottom() > bottom + 0.5)
                        {
                            bad.push(format!(
                                "settings {tag}: window {w:?} not between the ribbon ({top}) \
                                 and the status bar ({bottom})"
                            ));
                        }
                    }
                    None => bad.push(format!("settings {tag}: no window")),
                }
                h.state_mut().shell.settings_open = false;
                h.run_steps(3);
                // About
                h.state_mut().shell.about_open = true;
                h.run_steps(5);
                let win = h.ctx.memory(|m| {
                    m.layer_ids()
                        .filter(|l| l.order == egui::Order::Middle)
                        .filter_map(|l| m.area_rect(l.id))
                        .reduce(|a, b| a.union(b))
                });
                match win {
                    Some(w) => {
                        check_inside(&h, w, &format!("about {tag}"), &mut bad);
                        if !screen.expand(1.0).contains_rect(w) {
                            bad.push(format!("about {tag}: window {w:?} off the screen"));
                        }
                    }
                    None => bad.push(format!("about {tag}: no window")),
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
