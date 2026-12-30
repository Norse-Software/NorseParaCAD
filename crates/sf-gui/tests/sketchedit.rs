#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What the window knows of a sketch and how it edits it: reading `sketch.info`, finding things
//! under the pointer, what each tool draws from its clicks (run against the real session), and
//! which constraint a selection allows. Numbers are checked against formulas written here, not
//! against the code under test.

use serde_json::{Value, json};
use sf_core::host::SessionHost;
use sf_gui::sketchedit::*;

fn session() -> (SessionHost, i64) {
    let host = sf_mcp::start_session(None);
    let r = host.call_as("t", "part.new", json!({"title": "P"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let r = host.call_as("t", "sketch.new", json!({"plane": "XY"}));
    assert_eq!(r["ok"], json!(true), "{r}");
    let id = r["result"]["sketch"].as_i64().unwrap();
    (host, id)
}

fn run(h: &SessionHost, id: i64, name: &str, mut args: Value) -> Value {
    args["sketch"] = json!(id);
    let r = h.call_as("t", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

fn view(h: &SessionHost, id: i64) -> SketchView {
    let r = h.call_as("t", "sketch.info", json!({"sketch": id}));
    SketchView::from_info(&r["result"]).expect("the info can be read")
}

fn draw(h: &SessionHost, id: i64, tool: Tool, pts: &[V2], sides: usize) {
    let (name, args) = build(tool, pts, sides).unwrap();
    run(h, id, name, args);
}

#[test]
fn the_info_of_a_sketch_is_read_into_a_view_with_what_the_session_says() {
    let (h, id) = session();
    run(
        &h,
        id,
        "sketch.add_rectangle",
        json!({"corner1": [0, 0], "corner2": [40, 30]}),
    );
    run(
        &h,
        id,
        "sketch.add_circle",
        json!({"center": [10, 10], "radius": 4}),
    );
    run(
        &h,
        id,
        "sketch.add_arc",
        json!({"center": [60, 0], "radius": 5, "start_deg": 30, "end_deg": 200}),
    );
    let v = view(&h, id);
    assert_eq!(v.feature, id);
    assert_eq!(v.plane_name, "XY");
    assert_eq!(v.normal, [0.0, 0.0, 1.0]);
    assert_eq!(v.entities.iter().filter(|e| e.kind == "line").count(), 4);
    let c = v.entities.iter().find(|e| e.kind == "circle").unwrap();
    assert_eq!((c.radius, v.centre(c).unwrap()), (4.0, [10.0, 10.0]));
    let a = v.entities.iter().find(|e| e.kind == "arc").unwrap();
    assert!((a.start_deg - 30.0).abs() < 1e-9 && (a.end_deg - 200.0).abs() < 1e-9);
    assert!(v.points.iter().any(|p| p.origin));
    // a rectangle is held square by its horizontal and vertical constraints
    assert_eq!(
        v.constraints
            .iter()
            .filter(|c| c.kind == "horizontal")
            .count(),
        2
    );
    // free: 4 corners (8) + circle (3) + arc (3 + 2 ends held by radius? whatever the session says)
    let st = h.call_as("t", "sketch.info", json!({"sketch": id}));
    assert_eq!(
        v.dof as u64,
        st["result"]["status"]["degrees_of_freedom"]
            .as_u64()
            .unwrap()
    );
    assert!(v.dof > 0 && !v.fully);
    assert_eq!(v.regions, Some(2), "the rectangle and the circle");
    // a sketch that is not there is not read
    assert!(SketchView::from_info(&json!({"ok": false})).is_none());
}

#[test]
fn what_is_under_the_pointer_is_the_nearest_point_then_the_nearest_curve_within_the_reach() {
    let (h, id) = session();
    run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 0], "to": [100, 0]}),
    );
    run(
        &h,
        id,
        "sketch.add_circle",
        json!({"center": [50, 50], "radius": 20}),
    );
    run(
        &h,
        id,
        "sketch.add_arc",
        json!({"center": [-50, 0], "radius": 10, "start_deg": 0, "end_deg": 90}),
    );
    let v = view(&h, id);
    let line = v.entities.iter().find(|e| e.kind == "line").unwrap();
    let circle = v.entities.iter().find(|e| e.kind == "circle").unwrap();
    let arc = v.entities.iter().find(|e| e.kind == "arc").unwrap();
    // along a line, by the formula for the distance to a segment
    assert!((v.distance_to(line, [30.0, 7.0]) - 7.0).abs() < 1e-12);
    assert!(
        (v.distance_to(line, [-3.0, 4.0]) - 5.0).abs() < 1e-12,
        "beyond the end: to the end"
    );
    assert!(
        (v.distance_to(line, [103.0, 4.0]) - 5.0).abs() < 1e-12,
        "beyond the far end: to that end"
    );
    assert!((v.distance_to(circle, [50.0, 80.0]) - 10.0).abs() < 1e-12);
    assert!((v.distance_to(circle, [50.0, 50.0]) - 20.0).abs() < 1e-12);
    // an arc from 0 to 90 degrees: inside the sweep it is the distance to the circle,
    // outside it the distance to the nearer end
    assert!(
        (v.distance_to(arc, [-50.0 + 14.0 * 0.5f64.sqrt(), 14.0 * 0.5f64.sqrt()]) - 4.0).abs()
            < 1e-9
    );
    let end0 = [-40.0, 0.0];
    assert!((v.distance_to(arc, [-50.0 + 14.0, -3.0]) - dist([-36.0, -3.0], end0)).abs() < 1e-9);
    // picking
    assert_eq!(
        v.pick([0.2, 0.1], 1.0).map(|p| matches!(p, Pick::Point(_))),
        Some(true)
    );
    assert_eq!(v.pick([50.0, 0.4], 1.0), Some(Pick::Entity(line.id)));
    assert_eq!(v.pick([50.0, 30.5], 1.0), Some(Pick::Entity(circle.id)));
    assert_eq!(v.pick([50.0, 200.0], 1.0), None);
    // a point wins over a curve through the same place
    let p = v.points.iter().find(|p| p.at == [100.0, 0.0]).unwrap();
    assert_eq!(v.pick([100.0, 0.3], 1.0), Some(Pick::Point(p.id)));
    // sweeps
    assert!(within_sweep(10.0, 0.0, 90.0) && !within_sweep(100.0, 0.0, 90.0));
    assert!(within_sweep(-10.0, 350.0, 20.0) && within_sweep(0.0, 350.0, 20.0));
    assert!(!within_sweep(30.0, 350.0, 20.0));
}

#[test]
fn every_tool_draws_through_the_session_what_its_clicks_say() {
    let (h, id) = session();
    draw(&h, id, Tool::Line, &[[0.0, 0.0], [10.0, 5.0]], 6);
    draw(&h, id, Tool::Rectangle, &[[20.0, 0.0], [50.0, 20.0]], 6);
    draw(
        &h,
        id,
        Tool::RectangleCentre,
        &[[100.0, 100.0], [110.0, 105.0]],
        6,
    );
    draw(&h, id, Tool::Circle, &[[0.0, 50.0], [3.0, 54.0]], 6);
    draw(
        &h,
        id,
        Tool::Arc,
        &[[0.0, -50.0], [10.0, -50.0], [0.0, -40.0]],
        6,
    );
    draw(
        &h,
        id,
        Tool::Slot,
        &[[100.0, 0.0], [130.0, 0.0], [115.0, 5.0]],
        6,
    );
    draw(&h, id, Tool::Polygon, &[[-50.0, 0.0], [-40.0, 0.0]], 5);
    draw(
        &h,
        id,
        Tool::Polyline,
        &[
            [0.0, 80.0],
            [10.0, 80.0],
            [10.0, 90.0],
            [0.0, 90.0],
            [0.0, 80.0],
        ],
        6,
    );
    draw(
        &h,
        id,
        Tool::Spline,
        &[[0.0, 120.0], [10.0, 125.0], [20.0, 120.0]],
        6,
    );
    let v = view(&h, id);
    // the centre rectangle also draws its two diagonals, the polygon the circle through its
    // corners and the slot the line between the centres of its ends (wave 6: it is there to be
    // dimensioned), all as construction geometry
    let of = |k: &str| {
        v.entities
            .iter()
            .filter(|e| e.kind == k && !e.construction)
            .count()
    };
    let cons: Vec<_> = v
        .entities
        .iter()
        .filter(|e| e.construction)
        .map(|e| (e.kind.clone(), e.points.clone()))
        .collect();
    assert_eq!(cons.len(), 4, "{cons:?}");
    // line 1 + rectangle 4 + centre rectangle 4 + slot 2 + polygon 5 + polyline 4
    assert_eq!(of("line"), 1 + 4 + 4 + 2 + 5 + 4);
    // circle + the slot's two round ends are arcs; the drawn arc
    assert_eq!(of("circle"), 1);
    assert_eq!(of("arc"), 1 + 2);
    assert_eq!(of("spline"), 1);
    let circle = v.entities.iter().find(|e| e.kind == "circle").unwrap();
    assert!(
        (circle.radius - 5.0).abs() < 1e-12,
        "3-4-5: the click is 5 from the centre"
    );
    let arc = v
        .entities
        .iter()
        .find(|e| e.kind == "arc" && (e.radius - 10.0).abs() < 1e-9)
        .unwrap();
    assert!(arc.start_deg.rem_euclid(360.0).abs() < 1e-9 && (arc.end_deg - 90.0).abs() < 1e-9);
    // the slot: 30 long between centres, 10 wide (the click is 5 off the axis), round ends of radius 5
    assert!(
        v.entities
            .iter()
            .any(|e| e.kind == "arc" && (e.radius - 5.0).abs() < 1e-9)
    );
    // the centre rectangle is 20 by 10 about its centre
    assert!(
        v.points
            .iter()
            .any(|p| (p.at[0] - 90.0).abs() < 1e-9 && (p.at[1] - 95.0).abs() < 1e-9)
    );
    assert!(
        v.points
            .iter()
            .any(|p| (p.at[0] - 110.0).abs() < 1e-9 && (p.at[1] - 105.0).abs() < 1e-9)
    );
    // the polygon's corners are 10 from its centre
    let pent = v
        .points
        .iter()
        .filter(|p| (dist(p.at, [-50.0, 0.0]) - 10.0).abs() < 1e-9)
        .count();
    assert_eq!(pent, 5);
    // the closed polyline (last click on the first) was closed, not given a repeated point
    assert!(v.regions.unwrap() >= 5, "{:?}", v.regions);
}

#[test]
fn clicks_that_cannot_make_a_shape_are_refused_with_a_reason() {
    for (t, pts) in [
        (Tool::Line, vec![[1.0, 1.0], [1.0, 1.0]]),
        (Tool::Line, vec![[1.0, 1.0]]),
        (Tool::Rectangle, vec![[0.0, 0.0], [5.0, 0.0]]),
        (Tool::RectangleCentre, vec![[0.0, 0.0], [0.0, 3.0]]),
        (Tool::Circle, vec![[2.0, 2.0], [2.0, 2.0]]),
        (Tool::Arc, vec![[0.0, 0.0], [5.0, 0.0], [10.0, 0.0]]),
        (Tool::Slot, vec![[0.0, 0.0], [10.0, 0.0], [5.0, 0.0]]),
        (Tool::Polygon, vec![[1.0, 1.0], [1.0, 1.0]]),
        (Tool::Polyline, vec![[1.0, 1.0]]),
        (Tool::Spline, vec![]),
        (Tool::Select, vec![[0.0, 0.0]]),
    ] {
        assert!(build(t, &pts, 6).is_err(), "{t:?} {pts:?}");
    }
    // a polyline ending where it began is closed
    let (n, a) = build(
        Tool::Polyline,
        &[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0], [0.0, 0.0]],
        6,
    )
    .unwrap();
    assert_eq!(
        (
            n,
            a["closed"].as_bool(),
            a["points"].as_array().unwrap().len()
        ),
        ("sketch.add_polyline", Some(true), 3)
    );
    let (_, a) = build(Tool::Polyline, &[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]], 6).unwrap();
    assert_eq!(a["closed"].as_bool(), Some(false));
}

#[test]
fn the_preview_shows_the_shape_the_clicks_would_make() {
    let c = [0.0, 0.0];
    assert_eq!(
        shapes(Tool::Line, &[], [1.0, 1.0], 6),
        vec![],
        "nothing before the first click"
    );
    assert_eq!(
        shapes(Tool::Line, &[c], [3.0, 4.0], 6),
        vec![Shape::Line(c, [3.0, 4.0])]
    );
    assert_eq!(
        shapes(Tool::Circle, &[c], [3.0, 4.0], 6),
        vec![Shape::Circle(c, 5.0)]
    );
    let Shape::Poly(r) = &shapes(Tool::Rectangle, &[[0.0, 0.0]], [4.0, 3.0], 6)[0] else {
        panic!()
    };
    assert_eq!(r.len(), 5);
    assert_eq!((r[1], r[2], r[3]), ([4.0, 0.0], [4.0, 3.0], [0.0, 3.0]));
    let Shape::Poly(p) = &shapes(Tool::Polygon, &[c], [10.0, 0.0], 6)[0] else {
        panic!()
    };
    assert_eq!(p.len(), 7);
    for q in p {
        assert!((dist(*q, c) - 10.0).abs() < 1e-9);
    }
    // an arc is a line to the start until the end is chosen
    assert_eq!(
        shapes(Tool::Arc, &[c], [5.0, 0.0], 6),
        vec![Shape::Line(c, [5.0, 0.0])]
    );
    let Shape::Arc(cc, r, a0, a1) = shapes(Tool::Arc, &[c, [5.0, 0.0]], [0.0, 7.0], 6)[0].clone()
    else {
        panic!()
    };
    assert_eq!((cc, r, a0.round(), a1.round()), (c, 5.0, 0.0, 90.0));
    // the width of a slot is twice the distance from the axis
    assert!((slot_width([0.0, 0.0], [10.0, 0.0], [3.0, -4.0]) - 8.0).abs() < 1e-12);
    // what is previewed is what is built
    let (_, a) = build(Tool::Circle, &[c, [3.0, 4.0]], 6).unwrap();
    assert_eq!(a["radius"], json!(5.0));
}

#[test]
fn the_view_zooms_about_the_pointer_and_clicks_land_on_points_then_on_the_grid() {
    let size = (800.0, 600.0);
    let mut cam = Cam2 {
        centre: [10.0, 20.0],
        scale: 4.0,
    };
    let w = [13.0, 17.0];
    let s = cam.to_screen(w, size);
    assert_eq!(s, (400.0 + 12.0, 300.0 + 12.0), "y goes up on the screen");
    let back = cam.to_world(s, size);
    assert!((back[0] - w[0]).abs() < 1e-12 && (back[1] - w[1]).abs() < 1e-12);
    let under = cam.to_world((123.0, 456.0), size);
    cam.zoom(2.0, (123.0, 456.0), size);
    assert!((cam.scale - 8.0).abs() < 1e-12);
    let after = cam.to_world((123.0, 456.0), size);
    assert!((under[0] - after[0]).abs() < 1e-9 && (under[1] - after[1]).abs() < 1e-9);
    // panning by a drag of the mouse moves the picture the same way
    let m = cam.to_screen([0.0, 0.0], size);
    cam.pan(30.0, -10.0);
    let n = cam.to_screen([0.0, 0.0], size);
    assert!((n.0 - m.0 - 30.0).abs() < 1e-9 && (n.1 - m.1 + 10.0).abs() < 1e-9);
    // fitting
    let f = Cam2::fit([0.0, 0.0], [100.0, 50.0], size);
    assert_eq!(f.centre, [50.0, 25.0]);
    assert!(f.scale * 100.0 <= 800.0 && f.scale * 50.0 <= 600.0);
    // the grid is 1, 2 or 5 times a power of ten and at least 14 points wide
    for scale in [0.05, 0.3, 1.0, 4.0, 37.0, 900.0] {
        let g = grid_step(scale);
        assert!(
            g * scale >= 14.0 - 1e-9 && g * scale < 14.0 * 2.5 + 1e-9,
            "{scale} {g}"
        );
        let m = g / 10f64.powf(g.log10().floor());
        assert!([1.0, 2.0, 5.0].iter().any(|k| (m - k).abs() < 1e-9), "{g}");
    }
    let (h, id) = session();
    run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 0], "to": [10.2, 5.3]}),
    );
    let v = view(&h, id);
    let end = v
        .points
        .iter()
        .find(|p| (p.at[0] - 10.2).abs() < 1e-9)
        .unwrap();
    let s = snap(&v, [10.0, 5.0], 0.5, Some(1.0));
    assert_eq!((s.at, s.kind), ([10.2, 5.3], SnapKind::Point(end.id)));
    let s = snap(&v, [20.4, 7.6], 0.5, Some(1.0));
    assert_eq!((s.at, s.kind), ([20.0, 8.0], SnapKind::Grid));
    let s = snap(&v, [20.4, 7.6], 0.5, None);
    assert_eq!((s.at, s.kind), ([20.4, 7.6], SnapKind::Free));
}

#[test]
fn a_selection_gives_the_constraint_it_fits_and_the_session_takes_it_and_loses_freedom() {
    let (h, id) = session();
    run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [0, 0], "to": [40, 3]}),
    );
    run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [50, 0], "to": [52, 30]}),
    );
    run(
        &h,
        id,
        "sketch.add_circle",
        json!({"center": [0, 60], "radius": 5}),
    );
    run(
        &h,
        id,
        "sketch.add_circle",
        json!({"center": [30, 60], "radius": 9}),
    );
    let v = view(&h, id);
    let lines: Vec<u64> = v
        .entities
        .iter()
        .filter(|e| e.kind == "line")
        .map(|e| e.id)
        .collect();
    let circles: Vec<u64> = v
        .entities
        .iter()
        .filter(|e| e.kind == "circle")
        .map(|e| e.id)
        .collect();
    let sel = |ids: &[u64]| ids.iter().map(|i| Pick::Entity(*i)).collect::<Vec<_>>();
    // the proposals, by the shape of the selection
    let ok = |b: &str, s: &[Pick]| propose(&v, b, s).unwrap();
    assert_eq!(ok("horizontal", &sel(&lines[..1])).entities, vec![lines[0]]);
    assert_eq!(ok("parallel", &sel(&lines)).kind, "parallel");
    assert_eq!(ok("equal", &sel(&circles)).kind, "equal");
    assert_eq!(ok("concentric", &sel(&circles)).kind, "concentric");
    assert!(propose(&v, "parallel", &sel(&circles)).is_err());
    assert!(
        propose(&v, "horizontal", &sel(&lines)).is_err(),
        "two lines is not one"
    );
    assert!(propose(&v, "coincident", &sel(&lines[..1])).is_err());
    assert!(propose(&v, "fix", &[]).is_err());
    assert!(propose(&v, "nonsense", &sel(&lines)).is_err());
    // the dimension is the measure of what the geometry is now
    let d = ok("dimension", &sel(&lines[..1]));
    assert_eq!(d.kind, "distance");
    assert!((d.value.unwrap() - 40f64.hypot(3.0)).abs() < 1e-9);
    let d = ok("dimension", &sel(&circles[1..]));
    assert_eq!((d.kind, d.value), ("radius", Some(9.0)));
    assert_eq!(ok("diameter", &sel(&circles[1..])).value, Some(18.0));
    let d = ok("dimension", &sel(&lines));
    assert_eq!(d.kind, "angle");
    let (a0, a1) = (
        (3.0f64).atan2(40.0).to_degrees(),
        (30.0f64).atan2(2.0).to_degrees(),
    );
    assert!((d.value.unwrap() - (a1 - a0)).abs() < 1e-9, "{:?}", d.value);
    // a point and a line: the distance square onto the line
    let l0 = v.entity(lines[0]).unwrap();
    let far = v.points.iter().find(|p| p.at == [50.0, 0.0]).unwrap();
    let d = propose(&v, "dimension", &[Pick::Point(far.id), Pick::Entity(l0.id)]).unwrap();
    assert_eq!(d.kind, "distance_pl");
    let want = (50.0 * 3.0 - 0.0 * 40.0f64).abs() / 40f64.hypot(3.0);
    assert!(
        (d.value.unwrap() - want).abs() < 1e-9,
        "{:?} {want}",
        d.value
    );
    assert_eq!(d.points.len(), 3);
    // each proposal is taken by the session, and the freedom goes down
    let mut dof = view(&h, id).dof;
    for (button, s) in [
        ("horizontal", sel(&lines[..1])),
        ("vertical", sel(&lines[1..])),
        ("equal", sel(&circles)),
        ("diameter", sel(&circles[..1])),
    ] {
        let p = propose(&view(&h, id), button, &s).unwrap();
        let mut args = p.args(None);
        args["sketch"] = json!(id);
        let r = h.call_as("t", "sketch.constrain", args);
        assert_eq!(r["ok"], json!(true), "{button}: {r}");
        let now = view(&h, id).dof;
        assert!(now < dof, "{button}: {dof} -> {now}");
        dof = now;
    }
    // a typed number overrides the measured one
    let p = propose(&view(&h, id), "dimension", &sel(&lines[..1])).unwrap();
    let mut args = p.args(Some(25.0));
    args["sketch"] = json!(id);
    assert_eq!(h.call_as("t", "sketch.constrain", args)["ok"], json!(true));
    let v = view(&h, id);
    let l = v.entity(lines[0]).unwrap();
    let (a, b) = v.line_ends(l).unwrap();
    assert!((dist(a, b) - 25.0).abs() < 1e-6);
    let dim = v.constraints.iter().find(|c| c.kind == "distance").unwrap();
    assert!(dim.is_dimension() && (dim.value - 25.0).abs() < 1e-9);
}

#[test]
fn the_ends_of_a_sweep_belong_to_it_and_a_polyline_of_three_points_is_not_closed() {
    assert!(within_sweep(0.0, 0.0, 90.0) && within_sweep(90.0, 0.0, 90.0));
    assert!(!within_sweep(90.5, 0.0, 90.0) && !within_sweep(-0.5, 0.0, 90.0));
    let (_, a) = build(Tool::Polyline, &[[0.0, 0.0], [5.0, 0.0], [0.0, 0.0]], 6).unwrap();
    assert_eq!(a["closed"].as_bool(), Some(false));
    assert_eq!(a["points"].as_array().unwrap().len(), 3);
}

#[test]
fn two_points_make_their_line_level_when_a_line_joins_them_and_each_other_level_when_none_does() {
    // (wave 1, agent 1.3, b7794f7: two points with no line between them are no longer refused;
    // they are held level or upright with each other, `horizontal`/`vertical` on the points,
    // which sf-sketch solves since eae974f. Two ends of one line still hold the line itself.)
    let (h, id) = session();
    run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [10, 10], "to": [30, 12]}),
    );
    run(
        &h,
        id,
        "sketch.add_line",
        json!({"from": [50, 10], "to": [80, 12]}),
    );
    let v = view(&h, id);
    let ends = |x: f64| v.points.iter().find(|p| p.at[0] == x).unwrap().id;
    let joined = propose(
        &v,
        "horizontal",
        &[Pick::Point(ends(10.0)), Pick::Point(ends(30.0))],
    )
    .unwrap();
    let line = v
        .entities
        .iter()
        .find(|e| v.line_ends(e).unwrap().0[0] == 10.0)
        .unwrap();
    assert_eq!(
        (joined.kind, joined.points, joined.entities),
        ("horizontal", vec![], vec![line.id]),
        "the ends of one line hold the line, not the two points"
    );
    // one end of each of two lines: no line between them, so the points themselves
    let apart = propose(
        &v,
        "horizontal",
        &[Pick::Point(ends(10.0)), Pick::Point(ends(80.0))],
    )
    .unwrap();
    assert_eq!(
        (apart.kind, apart.points.clone(), apart.entities.clone()),
        ("horizontal", vec![ends(10.0), ends(80.0)], vec![])
    );
    let upright = propose(
        &v,
        "vertical",
        &[Pick::Point(ends(10.0)), Pick::Point(ends(50.0))],
    )
    .unwrap();
    assert_eq!(
        (upright.kind, upright.points, upright.entities),
        ("vertical", vec![ends(10.0), ends(50.0)], vec![])
    );
    // still refused: one point, three points, a point and a line
    for sel in [
        vec![Pick::Point(ends(10.0))],
        vec![
            Pick::Point(ends(10.0)),
            Pick::Point(ends(30.0)),
            Pick::Point(ends(80.0)),
        ],
        vec![Pick::Point(ends(80.0)), Pick::Entity(line.id)],
    ] {
        assert!(propose(&v, "horizontal", &sel).is_err(), "{sel:?}");
        assert!(propose(&v, "vertical", &sel).is_err(), "{sel:?}");
    }
    // and what is proposed holds: the two ends end up level
    let mut args = apart.args(None);
    args["sketch"] = json!(id);
    assert_eq!(h.call_as("t", "sketch.constrain", args)["ok"], json!(true));
    let v = view(&h, id);
    let y = |pid: u64| v.points.iter().find(|p| p.id == pid).unwrap().at[1];
    let (a, b) = (apart.points[0], apart.points[1]);
    assert!((y(a) - y(b)).abs() < 1e-6, "{} and {}", y(a), y(b));
    assert!(v.constraints.iter().any(|c| c.kind == "horizontal"
        && c.entities.is_empty()
        && c.points.len() == 2
        && c.points.contains(&a)
        && c.points.contains(&b)));
}
