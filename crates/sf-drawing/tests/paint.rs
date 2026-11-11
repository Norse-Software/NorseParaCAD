#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F8, step 5): what a painted sheet must contain, from the rules and from
//! drawings small enough to count.

use indexmap::IndexMap;
use serde_json::{Value, json};
use sf_drawing::{
    Context, Drawing, Item, PaintOptions, Pen, Polyline, Projection, SELECTED, SICK, STALE, Scene,
    State, ViewState, paint,
};

fn ctx() -> Context {
    Context {
        file_name: "T.ddat".into(),
        today: "2026-10-10".into(),
    }
}

fn scene_of(model: Value, state: &State, opts: PaintOptions) -> (Drawing, Scene) {
    let doc = Drawing::from_model(model.as_object().unwrap());
    let s = paint(&doc, &doc.sheets[0], state, &ctx(), &IndexMap::new(), &opts);
    (doc, s)
}

fn sheet(extra: Value) -> Value {
    let mut s = json!({"id": 1, "size": "A3", "views": [], "annotations": [], "parts_lists": []});
    s.as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    json!({"next_id": 100, "properties": {"Date": "2026-10-10"}, "sheets": [s]})
}

fn texts(s: &Scene) -> Vec<(String, f64, f64)> {
    s.items
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, at, .. } => Some((text.clone(), at.0, at.1)),
            _ => None,
        })
        .collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn with_lines(lines: Vec<(&str, Vec<(f64, f64)>)>) -> State {
    let mut st = State::new();
    st.insert(
        1,
        ViewState {
            projection: Some(Projection {
                lines: lines
                    .into_iter()
                    .map(|(k, p)| Polyline {
                        points: p,
                        kind: k.to_owned(),
                    })
                    .collect(),
                bounds: (-30.0, -10.0, 30.0, 10.0),
                ..Projection::default()
            }),
            ..ViewState::default()
        },
    );
    st
}

#[test]
fn an_empty_sheet_has_a_frame_zones_and_a_title_block() {
    let (_, s) = scene_of(sheet(json!({})), &State::new(), PaintOptions::default());
    assert_eq!((s.width, s.height), (420.0, 297.0));
    // the frame: 20 from the left (room for a punch), 10 from the others
    match &s.items[0] {
        Item::Rect { a, b, pen, brush } => {
            assert!(
                near(a.0, 20.0) && near(a.1, 287.0) && near(b.0, 410.0) && near(b.1, 10.0),
                "{a:?} {b:?}"
            );
            assert_eq!(
                (pen.width, pen.colour.as_str(), brush.is_none()),
                (0.7, "#101010", true)
            );
        }
        other => panic!("{other:?}"),
    }
    // zones every 105 mm: 3 numbers along the top and the bottom, 2 letters up each side
    let t = texts(&s);
    let zone = |name: &str| t.iter().filter(|x| x.0 == name).count();
    // ("1" is also the sheet number in the title block)
    assert_eq!((zone("1"), zone("2"), zone("3"), zone("4")), (3, 2, 2, 0));
    assert_eq!((zone("A"), zone("B"), zone("C")), (2, 2, 0));
    let a: Vec<_> = t.iter().filter(|x| x.0 == "A").collect();
    assert!(near(a[0].1, 17.0) && near(a[1].1, 413.0), "{a:?}");
    // the title block: its corner is the frame's, its ten lines and what its fields say
    let lines = s
        .items
        .iter()
        .filter(|i| matches!(i, Item::Line { .. }))
        .count();
    assert_eq!(lines, 10);
    assert!(s.items.iter().any(|i| matches!(i, Item::Line { a, b, .. } if near(a.0, 230.0) && near(b.0, 410.0) && near(a.1, 10.0))));
    assert!(t.iter().any(|x| x.0 == "DRAWN"));
    assert!(t.iter().any(|x| x.0 == "2026-10-10"));
}

#[test]
fn the_paper_is_under_everything_when_asked_for() {
    let (_, bare) = scene_of(sheet(json!({})), &State::new(), PaintOptions::default());
    let (_, on) = scene_of(
        sheet(json!({})),
        &State::new(),
        PaintOptions {
            with_paper: true,
            ..PaintOptions::default()
        },
    );
    assert_eq!(on.items.len(), bare.items.len() + 2);
    assert!(matches!(&on.items[0], Item::FillRect { colour, .. } if colour == "#ffffff"));
    assert!(
        matches!(&on.items[1], Item::Rect { a, b, .. } if near(a.1, 297.0) && near(b.0, 420.0))
    );
    assert_eq!(&on.items[2..], &bare.items[..]);
}

#[test]
fn small_sheets_have_fewer_zones_and_none_without_a_border() {
    let (_, a4) = scene_of(
        sheet(json!({"size": "A4", "orientation": "portrait"})),
        &State::new(),
        PaintOptions::default(),
    );
    assert_eq!((a4.width, a4.height), (210.0, 297.0));
    let t = texts(&a4);
    assert_eq!(
        t.iter().filter(|x| x.0 == "1").count(),
        3,
        "two zone numbers and the sheet number"
    );
    assert_eq!(
        t.iter().filter(|x| x.0 == "2").count(),
        0,
        "180 mm across is one zone"
    );
    assert_eq!(t.iter().filter(|x| x.0 == "B").count(), 2);
    // no border: no frame, no zones, and the title block goes 10 mm in from the corner
    let (_, none) = scene_of(
        sheet(json!({"border": ""})),
        &State::new(),
        PaintOptions::default(),
    );
    assert!(!none.items.iter().any(|i| matches!(i, Item::Rect { .. })));
    assert!(!texts(&none).iter().any(|x| x.0 == "A"));
    assert!(
        none.items
            .iter()
            .any(|i| matches!(i, Item::Line { a, .. } if near(a.0, 230.0) && near(a.1, 10.0)))
    );
    // no title block: no lines
    let (_, bare) = scene_of(
        sheet(json!({"title_block": ""})),
        &State::new(),
        PaintOptions::default(),
    );
    assert!(!bare.items.iter().any(|i| matches!(i, Item::Line { .. })));
}

fn view_json() -> Value {
    json!([{"id": 1, "kind": "base", "x": 100.0, "y": 150.0}])
}

#[test]
fn lines_are_drawn_hidden_first_and_dashed_and_where_the_view_stands() {
    let st = with_lines(vec![
        ("visible", vec![(-30.0, -10.0), (30.0, -10.0)]),
        ("hidden", vec![(-20.0, 0.0), (20.0, 0.0)]),
        ("outline", vec![(0.0, -10.0), (0.0, 10.0)]),
        ("smooth", vec![(1.0, 1.0), (2.0, 2.0)]),
    ]);
    let (_, s) = scene_of(
        sheet(json!({"views": view_json()})),
        &st,
        PaintOptions::default(),
    );
    let paths: Vec<(&Vec<(f64, f64)>, &Pen)> = s
        .items
        .iter()
        .filter_map(|i| match i {
            Item::Path { points, pen, .. } => Some((points, pen)),
            _ => None,
        })
        .collect();
    assert_eq!(paths.len(), 4);
    // hidden under smooth under outline under visible
    let widths: Vec<f64> = paths.iter().map(|p| p.1.width).collect();
    assert_eq!(widths, [0.25, 0.18, 0.35, 0.5]);
    assert_eq!(paths[0].1.dash, [4.0, 3.0]);
    assert!(paths[1..].iter().all(|p| p.1.dash.is_empty()));
    // at the view's place on the sheet
    assert_eq!(paths[3].0, &vec![(70.0, 140.0), (130.0, 140.0)]);
}

#[test]
fn a_view_whose_model_changed_is_drawn_in_a_colour_that_says_so() {
    let mut st = with_lines(vec![("visible", vec![(0.0, 0.0), (10.0, 0.0)])]);
    st.get_mut(&1).unwrap().stale = true;
    let (_, s) = scene_of(
        sheet(json!({"views": view_json()})),
        &st,
        PaintOptions::default(),
    );
    assert!(
        s.items
            .iter()
            .any(|i| matches!(i, Item::Path { pen, .. } if pen.colour == STALE))
    );
}

#[test]
fn a_view_that_could_not_be_drawn_is_a_box_on_the_screen_and_nothing_in_a_file() {
    let mut st = State::new();
    st.insert(
        1,
        ViewState {
            error: "cannot find Base.pdat".into(),
            ..ViewState::default()
        },
    );
    let model = sheet(json!({"views": view_json()}));
    let (_, file) = scene_of(model.clone(), &st, PaintOptions::default());
    let (_, screen) = scene_of(
        model,
        &st,
        PaintOptions {
            on_screen: true,
            ..PaintOptions::default()
        },
    );
    assert_eq!(screen.items.len(), file.items.len() + 2);
    let tail = &screen.items[file.items.len()..];
    assert!(
        matches!(&tail[0], Item::Rect { a, b, pen, .. } if near(a.0, 80.0) && near(b.0, 120.0) && pen.colour == SICK && near(a.1 - b.1, 40.0))
    );
    assert!(
        matches!(&tail[1], Item::Text { text, colour, .. } if text == "cannot find Base.pdat" && colour == SICK)
    );
}

#[test]
fn a_picked_view_gets_a_frame_on_the_screen_only() {
    let st = with_lines(vec![("visible", vec![(-30.0, -10.0), (30.0, 10.0)])]);
    let model = sheet(json!({"views": view_json()}));
    let pick = PaintOptions {
        selection: vec![1],
        ..PaintOptions::default()
    };
    let (_, file) = scene_of(model.clone(), &st, pick.clone());
    let (_, screen) = scene_of(
        model,
        &st,
        PaintOptions {
            on_screen: true,
            ..pick
        },
    );
    assert_eq!(screen.items.len(), file.items.len() + 1);
    // 3 mm clear of the view's box all round, in the colour of what is picked
    assert!(matches!(screen.items.last().unwrap(),
        Item::Rect { a, b, pen, .. } if near(a.0, 67.0) && near(b.0, 133.0) && near(a.1, 163.0) && near(b.1, 137.0) && pen.colour == SELECTED));
}

#[test]
fn a_dimension_has_a_line_witness_lines_two_arrows_and_its_text() {
    let note = json!({"id": 5, "kind": "linear", "view": 1, "points": [[0, 0], [60, 20]], "offset": [0, 8]});
    let (_, s) = scene_of(
        sheet(json!({"views": view_json(), "annotations": [note]})),
        &with_lines(vec![]),
        PaintOptions::default(),
    );
    // spread most along x: the dimension line is 8 above the first point, from x 0 to 60
    let lines: Vec<_> = s
        .items
        .iter()
        .filter(|i| matches!(i, Item::Line { pen, .. } if pen.width == 0.25))
        .collect();
    assert_eq!(
        lines.len(),
        3,
        "the dimension line and a witness line for each point"
    );
    assert!(lines.iter().any(|i| matches!(i, Item::Line { a, b, .. } if near(a.0, 100.0) && near(a.1, 158.0) && near(b.0, 160.0) && near(b.1, 158.0))));
    let heads: Vec<_> = s
        .items
        .iter()
        .filter(|i| matches!(i, Item::Polygon { .. }))
        .collect();
    assert_eq!(heads.len(), 2);
    for h in heads {
        let Item::Polygon { points, brush, .. } = h else {
            unreachable!()
        };
        assert_eq!(brush.as_deref(), Some("#101010"));
        // 3 mm arrow size times 1.4 long
        let tip = points[0];
        let mid = (
            (points[1].0 + points[2].0) / 2.0,
            (points[1].1 + points[2].1) / 2.0,
        );
        assert!(
            near((tip.0 - mid.0).hypot(tip.1 - mid.1), 4.2),
            "{points:?}"
        );
        assert!(near(
            (points[1].0 - points[2].0).hypot(points[1].1 - points[2].1),
            4.2 * 0.64
        ));
    }
    let t = texts(&s);
    let label = t.iter().find(|x| x.0 == "60").expect("the measure");
    assert!(near(label.1, 130.0) && near(label.2, 159.2), "{label:?}");
}

#[test]
fn a_sick_dimension_is_red_and_a_picked_one_is_grey_blue() {
    let notes = json!([{"id": 5, "kind": "linear", "view": 1, "points": [[0, 0], [60, 20]], "sick": true},
                       {"id": 6, "kind": "linear", "view": 1, "points": [[0, 0], [60, 20]]}]);
    let model = sheet(json!({"views": view_json(), "annotations": notes}));
    let colour_of = |s: &Scene, n: usize| -> String {
        let lines: Vec<&Pen> = s
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Line { pen, .. } if pen.width == 0.25 => Some(pen),
                _ => None,
            })
            .collect();
        lines[n * 3].colour.clone()
    };
    let (_, s) = scene_of(
        model,
        &with_lines(vec![]),
        PaintOptions {
            selection: vec![5, 6],
            ..PaintOptions::default()
        },
    );
    assert_eq!(colour_of(&s, 0), SICK, "sick wins over picked");
    assert_eq!(colour_of(&s, 1), SELECTED);
}

#[test]
fn a_diameter_a_radius_and_an_angle_say_what_they_are() {
    let notes = json!([
        {"id": 5, "kind": "diameter", "view": 1, "points": [[0, 0], [0, 6]], "offset": [4, 4]},
        {"id": 6, "kind": "radius", "view": 1, "points": [[0, 0], [5, 0]], "offset": [3, 3]},
        {"id": 7, "kind": "angular", "view": 1, "points": [[10, 0], [0, 0], [0, 10]], "offset": [0, 15]}]);
    let (_, s) = scene_of(
        sheet(json!({"views": view_json(), "annotations": notes})),
        &with_lines(vec![]),
        PaintOptions::default(),
    );
    let t: Vec<String> = texts(&s).into_iter().map(|x| x.0).collect();
    assert!(
        t.contains(&"⌀12".to_owned())
            && t.contains(&"R5".to_owned())
            && t.contains(&"90.0°".to_owned()),
        "{t:?}"
    );
    // the angle is an arc of 25 points on a radius of 15 about its vertex
    let arc = s
        .items
        .iter()
        .find_map(|i| match i {
            Item::Path { points, .. } if points.len() == 25 => Some(points),
            _ => None,
        })
        .unwrap();
    assert!(
        arc.iter()
            .all(|p| near((p.0 - 100.0).hypot(p.1 - 150.0), 15.0))
    );
}

#[test]
fn a_balloon_is_a_bubble_wide_enough_for_its_number_with_a_leader() {
    let notes = json!([{"id": 5, "kind": "balloon", "view": 1, "points": [[0, 0]], "offset": [30, 0], "item": 123},
                       {"id": 6, "kind": "balloon", "view": 1, "points": [[0, 0]], "offset": [0, 20], "item": 4, "shape": "hex"},
                       {"id": 7, "kind": "balloon", "view": 1, "points": [[0, 0]], "offset": [0, 40], "shape": "square"}]);
    let (_, s) = scene_of(
        sheet(json!({"views": view_json(), "annotations": notes})),
        &with_lines(vec![]),
        PaintOptions::default(),
    );
    // three digits: 2 + 1.5 * 3 = 6.5 across; the leader stops at the bubble
    let round = s
        .items
        .iter()
        .find_map(|i| match i {
            Item::Ellipse {
                centre, rx, brush, ..
            } => Some((centre, rx, brush)),
            _ => None,
        })
        .unwrap();
    assert!(near(*round.1, 6.5) && near(round.0.0, 130.0) && round.2.as_deref() == Some("#ffffff"));
    let leader = s
        .items
        .iter()
        .find_map(|i| match i {
            Item::Line { a, b, .. } if near(a.0, 100.0) && near(a.1, 150.0) && near(b.1, 150.0) => {
                Some(b)
            }
            _ => None,
        })
        .unwrap();
    assert!(near(leader.0, 130.0 - 6.5), "{leader:?}");
    // a hexagon has six corners; a square is a rectangle; no number at all is a question mark
    let hex = s
        .items
        .iter()
        .find_map(|i| match i {
            Item::Polygon { points, .. } if points.len() == 6 => Some(points),
            _ => None,
        })
        .unwrap();
    // one digit is narrower than the smallest bubble, 3.6
    assert!(
        hex.iter()
            .all(|p| near((p.0 - 100.0).hypot(p.1 - 170.0), 3.6)),
        "{hex:?}"
    );
    let t = texts(&s);
    assert!(
        t.iter().any(|x| x.0 == "123")
            && t.iter().any(|x| x.0 == "4")
            && t.iter().any(|x| x.0 == "?")
    );
    assert!(
        s.items
            .iter()
            .any(|i| matches!(i, Item::Rect { brush: Some(b), .. } if b == "#ffffff"))
    );
}

#[test]
fn a_parts_list_reads_downwards_from_a_heading_and_grows_upwards_from_its_corner() {
    let rows = json!([{"item": 1, "quantity": 2, "part_number": "P-1", "description": "Plate", "material": "Steel"},
                      {"item": 2, "quantity": 1, "part_number": "P-2", "description": "x".repeat(80)}]);
    let list = json!({"id": 5, "x": 400, "y": 20, "rows": rows});
    let (doc, s) = scene_of(
        sheet(json!({"parts_lists": [list]})),
        &State::new(),
        PaintOptions::default(),
    );
    let t = texts(&s);
    let y = |name: &str| {
        t.iter()
            .find(|x| x.0 == name && near(x.1, 245.0))
            .unwrap()
            .2
    };
    assert!(
        y("ITEM") > y("1") && y("1") > y("2"),
        "the heading, then the first row, then the second"
    );
    // a heading and two rows of 8; an outline round them, a line between each, one between columns
    let table = &doc.sheets[0].parts_lists[0];
    assert_eq!(table.height(), 24.0);
    let grid = s
        .items
        .iter()
        .filter(|i| matches!(i, Item::Line { pen, .. } if pen.width == 0.25))
        .count();
    assert_eq!(grid, 2 + 4);
    // numbers are centred in their column, words start 1.6 in; long words are cut short with …
    let one = t
        .iter()
        .find(|x| x.0 == "1" && near(x.2, 20.0 + 8.0 + 2.5 + 0.45))
        .unwrap();
    assert!(near(one.1, 239.0 + 6.0));
    let p1 = t.iter().find(|x| x.0 == "P-1").unwrap();
    assert!(near(p1.1, 239.0 + 24.0 + 1.6));
    let cut = t
        .iter()
        .find(|x| x.0.ends_with('…'))
        .expect("a long description is cut");
    assert!(cut.0.chars().count() < 80);
    // 60 wide less 3, at 3 mm lettering 0.58 per mm: 32 characters, the last one the dots
    assert_eq!(cut.0.chars().count(), 32);
}

#[test]
fn a_section_has_its_cut_line_with_arrows_and_letters_and_a_label() {
    let st = with_lines(vec![("visible", vec![(-30.0, -10.0), (30.0, -10.0)])]);
    let views = json!([{"id": 1, "kind": "base", "x": 100.0, "y": 150.0},
                       {"id": 2, "kind": "section", "parent": 1, "cut": [0.0, -20.0, 0.0, 20.0], "letter": "A", "x": 250.0, "y": 150.0}]);
    let mut st2 = st.clone();
    st2.insert(2, st[&1].clone());
    let (_, s) = scene_of(
        sheet(json!({"views": views})),
        &st2,
        PaintOptions::default(),
    );
    let cut = s
        .items
        .iter()
        .find(|i| matches!(i, Item::Line { pen, .. } if pen.dash == [10.0, 3.0, 2.0, 3.0]))
        .expect("the cut line");
    assert!(
        matches!(cut, Item::Line { a, b, .. } if near(a.0, 100.0) && near(a.1, 130.0) && near(b.1, 170.0))
    );
    let letters: Vec<_> = texts(&s)
        .into_iter()
        .filter(|x| x.0 == "A")
        .filter(|x| near(x.1, 100.0))
        .collect();
    assert_eq!(letters.len(), 2, "one at each end of the cut line");
    assert!(letters.iter().any(|l| near(l.2, 134.0)) && letters.iter().any(|l| near(l.2, 174.0)));
    // the label under the section view
    let label = texts(&s)
        .into_iter()
        .find(|x| x.0 == "SECTION A-A")
        .unwrap();
    assert!(
        near(label.1, 250.0) && near(label.2, 150.0 - 10.0 - 6.0),
        "{label:?}"
    );
}

#[test]
fn hatching_runs_at_45_degrees_inside_the_cut_faces_and_is_one_fill_when_solid() {
    let square: Vec<(f64, f64)> = vec![
        (-10.0, -10.0),
        (10.0, -10.0),
        (10.0, 10.0),
        (-10.0, 10.0),
        (-10.0, -10.0),
    ];
    let mut st = with_lines(vec![
        ("cut", square.clone()),
        ("visible", vec![(-10.0, -10.0), (10.0, -10.0)]),
    ]);
    st.get_mut(&1).unwrap().projection.as_mut().unwrap().hatch = "steel".into();
    let (_, s) = scene_of(
        sheet(json!({"views": view_json()})),
        &st,
        PaintOptions::default(),
    );
    let hatch: Vec<_> = s
        .items
        .iter()
        .filter(|i| matches!(i, Item::Line { pen, .. } if pen.width == 0.18))
        .collect();
    assert!(hatch.len() >= 8, "{}", hatch.len());
    for h in &hatch {
        let Item::Line { a, b, .. } = h else {
            unreachable!()
        };
        assert!(near((b.1 - a.1).abs(), (b.0 - a.0).abs()), "45 degrees");
        assert!((90.0..=110.0).contains(&a.0) && (140.0..=160.0).contains(&a.1));
    }
    // all of it before the edges are drawn over it
    let first_path = s
        .items
        .iter()
        .position(|i| matches!(i, Item::Path { .. }))
        .unwrap();
    let last_hatch = s
        .items
        .iter()
        .rposition(|i| matches!(i, Item::Line { pen, .. } if pen.width == 0.18))
        .unwrap();
    assert!(last_hatch < first_path);
    st.get_mut(&1).unwrap().projection.as_mut().unwrap().hatch = "solid".into();
    let (_, solid) = scene_of(
        sheet(json!({"views": view_json()})),
        &st,
        PaintOptions::default(),
    );
    assert!(
        solid
            .items
            .iter()
            .any(|i| matches!(i, Item::FillPath { loops, odd_even: true, .. } if loops.len() == 1))
    );
    assert!(
        !solid
            .items
            .iter()
            .any(|i| matches!(i, Item::Line { pen, .. } if pen.width == 0.18))
    );
    st.get_mut(&1).unwrap().projection.as_mut().unwrap().hatch = "none".into();
    let (none, _) = scene_of(
        sheet(json!({"views": view_json()})),
        &st,
        PaintOptions::default(),
    );
    let _ = none;
}

#[test]
fn a_detail_has_its_circle_and_a_letter_on_the_parent() {
    let st = with_lines(vec![("visible", vec![(-30.0, -10.0), (30.0, -10.0)])]);
    let views = json!([{"id": 1, "kind": "base", "x": 100.0, "y": 150.0},
                       {"id": 2, "kind": "detail", "parent": 1, "centre": [10.0, 5.0], "radius": 12.0, "letter": "B", "x": 250.0, "y": 150.0}]);
    let mut st2 = st.clone();
    st2.insert(2, st[&1].clone());
    let (_, s) = scene_of(
        sheet(json!({"views": views})),
        &st2,
        PaintOptions::default(),
    );
    let c = s
        .items
        .iter()
        .find_map(|i| match i {
            Item::Ellipse {
                centre, rx, pen, ..
            } => Some((centre, rx, pen)),
            _ => None,
        })
        .unwrap();
    assert!(near(c.0.0, 110.0) && near(c.0.1, 155.0) && near(*c.1, 12.0));
    assert_eq!(c.2.dash, [4.0, 2.0]);
    let letter = texts(&s)
        .into_iter()
        .find(|x| x.0 == "B" && near(x.1, 110.0))
        .unwrap();
    assert!(near(letter.2, 155.0 + 12.0 + 3.0));
}

#[test]
fn a_balloon_inside_its_own_bubble_has_no_leader_and_an_angle_takes_the_short_way_round() {
    // the bubble sits 2 mm from the point it marks, closer than its radius: nothing to draw
    let note = json!([{"id": 5, "kind": "balloon", "view": 1, "points": [[0, 0]], "offset": [2, 0], "item": 4}]);
    let (_, s) = scene_of(
        sheet(json!({"views": view_json(), "annotations": note})),
        &with_lines(vec![]),
        PaintOptions::default(),
    );
    assert!(
        !s.items
            .iter()
            .any(|i| matches!(i, Item::Line { pen, .. } if pen.width == 0.25))
    );
    // 170 degrees to -170: the arc is the 20 degrees across the left, not 340 round the back
    let (a, b) = ((170.0_f64).to_radians(), (-170.0_f64).to_radians());
    let ang = json!([{"id": 6, "kind": "angular", "view": 1, "offset": [0, 10],
                      "points": [[10.0 * a.cos(), 10.0 * a.sin()], [0, 0], [10.0 * b.cos(), 10.0 * b.sin()]]}]);
    let (_, s) = scene_of(
        sheet(json!({"views": view_json(), "annotations": ang})),
        &with_lines(vec![]),
        PaintOptions::default(),
    );
    let arc = s
        .items
        .iter()
        .find_map(|i| match i {
            Item::Path { points, .. } => Some(points),
            _ => None,
        })
        .unwrap();
    assert!(
        arc.iter().all(|p| p.0 < 100.0 - 9.0),
        "the arc stays on the left: {arc:?}"
    );
    // and the same the other way round
    let ang = json!([{"id": 6, "kind": "angular", "view": 1, "offset": [0, 10],
                      "points": [[10.0 * b.cos(), 10.0 * b.sin()], [0, 0], [10.0 * a.cos(), 10.0 * a.sin()]]}]);
    let (_, s) = scene_of(
        sheet(json!({"views": view_json(), "annotations": ang})),
        &with_lines(vec![]),
        PaintOptions::default(),
    );
    let arc = s
        .items
        .iter()
        .find_map(|i| match i {
            Item::Path { points, .. } => Some(points),
            _ => None,
        })
        .unwrap();
    assert!(
        arc.iter().all(|p| p.0 < 100.0 - 9.0),
        "the arc stays on the left: {arc:?}"
    );
}
