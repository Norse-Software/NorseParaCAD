#![allow(clippy::unwrap_used, clippy::expect_used)]
//! P2 "drawing and history" with real pointer events: a dimension started on an edge gives what
//! two clicks on its corners give; symbols on a sheet are carried with the mouse and kept on the
//! sheet; a feature is dragged up or down the model tree, and a drag that would break a later
//! feature is refused with a problem that says why; a loft's end conditions are set in its
//! window. What is checked is what the session holds afterwards.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::{Value, json};
use sf_core::model::DocKind;
use sf_gui::app::App;
use sf_gui::docs::{Doc, Kind};
use sf_gui::live::Live;
use sf_gui::shell::Shell;
use sf_mcp::gate::WriteLevel;

static N: AtomicUsize = AtomicUsize::new(0);

fn harness(tag: &str) -> Harness<'static, App> {
    let n = N.fetch_add(1, Ordering::SeqCst);
    let project = std::env::temp_dir().join(format!("sf-p2dh-{tag}-{}-{n}", std::process::id()));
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
        .with_size(egui::vec2(1400.0, 900.0))
        .with_step_dt(0.05)
        .build_ui_state(|ui, app: &mut App| app.draw(ui), App::new(shell));
    h.run_steps(3);
    settle(&mut h, "the part", |a| a.shell.docs[0].id.is_some());
    h
}

fn settle(h: &mut Harness<'static, App>, what: &str, ok: impl Fn(&App) -> bool) {
    let t = Instant::now();
    while !ok(h.state()) {
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for {what}; status {}",
            h.state().shell.status
        );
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
        .call_as("agent", name, args);
    assert_eq!(r["ok"], json!(true), "{name}: {r}");
    r["result"].clone()
}

/// Press at `from`, carry the pointer to `to` in a few steps, let go.
fn drag(
    h: &mut Harness<'static, App>,
    from: egui::Pos2,
    to: egui::Pos2,
    before_drop: impl Fn(&Harness<'static, App>),
) {
    h.hover_at(from);
    h.step();
    h.drag_at(from);
    h.step();
    for k in 1..=4 {
        let t = k as f32 / 4.0;
        h.hover_at(from + (to - from) * t);
        h.step();
    }
    before_drop(h);
    h.drop_at(to);
    h.run_steps(3);
}

// ------------------------------------------------------------------ the drawing

/// A block 40 x 30 x 20 saved as a part, and a drawing of it in front.
fn drawing() -> Harness<'static, App> {
    let mut h = harness("drawing");
    let d = call(&h, "part.new", json!({}))["doc"].clone();
    call(
        &h,
        "feature.add_primitive",
        json!({"doc": d, "kind": "box", "a": 40, "b": 30, "c": 20}),
    );
    call(
        &h,
        "document.save",
        json!({"doc": d, "path": "block.sforge", "overwrite": true}),
    );
    call(&h, "document.close", json!({"doc": d, "discard": true}));
    call(&h, "drawing.new", json!({"title": "Block"}));
    settle(&mut h, "the drawing", |a| {
        a.shell
            .docs
            .iter()
            .any(|d| d.session_kind == Some(DocKind::Drawing) && d.drawing.is_some())
    });
    let at = h
        .state()
        .shell
        .docs
        .iter()
        .position(|d| d.session_kind == Some(DocKind::Drawing))
        .unwrap();
    h.state_mut().shell.show_document(at);
    h.run_steps(3);
    h
}

fn info(h: &Harness<'static, App>) -> sf_bridge::DrawingInfo {
    let a = h.state().shell.active;
    h.state().shell.docs[a].drawing.clone().expect("a drawing")
}

fn wait_views(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the views", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| {
                i.sheet()
                    .is_some_and(|s| s.views.len() == n && s.views.iter().all(|v| v.size.is_some()))
            })
    });
    h.run_steps(3);
}

fn wait_notes(h: &mut Harness<'static, App>, n: usize) {
    settle(h, "the notes", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.sheet().is_some_and(|s| s.notes.len() == n))
    });
    h.run_steps(3);
}

/// Where a place on the sheet (millimetres, y up) is on the screen.
fn on_sheet(h: &Harness<'static, App>, p: [f64; 2]) -> egui::Pos2 {
    let rect = h.get_by_label("Drawing sheet").rect();
    let cam = h.state().shell.sheet_cam[&h.state().shell.active];
    let (x, y) = cam.to_screen(p, (f64::from(rect.width()), f64::from(rect.height())));
    egui::pos2(rect.min.x + x as f32, rect.min.y + y as f32)
}

fn click_sheet(h: &mut Harness<'static, App>, p: [f64; 2]) {
    let at = on_sheet(h, p);
    h.hover_at(at);
    h.step();
    h.drag_at(at);
    h.drop_at(at);
    h.run_steps(3);
}

fn tool(h: &mut Harness<'static, App>, name: &str) {
    h.state_mut().shell.ribbon_tab = 3;
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, name)
        .click();
    h.run_steps(3);
}

/// The corners of a view's box: bottom left, bottom right, top right, top left.
fn corners(v: &sf_bridge::ViewInfo) -> [[f64; 2]; 4] {
    let s = v.size.unwrap();
    let (x0, x1, y0, y1) = (
        v.at[0] - s[0] / 2.0,
        v.at[0] + s[0] / 2.0,
        v.at[1] - s[1] / 2.0,
        v.at[1] + s[1] / 2.0,
    );
    [[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
}

/// The annotations of the sheet as the session holds them (points as stored).
fn annotations(h: &Harness<'static, App>) -> Vec<Value> {
    call(h, "drawing.info", json!({}))["sheets"][0]["annotations"]
        .as_array()
        .unwrap()
        .clone()
}

/// The same dimension: kind, value, anchoring and the stored points.
fn same(a: &Value, b: &Value) {
    for k in ["kind", "caption", "anchored", "view"] {
        assert_eq!(a[k], b[k], "{k}: {a} / {b}");
    }
    let pts = |v: &Value| -> Vec<[f64; 2]> {
        v["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| [p[0].as_f64().unwrap(), p[1].as_f64().unwrap()])
            .collect()
    };
    let (mut pa, mut pb) = (pts(a), pts(b));
    pa.sort_by(|x, y| x.partial_cmp(y).unwrap());
    pb.sort_by(|x, y| x.partial_cmp(y).unwrap());
    for (x, y) in pa.iter().zip(&pb) {
        assert!(
            (x[0] - y[0]).abs() < 1e-6 && (x[1] - y[1]).abs() < 1e-6,
            "{pa:?} / {pb:?}"
        );
    }
}

#[test]
fn a_height_started_on_the_edge_with_the_dimension_tool_is_the_one_its_two_corners_give() {
    let mut h = drawing();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "front"}),
    );
    wait_views(&mut h, 1);
    let v = info(&h).sheet().unwrap().views[0].clone();
    let c = corners(&v);
    // the height of the front view, by its two corners on the right
    tool(&mut h, "Dimension");
    // run 6: where the pointer is on the sheet is said at the bottom left of the canvas on a
    // plate, not beside the pointer over the value of a dimension just placed
    let mid = on_sheet(&h, [(c[0][0] + c[1][0]) / 2.0, c[2][1] + 4.0]);
    h.hover_at(mid);
    h.run_steps(2);
    let plate = h
        .state()
        .shell
        .sheet_pointer_plate
        .expect("the pointer's place is shown");
    assert!(
        !plate.expand(16.0).contains(mid),
        "{plate:?} by the pointer {mid:?}"
    );
    assert!(
        plate.bottom() > mid.y && plate.right() < mid.x,
        "{plate:?} {mid:?}"
    );
    click_sheet(&mut h, c[1]);
    click_sheet(&mut h, c[2]);
    wait_notes(&mut h, 1);
    // and the same height started on the right edge itself, half way up
    click_sheet(&mut h, [c[1][0], (c[1][1] + c[2][1]) / 2.0]);
    wait_notes(&mut h, 2);
    let a = annotations(&h);
    assert_eq!(a[1]["caption"], json!("20"), "{}", a[1]);
    same(&a[0], &a[1]);
    // the tool stays on for the next, and no point was left waiting
    assert_eq!(h.state().shell.sheet_tool.as_deref(), Some("Dimension"));
    assert!(h.state().shell.sheet_clicks.is_empty());
    // the width along the bottom edge, the same way
    click_sheet(&mut h, [(c[0][0] + c[1][0]) / 2.0, c[0][1]]);
    wait_notes(&mut h, 3);
    let a = annotations(&h);
    assert_eq!(a[2]["caption"], json!("40"));
    assert_eq!(a[2]["anchored"], json!(true));
    // a click near a corner is still the corner (the two-click dimension starts)
    click_sheet(&mut h, [c[3][0] + 0.5, c[3][1] - 0.5]);
    assert_eq!(h.state().shell.sheet_clicks.len(), 1);
    click_sheet(&mut h, c[2]);
    wait_notes(&mut h, 4);
    assert_eq!(annotations(&h)[3]["caption"], json!("40"));
    // with the tool off, picking the edge first and pressing Dimension gives it as well
    tool(&mut h, "Dimension");
    assert!(h.state().shell.sheet_tool.is_none());
    click_sheet(&mut h, [c[0][0], (c[0][1] + c[3][1]) / 2.0]);
    h.get_by_label("Picked edge, 20 mm");
    tool(&mut h, "Dimension");
    wait_notes(&mut h, 5);
    let a = annotations(&h);
    assert_eq!(a[4]["caption"], json!("20"));
    assert_eq!(a[4]["anchored"], json!(true));
}

fn mark(h: &Harness<'static, App>, id: i64) -> sf_bridge::Mark {
    info(h)
        .marks
        .iter()
        .find(|m| m.id == id)
        .cloned()
        .unwrap_or_else(|| panic!("no mark {id}: {:?}", info(h).marks))
}

fn centre(b: [f64; 4]) -> [f64; 2] {
    [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0]
}

fn wait_moved(h: &mut Harness<'static, App>, id: i64, from: [f64; 4]) {
    settle(h, "the symbol moved", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| {
                i.marks.iter().any(|m| {
                    m.id == id
                        && m.bounds
                            .iter()
                            .zip(&from)
                            .any(|(a, b)| (a - b).abs() > 1e-3)
                })
            })
    });
    h.run_steps(3);
}

#[test]
fn a_datum_and_a_tolerance_frame_are_carried_with_the_mouse_and_kept_on_the_sheet() {
    let mut h = drawing();
    call(
        &h,
        "drawing.add_view",
        json!({"kind": "base", "file": "block.sforge", "orientation": "front", "scale": 1}),
    );
    wait_views(&mut h, 1);
    let v = info(&h).sheet().unwrap().views[0].clone();
    let datum = call(
        &h,
        "drawing.add_datum",
        json!({"view": v.id, "at": [-20.0, 0.0], "letter": "A"}),
    )["annotation"]
        .as_i64()
        .unwrap();
    let frame = call(
        &h,
        "drawing.add_gdt_frame",
        json!({"view": v.id, "at": [0.0, 10.0], "symbol": "parallelism", "zone": 0.05,
               "datums": ["A"]}),
    )["annotation"]
        .as_i64()
        .unwrap();
    settle(&mut h, "the marks", |a| {
        a.shell.docs[a.shell.active]
            .drawing
            .as_ref()
            .is_some_and(|i| i.marks.len() == 2)
    });
    h.run_steps(3);
    // run 6: the datum's mark is its box (what moves), not the box with its line and triangle,
    // so the outline carried is as high as the box
    let b = mark(&h, datum).bounds;
    assert!(
        ((b[3] - b[1]) - (b[2] - b[0])).abs() < 0.05,
        "a square box: {b:?}"
    );
    // the frame: 30 right and 15 up; the box lands there, the place it marks stays
    let before = mark(&h, frame);
    let from = centre(before.bounds);
    let to = [from[0] + 30.0, from[1] + 15.0];
    let (a, b) = (on_sheet(&h, from), on_sheet(&h, to));
    drag(&mut h, a, b, |h| {
        assert!(
            sf_gui::drawingdrag::carried(&h.ctx).is_some(),
            "being carried"
        );
    });
    wait_moved(&mut h, frame, before.bounds);
    let after = mark(&h, frame);
    let moved = [
        after.bounds[0] - before.bounds[0],
        after.bounds[1] - before.bounds[1],
    ];
    assert!(
        (moved[0] - 30.0).abs() < 0.6 && (moved[1] - 15.0).abs() < 0.6,
        "{moved:?}"
    );
    assert_eq!(after.at, before.at, "still marks the same place");
    // the view did not move and the sheet was not panned by the drag
    assert_eq!(info(&h).sheet().unwrap().views[0].at, v.at);
    // the datum, carried far past the left edge of the sheet: it stops at the edge
    let before = mark(&h, datum);
    let from = centre(before.bounds);
    let (a, b) = (on_sheet(&h, from), on_sheet(&h, [-80.0, from[1]]));
    drag(&mut h, a, b, |_| {});
    wait_moved(&mut h, datum, before.bounds);
    let after = mark(&h, datum);
    assert!(
        after.bounds[0] >= -0.6,
        "kept on the sheet: {:?}",
        after.bounds
    );
    assert!(
        after.bounds[0] < 1.0,
        "taken to the edge: {:?}",
        after.bounds
    );
    // and the sheet's other side, up past the top
    let before = after;
    let from = centre(before.bounds);
    let top = info(&h).height;
    let (a, b) = (on_sheet(&h, from), on_sheet(&h, [from[0], top + 100.0]));
    drag(&mut h, a, b, |_| {});
    wait_moved(&mut h, datum, before.bounds);
    let after = mark(&h, datum);
    assert!(after.bounds[3] <= top + 0.6, "{:?} on {top}", after.bounds);
}

// ------------------------------------------------------------------ the tree

fn order(h: &Harness<'static, App>) -> Vec<String> {
    call(h, "document.info", json!({}))["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["name"].as_str().unwrap().to_owned())
        .collect()
}

/// Work Plane (z = 5), a sketch on it with a 20 x 10 rectangle, Extrude 4, a separate box, and a
/// fillet of 1 on the extrude's top front edge (which only the build ties to the extrude).
fn part_for_the_tree(h: &mut Harness<'static, App>) -> Vec<String> {
    let wp = call(
        h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 5}),
    )["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let sk = call(h, "sketch.new", json!({"plane": wp}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        h,
        "sketch.add_rectangle",
        json!({"sketch": sk, "corner1": [0, 0], "corner2": [20, 10]}),
    );
    call(
        h,
        "feature.add_extrude",
        json!({"sketch_id": sk, "distance": 4}),
    );
    call(
        h,
        "feature.add_primitive",
        json!({"kind": "box", "a": 3, "b": 3, "c": 3, "origin": [50, 0, 0], "operation": "new"}),
    );
    call(
        h,
        "feature.add_fillet",
        json!({"edges": [{"near": [10, 0, 9]}], "radius": 1}),
    );
    settle(h, "five features", |a| a.shell.docs[0].features.len() == 5);
    h.run_steps(3);
    order(h)
}

/// The tree's row of a feature (the ribbon has buttons of the same names, higher up).
fn row_rect(h: &Harness<'static, App>, label: &str) -> egui::Rect {
    h.get_all_by_label(label)
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap_or_else(|| panic!("no row {label} in the tree"))
        .rect()
}

fn wait_order(h: &mut Harness<'static, App>, want: &[String]) {
    let t = Instant::now();
    loop {
        let now = order(h);
        if now == want {
            let names: Vec<String> = h.state().shell.docs[0]
                .features
                .iter()
                .map(|f| f.name.clone())
                .collect();
            if names == want {
                h.run_steps(3);
                return;
            }
        }
        assert!(
            t.elapsed() < Duration::from_secs(30),
            "waited for the order {want:?}: {now:?}; status {}",
            h.state().shell.status
        );
        h.run_steps(2);
    }
}

#[test]
fn a_feature_dragged_in_the_tree_is_built_in_its_new_place_and_a_drag_that_breaks_one_is_refused() {
    let mut h = harness("tree");
    let names = part_for_the_tree(&mut h);
    assert_eq!(names.len(), 5, "{names:?}");
    let volume = |h: &Harness<'static, App>| {
        call(h, "part.measure", json!({}))["total_volume"]
            .as_f64()
            .unwrap()
    };
    let full = volume(&h);
    // the box (fourth) onto the upper half of the first row: it is built first
    let (from, onto) = (row_rect(&h, &names[3]), row_rect(&h, &names[0]));
    drag(
        &mut h,
        from.center(),
        egui::pos2(onto.center().x, onto.top() + 2.0),
        |h| {
            let said = format!("Drop {} at place 1", names[3]);
            assert!(
                h.query_by_label(&said).is_some(),
                "the drop place is said while carried"
            );
        },
    );
    let want = vec![
        names[3].clone(),
        names[0].clone(),
        names[1].clone(),
        names[2].clone(),
        names[4].clone(),
    ];
    wait_order(&mut h, &want);
    assert!((volume(&h) - full).abs() < 1e-6, "the same part, rebuilt");
    // the extrude below the fillet of its edge: refused, the order stays, and the problem says
    // which feature it would break
    let (from, onto) = (row_rect(&h, &names[2]), row_rect(&h, &names[4]));
    drag(
        &mut h,
        from.center(),
        egui::pos2(onto.center().x, onto.bottom() - 2.0),
        |_| {},
    );
    settle(&mut h, "the refusal", |a| {
        a.shell.status.contains("Moving") && a.shell.status.contains("stops")
    });
    let status = h.state().shell.status.clone();
    assert!(status.contains(&names[4]), "{status}");
    settle(&mut h, "the problem", |a| {
        a.shell
            .msgs
            .problems()
            .iter()
            .any(|p| p.key().code == sf_gui::treedrag::REORDER_REFUSED)
    });
    let p = h
        .state()
        .shell
        .msgs
        .problems()
        .into_iter()
        .find(|p| p.key().code == sf_gui::treedrag::REORDER_REFUSED)
        .unwrap()
        .report
        .clone();
    assert_eq!(p.title, format!("{} was not moved", names[2]));
    assert!(
        p.text.contains(&names[4]) && p.text.contains("stays where it was"),
        "{}",
        p.text
    );
    h.run_steps(5);
    assert_eq!(order(&h), want, "the order is as it was");
    assert!((volume(&h) - full).abs() < 1e-6);
    // the Move menu refuses the same way: the extrude above its sketch
    row_rect(&h, &names[2]);
    h.get_all_by_label(&names[2])
        .find(|n| n.rect().left() < 300.0 && n.rect().top() > 200.0)
        .unwrap()
        .click_secondary();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::Button, "Move up")
        .click();
    settle(&mut h, "the second refusal", |a| {
        a.shell.status.contains("cannot go above")
    });
    assert_eq!(order(&h), want);
    // a move that is made clears the refusals: the box back down to second
    let (from, onto) = (row_rect(&h, &names[3]), row_rect(&h, &names[0]));
    drag(
        &mut h,
        from.center(),
        egui::pos2(onto.center().x, onto.bottom() - 2.0),
        |_| {},
    );
    let want = vec![
        names[0].clone(),
        names[3].clone(),
        names[1].clone(),
        names[2].clone(),
        names[4].clone(),
    ];
    wait_order(&mut h, &want);
    settle(&mut h, "the problem gone", |a| {
        !a.shell
            .msgs
            .problems()
            .iter()
            .any(|p| p.key().code == sf_gui::treedrag::REORDER_REFUSED)
    });
    // a plain click on a row still picks it (the drag sense did not take the click)
    let r = row_rect(&h, &names[1]);
    h.hover_at(r.center());
    h.step();
    h.drag_at(r.center());
    h.drop_at(r.center());
    h.run_steps(3);
    let id = h.state().shell.docs[0].features[2].id;
    assert_eq!(h.state().shell.docs[0].selected_feature, Some(id));
    assert_eq!(order(&h), want);
}

// ------------------------------------------------------------------ the loft window

fn choose(h: &mut Harness<'static, App>, list: &str, entry: &str) {
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .scroll_to_me();
    h.run_steps(3);
    h.get_by_role_and_label(egui::accesskit::Role::ComboBox, list)
        .click();
    h.run_steps(3);
    h.get_all_by_label(entry)
        .last()
        .unwrap_or_else(|| panic!("{entry} in {list}"))
        .click();
    h.run_steps(3);
}

#[test]
fn a_loft_made_in_its_window_leaves_and_reaches_the_sketches_square_to_them() {
    let mut h = harness("loft");
    let a = call(&h, "sketch.new", json!({"plane": "XY"}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": a, "corner1": [0, 0], "corner2": [20, 20]}),
    );
    let wp = call(
        &h,
        "feature.add_workplane",
        json!({"base": "XY", "offset": 30}),
    )["name"]
        .as_str()
        .unwrap()
        .to_owned();
    let b = call(&h, "sketch.new", json!({"plane": wp}))["sketch"]
        .as_i64()
        .unwrap();
    call(
        &h,
        "sketch.add_rectangle",
        json!({"sketch": b, "corner1": [15, 0], "corner2": [35, 20]}),
    );
    settle(&mut h, "the sketches", |a| {
        a.shell.docs[0].features.len() == 3
    });
    h.run_steps(3);
    let tab = sf_gui::ribbon::tabs_for(false)
        .iter()
        .position(|t| *t == "3D Model")
        .unwrap();
    h.state_mut().shell.ribbon_tab = tab;
    h.run_steps(3);
    h.get_all_by_role_and_label(egui::accesskit::Role::Button, "Loft")
        .min_by(|a, b| a.rect().min.y.total_cmp(&b.rect().min.y))
        .expect("the Loft button")
        .click();
    h.run_steps(3);
    assert!(
        h.state().shell.dialog.is_some(),
        "{}",
        h.state().shell.status
    );
    // the direction is asked for only when the end runs along one
    let asked =
        |h: &Harness<'static, App>| h.query_all_by_label("Start direction").next().is_some();
    assert!(!asked(&h));
    choose(&mut h, "Start", "Along a direction");
    assert!(asked(&h));
    choose(&mut h, "Start", "Square to the sketch");
    choose(&mut h, "End", "Square to the sketch");
    settle(&mut h, "the preview", |a| {
        a.shell
            .dialog
            .as_ref()
            .is_some_and(|d| !d.inflight && d.asked.is_some())
    });
    h.run_steps(2);
    {
        let d = h.state().shell.dialog.as_ref().unwrap();
        assert!(
            d.error.is_none() && d.missing.is_none(),
            "{:?} {:?}",
            d.error,
            d.missing
        );
    }
    h.get_by_role_and_label(egui::accesskit::Role::Button, "OK")
        .click();
    h.run_steps(3);
    settle(&mut h, "the loft", |a| a.shell.docs[0].features.len() == 4);
    h.run_steps(3);
    let loft = h.state().shell.docs[0].features[3].id;
    let stored = call(&h, "feature.get", json!({"feature": loft}))["feature"].clone();
    assert_eq!(stored["start"], json!("normal"), "{stored}");
    assert_eq!(stored["end"], json!("normal"), "{stored}");
    // every level is the same square moved: 20 x 20 x 30
    let v = call(&h, "part.measure", json!({}))["total_volume"]
        .as_f64()
        .unwrap();
    assert!((v - 12000.0).abs() < 60.0, "{v}");
}
