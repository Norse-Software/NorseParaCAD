#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Wave 1.3, without the window: a click lined up with a point the pointer was on is held level
//! or upright with it (`align_marks`, `with_alignment`, `specs`), lining up with any other point
//! only places the click, and the session adds the constraint with the shape in one undo step.
//! Also how far geometry is held (`entity_held`, `point_held`, `badge`): free, held or
//! over-constrained, from what the real session's `sketch.info` says.

use serde_json::{Value, json};
use sf_core::host::SessionHost;
use sf_gui::sketchedit::{Held, SketchView, Snap, SnapKind, Tool, V2, build};
use sf_gui::sketchinfer::{Inference, Kind, Mark, align_marks, infer, specs, with_alignment};

fn session() -> (SessionHost, i64) {
    let host = sf_mcp::start_session(None);
    let r = host.call_as("t", "part.new", json!({"title": "P"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = host.call_as("t", "sketch.new", json!({"plane": "XY"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    (host, r["result"]["sketch"].as_i64().unwrap())
}

fn run(h: &SessionHost, id: i64, name: &str, mut args: Value) -> Value {
    args["sketch"] = json!(id);
    let r = h.call_as("t", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn view(h: &SessionHost, id: i64) -> SketchView {
    let r = h.call_as("t", "sketch.info", json!({"sketch": id}));
    SketchView::from_info(&r["result"]).unwrap()
}

const REACH: f64 = 2.0;
const BAND: f64 = 1.5;

/// What the window works out for a click at `at` (free, not on anything): the suggestion, then
/// the place lined up and what it is held to.
fn place(
    v: &SketchView,
    tool: Tool,
    clicks: &[V2],
    at: V2,
    held_to: &[u64],
) -> (V2, Option<Inference>) {
    let snap = Snap {
        at,
        kind: SnapKind::Free,
    };
    let hint = infer(v, tool, clicks, snap, REACH, BAND, true);
    let free = match &hint {
        None => [true, true],
        Some(h) if h.kinds == [Kind::Horizontal] => [true, false],
        Some(h) if h.kinds == [Kind::Vertical] => [false, true],
        _ => [false, false],
    };
    let from = hint.as_ref().map_or(at, |h| h.at);
    let (to, with) = align_marks(v, clicks, from, BAND, free, held_to);
    (to, with_alignment(tool, clicks, hint, to, with))
}

/// A sketch with a free point at (30, 12). Returns the session, the sketch, and the point's id.
fn with_point() -> (SessionHost, i64, u64) {
    let (h, id) = session();
    let r = run(&h, id, "sketch.add_point", json!({"at": [30, 12]}));
    (h, id, r["points"][0].as_u64().unwrap())
}

#[test]
fn a_click_near_the_height_of_a_pointed_at_point_slides_level_with_it_and_is_held_there() {
    let (h, id, p) = with_point();
    let v = view(&h, id);
    // the first end of a line, 1 mm under the point's height and far to its left
    let (to, hint) = place(&v, Tool::Line, &[], [-20.0, 11.0], &[p]);
    assert_eq!(to, [-20.0, 12.0], "slid up to the point's height");
    let hint = hint.unwrap();
    assert_eq!(hint.kinds, vec![Kind::Level(Mark::Point(p))]);
    assert_eq!(hint.at, to);
    // beyond the band: nothing
    let (to2, hint2) = place(&v, Tool::Line, &[], [-20.0, 12.0 - BAND - 0.01], &[p]);
    assert_eq!(to2, [-20.0, 12.0 - BAND - 0.01]);
    assert!(hint2.is_none());
    // the command is asked for it, the session adds it, and the two stay level when the point
    // is dragged; one undo takes the line with it
    let end = [-45.0, 40.0];
    let (end_to, end_hint) = place(&v, Tool::Line, &[to], end, &[p]);
    assert!(end_hint.is_none(), "upright with the start? {end_hint:?}");
    let clicks = [to, end_to];
    let wanted = specs(Tool::Line, &clicks, &[(0, hint)], &[]);
    assert_eq!(
        wanted,
        vec![json!({"kind": "horizontal", "points": [{"new": 0, "point": 0}, p], "entities": []})]
    );
    let before = view(&h, id);
    let (name, mut args) = build(Tool::Line, &clicks, 6).unwrap();
    args["infer"] = Value::Array(wanted);
    let r = run(&h, id, name, args);
    assert!(r["inferred"][0]["constraint"].is_u64(), "{r}");
    let start = r["points"][0].as_u64().unwrap_or_else(|| {
        let line = r["entities"][0].as_u64().unwrap();
        view(&h, id).entity(line).unwrap().points[0]
    });
    run(
        &h,
        id,
        "sketch.move_point",
        json!({"point": p, "to": [30, 25]}),
    );
    let after = view(&h, id);
    let (a, b) = (after.point(start).unwrap().at, after.point(p).unwrap().at);
    assert!((a[1] - b[1]).abs() < 1e-6, "{a:?} {b:?}");
    assert!((b[1] - 25.0).abs() < 1e-6, "{b:?}");
    for _ in 0..2 {
        let u = h.call_as("t", "session.undo", json!({}));
        assert_eq!(u["ok"], json!(true), "{u}");
    }
    let back = view(&h, id);
    assert_eq!(back.constraints, before.constraints);
    assert_eq!(back.entities, before.entities);
}

#[test]
fn lining_up_with_a_point_the_pointer_was_never_on_only_places_the_click() {
    let (h, id, p) = with_point();
    let v = view(&h, id);
    let (to, hint) = place(&v, Tool::Line, &[], [30.5, -20.0], &[]);
    assert_eq!(to, [30.0, -20.0], "the guide still lines it up");
    assert!(hint.is_none(), "but holds nothing: {hint:?}");
    // the same point pointed at: upright with it
    let (_, hint) = place(&v, Tool::Line, &[], [30.5, -20.0], &[p]);
    assert_eq!(hint.unwrap().kinds, vec![Kind::Upright(Mark::Point(p))]);
}

#[test]
fn a_level_line_ending_upright_with_a_point_holds_both() {
    let (h, id, p) = with_point();
    let v = view(&h, id);
    let start = [-10.0, -30.0];
    // nearly level, the end 0.8 mm right of the point's x
    let (to, hint) = place(&v, Tool::Line, &[start], [30.8, -30.4], &[p]);
    assert_eq!(to, [30.0, -30.0]);
    let hint = hint.unwrap();
    assert_eq!(
        hint.kinds,
        vec![Kind::Horizontal, Kind::Upright(Mark::Point(p))]
    );
    let wanted = specs(Tool::Line, &[start, to], &[(1, hint)], &[]);
    assert_eq!(
        wanted,
        vec![
            json!({"kind": "horizontal", "points": [], "entities": [{"new": 0}]}),
            json!({"kind": "vertical", "points": [{"new": 0, "point": 1}, p], "entities": []}),
        ]
    );
}

#[test]
fn a_polyline_corner_lined_up_with_its_own_first_click_is_held_to_it() {
    let (h, id) = session();
    let v = view(&h, id);
    // an L that comes back: the fourth corner upright with the first
    let clicks = [[0.0, 10.0], [40.0, 10.0], [40.0, 30.0]];
    let (to, hint) = place(&v, Tool::Polyline, &clicks, [0.7, 52.0], &[]);
    assert_eq!(to, [0.0, 52.0]);
    let hint = hint.unwrap();
    assert!(
        hint.kinds.contains(&Kind::Upright(Mark::Click(0))),
        "{:?}",
        hint.kinds
    );
    let all = [clicks[0], clicks[1], clicks[2], to];
    let wanted = specs(Tool::Polyline, &all, &[(3, hint)], &[]);
    assert!(
        wanted.contains(&json!({"kind": "vertical",
            "points": [{"new": 2, "point": 1}, {"new": 0, "point": 0}], "entities": []})),
        "{wanted:?}"
    );
    // a line's end lined up with its own start is a level or upright line, not a pair
    let (_, hint) = with_alignment_only(&v, Tool::Line, &[[5.0, 5.0]], [5.0, 5.2]);
    assert_eq!(hint.unwrap().kinds, vec![Kind::Vertical]);
}

/// The lining up alone (the end is too short for a direction to be suggested).
fn with_alignment_only(
    v: &SketchView,
    tool: Tool,
    clicks: &[V2],
    at: V2,
) -> (V2, Option<Inference>) {
    let (to, with) = align_marks(v, clicks, at, BAND, [true, true], &[]);
    (to, with_alignment(tool, clicks, None, to, with))
}

#[test]
fn nothing_is_held_for_a_circle_s_rim_or_a_tool_without_inference() {
    let (h, id, p) = with_point();
    let v = view(&h, id);
    let with = [None, Some(Mark::Point(p))];
    assert!(with_alignment(Tool::Circle, &[[0.0, 0.0]], None, [5.0, 12.0], with).is_none());
    assert!(with_alignment(Tool::Slot, &[], None, [5.0, 12.0], with).is_none());
    assert!(with_alignment(Tool::Line, &[], None, [5.0, 12.0], [None, None]).is_none());
    // the circle's centre is a point of the shape: it is held
    let c = with_alignment(Tool::Circle, &[], None, [5.0, 12.0], with).unwrap();
    assert_eq!(c.kinds, vec![Kind::Level(Mark::Point(p))]);
    let _ = v;
}

// ------------------------------------------------------------------------ how far it is held

#[test]
fn geometry_is_free_held_or_over_constrained_and_the_badge_says_which() {
    let (h, id) = session();
    let r = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 0], "to": [20, 3]}),
    );
    let line = r["entities"][0].as_u64().unwrap();
    let v = view(&h, id);
    let e = v.entity(line).unwrap().clone();
    let (a, b) = (e.points[0], e.points[1]);
    // the start is on the origin (welded): the line has its far end free, two freedoms
    assert_eq!(v.dof, 2);
    assert_eq!(v.entity_held(&e), Held::Free);
    assert_eq!(v.point_held(b), Held::Free);
    assert_eq!(v.badge(), ("2 degrees of freedom".to_owned(), Held::Free));
    // level and 20 long: held
    run(
        &h,
        id,
        "sketch.constrain",
        json!({"kind": "horizontal", "entities": [line]}),
    );
    let d = run(
        &h,
        id,
        "sketch.constrain",
        json!({"kind": "distance", "points": [a, b], "value": 20}),
    );
    let v = view(&h, id);
    assert_eq!(v.dof, 0);
    let e = v.entity(line).unwrap().clone();
    assert_eq!(v.entity_held(&e), Held::Held);
    assert_eq!(v.point_held(b), Held::Held);
    assert_eq!(v.badge(), ("Fully constrained".to_owned(), Held::Held));
    // the same level line upright as well cannot be: it conflicts, and the line, its ends and
    // the badge say over-constrained
    let r = h.call_as(
        "t",
        "sketch.constrain",
        json!({"sketch": id, "kind": "vertical", "entities": [line]}),
    );
    assert_eq!(r["ok"], json!(true), "{r}");
    let v = view(&h, id);
    assert!(!v.conflicting.is_empty(), "{:?}", v.constraints);
    let e = v.entity(line).unwrap().clone();
    assert_eq!(v.entity_held(&e), Held::Over);
    assert_eq!(v.point_held(b), Held::Over);
    let (text, held) = v.badge();
    assert_eq!(held, Held::Over);
    let n = v.conflicting.len();
    assert_eq!(
        text,
        format!(
            "Over-constrained: {n} conflicting constraint{}",
            if n == 1 { "" } else { "s" }
        )
    );
    // a curve that none of them touch stays as it was
    let other = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [50, 50], "to": [60, 70], "weld": false}),
    )["entities"][0]
        .as_u64()
        .unwrap();
    let v = view(&h, id);
    let o = v.entity(other).unwrap().clone();
    assert_ne!(v.entity_held(&o), Held::Over);
    let _ = d;
}

#[test]
fn a_repeated_constraint_marks_its_geometry_over_constrained_but_the_sketch_still_solves() {
    let (h, id) = session();
    let r = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 0], "to": [20, 0]}),
    );
    let line = r["entities"][0].as_u64().unwrap();
    for _ in 0..2 {
        run(
            &h,
            id,
            "sketch.constrain",
            json!({"kind": "horizontal", "entities": [line]}),
        );
    }
    let v = view(&h, id);
    assert!(v.solved && v.conflicting.is_empty());
    assert!(!v.redundant.is_empty(), "the two repeat each other");
    let e = v.entity(line).unwrap().clone();
    assert_eq!(v.entity_held(&e), Held::Over);
    // an empty sketch says so, in the muted state
    let (h2, id2) = session();
    assert_eq!(
        view(&h2, id2).badge(),
        ("Nothing drawn yet".to_owned(), Held::Empty)
    );
}

#[test]
fn the_colours_of_the_three_states_differ_and_stand_out_on_both_canvases() {
    use sf_gui::sketchui::{canvas_colours, held_colour, over_colour};
    fn lum(c: eframe::egui::Color32) -> f64 {
        let f = |v: u8| {
            let s = f64::from(v) / 255.0;
            if s <= 0.03928 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
    }
    fn contrast(a: eframe::egui::Color32, b: eframe::egui::Color32) -> f64 {
        let (x, y) = (lum(a), lum(b));
        (x.max(y) + 0.05) / (x.min(y) + 0.05)
    }
    for dark in [true, false] {
        let (ground, ink) = canvas_colours(dark);
        let (free, held, over) = (
            held_colour(Held::Free, dark),
            held_colour(Held::Held, dark),
            held_colour(Held::Over, dark),
        );
        assert_eq!(held, ink);
        assert_eq!(over, over_colour(dark));
        assert!(free != held && free != over && held != over);
        for c in [free, held, over] {
            assert!(
                contrast(c, ground) >= 4.5,
                "{c:?} on {ground:?} (dark {dark})"
            );
        }
        // red: more red than green and blue
        assert!(over.r() > over.g() && over.r() > over.b(), "{over:?}");
    }
}

// ------------------------------------------------------------------------ crossings

#[test]
fn where_two_curves_cross_the_click_lands_and_is_put_on_both() {
    let (h, id) = session();
    let up = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [10, 0], "to": [10, 50], "weld": false}),
    )["entities"][0]
        .as_u64()
        .unwrap();
    let level = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 20], "to": [50, 20], "weld": false}),
    )["entities"][0]
        .as_u64()
        .unwrap();
    let c1 = run(
        &h,
        id,
        "sketch.add_circle",
        json!({"center": [30, 20], "radius": 10}),
    )["entities"][0]
        .as_u64()
        .unwrap();
    let c2 = run(
        &h,
        id,
        "sketch.add_circle",
        json!({"center": [42, 20], "radius": 10}),
    )["entities"][0]
        .as_u64()
        .unwrap();
    let v = view(&h, id);
    let guess = |at: V2| {
        infer(
            &v,
            Tool::Line,
            &[],
            Snap {
                at,
                kind: SnapKind::Free,
            },
            REACH,
            BAND,
            true,
        )
        .unwrap()
    };
    let near = |a: V2, b: V2| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9;
    // two lines: x = 10 and y = 20
    let g = guess([10.8, 20.6]);
    assert!(near(g.at, [10.0, 20.0]), "{g:?}");
    assert_eq!(g.kinds, vec![Kind::OnCurve(up), Kind::OnCurve(level)]);
    // a line and a circle: y = 20 and (x - 30)^2 + (y - 20)^2 = 100, so x = 20
    let g = guess([20.6, 20.7]);
    assert!(near(g.at, [20.0, 20.0]), "{g:?}");
    assert_eq!(g.kinds, vec![Kind::OnCurve(level), Kind::OnCurve(c1)]);
    // two circles 12 apart, radius 10: 6 along, 8 across, (36, 28)
    let g = guess([36.6, 28.5]);
    assert!(near(g.at, [36.0, 28.0]), "{g:?}");
    assert_eq!(g.kinds, vec![Kind::OnCurve(c1), Kind::OnCurve(c2)]);
    // drawn there, the point stays on both when the circles move apart
    let start = g.at;
    let clicks = [start, [36.0, 60.0]];
    let wanted = specs(Tool::Line, &clicks, &[(0, g)], &[]);
    assert_eq!(wanted.len(), 2, "{wanted:?}");
    let (name, mut args) = build(Tool::Line, &clicks, 6).unwrap();
    args["infer"] = Value::Array(wanted);
    args["weld"] = json!(false);
    let r = run(&h, id, name, args);
    let line = r["entities"][0].as_u64().unwrap();
    let p = view(&h, id).entity(line).unwrap().points[0];
    let centre = view(&h, id).entity(c2).unwrap().points[0];
    run(
        &h,
        id,
        "sketch.move_point",
        json!({"point": centre, "to": [44, 20]}),
    );
    let v = view(&h, id);
    let q = v.point(p).unwrap().at;
    let on = |e: u64| {
        let ent = v.entity(e).unwrap();
        let c = v.point(ent.points[0]).unwrap().at;
        ((q[0] - c[0]).hypot(q[1] - c[1]) - ent.radius).abs() < 1e-6
    };
    assert!(on(c1) && on(c2), "{q:?} is off a circle: {:?}", v.entities);
    let c2_now = v.point(centre).unwrap().at;
    assert!(
        (c2_now[0] - 44.0).abs() < 1e-6,
        "the circle moved: {c2_now:?}"
    );
}
