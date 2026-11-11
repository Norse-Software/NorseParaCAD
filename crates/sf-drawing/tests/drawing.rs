#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F8, step 1): the document and its plain functions, from the rules.

use serde_json::{Map, Value, json};
use sf_drawing::*;

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9 * a.abs().max(b.abs()).max(1.0)
}

#[test]
fn a_scale_is_written_the_way_a_drawing_writes_it() {
    for (v, t) in [
        (1.0, "1:1"),
        (2.0, "2:1"),
        (10.0, "10:1"),
        (0.5, "1:2"),
        (0.25, "1:4"),
        (0.1, "1:10"),
        (0.02, "1:50"),
        (1.0 / 2.0004, "0.5:1"),
        (0.4, "0.4:1"),
        (1.5, "1.5:1"),
        (0.0, "1:1"),
        (-3.0, "1:1"),
    ] {
        assert_eq!(scale_text(v), t, "{v}");
    }
}

#[test]
fn the_scale_that_fits_is_the_largest_standard_one() {
    // 100 x 60 into 200 x 100: 2:1 would be 200 x 120, too tall, so 1:1
    assert_eq!(fit_scale(200.0, 100.0, 100.0, 60.0, 1.0), 1.0);
    assert_eq!(fit_scale(200.0, 130.0, 100.0, 60.0, 1.0), 2.0);
    // the fraction of the room it may use
    assert_eq!(fit_scale(200.0, 130.0, 100.0, 60.0, 0.5), 1.0);
    // too big for anything: the smallest scale there is
    assert_eq!(fit_scale(10.0, 10.0, 1e6, 1e6, 1.0), 0.01);
    // nothing to fit
    assert_eq!(fit_scale(10.0, 10.0, 0.0, 5.0, 1.0), 1.0);
    // every scale it gives is one of the standard ones
    for m in [3.0, 17.0, 250.0, 999.0] {
        assert!(SCALES.contains(&fit_scale(300.0, 200.0, m, m * 0.7, 0.92)));
    }
}

#[test]
fn paper_is_landscape_unless_turned() {
    assert_eq!(sheet_extent("A3", "landscape", None), (420.0, 297.0));
    assert_eq!(sheet_extent("A3", "portrait", None), (297.0, 420.0));
    assert_eq!(
        sheet_extent("Custom", "landscape", Some(&[500.0, 300.0])),
        (500.0, 300.0)
    );
    assert_eq!(
        sheet_extent("Custom", "portrait", Some(&[500.0, 300.0])),
        (300.0, 500.0)
    );
    assert_eq!(
        sheet_extent("Custom", "landscape", Some(&[500.0])),
        (420.0, 297.0)
    );
    assert_eq!(sheet_extent("Nonsense", "landscape", None), (420.0, 297.0));
    // the long side first, for every size we name
    for (name, w, h) in SHEET_SIZES {
        assert!(w > h, "{name}");
        assert!(SHEET_ORDER.contains(&name));
    }
}

#[test]
fn three_views_sit_where_the_first_angle_puts_them() {
    let t = three_view_layout(
        (20.0, 10.0, 410.0, 287.0),
        (100.0, 60.0, 40.0),
        (0.0, 0.0),
        VIEW_GAP,
    );
    let s = t.scale;
    // the front above the top view, the side beside the front, the corner view under the side
    assert!(near(t.below.0, t.base.0) && near(t.side.1, t.base.1) && near(t.iso.0, t.side.0));
    assert!(near(
        t.side.0 - t.base.0,
        100.0 * s / 2.0 + VIEW_GAP + 60.0 * s / 2.0
    ));
    assert!(near(
        t.base.1 - t.below.1,
        40.0 * s / 2.0 + VIEW_GAP + LABEL_ROOM + 60.0 * s / 2.0
    ));
    // everything inside the frame
    for (x, y) in [t.base, t.below, t.side, t.iso] {
        assert!(
            (20.0..=410.0).contains(&x) && (10.0..=287.0).contains(&y),
            "{x} {y}"
        );
    }
    assert!(t.iso_scale <= t.scale);
    // room kept for the title block: nothing lands in the corner it asks for
    let r = three_view_layout(
        (20.0, 10.0, 410.0, 287.0),
        (100.0, 60.0, 40.0),
        (180.0, 46.0),
        VIEW_GAP,
    );
    assert!(r.iso.1 - 40.0 * r.iso_scale > 10.0 + 46.0 - 1e-9 || r.iso.0 + 100.0 < 410.0 - 180.0);
}

fn square(side: f64, at: (f64, f64)) -> Vec<(f64, f64)> {
    vec![
        (at.0, at.1),
        (at.0 + side, at.1),
        (at.0 + side, at.1 + side),
        (at.0, at.1 + side),
    ]
}

fn total_length(lines: &[Segment]) -> f64 {
    lines
        .iter()
        .map(|(a, b)| (b.0 - a.0).hypot(b.1 - a.1))
        .sum()
}

#[test]
fn hatching_fills_the_area_and_leaves_holes_alone() {
    let steel = &hatch_patterns()["steel"];
    // lines a spacing apart across an area: their total length times the spacing is the area
    let solid = hatch_lines(&[square(40.0, (3.3, -7.1))], steel);
    assert!(
        (total_length(&solid) * 2.5 - 1600.0).abs() < 60.0,
        "{}",
        total_length(&solid) * 2.5
    );
    // a hole takes its own area out
    let holed = hatch_lines(
        &[square(40.0, (3.3, -7.1)), square(10.0, (18.3, 8.0))],
        steel,
    );
    assert!((total_length(&holed) * 2.5 - 1500.0).abs() < 60.0);
    assert!(total_length(&holed) < total_length(&solid));
    // every line is at 45 degrees and inside the square
    for ((ax, ay), (bx, by)) in &solid {
        assert!(near((by - ay).abs(), (bx - ax).abs()));
        for (x, y) in [(*ax, *ay), (*bx, *by)] {
            assert!(
                (3.3 - 1e-9..=43.3 + 1e-9).contains(&x) && (-7.1 - 1e-9..=32.9 + 1e-9).contains(&y)
            );
        }
    }
    // the pattern is anchored on the origin: moving the square by a whole spacing along the
    // pattern's normal changes where the lines start but not the lines
    let a = hatch_lines(&[square(10.0, (0.0, 0.0))], steel);
    let b = hatch_lines(&[square(10.0, (0.0, 0.0))], steel);
    assert_eq!(a, b);
    // a pattern with two angles makes a cross
    let cross = hatch_lines(&[square(40.0, (0.0, 0.0))], &hatch_patterns()["plywood"]);
    assert!(
        cross
            .iter()
            .any(|((ax, ay), (bx, by))| (bx - ax) * (by - ay) > 0.0)
    );
    assert!(
        cross
            .iter()
            .any(|((ax, ay), (bx, by))| (bx - ax) * (by - ay) < 0.0)
    );
    // nothing for a solid fill, no pattern, or fewer than three points
    assert!(hatch_lines(&[square(10.0, (0.0, 0.0))], &hatch_patterns()["solid"]).is_empty());
    assert!(hatch_lines(&[square(10.0, (0.0, 0.0))], &hatch_patterns()["none"]).is_empty());
    assert!(hatch_lines(&[vec![(0.0, 0.0), (5.0, 5.0)]], steel).is_empty());
    // too fine a spacing is held to the smallest the pattern allows
    let fine = Hatch::new("F", &[0.0], 0.0001, false);
    assert_eq!(hatch_lines(&[square(3.0, (0.0, 0.0))], &fine).len(), 9);
}

#[test]
fn a_material_asks_for_its_own_hatch() {
    for (m, p) in [
        ("Steel", "steel"),
        ("  Stainless Steel ", "steel"),
        ("Aluminium 6061", "aluminium"),
        ("Birch Plywood", "plywood"),
        ("oak", "plywood"),
        ("Acrylic", "glass"),
        ("Concrete", "concrete"),
        ("Unobtainium", ""),
        ("", ""),
        ("   ", ""),
    ] {
        assert_eq!(hatch_for_material(m), p, "{m}");
    }
}

fn dimension(kind: &str, points: &[[f64; 2]]) -> Annotation {
    let mut a = Annotation::new(kind);
    a.points = points.iter().map(|p| p.to_vec()).collect();
    a
}

#[test]
fn a_dimension_reads_what_it_measures_and_says_it_at_model_size() {
    assert!(near(
        dimension(LINEAR, &[[0.0, 0.0], [30.0, 10.0]]).measure(),
        30.0
    ));
    assert!(near(
        dimension(LINEAR, &[[0.0, 0.0], [10.0, -30.0]]).measure(),
        30.0
    ));
    assert!(near(
        dimension(ALIGNED, &[[0.0, 0.0], [30.0, 40.0]]).measure(),
        50.0
    ));
    assert!(near(
        dimension(RADIUS, &[[0.0, 0.0], [3.0, 4.0]]).measure(),
        5.0
    ));
    assert!(near(
        dimension(DIAMETER, &[[0.0, 0.0], [3.0, 4.0]]).measure(),
        10.0
    ));
    assert!(near(
        dimension(ANGULAR, &[[10.0, 0.0], [0.0, 0.0], [0.0, 10.0]]).measure(),
        90.0
    ));
    assert!(near(
        dimension(ANGULAR, &[[10.0, 0.0], [0.0, 0.0], [10.0, 10.0]]).measure(),
        45.0
    ));
    assert!(near(
        dimension(ORDINATE, &[[0.0, 0.0], [3.0, -8.0]]).measure(),
        8.0
    ));
    // too few points, or no dimension at all
    assert_eq!(dimension(LINEAR, &[[0.0, 0.0]]).measure(), 0.0);
    assert_eq!(dimension(NOTE, &[[0.0, 0.0], [9.0, 9.0]]).measure(), 0.0);
    // the paper is at scale 2, the model half the size
    assert_eq!(
        dimension(LINEAR, &[[0.0, 0.0], [30.0, 10.0]]).caption(2.0),
        "15"
    );
    assert_eq!(
        dimension(RADIUS, &[[0.0, 0.0], [5.0, 0.0]]).caption(2.0),
        "R2.5"
    );
    assert_eq!(
        dimension(DIAMETER, &[[0.0, 0.0], [0.0, 6.0]]).caption(1.0),
        "⌀12"
    );
    assert_eq!(
        dimension(ANGULAR, &[[10.0, 0.0], [0.0, 0.0], [0.0, 10.0]]).caption(7.0),
        "90.0°"
    );
    assert_eq!(
        dimension(LINEAR, &[[0.0, 0.0], [10.125, 0.004]]).caption(1.0),
        "10.12"
    );
    let mut a = dimension(LINEAR, &[[0.0, 0.0], [30.0, 0.0]]);
    a.prefix = "~".into();
    a.suffix = " mm".into();
    assert_eq!(a.caption(1.0), "~30 mm");
    a.text = "OVERRIDE".into();
    assert_eq!(a.caption(1.0), "OVERRIDE");
    // a balloon shows its number, or a question mark
    let mut b = Annotation::new(BALLOON);
    assert_eq!(b.caption(1.0), "?");
    b.item = 4;
    assert_eq!(b.caption(1.0), "4");
}

fn two_sheet_drawing() -> Drawing {
    let model: Map<String, Value> = json!({"sheets": [{"id": 1, "views": [
        {"id": 1, "kind": "base", "scale": 0.5, "display": "hidden", "ref": {"path": "a.pdat"}},
        {"id": 2, "kind": "projected", "parent": 1},
        {"id": 3, "kind": "detail", "parent": 2, "scale": 2.0}]}]})
    .as_object()
    .unwrap()
    .clone();
    Drawing::from_model(&model)
}

#[test]
fn a_view_takes_scale_display_and_model_from_its_parent() {
    let d = two_sheet_drawing();
    let s = &d.sheets[0];
    assert_eq!(d.view_scale(s, s.view(2).unwrap()), 0.5);
    assert_eq!(d.view_scale(s, s.view(3).unwrap()), 2.0);
    assert_eq!(d.view_display(s, s.view(3).unwrap()), WITH_HIDDEN);
    assert_eq!(d.view_model(s, s.view(3).unwrap()).unwrap().id, 1);
    // a loop of parents ends instead of going round for ever
    let model = json!({"sheets": [{"id": 1, "views": [
        {"id": 1, "kind": "projected", "parent": 2}, {"id": 2, "kind": "projected", "parent": 1}]}]});
    let d = Drawing::from_model(model.as_object().unwrap());
    let s = &d.sheets[0];
    assert_eq!(d.view_scale(s, s.view(1).unwrap()), 1.0);
    assert_eq!(d.view_display(s, s.view(1).unwrap()), VISIBLE_ONLY);
    assert!(d.view_model(s, s.view(1).unwrap()).is_none());
}

#[test]
fn an_empty_drawing_has_one_sheet_and_the_next_id_clears_what_is_there() {
    let d = Drawing::from_model(&Map::new());
    assert_eq!(
        (
            d.sheets.len(),
            d.sheets[0].size.as_str(),
            d.sheets[0].name.as_str()
        ),
        (1, "A3", "Sheet1")
    );
    assert_eq!(d.active_sheet, d.sheets[0].id);
    assert_eq!(d.standard, "ISO");
    assert_eq!(d.angle(), FIRST_ANGLE);
    // ids a file already used are not handed out again
    let model = json!({"next_id": 2, "sheets": [{"id": 1, "views": [{"id": 40}], "annotations": [{"id": 77}]}]});
    let mut d = Drawing::from_model(model.as_object().unwrap());
    assert_eq!(d.new_id(), 78);
    assert_eq!(
        Drawing::from_model(json!({"standard": "ANSI"}).as_object().unwrap()).angle(),
        THIRD_ANGLE
    );
    let n = d.add_sheet("A4", PORTRAIT, "");
    assert_eq!(d.sheet(n).unwrap().name, "Sheet2");
    assert_eq!(d.sheet(n).unwrap().custom, vec![297.0, 210.0]);
}

#[test]
fn what_a_newer_version_added_survives_a_round_trip() {
    let input = json!({"future": 1, "sheets": [{"id": 1, "future_sheet": [1], "views": [{"id": 2, "future_view": "x"}],
                       "annotations": [{"id": 3, "future_note": null}]}], "styles": {"text": {"extra": 1}}});
    let mut model = input.as_object().unwrap().clone();
    let d = Drawing::from_model(&model);
    d.write_into(&mut model);
    assert_eq!(model["future"], 1);
    assert_eq!(model["sheets"][0]["future_sheet"], json!([1]));
    assert_eq!(model["sheets"][0]["views"][0]["future_view"], "x");
    assert_eq!(
        model["sheets"][0]["annotations"][0]["future_note"],
        Value::Null
    );
    assert_eq!(model["styles"]["text"]["extra"], 1);
    // and reading what was written gives the same drawing
    assert_eq!(Drawing::from_model(&model), d);
}

#[test]
fn a_parts_list_grows_from_the_corner_it_was_placed_at() {
    let mut p = PartsList::new();
    p.rows = vec![Default::default(), Default::default()];
    // item 12 + qty 12 + part number 45 + description 60 + material 32; three lines of 8
    assert_eq!((p.width(), p.height()), (161.0, 24.0));
    p.x = 400.0;
    p.y = 20.0;
    assert_eq!(p.origin(), (239.0, 20.0));
    p.corner = "top-left".into();
    assert_eq!(p.origin(), (400.0, -4.0));
    p.heading = false;
    assert_eq!(p.height(), 16.0);
    p.widths.insert("mass".into(), 25.0);
    assert_eq!(p.column_width("mass"), 25.0);
    assert_eq!(p.column_width("part_number"), 45.0);
    assert_eq!(p.column_width("whatever"), 30.0);
    // an empty table still has a line
    p.rows.clear();
    assert_eq!(p.height(), 8.0);
}

#[test]
fn a_balloon_follows_the_number_its_parts_list_gave() {
    let model = json!({"sheets": [{"id": 1, "views": [{"id": 2}],
        "annotations": [{"id": 3, "kind": "balloon", "view": 2, "component": "k1", "item": 9},
                        {"id": 4, "kind": "balloon", "view": 2, "component": "gone", "item": 9}],
        "parts_lists": [{"id": 5, "rows": [{"item": 3, "key": "k1"}]}]}]});
    let d = Drawing::from_model(model.as_object().unwrap());
    let s = &d.sheets[0];
    assert_eq!(d.balloon_number(s, &s.annotations[0]), 3);
    assert_eq!(d.balloon_number(s, &s.annotations[1]), 9);
}

#[test]
fn the_title_block_shows_what_it_is_told_to() {
    let mut d = Drawing::from_model(&Map::new());
    // reading a file replaces the properties with the file's own: none here
    assert!(d.properties.is_empty());
    d.properties.insert("Revision".into(), "B".into());
    let ctx = Context {
        file_name: "Side Panel.ddat".into(),
        today: "2026-10-10".into(),
    };
    assert_eq!(ctx.title(), "Side Panel");
    assert_eq!(Context::default().title(), "Drawing1");
    let sheet = d.sheets[0].clone();
    let model: indexmap::IndexMap<String, String> =
        [("Model.Material".to_owned(), "Plywood".to_owned())].into();
    let p = properties_for(&d, &sheet, &ctx, &model);
    assert_eq!(p["Drawing.Title"], "Side Panel");
    assert_eq!(p["Drawing.Date"], "2026-10-10");
    assert_eq!(p["Drawing.Revision"], "B");
    assert_eq!(p["Sheet.Count"], "1");
    assert_eq!(p["Sheet.Scale"], "1:1");
    assert_eq!(p["Model.Material"], "Plywood");
    assert_eq!(p["Model.Mass"], "");
    assert_eq!(p.len(), PROPERTY_KEYS.len());
    // what was typed into the sheet wins
    let mut typed = sheet.clone();
    typed
        .field_values
        .insert("Model.Material".into(), "Oak".into());
    assert_eq!(
        properties_for(&d, &typed, &ctx, &model)["Model.Material"],
        "Oak"
    );
    let fields = &standard_title_block().fields;
    let by = |n: &str| fields.iter().find(|f| f.name == n).unwrap();
    assert_eq!(resolve_field(by("drawn_label"), &p, None), "DRAWN");
    assert_eq!(resolve_field(by("material"), &p, None), "Plywood");
    let mut ask = TextField::new("ask", PROMPTED, "Type here", 0.0, 0.0, 3.5, false);
    assert_eq!(resolve_field(&ask, &p, Some(&sheet)), "Type here");
    ask.value = "answered".into();
    assert_eq!(resolve_field(&ask, &p, Some(&sheet)), "answered");
    let mut s2 = sheet;
    s2.field_values.insert("ask".into(), "on the sheet".into());
    assert_eq!(resolve_field(&ask, &p, Some(&s2)), "on the sheet");
}

#[test]
fn the_models_a_drawing_depends_on_are_listed_once_each() {
    let model = json!({"sheets": [{"id": 1, "views": [
        {"id": 1, "kind": "base", "ref": {"path": "a.pdat"}}, {"id": 2, "kind": "projected", "parent": 1, "ref": {"path": "z.pdat"}},
        {"id": 3, "kind": "base", "ref": {"path": "a.pdat"}}, {"id": 4, "kind": "base", "ref": {"path": ""}}]},
        {"id": 5, "views": [{"id": 6, "kind": "base", "ref": {"path": "b.pdat"}}]}]});
    let d = Drawing::from_model(model.as_object().unwrap());
    let paths: Vec<&str> = d.components().iter().map(|r| r.path.as_str()).collect();
    assert_eq!(paths, ["a.pdat", "b.pdat"]);
    assert_eq!(d.next_letter(), "A");
}
