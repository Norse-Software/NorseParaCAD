#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F8, step 4): corners, snapping, dimensions that follow the part, parts
//! lists and balloons, from the rules and not from the old program.

mod common;

use std::path::PathBuf;

use common::root;
use serde_json::{Value, json};
use sf_drawing::{
    Annotation, BalloonTarget, Drawing, Generator, State, nearest_corner, projected_vertices,
    resolved_orientation, row_for_key, rows_for_document, snap,
};

const FRONT: ([f64; 3], [f64; 3]) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

#[test]
fn the_corners_of_a_box_land_where_the_box_does() {
    sf_kernel::init();
    // 40 wide, 20 deep, 10 tall: seen from the front, 8 corners on 4 places, 2 deep each
    let b = sf_kernel::box_shape(40.0, 20.0, 10.0, [100.0, 0.0, 0.0], false).unwrap();
    let v = projected_vertices(&b, FRONT.0, FRONT.1, (120.0, 5.0), 1.0);
    assert_eq!(v.len(), 8);
    for (p, _) in &v {
        assert!(near(p.0.abs(), 20.0) && near(p.1.abs(), 5.0), "{p:?}");
    }
    let mut places: Vec<(i64, i64)> = v
        .iter()
        .map(|(p, _)| (p.0.round() as i64, p.1.round() as i64))
        .collect();
    places.sort_unstable();
    places.dedup();
    assert_eq!(places, [(-20, -5), (-20, 5), (20, -5), (20, 5)]);
    // at scale 2 they are twice as far from the middle, indices unchanged
    let w = projected_vertices(&b, FRONT.0, FRONT.1, (120.0, 5.0), 2.0);
    for ((p, i), (q, j)) in v.iter().zip(&w) {
        assert_eq!(i, j);
        assert!(near(q.0, 2.0 * p.0) && near(q.1, 2.0 * p.1));
    }
}

#[test]
fn a_point_snaps_to_the_nearest_corner_inside_the_reach() {
    sf_kernel::init();
    let b = sf_kernel::box_shape(40.0, 20.0, 10.0, [0.0; 3], false).unwrap();
    let centre = (20.0, 5.0);
    // 3 mm from the corner at (-20, -5), reach 6: it goes there, with a reference to the corner
    let (p, r) = snap(&b, FRONT.0, FRONT.1, (-22.0, -7.0), centre, 1.0, 6.0);
    assert!(near(p[0], -20.0) && near(p[1], -5.0), "{p:?}");
    let mut r = r.expect("a corner is near");
    assert_eq!(r.kind.as_str(), "vertex");
    // the reference finds that corner again
    let found = r.rebind(&b).unwrap().unwrap();
    let c = found.centre().unwrap();
    assert!(near(c[0], 0.0) && near(c[2], 0.0), "{c:?}");
    // too far: the point stays where it was and nothing is remembered
    let (p, r) = snap(&b, FRONT.0, FRONT.1, (0.0, 0.0), centre, 1.0, 6.0);
    assert_eq!(p, [0.0, 0.0]);
    assert!(r.is_none());
    // the reach is not reached at exactly its distance
    let (_, r) = snap(&b, FRONT.0, FRONT.1, (-26.0, -5.0), centre, 1.0, 6.0);
    assert!(r.is_none());
    let (_, r) = snap(&b, FRONT.0, FRONT.1, (-25.9, -5.0), centre, 1.0, 6.0);
    assert!(r.is_some());
    // the nearer of two wins
    let (p, _) = snap(&b, FRONT.0, FRONT.1, (-1.0, -5.0), centre, 0.2, 100.0);
    assert!(near(p[0], -4.0) || near(p[0], 4.0), "{p:?}");
}

#[test]
fn a_balloon_points_at_the_corner_of_the_part_nearest_it() {
    let t = BalloonTarget {
        path: "p".into(),
        variant: None,
        middle: (5.0, 5.0),
        corners: vec![(0.0, 0.0), (10.0, 0.0), (10.0, 10.0)],
    };
    assert_eq!(nearest_corner(&t, (12.0, 1.0)), (10.0, 0.0));
    assert_eq!(nearest_corner(&t, (-3.0, -3.0)), (0.0, 0.0));
    assert_eq!(nearest_corner(&t, (9.0, 20.0)), (10.0, 10.0));
    let bare = BalloonTarget {
        corners: vec![],
        ..t
    };
    assert_eq!(nearest_corner(&bare, (9.0, 20.0)), (5.0, 5.0));
}

fn models(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-annot-ind-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let copy = |from: &str, to: &str| {
        std::fs::copy(
            root().join("oracle/drawing_models").join(from),
            dir.join(to),
        )
        .unwrap()
    };
    copy("block.pdat", "block.pdat");
    dir
}

fn swap(dir: &std::path::Path, with: &str) {
    std::fs::copy(
        root().join("oracle/drawing_models").join(with),
        dir.join("block.pdat"),
    )
    .unwrap();
}

/// A drawing of the block at a scale, with a dimension between its two bottom corners.
fn dimensioned(dir: &std::path::Path, scale: f64) -> (Drawing, State, Generator) {
    let model = json!({"next_id": 50, "sheets": [{"id": 1, "views": [
        {"id": 2, "kind": "base", "scale": scale, "ref": {"path": "block.pdat", "name": "block.pdat"}}]}]});
    let mut doc = Drawing::from_model(model.as_object().unwrap());
    let mut state = State::new();
    let mut g = Generator::new();
    assert!(g.rebuild(&mut doc, &mut state, dir, false).ok);
    let sheet = doc.sheet(1).unwrap();
    let view = sheet.view(2).unwrap();
    let shape = g.model_of(&doc, sheet, view, dir).unwrap();
    let (d, u) = resolved_orientation(&doc, sheet, view);
    let centre = state[&2].projection.as_ref().unwrap().centre;
    let mut corners = projected_vertices(&shape, d, u, centre, scale);
    corners.sort_by(|a, b| (a.0.1, a.0.0).partial_cmp(&(b.0.1, b.0.0)).unwrap());
    let (left, right) = (
        corners[0],
        corners
            .iter()
            .find(|c| near(c.0.1, left_y(&corners)) && c.0.0 > corners[0].0.0 + 1.0)
            .copied()
            .unwrap(),
    );
    let mut note = Annotation::new("linear");
    let (p0, r0) = snap(&shape, d, u, left.0, centre, scale, 6.0);
    let (p1, r1) = snap(&shape, d, u, right.0, centre, scale, 6.0);
    note.id = 9;
    note.view = 2;
    note.points = vec![p0.to_vec(), p1.to_vec()];
    note.anchors = vec![r0, r1];
    doc.sheets[0].annotations.push(note);
    (doc, state, g)
}

fn left_y(corners: &[((f64, f64), usize)]) -> f64 {
    corners[0].0.1
}

fn caption(doc: &Drawing) -> String {
    let sheet = &doc.sheets[0];
    let note = &sheet.annotations[0];
    note.caption(doc.view_scale(sheet, sheet.view(2).unwrap()))
}

#[test]
fn a_dimension_on_two_corners_grows_with_the_part_at_any_scale() {
    sf_kernel::init();
    for scale in [1.0, 0.5] {
        let dir = models("grow");
        let (mut doc, mut state, mut g) = dimensioned(&dir, scale);
        // 120 across the bottom, read back at model size whatever the scale
        assert_eq!(caption(&doc), "120", "scale {scale}");
        assert!(near(doc.sheets[0].annotations[0].measure(), 120.0 * scale));
        assert!(doc.sheets[0].annotations[0].anchored());
        // the part is made 30 longer; redrawn, the dimension is 150 and is where the corners are
        swap(&dir, "block_longer.pdat");
        let r = g.rebuild(&mut doc, &mut state, &dir, true);
        assert!(r.ok, "{r:?}");
        assert_eq!(caption(&doc), "150", "scale {scale}");
        let p = &doc.sheets[0].annotations[0].points;
        assert!(
            near(p[0][0], -75.0 * scale) && near(p[1][0], 75.0 * scale),
            "{p:?}"
        );
        assert!(!doc.sheets[0].annotations[0].sick);
        // asked again without being told, nothing is redrawn and nothing moves
        swap(&dir, "block.pdat");
        let again = g.rebuild(&mut doc, &mut state, &dir, false);
        assert_eq!(again.stale.len(), 1);
        assert_eq!(caption(&doc), "150");
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn a_dimension_whose_corners_are_gone_is_kept_marked_and_said_once() {
    sf_kernel::init();
    let dir = models("sick");
    let (mut doc, mut state, mut g) = dimensioned(&dir, 1.0);
    let before = doc.sheets[0].annotations[0].points.clone();
    swap(&dir, "block_other.pdat");
    let r = g.rebuild(&mut doc, &mut state, &dir, true);
    assert_eq!(
        r.errors,
        ["linear: what it measured is no longer on the model"]
    );
    assert!(doc.sheets[0].annotations[0].sick);
    // it is left where it was, not thrown away
    assert_eq!(doc.sheets[0].annotations[0].points, before);
    let r = g.rebuild(&mut doc, &mut state, &dir, true);
    assert!(r.errors.is_empty(), "said once, not at every rebuild");
    // the part comes back and the dimension is well again
    swap(&dir, "block.pdat");
    let r = g.rebuild(&mut doc, &mut state, &dir, true);
    assert!(r.ok);
    assert!(!doc.sheets[0].annotations[0].sick);
    // a note on a view that is gone is sick; one with nothing anchored is left alone
    let mut a = Annotation::new("note");
    a.id = 60;
    a.view = 2;
    a.points = vec![vec![1.0, 2.0]];
    doc.sheets[0].annotations.push(a);
    let mut orphan = Annotation::new("linear");
    orphan.id = 61;
    orphan.view = 99;
    orphan.anchors = vec![doc.sheets[0].annotations[0].anchors[0].clone()];
    doc.sheets[0].annotations.push(orphan);
    g.rebuild(&mut doc, &mut state, &dir, true);
    assert!(!doc.sheets[0].annotations[1].sick);
    assert!(doc.sheets[0].annotations[2].sick);
    std::fs::remove_dir_all(dir).unwrap();
}

fn tote() -> PathBuf {
    root().join("oracle/examples/plywood-tote")
}

fn drawing_of(views: Value, lists: Value, notes: Value) -> Drawing {
    let model = json!({"next_id": 90, "sheets": [{"id": 1, "views": views, "parts_lists": lists, "annotations": notes}]});
    Drawing::from_model(model.as_object().unwrap())
}

fn tote_view(file: &str) -> Value {
    json!([{"id": 2, "kind": "base", "orientation": "iso", "ref": {"path": file, "name": file}}])
}

#[test]
fn a_parts_list_counts_the_parts_of_the_assembly_the_view_shows() {
    sf_kernel::init();
    let mut doc = drawing_of(
        tote_view("Tote.adat"),
        json!([{"id": 5, "x": 400, "y": 20}, {"id": 6, "view": 99}, {"id": 7, "view": 2, "recurse": true}]),
        json!([]),
    );
    let mut state = State::new();
    let r = Generator::new().rebuild(&mut doc, &mut state, &tote(), false);
    assert!(r.ok, "{r:?}");
    for table in &doc.sheets[0].parts_lists {
        let rows: Vec<(i64, i64, &str)> = table
            .rows
            .iter()
            .map(|r| (r.item, r.quantity, r.part_number.as_str()))
            .collect();
        assert_eq!(
            rows,
            [(1, 1, "Base"), (2, 2, "Side Panel"), (3, 2, "End Panel")],
            "list {}",
            table.id
        );
        assert!(
            table
                .rows
                .iter()
                .all(|r| std::path::Path::new(&r.path).is_absolute())
        );
    }
    assert!(state.lists.is_empty());
    // a parts list sized by its rows: a heading and three lines of 8
    assert_eq!(doc.sheets[0].parts_lists[0].height(), 32.0);
}

#[test]
fn a_part_is_one_row_of_itself_and_a_list_says_why_it_is_empty() {
    sf_kernel::init();
    let mut doc = drawing_of(tote_view("Base.pdat"), json!([{"id": 5}]), json!([]));
    let mut state = State::new();
    Generator::new().rebuild(&mut doc, &mut state, &tote(), false);
    let rows = &doc.sheets[0].parts_lists[0].rows;
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].item, rows[0].quantity, rows[0].part_number.as_str()),
        (1, 1, "Base")
    );
    // no view to list
    let mut none = drawing_of(json!([]), json!([{"id": 5}]), json!([]));
    let mut state = State::new();
    Generator::new().rebuild(&mut none, &mut state, &tote(), false);
    assert_eq!(state.lists[&5], "it has no view to list");
    // a model that is not there
    let mut gone = drawing_of(
        tote_view("Nowhere.adat"),
        json!([{"id": 5}, {"id": 6, "rows": [{"item": 9, "key": "k"}]}]),
        json!([]),
    );
    let mut state = State::new();
    Generator::new().rebuild(&mut gone, &mut state, &tote(), false);
    assert_eq!(state.lists[&5], "its model is not loaded");
    assert!(
        !state.lists.contains_key(&6),
        "rows it already had are enough"
    );
    assert_eq!(gone.sheets[0].parts_lists[1].rows[0].item, 9);
}

#[test]
fn the_properties_of_a_part_fill_its_row() {
    let mut doc = sf_core::model::Document::new(sf_core::model::DocKind::Part);
    doc.model.insert("material".into(), json!("Plywood"));
    doc.model.insert(
        "properties".into(),
        json!({"Part Number": "BR-7", "description": "Bracket"}),
    );
    let rows = rows_for_document(
        &doc,
        std::path::Path::new("/x/Bracket.pdat"),
        std::path::Path::new("/x"),
        false,
    );
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (
            rows[0].part_number.as_str(),
            rows[0].description.as_str(),
            rows[0].material.as_str()
        ),
        ("BR-7", "Bracket", "Plywood")
    );
    assert_eq!(rows[0].key, "/x/Bracket.pdat");
    let plain = sf_core::model::Document::new(sf_core::model::DocKind::Part);
    let rows = rows_for_document(
        &plain,
        std::path::Path::new("/x/Plain.pdat"),
        std::path::Path::new("/x"),
        false,
    );
    assert_eq!(
        (rows[0].part_number.as_str(), rows[0].material.as_str()),
        ("Plain", "")
    );
}

#[test]
fn a_balloon_takes_its_number_from_the_list_by_key_path_or_file_name() {
    sf_kernel::init();
    let base = tote().join("Base.pdat").display().to_string();
    let mut doc = drawing_of(
        tote_view("Tote.adat"),
        json!([{"id": 5}]),
        json!([
            {"id": 10, "kind": "balloon", "view": 2, "component": base, "item": 77},
            {"id": 11, "kind": "balloon", "view": 2, "component": "/moved/Side Panel.pdat", "item": 99},
            {"id": 12, "kind": "balloon", "view": 2, "component": "/moved/Gone.pdat", "item": 4},
            {"id": 13, "kind": "balloon", "view": 2, "component": "/moved/Gone.pdat", "item": 0},
            {"id": 14, "kind": "balloon", "view": 2, "item": 8},
            {"id": 15, "kind": "note", "view": 2, "component": base, "item": 8}
        ]),
    );
    let mut state = State::new();
    Generator::new().rebuild(&mut doc, &mut state, &tote(), false);
    let n = &doc.sheets[0].annotations;
    assert_eq!((n[0].item, n[0].sick), (1, false), "by its path");
    assert_eq!(
        (n[1].item, n[1].sick),
        (2, false),
        "by its file name, in another folder"
    );
    assert_eq!(
        (n[2].item, n[2].sick),
        (4, false),
        "no such row: it keeps its number"
    );
    assert_eq!((n[3].item, n[3].sick), (0, true), "no number at all: sick");
    assert_eq!(n[4].item, 8, "no component to look for");
    assert_eq!(n[5].item, 8, "only balloons are numbered");
    // a key that is empty finds no row
    assert!(row_for_key(&doc.sheets[0].parts_lists[0].rows, "").is_none());
}

#[test]
fn the_components_of_an_assembly_land_on_the_paper_once_a_file() {
    sf_kernel::init();
    let mut doc = drawing_of(tote_view("Tote.adat"), json!([]), json!([]));
    let mut state = State::new();
    let mut g = Generator::new();
    g.rebuild(&mut doc, &mut state, &tote(), false);
    let sheet = doc.sheet(1).unwrap();
    let view = sheet.view(2).unwrap();
    let targets = g.balloon_targets(&doc, sheet, view, &state, &tote());
    let files: Vec<String> = targets
        .iter()
        .map(|t| {
            std::path::Path::new(&t.path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(files, ["Base.pdat", "Side Panel.pdat", "End Panel.pdat"]);
    for t in &targets {
        assert!(t.corners.len() >= 8);
        let (x0, x1) = t
            .corners
            .iter()
            .fold((f64::MAX, f64::MIN), |a, c| (a.0.min(c.0), a.1.max(c.0)));
        assert!(
            t.middle.0 >= x0 && t.middle.0 <= x1,
            "{} {x0} {x1}",
            t.middle.0
        );
    }
    // a part has no components; neither does a view with no model
    let mut part = drawing_of(tote_view("Base.pdat"), json!([]), json!([]));
    let mut s2 = State::new();
    g.rebuild(&mut part, &mut s2, &tote(), false);
    let v = part.sheet(1).unwrap().view(2).unwrap();
    assert!(
        g.balloon_targets(&part, part.sheet(1).unwrap(), v, &s2, &tote())
            .is_empty()
    );
}

/// A folder with the tote's parts, and an assembly that holds the whole tote once, a base on its
/// own that is hidden, and a base that is left out.
fn nested() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-annot-nested-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for f in [
        "Base.pdat",
        "Side Panel.pdat",
        "End Panel.pdat",
        "Tote.adat",
    ] {
        std::fs::copy(tote().join(f), dir.join(f)).unwrap();
    }
    let part = |id: i64, file: &str, extra: Value| {
        let mut o = json!({"id": id, "name": format!("{file}:{id}"), "ref": {"path": file, "name": file},
                           "placement": {"position": [0.0, 0.0, 0.0], "rotation": [0.0, 0.0, 0.0]},
                           "grounded": id == 1, "suppressed": false, "visible": true});
        o.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        o
    };
    let model = json!({"next_id": 10, "occurrences": [
        part(1, "Tote.adat", json!({})),
        part(2, "Side Panel.pdat", json!({"visible": false})),
        part(3, "End Panel.pdat", json!({"suppressed": true}))],
        "constraints": []});
    let mut doc = sf_core::model::Document::new(sf_core::model::DocKind::Assembly);
    doc.model = model.as_object().unwrap().clone();
    sf_io::sforge::write(&dir.join("Outer.sforge"), &doc).unwrap();
    dir
}

#[test]
fn a_sub_assembly_is_one_line_or_opened_and_hidden_parts_are_not_pointed_at() {
    sf_kernel::init();
    let dir = nested();
    let mut flat = drawing_of(tote_view("Outer.sforge"), json!([{"id": 5}]), json!([]));
    let mut opened = drawing_of(
        tote_view("Outer.sforge"),
        json!([{"id": 5, "recurse": true}]),
        json!([]),
    );
    let (mut s1, mut s2) = (State::new(), State::new());
    let mut g = Generator::new();
    g.rebuild(&mut flat, &mut s1, &dir, false);
    g.rebuild(&mut opened, &mut s2, &dir, false);
    // as the structure: the tote is a line of its own, the hidden side panel another, the
    // suppressed end panel none
    let lines = |d: &Drawing| -> Vec<(i64, i64, String)> {
        d.sheets[0].parts_lists[0]
            .rows
            .iter()
            .map(|r| (r.item, r.quantity, r.part_number.clone()))
            .collect()
    };
    assert_eq!(
        lines(&flat),
        [(1, 1, "Tote".to_owned()), (2, 1, "Side Panel".to_owned())]
    );
    // as the parts it is made of: the tote opened up, its parts counted with the others
    assert_eq!(
        lines(&opened),
        [
            (1, 1, "Base".to_owned()),
            (2, 3, "Side Panel".to_owned()),
            (3, 2, "End Panel".to_owned())
        ]
    );
    // a balloon is not put on a part that is hidden, nor on one that is suppressed
    let sheet = flat.sheet(1).unwrap();
    let view = sheet.view(2).unwrap();
    let targets = g.balloon_targets(&flat, sheet, view, &s1, &dir);
    let files: Vec<String> = targets
        .iter()
        .map(|t| {
            std::path::Path::new(&t.path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(files, ["Tote.adat"], "{files:?}");
    std::fs::remove_dir_all(dir).unwrap();
}
