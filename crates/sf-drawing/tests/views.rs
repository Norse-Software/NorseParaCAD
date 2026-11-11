#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Independent checks (F8, step 3): which way views look, how details are cut, what makes a view
//! stale, from the rules and not from the old program.

mod common;

use std::path::PathBuf;

use common::root;
use serde_json::{Value, json};
use sf_drawing::{
    Drawing, Generator, State, View, auxiliary_orientation, cache_of, clip_loop_to_circle,
    clip_to_circle, file_hash, model_properties, orientation_of, projected_orientation,
    resolved_orientation, state_from_cache,
};

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-9
}

fn same(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|i| near(a[i], b[i]))
}

const FRONT: ([f64; 3], [f64; 3]) = ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0]);

#[test]
fn a_projected_view_looks_from_the_side_it_was_dragged_to() {
    // third angle: the view goes on the side you stood on, so dragging right gives the right side
    let (d, u) = projected_orientation(FRONT.0, FRONT.1, 50.0, 0.0, "third");
    assert!(
        same(d, [-1.0, 0.0, 0.0]) && same(u, [0.0, 0.0, 1.0]),
        "{d:?} {u:?}"
    );
    // first angle puts it on the far side: dragging right gives the left side
    let (d, _) = projected_orientation(FRONT.0, FRONT.1, 50.0, 0.0, "first");
    assert!(same(d, [1.0, 0.0, 0.0]));
    // up in third angle is the top, up in first angle the bottom
    let (d, u) = projected_orientation(FRONT.0, FRONT.1, 0.0, 40.0, "third");
    assert!(same(d, [0.0, 0.0, -1.0]) && same(u, [0.0, 1.0, 0.0]));
    let (d, u) = projected_orientation(FRONT.0, FRONT.1, 0.0, 40.0, "first");
    assert!(same(d, [0.0, 0.0, 1.0]) && same(u, [0.0, -1.0, 0.0]));
    // left and down are the other way round
    assert!(same(
        projected_orientation(FRONT.0, FRONT.1, -50.0, 0.0, "third").0,
        [1.0, 0.0, 0.0]
    ));
    assert!(same(
        projected_orientation(FRONT.0, FRONT.1, 0.0, -40.0, "third").0,
        [0.0, 0.0, 1.0]
    ));
    // not dragged at all: the same view
    assert_eq!(
        projected_orientation(FRONT.0, FRONT.1, 0.0, 0.0, "third"),
        FRONT
    );
    // the bigger of the two moves decides
    assert!(same(
        projected_orientation(FRONT.0, FRONT.1, 50.0, 49.0, "third").0,
        [-1.0, 0.0, 0.0]
    ));
    assert!(same(
        projected_orientation(FRONT.0, FRONT.1, 49.0, 50.0, "third").0,
        [0.0, 0.0, -1.0]
    ));
}

#[test]
fn an_auxiliary_view_looks_square_onto_an_edge_at_an_angle() {
    // an edge along the page (0 degrees): look along the page's up, the edge runs across
    let (d, u) = auxiliary_orientation(FRONT.0, FRONT.1, 0.0);
    assert!(
        same(d, [0.0, 0.0, 1.0]) && same(u, [1.0, 0.0, 0.0]),
        "{d:?} {u:?}"
    );
    // an upright edge (90 degrees): look along the page's left, the edge points up
    let (d, u) = auxiliary_orientation(FRONT.0, FRONT.1, 90.0);
    assert!(
        same(d, [-1.0, 0.0, 0.0]) && same(u, [0.0, 0.0, 1.0]),
        "{d:?} {u:?}"
    );
    // always a square frame
    for a in [10.0, 33.0, 135.0, 200.0] {
        let (d, u) = auxiliary_orientation(FRONT.0, FRONT.1, a);
        assert!(near(d.iter().zip(&u).map(|(x, y)| x * y).sum::<f64>(), 0.0));
    }
}

#[test]
fn a_base_view_looks_the_way_it_is_told() {
    let mut v = View::new("base");
    assert_eq!(orientation_of(&v), FRONT);
    v.orientation = "top".into();
    assert_eq!(orientation_of(&v), ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0]));
    v.orientation = "sideways".into();
    assert_eq!(orientation_of(&v), FRONT);
    v.direction = vec![0.0, 0.0, 5.0];
    v.up = vec![0.0, 3.0, 0.0];
    assert_eq!(orientation_of(&v), ([0.0, 0.0, 1.0], [0.0, 1.0, 0.0]));
    // fewer than three numbers say nothing
    v.direction = vec![0.0, 1.0];
    assert_eq!(orientation_of(&v), FRONT);
}

#[test]
fn a_loop_of_parents_does_not_run_out_of_stack() {
    let model = json!({"sheets": [{"id": 1, "views": [
        {"id": 1, "kind": "projected", "parent": 2}, {"id": 2, "kind": "projected", "parent": 1},
        {"id": 3, "kind": "projected", "parent": 3}]}]});
    let d = Drawing::from_model(model.as_object().unwrap());
    for v in &d.sheets[0].views {
        let _ = resolved_orientation(&d, &d.sheets[0], v);
    }
}

#[test]
fn a_circle_keeps_what_is_inside_it() {
    // a long edge stored as its two ends, crossing clean through a small circle
    let runs = clip_to_circle(&[(-100.0, 3.0), (100.0, 3.0)], 0.0, 0.0, 5.0);
    assert_eq!(runs.len(), 1);
    assert!(near(runs[0][0].0, -4.0) && near(runs[0][1].0, 4.0) && near(runs[0][0].1, 3.0));
    // missing it, touching nothing
    assert!(clip_to_circle(&[(-100.0, 9.0), (100.0, 9.0)], 0.0, 0.0, 5.0).is_empty());
    // a polyline that goes in, out and in again is two runs; one that stays in is one
    let zig = [
        (-3.0, 0.0),
        (3.0, 0.0),
        (3.0, 20.0),
        (-3.0, 20.0),
        (-3.0, 1.0),
        (3.0, 1.0),
    ];
    assert_eq!(clip_to_circle(&zig, 0.0, 0.0, 5.0).len(), 2);
    assert_eq!(
        clip_to_circle(&[(-1.0, 0.0), (1.0, 0.0), (1.0, 1.0)], 0.0, 0.0, 5.0).len(),
        1
    );
    // a zero-length piece is kept only if it is inside
    assert_eq!(
        clip_to_circle(&[(1.0, 1.0), (1.0, 1.0)], 0.0, 0.0, 5.0).len(),
        1
    );
    assert!(clip_to_circle(&[(9.0, 9.0), (9.0, 9.0)], 0.0, 0.0, 5.0).is_empty());
}

#[test]
fn a_loop_is_trimmed_to_the_circle_and_stays_closed() {
    let square = [(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0)];
    // a square much bigger than the circle becomes the circle's own outline
    let cut = clip_loop_to_circle(&square, 0.0, 0.0, 5.0, 64);
    assert!(cut.len() >= 32, "{}", cut.len());
    // (the circle is a polygon of 64 sides standing round it, so its corners are a hair out)
    let reach = 5.0 / (std::f64::consts::PI / 64.0).cos();
    assert!(cut.iter().all(|p| p.0.hypot(p.1) <= reach + 1e-9));
    assert!(cut.iter().any(|p| near(p.0.hypot(p.1), reach)));
    // a loop inside the circle comes back as it was
    let inside = clip_loop_to_circle(&square, 0.0, 0.0, 100.0, 64);
    assert_eq!(inside.len(), 4);
    // outside, or fewer than three points, or a closing point repeated
    assert!(clip_loop_to_circle(&square, 100.0, 100.0, 5.0, 64).is_empty());
    assert!(clip_loop_to_circle(&[(0.0, 0.0), (1.0, 1.0)], 0.0, 0.0, 5.0, 64).is_empty());
    let closed = [square[0], square[1], square[2], square[3], square[0]];
    assert_eq!(clip_loop_to_circle(&closed, 0.0, 0.0, 100.0, 64).len(), 4);
}

#[test]
fn a_file_is_fingerprinted_the_way_the_old_program_did() {
    let dir = std::env::temp_dir().join(format!("sf-hash-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("abc"), b"abc").unwrap();
    std::fs::write(dir.join("empty"), b"").unwrap();
    assert_eq!(
        file_hash(&dir.join("abc")),
        "cf4ab791c62b8d2b2109c90275287816"
    );
    assert_eq!(
        file_hash(&dir.join("empty")),
        "cae66941d9efbd404e4d88758ea67670"
    );
    assert_eq!(file_hash(&dir.join("nowhere")), "");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_model_tells_the_title_block_what_it_is() {
    sf_kernel::init();
    let b = sf_kernel::box_shape(20.0, 10.0, 5.0, [0.0; 3], false).unwrap();
    let p = model_properties(std::path::Path::new("/x/Bracket.pdat"), Some(&b), None);
    assert_eq!(p["Model.Name"], "Bracket");
    assert_eq!(p["Model.PartNumber"], "Bracket");
    assert_eq!(p["Model.Units"], "mm");
    assert_eq!(p["Model.Material"], "");
    // 1000 mm3 is a cm3; at the default density of 1 g/cm3 that is 1 g; the area is 700 mm2
    assert_eq!(p["Model.Volume"], "1.0 cm3");
    assert_eq!(p["Model.Mass"], "1.0 g");
    assert_eq!(p["Model.Area"], "7.0 cm2");
    // what the part's own document says wins over the file name
    let mut doc = sf_core::model::Document::new(sf_core::model::DocKind::Part);
    doc.model.insert("material".into(), json!("Steel"));
    doc.model.insert("density".into(), json!(8.0));
    doc.model.insert(
        "properties".into(),
        json!({"Title": "The bracket", "PartNumber": "BR-7"}),
    );
    doc.model.insert(
        "parameters".into(),
        json!([{"name": "part_number", "expression": "1234.5"}]),
    );
    let p = model_properties(
        std::path::Path::new("/x/Bracket.pdat"),
        Some(&b),
        Some(&doc),
    );
    assert_eq!(p["Model.Name"], "The bracket");
    assert_eq!(p["Model.Material"], "Steel");
    assert_eq!(p["Model.Mass"], "8.0 g");
    // a number among the parameters called part_number is the part number, written as %g
    assert_eq!(p["Model.PartNumber"], "1234.5");
    let none = model_properties(std::path::Path::new("Plain.pdat"), None, None);
    assert_eq!(none["Model.Volume"], "");
}

fn workshop(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("sf-views-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let from = root().join("oracle/examples/plywood-tote");
    for f in ["Base.pdat", "Side Panel.pdat"] {
        std::fs::copy(from.join(f), dir.join(f)).unwrap();
    }
    dir
}

fn base_of(file: &str) -> Value {
    json!({"sheets": [{"id": 1, "views": [
        {"id": 2, "kind": "base", "ref": {"path": file, "name": file}},
        {"id": 3, "kind": "projected", "parent": 2, "x": 160.0, "y": 100.0, "ref": {"path": ""}}]}]})
}

#[test]
fn a_view_is_drawn_once_flagged_when_its_model_changes_and_redrawn_when_told() {
    sf_kernel::init();
    let dir = workshop("stale");
    let mut doc = Drawing::from_model(base_of("Base.pdat").as_object().unwrap());
    let mut state = State::new();
    let mut g = Generator::new();
    let r = g.rebuild(&mut doc, &mut state, &dir, false);
    assert!(r.ok, "{r:?}");
    assert_eq!((r.generated, r.cached), (2, 0));
    assert_eq!(r.message(), "2 view(s) generated");
    assert_eq!(doc.hashes.len(), 1);
    let before = state[&2].projection.clone().unwrap();
    // asked again with nothing changed: reused
    let r = g.rebuild(&mut doc, &mut state, &dir, false);
    assert_eq!((r.generated, r.cached), (0, 2));
    assert_eq!(r.message(), "2 from cache");
    // the file is replaced by a different part: the lines are kept and said to be old
    std::fs::copy(dir.join("Side Panel.pdat"), dir.join("Base.pdat")).unwrap();
    let r = g.rebuild(&mut doc, &mut state, &dir, false);
    assert_eq!((r.generated, r.cached, r.stale.len()), (0, 0, 2), "{r:?}");
    assert!(state[&2].stale && state[&3].stale);
    assert_eq!(r.message(), "2 view(s) are out of date - press Update");
    assert_eq!(state[&2].projection.as_ref().unwrap(), &before);
    assert!(r.ok, "stale is a warning, not a failure");
    // told to, it draws the new part and forgets it was old
    let r = g.rebuild(&mut doc, &mut state, &dir, true);
    assert_eq!(r.generated, 2);
    assert!(!state[&2].stale);
    assert_ne!(state[&2].projection.as_ref().unwrap().lines, before.lines);
    let r = g.rebuild(&mut doc, &mut state, &dir, false);
    assert_eq!(r.cached, 2);
    // a drawing opened from its file has its lines from the cache and draws nothing
    let cache = cache_of(&state);
    let mut again = Drawing::from_model(base_of("Base.pdat").as_object().unwrap());
    again.hashes = doc.hashes.clone();
    let mut reopened = state_from_cache(&again, &cache);
    let r = Generator::new().rebuild(&mut again, &mut reopened, &dir, false);
    assert_eq!((r.generated, r.cached), (0, 2));
    // and a view whose model is gone says so and keeps the lines it had
    std::fs::remove_file(dir.join("Base.pdat")).unwrap();
    let r = g.rebuild(&mut doc, &mut state, &dir, false);
    assert_eq!(r.missing.len(), 2);
    assert_eq!(r.message(), "2 view(s) cannot find their model");
    assert!(!r.ok && state[&2].error == "cannot find Base.pdat");
    assert!(state[&2].projection.is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_view_and_its_model_are_scaled_and_cut_to_size() {
    sf_kernel::init();
    let dir = workshop("scale");
    let model = json!({"sheets": [{"id": 1, "views": [
        {"id": 2, "kind": "base", "scale": 0.5, "ref": {"path": "Side Panel.pdat"}},
        {"id": 3, "kind": "detail", "parent": 2, "scale": 2.0, "centre": [0.0, 0.0], "radius": 15.0}]}]});
    let mut doc = Drawing::from_model(model.as_object().unwrap());
    let mut state = State::new();
    let r = Generator::new().rebuild(&mut doc, &mut state, &dir, false);
    assert!(r.ok, "{r:?}");
    let (full, detail) = (
        state[&2].projection.clone().unwrap(),
        state[&3].projection.clone().unwrap(),
    );
    // the base view is at half size: its box is a quarter-way across what 1:1 would be
    let one = {
        let m = json!({"sheets": [{"id": 1, "views": [{"id": 2, "kind": "base", "ref": {"path": "Side Panel.pdat"}}]}]});
        let mut d = Drawing::from_model(m.as_object().unwrap());
        let mut s = State::new();
        Generator::new().rebuild(&mut d, &mut s, &dir, false);
        s[&2].projection.clone().unwrap()
    };
    assert!(near(full.width(), one.width() * 0.5) && near(full.height(), one.height() * 0.5));
    // the lines scale with it, the centre (in model millimetres) does not
    assert_eq!(full.centre, one.centre);
    // the detail is the circle of 15 mm (paper) of the half-size view, enlarged to 2:1, i.e.
    // four times: nothing in it lies further than 4 * 15 from its middle
    for l in &detail.lines {
        for p in &l.points {
            assert!(p.0.hypot(p.1) <= 4.0 * 15.0 + 1e-6, "{p:?}");
        }
    }
    assert!(detail.width() <= 2.0 * 4.0 * 15.0 + 1e-6);
    // a section remembers what it is made of for the fill
    let m = json!({"sheets": [{"id": 1, "views": [
        {"id": 2, "kind": "base", "ref": {"path": "Side Panel.pdat"}},
        {"id": 3, "kind": "section", "parent": 2, "cut": [0.0, -50.0, 0.0, 50.0]}]}]});
    let mut d = Drawing::from_model(m.as_object().unwrap());
    let mut s = State::new();
    Generator::new().rebuild(&mut d, &mut s, &dir, false);
    let section = s[&3].projection.clone().unwrap();
    assert!(!section.of_kind("cut").is_empty());
    assert_eq!(
        section.hatch, "steel",
        "a part that does not say what it is made of is metal"
    );
    assert_eq!(s[&2].projection.as_ref().unwrap().hatch, "");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_file_that_is_no_part_says_so_instead_of_stopping_the_rebuild() {
    sf_kernel::init();
    let dir = workshop("nopart");
    std::fs::copy(
        root().join("oracle/examples/plywood-tote/Tote Nest.cdat"),
        dir.join("Nest.cdat"),
    )
    .unwrap();
    let model = json!({"sheets": [{"id": 1, "views": [
        {"id": 2, "kind": "base", "ref": {"path": "Nest.cdat"}},
        {"id": 3, "kind": "base", "ref": {"path": "Base.pdat"}}]}]});
    let mut doc = Drawing::from_model(model.as_object().unwrap());
    let mut state = State::new();
    let r = Generator::new().rebuild(&mut doc, &mut state, &dir, false);
    assert!(!r.ok);
    assert_eq!(
        r.errors,
        ["Nest.cdat is a CAM Sheet, which has no body to place"]
    );
    assert_eq!(state[&2].error, r.errors[0]);
    assert!(state[&3].projection.is_some(), "the other view is drawn");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn custom_properties_of_a_part_are_there_for_a_title_block_field_as_model_keys() {
    let mut doc = sf_core::model::Document::new(sf_core::model::DocKind::Part);
    doc.model.insert(
        "properties".into(),
        json!({"Title": "The bracket", "Supplier": "Acme AS", "Finish": "", "Batch": 7}),
    );
    let p = model_properties(std::path::Path::new("/x/Bracket.pdat"), None, Some(&doc));
    assert_eq!(p["Model.Supplier"], "Acme AS");
    assert_eq!(p["Model.Batch"], "7");
    // an empty one says nothing, and the standard ones keep their own keys
    assert!(!p.contains_key("Model.Finish"));
    assert!(!p.contains_key("Model.Title"));
    assert_eq!(p["Model.Name"], "The bracket");
}

#[test]
fn a_saved_drawing_keeps_its_models_hashes_by_a_path_from_its_folder_and_still_sees_a_change() {
    use sf_drawing::{portable_hashes, portable_key};
    use std::path::Path;
    // the key: from the drawing's folder, else the file name; never an absolute path
    let base = Path::new("/work/drawings");
    assert_eq!(
        portable_key(Path::new("/work/drawings/a.pdat"), base),
        "a.pdat"
    );
    assert_eq!(
        portable_key(Path::new("/work/drawings/parts/b.pdat"), base),
        "parts/b.pdat"
    );
    // beside the folder: up and across, which names no home folder
    assert_eq!(
        portable_key(Path::new("/work/parts/d.pdat"), base),
        "../parts/d.pdat"
    );
    // nothing in common but the root of the disk: the file name only
    assert_eq!(portable_key(Path::new("/elsewhere/c.pdat"), base), "c.pdat");
    assert_eq!(portable_key(Path::new("/work/drawings"), base), "drawings");

    sf_kernel::init();
    let dir = workshop("portable");
    let mut doc = Drawing::from_model(base_of("Base.pdat").as_object().unwrap());
    let mut state = State::new();
    let mut g = Generator::new();
    let r = g.rebuild(&mut doc, &mut state, &dir, false);
    assert_eq!(r.generated, 2, "{r:?}");
    // in memory the key is the absolute path; the file gets the short one
    assert!(doc.hashes.keys().all(|k| Path::new(k).is_absolute()));
    let saved = portable_hashes(&doc.hashes, &dir);
    assert_eq!(saved.keys().collect::<Vec<_>>(), ["Base.pdat"]);
    assert_eq!(saved["Base.pdat"], *doc.hashes.values().next().unwrap());
    let text = format!("{saved:?}");
    assert!(
        !text.contains(dir.to_str().unwrap()) && !text.contains("/tmp"),
        "{text}"
    );
    // an older file with an absolute key is written back with the short one
    assert_eq!(portable_hashes(&doc.hashes, &dir), saved);
    // the drawing is opened from that file: the model has not changed, so nothing is drawn
    let cache = cache_of(&state);
    let mut again = Drawing::from_model(base_of("Base.pdat").as_object().unwrap());
    again.hashes = saved.clone();
    let mut reopened = state_from_cache(&again, &cache);
    let r = Generator::new().rebuild(&mut again, &mut reopened, &dir, false);
    assert_eq!((r.generated, r.cached, r.stale.len()), (0, 2, 0), "{r:?}");
    // the model is replaced: the short key still tells, and the views are flagged
    std::fs::copy(dir.join("Side Panel.pdat"), dir.join("Base.pdat")).unwrap();
    let mut changed = Drawing::from_model(base_of("Base.pdat").as_object().unwrap());
    changed.hashes = saved;
    let mut reopened = state_from_cache(&changed, &cache);
    let r = Generator::new().rebuild(&mut changed, &mut reopened, &dir, false);
    assert_eq!((r.generated, r.cached, r.stale.len()), (0, 0, 2), "{r:?}");
}
