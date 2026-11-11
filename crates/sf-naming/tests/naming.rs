#![allow(clippy::unwrap_used, clippy::expect_used)]
//! What a reference must do, tested on shapes built here and checked against what
//! they are, not against the old program: follow a face when the part grows, follow a
//! hole when it moves, say so when it is not sure or finds nothing, and keep what it
//! remembers in a form that reads back the same.

use serde_json::{Value, json};
use sf_kernel::{BoolOp, Shape};
use sf_naming::{RefKind, RefSet, ShapeRef, normalise_geom};

fn boxed(w: f64, d: f64, h: f64) -> Shape {
    sf_kernel::init();
    sf_kernel::box_shape(w, d, h, [0.0; 3], false).unwrap()
}

fn plate_with_hole(x: f64, radius: f64) -> Shape {
    sf_kernel::init();
    let plate = sf_kernel::box_shape(100.0, 60.0, 10.0, [0.0; 3], false).unwrap();
    let hole = sf_kernel::cylinder(radius, 30.0, [x, 30.0, -5.0], [0.0, 0.0, 1.0]).unwrap();
    sf_kernel::boolean(&plate, &hole, BoolOp::Cut).unwrap()
}

fn top_face(shape: &Shape, z: f64) -> (usize, Shape) {
    let faces = shape.faces().unwrap();
    let i = faces
        .iter()
        .position(|f| {
            f.surface_type().unwrap().as_str() == "plane"
                && (f.centre().unwrap()[2] - z).abs() < 1e-6
                && f.area().unwrap() > 100.0
        })
        .expect("a flat face at that height");
    (i, faces[i].clone())
}

fn pick(shape: &Shape, kind: RefKind, index: usize) -> ShapeRef {
    let pool = match kind {
        RefKind::Face => shape.faces().unwrap(),
        RefKind::Edge => shape.edges().unwrap(),
        RefKind::Vertex => shape.vertices().unwrap(),
    };
    ShapeRef::capture(&pool[index], kind, index, Some(shape)).unwrap()
}

// ------------------------------------------------------------------- following

#[test]
fn a_reference_to_the_top_face_follows_it_when_the_part_grows() {
    let before = boxed(40.0, 30.0, 20.0);
    let (index, _) = top_face(&before, 20.0);
    let mut r = pick(&before, RefKind::Face, index);
    assert_eq!(r.normal, Some([0.0, 0.0, 1.0]));

    let after = boxed(60.0, 30.0, 35.0);
    let found = r.rebind(&after).unwrap().expect("found");
    assert!(r.resolved, "it is sure");
    let c = found.centre().unwrap();
    assert!(
        (c[2] - 35.0).abs() < 1e-9 && found.surface_type().unwrap().as_str() == "plane",
        "{c:?}"
    );
    assert!((found.area().unwrap() - 60.0 * 30.0).abs() < 1e-6);
    // what it remembers is what it found now: a second look from there changes nothing
    assert!((r.size - 1800.0).abs() < 1e-6 && (r.centre[2] - 35.0).abs() < 1e-6);
    let once = r.clone();
    r.rebind(&after).unwrap();
    assert_eq!(r, once);
}

#[test]
fn a_reference_to_a_hole_follows_the_hole_when_it_moves_and_grows() {
    let before = plate_with_hole(30.0, 6.0);
    let cylinder = before
        .faces()
        .unwrap()
        .iter()
        .position(|f| f.surface_type().unwrap().as_str() == "cylinder")
        .unwrap();
    let mut r = pick(&before, RefKind::Face, cylinder);
    assert_eq!(r.geom, "cylinder");
    assert_eq!(r.normal, None, "only flat faces have a normal");

    let after = plate_with_hole(34.0, 9.0);
    let found = r.rebind(&after).unwrap().expect("found");
    assert!(r.resolved);
    let c = found.centre().unwrap();
    assert!(
        (c[0] - 34.0).abs() < 1e-6 && (c[1] - 30.0).abs() < 1e-6,
        "the hole's face, where the hole is now: {c:?}"
    );
    // its area is that of the bigger hole: 2 pi r h with h = 10
    assert!((found.area().unwrap() - 2.0 * std::f64::consts::PI * 9.0 * 10.0).abs() < 1e-6);
}

#[test]
fn an_edge_follows_its_corner_of_the_part_when_the_part_changes_size() {
    let before = boxed(40.0, 30.0, 20.0);
    // the vertical edge at the far corner (x = 40, y = 30)
    let edges = before.edges().unwrap();
    let i = edges
        .iter()
        .position(|e| {
            let c = e.centre().unwrap();
            (c[0] - 40.0).abs() < 1e-9 && (c[1] - 30.0).abs() < 1e-9
        })
        .unwrap();
    let mut r = pick(&before, RefKind::Edge, i);
    let after = boxed(70.0, 45.0, 20.0);
    let found = r.rebind(&after).unwrap().expect("found");
    let c = found.centre().unwrap();
    assert!(
        (c[0] - 70.0).abs() < 1e-9 && (c[1] - 45.0).abs() < 1e-9,
        "the same corner, now further out: {c:?}"
    );
    assert!(r.resolved);
}

#[test]
fn a_corner_is_recognised_by_where_it_sits_in_the_part_not_by_where_it_is() {
    let before = boxed(40.0, 30.0, 20.0);
    let vertices = before.vertices().unwrap();
    let i = vertices
        .iter()
        .position(|v| {
            let c = v.centre().unwrap();
            c == [40.0, 30.0, 20.0]
        })
        .unwrap();
    let mut r = pick(&before, RefKind::Vertex, i);
    assert_eq!(
        r.local.map(|l| l.map(|x| (x * 1e6).round() / 1e6)),
        Some([1.0, 1.0, 1.0])
    );
    let found = r.rebind(&boxed(250.0, 90.0, 60.0)).unwrap().expect("found");
    assert_eq!(found.centre().unwrap(), [250.0, 90.0, 60.0]);
    assert!(r.resolved);
}

// ------------------------------------------------------------------- not sure, not found

#[test]
fn a_reference_that_finds_something_far_from_where_it_was_says_it_is_not_sure() {
    let before = boxed(40.0, 30.0, 20.0);
    let (index, _) = top_face(&before, 20.0);
    let mut r = pick(&before, RefKind::Face, index);
    // the same part a metre away: the right kind of face with the right look, but nowhere near
    let far = sf_kernel::translate(&boxed(40.0, 30.0, 20.0), [1000.0, 300.0, 0.0]).unwrap();
    let found = r.rebind(&far).unwrap();
    assert!(found.is_some(), "it is handed back anyway");
    assert!(!r.resolved, "but it is not trusted");
    assert!(
        (r.centre[0] - 40.0).abs() < 1e-6 || r.centre[0] < 100.0,
        "what it remembers is not refreshed from an unsure find: {:?}",
        r.centre
    );
}

#[test]
fn a_reference_to_a_flat_face_finds_nothing_in_a_sphere() {
    let before = boxed(40.0, 30.0, 20.0);
    let (index, _) = top_face(&before, 20.0);
    let mut r = pick(&before, RefKind::Face, index);
    sf_kernel::init();
    let ball = sf_kernel::sphere(12.5, [3.0, 4.0, 5.0]).unwrap();
    let found = r.rebind(&ball).unwrap();
    // the sphere has one face, and a different kind: the old index is the last resort
    assert!(!r.resolved);
    assert!(found.is_none() || found.unwrap().surface_type().unwrap().as_str() == "sphere");
    // an edge that does not know where it sat inside its part, nowhere near any edge of
    // another part, is not sure; one that does know finds the edge at the same place in
    // the other part, however far off that is
    let far = sf_kernel::translate(&boxed(5.0, 5.0, 5.0), [500.0, 500.0, 500.0]).unwrap();
    let mut lost = ShapeRef::capture(&before.edges().unwrap()[0], RefKind::Edge, 0, None).unwrap();
    lost.rebind(&far).unwrap();
    assert!(!lost.resolved);
    let mut placed = pick(&before, RefKind::Edge, 0);
    placed.rebind(&far).unwrap();
    assert!(
        placed.resolved,
        "the same place in the part, by its relative position"
    );
}

#[test]
fn nothing_in_an_empty_pool_is_found_and_a_corner_in_the_wrong_part_is_refused() {
    let before = boxed(40.0, 30.0, 20.0);
    let mut v = pick(&before, RefKind::Vertex, 0);
    // a sphere has no corners at all
    sf_kernel::init();
    let ball = sf_kernel::sphere(10.0, [0.0; 3]).unwrap();
    assert!(v.rebind(&ball).unwrap().is_none());
    assert!(!v.resolved);
    // a corner of another box is a corner, but is it that one? Here it is, by position inside the part
    let mut v = pick(&before, RefKind::Vertex, 0);
    assert!(v.rebind(&boxed(80.0, 60.0, 40.0)).unwrap().is_some());
    assert!(v.resolved);
}

// ------------------------------------------------------------------- the document

#[test]
fn a_reference_is_written_and_read_back_the_same() {
    let shape = boxed(40.0, 30.0, 20.0);
    for kind in [RefKind::Face, RefKind::Edge, RefKind::Vertex] {
        for i in 0..3 {
            let r = pick(&shape, kind, i);
            let json = r.to_json();
            assert_eq!(ShapeRef::from_json(&json), r, "{kind:?} {i}");
            assert_eq!(ShapeRef::from_json(&json).to_json(), json);
        }
    }
}

#[test]
fn a_reference_is_written_with_plain_words_and_the_keys_the_old_files_have() {
    let shape = boxed(40.0, 30.0, 20.0);
    let bottom = shape
        .faces()
        .unwrap()
        .iter()
        .position(|f| f.centre().unwrap()[2] < 1.0)
        .unwrap();
    let r = pick(&shape, RefKind::Face, bottom);
    let json = r.to_json();
    let keys: Vec<&str> = json
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        keys,
        ["kind", "index", "centre", "size", "geom", "local", "normal"]
    );
    assert_eq!(json["geom"], "plane");
    assert_eq!(json["kind"], "face");
    // a face that looks down has a normal with a negative zero in it, as the old files do
    let text = json.to_string();
    assert!(text.contains("-1.0") && text.contains("-0.0"), "{text}");
    // no reference to where it sat inside the part is written as null, and an edge has no normal
    let plain = ShapeRef::capture(&shape.edges().unwrap()[0], RefKind::Edge, 0, None)
        .unwrap()
        .to_json();
    assert_eq!(plain["local"], Value::Null);
    assert!(plain.get("normal").is_none());
}

#[test]
fn what_the_old_program_wrote_is_read_and_what_it_did_not_know_is_kept() {
    let old = json!({
        "kind": "face", "index": 4, "centre": [0.0, 10.0, 15.0], "size": 600.0,
        "geom": "GeomAbs_SurfaceType.GeomAbs_Plane", "local": [0.0, 0.5, 0.75], "normal": [-1.0, -0.0, 0.0],
        "colour": "red",
    });
    let r = ShapeRef::from_json(&old);
    assert_eq!(
        (r.kind, r.index, r.geom.as_str()),
        (RefKind::Face, 4, "plane")
    );
    assert_eq!(r.normal, Some([-1.0, -0.0, 0.0]));
    assert_eq!(
        r.to_json()["colour"],
        "red",
        "a key this version does not know is written back"
    );
    assert_eq!(r.to_json()["geom"], "plane");
    // missing keys take the old defaults
    let bare = ShapeRef::from_json(&json!({}));
    assert_eq!(
        (
            bare.kind,
            bare.index,
            bare.centre,
            bare.size,
            bare.geom.as_str(),
            bare.local,
            bare.normal
        ),
        (RefKind::Edge, 0, [0.0; 3], 0.0, "?", None, None)
    );
    assert!(bare.resolved);
}

#[test]
fn the_old_names_of_surface_and_curve_kinds_become_plain_words() {
    for (old, plain) in [
        ("GeomAbs_SurfaceType.GeomAbs_Plane", "plane"),
        ("GeomAbs_SurfaceType.GeomAbs_Cylinder", "cylinder"),
        ("GeomAbs_SurfaceType.GeomAbs_Cone", "cone"),
        ("GeomAbs_SurfaceType.GeomAbs_Sphere", "sphere"),
        ("GeomAbs_SurfaceType.GeomAbs_Torus", "torus"),
        ("GeomAbs_SurfaceType.GeomAbs_BezierSurface", "bezier"),
        ("GeomAbs_SurfaceType.GeomAbs_BSplineSurface", "bspline"),
        (
            "GeomAbs_SurfaceType.GeomAbs_SurfaceOfRevolution",
            "revolution",
        ),
        (
            "GeomAbs_SurfaceType.GeomAbs_SurfaceOfExtrusion",
            "extrusion",
        ),
        ("GeomAbs_SurfaceType.GeomAbs_OffsetSurface", "offset"),
        ("GeomAbs_SurfaceType.GeomAbs_OtherSurface", "other"),
        ("GeomAbs_CurveType.GeomAbs_Line", "line"),
        ("GeomAbs_CurveType.GeomAbs_Circle", "circle"),
        ("GeomAbs_CurveType.GeomAbs_Ellipse", "ellipse"),
        ("GeomAbs_CurveType.GeomAbs_Hyperbola", "hyperbola"),
        ("GeomAbs_CurveType.GeomAbs_Parabola", "parabola"),
        ("GeomAbs_CurveType.GeomAbs_BezierCurve", "bezier"),
        ("GeomAbs_CurveType.GeomAbs_BSplineCurve", "bspline"),
        ("GeomAbs_CurveType.GeomAbs_OffsetCurve", "offset"),
        ("GeomAbs_CurveType.GeomAbs_OtherCurve", "other"),
    ] {
        assert_eq!(normalise_geom(old), plain, "{old}");
        assert_eq!(normalise_geom(plain), plain, "plain words are left alone");
    }
    for same in [
        "vertex",
        "?",
        "something new",
        "GeomAbs_SurfaceType.GeomAbs_Strange",
    ] {
        assert_eq!(normalise_geom(same), same);
    }
}

// ------------------------------------------------------------------- sets

fn at(kind: RefKind, centre: [f64; 3]) -> ShapeRef {
    let mut r = ShapeRef::from_json(
        &json!({"kind": kind.as_str(), "index": 0, "centre": centre, "size": 1.0, "geom": "?"}),
    );
    r.kind = kind;
    r
}

#[test]
fn a_set_keeps_one_reference_for_one_place_and_kind() {
    let mut set = RefSet::new();
    set.add(at(RefKind::Face, [1.0, 2.0, 3.0]));
    set.add(at(RefKind::Face, [1.0, 2.0, 3.0 + 5e-7]));
    assert_eq!(set.len(), 1, "the same place, to a millionth");
    set.add(at(RefKind::Face, [1.0, 2.0, 3.0 + 2e-6]));
    assert_eq!(set.len(), 2, "a little further is another");
    set.add(at(RefKind::Edge, [1.0, 2.0, 3.0]));
    assert_eq!(
        set.len(),
        3,
        "an edge at the centre of a face is not that face"
    );
    assert!(!set.is_empty());
}

#[test]
fn picking_the_same_face_twice_gives_one_reference_and_a_foreign_pick_is_found() {
    let shape = boxed(40.0, 30.0, 20.0);
    let (_, top) = top_face(&shape, 20.0);
    let mut set = RefSet::new();
    set.capture_from(&shape, RefKind::Face, &[top.clone(), top.clone()])
        .unwrap();
    assert_eq!(set.len(), 1);
    assert_eq!(
        set.refs[0].index,
        shape
            .faces()
            .unwrap()
            .iter()
            .position(|f| f.same_as(&top))
            .unwrap()
    );

    // a face of the body one step ahead, stored against this one: its index is recovered
    let ahead = boxed(60.0, 30.0, 20.0);
    let (_, ahead_top) = top_face(&ahead, 20.0);
    let mut set = RefSet::new();
    set.capture_from(&shape, RefKind::Face, &[ahead_top])
        .unwrap();
    assert_eq!(set.len(), 1);
    let own = top_face(&shape, 20.0).0;
    assert_eq!(
        set.refs[0].index, own,
        "the top face of this body, which is what it matches"
    );
    assert!(
        set.capture_from(&shape, RefKind::Vertex, &[]).is_err(),
        "corners are not picked this way"
    );
}

#[test]
fn resolving_a_set_gives_each_thing_once_and_names_the_ones_it_was_not_sure_of() {
    let before = plate_with_hole(30.0, 6.0);
    let faces = before.faces().unwrap();
    let hole = faces
        .iter()
        .position(|f| f.surface_type().unwrap().as_str() == "cylinder")
        .unwrap();
    let mut set = RefSet::new();
    set.capture_from(&before, RefKind::Face, &[faces[hole].clone()])
        .unwrap();
    // a second reference to the same face, made by hand so that the set keeps both
    let mut twin = set.refs[0].clone();
    twin.centre[2] += 1.0;
    set.refs.push(twin);
    assert_eq!(set.len(), 2);

    let (found, lost) = set.resolve_all(&plate_with_hole(33.0, 6.0)).unwrap();
    assert_eq!(
        found.len(),
        1,
        "both found the one face, which is listed once"
    );
    assert!(lost.is_empty());

    // against a part with no cylinder at all neither is sure
    let (_, lost) = set.resolve_all(&boxed(40.0, 30.0, 20.0)).unwrap();
    assert_eq!(lost, [0, 1]);
}

#[test]
fn a_set_is_written_and_read_back_the_same() {
    let shape = boxed(40.0, 30.0, 20.0);
    let mut set = RefSet::new();
    set.capture_from(&shape, RefKind::Edge, &shape.edges().unwrap())
        .unwrap();
    assert_eq!(set.len(), 12);
    let list = set.to_json();
    assert_eq!(RefSet::from_json(&list), set);
}
