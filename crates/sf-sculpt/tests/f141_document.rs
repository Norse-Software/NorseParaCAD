//! F14.1: the document form. A sculpt written to JSON and read back gives the same layers and
//! the same evaluated points, for every frame.

#![allow(clippy::unwrap_used)] // helpers in a test file

use sf_sculpt::{
    BoxFrame, Brush, CylinderFace, CylinderFrame, Document, DocumentError, FrameSpec, Layer,
    Region, SphereFrame, StretchMode,
};

fn same_bits(a: &[[f64; 3]], b: &[[f64; 3]]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(p, q)| (0..3).all(|k| p[k].to_bits() == q[k].to_bits()))
}

fn sculpted(frame: FrameSpec, centre: [f64; 3]) -> Document {
    let mut d = Document::new(frame, 6);
    let skin = d.skin();
    let mut a = Layer::new("emboss", StretchMode::AbsoluteDepth);
    a.stroke(
        &skin,
        &frame,
        Brush {
            centre,
            radius: 3.7,
            depth: 1.1,
        },
    );
    a.drag(
        &skin,
        &frame,
        Brush {
            centre,
            radius: 2.3,
            depth: 0.0,
        },
        [0.3, -0.2, 0.7],
    );
    a.weight = 0.8;
    let mut b = Layer::new("soft", StretchMode::Proportional);
    b.stroke(
        &skin,
        &frame,
        Brush {
            centre,
            radius: 5.0,
            depth: -0.4,
        },
    );
    b.visible = false;
    let mut c = Layer::new("frozen", StretchMode::Free);
    c.stroke(
        &skin,
        &frame,
        Brush {
            centre,
            radius: 4.0,
            depth: 0.33,
        },
    );
    c.rebake(&skin, &frame, &Region::around(&frame, centre, 2.0));
    c.add_local([0, 0, 0], &skin, &frame, 0.25, [0.0, 0.0]);
    d.layers = vec![a, b, c];
    d
}

fn round_trip(d: &Document) -> Document {
    let text = d.to_json().unwrap();
    Document::from_json(&text).unwrap()
}

#[test]
fn a_box_sculpt_round_trips() {
    let d = sculpted(
        FrameSpec::Box(BoxFrame::new(40.0, 30.0, 10.0)),
        [20.0, 15.0, 10.0],
    );
    let back = round_trip(&d);
    assert_eq!(back, d);
    assert!(same_bits(&back.evaluate(), &d.evaluate()));
    assert!(d.evaluate().iter().flatten().any(|v| *v != 0.0));
}

#[test]
fn a_cylinder_sculpt_with_a_loose_offset_round_trips() {
    let frame = CylinderFrame::new(10.0, 20.0);
    let mut d = sculpted(FrameSpec::Cylinder(frame), [0.0, 0.0, 20.0]);
    let open = frame.without_face(CylinderFace::Top);
    d.set_frame(FrameSpec::Cylinder(open)).unwrap();
    let skin = d.skin();
    let loose = d.layers[0].update_loose(&skin, &open);
    assert!(loose > 0);
    let back = round_trip(&d);
    assert_eq!(back, d);
    assert_eq!(back.layers[0].loose_anchors(), d.layers[0].loose_anchors());
    assert!(same_bits(&back.evaluate(), &d.evaluate()));
}

#[test]
fn a_sphere_sculpt_round_trips_and_follows_a_resize_after_loading() {
    let d = sculpted(FrameSpec::Sphere(SphereFrame::new(10.0)), [0.0, 0.0, 10.0]);
    let mut back = round_trip(&d);
    let mut orig = d.clone();
    assert!(same_bits(&back.evaluate(), &d.evaluate()));
    back.set_frame(FrameSpec::Sphere(SphereFrame::new(25.0)))
        .unwrap();
    orig.set_frame(FrameSpec::Sphere(SphereFrame::new(25.0)))
        .unwrap();
    assert!(same_bits(&back.evaluate(), &orig.evaluate()));
    // the sculpt really changed with the radius
    assert!(!same_bits(&back.evaluate(), &d.evaluate()));
}

#[test]
fn the_json_names_the_frame_and_keeps_the_strokes() {
    let d = sculpted(
        FrameSpec::Cylinder(CylinderFrame::new(10.0, 20.0)),
        [10.0, 0.0, 10.0],
    );
    let v: serde_json::Value = serde_json::from_str(&d.to_json().unwrap()).unwrap();
    assert_eq!(v["version"], 1);
    assert_eq!(v["n"], 6);
    assert_eq!(v["frame"]["Cylinder"]["radius"].as_f64(), Some(10.0));
    assert_eq!(v["layers"].as_array().unwrap().len(), 3);
    assert_eq!(v["layers"][0]["name"], "emboss");
    assert_eq!(v["layers"][0]["strokes"].as_array().unwrap().len(), 2);
    assert_eq!(v["layers"][0]["strokes"][0]["radius"].as_f64(), Some(3.7));
}

#[test]
fn a_bad_document_is_refused_with_a_message() {
    assert!(matches!(
        Document::from_json("not json"),
        Err(DocumentError::Json(_))
    ));
    let mut d = Document::new(FrameSpec::Sphere(SphereFrame::new(1.0)), 4);
    d.version = 99;
    let text = d.to_json().unwrap();
    let e = Document::from_json(&text).unwrap_err();
    assert!(matches!(e, DocumentError::Version(99)));
    assert_eq!(e.to_string(), "sculpt document version 99 is too new");
    let mut d = Document::new(FrameSpec::Sphere(SphereFrame::new(1.0)), 4);
    d.n = 0;
    let text = d.to_json().unwrap();
    assert!(matches!(
        Document::from_json(&text),
        Err(DocumentError::Resolution)
    ));
    assert!(d.remesh(0).is_err());
}

#[test]
fn a_frame_of_another_kind_is_refused() {
    let mut d = Document::new(FrameSpec::Sphere(SphereFrame::new(1.0)), 4);
    let e = d
        .set_frame(FrameSpec::Box(BoxFrame::new(1.0, 1.0, 1.0)))
        .unwrap_err();
    assert!(matches!(e, DocumentError::WrongKind));
}

#[test]
fn a_document_remeshes_and_still_round_trips() {
    let mut d = sculpted(
        FrameSpec::Box(BoxFrame::new(40.0, 30.0, 10.0)),
        [20.0, 15.0, 10.0],
    );
    d.remesh(12).unwrap();
    assert_eq!(d.n, 12);
    assert_eq!(d.skin().n, 12);
    let back = round_trip(&d);
    assert_eq!(back, d);
    assert!(same_bits(&back.evaluate(), &d.evaluate()));
}
