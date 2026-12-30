#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Inference while drawing, without the window: which constraint a place suggests (the candidates,
//! the tolerance, which one wins), that nothing is suggested when inference is off, the
//! constraints and dimensions the drawing command is asked to add, and that the session adds them
//! with the shape in one undo step. The sketches are made by the real session and read back with
//! `sketch.info`, as the window reads them.

use serde_json::{Value, json};
use sf_core::host::SessionHost;
use sf_gui::sketchedit::{SketchView, Snap, SnapKind, Tool, V2, build};
use sf_gui::sketchinfer::{
    self as inf, Inference, Kind, Ref, Typed, Typing, fields, infer, keep_after_typing,
    parse_number, specs, typed_point,
};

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

fn free(at: V2) -> Snap {
    Snap {
        at,
        kind: SnapKind::Free,
    }
}

/// The pick distance and the direction band at 4 screen points a millimetre (8 and 6 points).
const REACH: f64 = 2.0;
const BAND: f64 = 1.5;

fn guess(v: &SketchView, tool: Tool, clicks: &[V2], at: V2) -> Option<Inference> {
    infer(v, tool, clicks, free(at), REACH, BAND, true)
}

fn near(a: V2, b: V2) -> bool {
    (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
}

/// A sketch with a slanted line from (0, 40) to (40, 70), far from where the tests draw.
fn with_slanted_line() -> (SessionHost, i64, SketchView, u64) {
    let (h, id) = session();
    let r = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 40], "to": [40, 70]}),
    );
    let line = r["entities"][0].as_u64().unwrap();
    let v = view(&h, id);
    (h, id, v, line)
}

#[test]
fn a_line_nearly_level_or_upright_is_made_so_within_the_band_and_not_beyond_it() {
    let (_h, _id, v, _) = with_slanted_line();
    let start = [100.0, 0.0];
    // 1 mm off level over 30 mm: inside the band (1.5 mm), the end goes level with the start
    let g = guess(&v, Tool::Line, &[start], [130.0, 1.0]).unwrap();
    assert_eq!(g.kinds, vec![Kind::Horizontal]);
    assert!(near(g.at, [130.0, 0.0]), "{:?}", g.at);
    let (a, b) = g.guide.unwrap();
    assert!(
        near(a, start) && b[0] > 130.0 && b[1].abs() < 1e-9,
        "the guide runs on past the end"
    );
    // 2 mm off: outside the band, nothing is suggested and the end stays where it was
    assert!(guess(&v, Tool::Line, &[start], [130.0, 2.0]).is_none());
    // upright
    let g = guess(&v, Tool::Line, &[start], [99.0, 25.0]).unwrap();
    assert_eq!(g.kinds, vec![Kind::Vertical]);
    assert!(near(g.at, [100.0, 25.0]));
    // too short to have a direction: within twice the pick distance of the start nothing is said
    assert!(guess(&v, Tool::Line, &[start], [103.0, 0.2]).is_none());
}

#[test]
fn parallel_and_perpendicular_to_a_line_of_the_sketch_are_found_and_the_end_put_on_them() {
    let (_h, _id, v, line) = with_slanted_line();
    let start = [100.0, 0.0];
    // the slanted line runs (4, 3): 40 along it, 0.8 off
    let along = [100.0 + 32.0 - 0.48, 24.0 + 0.64];
    let g = guess(&v, Tool::Line, &[start], along).unwrap();
    assert_eq!(g.kinds, vec![Kind::Parallel(Ref::Old(line))]);
    let d = [g.at[0] - start[0], g.at[1] - start[1]];
    assert!(
        (d[0] * 3.0 - d[1] * 4.0).abs() < 1e-9,
        "exactly along (4, 3): {d:?}"
    );
    // square to it: along (-3, 4)
    let g = guess(&v, Tool::Line, &[start], [100.0 - 15.0 + 0.5, 20.0]).unwrap();
    assert_eq!(g.kinds, vec![Kind::Perpendicular(Ref::Old(line))]);
    let d = [g.at[0] - start[0], g.at[1] - start[1]];
    assert!((d[0] * 4.0 + d[1] * 3.0).abs() < 1e-9, "{d:?}");
}

#[test]
fn level_wins_over_parallel_and_a_point_wins_over_a_direction() {
    let (h, id) = session();
    // a level line: drawing level is both horizontal and parallel to it; horizontal wins
    let r = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 50], "to": [40, 50]}),
    );
    let level = r["entities"][0].as_u64().unwrap();
    let v = view(&h, id);
    let g = guess(&v, Tool::Line, &[[100.0, 0.0]], [130.0, 0.5]).unwrap();
    assert_eq!(g.kinds, vec![Kind::Horizontal], "rank 2 before rank 6");
    // the middle of the line (20, 50) is near: the middle wins over the upright direction from
    // (20.5, 0)
    let g = guess(&v, Tool::Line, &[[20.5, 0.0]], [20.8, 49.5]).unwrap();
    assert_eq!(g.kinds, vec![Kind::Midpoint(level)]);
    assert!(near(g.at, [20.0, 50.0]));
    // a point of the sketch under the pointer (the snap found it) wins over everything
    let end = v
        .points
        .iter()
        .find(|p| near(p.at, [40.0, 50.0]))
        .unwrap()
        .id;
    let snapped = Snap {
        at: [40.0, 50.0],
        kind: SnapKind::Point(end),
    };
    let g = infer(&v, Tool::Line, &[[40.0, 0.0]], snapped, REACH, BAND, true).unwrap();
    assert_eq!(g.kinds, vec![Kind::Coincident(end)]);
    // ranks, as the module says
    let mut all = [
        Kind::OnCurve(1),
        Kind::Parallel(Ref::New(0)),
        Kind::Perpendicular(Ref::New(0)),
        Kind::Tangent(1),
        Kind::Horizontal,
        Kind::Midpoint(1),
        Kind::Coincident(1),
    ];
    all.sort_by_key(|k| k.rank());
    assert_eq!(
        all.map(Kind::label),
        [
            "Coincident",
            "Midpoint",
            "Horizontal",
            "Tangent",
            "Perpendicular",
            "Parallel",
            "Point on curve"
        ]
    );
}

#[test]
fn a_direction_and_a_curve_hold_together_where_they_meet() {
    let (h, id) = session();
    // an upright line at x = 60 from y = -20 to 20
    let r = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [60, -20], "to": [60, 20]}),
    );
    let wall = r["entities"][0].as_u64().unwrap();
    let v = view(&h, id);
    // a nearly level line from (0, 5) ending near the wall: level, and on the wall at (60, 5)
    let g = guess(&v, Tool::Line, &[[0.0, 5.0]], [59.2, 5.8]).unwrap();
    assert_eq!(g.kinds, vec![Kind::Horizontal, Kind::OnCurve(wall)]);
    assert!(near(g.at, [60.0, 5.0]), "{:?}", g.at);
    // the end only near the wall, not level: on the curve alone
    let g = guess(&v, Tool::Line, &[[0.0, -30.0]], [59.5, 10.0]).unwrap();
    assert_eq!(g.kinds, vec![Kind::OnCurve(wall)]);
    assert!(near(g.at, [60.0, 10.0]));
    // the first click of a line on the wall
    let g = guess(&v, Tool::Line, &[], [60.7, 3.0]).unwrap();
    assert_eq!(g.kinds, vec![Kind::OnCurve(wall)]);
}

#[test]
fn tangent_off_the_end_of_an_arc_and_a_circle_touching_a_line() {
    let (h, id) = session();
    // an arc about (0, 0), radius 10, from 0 to 90 degrees: it ends at (0, 10) heading -x
    let r = run(
        &h,
        id,
        "sketch.add_arc",
        json!({"center": [0, 0], "radius": 10, "start_deg": 0, "end_deg": 90}),
    );
    let arc = r["entities"][0].as_u64().unwrap();
    let floor = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [-50, -40], "to": [50, -40]}),
    )["entities"][0]
        .as_u64()
        .unwrap();
    let v = view(&h, id);
    let g = guess(&v, Tool::Line, &[[0.0, 10.0]], [-20.0, 10.0 + 1.0]).unwrap();
    // (the tangent there is level too: level ranks before tangent)
    assert_eq!(g.kinds, vec![Kind::Horizontal]);
    // from the start (10, 0) the arc leaves heading -y; slanted away a little it is tangent
    let g = guess(&v, Tool::Line, &[[10.0, 0.0]], [10.0, -20.0]);
    assert_eq!(
        g.unwrap().kinds,
        vec![Kind::Vertical],
        "straight down is upright first"
    );
    // a circle about (0, -30) with its rim near the floor at y = -40: radius 10, touching
    let g = guess(&v, Tool::Circle, &[[0.0, -30.0]], [0.3, -39.4]).unwrap();
    assert_eq!(g.kinds, vec![Kind::Tangent(floor)]);
    assert!((((g.at[0]).powi(2) + (g.at[1] + 30.0).powi(2)).sqrt() - 10.0).abs() < 1e-9);
    // the tangent off a slanted arc end: an arc from 0 to 45 degrees ends heading (-1, 1)
    let _ = arc;
    let r = run(
        &h,
        id,
        "sketch.add_arc",
        json!({"center": [100, 0], "radius": 10, "start_deg": 0, "end_deg": 45}),
    );
    let slant = r["entities"][0].as_u64().unwrap();
    let v = view(&h, id);
    let s = 10.0 / 2f64.sqrt();
    let end = [100.0 + s, s];
    let g = guess(&v, Tool::Line, &[end], [end[0] - 20.0, end[1] + 20.5]).unwrap();
    assert_eq!(g.kinds, vec![Kind::Tangent(slant)]);
}

#[test]
fn nothing_is_suggested_when_inference_is_off_or_for_tools_without_it() {
    let (_h, _id, v, _) = with_slanted_line();
    let start = [100.0, 0.0];
    assert!(
        infer(
            &v,
            Tool::Line,
            &[start],
            free([130.0, 0.5]),
            REACH,
            BAND,
            false
        )
        .is_none()
    );
    assert!(guess(&v, Tool::Line, &[start], [130.0, 0.5]).is_some());
    // tools and clicks that have none
    assert!(guess(&v, Tool::Spline, &[start], [130.0, 0.5]).is_none());
    assert!(guess(&v, Tool::Slot, &[start], [130.0, 0.5]).is_none());
    assert!(guess(&v, Tool::Arc, &[start, [110.0, 0.0]], [130.0, 0.5]).is_none());
    assert!(guess(&v, Tool::Select, &[], [20.0, 55.0]).is_none());
    // and nothing is asked of the command then
    assert!(specs(Tool::Line, &[start, [130.0, 0.5]], &[], &[]).is_empty());
}

#[test]
fn what_was_suggested_becomes_the_command_s_infer_and_the_session_adds_it_in_one_undo_step() {
    let (h, id, v, line) = with_slanted_line();
    // a polyline: start on the middle of the slanted line, then level, then upright
    let mid = [20.0, 55.0];
    let g0 = guess(&v, Tool::Polyline, &[], [20.5, 55.5]).unwrap();
    assert_eq!(g0.kinds, vec![Kind::Midpoint(line)]);
    let g1 = guess(&v, Tool::Polyline, &[mid], [70.0, 55.6]).unwrap();
    assert_eq!(g1.kinds, vec![Kind::Horizontal]);
    let c1 = g1.at;
    let g2 = guess(&v, Tool::Polyline, &[mid, c1], [70.4, 90.0]).unwrap();
    // upright, and square to the line just drawn: upright ranks first
    assert_eq!(g2.kinds, vec![Kind::Vertical]);
    let clicks = [mid, c1, g2.at];
    let hints = vec![(0, g0), (1, g1), (2, g2)];
    let wanted = specs(Tool::Polyline, &clicks, &hints, &[]);
    assert_eq!(
        wanted,
        vec![
            json!({"kind": "midpoint", "points": [{"new": 0, "point": 0}], "entities": [line]}),
            json!({"kind": "horizontal", "points": [], "entities": [{"new": 0}]}),
            json!({"kind": "vertical", "points": [], "entities": [{"new": 1}]}),
        ]
    );
    let before = view(&h, id);
    let (name, mut args) = build(Tool::Polyline, &clicks, 6).unwrap();
    args["infer"] = Value::Array(wanted);
    let r = run(&h, id, name, args);
    let kinds: Vec<&str> = r["inferred"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds, ["midpoint", "horizontal", "vertical"]);
    assert!(
        r["inferred"]
            .as_array()
            .unwrap()
            .iter()
            .all(|x| x["constraint"].is_u64())
    );
    let after = view(&h, id);
    assert_eq!(after.constraints.len(), before.constraints.len() + 3);
    // the status line says them
    let said = inf::said("Polyline added", &r["inferred"]).unwrap();
    assert_eq!(
        said,
        "Polyline added; Midpoint, Horizontal and Vertical added"
    );
    // one undo takes the lines and their constraints back together
    let u = h.call_as("t", "session.undo", json!({}));
    assert_eq!(u["ok"], json!(true), "{u}");
    let back = view(&h, id);
    assert_eq!(back.entities, before.entities);
    assert_eq!(back.constraints, before.constraints);
}

#[test]
fn a_constraint_that_would_over_constrain_is_left_out_and_said_so() {
    let (h, id) = session();
    let r = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 0], "to": [40, 0]}),
    );
    let base = r["entities"][0].as_u64().unwrap();
    run(
        &h,
        id,
        "sketch.constrain",
        json!({"kind": "horizontal", "entities": [base]}),
    );
    // a second level line asked to be both horizontal and parallel to the first: the second
    // repeats what the first already holds
    let r = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 10], "to": [40, 10], "infer": [
            {"kind": "horizontal", "entities": [{"new": 0}]},
            {"kind": "parallel", "entities": [{"new": 0}, base]},
        ]}),
    );
    let got = &r["inferred"];
    assert!(got[0]["constraint"].is_u64(), "{got}");
    assert_eq!(
        got[1]["skipped"],
        json!("it would over-constrain the sketch"),
        "{got}"
    );
    let said = inf::said("Line added", got).unwrap();
    assert_eq!(
        said,
        "Line added; Horizontal added; Parallel not added (it would over-constrain the sketch)"
    );
    let v = view(&h, id);
    assert!(v.conflicting.is_empty() && v.solved, "nothing fights");
    // an end drawn on a point is joined to it: reported, not added twice
    let r = run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [40, 0], "to": [40, 30], "infer": [
            {"kind": "coincident", "points": [{"new": 0, "point": 0}, v.points.iter().find(|p| near(p.at, [40.0, 0.0])).unwrap().id]},
        ]}),
    );
    assert_eq!(r["inferred"][0]["joined"], json!(true), "{}", r["inferred"]);
    // a reference that is not there is an error, not a guess
    let bad = h.call_as(
        "t",
        "sketch.add_line",
        json!({"sketch": id, "from": [0, 50], "to": [9, 50], "infer": [
            {"kind": "horizontal", "entities": [{"new": 3}]}]}),
    );
    assert_eq!(bad["ok"], json!(false), "{bad}");
}

#[test]
fn typed_numbers_place_the_click_and_become_driving_dimensions() {
    assert_eq!(parse_number(" 25 "), Some(25.0));
    assert_eq!(parse_number("12,5"), Some(12.5));
    assert_eq!(parse_number("30mm"), Some(30.0));
    assert_eq!(parse_number("abc"), None);
    assert_eq!(fields(Tool::Line, 1), ["Length", "Angle"]);
    assert_eq!(fields(Tool::Rectangle, 1), ["Width", "Height"]);
    assert_eq!(fields(Tool::Circle, 1), ["Diameter"]);
    assert!(
        fields(Tool::Line, 0).is_empty(),
        "the start is clicked first"
    );
    // typing: Tab goes round the boxes
    let mut t = Typing::starting("2");
    t.push("5");
    t.tab(2);
    t.push("9");
    t.push("0");
    t.backspace();
    t.push("0");
    assert_eq!(
        t.values(),
        Typed {
            first: Some(25.0),
            second: Some(90.0)
        }
    );
    t.tab(2);
    assert_eq!(t.field, 0);
    // a length along the pointer's direction, or at the typed angle
    let a = [10.0, 10.0];
    let len = Typed {
        first: Some(25.0),
        second: None,
    };
    assert!(near(
        typed_point(Tool::Line, &[a], [50.0, 10.0], len).unwrap(),
        [35.0, 10.0]
    ));
    let both = Typed {
        first: Some(20.0),
        second: Some(90.0),
    };
    assert!(near(
        typed_point(Tool::Line, &[a], [50.0, 10.0], both).unwrap(),
        [10.0, 30.0]
    ));
    assert!(
        typed_point(
            Tool::Line,
            &[a],
            [50.0, 10.0],
            Typed {
                first: Some(0.0),
                second: None
            }
        )
        .is_none()
    );
    // a rectangle on the side of the pointer; a circle by its diameter
    let wh = Typed {
        first: Some(40.0),
        second: Some(30.0),
    };
    assert!(near(
        typed_point(Tool::Rectangle, &[a], [0.0, 0.0], wh).unwrap(),
        [-30.0, -20.0]
    ));
    let d = Typed {
        first: Some(20.0),
        second: None,
    };
    assert!(near(
        typed_point(Tool::Circle, &[a], [10.0, 50.0], d).unwrap(),
        [10.0, 20.0]
    ));
    // the dimensions: the length of the line, the angle along an axis held as upright
    let wanted = specs(Tool::Line, &[a, [10.0, 30.0]], &[], &[(1, both)]);
    assert_eq!(
        wanted,
        vec![
            json!({"kind": "distance", "points": [{"new": 0, "point": 0}, {"new": 0, "point": 1}], "entities": [], "value": 20.0}),
            json!({"kind": "vertical", "points": [], "entities": [{"new": 0}]}),
        ]
    );
    // a direction suggested still holds when only a length is typed; a place does not
    let level = Inference {
        kinds: vec![Kind::Horizontal, Kind::OnCurve(7)],
        at: [40.0, 10.0],
        guide: Some((a, [50.0, 10.0])),
    };
    let kept = keep_after_typing(Tool::Line, Some(&level), len, [35.0, 10.0]).unwrap();
    assert_eq!(kept.kinds, vec![Kind::Horizontal]);
    assert!(near(kept.at, [35.0, 10.0]));
    assert!(keep_after_typing(Tool::Line, Some(&level), both, [10.0, 30.0]).is_none());
    // the session makes the length a driving dimension of the line
    let (h, id) = session();
    let (name, mut args) = build(Tool::Line, &[a, [35.0, 10.0]], 6).unwrap();
    args["infer"] = Value::Array(specs(
        Tool::Line,
        &[a, [35.0, 10.0]],
        &[(1, kept)],
        &[(1, len)],
    ));
    let r = run(&h, id, name, args);
    let said = inf::said("Line added", &r["inferred"]).unwrap();
    assert_eq!(
        said,
        "Line added; Horizontal added; dimension d1 = 25 mm added"
    );
    let v = view(&h, id);
    let d1 = v.constraints.iter().find(|c| c.name == "d1").unwrap();
    assert!(d1.driving && (d1.value - 25.0).abs() < 1e-9);
}
