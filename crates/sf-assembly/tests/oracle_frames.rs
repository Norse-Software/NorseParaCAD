#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Differential test (F7, step 2): the frame a constraint attaches to, made of every face,
//! edge and corner of 79 shapes (the kernel's own recipes, boxes, plates with holes,
//! wedges, a sphere, turned and mirrored ones), and which pairs of frames each kind of
//! constraint accepts, against the Python reference.

mod common;

use common::{first_difference, root};
use serde_json::Value;
use sf_assembly::{Frame, compatible, describe, frame_from_shape};
use sf_kernel::Shape;

fn fixture() -> Value {
    let path = root().join("oracle/frames.json");
    serde_json::from_str(&std::fs::read_to_string(path).expect("read oracle/frames.json"))
        .expect("parse")
}

#[test]
fn every_face_edge_and_corner_gives_the_frame_the_python_app_gave() {
    sf_kernel::init();
    let fx = fixture();
    let shapes = fx["shapes"].as_object().unwrap();
    assert_eq!(
        shapes.len(),
        79,
        "the fixture changed size: read why before changing this"
    );
    let (mut compared, mut none, mut wrong) = (0, 0, Vec::new());
    for (name, brep) in shapes {
        let shape = Shape::from_brep(brep.as_str().unwrap()).unwrap();
        for (kind, pool) in [
            ("face", shape.faces().unwrap()),
            ("edge", shape.edges().unwrap()),
            ("vertex", shape.vertices().unwrap()),
        ] {
            let want = fx["frames"][name][kind].as_array().unwrap();
            if want.len() != pool.len() {
                wrong.push(format!(
                    "{name} {kind}: {} against {}",
                    pool.len(),
                    want.len()
                ));
                continue;
            }
            for (i, (sub, w)) in pool.iter().zip(want).enumerate() {
                compared += 1;
                let got = frame_from_shape(sub).map_or(Value::Null, |f| f.to_json());
                none += usize::from(got.is_null());
                if let Some(d) = first_difference(&got, w, &format!("{name} {kind} {i}"), 1e-9) {
                    wrong.push(d);
                }
            }
        }
    }
    assert!(compared > 2000, "{compared}");
    assert!(
        none >= 20,
        "the frames nothing can be mated to were exercised: {none}"
    );
    assert!(
        wrong.is_empty(),
        "{} problems:\n{}",
        wrong.len(),
        wrong[..wrong.len().min(20)].join("\n")
    );
}

fn sample(name: &str) -> Option<Frame> {
    let (kind, radius, label) = match name {
        "plane" => ("plane", 0.0, "planar face"),
        "cylinder" => ("axis", 5.0, "cylindrical face"),
        "cone" => ("axis", 5.0, "conical face"),
        "circle" => ("circle", 5.0, "circular edge"),
        "line" => ("axis", 0.0, "straight edge"),
        "vertex" => ("point", 0.0, "vertex"),
        _ => return None,
    };
    Some(Frame {
        kind: kind.to_owned(),
        radius,
        label: label.to_owned(),
        ..Frame::default()
    })
}

#[test]
fn every_pair_of_frames_is_accepted_or_refused_and_described_as_the_python_app_did() {
    let fx = fixture();
    let pairs = fx["pairs"].as_array().unwrap();
    assert_eq!(pairs.len(), 7 * 7 * 5);
    for p in pairs {
        let (a, b) = (
            p["a"].as_str().and_then(sample),
            p["b"].as_str().and_then(sample),
        );
        let kind = p["kind"].as_str().unwrap();
        assert_eq!(
            compatible(a.as_ref(), b.as_ref(), kind),
            p["compatible"].as_bool().unwrap(),
            "{p}"
        );
        assert_eq!(
            describe(kind, a.as_ref(), b.as_ref()),
            p["describe"].as_str().unwrap(),
            "{p}"
        );
    }
}
